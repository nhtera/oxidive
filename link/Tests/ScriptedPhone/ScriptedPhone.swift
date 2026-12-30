import Foundation
import Network
import OxidiveLink

/// What a test phone keeps of a Mac it was paired with.
public struct PairedMac: Sendable {
    public var mac: String, addresses: [Address], fingerprint: Data, phone: String, key: Data
}

/// A phone for the tests of the Mac's side: it speaks the messages over one
/// real connection, records nothing and shows nothing.
public final class ScriptedPhone {
    public enum Status: Equatable, Sendable { case off, connecting, confirm(digits: String), online(Address), waiting, wrongMac, refused(Refusal) }

    public var onStatus: ((Status) -> Void)?
    public var onPaired: ((PairedMac) -> Void)?
    public var onEvent: ((MacEvent) -> Void)?
    /// Off: it never says that a picture arrived.
    public var says = true
    public var onFrame: ((UInt32, UInt64, Data) -> Void)?
    public var onPart: ((UInt32, UInt64, Area, Data) -> Void)?
    public var onVideo: ((UInt32, UInt64, VideoFrame) -> Void)?
    public var onVoice: ((UInt32, UInt32, Data) -> Void)?

    private let queue: DispatchQueue
    private var me: PairedMac?
    /// Set while it is not paired yet.
    private var code: (code: String, name: String)?
    private var digits = "", wire: Wire?, attempt = 0
    private var status = Status.off { didSet { if status != oldValue { onStatus?(status) } } }

    public init(queue: DispatchQueue = DispatchQueue(label: "scripted.phone")) { self.queue = queue }

    public func pair(_ l: PairingLink, name: String) {
        queue.async {
            self.code = (l.code, name)
            self.me = PairedMac(mac: l.mac, addresses: l.addresses, fingerprint: l.fingerprint, phone: "", key: PhoneKey().raw)
            self.open()
        }
    }
    public func connect(_ mac: PairedMac) { queue.async { (self.code, self.me) = (nil, mac); self.open() } }
    public func disconnect() { queue.async { self.hangUp(); self.me = nil; self.status = .off } }

    public func send(_ c: PhoneCommand, result: ((Bool) -> Void)? = nil) { put(.json(c.json()), result) }
    public func sendRaw(_ json: Data) { put(.json(json), nil) }
    public func sendMic(turn: UInt32, seq: UInt32, pcm: Data, result: ((Bool) -> Void)? = nil) { put(.mic(turn: turn, seq: seq, pcm: pcm), result) }

    private func put(_ p: Packet, _ result: ((Bool) -> Void)?) {
        queue.async {
            guard case .online = self.status, let w = self.wire else { result?(false); return }
            w.send(p)
            result?(true)
        }
    }

    private func hangUp() {
        attempt += 1
        wire?.onClose = nil
        wire?.close(nil)
        wire = nil
    }

    private func open() {
        hangUp()
        guard let me, let a = me.addresses.first else { return }
        let this = attempt
        if status != .waiting { status = .connecting }
        var wrong = false
        let c = NWConnection(host: .init(a.host), port: .init(rawValue: a.port)!, using: PinnedTLS.client(fingerprint: me.fingerprint, queue: queue) { wrong = true })
        let w = Wire(c, queue: queue, limit: 8 << 20)
        wire = w
        w.onPacket = { [weak self] p in if self?.attempt == this { self?.got(p, a) } }
        w.onClose = { [weak self] _ in if self?.attempt == this { self?.lost(.waiting) } }
        c.stateUpdateHandler = { [weak self] s in
            guard let self, self.attempt == this else { return }
            switch s {
            case .ready: w.read(); self.beat(this)
            case .failed, .waiting: self.lost(wrong ? .wrongMac : .waiting)
            default: break
            }
        }
        c.start(queue: queue)
    }

    private func lost(_ s: Status) {
        hangUp()
        status = s
        let this = attempt
        queue.asyncAfter(deadline: .now() + 0.25) { [weak self] in if self?.attempt == this { self?.open() } }
    }

    private func beat(_ this: Int) {
        queue.asyncAfter(deadline: .now() + 2) { [weak self] in
            guard let self, self.attempt == this else { return }
            if case .online = self.status { self.wire?.send(.json(PhoneCommand.ping.json())) }
            self.beat(this)
        }
    }

    private func got(_ p: Packet, _ a: Address) {
        switch p {
        case .frame(let n, let at, let d): onFrame?(n, at, d); if says { wire?.send(.json(PhoneCommand.seen(frame: n).json())) }
        case .part(let n, let at, let a, let d): onPart?(n, at, a, d); wire?.send(.json(PhoneCommand.seen(frame: n).json()))
        case .video(let n, let at, let f): onVideo?(n, at, f); wire?.send(.json(PhoneCommand.seen(frame: n).json()))
        case .voice(let u, let n, let d): onVoice?(u, n, d)
        case .mic: break
        case .json(let d): if let e = try? MacEvent.read(d) { heard(e, a) }
        }
    }

    private func heard(_ e: MacEvent, _ a: Address) {
        guard let m = me, let key = PhoneKey(raw: m.key) else { return }
        switch e {
        case .hello(let version, let nonce):
            guard LinkVersion.fits(version) else { return over(.version) }
            guard let code else { return tell(.auth(version: LinkVersion.current, phone: m.phone, sig: key.sign(nonce: nonce, fingerprint: m.fingerprint, subject: m.phone))) }
            let pub = key.publicKey.base64URL
            digits = pairingDigits(nonce: nonce, fingerprint: m.fingerprint, phoneKey: pub)
            tell(.pair(version: LinkVersion.current, code: code.code, name: code.name, key: pub, sig: key.sign(nonce: nonce, fingerprint: m.fingerprint, subject: pub)))
        case .confirm: status = .confirm(digits: digits)
        case .paired(let id):
            var known = m
            known.phone = id
            (me, code) = (known, nil)
            onPaired?(known)
        case .ready: status = .online(a); onEvent?(e)
        case .refused(let r): over(r)
        case .pong, .unknown: break
        default: onEvent?(e)
        }
    }

    private func tell(_ c: PhoneCommand) { wire?.send(.json(c.json())) }
    private func over(_ r: Refusal) { hangUp(); status = .refused(r) }
}
