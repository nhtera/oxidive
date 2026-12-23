import CryptoKit
import Foundation
import OxidiveLink
import Security

/// The Mac's self-signed identity: a P-256 key and a certificate, made once
/// and kept in the state folder (readable by this user only). Built in memory
/// for TLS, so nothing goes into a keychain and macOS asks nothing.
public struct MacIdentity {
    public let identity: SecIdentity
    public let fingerprint: Data

    private struct Saved: Codable { var key: Data; var cert: Data }

    public init(folder: StateFolder) throws {
        let saved: Saved
        if let s: Saved = folder.read("identity.json") {
            saved = s
        } else {
            let key = P256.Signing.PrivateKey()
            saved = Saved(key: key.x963Representation, cert: try Self.certificate(key))
            try folder.write(saved, "identity.json")
        }
        let attrs = [kSecAttrKeyType: kSecAttrKeyTypeECSECPrimeRandom, kSecAttrKeyClass: kSecAttrKeyClassPrivate, kSecAttrKeySizeInBits: 256] as CFDictionary
        guard let key = SecKeyCreateWithData(saved.key as CFData, attrs, nil),
              let cert = SecCertificateCreateWithData(nil, saved.cert as CFData),
              let id = SecIdentityCreate(nil, cert, key) else { throw LinkError.badIdentity }
        identity = id
        fingerprint = PinnedTLS.fingerprint(of: cert)
    }

    /// A minimal X.509 v3 certificate, CN=Oxidive, valid for 20 years. Phones
    /// check its SHA-256 and nothing else in it.
    static func certificate(_ key: P256.Signing.PrivateKey, now: Date = Date()) throws -> Data {
        func der(_ tag: UInt8, _ parts: Data...) -> Data {
            let body = parts.reduce(Data(), +)
            var len = Data()
            if body.count < 128 { len.append(UInt8(body.count)) } else {
                var n = body.count, bytes = [UInt8]()
                while n > 0 { bytes.insert(UInt8(n & 255), at: 0); n >>= 8 }
                len.append(0x80 | UInt8(bytes.count)); len.append(contentsOf: bytes)
            }
            return Data([tag]) + len + body
        }
        func time(_ d: Date) -> Data {
            let f = DateFormatter()
            f.locale = Locale(identifier: "en_US_POSIX"); f.timeZone = TimeZone(identifier: "UTC"); f.dateFormat = "yyyyMMddHHmmss'Z'"
            // GeneralizedTime is only for 2050 on; before that DER wants UTCTime.
            let s = f.string(from: d)
            return s < "2050" ? der(0x17, Data(s.dropFirst(2).utf8)) : der(0x18, Data(s.utf8))
        }
        let ecdsaSHA256 = der(0x30, Data([0x06, 0x08, 0x2A, 0x86, 0x48, 0xCE, 0x3D, 0x04, 0x03, 0x02]))
        let name = der(0x30, der(0x31, der(0x30, Data([0x06, 0x03, 0x55, 0x04, 0x03]), der(0x0C, Data("Oxidive".utf8)))))
        var serial = Data((0..<16).map { _ in UInt8.random(in: 0...255) })
        serial[0] = serial[0] & 0x7F | 0x40
        let body = der(0x30,
                       der(0xA0, der(0x02, Data([2]))), der(0x02, serial), ecdsaSHA256, name,
                       der(0x30, time(now.addingTimeInterval(-86400)), time(now.addingTimeInterval(20 * 365 * 86400))),
                       name, key.publicKey.derRepresentation)
        return der(0x30, body, ecdsaSHA256, der(0x03, Data([0]), try key.signature(for: body).derRepresentation))
    }
}
