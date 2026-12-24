@testable import FakeMac
@testable import Gateway
import ImageIO
import Network
@testable import OxidiveLink
import ScriptedPhone
import XCTest

/// Real TLS connections between ScriptedPhone and Gateway in this process.
final class GatewayTests: XCTestCase {
    /// Records what a phone sees. Its callbacks and reads are under one lock.
    private final class TestPhone {
        let client = ScriptedPhone()
        private let lock = NSLock()
        private var _statuses: [ScriptedPhone.Status] = [], _events: [MacEvent] = [], _mac: PairedMac?, _frames: [UInt32] = [], _voice = 0, _sizes: [(width: Int, bytes: Int)] = [], _delays: [Double] = []
        private var _parts: [(area: Area, width: Int, bytes: Int, delay: Double)] = []
        var parts: [(area: Area, width: Int, bytes: Int, delay: Double)] { lock.withLock { _parts } }
        /// Of every picture, as they came: how large, and how old.
        var sizes: [(width: Int, bytes: Int)] { lock.withLock { _sizes } }
        var delays: [Double] { lock.withLock { _delays } }
        var statuses: [ScriptedPhone.Status] { lock.withLock { _statuses } }
        var events: [MacEvent] { lock.withLock { _events } }
        var mac: PairedMac? { lock.withLock { _mac } }
        var frames: [UInt32] { lock.withLock { _frames } }
        var voice: Int { lock.withLock { _voice } }
        private var _video: [VideoFrame] = []
        var video: [VideoFrame] { lock.withLock { _video } }
        var holds: [String] { events.compactMap { if case .hold(let h) = $0 { h.id } else { nil } } }
        var receipts: [Receipt] { events.compactMap { if case .done(let r) = $0 { r } else { nil } } }
        var dones: [Outcome] { events.compactMap { if case .done(let r) = $0 { r.outcome } else { nil } } }
        var online: Bool { if case .online = statuses.last { true } else { false } }

        private func add(_ f: (TestPhone) -> Void) { lock.withLock { f(self) } }

        init() {
            client.onStatus = { [weak self] s in self?.add { $0._statuses.append(s) } }
            client.onEvent = { [weak self] e in self?.add { $0._events.append(e) } }
            client.onPaired = { [weak self] m in self?.add { $0._mac = m } }
            client.onFrame = { [weak self] n, at, d in
                let i = CGImageSourceCreateWithData(d as CFData, nil).flatMap { CGImageSourceCopyPropertiesAtIndex($0, 0, nil) as? [CFString: Any] }
                self?.add {
                    $0._frames.append(n)
                    $0._sizes.append((i?[kCGImagePropertyPixelWidth] as? Int ?? 0, d.count))
                    $0._delays.append(Date().timeIntervalSince1970 - Double(at) / 1000)
                }
            }
            client.onPart = { [weak self] _, at, a, d in
                let i = CGImageSourceCreateWithData(d as CFData, nil).flatMap { CGImageSourceCopyPropertiesAtIndex($0, 0, nil) as? [CFString: Any] }
                self?.add { $0._parts.append((a, i?[kCGImagePropertyPixelWidth] as? Int ?? 0, d.count, Date().timeIntervalSince1970 - Double(at) / 1000)) }
            }
            client.onVideo = { [weak self] n, at, f in
                self?.add {
                    $0._frames.append(n)
                    $0._video.append(f)
                    $0._delays.append(Date().timeIntervalSince1970 - Double(at) / 1000)
                }
            }
            client.onVoice = { [weak self] _, _, d in self?.add { $0._voice += d.count } }
        }
    }

    private var folder: StateFolder!
    private var running: [Gateway] = []
    private var phones: [TestPhone] = []
    private var mac: FakeMac!
    private let logLock = NSLock()
    private var log: [[String: Any]] = []

    override func setUpWithError() throws {
        folder = try StateFolder(FileManager.default.temporaryDirectory.appendingPathComponent("gw-\(UUID().uuidString)"))
    }

    override func tearDown() {
        phones.forEach { $0.client.disconnect() }
        running.forEach { $0.stop() }
        (phones, running) = ([], [])
        try? FileManager.default.removeItem(at: folder.url)
    }

    private func serve(_ hosts: [String] = ["127.0.0.1"], port: UInt16 = 0, holds: [Int]? = nil, askFor: Double = 120, silence: Double = 10, _ change: (inout FakeMac.Options) -> Void = { _ in }) throws -> Gateway {
        var c = Gateway.Config(hosts: hosts, folder: folder)
        c.port = port
        c.askFor = askFor
        c.silence = silence
        c.log = { [weak self] o in self?.logLock.withLock { self?.log.append(o) } }
        var o = FakeMac.Options()
        o.pace = 0.05
        if let holds { o.holds = holds }
        change(&o)
        mac = FakeMac(o)
        let g = try Gateway(c, host: mac)
        try g.start()
        mac.start(g)
        running.append(g)
        return g
    }

    private func phone() -> TestPhone { let p = TestPhone(); phones.append(p); return p }
    private func link(now: Date = Date()) throws -> PairingLink { try XCTUnwrap(Gateway.pairingLink(folder, now: now)) }

    private func wait(_ what: String, _ secs: Double = 8, _ ok: () -> Bool, line: UInt = #line) {
        let end = Date().addingTimeInterval(secs)
        while !ok() {
            if Date() > end { return XCTFail("Timed out: \(what). " + phones.map { "\($0.statuses) \($0.events.suffix(12))" }.joined(separator: " | "), line: line) }
            Thread.sleep(forTimeInterval: 0.01)
        }
    }

    private func pairedPhone(_ l: PairingLink? = nil) throws -> TestPhone {
        let p = phone()
        p.client.pair(try l ?? link(), name: "Test iPhone")
        wait("pairing") { p.online && p.mac != nil }
        return p
    }

    private func wifi() throws -> String {
        guard let ip = Interfaces.resolve("en0") else { throw XCTSkip("No Wi-Fi address on this Mac") }
        return ip
    }

    // MARK: connection

    func testPairsAndReconnectsOverLoopback() throws { try pairAndReconnect("127.0.0.1") }
    func testPairsAndReconnectsOverWiFiAddress() throws { try pairAndReconnect(wifi()) }
    func testPairsAndReconnectsOverTailscaleAddress() throws {
        guard let ip = Interfaces.resolve("tailscale") else { throw XCTSkip("Tailscale is not connected on this Mac") }
        try pairAndReconnect(ip)
    }

    private func pairAndReconnect(_ host: String) throws {
        let g = try serve([host]) { $0.moving = 20 }
        let p = try pairedPhone()
        XCTAssertEqual(p.statuses.last, .online(g.addresses[0]))
        wait("frames") { p.frames.count >= 3 }
        // The Mac side restarts; the phone comes back by itself with its own key.
        g.stop()
        wait("noticing") { p.statuses.last == .waiting }
        _ = try serve([host], port: g.addresses[0].port)
        let t = Date()
        wait("coming back") { p.online }
        print("MEASURE reconnect over \(host): \(Int(Date().timeIntervalSince(t) * 1000)) ms after the gateway was back")
    }

    func testListensOnlyWhereTold() throws {
        let ip = try wifi()
        let g = try serve(["127.0.0.1"])
        let p = phone()
        var l = try link()
        l.addresses = [.init(host: ip, port: g.addresses[0].port)]
        p.client.pair(l, name: "x")
        wait("being turned away") { p.statuses.last == .waiting }
        XCTAssertNil(p.mac)
        XCTAssertThrowsError(try serve(["0.0.0.0"]) as Gateway)
        XCTAssertThrowsError(try serve([]))
    }

    // MARK: who is let in

    func testWrongFingerprintIsNeverTalkedTo() throws {
        _ = try serve()
        var l = try link()
        l.fingerprint[0] ^= 1
        let p = phone()
        p.client.pair(l, name: "x")
        wait("the pin to fail") { p.statuses.contains(.wrongMac) }
        XCTAssertNil(p.mac)
        XCTAssertFalse(p.online)
        // The code was never sent, so it still works.
        l.fingerprint[0] ^= 1
        _ = try pairedPhone(l)
    }

    func testUsedExpiredAndUnknownCodesAreRefused() throws {
        _ = try serve()
        let l = try link()
        _ = try pairedPhone(l)
        try refused(l, .usedCode)
        try refused(link(now: Date().addingTimeInterval(-121)), .expiredCode)
        // A new link replaces the one before it.
        let old = try link()
        _ = try link()
        try refused(old, .unknownCode)
        XCTAssertEqual(PhoneStore(folder: folder).all.count, 1)
    }

    private func refused(_ l: PairingLink, _ why: Refusal, line: UInt = #line) throws {
        let p = phone()
        p.client.pair(l, name: "x")
        wait("refusal \(why)", 8, { p.statuses.last == .refused(why) }, line: line)
        XCTAssertNil(p.mac, line: line)
    }

    func testCodeRunsOutAtTwoMinutes() throws {
        let codes = PairingCode(folder: folder), t = Date()
        var c = try codes.make(now: t)
        XCTAssertNil(try codes.spend(c, now: t.addingTimeInterval(119)))
        c = try codes.make(now: t)
        XCTAssertEqual(try codes.spend(c, now: t.addingTimeInterval(120)), .expiredCode)
    }

    func testRevokedPhoneIsDroppedAndStaysOut() throws {
        _ = try serve()
        let p = try pairedPhone(), mac = try XCTUnwrap(p.mac)
        let t = Date()
        XCTAssertTrue(try PhoneStore(folder: folder).revoke(mac.phone))
        wait("being dropped") { p.statuses.last == .refused(.revoked) }
        print("MEASURE revoked phone dropped after \(Int(Date().timeIntervalSince(t) * 1000)) ms")
        let again = phone()
        again.client.connect(mac)
        wait("staying out") { again.statuses.last == .refused(.revoked) }
        XCTAssertFalse(try PhoneStore(folder: folder).revoke(mac.phone))
    }

    func testAnotherKeyCannotUseAPhonesId() throws {
        _ = try serve()
        var mac = try XCTUnwrap(try pairedPhone().mac)
        mac.key = PhoneKey().raw
        let p = phone()
        p.client.connect(mac)
        wait("refusal") { p.statuses.last == .refused(.badSignature) }
    }

    func testFilesHoldNoSecretOfThePhoneAndAreClosedToOthers() throws {
        _ = try serve()
        let l = try link(), mac = try XCTUnwrap(try pairedPhone(l).mac)
        for name in try FileManager.default.contentsOfDirectory(atPath: folder.url.path) {
            let f = folder.url.appendingPathComponent(name)
            let mode = try FileManager.default.attributesOfItem(atPath: f.path)[.posixPermissions] as? Int
            XCTAssertEqual(mode, 0o600, name)
            let text = try String(contentsOf: f, encoding: .utf8)
            XCTAssertFalse(text.contains(mac.key.base64EncodedString()), name)
            XCTAssertFalse(text.contains(l.code), name)
        }
        XCTAssertFalse(logLock.withLock { "\(log)" }.contains(l.code))
    }

    /// Speaks to the gateway directly, without a phone.
    private func raw(_ packets: [Packet], auth: Bool = false, version: Int = LinkVersion.current) throws -> [MacEvent] {
        let l = try link(), q = DispatchQueue(label: "raw"), key = PhoneKey()
        let c = NWConnection(host: .init(l.addresses[0].host), port: .init(rawValue: l.addresses[0].port)!, using: PinnedTLS.client(fingerprint: l.fingerprint, queue: q))
        let w = Wire(c, queue: q, limit: 8 << 20)
        var got: [MacEvent] = []
        let over = DispatchSemaphore(value: 0)
        w.onClose = { _ in over.signal() }
        w.onPacket = { p in
            guard case .json(let d) = p, let e = try? MacEvent.read(d) else { return }
            got.append(e)
            switch e {
            case .hello(_, let n) where auth:
                let pub = key.publicKey.base64URL
                w.send(.json(PhoneCommand.pair(version: version, code: l.code, name: "raw", key: pub, sig: key.sign(nonce: n, fingerprint: l.fingerprint, subject: pub)).json()))
            case .hello, .ready: packets.forEach { w.send($0) }
            default: break
            }
        }
        c.stateUpdateHandler = { if case .ready = $0 { w.read() } }
        c.start(queue: q)
        XCTAssertEqual(over.wait(timeout: .now() + 5), .success, "the gateway should hang up")
        return q.sync { got }
    }

    func testStrangersAndForbiddenMessagesAreCutOff() throws {
        _ = try serve()
        let start = Packet.json(PhoneCommand.start(task: "x").json())
        XCTAssertEqual(try raw([start]).last, .refused(.badMessage), "a command before proving who it is")
        XCTAssertEqual(try raw([.mic(turn: 1, seq: 0, pcm: Data(count: 100))]).last, .refused(.badMessage))
        XCTAssertFalse(try raw([.json(Data(count: 5000))]).contains { if case .ready = $0 { true } else { false } }, "too long for a stranger")
        XCTAssertEqual(try raw([.json(Data(#"{"cmd":"start","task":"x","key":"K"}"#.utf8))], auth: true).last, .refused(.badMessage), "a paired phone sending a key")
        XCTAssertEqual(try raw([.frame(seq: 1, sentAt: 1, jpeg: Data())], auth: true).last, .refused(.badMessage))
        // None of them started anything.
        let p = try pairedPhone()
        Thread.sleep(forTimeInterval: 0.3)
        XCTAssertTrue(p.events.allSatisfy { if case .plan = $0 { false } else { true } })
    }

    // MARK: the task

    func testTaskWaitsForApprovalThenFinishes() throws {
        _ = try serve()
        let p = try pairedPhone()
        p.client.send(.start(task: "Viết thư cho Lan"))
        wait("the hold") { p.holds.count == 1 }
        Thread.sleep(forTimeInterval: 1.5)
        XCTAssertTrue(p.dones.isEmpty, "a hold never goes ahead by itself")
        p.client.send(.hold(id: p.holds[0], go: true))
        wait("the end") { p.dones == [.done] }
        XCTAssertTrue(p.events.contains(.heard("Viết thư cho Lan", done: true)))
        XCTAssertTrue(p.events.contains(.holdOver(id: p.holds[0])))
        wait("the voice") { p.voice >= Int(8 * 24000) * 2 }
    }

    func testALateAnswerCannotApproveALaterHold() throws {
        _ = try serve(holds: [1, 2])
        let p = try pairedPhone()
        p.client.send(.start(task: "x"))
        wait("the first hold") { p.holds.count == 1 }
        let first = p.holds[0]
        p.client.send(.hold(id: first, go: true))
        // A second tap on the first card, still under way.
        p.client.send(.hold(id: first, go: true))
        wait("the second hold") { p.holds.count == 2 }
        p.client.send(.hold(id: first, go: true))
        Thread.sleep(forTimeInterval: 0.6)
        XCTAssertTrue(p.dones.isEmpty)
        p.client.send(.hold(id: p.holds[1], go: false))
        wait("the refusal to end it") { p.dones == [.stopped] }
    }

    func testAHoldIsStillThereAfterReconnecting() throws {
        _ = try serve()
        let p = try pairedPhone(), mac = try XCTUnwrap(p.mac)
        p.client.send(.start(task: "x"))
        wait("the hold") { p.holds.count == 1 }
        p.client.disconnect()
        let again = phone()
        again.client.connect(mac)
        wait("the same hold") { again.holds == p.holds }
        again.client.send(.stop)
        wait("the stop") { again.dones == [.stopped] }
        XCTAssertTrue(again.events.contains(.holdOver(id: p.holds[0])))
    }

    func testMicChunksAreCounted() throws {
        _ = try serve()
        let p = try pairedPhone()
        p.client.send(.voiceStart(turn: 9))
        for i in 0..<200 where i != 50 { p.client.sendMic(turn: 9, seq: UInt32(i), pcm: Data(count: 1600)) }
        p.client.send(.voiceEnd(turn: 9, chunks: 200))
        wait("the count") { p.events.contains(.voiceGot(turn: 9, chunks: 199, lost: 1)) }
        // What was said becomes the task.
        wait("the hold") { p.holds.count == 1 }
    }

    func testVersionsThatDoNotFitAreRefused() throws {
        _ = try serve()
        XCTAssertEqual(try raw([], auth: true, version: 1).last, .refused(.version))
        // It was turned away before the code was looked at.
        XCTAssertTrue(PhoneStore(folder: folder).all.isEmpty)
        XCTAssertTrue(mac.asked.isEmpty)
    }

    // MARK: the question on the Mac

    func testNothingIsPairedUntilTheMacSaysYes() throws {
        _ = try serve { $0.confirmAfter = nil }
        let p = phone()
        p.client.pair(try link(), name: "Test iPhone")
        wait("the question") { self.mac.asked.count == 1 }
        XCTAssertEqual(mac.asked[0].name, "Test iPhone")
        wait("the same digits on the phone") { p.statuses.last == .confirm(digits: self.mac.asked[0].digits) }
        Thread.sleep(forTimeInterval: 0.3)
        XCTAssertNil(p.mac)
        XCTAssertTrue(p.frames.isEmpty)
        XCTAssertTrue(PhoneStore(folder: folder).all.isEmpty)
        mac.answer?(true)
        wait("being let in") { p.online && p.mac != nil }
    }

    /// Somebody has to walk to the Mac and compare six digits. Nothing is sent
    /// meanwhile, and that is not a link that has died.
    func testNoOnTheMacOrNoAnswerPairsNothing() throws {
        _ = try serve(askFor: 0.4) { $0.allow = false }
        try refused(link(), .denied)
        let g = running[0]
        g.stop()
        _ = try serve(askFor: 0.4) { $0.confirmAfter = nil }
        try refused(link(), .denied)
        XCTAssertNil(mac.answer, "the question is taken off the Mac's screen")
        XCTAssertTrue(PhoneStore(folder: folder).all.isEmpty)
    }

    // MARK: mouse and keyboard

    private func control(_ p: TestPhone) {
        p.client.send(.control(on: true))
        wait("control") { p.events.contains { if case .control(true, _, _) = $0 { true } else { false } } }
    }

    func testMouseAndKeysReachTheHandOnlyWithControl() throws {
        _ = try serve()
        let p = try pairedPhone()
        p.client.send(.click(.left, count: 1, x: 0.5, y: 0.5, mods: []))
        p.client.send(.type(text: "x"))
        control(p)
        XCTAssertTrue(mac.sink.log.isEmpty, "nothing before control was given")
        p.client.send(.move(x: 0.25, y: 0.75))
        p.client.send(.click(.right, count: 1, x: 0.25, y: 0.75, mods: []))
        p.client.send(.key(Key("c")!, mods: [.command, .shift]))
        p.client.send(.scroll(dx: 0, dy: -0.5))
        p.client.send(.type(text: "Chào chị Lan"))
        p.client.send(.control(on: false))
        p.client.send(.type(text: "too late"))
        wait("the end") { self.mac.controlLog == ["taken", "finished"] }
        Thread.sleep(forTimeInterval: 0.2)
        XCTAssertEqual(mac.sink.log, [
            .move(0.25, 0.75, dragging: false), .move(0.25, 0.75, dragging: false),
            .button(.right, down: true, count: 1, 0.25, 0.75, []), .button(.right, down: false, count: 1, 0.25, 0.75, []),
            .modifier(.command, down: true), .modifier(.shift, down: true), .key("c", down: true, [.command, .shift]), .key("c", down: false, [.command, .shift]), .modifier(.shift, down: false), .modifier(.command, down: false),
            .scroll(0, -0.5), .type("Chào chị Lan"),
        ])
        XCTAssertFalse(logLock.withLock { "\(log)" }.contains("Lan"), "what was typed is in no log")
    }

    func testAHeldButtonIsLetGoWhenThePhoneDropsOff() throws {
        _ = try serve()
        let p = try pairedPhone()
        control(p)
        p.client.send(.grab(x: 0.2, y: 0.2))
        p.client.send(.move(x: 0.6, y: 0.4))
        wait("the drag") { self.mac.sink.log.last == .move(0.6, 0.4, dragging: true) }
        p.client.disconnect()
        wait("the release") { self.mac.sink.log.last == .button(.left, down: false, count: 1, 0.6, 0.4, []) }
        XCTAssertEqual(mac.controlLog, ["taken", "lost"])
    }

    /// Gone without a word, as when it walks out of the Wi-Fi: the connection itself stays open.
    func testASilentPhoneIsLetGo() throws {
        _ = try serve(silence: 1)
        let t = Date()
        // `raw` never pings and waits for the gateway to hang up.
        _ = try raw([.json(PhoneCommand.control(on: true).json()), .json(PhoneCommand.listening(on: true).json()), .json(PhoneCommand.grab(x: 0.2, y: 0.2).json())], auth: true)
        XCTAssertGreaterThan(Date().timeIntervalSince(t), 0.9)
        wait("the release") { self.mac.sink.log.last == .button(.left, down: false, count: 1, 0.2, 0.2, []) }
        XCTAssertFalse(mac.lastPresence.listening)
        XCTAssertEqual(mac.controlLog, ["taken", "lost"])
    }

    func testAPhoneThatOnlyPingsStays() throws {
        _ = try serve(silence: 4)
        let p = try pairedPhone()
        Thread.sleep(forTimeInterval: 6)
        XCTAssertTrue(p.online)
        XCTAssertFalse(p.statuses.contains(.waiting))
    }

    func testAnUnreadableListOfPhonesRemovesNobody() throws {
        let g = try serve()
        let p = try pairedPhone(), mac = try XCTUnwrap(p.mac), file = folder.url.appendingPathComponent("phones.json"), good = try Data(contentsOf: file)
        try Data("half".utf8).write(to: file)
        Thread.sleep(forTimeInterval: 1.5)
        XCTAssertTrue(p.online, "not dropped")
        let q = phone()
        q.client.connect(mac)
        Thread.sleep(forTimeInterval: 1)
        XCTAssertFalse(q.online, "nobody new is let in")
        XCTAssertFalse(q.statuses.contains(.refused(.revoked)), "it would forget this Mac")
        XCTAssertThrowsError(try PhoneStore(folder: folder).add(name: "x", key: Data()))
        XCTAssertEqual(try Data(contentsOf: file), Data("half".utf8), "nothing is written over it")
        try good.write(to: file)
        wait("coming back") { q.online }
        _ = g
    }

    /// macOS gives a port that another program has on one address to nobody
    /// else, also not on the other addresses. Asking again later has to work.
    func testAPortThatIsTakenIsOpenedOnceItIsFree() throws {
        _ = try serve(["127.0.0.1"])
        let l = try NWListener(using: { let p = NWParameters.tcp; p.requiredLocalEndpoint = .hostPort(host: "127.0.0.1", port: 0); return p }())
        let up = DispatchSemaphore(value: 0), down = DispatchSemaphore(value: 0)
        l.stateUpdateHandler = { if case .ready = $0 { up.signal() } else if case .cancelled = $0 { down.signal() } }
        l.newConnectionHandler = { $0.cancel() }
        l.start(queue: .global())
        XCTAssertEqual(up.wait(timeout: .now() + 5), .success)
        var c = Gateway.Config(hosts: ["127.0.0.1"], folder: folder)
        c.port = l.port!.rawValue
        let g = try Gateway(c, host: FakeMac(FakeMac.Options()))
        running.append(g)
        XCTAssertThrowsError(try g.start())
        XCTAssertEqual(g.addresses, [])
        l.cancel()
        XCTAssertEqual(down.wait(timeout: .now() + 5), .success)
        try g.listen(on: ["127.0.0.1"])
        XCTAssertEqual(g.addresses.map(\.port), [c.port])
        _ = try pairedPhone()
    }

    func testTheSecondVoiceIsToldThatNobodyListens() throws {
        _ = try serve()
        let a = try pairedPhone(), b = try pairedPhone()
        a.client.send(.voiceStart(turn: 1))
        wait("the first") { self.mac.voiceInputs == [.begin] }
        b.client.send(.voiceStart(turn: 1))
        b.client.send(.voiceEnd(turn: 1, chunks: 9))
        wait("both answers") { b.events.filter { $0 == .heard("", done: true) }.count == 2 }
        XCTAssertEqual(mac.voiceInputs, [.begin])
    }

    func testARevokedPhoneLetsGoToo() throws {
        _ = try serve()
        let p = try pairedPhone()
        control(p)
        p.client.send(.grab(x: 0.2, y: 0.2))
        wait("the press") { self.mac.sink.log.count == 2 }
        _ = try PhoneStore(folder: folder).revoke(XCTUnwrap(p.mac).phone)
        wait("the release") { self.mac.sink.log.last == .button(.left, down: false, count: 1, 0.2, 0.2, []) }
    }

    func testTheLastPhoneToAskHasControl() throws {
        _ = try serve()
        let a = try pairedPhone(), b = try pairedPhone()
        control(a)
        a.client.send(.grab(x: 0.2, y: 0.2))
        wait("the press") { self.mac.sink.log.count == 2 }
        control(b)
        wait("the first being told") { a.events.last == .control(false, x: 0, y: 0) }
        XCTAssertEqual(mac.sink.log.last, .button(.left, down: false, count: 1, 0.2, 0.2, []))
        a.client.send(.type(text: "x"))
        Thread.sleep(forTimeInterval: 0.2)
        XCTAssertFalse(mac.sink.log.contains(.type("x")))
    }

    func testTheTaskWaitsWhileThePersonControls() throws {
        _ = try serve { $0.pace = 0.2 }
        let p = try pairedPhone()
        p.client.send(.start(task: "Mở báo giá tháng 11"))
        wait("the plan") { p.events.contains { if case .plan = $0 { true } else { false } } }
        control(p)
        wait("the pause") { p.events.contains { if case .state(.paused, _, _) = $0 { true } else { false } } }
        Thread.sleep(forTimeInterval: 1.5)
        XCTAssertTrue(p.dones.isEmpty)
        // Cut off, it goes on waiting; only the person ends that.
        let known = try XCTUnwrap(p.mac)
        p.client.disconnect()
        let again = phone()
        again.client.connect(known)
        wait("coming back") { again.online }
        Thread.sleep(forTimeInterval: 0.8)
        XCTAssertTrue(again.dones.isEmpty)
        again.client.send(.resume)
        wait("the end") { again.dones == [.done] }
    }

    func testControlCanBeSwitchedOffOnTheMac() throws {
        _ = try serve()
        mac.controlAllowed = false
        let p = try pairedPhone()
        p.client.send(.control(on: true))
        wait("the no") { p.events.contains(.control(false, x: 0, y: 0)) }
        p.client.send(.type(text: "x"))
        Thread.sleep(forTimeInterval: 0.2)
        XCTAssertTrue(mac.sink.log.isEmpty)
    }

    // MARK: voice and pictures

    func testASentenceCutOffByTheNetworkDoesNothing() throws {
        _ = try serve()
        let p = try pairedPhone()
        p.client.send(.listening(on: true))
        p.client.send(.voiceStart(turn: 1))
        for i in 0..<40 { p.client.sendMic(turn: 1, seq: UInt32(i), pcm: Data(count: 1600)) }
        wait("the sound") { self.mac.voiceInputs.count == 41 }
        XCTAssertTrue(mac.lastPresence.listening)
        p.client.disconnect()
        wait("the drop") { self.mac.voiceInputs.last == .drop }
        wait("the Mac's own microphone back") { !self.mac.lastPresence.listening }
        XCTAssertTrue(mac.commands.isEmpty)
    }

    func testTakenBackWordsStartNothing() throws {
        _ = try serve()
        let p = try pairedPhone()
        p.client.send(.voiceStart(turn: 1))
        for i in 0..<40 { p.client.sendMic(turn: 1, seq: UInt32(i), pcm: Data(count: 1600)) }
        p.client.send(.voiceDrop(turn: 1))
        wait("the drop") { self.mac.voiceInputs.last == .drop }
        Thread.sleep(forTimeInterval: 0.3)
        XCTAssertFalse(p.events.contains { if case .task = $0 { true } else { false } })
    }

    func testAStillScreenIsSentOnceAndAPhoneThatLooksAwayGetsNone() throws {
        let g = try serve()
        let p = try pairedPhone()
        wait("the first picture") { p.frames.count == 1 }
        Thread.sleep(forTimeInterval: 0.5)
        XCTAssertEqual(p.frames.count, 1)
        p.client.send(.view(.none))
        wait("looking away") { self.mac.lastPresence.viewing == .none }
        for _ in 0..<5 { g.show(jpeg: Data([1])) }
        Thread.sleep(forTimeInterval: 0.3)
        XCTAssertEqual(p.frames.count, 1)
        // The newest is shown when it looks again, not the five.
        p.client.send(.view(.large))
        wait("looking again") { p.frames.count == 2 }
        XCTAssertEqual(p.frames.last, 6)
    }

    private static let corner = Area(x: 0.3, y: 0.2, w: 0.25, h: 0.25)

    func testAPartInFullDetailForThePhoneThatAskedAndNobodyElse() throws {
        _ = try serve { $0.moving = 20 }
        let p = try pairedPhone(), other = try pairedPhone()
        XCTAssertEqual(p.events.compactMap { if case .ready(let i) = $0 { i.can(.closer) } else { nil } }.last, true)
        for x in [p, other] { x.client.send(.view(.large)) }
        wait("whole pictures") { p.frames.count >= 5 && other.frames.count >= 5 }
        XCTAssertTrue(p.parts.isEmpty, "only when asked for")
        p.client.send(.closer(Self.corner))
        wait("parts") { p.parts.count >= 4 }
        XCTAssertTrue(p.parts.allSatisfy { $0.area == Self.corner && $0.width == 800 }, "\(p.parts)")
        // Twice what a whole picture has of it, which goes on as before.
        XCTAssertEqual(p.sizes.last?.width, 1600)
        XCTAssertTrue(other.parts.isEmpty)
        let n = p.frames.count, m = other.frames.count
        wait("both go on") { p.frames.count > n + 5 && other.frames.count > m + 5 }
        // Another place: nothing of the old one comes any more.
        let next = Area(x: 0, y: 0, w: 0.4, h: 0.4), had = p.parts.count
        p.client.send(.closer(next))
        wait("the next place") { p.parts.last?.area == next }
        XCTAssertLessThanOrEqual(p.parts.dropFirst(had).filter { $0.area == Self.corner }.count, 1)
        p.client.send(.closer(nil))
        wait("told") { !self.mac.lastPresence.closer }
        Thread.sleep(forTimeInterval: 0.3)
        let after = p.parts.count
        Thread.sleep(forTimeInterval: 0.8)
        XCTAssertEqual(p.parts.count, after)
    }

    func testNoPartWhileTheMacIsLockedOrNobodyLooks() throws {
        _ = try serve { $0.moving = 20 }
        let p = try pairedPhone()
        p.client.send(.closer(Self.corner))
        wait("a part") { !p.parts.isEmpty }
        mac.lockScreen(true)
        wait("locked") { p.events.contains { if case .ready(let i) = $0 { i.locked } else { false } } }
        let n = p.parts.count
        // Asked for again while it is locked.
        p.client.send(.closer(Area(x: 0, y: 0, w: 0.5, h: 0.5)))
        Thread.sleep(forTimeInterval: 0.8)
        XCTAssertEqual(p.parts.count, n)
        XCTAssertFalse(mac.lastPresence.closer)
        XCTAssertTrue(p.online, "it is not cut off for asking")
        mac.lockScreen(false)
        wait("back") { p.parts.count > n }
        p.client.send(.view(.none))
        wait("looks away") { self.mac.lastPresence.viewing == .none }
        Thread.sleep(forTimeInterval: 0.3)
        let m = p.parts.count
        Thread.sleep(forTimeInterval: 0.6)
        XCTAssertEqual(p.parts.count, m)
    }

    private func stopped(_ p: TestPhone) -> Bool? { p.events.compactMap { if case .ready(let i) = $0 { i.stopped ?? false } else { nil } }.last }
    /// Gone in good order, and there again after so many seconds.
    private func reopen(_ p: TestPhone, after gap: Double) throws {
        let n = p.statuses.count, m = try XCTUnwrap(p.mac)
        p.client.disconnect()
        Thread.sleep(forTimeInterval: gap)
        p.client.connect(m)
        wait("back") { p.statuses.count > n + 1 && p.online }
    }
    private func notices(_ p: TestPhone) -> Int { p.events.filter { if case .notice = $0 { true } else { false } }.count }

    /// Stopped from the Mac's own menu: only the person's tap brings the
    /// pictures back, and everything else goes on.
    func testPicturesStoppedAtTheMacComeBackOnlyWhenAsked() throws {
        let g = try serve { $0.moving = 10 }
        let p = try pairedPhone()
        p.client.send(.again(now: false))
        p.client.send(.view(.small))
        p.client.send(.control(on: true))
        wait("pictures and the mouse") { p.frames.count > 2 && self.mac.controlLog == ["taken"] }
        XCTAssertEqual(stopped(p), false)
        mac.stopPictures()
        wait("being told") { self.stopped(p) == true && self.mac.lastPresence.viewing == .none }
        XCTAssertEqual(mac.controlLog, ["taken", "lost"], "nobody presses what they cannot see")
        Thread.sleep(forTimeInterval: 0.3)
        let n = p.frames.count
        // The big view, a close look, the mouse, coming back by itself, opening the app again.
        for c in [PhoneCommand.view(.large), .closer(Self.corner), .view(.live), .control(on: true), .view(.none), .view(.small)] { p.client.send(c) }
        Thread.sleep(forTimeInterval: 0.5)
        for gap in [0.0, 2.3] {
            try reopen(p, after: gap)
            p.client.send(.again(now: false))
            p.client.send(.view(.large))
            Thread.sleep(forTimeInterval: 0.5)
            XCTAssertEqual(stopped(p), true)
        }
        XCTAssertEqual(p.frames.count, n)
        XCTAssertEqual(p.parts.count, 0)
        XCTAssertEqual(mac.controlLog, ["taken", "lost"])
        XCTAssertEqual(notices(p), 0, "it has a button and needs no words")
        // A task and Stop work.
        p.client.send(.start(task: "Bat che do toi"))
        p.client.send(.stop)
        wait("stopped") { p.dones.contains(.stopped) }
        p.client.send(.again(now: true))
        wait("pictures") { p.frames.count > n + 2 }
        XCTAssertEqual(stopped(p), false)
        // Asked for once, they stay, also after a drop; until the next stop.
        try reopen(p, after: 0)
        let k = p.frames.count
        p.client.send(.again(now: false))
        p.client.send(.view(.small))
        wait("pictures") { p.frames.count > k + 2 }
        g.picturesStopped()
        wait("the next stop") { self.stopped(p) == true }
    }

    /// One person asking does not show the screen on another's phone.
    func testAStopHoldsForEachPhone() throws {
        _ = try serve { $0.moving = 10 }
        let p = try pairedPhone(), q = try pairedPhone()
        for x in [p, q] { x.client.send(.again(now: false)); x.client.send(.view(.small)) }
        wait("both") { p.frames.count > 1 && q.frames.count > 1 }
        mac.stopPictures()
        wait("both told") { self.stopped(p) == true && self.stopped(q) == true }
        Thread.sleep(forTimeInterval: 0.3)
        let n = q.frames.count, m = p.frames.count
        p.client.send(.again(now: true))
        wait("one") { p.frames.count > m + 3 }
        XCTAssertEqual(q.frames.count, n)
        XCTAssertEqual(stopped(q), true)
    }

    /// An older phone cannot ask. It is told, and opening its app again brings
    /// the pictures back; coming back after a drop does not.
    func testAnOlderPhoneGetsPicturesAfterItsAppWasOpenedAgain() throws {
        let probe = try serve(), port = probe.addresses[0].port
        probe.stop()
        let g = try serve(port: port) { $0.moving = 10 }
        let p = try pairedPhone()
        p.client.send(.view(.small))
        wait("pictures") { p.frames.count > 2 }
        mac.stopPictures()
        wait("told in words") { self.notices(p) == 1 }
        Thread.sleep(forTimeInterval: 0.3)
        let n = p.frames.count
        // The Mac's network goes away for a while: nobody did anything on the phone.
        g.keep(only: [])
        wait("dropped") { !p.online }
        Thread.sleep(forTimeInterval: 2.3)
        try g.listen(on: ["127.0.0.1"])
        wait("back by itself") { p.online }
        p.client.send(.view(.small))
        wait("told again") { self.notices(p) == 2 }
        // Gone and back at once is not a person either.
        try reopen(p, after: 0)
        p.client.send(.view(.large))
        wait("told once more") { self.notices(p) == 3 }
        XCTAssertEqual(p.frames.count, n)
        try reopen(p, after: 2.3)
        p.client.send(.view(.small))
        wait("pictures") { p.frames.count > n + 2 }
        XCTAssertEqual(notices(p), 3)
    }

    /// Stopped twice in a short time: opening the app again, or pairing anew,
    /// does not help an older phone either, until it is allowed at the Mac.
    func testAnOlderPhoneWaitsForTheMacAfterTwoStops() throws {
        let g = try serve { $0.moving = 10 }
        let p = try pairedPhone()
        p.client.send(.view(.small))
        wait("pictures") { p.frames.count > 2 }
        mac.stopPictures()
        wait("told in words") { self.notices(p) == 1 }
        XCTAssertFalse(g.held)
        try reopen(p, after: 2.3)
        let n = p.frames.count
        p.client.send(.view(.small))
        wait("pictures") { p.frames.count > n + 2 }
        mac.stopPictures()
        wait("told again") { self.notices(p) == 2 }
        XCTAssertTrue(g.held)
        XCTAssertEqual(p.events.last { if case .notice = $0 { true } else { false } }, .notice(mac.whyHeld))
        Thread.sleep(forTimeInterval: 0.3)
        let m = p.frames.count
        try reopen(p, after: 2.3)
        p.client.send(.view(.large))
        wait("told why") { self.notices(p) == 3 }
        let q = try pairedPhone()
        q.client.send(.view(.large))
        wait("a new one is told too") { self.notices(q) >= 1 }
        XCTAssertEqual(p.frames.count, m)
        XCTAssertEqual(q.frames.count, 0)
        g.allowPictures()
        wait("both see it") { p.frames.count > m + 2 && q.frames.count > 2 }
        XCTAssertFalse(g.held)
        XCTAssertFalse(folder.has("stopped.json"))
    }

    /// A file that cannot be read any more still means that somebody stopped it.
    func testAStopThatCannotBeReadIsStillAStop() throws {
        try Data("x".utf8).write(to: folder.url.appendingPathComponent("stopped.json"))
        _ = try serve { $0.moving = 10 }
        let p = try pairedPhone()
        p.client.send(.again(now: false))
        p.client.send(.view(.small))
        wait("told") { self.stopped(p) == true }
        p.client.send(.again(now: true))
        wait("pictures") { p.frames.count > 2 }
    }

    /// A still screen: one part, once, and no whole picture more than before.
    func testAPartOfAStillScreenIsSentOnce() throws {
        _ = try serve()
        let p = try pairedPhone()
        wait("the picture") { p.frames.count == 1 }
        p.client.send(.closer(Self.corner))
        wait("the part") { p.parts.count == 1 }
        Thread.sleep(forTimeInterval: 1)
        XCTAssertEqual(p.parts.count, 1)
        XCTAssertEqual(p.frames.count, 1)
        let all = p.sizes[0], part = p.parts[0]
        print("MEASURE whole picture: \(all.width) px wide, \(all.bytes) bytes, \(Int(p.delays[0] * 1000)) ms; part: \(part.width) px of a quarter, \(part.bytes) bytes, \(Int(part.delay * 1000)) ms")
    }

    /// Turn and turn about on one connection, without a part and with one:
    /// whole pictures must come as fresh and as often, and no more bytes.
    private func compare(_ name: String, moving: Double, rate: Double) throws -> (without: (late: Double, count: Int, bytes: Int), with: (late: Double, count: Int, bytes: Int), parts: Int) {
        let g = try serve { $0.moving = moving }
        let pipe = try SlowPipe(to: g.addresses[0].port)
        defer { pipe.stop() }
        var l = try link()
        l.addresses = [Address(host: "127.0.0.1", port: pipe.port)]
        let p = try pairedPhone(l)
        p.client.send(.view(.large))
        pipe.rate = rate
        // The grade finds its place first.
        Thread.sleep(forTimeInterval: 12)
        var late: [[Double]] = [[], []], bytes = [0, 0], parts = 0
        for turn in 0..<6 {
            let on = turn % 2
            p.client.send(.closer(on == 1 ? Self.corner : nil))
            Thread.sleep(forTimeInterval: 1.5)
            let (n, m) = (p.delays.count, p.parts.count)
            Thread.sleep(forTimeInterval: 8)
            let new = p.parts.dropFirst(m)
            late[on] += p.delays.dropFirst(n)
            bytes[on] += p.sizes.dropFirst(n).map(\.bytes).reduce(0, +) + new.map(\.bytes).reduce(0, +)
            if on == 1 { parts += new.count }
        }
        XCTAssertTrue(p.online)
        let most = p.sizes.map(\.bytes).max() ?? 0
        XCTAssertTrue(p.parts.allSatisfy { $0.bytes <= most })
        func middle(_ d: [Double]) -> Double { d.isEmpty ? 99 : d.sorted()[d.count / 2] }
        for (k, on) in ["without", "with   "].enumerated() {
            print("MEASURE \(name), \(on): whole pictures \(late[k].count) in 24 s, \(Int(middle(late[k]) * 1000)) ms old in the middle, \(Int((late[k].max() ?? 0) * 1000)) ms at most, \(bytes[k] / 24_000) KB a second\(k == 1 ? ", \(parts) parts" : "")")
        }
        return ((middle(late[0]), late[0].count, bytes[0]), (middle(late[1]), late[1].count, bytes[1]), parts)
    }

    func testAPartNeverHoldsUpPicturesOnAWeakNetwork() throws {
        let r = try compare("60 KB a second, always moving", moving: 10, rate: 60_000)
        XCTAssertLessThan(r.with.late, r.without.late * 1.25 + 0.1)
        XCTAssertGreaterThan(Double(r.with.count), Double(r.without.count) * 0.75)
    }

    /// Something changes every 3 s: in between there is time for the part.
    func testAPartComesOnAWeakNetworkOnceTheScreenIsStill() throws {
        let r = try compare("60 KB a second, a change every 3 s", moving: 1 / 3.0, rate: 60_000)
        XCTAssertGreaterThan(r.parts, 2)
        XCTAssertLessThan(r.with.late, r.without.late * 1.25 + 0.1)
    }

    func testPartsCostNoMoreBytesOnAGoodNetwork() throws {
        let r = try compare("a fast network, always moving", moving: 10, rate: 0)
        XCTAssertGreaterThan(r.parts, 40)
        XCTAssertLessThan(Double(r.with.bytes), Double(r.without.bytes) * 1.1)
        XCTAssertLessThan(r.with.late, 0.15)
    }

    func testEachTurnLeavesOneLineWithoutWords() throws {
        _ = try serve()
        let p = try pairedPhone()
        func said(_ turn: UInt32, _ n: Int, _ v: Int16, mic: MicKind? = nil, drop: Bool = false) {
            p.client.send(.voiceStart(turn: turn))
            if let mic { p.client.send(.mic(mic)) }
            let d = [Int16](repeating: v, count: 800).withUnsafeBytes { Data($0) }
            for i in 0..<n { p.client.sendMic(turn: turn, seq: UInt32(i), pcm: d) }
            p.client.send(drop ? .voiceDrop(turn: turn) : .voiceEnd(turn: turn, chunks: n))
        }
        said(1, 40, 8000, mic: .phone)
        said(2, 40, 0, mic: .headphones)
        said(3, 3, 8000)
        said(4, 20, 8000, drop: true)
        p.client.send(.voiceStart(turn: 5))
        func lines() -> [[String: Any]] { logLock.withLock { log.filter { $0["ev"] as? String == "turn" } } }
        wait("four") { lines().count == 4 }
        p.client.disconnect()
        wait("five") { lines().count == 5 }
        let all = lines()
        XCTAssertEqual(all.map { $0["how"] as? String }, ["sent", "silent", "too short", "taken back", "cut off"])
        XCTAssertEqual(all.map { $0["mic"] as? String }, ["phone", "headphones", "unknown", "unknown", "unknown"])
        XCTAssertEqual(all[0]["secs"] as? Double ?? 0, 2, accuracy: 0.01)
        XCTAssertEqual(all[0]["peak"] as? Double ?? 0, -12.2, accuracy: 0.1)
        XCTAssertEqual(Set(all[0].keys), ["ev", "how", "secs", "peak", "average", "mic"])
    }

    func testTwoPicturesOnTheWayAtMostAndTheNewestAlwaysArrives() throws {
        let g = try serve()
        let p = try pairedPhone()
        wait("the first picture") { p.frames.count == 1 }
        for _ in 0..<200 { g.show(jpeg: Data(count: 50_000)) }
        wait("the newest") { p.frames.last == 201 }
        XCTAssertLessThan(p.frames.count, 150)
    }

    // MARK: video

    func testVideoForOnePhoneThatCanAndJPEGOtherwise() throws {
        let g = try serve { $0.moving = 20; $0.video = true }
        let p = try pairedPhone()
        wait("a JPEG first") { p.sizes.count > 0 }
        XCTAssertEqual(p.video.count, 0, "it has not said that it can")
        p.client.send(.decodes(video: true))
        wait("video") { p.video.count > 5 }
        XCTAssertTrue(p.video[0].key)
        XCTAssertFalse(p.video[1...5].contains(where: \.key), "whole pictures only when needed")
        // It lost something.
        var n = p.video.count
        p.client.send(.decodes(video: true))
        wait("a whole one") { p.video.dropFirst(n).contains(where: \.key) }
        // A second one looks: both get JPEGs, each at its own speed.
        let q = try pairedPhone()
        wait("JPEG for two") { !self.mac.lastPresence.video && q.sizes.count > 2 }
        let jpegs = p.sizes.count
        wait("also for the first") { p.sizes.count > jpegs }
        n = p.video.count
        q.client.send(.view(.none))
        wait("video again") { p.video.count > n }
        XCTAssertTrue(p.video[n].key)
        // It could not show it after all.
        p.client.send(.decodes(video: false))
        let after = p.sizes.count
        wait("JPEG again") { p.sizes.count > after + 2 }
        _ = g
    }

    func testVideoStopsWhenNobodyLooksAndStartsAgainAfterALostConnection() throws {
        let g = try serve { $0.moving = 20; $0.video = true }
        let p = try pairedPhone()
        p.client.send(.decodes(video: true))
        wait("video") { p.video.count > 3 }
        p.client.send(.view(.none))
        wait("looking away") { self.mac.lastPresence.viewing == .none }
        Thread.sleep(forTimeInterval: 0.3)
        var n = p.video.count
        XCTAssertFalse(mac.lastPresence.video)
        XCTAssertFalse(mac.encodes)
        Thread.sleep(forTimeInterval: 0.5)
        XCTAssertEqual(p.video.count, n)
        p.client.send(.view(.live))
        wait("looking again") { p.video.count > n + 3 }
        XCTAssertTrue(p.video[n].key)
        p.client.disconnect()
        wait("gone") { self.mac.lastPresence.phones.isEmpty }
        n = p.video.count
        p.client.connect(try XCTUnwrap(p.mac))
        wait("back") { p.online }
        p.client.send(.decodes(video: true))
        wait("video after it") { p.video.count > n + 3 }
        XCTAssertTrue(p.video[n].key)
        _ = g
    }

    func testVideoOnAWeakNetworkStaysCloseAndGetsSmaller() throws {
        let g = try serve { $0.moving = 20; $0.video = true }
        let pipe = try SlowPipe(to: g.addresses[0].port)
        defer { pipe.stop() }
        var l = try link()
        l.addresses = [Address(host: "127.0.0.1", port: pipe.port)]
        let p = try pairedPhone(l)
        p.client.send(.decodes(video: true))
        p.client.send(.view(.live))
        wait("video") { p.video.count > 10 }
        let before = p.video.count
        Thread.sleep(forTimeInterval: 2)
        print("MEASURE video at full speed: \(p.video.count - before) pictures, \(p.video[before...].map(\.data.count).reduce(0, +) / 2) bytes/s, keys \(p.video.filter(\.key).map(\.data.count))")
        // The drawn picture needs about 15 kB a second at full speed. From 8 on
        // fewer pictures are enough to stay close; here they have to get smaller.
        pipe.rate = 3_000
        wait("a lower grade", 30) { self.mac.lastPresence.grade.level > 0 }
        Thread.sleep(forTimeInterval: 3)
        let seen = p.delays.count
        Thread.sleep(forTimeInterval: 4)
        let late = p.delays.dropFirst(seen)
        print("MEASURE weak video: grades \(grades()), delays \(late.map { ($0 * 100).rounded() / 100 })")
        guard late.count > 4 else { return XCTFail("it still moves: \(late.count)") }
        XCTAssertLessThan(late.sorted()[late.count / 2], 0.8, "\(late)")
    }

    // MARK: weak network

    private func grades() -> [Int] { logLock.withLock { log.compactMap { $0["ev"] as? String == "grade" ? $0["level"] as? Int : nil } } }

    func testAWeakNetworkGetsSmallerPicturesWithoutPilingUpAndSharpOnesAgainLater() throws {
        let g = try serve { $0.moving = 10 }
        // Fast at first: a second of pictures costs far more than what comes later.
        let pipe = try SlowPipe(to: g.addresses[0].port)
        defer { pipe.stop() }
        var l = try link()
        l.addresses = [Address(host: "127.0.0.1", port: pipe.port)]
        let p = try pairedPhone(l)
        p.client.send(.view(.live))
        Thread.sleep(forTimeInterval: 1.5)
        XCTAssertEqual(grades(), [], "nothing to save on a good network")
        let sharp = try XCTUnwrap(p.sizes.last)
        XCTAssertEqual(sharp.width, 1600)

        // One sharp picture a second is all that fits.
        pipe.rate = Double(sharp.bytes)
        wait("the phone to be told", 40) { p.events.contains(.weak(true)) }
        wait("smaller pictures", 40) { p.sizes.last!.width < 1300 }
        Thread.sleep(forTimeInterval: 4)
        XCTAssertGreaterThan(mac.lastPresence.grade.level, 0)
        // Level 2 is about 68 % of the sharp one, level 3 less than half.
        XCTAssertLessThan(p.sizes.last!.bytes, sharp.bytes * 3 / 4)
        // Old ones were left out, so what is seen now was drawn just now.
        let seen = p.delays.count
        // Ten seconds: in five, one picture more or less decided it on a busy Mac.
        Thread.sleep(forTimeInterval: 10)
        let late = p.delays.dropFirst(seen)
        XCTAssertGreaterThan(late.count, 10, "it still moves")
        XCTAssertLessThan(late.sorted()[late.count / 2], 1.2, "\(late)")
        XCTAssertLessThan(late.max()!, 2.5, "\(late)")

        pipe.rate = 0
        wait("sharp again", 100) { p.sizes.last!.width == 1600 }
        wait("the phone to be told again", 40) { p.events.last { if case .weak = $0 { true } else { false } } == .weak(false) }
        print("weak network: grades \(grades()), sharp \(sharp.bytes) bytes, delays on it \(late.map { ($0 * 100).rounded() / 100 })")
    }

    func testTheWeakestLookingPhoneDecides() throws {
        let g = try serve { $0.moving = 10 }
        let pipe = try SlowPipe(to: g.addresses[0].port, rate: 20_000)
        defer { pipe.stop() }
        let fast = try pairedPhone()
        var l = try link()
        l.addresses = [Address(host: "127.0.0.1", port: pipe.port)]
        let slow = try pairedPhone(l)
        wait("the weak one", 15) { self.mac.lastPresence.grade.level > 0 }
        XCTAssertFalse(fast.events.contains(.weak(true)), "only the weak one is told")
        slow.client.send(.view(.none))
        wait("looking away", 15) { self.mac.lastPresence.grade.level == 0 }
    }

    /// Late and now and then still for a second, but fast: that is Wi-Fi with
    /// a phone that saves power, not a weak network.
    func testALateButFastNetworkIsNotWeak() throws {
        let g = try serve { $0.moving = 6 }
        let pipe = try SlowPipe(to: g.addresses[0].port)
        defer { pipe.stop() }
        pipe.nap = .init(late: 0.05...0.3, every: 5, pause: 1)
        var l = try link()
        l.addresses = [Address(host: "127.0.0.1", port: pipe.port)]
        let p = try pairedPhone(l)
        Thread.sleep(forTimeInterval: 30)
        XCTAssertGreaterThan(p.sizes.count, 50)
        XCTAssertGreaterThan(p.delays.max() ?? 0, 0.9, "the pauses are there")
        XCTAssertFalse(p.events.contains(.weak(true)))
        XCTAssertEqual(grades(), [], "all of it is carried")
        XCTAssertTrue(p.sizes.allSatisfy { $0.width == 1600 })
    }

    /// The app asks at every report about the network.
    func testListeningIsLoggedOnlyWhenAnAddressIsNew() throws {
        let g = try serve()
        for _ in 0..<3 { try g.listen(on: ["127.0.0.1"]) }
        XCTAssertEqual(logLock.withLock { log.filter { $0["ev"] as? String == "listening" }.count }, 1)
        XCTAssertEqual(g.addresses.count, 1)
    }

    func testPace() {
        var p = Pace(), t = 100.0
        func one(_ took: Double, _ n: UInt32) { p.sent(n, at: t); t += took; p.look(at: t); p.seen(n, at: t); t += 0.05 }
        func three(_ took: Double, _ n: UInt32) { for i in 0..<3 { one(took, n + UInt32(i)) } }
        // Everything is late at first: the phone has just joined.
        for n in 0..<5 { one(0.8, UInt32(500 + n)) }
        XCTAssertEqual(p.grade.level, 0)
        for n in 0..<50 { one(0.05, UInt32(n)) }
        XCTAssertEqual(p.grade.level, 0)
        XCTAssertTrue({ p.sent(900, at: t); return p.room }())
        p.sent(901, at: t); XCTAssertFalse(p.room, "two at most")
        p.seen(901, at: t); XCTAssertEqual(p.count, 0, "the later one stands for both")
        // One pause, however long, holds up all that is on the way.
        p.sent(1000, at: t); p.sent(1001, at: t + 0.1); p.sent(1002, at: t + 0.2)
        t += 2
        for n in 1000...1002 { p.seen(UInt32(n), at: t) }
        XCTAssertEqual(p.grade.level, 0)
        one(0.7, 1003); one(0.1, 1004); one(0.7, 1005); one(0.7, 1006)
        XCTAssertEqual(p.grade.level, 0, "one in between was in time")
        one(0.7, 1007); XCTAssertEqual(p.grade.level, 1, "three in a row")
        p.sent(101, at: t); XCTAssertFalse(p.room, "one on a weak network")
        t += 1; p.seen(101, at: t)
        t += 1; three(1.6, 110); XCTAssertEqual(p.grade.level, 3, "much too late: two at once")
        // Calm: better, one by one, and slower after each failure.
        let from = t
        while p.grade.level == 3 { t += 0.25; p.look(at: t) }
        XCTAssertEqual(t - from, 4, accuracy: 0.6)
        t += 1; three(0.7, 120); XCTAssertEqual(p.grade.level, 3)
        XCTAssertEqual(p.wait, 8)
        for n in 0..<8 { while p.grade.level == 3 { t += 0.25; p.look(at: t) }; t += 1; three(0.7, UInt32(200 + n * 3)) }
        XCTAssertEqual(p.wait, 20, "never longer than that")
        let still = t
        while p.grade.level > 0 { t += 0.25; p.look(at: t) }
        XCTAssertLessThan(t - still, 61, "a still screen gets everything back")
        // Nothing arrives at all.
        p.sent(999, at: t)
        for _ in 0..<40 { t += 0.25; p.look(at: t) }
        XCTAssertEqual(p.grade.level, 3)
    }

    /// Three late pictures take longer than it has to be calm: it does not get
    /// better in between, and the phone is told soon.
    func testItDoesNotGetBetterWhilePicturesAreLate() {
        var p = Pace(), t = 0.0, n: UInt32 = 0, best = Grade.worst, soft: Double?
        p.sent(0, at: t); t = 0.1; p.seen(0, at: t)
        t = 6; p.sent(1, at: t)
        t = 9.25; p.look(at: t); p.seen(1, at: t)
        XCTAssertEqual(p.grade.level, 1, "one did not arrive for long")
        n = 1
        while t < 30 {
            n += 1; p.sent(n, at: t)
            for _ in 0..<8 { t += 0.25; p.look(at: t); best = min(best, p.grade.level); if p.news(at: t) == true { soft = soft ?? t } }
            p.seen(n, at: t)
        }
        XCTAssertGreaterThan(best, 0)
        XCTAssertLessThan(soft ?? 99, 18)
        // Nothing moves any more: everything comes back all the same.
        let still = t
        while p.grade.level > 0, t < still + 100 { t += 0.25; p.look(at: t) }
        XCTAssertLessThan(t - still, 61)
    }

    /// The word on the phone follows the sharpness, not every step, and does not flicker.
    func testTheWordForAWeakNetworkIsSteady() {
        var p = Pace(), t = 100.0, n: UInt32 = 0, words: [(Bool, Double)] = []
        func late(_ took: Double) { n += 1; p.sent(n, at: t); t += took; p.seen(n, at: t); t += 0.05; if let w = p.news(at: t) { words.append((w, t)) } }
        late(0.1); t += 6
        for _ in 0..<3 { late(0.8) }
        XCTAssertEqual(p.grade.level, 1)
        XCTAssertTrue(words.isEmpty, "fewer pictures, as sharp as before")
        // It gets better and worse again and again for two minutes.
        let from = t
        while t < from + 120 {
            for _ in 0..<8 { late(0.8) }
            for _ in 0..<60 { t += 0.25; p.look(at: t); if let w = p.news(at: t) { words.append((w, t)) } }
        }
        XCTAssertFalse(words.isEmpty)
        XCTAssertLessThanOrEqual(words.count, 5)
        for (a, b) in zip(words, words.dropFirst()) { XCTAssertGreaterThanOrEqual(b.1 - a.1, 30) }
    }

    /// Pictures get rarer before they get smaller, and never too small to read.
    func testGradesKeepTextReadable() {
        let all = (0...3).map { Grade($0) }
        XCTAssertEqual((all[1].scale, all[1].jpeg, all[1].soft).0, 1)
        XCTAssertLessThan(all[1].rate, 1)
        XCTAssertTrue(all.allSatisfy { $0.scale >= 0.75 && $0.jpeg >= 0.4 })
        XCTAssertEqual(all.map(\.soft), [false, false, true, true])
    }

    // MARK: history, recipes, undo

    func testHistoryRecipesAndUndo() throws {
        _ = try serve()
        let p = try pairedPhone()
        p.client.send(.start(task: "Đổi sang nền tối"))
        wait("the end") { p.dones == [.done] }
        let id1 = p.receipts[0].id
        p.client.send(.undo(id: "another"))
        wait("no undo") { p.events.contains { if case .notice = $0 { true } else { false } } }
        XCTAssertEqual(p.dones.count, 1)
        p.client.send(.undo(id: id1))
        wait("the undo") { p.dones.count == 2 }
        p.client.send(.saveRecipe(id: id1))
        wait("the recipe") { p.events.contains { if case .recipes(let r) = $0 { r.first?.name == "Đổi sang nền tối" } else { false } } }
        p.client.send(.history)
        var id = ""
        wait("the history") { p.events.contains { if case .history(let h) = $0, let f = h.first { id = f.id; return f.task == "Đổi sang nền tối" && f.steps == nil } else { return false } } }
        p.client.send(.run(id: id))
        wait("its steps") { p.events.contains { if case .run(let r) = $0 { r.steps?.count == 3 } else { false } } }
        XCTAssertFalse(p.events.contains { if case .thumb = $0 { true } else { false } }, "only when asked for")
        p.client.send(.thumb(id: id))
        wait("its picture") { p.events.contains { if case .thumb(id, let d?) = $0 { d.count > 500 && d.count < 40_000 } else { false } } }
        p.client.send(.thumb(id: "none"))
        wait("no picture") { p.events.contains(.thumb(id: "none", nil)) }
        p.client.send(.recipe(name: "Gửi báo giá mới nhất"))
        wait("the recipe's card") { p.holds.count == 1 }
    }
}
