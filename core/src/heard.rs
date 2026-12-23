//! Is there a request in what a transcript says? Speech models write "Ừ." or
//! "Thank you." for a hum or a noisy room, and people do say one word:
//! "dừng", "back", "Safari".

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Said {
    /// No words, or only sounds and politeness.
    Nothing,
    /// One word that is no known command: worth a second transcript.
    Perhaps,
    Clear,
}

/// Folded (no accents, lower case). None of these alone asks for anything.
const FILLERS: &[&str] = &[
    "a", "ah", "e", "eh", "o", "oh", "u", "uh", "uhm", "um", "hm", "hmm", "mm", "mhm", "ha", "da", "vang", "co", "khong", "yes", "yeah", "yep", "no", "the", "you", "thank", "thanks", "cam", "on", "bye", "hello", "alo", "so", "and", "i", "ok", "okay",
];

/// One word that is a whole request.
const COMMANDS: &[&str] = &[
    "dung", "nua", "tiep", "lui", "lai", "len", "xuong", "nhanh", "cham", "huy", "thoat", "dong", "luu", "sau", "truoc", "stop", "back", "next", "previous", "undo", "redo", "again", "more", "continue", "forward", "faster", "slower", "up", "down", "cancel", "close", "save", "home", "refresh", "reload", "pause", "play",
];

pub fn judge(text: &str) -> Said {
    let folded = crate::nav::fold(text);
    let words: Vec<&str> = folded.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    let meant: Vec<&&str> = words.iter().filter(|w| !FILLERS.contains(w)).collect();
    match (words.len(), meant.as_slice()) {
        (_, []) => Said::Nothing,
        (1, [w]) if !COMMANDS.contains(*w) => Said::Perhaps,
        _ => Said::Clear,
    }
}

/// The arguments of a call carry this word.
pub fn names(args: &serde_json::Value, word: &str) -> bool {
    let word = crate::nav::fold(word);
    let word = word.trim_matches(|c: char| !c.is_alphanumeric());
    let args = crate::nav::fold(&args.to_string());
    !word.is_empty() && args.split(|c: char| !c.is_alphanumeric()).any(|w| w == word)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_call_that_names_the_word_agrees_with_it() {
        let c = serde_json::json!({"name": "Safari", "expect": "a window"});
        assert!(names(&c, "Safari."));
        assert!(!names(&c, "Saf"));
        assert!(!names(&c, "…"));
    }

    #[test]
    fn sounds_are_no_request_and_one_word_can_be() {
        for t in ["", " ", "…", "Ừ.", "Um, uh", "Thank you.", "Cảm ơn.", "No.", "Dạ vâng", "Oh."] {
            assert_eq!(judge(t), Said::Nothing, "{t}");
        }
        for t in ["Dừng.", "dừng lại", "Stop!", "back", "nữa", "Tiếp", "undo", "Undo.", "mở máy tính", "Tắt đi", "no, go back", "open it"] {
            assert_eq!(judge(t), Said::Clear, "{t}");
        }
        for t in ["Safari", "Chrome.", "Notes"] {
            assert_eq!(judge(t), Said::Perhaps, "{t}");
        }
    }
}
