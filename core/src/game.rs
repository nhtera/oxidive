//! What a request says about Game mode, read here with no model call: the
//! switch itself ("bật game mode", "turn game mode off"), whether the words
//! may ask to play at all, and "another round".
use serde::{Deserialize, Serialize};

/// The setting: by itself when a task plays a real-time game, for every
/// request to play, or never.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Choice {
    #[default]
    Auto,
    On,
    Off,
}

fn words(text: &str) -> Vec<String> {
    text.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_string).collect()
}

/// The words with one space between them and around them, so a phrase can be
/// looked for whole.
fn spaced(text: &str) -> String {
    format!(" {} ", words(text).join(" "))
}

fn has(s: &str, list: &[&str]) -> bool {
    list.iter().any(|p| s.contains(&format!(" {p} ")))
}

/// Without the polite words around a request.
fn bare(text: &str) -> String {
    let mut s = words(text).join(" ");
    loop {
        let before = s.len();
        for p in ["oxidive", "please", "can you", "could you", "làm ơn", "hãy", "giúp tôi", "giúp mình", "cho tôi", "cho mình", "ok", "okay", "ơi"] {
            if let Some(r) = s.strip_prefix(p).filter(|r| r.is_empty() || r.starts_with(' ')) {
                s = r.trim().to_string();
            }
        }
        for p in ["please", "now", "for me", "giúp tôi", "giúp mình", "cho tôi", "cho mình", "đi", "nhé", "nha", "nào", "với", "luôn", "ngay", "lên", "ạ"] {
            if let Some(r) = s.strip_suffix(p).filter(|r| r.is_empty() || r.ends_with(' ')) {
                s = r.trim().to_string();
            }
        }
        if s.len() == before {
            return s;
        }
    }
}

/// The whole request switches Game mode. How recognizers write "game mode"
/// in Vietnamese speech is allowed for.
pub fn command(text: &str) -> Option<Choice> {
    let mut s = format!(" {} ", bare(text));
    for n in ["game mode", "gaming mode", "game mod", "game mốt", "game mút", "game một", "game mô", "game mót", "game mất", "game mắt", "game mâm", "game map", "game mop", "game mob", "game up", "gem mode", "gem mốt", "gêm mốt", "ghêm mốt", "gametime mode", "chế độ chơi game", "chế độ chơi trò chơi", "chế độ trò chơi", "chế độ game mode", "chế độ game", "chế độ gem", "chế độ ghêm", "chế độ gêm"] {
        s = s.replace(&format!(" {n} "), " @ ");
    }
    let mut s = s.replace(" the @ ", " @ ").trim().to_string();
    // "Bật" and "tắt" as recognizers miswrite them, only right before the
    // mode's name.
    for (heard, meant) in [("bậc", "bật"), ("bặt", "bật"), ("bất", "bật"), ("but", "bật"), ("tác", "tắt"), ("tắc", "tắt"), ("tát", "tắt"), ("tắp", "tắt"), ("tấc", "tắt")] {
        for n in ["@", "game"] {
            if s == format!("{heard} {n}") {
                s = format!("{meant} {n}");
            }
        }
    }
    Some(match s.as_str() {
        // The switch with "mode" lost on the way. It opens and closes no app,
        // so it needs no question.
        "bật game" | "turn on game" | "turn on the game" | "turn game on" | "game on" => Choice::On,
        "tắt game" | "turn off game" | "turn off the game" | "turn game off" | "game off" => Choice::Off,
        "bật @" | "mở @" | "turn on @" | "turn @ on" | "switch on @" | "switch @ on" | "enable @" | "@ on" | "@ bật" | "start @" | "vào @" | "enter @" | "activate @" | "kích hoạt @" | "luôn bật @" | "bật @ luôn" | "set @ to on" | "chuyển sang @" | "switch to @" => Choice::On,
        "tắt @" | "turn off @" | "turn @ off" | "switch off @" | "switch @ off" | "disable @" | "@ off" | "@ tắt" | "thoát @" | "thoát khỏi @" | "dừng @" | "ngừng @" | "exit @" | "leave @" | "quit @" | "stop @" | "đóng @" | "close @" | "set @ to off" | "hủy @" => Choice::Off,
        "@ tự động" | "tự động @" | "bật @ tự động" | "tự động bật @" | "để @ tự động" | "đặt @ tự động" | "chuyển @ sang tự động" | "chuyển @ tự động" | "@ auto" | "auto @" | "@ automatic" | "automatic @" | "set @ to auto" | "set @ to automatic" | "turn @ to auto" | "switch @ to auto" | "switch @ to automatic" | "bật @ auto" | "để @ auto" | "make @ automatic" => Choice::Auto,
        _ => return None,
    })
}

/// "Mở game", "open the game": the switch with a word lost on the way, or a
/// game to open? Nothing says which game, so it is asked, not guessed: a guess
/// once went looking through the user's browser.
pub fn unclear(text: &str) -> bool {
    matches!(bare(text).as_str(), "mở game" | "bật trò chơi" | "mở trò chơi" | "bật chế độ" | "tắt chế độ" | "bật mode" | "tắt mode" | "game" | "mode" | "trò chơi" | "open game" | "open the game" | "open a game" | "start game")
}

/// Words that may ask to play a game, in English and Vietnamese: only such a
/// task pays for a look at whether the screen shows a real-time game. Whole
/// words: "display" and "màn hình" are no game, and what music and videos do
/// is another "play".
pub fn may_be_play(task: &str) -> bool {
    let s = spaced(task);
    let game = has(&s, &["game", "games", "trò", "trò chơi", "ván", "geometry dash", "dino", "flappy", "flappy bird"]);
    if !game && has(&s, &["music", "song", "songs", "video", "videos", "playlist", "album", "track", "podcast", "radio", "movie", "film", "episode", "sound", "audio", "nhạc", "bài", "bài hát", "phim", "youtube", "spotify", "đàn", "store"]) {
        return false;
    }
    // Turn-based games wait for the player: no reflexes needed.
    if has(&s, &["chess", "cờ", "cờ vua", "cờ tướng", "2048", "sudoku", "solitaire", "wordle", "minesweeper", "checkers", "đánh bài", "xếp bài", "crossword", "ô chữ"]) {
        return false;
    }
    // "đồ chơi" is a toy, "chơi chữ" a pun.
    let s = s.replace(" đồ chơi ", " ").replace(" chơi chữ ", " ").replace(" sân chơi ", " ");
    game || has(&s, &["play", "playing", "chơi", "level", "qua màn", "one more round", "another round", "next round"])
}

/// "Chơi trò này đi", "play this game": the game in front, nothing to open
/// first.
pub fn in_front(task: &str) -> bool {
    let s = spaced(task);
    may_be_play(task) && s.split_whitespace().count() <= 8 && !has(&s, &["open", "launch", "go to", "find", "mở", "vào", "tìm", "tải", "then", "rồi"])
}

/// "Chơi trò này đi", "play this game for me", "chơi ba ván": the game in
/// front with no other wish, neither a game's name nor a goal.
pub fn only_this(task: &str) -> bool {
    const PLAIN: &[&str] = &[
        "chơi", "trò", "game", "games", "này", "đi", "giúp", "hộ", "giùm", "cho", "tôi", "mình", "tớ", "em", "với", "nhé", "nha", "nào", "ơi", "hãy", "bạn", "đang", "mở", "trên", "màn", "hình", "ván", "liên", "tục", "thử", "xem", "luôn", "ngay", "một", "hai", "ba", "bốn", "năm", "sáu", "bảy", "tám", "chín", "mười",
        "play", "this", "the", "that", "it", "for", "me", "please", "now", "on", "screen", "can", "you", "here", "oxidive", "round", "rounds", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten",
    ];
    in_front(task) && words(task).iter().all(|w| PLAIN.contains(&w.as_str()) || w.parse::<u8>().is_ok())
}

/// The whole request asks for another round of the game just played.
pub fn again(text: &str) -> bool {
    let s = bare(text);
    let s = s.strip_suffix(" nữa").filter(|r| *r != "ván" && *r != "lần").unwrap_or(&s);
    matches!(
        s,
        "ván nữa" | "một ván" | "thêm ván" | "thêm một ván" | "thêm ván nữa" | "ván mới" | "ván khác" | "làm ván" | "chơi" | "chơi lại" | "chơi tiếp" | "chơi tiếp ván" | "chơi ván mới" | "chơi ván" | "chơi thêm ván" | "chơi một ván" | "chơi thêm một ván" | "chơi thêm" | "chơi lại từ đầu" | "lại" | "lần nữa" | "một lần" | "tiếp" | "tiếp tục" | "tiếp tục chơi"
            | "again" | "play again" | "one more" | "one more time" | "one more round" | "one more game" | "another round" | "another game" | "another one" | "next round" | "new game" | "new round" | "keep playing" | "keep going" | "play on" | "continue" | "continue playing" | "play it again" | "play this again" | "once more" | "retry" | "try again" | "restart" | "restart the game"
    )
}

/// Rounds in a row at most, when the request is to keep playing.
pub const MOST_ROUNDS: u64 = 10;

/// How many rounds the request asks for, when it says so.
pub fn rounds(text: &str) -> Option<u64> {
    let w = words(text);
    let n = |s: &str| -> Option<u64> {
        s.parse().ok().or_else(|| {
            let i = ["một", "hai", "ba", "bốn", "năm", "sáu", "bảy", "tám", "chín", "mười"].iter().position(|x| *x == s).or_else(|| ["one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten"].iter().position(|x| *x == s))?;
            Some(i as u64 + 1)
        })
    };
    for p in w.windows(2) {
        if ["ván", "round", "rounds", "games", "lượt"].contains(&p[1].as_str())
            && let Some(k) = n(&p[0])
        {
            return Some(k.clamp(1, MOST_ROUNDS));
        }
    }
    has(&spaced(text), &["liên tục", "chơi mãi", "chơi hoài", "không ngừng", "đến khi tôi", "cho đến khi", "tới khi", "keep playing", "nonstop", "non stop", "over and over", "until", "continuously"]).then_some(MOST_ROUNDS)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_game_in_front_and_nothing_more() {
        for s in ["Chơi trò này đi.", "chơi game này giúp tôi", "play this game", "Play it for me, please", "chơi 3 ván", "chơi liên tục"] {
            assert!(only_this(s), "{s}");
        }
        for s in ["chơi Dino đi", "play geometry dash", "chơi trò này đến 20 điểm", "mở game này", "chơi nhạc", "chơi cờ", "play this song", "play until you reach 30"] {
            assert!(!only_this(s), "{s}");
        }
    }

    #[test]
    fn a_request_that_lost_its_word_is_unclear() {
        for t in ["Mở game", "mở game lên.", "bật chế độ", "open the game", "Game"] {
            assert!(unclear(t) && command(t).is_none(), "{t}");
        }
        for t in ["bật game mode", "mở game cờ vua", "chơi trò này đi", "open the game folder", "bật đèn", "start the game"] {
            assert!(!unclear(t), "{t}");
        }
    }

    #[test]
    fn the_switch_is_the_whole_request() {
        for t in ["bật game mode", "Bật chế độ game.", "bật chế độ chơi game đi", "turn game mode on", "Turn on game mode, please", "game mode on", "bật game mốt lên", "làm ơn bật game mode giúp tôi", "enable game mode", "Bật game", "Bật game lên.", "bậc ghêm mốt", "Bật game up.", "But game up", "bật game map", "turn game on"] {
            assert_eq!(command(t), Some(Choice::On), "{t}");
        }
        for t in ["tắt game mode", "Tắt chế độ game đi.", "turn game mode off", "turn off game mode", "thoát chế độ game", "game mode off", "Tắt game đi", "Tác chế độ game", "tắc game mốt", "turn off the game"] {
            assert_eq!(command(t), Some(Choice::Off), "{t}");
        }
        for t in ["game mode tự động", "chế độ game tự động", "để game mode tự động", "set game mode to auto", "Game mode auto"] {
            assert_eq!(command(t), Some(Choice::Auto), "{t}");
        }
        for t in ["bật game cờ vua", "tắt game Dino đi", "mở game cờ vua", "tắt nhạc", "bật đèn", "bật dây", "game này hay quá", "tác phẩm game", "bật chế độ tối", "game mode là gì", "bật game mode rồi chơi đi", "don't turn on game mode", "đừng bật game mode", "turn dark mode on", "what is game mode", "open game", "bật", ""] {
            assert_eq!(command(t), None, "{t}");
        }
    }

    #[test]
    fn the_game_in_front_needs_no_plan() {
        for t in ["chơi trò này đi", "play this game", "chơi đi", "play this", "chơi game này giúp mình"] {
            assert!(in_front(t), "{t}");
        }
        for t in ["mở Chrome rồi chơi dino", "open the dino game and play it", "play some music", "gửi thư này đi"] {
            assert!(!in_front(t), "{t}");
        }
    }

    #[test]
    fn only_words_about_playing_pay_for_the_check() {
        for t in ["Chơi game Geometry Dash", "Play this game", "chơi tiếp đi", "Play the dino game", "chơi đi", "play this", "chuyển sang trò tàu lượn rồi chơi", "beat this level", "ván nữa", "one more round"] {
            assert!(may_be_play(t), "{t}");
        }
        for t in ["Open Calculator and add 2 and 3", "Mở Finder", "Search the web for the population of Iceland", "open Displays settings", "replay the message", "chụp màn hình", "nhảy đến mục 3", "tăng độ sáng màn hình", "play some music", "phát bài hát mới", "play the next video", "mua đồ chơi cho bé", "jump to the pricing section", "open the Play Store", "play chess", "chơi cờ với máy", "gamepad settings", "cuộn xuống"] {
            assert!(!may_be_play(t), "{t}");
        }
    }

    #[test]
    fn another_round() {
        for t in ["ván nữa", "chơi lại", "Chơi tiếp đi", "again", "Play again.", "one more round", "chơi lại đi", "ván nữa nhé", "thêm một ván nữa", "chơi nữa đi", "lần nữa"] {
            assert!(again(t), "{t}");
        }
        for t in ["cuộn xuống nữa", "chơi trò khác", "play the glider game", "dừng", "", "mở lại tab"] {
            assert!(!again(t), "{t}");
        }
        assert_eq!(rounds("chơi 3 ván"), Some(3));
        assert_eq!(rounds("play five rounds"), Some(5));
        assert_eq!(rounds("chơi liên tục đi"), Some(MOST_ROUNDS));
        assert_eq!(rounds("keep playing until I say stop"), Some(MOST_ROUNDS));
        assert_eq!(rounds("chơi trò này đi"), None);
        assert_eq!(rounds("chơi 50 ván"), Some(MOST_ROUNDS));
    }
}
