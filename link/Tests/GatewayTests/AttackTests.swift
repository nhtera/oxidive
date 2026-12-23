import FakeMac
@testable import Gateway
import Network
@testable import OxidiveLink
import ScriptedPhone
import XCTest

/// What a stranger on the same network, or a phone that misbehaves, can do.
/// Loopback only, files in a temporary folder.
final class AttackTests: XCTestCase {
    fileprivate var folder: StateFolder!, mac: FakeMac!, gate: Gateway!
    fileprivate var open: [NWConnection] = []

    override func setUpWithError() throws {
        folder = try StateFolder(FileManager.default.temporaryDirectory.appendingPathComponent("at-\(UUID().uuidString)"))
        mac = FakeMac()
        gate = try Gateway(.init(hosts: ["127.0.0.1"], folder: folder).with { $0.port = 0 }, host: mac)
        try gate.start()
        mac.start(gate)
    }
    override func tearDown() {
        open.forEach { $0.cancel() }
        gate?.stop()
        try? FileManager.default.removeItem(at: folder.url)
    }

    fileprivate final class Box { let lock = NSLock(); var status = ScriptedPhone.Status.off, mac: PairedMac?, events: [MacEvent] = []; func get<T>(_ f: (Box) -> T) -> T { lock.withLock { f(self) } } }
    fileprivate func phone(_ mac: PairedMac? = nil) throws -> (ScriptedPhone, Box) {
        let p = ScriptedPhone(), b = Box()
        p.onStatus = { s in b.lock.withLock { b.status = s } }
        p.onPaired = { m in b.lock.withLock { b.mac = m } }
        p.onEvent = { e in b.lock.withLock { b.events.append(e) } }
        if let mac { p.connect(mac) } else { p.pair(try gate.pairingLink(), name: "t") }
        return (p, b)
    }
    fileprivate func online(_ b: Box) -> Bool { b.get { if case .online = $0.status { true } else { false } } }
    @discardableResult fileprivate func wait(_ secs: Double, _ ok: () -> Bool) -> Bool {
        let end = Date().addingTimeInterval(secs)
        while !ok() { if Date() > end { return false }; Thread.sleep(forTimeInterval: 0.005) }
        return true
    }
    fileprivate func stranger(tls: Bool, _ up: @escaping (NWConnection) -> Void = { _ in }) throws {
        let l = try gate.pairingLink(), q = DispatchQueue(label: "stranger")
        let c = NWConnection(host: "127.0.0.1", port: .init(rawValue: l.addresses[0].port)!, using: tls ? PinnedTLS.client(fingerprint: l.fingerprint, queue: q) : .tcp)
        c.stateUpdateHandler = { [weak c] in if case .ready = $0, let c { up(c) } }
        c.start(queue: q)
        open.append(c)
    }

    func testFuzzParser() {
        var g = SystemRandomNumberGenerator()
        let seeds = [PhoneCommand.voiceEnd(turn: 1, chunks: 3).json(), PhoneCommand.click(.left, count: 1, x: 0.5, y: 0.5, mods: [.command]).json(), PhoneCommand.start(task: "ư😀").json()]
        let packets = seeds.map { Packet.json($0).encoded() } + [Packet.mic(turn: 1, seq: 1, pcm: Data(count: 9)).encoded(), Packet.video(seq: 1, sentAt: 2, VideoFrame(sets: [Data([1])], data: Data([2]))).encoded()]
        var ok = 0
        for i in 0..<(ProcessInfo.processInfo.environment["FUZZ"].flatMap { Int($0) } ?? 150_000) { autoreleasepool {
            var d = i % 3 == 0 ? packets.randomElement()!.dropFirst(4) : seeds.randomElement()!
            d = Data(d)
            for _ in 0..<Int.random(in: 0...4, using: &g) where !d.isEmpty { d[Int.random(in: 0..<d.count, using: &g)] = UInt8.random(in: 0...255, using: &g) }
            if Bool.random() { d = Data(d.prefix(Int.random(in: 0...d.count, using: &g))) }
            if i % 3 == 0 {
                var r = PacketReader(limit: 4096); var n = Data(); n.appendBE(UInt32(d.count)); r.add(n + d)
                _ = try? r.next()
            } else if (try? PhoneCommand(json: d)) != nil { ok += 1 }
        } }
        for deep in ["[", "{\"a\":"] { _ = try? PhoneCommand(json: Data(String(repeating: deep, count: 12000).utf8)) }
        print("MEASURE fuzz: survived, \(ok) mutated commands still valid")
    }

    /// Before pairing: one read full of one-byte packets.
    func testStrangerCannotHoldUpAPairedPhone() throws {
        let (p, b) = try phone()
        XCTAssertTrue(wait(8) { online(b) })
        func pong() -> Double { let t = Date(); _ = gate.addresses; return Date().timeIntervalSince(t) * 1000 }
        let calm = (0..<20).map { _ in pong() }.max()!
        var one = Data(); one.appendBE(UInt32(1)); one.append(1)
        var many = Data(); for _ in 0..<200_000 { many.append(one) }
        for _ in 0..<7 { try stranger(tls: true) { $0.send(content: many, completion: .idempotent) } }
        var worst = 0.0
        wait(4) { worst = max(worst, pong()); return false }
        print("MEASURE flood: gateway queue blocked at most \(Int(worst)) ms (calm \(Int(calm)) ms), phone still online \(online(b))")
        p.disconnect()
        XCTAssertTrue(online(b))
        XCTAssertLessThan(worst, 250)
    }

    /// Eight connections that say nothing, not even TLS.
    func testStrangersCannotKeepAPairedPhoneOut() throws {
        let (p, b) = try phone()
        XCTAssertTrue(wait(8) { online(b) })
        let m = try XCTUnwrap(b.get { $0.mac })
        p.disconnect()
        Thread.sleep(forTimeInterval: 0.3)
        for _ in 0..<8 { try stranger(tls: false) }
        Thread.sleep(forTimeInterval: 0.3)
        let (q, c) = try phone(m), t = Date()
        let let1 = wait(3) { online(c) }
        if !let1 { wait(12) { online(c) } }
        print("MEASURE slots: paired phone let in after \(String(format: "%.1f", Date().timeIntervalSince(t))) s")
        q.disconnect()
        XCTAssertTrue(let1, "eight silent strangers keep a paired phone out")
    }

    func testNumbersAtTheEdge() throws {
        let (p, b) = try phone()
        XCTAssertTrue(wait(8) { online(b) })
        p.send(.voiceStart(turn: 1))
        p.sendMic(turn: 1, seq: 0, pcm: Data(count: 1600))
        p.sendRaw(Data(#"{"cmd":"voice_end","turn":1,"chunks":-9223372036854775808}"#.utf8))
        XCTAssertTrue(wait(3) { b.get { $0.events.contains { if case .voiceGot = $0 { true } else { false } } } || !online(b) })
        p.disconnect()
    }

    /// An address that is no longer wanted: its phones go as well.
    func testAPhoneOnAnAddressThatIsTurnedOffIsDropped() throws {
        guard let wifi = Interfaces.resolve("en0") else { throw XCTSkip("no second address") }
        let (p, b) = try phone()
        XCTAssertTrue(wait(8) { online(b) })
        try gate.listen(on: [wifi])
        let n = mac.commands.count
        Thread.sleep(forTimeInterval: 1.5)
        p.send(.history)
        wait(1.5) { mac.commands.count > n }
        print("MEASURE address off: phone still obeyed \(mac.commands.count > n)")
        XCTAssertEqual(mac.commands.count, n, "still obeyed on an address that was turned off")
        p.disconnect()
    }
}

/// More that a phone, or a stranger, gets nowhere with.
extension AttackTests {
    /// Stop is obeyed while strangers send as much as they can.
    func testStopIsQuickDuringAFlood() throws {
        let (p, b) = try phone()
        XCTAssertTrue(wait(8) { online(b) })
        var one = Data(); one.appendBE(UInt32(1)); one.append(1)
        var many = Data(); for _ in 0..<200_000 { many.append(one) }
        var worst = 0.0
        for i in 0..<30 {
            for tls in [true, false] { try stranger(tls: tls) { $0.send(content: many, completion: .idempotent) } }
            let n = mac.commands.count, t = Date()
            p.send(.stop)
            XCTAssertTrue(wait(3) { mac.commands.count > n }, "stop \(i)")
            worst = max(worst, Date().timeIntervalSince(t) * 1000)
            Thread.sleep(forTimeInterval: 0.05)
        }
        print("MEASURE stop: obeyed after at most \(Int(worst)) ms during a flood")
        XCTAssertLessThan(worst, 500)
        XCTAssertTrue(online(b))
        p.disconnect()
    }

    /// A phone tries all of the Mac's addresses at the same time and goes on
    /// with the first that answers: none of its tries may cost it another.
    func testAPhoneThatTriesSixAddressesAtOnce() throws {
        let (p, b) = try phone()
        XCTAssertTrue(wait(8) { online(b) })
        let m = try XCTUnwrap(b.get { $0.mac })
        p.disconnect()
        Thread.sleep(forTimeInterval: 0.2)
        let lock = NSLock()
        var up = 0, lost = 0
        for _ in 0..<5 {
            try stranger(tls: true) { c in
                lock.withLock { up += 1 }
                func hear() { c.receive(minimumIncompleteLength: 1, maximumLength: 4096) { _, _, eof, err in if eof || err != nil { lock.withLock { lost += 1 } } else { hear() } } }
                hear()
            }
        }
        let (q, c) = try phone(m)
        XCTAssertTrue(wait(2) { online(c) })
        XCTAssertTrue(wait(2) { lock.withLock { up == 5 } })
        Thread.sleep(forTimeInterval: 1)
        XCTAssertEqual(lock.withLock { lost }, 0, "pushed out")
        // It lets the others go once one has answered; again and again.
        for _ in 0..<10 {
            q.disconnect()
            open.forEach { $0.cancel() }
            open = []
            for _ in 0..<5 { try stranger(tls: true) }
            q.connect(m)
            XCTAssertTrue(wait(2) { if case .online = c.get({ $0.status }) { true } else { false } })
        }
        q.disconnect()
    }

    /// `SOAK=600`: pictures, video, sound, tasks, junk and reconnecting for
    /// that many seconds, with the memory of this process at each step.
    func testMemoryStaysFlat() throws {
        let secs = ProcessInfo.processInfo.environment["SOAK"].flatMap(Double.init) ?? 0
        try XCTSkipIf(secs == 0, "set SOAK")
        gate.stop()
        var o = FakeMac.Options()
        (o.moving, o.video, o.pace) = (30, true, 0.2)
        mac = FakeMac(o)
        gate = try Gateway(.init(hosts: ["127.0.0.1"], folder: folder).with { $0.port = 0 }, host: mac)
        try gate.start()
        mac.start(gate)
        func memory() -> Double {
            var i = task_vm_info_data_t(), n = mach_msg_type_number_t(MemoryLayout<task_vm_info_data_t>.size / 4)
            _ = withUnsafeMutablePointer(to: &i) { $0.withMemoryRebound(to: integer_t.self, capacity: Int(n)) { task_info(mach_task_self_, task_flavor_t(TASK_VM_INFO), $0, &n) } }
            return Double(i.phys_footprint) / 1_048_576
        }
        let p = ScriptedPhone(), lock = NSLock()
        var paired: PairedMac?, on = false, frames = 0, videos = 0, heard = 0
        p.onPaired = { m in lock.withLock { paired = m } }
        p.onStatus = { s in lock.withLock { if case .online = s { on = true } else { on = false } } }
        p.onFrame = { _, _, _ in lock.withLock { frames += 1 } }
        p.onVideo = { _, _, _ in lock.withLock { videos += 1 } }
        p.onVoice = { _, _, _ in lock.withLock { heard += 1 } }
        p.pair(try gate.pairingLink(), name: "t")
        XCTAssertTrue(wait(8) { lock.withLock { on } })
        let start = Date()
        var at: [Double] = [], round = 0
        while Date().timeIntervalSince(start) < secs {
            try autoreleasepool {
                p.send(.view(.live))
                p.send(.listening(on: true))
                p.send(.decodes(video: round % 2 == 0))
                p.send(.start(task: "x"))
                p.send(.voiceStart(turn: UInt32(round + 1)))
                for i in 0..<50 { p.sendMic(turn: UInt32(round + 1), seq: UInt32(i), pcm: Data(count: 3200)) }
                p.send(.voiceEnd(turn: UInt32(round + 1), chunks: 50))
                for i in 0..<10 { try stranger(tls: i % 2 == 0) { $0.send(content: Data((0..<2000).map { _ in UInt8.random(in: 0...255) }), completion: .idempotent) } }
                Thread.sleep(forTimeInterval: 2.5)
                open.forEach { $0.cancel() }
                open = []
                if round % 3 == 2 {
                    p.disconnect()
                    XCTAssertTrue(wait(2) { lock.withLock { !on } })
                    p.connect(try XCTUnwrap(lock.withLock { paired }))
                    XCTAssertTrue(wait(8) { lock.withLock { on } })
                }
                mac.forget()
                Thread.sleep(forTimeInterval: 0.5)
            }
            at.append(memory())
            round += 1
        }
        print("MEASURE memory: \(at.map { Int($0) }) MB, \(frames) pictures, \(videos) of video, \(heard) of sound")
        XCTAssertGreaterThan(frames, 0)
        XCTAssertGreaterThan(videos, 0)
        let third = at.count / 3
        guard third > 2 else { return }
        // The middle one of each third: a round caught in the middle of something does not count.
        let early = at[third..<2 * third].sorted()[third / 2], late = at.suffix(third).sorted()[third / 2]
        print("MEASURE memory: \(early) MB in the second third, \(late) MB in the last, \(round) rounds")
        XCTAssertLessThan(late - early, 2, "it grows")
        p.disconnect()
    }

    func testAllPlacesTakenByStrangers() throws {
        gate.stop()
        gate = try Gateway(.init(hosts: ["127.0.0.1"], folder: folder).with { $0.port = 0; $0.perAddress = 1000; $0.strangers = 6; $0.proveIn = 60 }, host: mac)
        try gate.start()
        for _ in 0..<20 { try stranger(tls: false) }
        Thread.sleep(forTimeInterval: 0.3)
        let (p, b) = try phone()
        XCTAssertTrue(wait(3) { online(b) })
        p.disconnect()
    }

    /// Bytes of every kind over real connections, before and after pairing.
    func testJunkOverTheNetwork() throws {
        let rounds = ProcessInfo.processInfo.environment["FUZZ_NET"].flatMap { Int($0) } ?? 40
        let (p, b) = try phone()
        XCTAssertTrue(wait(8) { online(b) })
        let m = try XCTUnwrap(b.get { $0.mac })
        for i in 0..<rounds {
            var d = Data()
            for _ in 0..<Int.random(in: 1...30) {
                let body = Data((0..<Int.random(in: 0...300)).map { _ in UInt8.random(in: 0...255) })
                if Bool.random() { d.appendBE(UInt32(Bool.random() ? body.count : Int.random(in: 0...70_000))) }
                d.append(body)
            }
            try stranger(tls: i % 4 != 0) { $0.send(content: d, completion: .idempotent) }
            if i % 10 == 0 {
                let (q, c) = try phone(m)
                XCTAssertTrue(wait(5) { online(c) }, "round \(i)")
                q.sendRaw(d.prefix(200))
                q.disconnect()
            }
            if open.count > 20 { open.removeFirst().cancel() }
            Thread.sleep(forTimeInterval: 0.01)
        }
        XCTAssertTrue(online(b))
        p.disconnect()
    }

    func testRemovingAPhoneCutsItAtOnceEvenWhenTheListCannotBeWritten() throws {
        let (p, b) = try phone()
        XCTAssertTrue(wait(8) { online(b) })
        let m = try XCTUnwrap(b.get { $0.mac })
        // A folder that cannot be written to.
        try FileManager.default.setAttributes([.posixPermissions: 0o500], ofItemAtPath: folder.url.path)
        defer { try? FileManager.default.setAttributes([.posixPermissions: 0o700], ofItemAtPath: folder.url.path) }
        let n = mac.commands.count
        XCTAssertThrowsError(try gate.revoke(m.phone))
        p.send(.history)
        XCTAssertTrue(wait(1) { b.get { $0.status } == .refused(.revoked) })
        XCTAssertEqual(mac.commands.count, n)
        let (q, c) = try phone(m)
        XCTAssertTrue(wait(3) { c.get { $0.status } == .refused(.revoked) }, "still on the list, still out")
        q.disconnect(); p.disconnect()
    }

    func testFasterOrLongerThanAnyoneSpeaksCountsAsLost() throws {
        let (p, b) = try phone()
        XCTAssertTrue(wait(8) { online(b) })
        p.send(.voiceStart(turn: 1))
        // A minute of sound within a moment.
        for i in 0..<60 { p.sendMic(turn: 1, seq: UInt32(i), pcm: Data(count: 32000)) }
        p.send(.voiceEnd(turn: 1, chunks: 60))
        var got = (0, 0)
        XCTAssertTrue(wait(5) { b.get { $0.events.contains { if case .voiceGot(_, let c, let l) = $0 { got = (c, l); return true } else { return false } } } })
        XCTAssertTrue((15...18).contains(got.0) && got.0 + got.1 == 60, "\(got)")
        p.disconnect()
    }

    func testFilesOthersCouldReadOrReplace() throws {
        gate.stop()
        let f = folder.url.appendingPathComponent("identity.json"), c = Gateway.Config(hosts: ["127.0.0.1"], folder: folder)
        try FileManager.default.setAttributes([.posixPermissions: 0o644], ofItemAtPath: f.path)
        _ = try Gateway(c, host: mac)
        XCTAssertEqual(try FileManager.default.attributesOfItem(atPath: f.path)[.posixPermissions] as? Int, 0o600)
        let other = folder.url.appendingPathComponent("other")
        try FileManager.default.moveItem(at: f, to: other)
        try FileManager.default.createSymbolicLink(at: f, withDestinationURL: other)
        XCTAssertThrowsError(try Gateway(c, host: mac)) { XCTAssertTrue($0 is StateFolder.Unsafe) }
        let link = folder.url.appendingPathComponent("folder")
        try FileManager.default.createSymbolicLink(at: link, withDestinationURL: folder.url)
        XCTAssertThrowsError(try StateFolder(link))
    }
}

private extension Gateway.Config { func with(_ f: (inout Self) -> Void) -> Self { var c = self; f(&c); return c } }
