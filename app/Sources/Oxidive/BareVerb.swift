import Foundation

/// "Mở" alone, or "open please": a request that does not say what. From a
/// phone nobody sees what the guess is about, so Oxidive asks "Mở gì?".
enum BareVerb {
    /// Only verbs that mean nothing without a thing. "Đóng", "gửi" or "đọc"
    /// may well be about what is on the screen.
    private static let vietnamese: Set<String> = ["mở", "tìm", "viết", "gõ", "nhập", "tạo", "bật"]
    private static let english: Set<String> = ["open", "launch", "find", "write", "type", "create", "make"]
    private static let fillers: Set<String> = [
        "oxidive", "hãy", "bạn", "giúp", "cho", "tôi", "mình", "em", "anh", "chị", "đi", "nào", "nhé", "với", "cái", "dùm", "giùm",
        "please", "can", "could", "you", "me", "the", "for", "just", "now",
    ]

    private static func words(_ t: String) -> [String] {
        t.precomposedStringWithCanonicalMapping.lowercased().split { !$0.isLetter && !$0.isNumber }.map(String.init)
    }

    /// The verb, when there is nothing else.
    static func verb(_ text: String) -> String? {
        let w = words(text).filter { !fillers.contains($0) }
        guard w.count == 1, let v = w.first, vietnamese.contains(v) || english.contains(v) else { return nil }
        return v
    }

    /// In the language of the request, whatever the app speaks.
    static func question(_ verb: String) -> String {
        verb.prefix(1).uppercased() + verb.dropFirst() + (vietnamese.contains(verb) ? " gì?" : " what?")
    }

    /// The answer made whole: "Notes" becomes "mở Notes". One that asks for
    /// something itself is taken as it is.
    static func whole(_ verb: String, _ answer: String) -> String {
        let first = words(answer).first ?? ""
        return Asks.words.contains(first) || vietnamese.contains(first) || english.contains(first) ? answer : verb + " " + answer
    }
}
