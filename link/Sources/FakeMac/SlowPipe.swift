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

    private func pass(_ a: NWConnection, _ b: NWConnection, slow: Bool) {
        a.receive(minimumIncompleteLength: 1, maximumLength: slow && _rate > 0 ? max(512, Int(_rate / 20)) : 65536) { [self] d, _, over, e in
            guard let d, !d.isEmpty, !over, e == nil else { a.cancel(); b.cancel(); return }
            let secs = slow && _rate > 0 ? Double(d.count) / _rate : 0
            queue.asyncAfter(deadline: .now() + secs) {
                b.send(content: d, completion: .contentProcessed { [self] _ in pass(a, b, slow: slow) })
            }
        }
    }
}
