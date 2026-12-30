import Foundation
import Network
import OxidiveLink

/// Of sound as it comes in, in dB below full scale.
struct Loudness {
    private var most = 0.0, squares = 0.0, samples = 0
    var peak: Double { Self.db(most) }
    var average: Double { samples == 0 ? -96 : Self.db((squares / Double(samples)).squareRoot()) }
    /// A microphone in the quietest room is louder than this.
    var silent: Bool { peak < -75 }

    mutating func add(_ pcm: Data) {
        pcm.withUnsafeBytes { raw in
            for i in 0..<raw.count / 2 {
                let v = Double(Int16(littleEndian: raw.loadUnaligned(fromByteOffset: i * 2, as: Int16.self))) / 32768
                most = max(most, abs(v))
                squares += v * v
            }
            samples += raw.count / 2
        }
    }
    private static func db(_ v: Double) -> Double { v <= 0 ? -96 : max(-96, 20 * log10(v)) }
}

/// The Mac's side of the link: lets paired phones in, passes on what they may
/// ask for, and shows them what the host reports.
public final class Gateway {
    public struct Config {
        /// This Mac's own addresses to listen on; nothing else is opened.
        public var hosts: [String]
        /// 0 picks a free port (tests).
        public var port: UInt16 = 47600
        public var folder: StateFolder
        /// How long the person has to answer the pairing question.
        public var askFor = PairingLink.lifetime
        /// A phone says something every 3 s at least. After so long without a
        /// word it is gone, though the network may not know for minutes.
        public var silence = 10.0
        /// How long a connection has to prove whose it is.
        public var proveIn = 5.0
        /// Unproven connections at once: from one address, and from all. A
        /// phone tries every address of this Mac at the same time, and must
        /// not push out its own tries.
        public var perAddress = 8, strangers = 32
        /// One object per event for measurements. Never a secret, and never
        /// what was said or typed.
        public var log: (([String: Any]) -> Void)?
        /// Seconds that never go back; tests turn it by hand.
        public var clock: () -> Double = { Double(DispatchTime.now().uptimeNanoseconds) / 1e9 }
        /// The time of day, as it has to hold across a restart.
        public var now: () -> Date = Date.init
        public init(hosts: [String], folder: StateFolder) { self.hosts = hosts; self.folder = folder }
    }

    private struct Serving: Codable { var mac: String; var addresses: [Address]; var fingerprint: Data; var pid: Int32 }

    private final class Peer {
        let wire: Wire
        /// This Mac's address it came in by, and its own.
        let host: String, from: String
        let came = DispatchTime.now().uptimeNanoseconds
        let nonce = randomToken(bytes: 32)
        var phone: Phone?
        var heardAt = 0.0
        /// The person at the Mac is being asked about it.
        var asking = false
        /// It shows by itself that the pictures were stopped, and asks for them.
        var asks = false
        /// A person made this connection, as far as can be told; it has said what it wants to see.
        var fresh = false, looked = false
        /// It was turned away; nothing it sent before counts any more.
        var over = false
        var viewing = Viewing.small
        var listening = false
        /// Pictures sent and not yet seen, and whether a newer one waits.
        var pace = Pace()
        var owed = false
        var sent = 0, skipped = 0
        /// It shows video; it has nothing to build on; a picture was asked for, true for a whole one.
        var decodes = false, lost = true, asked: Bool?
        /// The part it looks at closely; whether a newer one waits, one is being made, and when the last one was begun.
        var part: Area?, partOwed = false, making = false, partWaits = false, partAt = -Double.infinity
        /// When the last whole one went, and whether the next is held back for parts.
        var wholeAt = -Double.infinity, holds = false
        /// The last whole picture it was sent.
        var whole: UInt32?
        var turn: (id: UInt32, next: UInt32, chunks: Int, gaps: Int, bytes: Int, began: Date)?
        var heard = Loudness(), mic: MicKind?
        /// Sound it may still send: as fast as one speaks, and some at once
        /// after a pause in the network.
        var sound = (left: Double(Gateway.burst), at: 0.0)
        init(_ w: Wire, host: String, from: String) { (wire, self.host, self.from) = (w, host, from) }
    }

    private let cfg: Config
    private let queue = DispatchQueue(label: "oxidive.gateway", qos: .userInitiated)
    /// Where connections knock. Each one then has a queue of its own, on which
    /// it is read and its proof checked: what strangers send never holds up
    /// `queue`, and with it a paired phone's Stop.
    private let door = DispatchQueue(label: "oxidive.gateway.door")
    private let inQueue = DispatchSpecificKey<Bool>()
    /// Kept until this is gone: a late packet must still find it.
    private let host: GatewayHost
    private let identity: MacIdentity
    private let store: PhoneStore
    private let codes: PairingCode
    private var listeners: [String: NWListener] = [:]
    private var bound: [Address] = []
    /// The addresses that may be open; one that opens late, after it was
    /// turned off, is closed again.
    private var wanted: Set<String> = []
    /// Removed since this began, also when the file could not be written.
    private var removed: Set<String> = []
    /// Where paired phones came from: strangers do not push these out.
    private var friends: Set<String> = []
    private var wasLocked = false
    /// How often the pictures were stopped at the Mac, and after which stop
    /// each phone's person asked for them again. Kept in a file: a restart or
    /// an update does not bring back what somebody stopped.
    private struct Stops: Codable {
        var count = 0, asked: [String: Int] = [:], last: Date?
        /// Stopped twice in a short time: only someone at the Mac brings them back.
        var held = false
    }
    private var stops: Stops
    private static let stopsFile = "stopped.json"
    /// A second stop within this time says that asking is not enough.
    private static let twice = 300.0
    /// When each phone last left in good order.
    private var leftAt: [String: Double] = [:]
    /// A phone that comes back by itself tries at once, a person needs longer.
    private static let byHand = 2.0
    private var logged: [String: Double] = [:]
    private var peers: [ObjectIdentifier: Peer] = [:]
    private var timers: [DispatchSourceTimer] = []
    private var stopped = false
    private var hand: Hand
    private var controller: Peer?
    /// The phone that spoke last: replies are heard there.
    private weak var talker: Peer?
    private var presence = Presence()
    private var frame: UInt32 = 0
    private var picture: Packet?
    /// When it came.
    private var changedAt = -Double.infinity
    private var video = false
    /// The one phone that gets video. With more of them each gets JPEGs at its own speed.
    private weak var streaming: Peer?
    private var utterance: UInt32 = 0, chunk: UInt32 = 0
    /// What a phone that connects now needs to see of the task.
    private var story: [MacEvent] = []
    private var card: Hold?

    /// PCM16 mono 16 kHz.
    private static let perSecond = 32000, burst = 15 * perSecond
    /// Nobody speaks one sentence for longer.
    private static let longest = 300 * perSecond

    public var addresses: [Address] { sync { bound } }

    public init(_ cfg: Config, host: GatewayHost) throws {
        self.cfg = cfg
        self.host = host
        hand = Hand(host.hand)
        try cfg.folder.check()
        identity = try MacIdentity(folder: cfg.folder)
        store = PhoneStore(folder: cfg.folder)
        codes = PairingCode(folder: cfg.folder)
        queue.setSpecific(key: inQueue, value: true)
        wasLocked = host.info.locked
        // One that cannot be read was a stop all the same.
        stops = cfg.folder.read(Self.stopsFile) ?? (cfg.folder.has(Self.stopsFile) ? Stops(count: 1) : Stops())
    }

    private func sync<T>(_ f: () throws -> T) rethrows -> T {
        try DispatchQueue.getSpecific(key: inQueue) == true ? f() : queue.sync(execute: f)
    }

    /// Returns once every address is listening.
    public func start() throws {
        guard !cfg.hosts.isEmpty else { throw POSIXError(.EADDRNOTAVAIL) }
        try listen(on: cfg.hosts)
    }

    /// Closes every other address, and the connections that came in by it,
    /// before it returns. Opens nothing.
    public func keep(only hosts: [String]) {
        sync {
            wanted = Set(hosts)
            let gone = listeners.filter { !wanted.contains($0.key) }
            for (h, l) in gone { l.cancel(); listeners[h] = nil }
            bound.removeAll { !wanted.contains($0.host) }
            for p in Array(peers.values) where !wanted.contains(p.host) { p.wire.close(nil) }
            guard !gone.isEmpty else { return }
            if bound.isEmpty { cfg.folder.remove("serving.json") }
            tellInfo()
        }
    }

    /// Opens what is new and closes what is gone; phones on an address that
    /// stays are not disturbed. Not to be called on the gateway's queue.
    public func listen(on hosts: [String]) throws {
        keep(only: hosts)
        guard !hosts.isEmpty else { return }
        let own = Set(Interfaces.ipv4().map(\.ip))
        guard hosts.allSatisfy(own.contains) else { throw POSIXError(.EADDRNOTAVAIL) }
        let have = sync { Set(listeners.keys) }
        // One address that does not open must not keep the others from working.
        var failed: Error?
        let new = hosts.contains { !have.contains($0) }
        for host in hosts where !have.contains(host) {
            do { try open(host) } catch { failed = failed ?? error }
        }
        try sync {
            guard !stopped else { return }
            if timers.isEmpty { every(1) { [weak self] in self?.dropRevoked() }; every(0.25) { [weak self] in self?.look() } }
            bound.sort { hosts.firstIndex(of: $0.host) ?? hosts.count < hosts.firstIndex(of: $1.host) ?? hosts.count }
            try cfg.folder.write(Serving(mac: host.info.name, addresses: bound, fingerprint: identity.fingerprint, pid: getpid()), "serving.json")
            infoChanged()
        }
        // Asked again whenever the network says something: only news is worth a line.
        if new { cfg.log?(["ev": "listening", "on": addresses.map(\.description)]) }
        if let failed { throw failed }
    }

    private func open(_ host: String) throws {
        let p = try PinnedTLS.server(identity: identity.identity)
        p.requiredLocalEndpoint = .hostPort(host: .init(host), port: .init(rawValue: cfg.port)!)
        p.allowLocalEndpointReuse = true
        let l = try NWListener(using: p)
        let up = DispatchSemaphore(value: 0)
        var failure: Error?
        l.stateUpdateHandler = { s in
            switch s {
            case .ready: up.signal()
            case .failed(let e), .waiting(let e): failure = e; up.signal()
            default: break
            }
        }
        l.newConnectionHandler = { [weak self] c in
            guard let self else { return c.cancel() }
            sync { self.accept(c, on: host) }
        }
        l.start(queue: door)
        guard up.wait(timeout: .now() + 5) == .success else { l.cancel(); throw POSIXError(.ETIMEDOUT) }
        if let failure { l.cancel(); throw failure }
        // One that fails later is forgotten, so that the next `listen` opens it again.
        l.stateUpdateHandler = { [weak self, weak l] s in
            guard case .failed = s, let self, let l else { return }
            sync {
                guard self.listeners[host] === l else { return }
                l.cancel()
                self.listeners[host] = nil
                self.bound.removeAll { $0.host == host }
            }
        }
        sync {
            // Turned off while it was opening.
            guard !stopped, wanted.contains(host) else { return l.cancel() }
            listeners[host] = l
            bound.append(Address(host: host, port: l.port!.rawValue))
        }
    }

    public func stop() {
        sync {
            guard !stopped else { return }
            stopped = true
            timers.forEach { $0.cancel() }
            listeners.values.forEach { $0.cancel() }
            Array(peers.values).forEach { $0.wire.close(nil) }
            picture = nil
        }
        cfg.folder.remove("serving.json")
    }

    public func pairingLink(now: Date = Date()) throws -> PairingLink {
        PairingLink(mac: host.info.name, addresses: addresses, fingerprint: identity.fingerprint, code: try codes.make(now: now))
    }

    /// The same from another process, for the gateway that runs on this folder now.
    public static func pairingLink(_ folder: StateFolder, now: Date = Date()) throws -> PairingLink? {
        guard let s: Serving = folder.read("serving.json"), kill(s.pid, 0) == 0 else { return nil }
        return PairingLink(mac: s.mac, addresses: s.addresses, fingerprint: s.fingerprint, code: try PairingCode(folder: folder).make(now: now))
    }

    // MARK: from the host, on any thread

    /// Tells every phone, and remembers it for those that connect later.
    public func tell(_ e: MacEvent) { queue.async { self.remember(e); self.all(e) } }

    /// Something in the host's `info` changed.
    public func infoChanged() { queue.async { self.tellInfo() } }

    /// Removes a phone. It is cut off when this returns, and stays out while
    /// this gateway runs even if the list could not be written (it throws then).
    public func revoke(_ id: String) throws {
        try sync {
            removed.insert(id)
            for p in Array(peers.values) where p.phone?.id == id { refuse(.revoked, p) }
            try store.revoke(id)
        }
    }

    /// A new picture of the screen, only when it changed.
    public func show(jpeg: Data, at: Date = Date()) {
        queue.async { [self] in
            // Late, from before the video began or the Mac was locked.
            guard streaming == nil, !wasLocked, !host.info.locked else { return }
            frame &+= 1
            changedAt = clock
            picture = .frame(seq: frame, sentAt: UInt64(at.timeIntervalSince1970 * 1000), jpeg: jpeg)
            for p in peers.values where sees(p) { p.partOwed = p.part != nil; offer(p); offerPart(p) }
        }
    }

    /// Somebody at the Mac stopped the recording: macOS has a menu for it. For
    /// every phone it stays off until its person asks for it, also when the
    /// phone connects anew. Not for a recording that failed by itself.
    public func picturesStopped() {
        queue.async { [self] in
            let now = cfg.now()
            // Either way: the clock of the Mac may have been set back.
            let second = stops.last.map { abs(now.timeIntervalSince($0)) < Self.twice } ?? false
            stops.count += 1
            (stops.last, stops.held) = (now, stops.held || second)
            keepStops()
            picture = nil
            cfg.log?(["ev": "stopped", "reason": stops.held ? "until allowed at the Mac" : ""])
            if stops.held { host.picturesHeld(true) }
            for p in peers.values { p.fresh = false }
            // Nobody presses what they cannot see.
            giveBack(finished: false)
            tellInfo()
            presenceChanged()
            for p in peers.values where p.phone != nil && p.looked && !p.asks { send(.notice(whyShut), p) }
        }
    }

    /// Nobody gets pictures until someone at the Mac allows them.
    public var held: Bool { sync { stops.held } }

    /// Someone at the Mac allows pictures again, after which phones that look get them at once.
    public func allowPictures() {
        queue.async { [self] in
            guard stops.held else { return }
            stops = Stops()
            keepStops()
            picture = nil
            cfg.log?(["ev": "allowed"])
            var back: [Phone] = []
            for p in peers.values where sees(p) { if let ph = p.phone, !back.contains(ph) { back.append(ph) } }
            host.picturesHeld(false)
            host.picturesAgain(for: back)
            tellInfo()
            presenceChanged()
        }
    }

    private func keepStops() {
        guard stops.count > 0 else { return cfg.folder.remove(Self.stopsFile) }
        do { try cfg.folder.write(stops, Self.stopsFile) } catch { cfg.log?(["ev": "stop not kept"]) }
    }
    private var whyShut: String { stops.held ? host.whyHeld : host.whyStopped }

    /// Whether the host can give video at all. JPEG until it says so.
    public func offersVideo(_ on: Bool) { queue.async { self.video = on; self.presenceChanged() } }

    /// What `nextPicture` asked for. Each one counts: the next builds on it.
    public func show(video f: VideoFrame, at: Date = Date()) {
        queue.async { [self] in
            guard let p = streaming, !wasLocked, !host.info.locked else { return }
            p.asked = nil
            if f.key { p.lost = false }
            if !p.lost {
                frame &+= 1
                p.pace.sent(frame, at: clock)
                p.sent += 1
                p.wire.send(.video(seq: frame, sentAt: UInt64(at.timeIntervalSince1970 * 1000), f))
            }
            ask(p)
        }
    }

    /// Whether the phone that gave the task is there to be spoken to.
    public var canSpeak: Bool { sync { talker?.phone != nil } }
    public func beginReply() { queue.async { self.utterance += 1; self.chunk = 0 } }
    /// PCM16 mono 24 kHz.
    public func reply(_ pcm: Data) {
        queue.async { [self] in
            talker?.wire.send(.voice(utterance: utterance, seq: chunk, pcm: pcm))
            chunk += 1
        }
    }
    public func reply(text: String) { queue.async { if let t = self.talker { self.send(.say(text), t) } } }

    /// Takes the mouse and keyboard back from the phone.
    public func endControl() { queue.async { self.giveBack(finished: true) } }
    /// The same, done when it returns.
    public func endControlNow() { sync { giveBack(finished: false) } }

    // MARK: connections

    private var info: MacInfo { var i = host.info; i.addresses = bound; return i }
    private func told(_ i: MacInfo, _ p: Peer) -> MacInfo {
        var i = i
        i.stopped = isShut(p) ? true : nil
        i.held = stops.held ? true : nil
        return i
    }

    /// The pictures were stopped, and this phone's person has not asked since.
    private func isShut(_ p: Peer) -> Bool {
        guard stops.count > 0, let id = p.phone?.id else { return false }
        return stops.held || stops.asked[id] != stops.count
    }
    private func sees(_ p: Peer) -> Bool { p.phone != nil && p.viewing != .none && !isShut(p) }

    private func again(_ p: Peer) {
        guard let ph = p.phone, isShut(p) else { return }
        guard !stops.held, !wasLocked, !host.info.locked else { return send(.notice(whyShut), p) }
        // One from before the stop is not shown as if it were now.
        if !peers.values.contains(where: sees) { picture = nil }
        stops.asked[ph.id] = stops.count
        keepStops()
        cfg.log?(["ev": "again", "phone": ph.id])
        host.picturesAgain(for: [ph])
    }

    /// A locked Mac shows nothing and takes nothing but Stop. What phones
    /// want to see is kept, so it goes on by itself once it is unlocked.
    private func tellInfo() {
        let i = info
        for p in peers.values where p.phone != nil { send(.ready(told(i, p)), p) }
        guard i.locked != wasLocked else { return }
        wasLocked = i.locked
        if i.locked {
            giveBack(finished: false)
            for p in peers.values where p.turn != nil { p.turn = nil; host.voice(.drop); send(.heard("", done: true), p) }
            picture = nil
        }
        presenceChanged()
    }

    /// At most once a second for each kind: strangers do not fill the log.
    private func logOnce(_ what: String, _ e: [String: Any]) {
        guard clock - (logged[what] ?? -1) >= 1 else { return }
        logged[what] = clock
        cfg.log?(e)
    }

    private func every(_ s: Double, _ f: @escaping () -> Void) {
        let t = DispatchSource.makeTimerSource(queue: queue)
        t.schedule(deadline: .now() + s, repeating: s, leeway: .milliseconds(5))
        t.setEventHandler(handler: f)
        t.resume()
        timers.append(t)
    }

    /// The address without the interface it was reached by.
    private static func address(_ e: NWEndpoint) -> String {
        guard case .hostPort(let h, _) = e else { return "" }
        return "\(h)".components(separatedBy: "%")[0]
    }

    /// Strangers cannot pile up. One address pushes out only its own; when
    /// all places are taken, whoever holds the most of them gives one up.
    private func makeRoom(for from: String) {
        let all = peers.values.filter { $0.phone == nil && !$0.asking }.sorted { $0.came < $1.came }
        let same = all.filter { $0.from == from }
        if same.count >= cfg.perAddress { return same[0].wire.close(nil) }
        guard all.count >= cfg.strangers else { return }
        let others = Dictionary(grouping: all.filter { !friends.contains($0.from) }, by: \.from)
        let most = others.values.map(\.count).max()
        (all.first { others[$0.from].map { $0.count == most } ?? false } ?? all[0]).wire.close(nil)
    }

    private func accept(_ c: NWConnection, on host: String) {
        let from = Self.address(c.endpoint)
        guard !stopped, wanted.contains(host) else { return c.cancel() }
        makeRoom(for: from)
        let own = DispatchQueue(label: "oxidive.gateway.phone", qos: .userInitiated)
        let w = Wire(c, queue: own, limit: 4096)
        logOnce("reached", ["ev": "reached"])
        let p = Peer(w, host: host, from: from)
        peers[ObjectIdentifier(p)] = p
        w.onClose = { [weak self, weak w] _ in
            let byPhone = w?.left ?? false
            self?.sync {
                if byPhone, let self, let id = p.phone?.id { self.leftAt[id] = self.clock }
                self?.left(p)
            }
        }
        // Waits for its turn on `queue`, so nobody can queue up work there.
        w.onPacket = { [weak self, weak p] in if let self, let p { self.read($0, p) } }
        c.stateUpdateHandler = { [weak w, weak self, weak p] s in
            switch s {
            case .ready:
                w?.read()
                if let p { self?.send(.hello(version: LinkVersion.current, nonce: p.nonce), p) }
            case .failed(let e): w?.close(e)
            default: break
            }
        }
        c.start(queue: own)
        queue.asyncAfter(deadline: .now() + cfg.proveIn) { [weak p] in if let p, p.phone == nil, !p.asking { p.wire.close(nil) } }
    }

    private func left(_ p: Peer) {
        peers[ObjectIdentifier(p)] = nil
        if p.asking { p.asking = false; host.confirmOver() }
        letGo(p)
    }

    /// From now on it is nobody: it holds nothing and is shown nothing.
    private func letGo(_ p: Peer) {
        // First of all nothing may stay pressed.
        if controller === p { giveBack(finished: false) }
        if p.turn != nil { ended("cut off", p); p.turn = nil; host.voice(.drop) }
        if let ph = p.phone { cfg.log?(["ev": "left", "phone": ph.id, "frames_sent": p.sent, "frames_skipped": p.skipped]) }
        p.phone = nil
        presenceChanged()
    }

    private func presenceChanged() {
        var now = Presence()
        for p in peers.values.sorted(by: { ($0.phone?.id ?? "") < ($1.phone?.id ?? "") }) {
            guard let ph = p.phone else { continue }
            now.phones.append(ph)
            now.listening = now.listening || p.listening
            guard sees(p) else { continue }
            now.viewing = max(now.viewing, p.viewing)
            now.closer = now.closer || p.part != nil
            // One screen is recorded for all: the weakest network decides.
            now.grade = max(now.grade, p.pace.grade)
        }
        if wasLocked { (now.viewing, now.grade, now.listening, now.closer) = (.none, Grade(), false, false) }
        let watching = wasLocked ? [] : peers.values.filter(sees)
        // A part goes with JPEGs: both are cut from the same picture.
        let one = video && !now.closer && watching.count == 1 && watching[0].decodes ? watching[0] : nil
        now.video = one != nil
        let begins = one != nil && one !== streaming
        if begins { picture = nil }
        streaming = one
        if now != presence { presence = now; host.presence(now) }
        if begins, let one { (one.lost, one.asked, one.owed) = (true, nil, false); ask(one) }
    }

    private func send(_ e: MacEvent, _ p: Peer) { p.wire.send(.json(e.json())) }
    private func all(_ e: MacEvent) { for p in peers.values where p.phone != nil { send(e, p) } }

    private func refuse(_ r: Refusal, _ p: Peer) {
        logOnce("refused \(r.rawValue)", ["ev": "refused", "reason": r.rawValue])
        // Whatever it held is let go now, not when the network has closed.
        letGo(p)
        p.over = true
        p.wire.close(after: .json(MacEvent.refused(r).json()))
        // One that does not read would keep the connection open.
        queue.asyncAfter(deadline: .now() + 2) { p.wire.close(nil) }
    }

    /// What a packet asks for, worked out on its connection's own queue.
    private enum Asked {
        case command(PhoneCommand), mic(turn: UInt32, seq: UInt32, pcm: Data)
        case pair(name: String, key: String, pub: Data, code: String), known(Phone)
        case no(Refusal), hangUp
    }

    private func read(_ packet: Packet, _ p: Peer) {
        let a: Asked
        switch packet {
        case .json(let d):
            if let c = try? PhoneCommand(json: d) { a = c.isIntroduction ? proof(c, p.nonce) : .command(c) } else { a = .no(.badMessage) }
        case .mic(let turn, let seq, let pcm): a = pcm.count <= 32000 ? .mic(turn: turn, seq: seq, pcm: pcm) : .no(.badMessage)
        case .frame, .part, .video, .voice: a = .no(.badMessage)
        }
        sync { got(a, p) }
    }

    private func proof(_ c: PhoneCommand, _ nonce: String) -> Asked {
        switch c {
        case .pair(let version, let code, let name, let key, let sig):
            guard LinkVersion.fits(version) else { return .no(.version) }
            // The signature first: a bad one must not use up the code.
            guard let pub = Data(base64URL: key), PhoneKey.check(sig: sig, publicKey: pub, nonce: nonce, fingerprint: identity.fingerprint, subject: key) else { return .no(.badSignature) }
            return .pair(name: name, key: key, pub: pub, code: code)
        case .auth(let version, let id, let sig):
            guard LinkVersion.fits(version) else { return .no(.version) }
            // Unreadable is not the same as removed: the phone would forget this Mac.
            guard let known = store.known else { return .hangUp }
            guard let ph = known.first(where: { $0.id == id }) else { return .no(.revoked) }
            guard PhoneKey.check(sig: sig, publicKey: ph.key, nonce: nonce, fingerprint: identity.fingerprint, subject: id) else { return .no(.badSignature) }
            return .known(ph)
        default: return .no(.badMessage)
        }
    }

    private func got(_ a: Asked, _ p: Peer) {
        // Closed or refused while it waited for its turn.
        guard peers[ObjectIdentifier(p)] === p, !p.over else { return }
        p.heardAt = clock
        switch a {
        case .no(let r): refuse(r, p)
        case .hangUp: p.wire.close(nil)
        case .command(let c):
            guard p.phone != nil else { return refuse(.badMessage, p) }
            obey(c, p)
        case .mic(let turn, let seq, let pcm):
            guard p.phone != nil else { return refuse(.badMessage, p) }
            heard(turn, seq, pcm, p)
        case .pair, .known:
            guard p.phone == nil, !p.asking else { return refuse(.badMessage, p) }
            introduced(a, p)
        }
    }

    private func heard(_ turn: UInt32, _ seq: UInt32, _ pcm: Data, _ p: Peer) {
        p.sound = (min(Double(Self.burst), p.sound.left + (clock - p.sound.at) * Double(Self.perSecond) * 1.25), clock)
        guard var t = p.turn, t.id == turn else { return }
        if seq != t.next { t.gaps += 1 }
        t.next = seq &+ 1
        // Too much, or faster than anyone speaks: it counts as lost.
        if Double(pcm.count) <= p.sound.left, t.bytes + pcm.count <= Self.longest {
            p.sound.left -= Double(pcm.count)
            t.chunks += 1
            t.bytes += pcm.count
            p.heard.add(pcm)
            host.voice(.sound(pcm))
        }
        p.turn = t
    }

    private func introduced(_ a: Asked, _ p: Peer) {
        switch a {
        case .pair(let name, let key, let pub, let code):
            do { if let r = try codes.spend(code) { return refuse(r, p) } } catch { return p.wire.close(error) }
            p.asking = true
            send(.confirm, p)
            host.confirm(name: name, digits: pairingDigits(nonce: p.nonce, fingerprint: identity.fingerprint, phoneKey: key)) { [weak self, weak p] yes in
                self?.queue.async { if let p { self?.answered(yes, name, pub, p) } }
            }
            queue.asyncAfter(deadline: .now() + cfg.askFor) { [weak self, weak p] in
                guard let self, let p, p.asking else { return }
                host.confirmOver()
                answered(false, name, pub, p)
            }
        case .known(let ph):
            guard !removed.contains(ph.id) else { return refuse(.revoked, p) }
            letIn(ph, p)
        default: refuse(.badMessage, p)
        }
    }

    private func answered(_ yes: Bool, _ name: String, _ key: Data, _ p: Peer) {
        guard p.asking else { return }
        p.asking = false
        guard yes else { return refuse(.denied, p) }
        do {
            let ph = try store.add(name: name, key: key)
            send(.paired(phone: ph.id), p)
            p.fresh = true
            letIn(ph, p)
        } catch { p.wire.close(error) }
    }

    private func letIn(_ ph: Phone, _ p: Peer) {
        p.phone = ph
        // The question at the Mac may have taken two minutes.
        p.heardAt = clock
        p.wire.limit = 64 * 1024
        friends.insert(p.from)
        if let t = leftAt.removeValue(forKey: ph.id), clock - t > Self.byHand { p.fresh = true }
        cfg.log?(["ev": "joined", "phone": ph.id, "at": p.wire.connection.currentPath?.localEndpoint?.debugDescription ?? ""])
        send(.ready(told(info, p)), p)
        story.forEach { send($0, p) }
        offer(p)
        presenceChanged()
    }

    private func dropRevoked() {
        guard !peers.isEmpty, let known = store.known.map({ Set($0.map(\.id)) }) else { return }
        for p in peers.values { if let ph = p.phone, !known.contains(ph.id) { refuse(.revoked, p) } }
    }

    // MARK: what phones ask for

    /// What a phone may still do while the Mac is locked: stop, say no, look
    /// at earlier tasks, and say what it wants to see later.
    private static func whileLocked(_ c: PhoneCommand) -> Bool {
        switch c {
        case .stop, .hold(_, go: false), .listening, .voiceEnd, .voiceDrop, .view, .closer, .mic, .again(now: false), .seen, .decodes, .control(on: false), .history, .run, .thumb, .recipes, .ping: true
        default: false
        }
    }

    private func obey(_ c: PhoneCommand, _ p: Peer) {
        if wasLocked || host.info.locked, !Self.whileLocked(c) {
            switch c {
            // What was on its way is not an error.
            case .move, .click, .grab, .drop, .scroll, .key, .type: return
            case .control: send(.control(false, x: 0, y: 0), p)
            case .voiceStart: send(.heard("", done: true), p)
            // Its button is as it was.
            case .again: send(.ready(told(info, p)), p)
            default: break
            }
            return send(.notice(host.whyLocked), p)
        }
        switch c {
        case .hold(let id, _):
            // Too late or not this card: say so to this phone, change nothing.
            guard let h = card, h.id == id else { return send(.holdOver(id: id), p) }
            // One answer; a second tap finds no card.
            card = nil
            remember(.holdOver(id: id))
            all(.holdOver(id: id))
            host.obey(c) { [weak self, weak p] e in self?.queue.async { if let p { self?.send(e, p) } } }
        case .listening(let on):
            p.listening = on
            presenceChanged()
        case .voiceStart(let turn):
            // One voice at a time.
            guard !peers.values.contains(where: { $0.turn != nil && $0 !== p }) else { return send(.heard("", done: true), p) }
            if p.turn != nil { ended("cut off", p); host.voice(.drop) }
            p.turn = (turn, 0, 0, 0, 0, Date())
            (p.heard, p.mic) = (Loudness(), nil)
            talker = p
            host.voice(.begin)
        case .voiceEnd(let turn, let chunks):
            // Not listened to, so there is nothing to wait for.
            guard let t = p.turn, t.id == turn else { return send(.heard("", done: true), p) }
            ended(t.bytes < 8000 ? "too short" : p.heard.silent ? "silent" : "sent", p)
            p.turn = nil
            let lost = max(0, chunks.subtractingReportingOverflow(t.chunks).partialValue)
            cfg.log?(["ev": "voice", "turn": turn, "sent": chunks, "got": t.chunks, "lost": lost, "gaps": t.gaps, "audio_secs": Double(t.bytes) / 32000, "wall_secs": Date().timeIntervalSince(t.began)])
            send(.voiceGot(turn: turn, chunks: t.chunks, lost: lost), p)
            // Under a quarter of a second is a slip of the finger.
            host.voice(t.bytes >= 8000 ? .end : .drop)
        case .voiceDrop(let turn):
            guard p.turn?.id == turn else { return }
            ended("taken back", p)
            p.turn = nil
            host.voice(.drop)
        case .view(let v):
            p.viewing = v
            // An older phone has no button: opening the app again is its way
            // to ask, coming back after a drop is not.
            if !p.looked, !p.asks, isShut(p) { if p.fresh { again(p) } else { send(.notice(whyShut), p) } }
            p.looked = true
            presenceChanged()
            if v != .none { offer(p); offerPart(p) }
        case .closer(let a):
            (p.part, p.partOwed) = (a, a != nil)
            presenceChanged()
            offerPart(p)
        case .again(let now):
            p.asks = true
            guard now else { break }
            again(p)
            send(.ready(told(info, p)), p)
            presenceChanged()
            offer(p)
            offerPart(p)
        case .mic(let k): if p.turn != nil { p.mic = k }
        case .seen(let n):
            paced(p) { $0.seen(n, at: clock) }
            if p.owed || p === streaming { offer(p) }
            offerPart(p)
        case .decodes(let on):
            (p.decodes, p.lost) = (on, true)
            presenceChanged()
            if p === streaming { ask(p) }
        case .control(let on):
            if on { take(p) } else if controller === p { giveBack(finished: true) } else { send(.control(false, x: 0, y: 0), p) }
        case .move, .click, .grab, .drop, .scroll, .key, .type:
            // One that lost control a moment ago is not an error.
            if controller === p { hand.obey(c) }
        case .ping: send(.pong, p)
        case .pair, .auth: break
        default:
            switch c {
            case .start, .correct, .say, .recipe, .undo: talker = p
            default: break
            }
            host.obey(c) { [weak self, weak p] e in self?.queue.async { if let p { self?.send(e, p) } } }
        }
    }

    private func take(_ p: Peer) {
        guard host.info.control, !isShut(p) else {
            send(.control(false, x: 0, y: 0), p)
            if isShut(p), !p.asks { send(.notice(whyShut), p) }
            return
        }
        if let c = controller, c !== p {
            hand.release()
            send(.control(false, x: 0, y: 0), c)
        }
        controller = p
        host.control(by: p.phone, finished: false)
        let at = host.hand.pointer
        send(.control(true, x: at.x, y: at.y), p)
    }

    private func giveBack(finished: Bool) {
        guard let p = controller else { return }
        controller = nil
        hand.release()
        send(.control(false, x: 0, y: 0), p)
        host.control(by: nil, finished: finished)
    }

    // MARK: what phones see

    private func remember(_ e: MacEvent) {
        func replace(_ same: (MacEvent) -> Bool) { story.removeAll(where: same); story.append(e) }
        switch e {
        case .task: story = [e]; card = nil
        case .state: replace { if case .state = $0 { true } else { false } }
        case .heard: replace { if case .heard = $0 { true } else { false } }
        case .plan: replace { if case .plan = $0 { true } else { false } }
        case .saying: replace { if case .saying = $0 { true } else { false } }
        case .step:
            story.append(e)
            // A task without an end must not grow without one.
            let steps = story.indices.filter { if case .step = story[$0] { true } else { false } }
            if steps.count > 200 { story.remove(at: steps[0]) }
        case .hold(let h): card = h; replace { if case .hold = $0 { true } else { false } }
        case .holdOver(let id):
            if card?.id == id { card = nil }
            story.removeAll { if case .hold(let h) = $0 { h.id == id } else { false } }
        case .done:
            card = nil
            replace { switch $0 { case .done, .hold: true; default: false } }
        default: break
        }
    }

    private var clock: Double { cfg.clock() }

    private func look() {
        let now = clock
        for p in Array(peers.values) where p.phone != nil && now - p.heardAt > cfg.silence {
            cfg.log?(["ev": "silent", "phone": p.phone?.id ?? ""])
            p.wire.close(nil)
        }
        for p in peers.values where sees(p) { paced(p) { $0.look(at: clock) } }
    }

    /// The phone is told when its pictures are less sharp for lack of bandwidth, and when they are sharp again.
    private func paced(_ p: Peer, _ f: (inout Pace) -> Void) {
        let was = p.pace.grade
        f(&p.pace)
        let now = p.pace.grade
        if let soft = p.pace.news(at: clock) { send(.weak(soft), p) }
        guard now != was else { return }
        cfg.log?(["ev": "grade", "phone": p.phone?.id ?? "", "level": now.level, "took_ms": p.pace.why.took, "waiting": p.pace.why.waiting])
        presenceChanged()
    }

    /// Two pictures on the way at most, one on a weak network; the newest goes as soon as one is seen.
    private func offer(_ p: Peer) {
        if p === streaming { return ask(p) }
        guard sees(p), let picture, case .frame(let n, _, _) = picture else { return }
        guard p.whole != n else { p.owed = false; return }
        guard p.pace.room else {
            if p.owed { p.skipped += 1 }
            p.owed = true
            return
        }
        let early = p.wholeAt + Self.wholeEvery - clock
        if early > 0, p.part != nil, !p.pace.slow, clock - p.partAt < 0.5 {
            p.owed = true
            if !p.holds {
                p.holds = true
                queue.asyncAfter(deadline: .now() + early) { [weak self, weak p] in
                    guard let self, let p else { return }
                    p.holds = false
                    if p.owed { self.offer(p) }
                    self.offerPart(p)
                }
            }
            return
        }
        p.owed = false
        p.whole = n
        p.wholeAt = clock
        p.pace.sent(n, at: clock)
        p.sent += 1
        p.wire.send(picture)
    }

    /// No more than four parts a second. While they come, whole pictures wait
    /// for this long as well: both together are no more than those alone were.
    private static let partEvery = 0.25, wholeEvery = 0.2
    /// On a slow network a part waits until nothing has moved for this long.
    private static let still = 0.7

    /// The part a phone looks at closely, in the same room on the network and
    /// never at the cost of the whole picture. Made one at a time.
    private func offerPart(_ p: Peer) {
        guard p.part != nil, p.partOwed, !p.making, !p.partWaits else { return }
        // Checked again then: until that moment much may have changed.
        let wait = max(p.partAt + Self.partEvery, p.pace.slow ? changedAt + Self.still : 0) - clock
        guard wait <= 0 else {
            p.partWaits = true
            return queue.asyncAfter(deadline: .now() + wait) { [weak self, weak p] in
                guard let self, let p else { return }
                p.partWaits = false
                self.offerPart(p)
            }
        }
        guard let a = p.part, mayGetPart(p), let picture, case .frame(let n, _, let whole) = picture else { return }
        p.making = true
        p.partOwed = false
        // From when it is made, which is what costs: many are never sent.
        p.partAt = clock
        host.part(a, p.pace.grade, most: whole.count) { [weak self, weak p] d in
            self?.queue.async {
                guard let self, let p else { return }
                p.making = false
                // Meanwhile it may have moved on, the Mac was locked, or a
                // newer picture took the room.
                if let d, d.count <= whole.count, p.part == a, self.mayGetPart(p), !p.pace.slow || self.changedAt + Self.still <= self.clock {
                    self.frame &+= 1
                    p.pace.sent(self.frame, at: self.clock)
                    p.wire.send(.part(seq: self.frame, sentAt: UInt64(Date().timeIntervalSince1970 * 1000), a, jpeg: d))
                } else if d != nil, self.picture.map({ if case .frame(n, _, _) = $0 { false } else { true } }) ?? false {
                    p.partOwed = p.part != nil
                }
                self.offerPart(p)
            }
        }
    }

    private func mayGetPart(_ p: Peer) -> Bool {
        sees(p) && (!p.owed || p.holds) && (p.pace.slow ? p.pace.count == 0 : p.pace.room) && !wasLocked && !host.info.locked
    }

    /// One line for each turn: how much sound, how loud, how it ended. Never the words.
    private func ended(_ how: String, _ p: Peer) {
        guard let t = p.turn else { return }
        cfg.log?(["ev": "turn", "how": how, "secs": Double(t.bytes) / Double(Self.perSecond), "peak": p.heard.peak, "average": p.heard.average, "mic": p.mic?.rawValue ?? "unknown"])
    }

    /// Has the next picture of the video made as soon as there is room for it,
    /// and not before: once made it cannot be left out.
    private func ask(_ p: Peer) {
        if p.lost {
            guard p.asked != true else { return }
        } else {
            guard p.asked == nil, p.pace.room else { return }
        }
        p.asked = p.lost
        host.nextPicture(key: p.lost)
    }
}
