import Foundation
import Security

/// The Gemini API key lives in the login Keychain, never on disk in plain text.
enum Keychain {
    /// One item per provider; "gemini" is the Gemini Live key.
    private static func base(_ account: String) -> [String: Any] {
        [kSecClass as String: kSecClassGenericPassword, kSecAttrService as String: "oxidive", kSecAttrAccount as String: account]
    }

    static func read(_ account: String = "gemini") -> String? {
        guard Fence.open("Keychain") else { return nil }
        var q = base(account)
        q[kSecReturnData as String] = true
        q[kSecMatchLimit as String] = kSecMatchLimitOne
        var out: AnyObject?
        guard SecItemCopyMatching(q as CFDictionary, &out) == errSecSuccess, let d = out as? Data else { return nil }
        return String(data: d, encoding: .utf8)
    }

    private static let lock = NSLock()
    private static var known: [String: (there: Bool, at: Date)] = [:]

    /// Whether there is a key, remembered for 5 s: this is asked for every
    /// buffer of sound, and each read of the Keychain is a call to another
    /// process (a third of the app's work while listening).
    static func has(_ account: String = "gemini") -> Bool {
        lock.lock()
        defer { lock.unlock() }
        if let k = known[account], abs(k.at.timeIntervalSinceNow) < 5 { return k.there }
        let there = read(account) != nil
        known[account] = (there, Date())
        return there
    }

    private static func forget(_ account: String) {
        lock.lock()
        known[account] = nil
        lock.unlock()
    }

    @discardableResult
    static func save(_ key: String, account: String = "gemini") -> Bool {
        defer { forget(account) }
        guard Fence.open("Keychain") else { return false }
        let data = Data(key.utf8)
        let update = SecItemUpdate(base(account) as CFDictionary, [kSecValueData as String: data] as CFDictionary)
        if update == errSecSuccess { return true }
        var add = base(account)
        add[kSecValueData as String] = data
        return SecItemAdd(add as CFDictionary, nil) == errSecSuccess
    }

    static func delete(_ account: String = "gemini") {
        guard Fence.open("Keychain") else { return }
        SecItemDelete(base(account) as CFDictionary)
        forget(account)
    }
}
