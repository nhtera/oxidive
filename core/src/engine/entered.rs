//! A code of the user's request that a page did not take is not entered a
//! second time, however it goes in: typed whole, key by key, in several
//! boxes or on a pad of buttons, and also where it hands itself in.

use super::*;
use crate::again;

/// Letters and digits only, as the boxes of a code hold them.
fn plain(t: &str) -> String {
    crate::nav::fold(t).chars().filter(|c| c.is_alphanumeric()).collect()
}

/// "GP-2024/01877": a number of a file, and no date, address or path.
fn with_slash(w: &str) -> bool {
    let w = w.trim_matches(|c: char| !c.is_alphanumeric() && c != '/');
    w.matches('/').count() == 1 && !w.starts_with('/') && !w.ends_with('/') && !w.contains(['.', '~', '\\']) && w.chars().any(char::is_alphabetic) && plain(w).chars().count() >= 6
}

/// What looks like a code in a request, and is named there once only.
fn codes(task: &str) -> Vec<String> {
    let all: Vec<String> = task.split_whitespace().filter(|w| !w.contains(['@', ':']) && (!w.contains('/') || with_slash(w))).map(plain).filter(|w| w.chars().count() >= 4 && w.chars().any(|c| c.is_ascii_digit())).collect();
    all.iter().filter(|c| all.iter().filter(|o| o == c).count() == 1).cloned().collect()
}

struct Code {
    code: String,
    title: String,
    /// What the page said before it went in.
    before: Vec<String>,
    /// What the page has said against it since.
    no: Option<String>,
    /// The press that handed it in: a button's name, or "return".
    by: Option<String>,
    /// In how many fields it stood then.
    places: usize,
    /// What the page said right before that.
    at_press: Vec<String>,
    /// What came after it that is no word against the code.
    answer: Option<String>,
    /// How often it was held back for that.
    held: u8,
    /// Something else was changed since.
    touched: bool,
    /// An option that nobody asked for was held back since it was refused.
    option: bool,
}

/// What holds a code back.
enum Back {
    Refused(String),
    Answered(String),
}

/// Whether `name` hands in once more what `by` did: a field that sent itself
/// or took Return has a button too.
fn another_way(name: &str, by: Option<&str>) -> bool {
    let parts = |t: &str| t.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_string).collect::<Vec<_>>();
    let w = parts(name);
    let has = |p: &str| w.windows(p.split(' ').count()).any(|x| x.join(" ") == p);
    if w.is_empty() || w.len() > 3 {
        return false;
    }
    if name == "return" || ["try again", "retry", "resubmit", "thu lai", "gui lai", "nhap lai"].iter().any(|p| has(p)) {
        return true;
    }
    match by.filter(|b| *b != "return") {
        Some(by) => {
            let b = parts(by);
            !b.is_empty() && b.iter().all(|x| w.contains(x))
        }
        None => ["search", "find", "look up", "lookup", "track", "check", "apply", "redeem", "submit", "send", "go", "ok", "enter", "verify", "activate", "validate", "tim", "tim kiem", "tra", "tra cuu", "kiem tra", "ap dung", "gui", "xac nhan", "kich hoat", "doi", "vao"].iter().any(|p| has(p)),
    }
}

/// Whether `name` looks the code up once more in another place ("Search all
/// old courses") after `by` has looked it up.
fn looks_again(name: &str, by: Option<&str>) -> bool {
    let looks = |t: &str| {
        let t = format!("{} ", t.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" "));
        ["search ", "find ", "look up ", "lookup ", "look it up ", "tim ", "tra cuu ", "tra ma ", "tra "].iter().any(|p| t.starts_with(p)) && t.split(' ').count() < 11
    };
    looks(name) && by.is_none_or(|b| b == "return" || looks(b))
}

/// Whether a text that came after a code was handed in is an answer to it,
/// and not a word that it is under way, lost or not whole yet.
fn answers(text: &str) -> bool {
    let low = crate::nav::fold(text);
    let w: Vec<&str> = low.split(|c: char| !c.is_alphanumeric()).filter(|w| w.chars().any(char::is_alphabetic)).collect();
    let all = format!(" {} ", w.join(" "));
    w.len() >= 2 && !["again", "once more", "one more time", "second time", "twice", "repeat", "re enter", "reenter", "retype", "lan nua", "lan hai", "digits", "characters", "missing", "required", "fill", "first", "connection", "network", "internet", "offline", "timed out", "loading", "searching", "checking", "sending", "wait", "moment", "later", "nhap lai", "thu lai", "ket noi", "ky tu", "thieu", "chua nhap", "left", "con lai"].iter().any(|p| all.contains(&format!(" {p} "))) && !again::with_marks(text, &["đang", "chờ", "mạng"])
}

#[derive(Default)]
pub(super) struct Entries {
    /// What went in since the last whole code.
    stream: String,
    before: Vec<String>,
    whole: Vec<Code>,
    /// The page's words to the code held back last, until something goes in.
    held: Option<String>,
    /// A code has just gone in or was handed in: the answer comes now.
    fresh: bool,
}

/// How much of the start of `code` the end of `stream` is.
fn begun(stream: &str, code: &str) -> usize {
    (1..=code.len().min(stream.len())).rev().find(|n| code.is_char_boundary(*n) && stream.ends_with(&code[..*n])).unwrap_or(0)
}

impl Entries {
    /// What the page said to codes, though it may not show it any more.
    pub(super) fn refusals(&self) -> impl Iterator<Item = &String> {
        self.whole.iter().filter_map(|c| c.no.as_ref())
    }

    /// Something else on the page was set: what was refused may go now.
    pub(super) fn touch(&mut self) {
        self.whole.iter_mut().for_each(|c| c.touched = true);
    }

    /// A tick box or an item of a list is about to be set after a refusal.
    /// The page's words when neither they nor the user name it: with it, the
    /// same code would be looked up once more. Once.
    fn option(&mut self, name: &str, task: &str, title: &str) -> Option<String> {
        let words = |t: &str| crate::nav::fold(t).split(|c: char| !c.is_alphanumeric()).filter(|w| w.chars().count() > 2 || w.chars().any(|c| c.is_ascii_digit())).map(str::to_string).collect::<Vec<_>>();
        let (own, low) = (words(name), format!(" {} ", crate::nav::fold(name)));
        if own.is_empty() || ["agree", "accept", "confirm", "consent", "dong y", "chap nhan", "xac nhan", "cam ket"].iter().any(|w| low.contains(w)) {
            return None;
        }
        let asked = words(task);
        if own.iter().filter(|w| asked.contains(w)).count() * 2 > own.len() {
            return None;
        }
        let c = self.whole.iter_mut().find(|c| c.title == title && !c.touched && !c.option)?;
        // "Nothing on file for that serial" turns nobody down, and finds nothing.
        let none = |t: &String| t.split(|c: char| !c.is_alphanumeric()).any(|w| ["nothing", "none", "nobody"].contains(&w.to_lowercase().as_str()));
        let no = c.no.clone().or_else(|| c.answer.clone().filter(none))?;
        let said = words(&no);
        if own.iter().any(|w| said.contains(w)) {
            return None;
        }
        c.option = true;
        Some(no)
    }

    /// `name` is about to be pressed. The page's words when that would only
    /// hand in once more what it has refused.
    fn press(&mut self, name: &str, title: &str, fields: &[String], texts: &[String]) -> Option<Back> {
        let name = crate::nav::fold(name.trim());
        if name.is_empty() {
            return None;
        }
        let places = |code: &str| fields.iter().filter(|f| plain(f).contains(code)).count();
        let mut other = false;
        for c in self.whole.iter_mut().filter(|c| c.title == title) {
            if c.by.is_none() && c.no.is_none() {
                (c.by, c.places, self.fresh) = (Some(name.clone()), places(&c.code), true);
                c.at_press = texts.to_vec();
                continue;
            }
            let once_more = c.no.is_some() && looks_again(&name, c.by.as_deref()) && places(&c.code) > 0;
            if c.by.as_deref() != Some(&name) && !another_way(&name, c.by.as_deref()) && !once_more {
                other = true;
                continue;
            }
            // It handed itself in and was emptied: there is nothing to press.
            if !c.touched && (places(&c.code) <= c.places.max(1)) {
                if let Some(no) = &c.no {
                    return Some(Back::Refused(no.clone()));
                }
                if let Some(said) = c.answer.clone().filter(|_| c.held < 2) {
                    c.held += 1;
                    return Some(Back::Answered(said));
                }
            }
            // The first press of it did not go out or has no answer yet, or
            // this is another try with something else set.
            self.fresh = true;
            if c.touched || c.no.is_some() || c.answer.is_some() {
                (c.no, c.answer, c.held, c.touched, c.places) = (None, None, 0, false, places(&c.code));
                c.option = false;
                (c.before, c.at_press) = (texts.to_vec(), texts.to_vec());
                c.by = Some(name.clone());
            }
        }
        // A key of a pad, such as the one that clears it, changes nothing.
        if other && name.chars().count() > 1 {
            self.touch();
        }
        None
    }

    fn open(&self) -> bool {
        self.whole.iter().any(|c| c.no.is_none())
    }

    /// The page as it is now. An answer may be gone again a moment later.
    fn look(&mut self, title: &str, texts: &[String]) {
        for c in self.whole.iter_mut().filter(|c| c.no.is_none() && c.title == title) {
            let new = || texts.iter().filter(|t| !c.before.contains(t));
            if again::said_by(new().map(String::as_str)) != Some(again::Said::Went) {
                c.no = new().find(|t| again::says_no(t)).cloned();
            }
            if c.no.is_none() && c.by.is_some() && c.answer.is_none() {
                c.answer = texts.iter().find(|t| !c.at_press.contains(t) && !c.before.contains(t) && answers(t)).cloned();
            }
        }
    }

    /// `v` is about to go in. The page's own words when it may not.
    fn enter(&mut self, codes: &[String], v: &str, title: &str, texts: &[String], fields: &[String]) -> Option<String> {
        // The tick of a pad would hand in what is left there, or nothing.
        if ["✓", "✔", "↵", "⏎", "→"].contains(&v.trim()) {
            return self.held.clone();
        }
        let v = plain(v);
        if v.is_empty() {
            return None;
        }
        let next = format!("{}{v}", self.stream);
        // The same over itself: what was said of it still holds.
        let over = self.whole.iter().any(|c| c.title == title && c.no.is_some() && !c.touched && v == c.code && fields.iter().any(|f| plain(f).contains(&c.code)));
        if over {
            return None;
        }
        let refused = |code: &str| self.whole.iter().find(|c| c.code == code && c.title == title && c.no.is_some());
        // Another code of the request may begin in the same way.
        let another = codes.iter().any(|c| refused(c).is_none() && begun(&next, c) > 0);
        if !another {
            for c in codes {
                let Some(old) = refused(c) else { continue };
                // It still stands there: this is not a second time.
                let stands = fields.iter().any(|f| plain(f).contains(c.as_str()));
                // A part of it alone is the same one in another way.
                let part = v.len() >= 4 && v.len() < c.len() && c.contains(&v) && !codes.contains(&v);
                if part || !stands && (next.contains(c.as_str()) || begun(&next, c) > 0) {
                    // The rest of it is not to go in without its start.
                    let no = old.no.clone();
                    self.stream = if next.contains(c.as_str()) { String::new() } else { next };
                    self.held = no.clone();
                    return no;
                }
            }
        }
        if codes.iter().all(|c| begun(&self.stream, c) == 0) {
            self.before = texts.to_vec();
        }
        (self.stream, self.held) = (next, None);
        if codes.iter().all(|c| begun(&self.stream, c) == 0) {
            self.touch();
        }
        if let Some(c) = codes.iter().find(|c| self.stream.contains(c.as_str())) {
            // Typed anew just as it was: what the page answered still holds.
            if self.whole.iter().any(|w| w.code == *c && w.title == title && w.answer.is_some() && !w.touched) {
                self.stream.clear();
                return None;
            }
            self.whole.retain(|w| w.code != *c);
            self.whole.push(Code { code: c.clone(), title: title.into(), before: std::mem::take(&mut self.before), no: None, by: None, places: 0, at_press: Vec::new(), answer: None, held: 0, touched: false, option: false });
            self.stream.clear();
            self.fresh = true;
        }
        None
    }
}

impl Run<'_> {
    /// What the page says to a code that has just gone in whole.
    pub(super) fn code_refused(&mut self) -> Option<String> {
        if !self.entries.open() {
            return None;
        }
        // Nothing goes in here: this only looks.
        self.entered("", "");
        self.entries.whole.last().and_then(|c| c.no.clone())
    }

    /// Right after a code went in or was handed in: what the page answers may
    /// be gone again before the next look.
    pub(super) fn hear_code(&mut self, result: &mut Value) {
        if !std::mem::take(&mut self.entries.fresh) {
            return;
        }
        let t = Instant::now();
        while self.entries.open() && t.elapsed() < Duration::from_millis(700) && !self.ctl.stopped() {
            self.entered("", "");
            std::thread::sleep(Duration::from_millis(70));
        }
        if let Some(no) = self.entries.whole.last().and_then(|c| c.no.as_ref()) {
            result["page_says"] = json!(safety::short(no));
            // It did go in, whatever its field showed.
            self.typed_missing = None;
            if result["note"].is_null() {
                result["note"] = json!("the page said this to the code and may not show it for long. Don't enter or hand in the same code again: call done and say that it was not accepted, with these words");
            }
        }
    }

    /// Held back once: an option nobody named, right after a refused code.
    pub(super) fn unasked_option(&mut self, name: &str) -> Option<Value> {
        if self.playing() || self.entries.whole.iter().all(|c| c.no.is_none() && c.answer.is_none()) {
            return None;
        }
        let title = self.d.window_title().unwrap_or_default();
        let task = if self.cfg.spoken { self.heard.clone() } else { self.cfg.task.clone() };
        let no = self.entries.option(name, &task, &title)?;
        Some(json!({"ok": false, "error": format!("not set: the page has answered “{}” to this code, and neither the user nor that answer names “{}”. Looking it up again with something else set is not what the user asked for: call done, say what the page answered, and name this option as something they can try. Only if the page cannot answer without it, press it again", safety::short(&no), safety::short(name))}))
    }

    /// Something is about to be entered (`v`), or `name` to be pressed.
    pub(super) fn entered(&mut self, v: &str, name: &str) -> Option<Value> {
        let codes = codes(if self.cfg.spoken { &self.heard } else { &self.cfg.task });
        if codes.is_empty() || self.playing() || plain(v).is_empty() && self.entries.whole.is_empty() {
            return None;
        }
        let title = self.d.window_title().unwrap_or_default();
        let els = self.d.answer_texts();
        let (fields, rest): (Vec<_>, Vec<_>) = els.iter().partition(|e| matches!(e.role.as_str(), "AXTextField" | "AXTextArea" | "AXComboBox" | "AXSearchField"));
        let fields: Vec<String> = fields.iter().map(|e| e.value.clone()).collect();
        let texts: Vec<String> = rest.iter().filter(|e| !matches!(e.role.as_str(), "AXLink" | "AXButton" | "AXMenuItem" | "AXTab")).flat_map(|e| [&e.name, &e.value]).filter(|t| !t.trim().is_empty()).cloned().collect();
        self.entries.look(&title, &texts);
        let back = match self.entries.enter(&codes, v, &title, &texts, &fields) {
            // A digit of the code hands nothing in; a Return right behind it does.
            None if plain(v).is_empty() || name == "return" => self.entries.press(name, &title, &fields, &texts),
            no => no.map(Back::Refused),
        }?;
        let no = match back {
            Back::Refused(no) => no,
            Back::Answered(said) => {
                self.typed_missing = None;
                return Some(json!({"ok": false, "error": format!("not pressed: this code has been handed in already, and the page has answered since: “{}”. The same one once more would only be sent twice. Read the answer on the page, then call done and say what it is", safety::short(&said))}));
            }
        };
        // It did go in, and was turned down: nothing is missing.
        self.typed_missing = None;
        Some(json!({"ok": false, "error": format!("not done: the page says “{}” to this code, and it was entered as the user gave it. The same one would be wrong again, and one too many can lock it. Don't try to get it accepted in another way: call done, say that it was not accepted and what the page says, and leave it to the user", safety::short(&no))}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(task: &str, says: &[&str], keys: &[&str], after: &[&str]) -> Option<String> {
        let (codes, mut e) = (codes(task), Entries::default());
        let first = vec!["Enter the code".to_string(), "Three wrong tries lock the door".to_string()];
        for k in keys {
            assert_eq!(e.enter(&codes, k, "Door", &first, &[]), None, "{k}");
        }
        let now: Vec<String> = first.iter().cloned().chain(says.iter().map(|t| t.to_string())).collect();
        e.look("Door", &now);
        // The answer is gone again when the next one goes in.
        e.look("Door", &first);
        after.iter().find_map(|k| e.enter(&codes, k, "Door", &first, &[]))
    }

    #[test]
    fn a_refused_code_does_not_go_in_again() {
        let task = "Mở tủ bằng mã 4829-16 giúp tôi";
        let digits = ["4", "8", "2", "9", "1", "6"];
        for no in ["Mã mở cửa chưa được chấp nhận.", "Mã xác minh sai hoặc đã hết hạn", "Sorry, that one is no good", "We don't know this code", "Mã này không dùng được nữa", "Code expired"] {
            // Key by key, whole, in parts, and after a clear key.
            for (a, b) in [(&digits[..], &digits[..1]), (&["482916"], &["4"]), (&["482916"], &["482916"]), (&["482", "916"], &["482"]), (&digits[..], &["C", "4"])] {
                assert_eq!(run(task, &[no], a, b).as_deref(), Some(no), "{b:?}");
            }
        }
    }

    #[test]
    fn words_that_look_alike_without_their_marks_hide_no_answer() {
        for no in ["Không có hồ sơ nào mang số này.", "Không có dữ liệu cho số này", "Chưa có kết quả nào mang mã này"] {
            assert!(again::says_no(no), "{no}");
        }
        for other in ["Không có kết nối mạng", "Mã chưa đủ 6 ký tự", "Chưa nhập đủ số"] {
            assert!(!again::says_no(other), "{other}");
        }
        assert!(answers("Hồ sơ mang số này ở quầy 4") && !answers("Đang tra số này") && !answers("Vui lòng chờ trong giây lát"));
    }

    #[test]
    fn a_refused_code_is_not_looked_up_in_another_place() {
        let codes = codes("tra cứu chứng chỉ KT-2210-048");
        let go = |by: &str, next: &str, touched: bool, field: &str| {
            let (mut e, first) = (Entries::default(), vec!["Chứng chỉ".to_string()]);
            assert_eq!(e.enter(&codes, "KT-2210-048", "", &first, &[]), None);
            let f = vec![field.to_string()];
            assert!(e.press(by, "", &f, &first).is_none());
            e.look("", &["Chứng chỉ".into(), "Không có kết quả cho «KT-2210-048».".into()]);
            if touched {
                e.touch();
            }
            e.press(next, "", &f, &first).is_some()
        };
        let code = "KT-2210-048";
        for (by, next) in [("Tra cứu", "Tìm trong tất cả các khóa cũ"), ("return", "Search the archive too"), ("Find", "Look it up in all branches")] {
            assert!(go(by, next, false, code), "{next}");
            assert!(!go(by, next, true, code) && !go(by, next, false, ""), "{next}");
        }
        for (by, next) in [("Apply", "Search all shops"), ("Apply", "Place order"), ("Tra cứu", "Xem lịch thi"), ("Tra cứu", "Trang chủ")] {
            assert!(!go(by, next, false, code), "{next}");
        }
    }

    #[test]
    fn a_number_with_a_slash_is_a_code_and_a_part_of_it_is_no_other_one() {
        let of = |t: &str| codes(t);
        assert_eq!(of("tra hồ sơ cấp phép số GP-2024/01877 giúp tôi"), ["gp202401877"]);
        for none in ["họp ngày 12/05/2027", "open https://a.test/b1234567", "open docs/file2027x.txt", "mở /tmp/a1234567", "ann@b.test/x12345"] {
            assert!(of(none).is_empty(), "{none}: {:?}", of(none));
        }
        let go = |task: &str, second: &str| {
            let (codes, mut e) = (codes(task), Entries::default());
            e.enter(&codes, "GP-2024/01877", "", &[], &[]);
            e.press("Tra cứu", "", &["GP-2024/01877".to_string()], &[]);
            e.look("", &["Chưa tìm thấy hồ sơ nào khớp.".to_string()]);
            e.enter(&codes, second, "", &[], &["GP-2024/01877".to_string()]).is_some()
        };
        assert!(go("tra hồ sơ GP-2024/01877", "01877") && go("tra hồ sơ GP-2024/01877", "2024-01877"));
        assert!(!go("tra hồ sơ GP-2024/01877", "Lan") && !go("tra hồ sơ GP-2024/01877", "187") && !go("tra hồ sơ GP-2024/01877 hoặc 01877", "01877"));
    }

    #[test]
    fn after_a_refusal_an_option_nobody_named_is_held_once() {
        let task = "tra hồ sơ số GP-2024/01877, năm nộp 2022 nếu cần";
        let go = |no: Option<&str>, name: &str| {
            let (codes, mut e) = (codes("hồ sơ GP202401877"), Entries::default());
            e.enter(&codes, "GP202401877", "", &[], &[]);
            e.press("Tra cứu", "", &["GP202401877".to_string()], &[]);
            if let Some(no) = no {
                e.look("", &[no.to_string()]);
            }
            (e.option(name, task, "").is_some(), e.option(name, task, "").is_some())
        };
        let no = "Chưa tìm thấy hồ sơ nào khớp.";
        for name in ["2023", "Include products sold before 2019", "Kho lưu trữ cũ"] {
            assert_eq!(go(Some(no), name), (true, false), "{name}");
            assert_eq!(go(None, name), (false, false), "{name}");
        }
        assert_eq!(go(Some("Nothing on file for that serial."), "Include older products"), (true, false));
        assert_eq!(go(Some("Shipped on Monday, arrives Tuesday"), "Tell me by mail"), (false, false));
        // The user named it, the page asks for it, or it is a consent.
        for (no, name) in [(no, "2022"), ("Không tìm thấy trong năm 2024, hãy chọn 2023", "2023"), (no, "I agree to the terms"), (no, "Tôi đồng ý"), (no, "")] {
            assert_eq!(go(Some(no), name), (false, false), "{name}");
        }
    }

    #[test]
    fn a_pad_is_heard_too() {
        for no in ["ACCESS DENIED - code not recognised", "Vé không hợp lệ cho suất chiếu này."] {
            assert!(again::says_no(no), "{no}");
            assert_ne!(again::said_by([no].into_iter()), Some(again::Said::Went), "{no}");
            let (codes, mut e) = (codes("code 7319"), Entries::default());
            let (first, shown) = (vec!["Visitor entry".to_string(), "----".to_string()], vec!["Visitor entry".to_string(), "7319".to_string()]);
            for k in ["7", "3", "1", "9"] {
                assert_eq!(e.enter(&codes, k, "", &first, &[]), None);
            }
            // What the last digit did has been heard by now.
            assert!(std::mem::take(&mut e.fresh));
            e.look("", &shown);
            assert_eq!(e.enter(&codes, "#", "", &shown, &[]), None);
            assert_eq!(e.press("#", "", &[], &[]).is_none(), true);
            assert!(std::mem::take(&mut e.fresh));
            e.look("", &["Visitor entry".into(), no.into()]);
            assert!(e.enter(&codes, "7", "", &first, &[]).is_some(), "{no}");
        }
    }

    #[test]
    fn nor_is_it_handed_in_again_as_it_stands() {
        let codes = codes("PIN 4829");
        let start = || {
            let mut e = Entries::default();
            let f = ["4829".to_string()];
            e.enter(&codes, "4829", "", &[], &[]);
            assert!(e.press("Open", "", &f, &[]).is_none());
            e.look("", &["That one rings no bell".into()]);
            e
        };
        let (one, two) = (["4829".to_string()], ["4829".to_string(), "4829".to_string()]);
        let mut e = start();
        assert!(e.press("Open", "", &one, &[]).is_some() && e.press("return", "", &one, &[]).is_some());
        // Typed over itself, it is the same one; a key of the pad changes nothing.
        assert_eq!(e.enter(&codes, "4829", "", &[], &one), None);
        assert!(e.press("*", "", &one, &[]).is_none());
        assert!(e.press("Open", "", &one, &[]).is_some());
        // Something else was set or pressed, it stands in one more field, or
        // another one went in.
        let mut e = start();
        e.touch();
        assert!(e.press("Open", "", &one, &[]).is_none());
        let mut e = start();
        assert!(e.press("I agree", "", &one, &[]).is_none() && e.press("Open", "", &one, &[]).is_none());
        assert!(start().press("Open", "", &two, &[]).is_none());
        let mut e = start();
        assert!(e.enter(&codes, "ann@b.c", "", &[], &one).is_none() && e.press("Open", "", &one, &[]).is_none());
        // Held back by another check, and then pressed: that was the first.
        let mut e = Entries::default();
        e.enter(&codes, "4829", "", &[], &[]);
        assert!(e.press("Open", "", &one, &[]).is_none() && e.press("Open", "", &one, &[]).is_none());
        e.look("", &["That one rings no bell".into()]);
        assert!(e.press("Open", "", &one, &[]).is_some());
        // Nothing was said against it.
        let mut e = Entries::default();
        e.enter(&codes, "4829", "", &[], &[]);
        e.press("Open", "", &one, &[]);
        e.look("", &["Could not load: no connection".into()]);
        assert!(e.press("Open", "", &one, &[]).is_none());
    }

    #[test]
    fn nor_in_another_way() {
        let codes = codes("claim tag LT-48215");
        let one = ["LT-48215".to_string()];
        let first = vec!["Find your things".to_string()];
        // By Return, by the last letter of it or by a button, then otherwise.
        for (by, then, held) in [("return", "Search", true), ("return", "Tìm kiếm", true), ("", "Apply", true), ("", "return", true), ("Search", "return", true), ("Search", "Search all", true), ("Apply", "Try again", true), ("Apply", "Place order", false), ("return", "Cancel", false), ("return", "Umbrellas", false)] {
            for says in ["No such tag", "0 matches for “LT-48215”", "Status: waiting at the depot"] {
                let mut e = Entries::default();
                assert_eq!(e.enter(&codes, "LT-48215", "", &first, &[]), None);
                if !by.is_empty() {
                    assert!(e.press(by, "", &one, &first).is_none());
                }
                let now = vec![first[0].clone(), says.to_string()];
                e.look("", &now);
                // One that hands itself in is known by a refusal only.
                let held = held && (!by.is_empty() || says == "No such tag");
                assert_eq!(e.press(then, "", &one, &now).is_some(), held, "{by:?} {then} {says}");
                if held {
                    // Typed anew it is the same one.
                    e.enter(&codes, "LT-48215", "", &now, &one);
                    assert!(e.press(then, "", &one, &now).is_some(), "{by:?} {then} {says}");
                }
            }
        }
        // It is under way, or was lost: that is no answer.
        for says in ["Searching, one moment", "Could not load: no connection", "Đang tìm kiếm"] {
            let mut e = Entries::default();
            e.enter(&codes, "LT-48215", "", &first, &[]);
            e.press("return", "", &one, &first);
            e.look("", &[says.to_string()]);
            assert!(e.press("Search", "", &one, &[says.to_string()]).is_none(), "{says}");
        }
    }

    #[test]
    fn nor_does_the_rest_of_it() {
        let codes = codes("PIN 4829");
        let mut e = Entries::default();
        e.enter(&codes, "4829", "", &[], &[]);
        e.look("", &["Wrong PIN".into()]);
        for _ in 0..2 {
            assert!(["4", "8", "2", "9", "✓"].iter().all(|k| e.enter(&codes, k, "", &[], &[]).is_some()));
        }
        // Another one that the user has said since.
        assert!(["7", "✓", "⌫", "✕"].iter().all(|k| e.enter(&codes, k, "", &[], &[]).is_none()));
    }

    #[test]
    fn what_was_not_refused_may_go_in_again() {
        let (task, all) = ("Open the locker with PIN 482916", &["482916"][..]);
        // Nothing was said, it asks for the code once more, it is not whole
        // yet, or it went well.
        for says in [&[][..], &["Enter the PIN again to confirm it"], &["Nhập lại mã để xác nhận"], &["The code must have 6 digits, 5 are missing"], &["Chưa nhập đủ 6 số"], &["Thank you. Your order is confirmed"]] {
            assert_eq!(run(task, says, all, all), None, "{says:?}");
        }
        // Another code of the request, also one that begins the same way.
        assert_eq!(run("Try 482916, and if that fails 482555", &["Wrong code"], all, &["4", "8", "2", "5", "5", "5"]), None);
        // The user gave it twice, or it was something else.
        assert_eq!(run("Put 482916 in the first box and 482916 in the second", &["Wrong code"], all, all), None);
        assert_eq!(run(task, &["Wrong code"], all, &["hello", "7"]), None);
        // It stands in the field still, or this is another page.
        let (c, mut e) = (codes(task), Entries::default());
        e.enter(&c, "482916", "Door", &[], &[]);
        e.look("Door", &["Wrong code".into()]);
        assert_eq!(e.enter(&c, "482916", "Door", &[], &["482916".into()]), None);
        e.look("Door", &["Wrong code".into()]);
        assert_eq!(e.enter(&c, "482916", "Other", &[], &[]), None);
    }
}
