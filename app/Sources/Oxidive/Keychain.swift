import Foundation
import Security

/// The Gemini API key lives in the login Keychain, never on disk in plain text.
enum Keychain {
    /// One item per provider; "gemini" is the Gemini Live key.
    private static func base(_ account: String) -> [String: Any] {
        [kSecClass as String: kSecClassGenericPassword, kSecAttrService as String: "oxidive", kSecAttrAccount as String: account]
    }

    static func read(_ account: String = "gemini") -> String? {
        var q = base(account)
        q[kSecReturnData as String] = true
        q[kSecMatchLimit as String] = kSecMatchLimitOne
        var out: AnyObject?
        guard SecItemCopyMatching(q as CFDictionary, &out) == errSecSuccess, let d = out as? Data else { return nil }
        return String(data: d, encoding: .utf8)
    }

    @discardableResult
    static func save(_ key: String, account: String = "gemini") -> Bool {
        let data = Data(key.utf8)
        let update = SecItemUpdate(base(account) as CFDictionary, [kSecValueData as String: data] as CFDictionary)
        if update == errSecSuccess { return true }
        var add = base(account)
        add[kSecValueData as String] = data
        return SecItemAdd(add as CFDictionary, nil) == errSecSuccess
    }

    static func delete(_ account: String = "gemini") {
        SecItemDelete(base(account) as CFDictionary)
    }
}
