import CryptoKit
import Foundation

public struct Address: Codable, Equatable, Hashable, Sendable, CustomStringConvertible {
    public var host: String
    public var port: UInt16
    public init(host: String, port: UInt16) { self.host = host; self.port = port }
    public var description: String { "\(host):\(port)" }
    /// Tailscale's own range, 100.64.0.0/10.
    public var isTailscale: Bool {
        let p = host.split(separator: ".").compactMap { Int($0) }
        return p.count == 4 && p[0] == 100 && (64...127).contains(p[1])
    }
}

/// What the Mac shows as a QR code. Everything sits in the # fragment, which
/// is never sent to a server if the link is opened as a web page by mistake.
///
///     oxidive://pair#v=1&n=<Mac name>&h=<ip:port>&h=<ip:port>&f=<cert SHA-256>&c=<code>
public struct PairingLink: Equatable, Sendable {
    public static let scheme = "oxidive"
    public static let lifetime: TimeInterval = 120

    public var mac: String
    public var addresses: [Address]
    /// SHA-256 of the Mac's certificate.
    public var fingerprint: Data
    public var code: String

    public init(mac: String, addresses: [Address], fingerprint: Data, code: String) {
        self.mac = mac; self.addresses = addresses; self.fingerprint = fingerprint; self.code = code
    }

    public var url: URL {
        var q = URLComponents()
        q.queryItems = [.init(name: "v", value: "1"), .init(name: "n", value: mac)]
            + addresses.map { .init(name: "h", value: $0.description) }
            + [.init(name: "f", value: fingerprint.base64URL), .init(name: "c", value: code)]
        return URL(string: "\(Self.scheme)://pair#\(q.percentEncodedQuery!)")!
    }

    public init(_ text: String) throws {
        guard let u = URLComponents(string: text.trimmingCharacters(in: .whitespacesAndNewlines)),
              u.scheme?.lowercased() == Self.scheme, u.host == "pair", u.query == nil, let f = u.percentEncodedFragment else { throw LinkError.badLink }
        var q = URLComponents()
        q.percentEncodedQuery = f
        let items = q.queryItems ?? []
        func one(_ n: String) -> String? {
            let all = items.filter { $0.name == n }
            return all.count == 1 ? all[0].value : nil
        }
        let hosts = items.filter { $0.name == "h" }.compactMap { i -> Address? in
            guard let v = i.value, let c = v.lastIndex(of: ":"), let p = UInt16(v[v.index(after: c)...]), p > 0, c != v.startIndex else { return nil }
            return Address(host: String(v[..<c]), port: p)
        }
        guard one("v") == "1", let name = one("n"), !hosts.isEmpty, hosts.count <= 8,
              let fp = one("f").flatMap(Data.init(base64URL:)), fp.count == 32, let code = one("c"), !code.isEmpty else { throw LinkError.badLink }
        self.init(mac: String(name.prefix(64)), addresses: hosts, fingerprint: fp, code: code)
    }
}

/// The phone's own key. The private half is made on the phone and never
/// leaves it; the Mac keeps only the public half.
public struct PhoneKey: Sendable {
    public let raw: Data
    private var key: Curve25519.Signing.PrivateKey { try! .init(rawRepresentation: raw) }

    public init() { raw = Curve25519.Signing.PrivateKey().rawRepresentation }
    public init?(raw: Data) {
        guard (try? Curve25519.Signing.PrivateKey(rawRepresentation: raw)) != nil else { return nil }
        self.raw = raw
    }

    public var publicKey: Data { key.publicKey.rawRepresentation }

    /// Bound to this connection's nonce, to this Mac's certificate and to who
    /// is asking, so a signature is worth nothing anywhere else.
    public func sign(nonce: String, fingerprint: Data, subject: String) -> String {
        try! key.signature(for: Self.message(nonce: nonce, fingerprint: fingerprint, subject: subject)).base64URL
    }

    public static func check(sig: String, publicKey: Data, nonce: String, fingerprint: Data, subject: String) -> Bool {
        guard let s = Data(base64URL: sig), let k = try? Curve25519.Signing.PublicKey(rawRepresentation: publicKey) else { return false }
        return k.isValidSignature(s, for: message(nonce: nonce, fingerprint: fingerprint, subject: subject))
    }

    private static func message(nonce: String, fingerprint: Data, subject: String) -> Data {
        Data("oxidive-phone-1\n\(nonce)\n\(fingerprint.base64URL)\n\(subject)".utf8)
    }
}

/// Six digits both sides work out for themselves while pairing. The person
/// compares them before saying yes on the Mac: a phone that photographed the
/// code over a shoulder shows others.
public func pairingDigits(nonce: String, fingerprint: Data, phoneKey: String) -> String {
    let h = SHA256.hash(data: Data("oxidive-digits-1\n\(nonce)\n\(fingerprint.base64URL)\n\(phoneKey)".utf8))
    let n = h.prefix(8).reduce(UInt64(0)) { $0 << 8 | UInt64($1) } % 1_000_000
    let s = String(format: "%06d", Int(n))
    return "\(s.prefix(3)) \(s.suffix(3))"
}

public func randomToken(bytes: Int = 16) -> String {
    Data((0..<bytes).map { _ in UInt8.random(in: 0...255) }).base64URL
}

extension Data {
    public var base64URL: String {
        base64EncodedString().replacingOccurrences(of: "+", with: "-").replacingOccurrences(of: "/", with: "_").replacingOccurrences(of: "=", with: "")
    }

    public init?(base64URL s: String) {
        var t = s.replacingOccurrences(of: "-", with: "+").replacingOccurrences(of: "_", with: "/")
        while t.count % 4 != 0 { t += "=" }
        self.init(base64Encoded: t)
    }
}
