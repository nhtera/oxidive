import Foundation

/// What a card asks about, in one or two plain sentences: the names of what
/// will be deleted, or the dialog's own question. When Oxidive could not read
/// it, the card says so: a key's name alone tells nobody what will be gone.
enum HoldAbout {
    static func words(_ e: [String: Any]) -> String {
        guard let a = e["about"] as? [String: Any] else { return "" }
        let deed = a["deed"] as? String ?? "", place = clean(a["place"]), question = clean(a["question"])
        let items = (a["items"] as? [Any] ?? []).map(clean).filter { !$0.isEmpty }
        if !question.isEmpty { return String(format: L("The dialog asks: “%@”"), question) }
        if !items.isEmpty {
            let more = (a["count"] as? Int ?? 0) - items.count
            let names = items.joined(separator: ", ") + (more > 0 ? String(format: L(" and %d more"), more) : "")
            return place.isEmpty ? String(format: L("To be deleted: %@"), names) : String(format: L("To be deleted: %@, in “%@”"), names, place)
        }
        let unknown: String
        switch deed {
        case "delete": unknown = L("Oxidive could not read what will be deleted.")
        case "send": unknown = L("Oxidive could not read what will be sent, or to whom.")
        case "pay": unknown = L("Oxidive could not read how much will be paid, or to whom.")
        default: return ""
        }
        return unknown + " " + (place.isEmpty ? L("Look at the Mac's screen first.") : String(format: L("Look at “%@” on the Mac first."), place))
    }

    /// Names come from files and pages: no line breaks, nothing that turns the text around.
    private static func clean(_ v: Any?) -> String {
        let bad = CharacterSet.controlCharacters.union(.newlines).union(CharacterSet(charactersIn: "\u{202A}"..."\u{202E}")).union(CharacterSet(charactersIn: "\u{2066}"..."\u{2069}"))
        return (v as? String ?? "").components(separatedBy: bad).filter { !$0.isEmpty }.joined(separator: " ").trimmingCharacters(in: .whitespaces)
    }
}
