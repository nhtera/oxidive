import CryptoKit
import Foundation
import OxidiveLink

/// The gateway's files, in one folder only this user can open. `serve`,
/// `pair`, `phones` and `revoke` are separate runs that meet here.
public struct StateFolder {
    public let url: URL

    /// A file here belongs to someone else, or is a link to somewhere else.
    public struct Unsafe: Error { public let name: String }

    public init(_ url: URL) throws {
        self.url = url
        var s = stat()
        if lstat(url.path, &s) == 0, s.st_mode & S_IFMT != S_IFDIR || s.st_uid != getuid() { throw Unsafe(name: url.lastPathComponent) }
        try FileManager.default.createDirectory(at: url, withIntermediateDirectories: true, attributes: [.posixPermissions: 0o700])
        try FileManager.default.setAttributes([.posixPermissions: 0o700], ofItemAtPath: url.path)
    }

    /// The Mac's key and the list of phones: only this user's own files are
    /// used, and nobody else may open them.
    func check() throws {
        for name in ["identity.json", "phones.json", "code.json", "serving.json", "stopped.json"] {
            let path = url.appendingPathComponent(name).path
            var s = stat()
            guard lstat(path, &s) == 0 else { continue }
            guard s.st_mode & S_IFMT == S_IFREG, s.st_uid == getuid() else { throw Unsafe(name: name) }
            if s.st_mode & 0o077 != 0, chmod(path, 0o600) != 0 { throw Unsafe(name: name) }
        }
    }

    func has(_ name: String) -> Bool { FileManager.default.fileExists(atPath: url.appendingPathComponent(name).path) }

    func read<T: Decodable>(_ name: String) -> T? {
        (try? Data(contentsOf: url.appendingPathComponent(name))).flatMap { try? JSONDecoder().decode(T.self, from: $0) }
    }

    func write<T: Encodable>(_ v: T, _ name: String) throws {
        let f = url.appendingPathComponent(name)
        try JSONEncoder().encode(v).write(to: f, options: .atomic)
        try FileManager.default.setAttributes([.posixPermissions: 0o600], ofItemAtPath: f.path)
    }

    func remove(_ name: String) { try? FileManager.default.removeItem(at: url.appendingPathComponent(name)) }
}

public struct Phone: Codable, Equatable {
    public var id: String
    public var name: String
    /// Public half only: this file lets nobody in.
    public var key: Data
    public var paired: Date
}

public struct PhoneStore {
    let folder: StateFolder
    public init(folder: StateFolder) { self.folder = folder }

    public var all: [Phone] { known ?? [] }

    /// Nil when there is a file but it cannot be read: nobody is let in then,
    /// nobody is told that they were removed, and nothing is written over it.
    var known: [Phone]? {
        folder.read("phones.json") ?? (FileManager.default.fileExists(atPath: folder.url.appendingPathComponent("phones.json").path) ? nil : [])
    }

    func add(name: String, key: Data) throws -> Phone {
        let p = Phone(id: randomToken(bytes: 6), name: name, key: key, paired: Date())
        guard let known else { throw CocoaError(.fileReadCorruptFile) }
        try folder.write(known + [p], "phones.json")
        return p
    }

    /// A gateway that runs elsewhere on this folder drops the phone within a second.
    @discardableResult
    public func revoke(_ id: String) throws -> Bool {
        guard let all = known else { throw CocoaError(.fileReadCorruptFile) }
        let left = all.filter { $0.id != id }
        guard left.count < all.count else { return false }
        try folder.write(left, "phones.json")
        return true
    }
}

/// One pairing code at a time: used once, good for two minutes. Only its hash is kept.
public struct PairingCode {
    private struct Saved: Codable { var hash: Data; var expires: Date; var used: Bool }
    let folder: StateFolder
    public init(folder: StateFolder) { self.folder = folder }

    public func make(now: Date = Date()) throws -> String {
        let code = randomToken()
        try folder.write(Saved(hash: Self.hash(code), expires: now.addingTimeInterval(PairingLink.lifetime), used: false), "code.json")
        return code
    }

    /// Nil when the code is good; it is used up by this call.
    func spend(_ code: String, now: Date = Date()) throws -> Refusal? {
        guard var s: Saved = folder.read("code.json"), s.hash == Self.hash(code) else { return .unknownCode }
        if s.used { return .usedCode }
        if now >= s.expires { return .expiredCode }
        s.used = true
        try folder.write(s, "code.json")
        return nil
    }

    private static func hash(_ code: String) -> Data { Data(SHA256.hash(data: Data(code.utf8))) }
}
