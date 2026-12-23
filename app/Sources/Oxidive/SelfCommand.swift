import Foundation

/// Short spoken or typed commands about Oxidive itself ("ẩn đi", "be quiet"),
/// answered on the Mac without a planner round trip. Only a whole short
/// phrase counts: "ẩn file này đi" or "tắt tiếng Spotify" stay tasks.
enum SelfCommand: String, CaseIterable {
    /// Hide the bar and the overlay until the talk key or the next task.
    case hide
    /// Bring the bar back.
    case show
    /// Stop reading aloud, and stay silent for the rest of this task.
    case quiet
    /// Read aloud again.
    case talk
    /// Read the last reply again.
    case repeatReply

    /// Words said around a command that do not change it ("Oxidive ơi, ẩn
    /// đi nhé"). Folded like the phrases.
    private static let fillers: Set<String> = [
        "oxidive", "oi", "di", "nhe", "nha", "nhen", "ne", "ban", "giup", "voi", "a", "em", "anh", "chi", "luon", "ngay",
        "hey", "ok", "okay", "please", "now", "just", "can", "you",
    ]

    /// Whole phrases, folded (lower case, no diacritics, đ as d), with
    /// fillers taken out. Checked in this order; the first match wins.
    private static let phrases: [(SelfCommand, [String])] = [
        (.repeatReply, ["noi lai", "nhac lai", "doc lai", "noi lai lan nua", "repeat", "repeat that", "say that again", "say again", "come again"]),
        (.talk, ["noi tiep", "noi", "bat tieng", "bat tieng lai", "mo tieng", "duoc noi", "speak again", "talk again", "unmute", "talk", "speak", "you talk"]),
        (.quiet, ["im", "im lang", "im mom", "dung noi", "dung noi nua", "thoi noi", "khoi noi", "khong noi nua", "tat tieng", "tat tieng di",
                  "be quiet", "quiet", "mute", "shut up", "silence", "stop talking", "hush", "no talking", "keep quiet"]),
        (.hide, ["an", "an minh", "an mat", "bien", "bien mat", "tranh ra", "an thanh", "an oxidive", "hide", "hide yourself", "go away",
                 "get out of the way", "disappear", "hide the bar"]),
        (.show, ["hien", "hien len", "hien ra", "hien lai", "xuat hien", "show", "show yourself", "come back", "show the bar", "appear"]),
    ]

    static func fold(_ text: String) -> [String] {
        text.lowercased().folding(options: .diacriticInsensitive, locale: Locale(identifier: "vi"))
            .replacingOccurrences(of: "đ", with: "d")
            .components(separatedBy: CharacterSet.letters.inverted).filter { !$0.isEmpty }
    }

    /// The command these words are, if they are one: at most 5 words.
    static func classify(_ text: String) -> SelfCommand? {
        let words = fold(text)
        guard !words.isEmpty, words.count <= 5 else { return nil }
        // A phrase whose own words are fillers ("nói lại đi" keeps "đi"
        // nowhere: both forms are listed) is tried whole first.
        let whole = words.joined(separator: " ")
        let core = words.filter { !fillers.contains($0) }.joined(separator: " ")
        for key in [whole, core] where !key.isEmpty {
            for (cmd, list) in phrases where list.contains(key) { return cmd }
        }
        return nil
    }

    /// Trial: OXIDIVE_SELFCMD=1 turns the self-commands on.
    static var enabled: Bool {
        ProcessInfo.processInfo.environment["OXIDIVE_SELFCMD"] == "1"
    }
}
