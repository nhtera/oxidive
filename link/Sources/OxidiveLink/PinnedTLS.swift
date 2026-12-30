import CryptoKit
import Foundation
import Network
import Security

public enum PinnedTLS {
    static let alpn = "oxidive"

    /// TLS 1.3 to a Mac whose certificate has exactly this SHA-256. The
    /// certificate is self-signed, so no authority is asked: the pin from the
    /// QR code is the whole check. `mismatch` is told when it fails.
    public static func client(fingerprint: Data, queue: DispatchQueue, mismatch: @escaping () -> Void = {}) -> NWParameters {
        let tls = options()
        sec_protocol_options_set_verify_block(tls.securityProtocolOptions, { _, trust, done in
            let chain = SecTrustCopyCertificateChain(sec_trust_copy_ref(trust).takeRetainedValue()) as? [SecCertificate]
            let ok = chain?.first.map { Self.fingerprint(of: $0) == fingerprint } ?? false
            if !ok { mismatch() }
            done(ok)
        }, queue)
        return parameters(tls)
    }

    public static func server(identity: SecIdentity) throws -> NWParameters {
        let tls = options()
        guard let id = sec_identity_create(identity) else { throw LinkError.badIdentity }
        sec_protocol_options_set_local_identity(tls.securityProtocolOptions, id)
        return parameters(tls)
    }

    public static func fingerprint(of cert: SecCertificate) -> Data {
        Data(SHA256.hash(data: SecCertificateCopyData(cert) as Data))
    }

    private static func options() -> NWProtocolTLS.Options {
        let tls = NWProtocolTLS.Options()
        sec_protocol_options_set_min_tls_protocol_version(tls.securityProtocolOptions, .TLSv13)
        sec_protocol_options_add_tls_application_protocol(tls.securityProtocolOptions, alpn)
        return tls
    }

    private static func parameters(_ tls: NWProtocolTLS.Options) -> NWParameters {
        let tcp = NWProtocolTCP.Options()
        tcp.noDelay = true
        tcp.connectionTimeout = 5
        let p = NWParameters(tls: tls, tcp: tcp)
        // Never through a proxy, and not over a cellular relay of one.
        p.preferNoProxies = true
        return p
    }
}

/// One framed connection, used by both sides. Reads, and the callbacks that
/// come from them, are on `queue`; `send`, `close` and `limit` may be used on
/// any thread.
public final class Wire {
    public let connection: NWConnection
    private let queue: DispatchQueue
    private var reader: PacketReader
    private let lock = NSLock()
    private var _limit: Int, closed = false, deaf = false, _left = false
    /// The other side closed it in good order; it did not just drop off.
    public var left: Bool { lock.withLock { _left } }
    /// To be set before the first `read`.
    public var onPacket: ((Packet) -> Void)?
    /// Called once, also after `close()` by this side, on the thread that closes.
    public var onClose: ((Error?) -> Void)?

    public init(_ connection: NWConnection, queue: DispatchQueue, limit: Int) {
        self.connection = connection
        self.queue = queue
        _limit = limit
        reader = PacketReader(limit: limit)
    }

    public var limit: Int {
        get { lock.withLock { _limit } }
        set { lock.withLock { _limit = newValue } }
    }

    private var isClosed: Bool { lock.withLock { closed } }

    /// The next packet, while there is anyone to hear it.
    private func next() throws -> Packet? {
        let (on, most) = lock.withLock { (!closed && !deaf, _limit) }
        guard on else { return nil }
        reader.limit = most
        return try reader.next()
    }

    /// Call once the connection is ready.
    public func read() {
        connection.receive(minimumIncompleteLength: 1, maximumLength: 256 * 1024) { [weak self] data, _, eof, err in
            guard let self, !isClosed else { return }
            // Once deaf, what still comes is thrown away unread.
            if let data, !lock.withLock({ self.deaf }) {
                reader.add(data)
                do {
                    while let p = try next() { onPacket?(p) }
                } catch { return close(error) }
            }
            if isClosed { return }
            if eof || err != nil {
                if err == nil { lock.withLock { self._left = true } }
                return close(err)
            }
            read()
        }
    }

    /// `sent` runs when the network took the packet: the moment to offer the next picture.
    public func send(_ p: Packet, sent: (() -> Void)? = nil) {
        guard !isClosed else { return }
        connection.send(content: p.encoded(), completion: .contentProcessed { [weak self] err in
            if let err { self?.close(err) } else { sent?() }
        })
    }

    /// Sends a last packet, then closes. From now on nothing is heard.
    public func close(after p: Packet) {
        lock.withLock { deaf = true }
        send(p) { [weak self] in self?.connection.send(content: nil, contentContext: .finalMessage, isComplete: true, completion: .contentProcessed { _ in self?.close(nil) }) }
    }

    public func close(_ error: Error?) {
        guard lock.withLock({ defer { closed = true }; return !closed }) else { return }
        connection.stateUpdateHandler = nil
        connection.cancel()
        onClose?(error)
        onClose = nil
    }
}
