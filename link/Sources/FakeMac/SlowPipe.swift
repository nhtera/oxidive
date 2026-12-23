import Foundation
import Network

/// A weak network for tests: passes bytes between a phone and a gateway on
/// this Mac, those to the phone no faster than `rate`. It reads no more than
/// it has passed on, so what is sent too fast piles up as on a real one.
public final class SlowPipe {
    private let queue = DispatchQueue(label: "oxidive.pipe")
    private let listener: NWListener
    private let to: NWEndpoint.Port
    private var ends: [NWConnection] = []
    private var _rate: Double
    /// Bytes a second towards the phone; 0 is as fast as it goes.
    public var rate: Double { get { queue.sync { _rate } } set { queue.sync { _rate = newValue } } }
    /// Wi-Fi with a phone that saves power: everything arrives this much
    /// later, and now and then nothing does for a while. As fast as before.
    public struct Nap {
        public var late: ClosedRange<Double>, every: Double, pause: Double
        public init(late: ClosedRange<Double>, every: Double, pause: Double) { (self.late, self.every, self.pause) = (late, every, pause) }
    }
    private var held: [ObjectIdentifier: [Data]] = [:]
    private var _nap: Nap?, pausedUntil = DispatchTime.now(), nextPause = DispatchTime.now()
    public var nap: Nap? { get { queue.sync { _nap } } set { queue.sync { _nap = newValue; nextPause = .now() + (newValue?.every ?? 0) } } }
    public var port: UInt16 { listener.port?.rawValue ?? 0 }

    /// Only on 127.0.0.1. Port 0 picks a free one.
    public init(port: UInt16 = 0, to: UInt16, rate: Double = 0) throws {
        self.to = .init(rawValue: to)!
        _rate = rate
        let p = Self.tcp()
        p.requiredLocalEndpoint = .hostPort(host: "127.0.0.1", port: .init(rawValue: port)!)
        p.allowLocalEndpointReuse = true
        listener = try NWListener(using: p)
        let up = DispatchSemaphore(value: 0)
        listener.stateUpdateHandler = { s in if case .ready = s { up.signal() } }
        listener.newConnectionHandler = { [weak self] c in self?.join(c) }
        listener.start(queue: queue)
        guard up.wait(timeout: .now() + 5) == .success else { throw POSIXError(.ETIMEDOUT) }
    }

    public func stop() { queue.sync { listener.cancel(); ends.forEach { $0.cancel() }; ends = [] } }

    private static func tcp() -> NWParameters {
        let o = NWProtocolTCP.Options()
        o.noDelay = true
        return NWParameters(tls: nil, tcp: o)
    }

    private func join(_ phone: NWConnection) {
        let mac = NWConnection(host: "127.0.0.1", port: to, using: Self.tcp())
        ends += [phone, mac]
        phone.start(queue: queue)
        mac.start(queue: queue)
        pass(phone, mac, slow: false)
        pass(mac, phone, slow: true)
    }

    /// Read at once, handed on later and in order: late, but not slow.
    private func arrival(after last: DispatchTime) -> DispatchTime {
        guard let n = _nap else { return last }
        let now = DispatchTime.now()
        if now >= nextPause { (pausedUntil, nextPause) = (now + n.pause, now + n.every) }
        return max(last, pausedUntil, now + Double.random(in: n.late))
    }

    private func pass(_ a: NWConnection, _ b: NWConnection, slow: Bool, last: DispatchTime = .now()) {
        a.receive(minimumIncompleteLength: 1, maximumLength: slow && _rate > 0 ? max(512, Int(_rate / 20)) : 65536) { [self] d, _, over, e in
            guard let d, !d.isEmpty, !over, e == nil else { a.cancel(); b.cancel(); return }
            if slow, _nap != nil {
                let at = arrival(after: last)
                // Blocks due at the same moment run in any order; the bytes must not.
                held[ObjectIdentifier(b), default: []].append(d)
                queue.asyncAfter(deadline: at) { [self] in
                    guard let first = held[ObjectIdentifier(b)]?.first else { return }
                    held[ObjectIdentifier(b)]?.removeFirst()
                    b.send(content: first, completion: .contentProcessed { _ in })
                }
                return pass(a, b, slow: slow, last: at)
            }
            let secs = slow && _rate > 0 ? Double(d.count) / _rate : 0
            // Counted from when the piece before was due, not from when a busy
            // Mac got round to it: that lateness added up over the pieces and
            // made the pipe slower than its rate. After a rest it starts afresh.
            let now = DispatchTime.now()
            let due = (last + 0.1 > now ? min(last, now) : now) + secs
            queue.asyncAfter(deadline: due) {
                b.send(content: d, completion: .contentProcessed { [self] _ in pass(a, b, slow: slow, last: due) })
            }
        }
    }
}
