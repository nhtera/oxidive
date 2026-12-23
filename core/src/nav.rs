//! Voice navigation: scroll one screen or until told to stop, move through
//! slides, jump to a part of a page and find words on it, in Vietnamese and
//! English. A
//! request is matched whole, before any model call. A request that only
//! starts like one of these, or that asks for more, is left to the planner,
//! and so is a jump or a find that has no sure match on screen.

/// A navigation request.
#[derive(Debug, Clone, PartialEq)]
pub enum Nav {
    /// One smooth scroll: most of the visible height, or about a third of
    /// that ("một chút").
    Page { down: bool, little: bool },
    /// Scroll steadily until stopped, only when asked for in so many words.
    /// `pace` is added to the usual speed step.
    Glide { down: bool, pace: i32 },
    /// "nữa", "tiếp", "more": the last navigation once more, right after it.
    More,
    Slide(Slide),
    /// "next", "tiếp theo", "lùi lại" with no noun: a slide only when a slide
    /// app is in front, anything else is the planner's.
    Bare { next: bool },
    /// "trang tiếp theo", "page 5": a slide when a slide app is in front,
    /// anything else (the next page of a site) is the planner's.
    Sheet(Slide),
    Jump(Edge),
    /// A named part of the page. `full` keeps the word before the name
    /// ("chương 3"), which may be part of the heading.
    Section { name: String, full: String },
    Find(String),
    /// The next (or previous) match of the last find.
    FindStep { next: bool },
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Slide {
    Next,
    Prev,
    First,
    Last,
    Goto(u32),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Edge {
    Top,
    Middle,
    Bottom,
}

/// What a word or two means while the page is scrolling by itself.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Steer {
    Stop,
    Faster,
    Slower,
    Reverse,
    /// Scroll this way from now on; `pace` 0 keeps the speed.
    Go { down: bool, pace: i32 },
}

/// Lower case without diacritics: "Giá cả" and "gia ca" are the same.
pub fn fold(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars().flat_map(char::to_lowercase) {
        let b = match c {
            '\u{300}'..='\u{36f}' => continue,
            'à'..='å' | 'ā' | 'ă' | 'ą' | 'ạ'..='ặ' => 'a',
            'è'..='ë' | 'ē' | 'ė' | 'ę' | 'ě' | 'ẹ'..='ệ' => 'e',
            'ì'..='ï' | 'ĩ' | 'ī' | 'į' | 'ı' | 'ỉ' | 'ị' => 'i',
            'ò'..='ö' | 'ø' | 'ō' | 'ő' | 'ơ' | 'ọ'..='ợ' => 'o',
            'ù'..='ü' | 'ũ' | 'ū' | 'ů' | 'ű' | 'ư' | 'ụ'..='ự' => 'u',
            'ý' | 'ÿ' | 'ỳ'..='ỹ' => 'y',
            'đ' => 'd',
            'ç' | 'ć' | 'č' => 'c',
            'ñ' | 'ń' => 'n',
            c => c,
        };
        out.push(b);
    }
    out
}

/// A named part of a page or a document: a heading, a labelled region.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Part {
    pub text: String,
    /// heading, label, landmark or id.
    pub kind: String,
    /// How far its top is under the top of the view (negative: above it).
    pub y: f64,
}

/// Folded words only: "3. Bảng giá:" is "3 bang gia".
fn plain(s: &str) -> String {
    fold(s).split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ")
}

/// A title without its number: "3 2 bang gia" is "bang gia".
fn unnumbered(t: &str) -> &str {
    let mut r = t;
    if let Some(x) = ["phan ", "muc ", "chuong ", "section ", "chapter ", "part ", "bai "].iter().find_map(|p| r.strip_prefix(p)).filter(|x| x.starts_with(|c: char| c.is_ascii_digit())) {
        r = x;
    }
    while let Some((n, rest)) = r.split_once(' ') {
        if n.len() > 3 || !n.chars().all(|c| c.is_ascii_digit()) {
            break;
        }
        r = rest;
    }
    r
}

fn score(title: &str, name: &str, full: &str) -> i32 {
    if title == name || title == full {
        return 100;
    }
    let number = name.chars().all(|c| c.is_ascii_digit() || c == ' ');
    if number {
        // "chương 3", "mục 2.1": the title's own number, all of it.
        let after = |p: &str| title.strip_prefix(p).is_some_and(|r| r.starts_with(' ') && !r[1..].split(' ').next().is_some_and(|w| w.chars().all(|c| c.is_ascii_digit())));
        return if after(full) {
            98
        } else if after(name) {
            93
        } else {
            0
        };
    }
    let bare = unnumbered(title);
    if bare == name || bare == full {
        return 95;
    }
    let longer = title.split(' ').count() > name.split(' ').count() * 4 + 6;
    let spaced = format!(" {bare} ");
    if longer {
        0
    } else if bare.starts_with(&format!("{name} ")) {
        80
    } else if spaced.contains(&format!(" {name} ")) {
        70
    } else if name.contains(' ') && name.split(' ').all(|w| spaced.contains(&format!(" {w} "))) {
        60
    } else {
        0
    }
}

/// Which part `name` surely means, or None. A whole title wins; of several
/// with the same title, the next one after the top of the view, then the
/// first. A name that is only a piece of a title counts when it is a piece
/// of no other.
pub fn pick(parts: &[Part], name: &str, full: &str) -> Option<usize> {
    let (n, f) = (plain(name), plain(full));
    if n.is_empty() {
        return None;
    }
    let base: Vec<i32> = parts.iter().map(|p| score(&plain(&p.text), &n, &f)).collect();
    let top = *base.iter().max()?;
    if top < 60 {
        return None;
    }
    let mut at: Vec<usize> = if top >= 90 {
        let kind = |p: &Part| match p.kind.as_str() {
            "heading" => 3,
            "label" => 2,
            "landmark" => 1,
            _ => 0,
        };
        // The accents as said decide between "Giá" and "Già", then a heading
        // comes before a region or an id of the same name.
        let said = |p: &Part| i32::from(!name.is_ascii() && p.text.to_lowercase().contains(&name.to_lowercase()));
        let best = parts.iter().zip(&base).filter(|(_, b)| **b == top).map(|(p, _)| (said(p), kind(p))).max()?;
        (0..parts.len()).filter(|&i| base[i] == top && (said(&parts[i]), kind(&parts[i])) == best).collect()
    } else {
        // An id repeats what a heading says in other words: count titles.
        let titled: Vec<usize> = (0..parts.len()).filter(|&i| base[i] >= 60 && parts[i].kind != "id").collect();
        let hits = if titled.is_empty() { (0..parts.len()).filter(|&i| base[i] >= 60).collect() } else { titled };
        let first = plain(&parts[hits[0]].text);
        if hits.iter().any(|&i| plain(&parts[i].text) != first) {
            return None;
        }
        hits
    };
    // A part at the very top of the view is where the last jump went.
    let next = at.iter().copied().filter(|&i| parts[i].y > 140.0).min_by(|&a, &b| parts[a].y.total_cmp(&parts[b].y));
    at.sort_by(|&a, &b| parts[a].y.total_cmp(&parts[b].y));
    next.or(at.first().copied())
}

/// A spoken word against a word of a pattern. Typed without any diacritics
/// ("cuon xuong") still counts; a different accent does not: "đúng" (right)
/// is not "dừng" (stop).
fn same(word: &str, pattern: &str) -> bool {
    word == pattern || (word.is_ascii() && !pattern.is_ascii() && word == fold(pattern))
}

fn starts(w: &[&str], p: &str) -> Option<usize> {
    let p: Vec<&str> = p.split(' ').collect();
    (w.len() >= p.len() && w.iter().zip(&p).all(|(a, b)| same(a, b))).then_some(p.len())
}

fn ends(w: &[&str], p: &str) -> Option<usize> {
    let n = p.split(' ').count();
    (w.len() >= n && starts(&w[w.len() - n..], p).is_some()).then(|| w.len() - n)
}

fn is(w: &[&str], list: &[&str]) -> bool {
    list.iter().any(|p| starts(w, p) == Some(w.len()))
}

/// The words after the longest pattern of the list that `w` starts with.
fn after<'a, 'b>(w: &'a [&'b str], list: &[&str]) -> Option<&'a [&'b str]> {
    list.iter().filter_map(|p| starts(w, p)).max().map(|n| &w[n..])
}

fn before<'a, 'b>(w: &'a [&'b str], list: &[&str]) -> Option<&'a [&'b str]> {
    list.iter().filter_map(|p| ends(w, p)).min().map(|n| &w[..n])
}

const POLITE_FIRST: [&str; 24] = [
    "please", "làm ơn", "vui lòng", "hãy", "giúp tôi", "giúp mình", "giúp", "cho tôi", "cho mình", "bạn", "oxidive", "hey", "ok", "okay", "can you", "could you", "now", "bây giờ", "giờ", "à", "ừ", "ờ",
    "nhờ bạn", "rồi",
];
/// Ends that are never part of a name.
const POLITE_LAST: [&str; 17] = [
    "please", "nhé", "nha", "ạ", "giúp tôi", "giúp mình", "cho tôi", "cho mình", "hộ tôi", "hộ mình", "giùm tôi", "giùm mình", "for me", "thanks", "thank you", "cảm ơn", "giúp tôi với",
];
/// Ends that may be ("hướng đi"): dropped only where no name can stand.
const LOOSE_LAST: [&str; 7] = ["đi", "nào", "với", "luôn", "now", "thôi", "cái"];

fn strip<'a, 'b>(mut w: &'a [&'b str]) -> &'a [&'b str] {
    while let Some(r) = after(w, &POLITE_FIRST).filter(|r| !r.is_empty()) {
        w = r;
    }
    while let Some(r) = before(w, &POLITE_LAST).filter(|r| !r.is_empty()) {
        w = r;
    }
    w
}

fn loose<'a, 'b>(mut w: &'a [&'b str]) -> &'a [&'b str] {
    while let Some(r) = before(w, &LOOSE_LAST).or_else(|| before(w, &POLITE_LAST)).filter(|r| !r.is_empty()) {
        w = r;
    }
    w
}

/// Lower case, without the punctuation a transcriber puts at the ends.
pub(crate) fn clean(text: &str) -> String {
    let s = text.trim().trim_end_matches(['.', '!', '?', '…', ',']).trim().to_lowercase();
    // "Scroll down, please": the comma parts no second request.
    let s = s.strip_suffix(", please").map(|r| format!("{r} please")).unwrap_or(s);
    // "Slide", as the Vietnamese recognizer spells it.
    let s = ["su lai", "sờ lai", "sơ lai", "xờ lai"].iter().fold(format!(" {s} "), |s, x| s.replace(&format!(" {x} "), " slide ")).trim().to_string();
    let s = ["ok, ", "okay, ", "please, "].iter().find_map(|p| s.strip_prefix(p)).unwrap_or(&s).to_string();
    // Half English, half Vietnamese: "scroll xuống cuối trang", "jump đến phần
    // giá", "back lại slide trước".
    for (en, vi, next) in [("scroll", "cuộn", &["xuống", "lên", "đến", "tới", "về", "tiếp", "nhanh", "chậm", "từ"][..]), ("jump", "nhảy", &["đến", "tới", "xuống", "lên", "về", "sang"][..]), ("back", "quay", &["lại", "về"][..])] {
        if let Some(rest) = s.strip_prefix(en).and_then(|r| r.strip_prefix(' ')).filter(|r| r.split(' ').next().is_some_and(|w| next.contains(&w))) {
            return format!("{vi} {rest}");
        }
    }
    // "cuộn" is misheard as "của", "cuốn" or "cuộc"; before these words it
    // can only be "cuộn".
    match s.split_once(' ') {
        Some(("của" | "cuốn" | "cuộc" | "cuộn", rest)) if ["liên tục", "xuống", "lên", "tiếp", "trang"].iter().any(|p| rest.starts_with(p)) => format!("cuộn {rest}"),
        _ => s,
    }
}

/// The request without its polite words and end punctuation.
pub fn bare(text: &str) -> String {
    let s = clean(text);
    let all: Vec<&str> = s.split_whitespace().collect();
    loose(strip(&all)).join(" ")
}

fn word_number(w: &[&str]) -> Option<u32> {
    fn unit(w: &str) -> Option<u32> {
        const VI: [&str; 10] = ["không", "một", "hai", "ba", "bốn", "năm", "sáu", "bảy", "tám", "chín"];
        const EN: [&str; 21] = [
            "zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve", "thirteen", "fourteen", "fifteen", "sixteen", "seventeen", "eighteen", "nineteen", "twenty",
        ];
        VI.iter().position(|p| *p == w).or_else(|| EN.iter().position(|p| *p == w)).map(|n| n as u32).or(match w {
            "mốt" => Some(1),
            "tư" => Some(4),
            "lăm" | "nhăm" => Some(5),
            "bẩy" => Some(7),
            _ => None,
        })
    }
    let tens = |w: &str| ["twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety"].iter().position(|p| *p == w).map(|n| (n as u32 + 2) * 10);
    let n = match w {
        [a] => a.parse().ok().or_else(|| unit(a)).or_else(|| tens(a)).or((*a == "mười").then_some(10)),
        ["mười", b] => unit(b).map(|b| 10 + b),
        [a, "mươi"] => unit(a).map(|a| a * 10),
        [a, "mươi", b] => Some(unit(a)? * 10 + unit(b)?),
        [a, b] => Some(tens(a)? + unit(b)?),
        _ => None,
    };
    n.filter(|n| (1..=999).contains(n))
}

/// A scroll: one screen by default, on and on when the words say so.
/// None when they ask for something else (a number, a place).
fn scroll(w: &[&str]) -> Option<Nav> {
    let w = loose(w);
    // "go down" alone may be about anything; "a bit" makes it the page.
    const BIT: [&str; 5] = ["a bit", "a little", "a little bit", "a bit more", "a little more"];
    if after(w, &["go down", "move down"]).is_some_and(|r| is(r, &BIT)) {
        return Some(Nav::Page { down: true, little: true });
    }
    if after(w, &["go up", "go back up", "move up"]).is_some_and(|r| is(r, &BIT)) {
        return Some(Nav::Page { down: false, little: true });
    }
    // "Scroll xuống một chút" reaches here without its English word.
    if w.len() > 1 && (same(w[0], "xuống") || same(w[0], "lên")) && is(&w[1..], &["một chút", "một tí", "một xíu", "chút nữa", "một chút nữa", "tí nữa"]) {
        return Some(Nav::Page { down: same(w[0], "xuống"), little: true });
    }
    const VERB: [&str; 14] = [
        "cuộn trang", "cuộn màn hình", "cuộn", "kéo trang", "kéo màn hình", "kéo", "lướt", "scroll the page", "scroll this page", "scroll", "scrolling", "autoscroll", "auto-scroll", "auto scroll",
    ];
    let (start, mut on) = match after(w, &["tiếp tục", "cứ", "tự động", "tự", "bắt đầu", "keep", "keep on", "start", "continue", "begin"]) {
        Some(r) => (r, true),
        None => (w, w.first().is_some_and(|x| x.starts_with("auto"))),
    };
    let mut r = after(start, &VERB)?;
    let drag = same(start[0], "kéo");
    if !on && is(r, &["nữa", "tiếp", "tiếp nữa", "thêm", "thêm nữa", "more", "some more", "again"]) && !drag {
        return Some(Nav::More);
    }
    let (mut down, mut pace, mut little) = (None, 0, false);
    while !r.is_empty() {
        let mut best: Option<(&[&str], u8)> = None;
        let table: [(&[&str], u8); 8] = [
            (&["xuống", "xuống dưới", "xuống phía dưới", "down", "downwards", "back down"], 0),
            (&["lên", "lên trên", "lên phía trên", "up", "upwards", "back up"], 1),
            (
                &[
                    "liên tục", "mãi", "mãi mãi", "đều đều", "đều", "không dừng", "continuously", "steadily", "nonstop", "non-stop", "đến khi tôi bảo dừng", "đến khi tôi nói dừng", "cho đến khi tôi bảo dừng", "cho đến khi tôi nói dừng",
                    "cho tới khi tôi bảo dừng", "cho tới khi tôi nói dừng", "tới khi tôi bảo dừng", "đến khi mình bảo dừng", "đến khi nào tôi bảo dừng", "until i say stop", "until i tell you to stop", "till i say stop",
                ],
                2,
            ),
            (&["từ từ thôi", "từ từ", "chầm chậm", "chậm thôi", "chậm chậm", "chậm rãi", "thật chậm", "chậm", "slowly", "slow"], 3),
            (&["nhanh lên", "thật nhanh", "nhanh", "quickly", "fast"], 4),
            (&["một chút", "một tí", "một xíu", "chút", "tí", "xíu", "một ít", "chút xíu", "một chút xíu", "một chút nữa", "chút nữa", "tí nữa", "a little", "a bit", "a little bit", "slightly", "a little more", "a bit more"], 5),
            (&["nữa", "thêm", "thêm nữa", "tiếp", "một đoạn", "một trang", "more", "again", "trang", "trang này", "trang web", "the page", "this page"], 6),
            (&["on"], 7),
        ];
        for (list, k) in table {
            if let Some(rest) = after(r, list).filter(|x| best.is_none_or(|b| x.len() < b.0.len())) {
                best = Some((rest, k));
            }
        }
        let (rest, k) = best?;
        r = rest;
        match k {
            0 | 1 if down.is_some() => return None,
            0 | 1 => down = Some(k == 0),
            2 => on = true,
            3 => {
                on = true;
                pace = -1;
            }
            4 => pace = 1,
            5 => little = true,
            _ => {}
        }
    }
    // "kéo" alone is also to drag: it needs a direction.
    match (on, down) {
        (true, None) if drag => None,
        (true, _) if little => None,
        (true, d) => Some(Nav::Glide { down: d.unwrap_or(true), pace }),
        (false, d) => Some(Nav::Page { down: d?, little }),
    }
}

const GO: [&str; 37] = [
    "chuyển sang", "chuyển tới", "chuyển đến", "chuyển về", "chuyển qua", "chuyển", "sang", "qua", "tới", "đến", "đi tới", "đi đến", "đi qua", "nhảy tới", "nhảy đến", "nhảy về", "nhảy sang", "nhảy", "về", "quay lại", "quay về", "trở lại",
    "lùi lại", "lùi về", "xem", "go to the", "go to", "go back to the", "go back to", "jump to the", "jump to", "show the", "show", "move to the", "move to", "the", "skip to",
];

fn sheet(w: &[&str]) -> Option<Nav> {
    let w = loose(w);
    let w = after(w, &GO).filter(|r| !r.is_empty()).unwrap_or(w);
    if is(w, &["next page"]) {
        return Some(Nav::Sheet(Slide::Next));
    }
    if is(w, &["previous page", "prev page"]) {
        return Some(Nav::Sheet(Slide::Prev));
    }
    let r = after(w, &["trang số", "trang thứ", "trang", "page number", "page"])?;
    if is(r, &["tiếp", "tiếp theo", "sau", "kế", "kế tiếp"]) {
        return Some(Nav::Sheet(Slide::Next));
    }
    if is(r, &["trước", "trước đó"]) {
        return Some(Nav::Sheet(Slide::Prev));
    }
    word_number(r).map(|n| Nav::Sheet(Slide::Goto(n)))
}

fn slide(w: &[&str]) -> Option<Nav> {
    let w = loose(w);
    if is(w, &["chuyển slide", "qua slide", "next slide please", "advance the slide"]) {
        return Some(Nav::Slide(Slide::Next));
    }
    if is(w, &["lùi slide", "lùi một slide", "lùi lại một slide", "lùi 1 slide", "lùi lại slide", "slide back", "go back a slide", "go back one slide", "back one slide", "back a slide"]) {
        return Some(Nav::Slide(Slide::Prev));
    }
    let w = after(w, &GO).filter(|r| !r.is_empty()).unwrap_or(w);
    if let Some(r) = after(w, &["slide số", "slide thứ", "slide number", "slide", "slides", "slai", "trang chiếu số", "trang chiếu"]) {
        if is(r, &["tiếp", "tiếp theo", "sau", "kế", "kế tiếp", "tới", "kế sau"]) {
            return Some(Nav::Slide(Slide::Next));
        }
        if is(r, &["trước", "trước đó", "lùi", "phía trước", "vừa rồi"]) {
            return Some(Nav::Slide(Slide::Prev));
        }
        if is(r, &["đầu", "đầu tiên", "thứ nhất"]) {
            return Some(Nav::Slide(Slide::First));
        }
        if is(r, &["cuối", "cuối cùng", "sau cùng"]) {
            return Some(Nav::Slide(Slide::Last));
        }
        return word_number(r).map(|n| Nav::Slide(Slide::Goto(n)));
    }
    let r = before(w, &["slide"])?;
    let s = if is(r, &["next"]) {
        Slide::Next
    } else if is(r, &["previous", "prev", "last one", "preceding"]) {
        Slide::Prev
    } else if is(r, &["first"]) {
        Slide::First
    } else if is(r, &["last", "final"]) {
        Slide::Last
    } else {
        return None;
    };
    Some(Nav::Slide(s))
}

fn jump(w: &[&str]) -> Option<Nav> {
    let w = loose(w);
    if is(w, &["scroll all the way down", "go all the way down", "all the way down"]) {
        return Some(Nav::Jump(Edge::Bottom));
    }
    if is(w, &["scroll all the way up", "scroll all the way back up", "go all the way up", "all the way up"]) {
        return Some(Nav::Jump(Edge::Top));
    }
    let r = after(
        w,
        &[
            "cuộn lên", "cuộn xuống", "cuộn về", "cuộn đến", "cuộn tới", "kéo lên", "kéo xuống", "kéo về", "kéo đến", "kéo tới", "lướt lên", "lướt xuống", "nhảy lên", "nhảy xuống", "nhảy đến", "nhảy tới", "nhảy về", "đi đến", "đi tới",
            "đi lên", "đi xuống", "quay lại", "quay về", "trở về", "trở lại", "lên", "xuống", "về", "đến", "tới", "go to the", "go to", "go back to the", "go back to", "back to the", "back to", "jump to the", "jump to",
            "scroll to the", "scroll to", "scroll up to the", "scroll down to the", "scroll up to", "scroll down to", "scroll all the way to the",
        ],
    )
    .filter(|r| !r.is_empty());
    let verb = r.is_some();
    let mut r = r.unwrap_or(w);
    if let Some(x) = after(r, &["the", "tận", "tuốt", "very"]) {
        r = x;
    }
    let page = before(r, &["của trang này", "của trang", "trang này", "trang web", "trang", "of the page", "of this page", "of page", "bài viết", "bài", "tài liệu", "of the document"]);
    let (r, named) = match page {
        Some(x) if !x.is_empty() => (x, true),
        _ => (r, false),
    };
    let edge = if is(r, &["đầu", "trên cùng", "top", "đỉnh", "beginning", "start"]) {
        Edge::Top
    } else if is(r, &["cuối", "dưới cùng", "cuối cùng", "bottom", "end", "đáy", "chân"]) {
        Edge::Bottom
    } else if is(r, &["giữa", "chính giữa", "middle", "center", "centre"]) {
        Edge::Middle
    } else {
        return None;
    };
    // A bare "đầu", "end" or "start" is not a request to move.
    (named || is(r, &["top", "bottom", "trên cùng", "dưới cùng"]) || (verb && !is(r, &["start", "beginning", "giữa", "center", "centre", "middle"]))).then_some(Nav::Jump(edge))
}

/// A name with no second request in it.
fn one_name(w: &[&str], max: usize) -> bool {
    !w.is_empty() && w.len() <= max && !w.iter().any(|x| matches!(*x, "rồi" | "then") || x.ends_with([',', ';'])) && !w.windows(2).any(|p| matches!(p, ["sau", "đó"] | ["xong", "thì"]))
}

const PART: [&str; 10] = ["phần", "mục", "đoạn", "chương", "tiêu đề", "section", "chapter", "heading", "part", "khu vực"];
/// What a jump can also go to and this lane does not know: the planner's.
const NOT_A_PART: [&str; 26] = [
    "trang", "slide", "tab", "phút", "giây", "dòng", "ô", "bài", "video", "cửa sổ", "app", "ứng dụng", "thư mục", "page", "minute", "line", "cell", "window", "folder", "http", "ngày", "the next", "next", "tiếp theo", "the previous", "previous",
];

fn section(w: &[&str]) -> Option<Nav> {
    let move_to = [
        "nhảy đến", "nhảy tới", "nhảy xuống", "nhảy lên", "nhảy về", "đi đến", "đi tới", "đi xuống", "đi lên", "di chuyển đến", "di chuyển tới", "di chuyển xuống", "di chuyển lên", "chuyển đến", "chuyển tới", "chuyển xuống", "chuyển lên",
        "cuộn đến", "cuộn tới", "cuộn xuống", "cuộn xuống đến", "cuộn xuống tới", "cuộn lên", "cuộn lên đến", "cuộn lên tới", "kéo đến", "kéo tới", "kéo xuống", "kéo xuống đến", "kéo xuống tới", "kéo lên", "kéo lên đến", "kéo lên tới", "lướt đến",
        "lướt tới", "lướt xuống", "lướt lên", "quay lại", "quay về", "trở lại", "trở về", "đến", "tới", "xuống", "lên", "về", "go to the", "go to", "go back to the", "go back to", "go down to the", "go up to the", "jump to the", "jump to",
        "skip to the", "skip to", "scroll to the", "scroll to", "scroll down to the", "scroll down to", "scroll up to the", "scroll up to", "take me to the", "take me to", "show me the", "show me",
    ];
    // These say "somewhere on this page" without a word for a part.
    let sure = [
        "nhảy đến", "nhảy tới", "cuộn đến", "cuộn tới", "cuộn xuống đến", "cuộn xuống tới", "cuộn lên đến", "cuộn lên tới", "kéo xuống đến", "kéo xuống tới", "kéo lên đến", "kéo lên tới", "lướt đến", "lướt tới", "jump to the", "jump to",
        "skip to the", "skip to", "scroll to the", "scroll to", "scroll down to the", "scroll down to", "scroll up to the", "scroll up to",
    ];
    let mut r = after(w, &move_to)?;
    if let Some(x) = before(r, &["trong trang này", "trong trang", "trên trang này", "trên trang", "của trang này", "của trang", "on this page", "on the page", "of this page", "of the page", "in this page"]) {
        r = x;
    }
    // "nhảy đến phần giá đi": the last word is a particle, but not in "hướng đi".
    if r.len() > 2 && same(r[r.len() - 1], "đi") && !matches!(r[r.len() - 2], "hướng" | "đường" | "lối" | "chuyến" | "bước" | "huong" | "duong" | "loi") {
        r = &r[..r.len() - 1];
    }
    let (name, part) = if let Some(n) = after(r, &PART).filter(|n| !n.is_empty()) {
        (n, true)
    } else if let Some(n) = before(r, &["section", "chapter", "heading", "part"]).filter(|n| !n.is_empty()) {
        (n, true)
    } else {
        (r, false)
    };
    if !part && (after(w, &sure).is_none() || after(name, &NOT_A_PART).is_some()) {
        return None;
    }
    let name = after(name, &["có tên là", "có tên", "tên là", "called", "named", "nói về", "về", "about"]).filter(|n| !n.is_empty()).unwrap_or(name);
    // "this part", "the next section": which one is a matter of looking.
    if !one_name(name, 10) || is(name, &["này", "đó", "kia", "tiếp", "tiếp theo", "sau", "trước", "khác", "next", "previous", "this", "that", "it", "đây", "here", "there"]) || looks_like_address(name) {
        return None;
    }
    let unquote = |s: String| s.trim_matches(['"', '“', '”', '\'', '«', '»', ':']).trim().to_string();
    Some(Nav::Section { name: unquote(name.join(" ")), full: unquote(r.join(" ")) })
}

fn looks_like_address(w: &[&str]) -> bool {
    w.len() == 1 && (w[0].contains("://") || (w[0].contains('.') && w[0].rsplit('.').next().is_some_and(|t| t.len() >= 2 && t.chars().all(|c| c.is_ascii_alphabetic()))))
}

fn find(w: &[&str]) -> Option<Nav> {
    let here = [
        "trong trang này", "trong trang web này", "trong trang web", "trong trang", "trên trang này", "trên trang web này", "trên trang web", "trên trang", "ở trang này", "ở trong trang này", "ở trong trang", "trong bài này", "trong bài viết này",
        "trong bài viết", "trong bài", "trong tài liệu này", "trong tài liệu", "on this page", "on the page", "in this page", "in the page", "on page", "in this document", "in the document", "in this article", "on this website", "on this webpage",
    ];
    // "Where does it say warranty": words to look for, when they are few.
    if let Some(q) = after(w, &["where does it say", "where does it mention"]).filter(|q| one_name(q, 3)) {
        return Some(Nav::Find(q.join(" ").trim_matches(['"', '“', '”', '\'']).to_string()));
    }
    let r = after(w, &["tìm kiếm", "tìm", "tìm cho tôi", "tìm giúp tôi", "tìm giúp mình", "kiếm", "find me", "find", "search for", "search", "look for", "locate"])?;
    let (q, on_page) = match before(r, &here) {
        Some(q) => (q, true),
        // "search this page for refunds", "tìm trong trang này chữ hoàn tiền"
        None => match after(r, &here).or_else(|| after(r, &["this page for", "the page for", "this document for", "on this page for", "in this page for"])) {
            Some(q) => (q, true),
            None => (r, false),
        },
    };
    if q.is_empty() || !one_name(q, 10) {
        return None;
    }
    let joined = q.join(" ");
    let inner = joined.trim_matches(['"', '“', '”', '\'', '«', '»']).trim();
    let quoted = inner.len() < joined.len() && joined.starts_with(['"', '“', '\'', '«']);
    // "chữ ký", "chữ số": the word itself is part of what is looked for.
    const COMPOUND: [&str; 12] = ["ký", "kí", "số", "viết", "cái", "nôm", "hán", "nho", "thập", "tín", "in", "đậm"];
    let marked = after(q, &["từ khóa", "từ khoá", "cụm từ", "dòng chữ", "chữ", "the words", "the word", "the phrase", "the text", "words", "word", "phrase", "text"])
        .filter(|n| !n.is_empty() && !(same(q[0], "chữ") && COMPOUND.iter().any(|c| same(n[0], c))));
    let word = after(q, &["từ", "từ ngữ"]).filter(|n| !n.is_empty() && on_page);
    // Another place to look, or a search with a condition, is a task.
    let place = q.iter().any(|x| matches!(*x, "google" | "youtube" | "facebook" | "bing" | "tiktok" | "gmail" | "mạng" | "internet" | "web" | "email" | "finder"));
    if place && !quoted && !(on_page && marked.is_some()) {
        return None;
    }
    let query = match (marked.or(word), quoted) {
        (Some(n), _) => n.join(" "),
        (None, true) => inner.to_string(),
        (None, false) if on_page => {
            // "tìm lỗi chính tả", "find the cheapest one", "tìm tất cả...":
            // something to work out, not words to look for.
            let first = q[0];
            if matches!(first, "all" | "every" | "how" | "why" | "what" | "where" | "which" | "who" | "và" | "and" | "cách" | "xem" | "mọi" | "errors" | "typos" | "mistakes" | "out" | "something" | "gì" | "cái")
                || after(q, &["tất cả", "tại sao", "vì sao", "lỗi chính tả", "có gì", "the cheapest", "the best", "the most", "the first", "the last", "cho", "toàn bộ", "những", "các"]).is_some()
                || q.last().is_some_and(|l| matches!(*l, "nhất" | "gì" | "đâu"))
            {
                return None;
            }
            q.strip_prefix(&["the"]).unwrap_or(q).join(" ")
        }
        _ => return None,
    };
    let query = query.trim_matches(['"', '“', '”', '\'', '«', '»', ':']).trim().to_string();
    // "tìm chữ X trong file báo cáo": somewhere else than this page.
    let elsewhere = !on_page && !quoted && query.split(' ').any(|x| matches!(x, "trong" | "trên" | "ở" | "in" | "on"));
    (!query.is_empty() && !elsewhere).then_some(Nav::Find(query))
}

/// The navigation request a whole utterance stands for, or None.
pub fn parse(text: &str) -> Option<Nav> {
    parse_once(text).or_else(|| parse_once(&without_stutter(text)?))
}

/// "Cu cuộn xuống xuống cuối trang": how the Mac's recognizer sometimes writes
/// the first sounds of a sentence, a part of the word and then the word, or a
/// word twice. None when nothing is said twice.
fn without_stutter(text: &str) -> Option<String> {
    let all: Vec<&str> = text.split_whitespace().collect();
    if all.len() < 3 || all.len() > 9 {
        return None;
    }
    let low: Vec<String> = all.iter().map(|w| fold(w)).collect();
    let kept: Vec<&str> = (0..all.len())
        .filter(|&i| low.get(i + 1).is_none_or(|next| *next != low[i] && !(i == 0 && next.starts_with(&low[0]))))
        .map(|i| all[i])
        .collect();
    (kept.len() < all.len()).then(|| kept.join(" "))
}

fn parse_once(text: &str) -> Option<Nav> {
    // Text selected in the front app comes with a typed request; a move on
    // the page is about the page.
    let text = text.split("\n\nThe text selected in ").next().unwrap_or(text);
    let s = clean(text);
    if s.is_empty() || s.len() > 160 || s.contains('\n') {
        return None;
    }
    let all: Vec<&str> = s.split_whitespace().collect();
    let w = strip(&all);
    // A comma, a second sentence: more than one request.
    if w.iter().rev().skip(1).any(|x| x.ends_with([',', ';']) || (x.ends_with(['.', '!', '?']) && !x.trim_end_matches('.').chars().all(|c| c.is_ascii_digit() || c == '.'))) {
        return None;
    }
    if is(loose(w), &["nữa", "tiếp", "tiếp nữa", "thêm nữa", "nữa nữa", "một lần nữa", "lần nữa", "thêm lần nữa", "tiếp tục", "more", "again", "once more", "one more time", "some more", "more more", "bit more", "a bit more", "little more", "a little more", "little bit more", "a little bit more", "continue", "keep going"]) {
        return Some(Nav::More);
    }
    if is(loose(w), &["tiếp theo", "kế tiếp", "next", "next one", "qua tiếp"]) {
        return Some(Nav::Bare { next: true });
    }
    if is(loose(w), &["lùi lại", "lùi", "previous", "prev", "trước đó"]) {
        return Some(Nav::Bare { next: false });
    }
    let l = loose(w);
    let l = after(l, &["đến", "tới", "go to", "go to the", "sang", "xem", "the", "chuyển sang", "chuyển đến"]).filter(|r| !r.is_empty()).unwrap_or(l);
    if is(l, &["kết quả tiếp", "kết quả tiếp theo", "kết quả sau", "kết quả kế tiếp", "chỗ tiếp theo", "next match", "next result", "find next", "tìm tiếp", "tìm kết quả tiếp theo"]) {
        return Some(Nav::FindStep { next: true });
    }
    if is(l, &["kết quả trước", "kết quả trước đó", "chỗ trước", "previous match", "previous result", "find previous", "tìm ngược lại"]) {
        return Some(Nav::FindStep { next: false });
    }
    slide(w).or_else(|| sheet(w)).or_else(|| jump(w)).or_else(|| scroll(w)).or_else(|| section(w)).or_else(|| find(w))
}

/// Whether these words are a whole command that needs no planner and no
/// more words. Names that run on ("find …", "go to section …") are not.
pub fn whole_command(text: &str) -> bool {
    parse(text).is_some_and(|n| !matches!(n, Nav::Find(_) | Nav::Section { .. })) || matches!(steer(text), Some(Steer::Stop)) || crate::instant::spoken(text).is_some() || crate::game::command(text).is_some() || crate::game::again(text)
}

/// Whether a clause of a longer request goes to a place: the one-jump scroll
/// must not run for it ("cuộn xuống cuối trang" moved five steps).
pub fn has_destination(text: &str) -> bool {
    matches!(parse(text), Some(Nav::Jump(_) | Nav::Section { .. } | Nav::Find(_)))
}

/// What the words mean while the page scrolls by itself.
pub fn steer(text: &str) -> Option<Steer> {
    let s = clean(text).replace([',', '.', '!'], " ");
    let all: Vec<&str> = s.split_whitespace().collect();
    if all.is_empty() || all.len() > 8 {
        return None;
    }
    let w = strip(&all);
    let l = loose(w);
    // "dùng", "đừng", "đứng" and "rừng" alone are what "dừng" is misheard as.
    const STOP: [&str; 43] = [
        "stop lại",
        "rừng", "rừng lại",
        "dừng", "dừng lại", "dừng cuộn", "dừng ở đây", "dừng lại ở đây", "dừng đây", "ngừng", "ngừng lại", "ngưng", "ngưng lại", "đứng", "đứng lại", "đứng yên", "dùng lại", "dùng", "đừng", "thôi", "đủ rồi", "được rồi", "khoan", "khoan đã", "chờ đã",
        "ở đây", "đây rồi", "tới đây thôi", "đến đây thôi", "hết", "stop", "stop it", "stop here", "stop there", "stop scrolling", "stop now", "halt", "pause", "wait", "hold on", "enough", "that's enough", "tạm dừng",
    ];
    // "dừng dừng", "stop stop stop"
    let once = !l.is_empty() && l.iter().all(|x| same(x, l[0]));
    if is(w, &STOP) || is(l, &STOP) || (once && is(&l[..1], &["dừng", "stop", "thôi", "ngừng"])) {
        return Some(Steer::Stop);
    }
    if is(l, &["nhanh hơn", "nhanh hơn nữa", "nhanh lên", "nhanh nữa", "nhanh", "nhanh hơn một chút", "nhanh hơn chút", "nhanh chút", "cuộn nhanh hơn", "cuộn nhanh lên", "faster", "go faster", "speed up", "a bit faster", "a little faster", "much faster", "scroll faster", "tăng tốc"]) {
        return Some(Steer::Faster);
    }
    if is(l, &["chậm lại", "chậm hơn", "chậm hơn nữa", "chậm", "chậm lại một chút", "chậm lại chút", "chậm hơn một chút", "chậm chút", "chậm nữa", "cuộn chậm lại", "cuộn chậm hơn", "từ từ", "slower", "go slower", "slow down", "a bit slower", "a little slower", "scroll slower", "giảm tốc"]) {
        return Some(Steer::Slower);
    }
    if is(l, &["ngược lại", "đổi chiều", "đảo chiều", "quay ngược lại", "reverse", "other way", "the other way", "go the other way"]) {
        return Some(Steer::Reverse);
    }
    if is(l, &["xuống", "xuống dưới", "đi xuống", "down", "go down", "xuống tiếp"]) {
        return Some(Steer::Go { down: true, pace: 0 });
    }
    if is(l, &["lên", "lên trên", "đi lên", "up", "go up", "go back up", "quay lên", "lên lại"]) {
        return Some(Steer::Go { down: false, pace: 0 });
    }
    match parse(text) {
        Some(Nav::Glide { down, pace }) => Some(Steer::Go { down, pace }),
        Some(Nav::Page { down, .. }) => Some(Steer::Go { down, pace: 0 }),
        _ => None,
    }
}

/// Whether what was heard so far may still become a word that steers: only
/// then is a scroll held a little longer.
pub fn may_steer(text: &str) -> bool {
    let s = clean(text);
    let w: Vec<&str> = s.split_whitespace().collect();
    if w.len() > 4 {
        return false;
    }
    steer(&s).is_some()
        || w.last().is_none_or(|x| {
            ["dừng", "ngừng", "đứng", "thôi", "nhanh", "chậm", "ngược", "cuộn", "kéo", "stop", "slow", "speed", "scroll", "faster", "slower", "go", "làm", "hãy", "ok", "please"].iter().any(|p| same(x, p))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whole_commands_end_a_turn_early_and_nothing_else_does() {
        for t in ["cuộn xuống", "Scroll down", "dừng", "hoàn tác", "lên đầu trang", "slide tiếp theo", "bật game mode", "ván nữa"] {
            assert!(whole_command(t), "{t}");
        }
        for t in ["mở ghi chú", "tìm chữ bảo hành", "đến phần bảng giá", "gửi thư này đi", "", "viết danh sách mua sắm", "open notes"] {
            assert!(!whole_command(t), "{t}");
        }
    }

    fn sec(t: &str) -> Option<String> {
        match parse(t) {
            Some(Nav::Section { name, .. }) => Some(name),
            _ => None,
        }
    }
    fn fnd(t: &str) -> Option<String> {
        match parse(t) {
            Some(Nav::Find(q)) => Some(q),
            _ => None,
        }
    }

    #[test]
    fn fold_drops_accents_and_case() {
        assert_eq!(fold("Bảng Giá ĐẦY ĐỦ"), "bang gia day du");
        assert_eq!(fold("ƯỚC lượng, Kỹ thuật, Ỹ"), "uoc luong, ky thuat, y");
        assert_eq!(fold("Gia\u{301}"), "gia", "decomposed letters too");
        assert_eq!(fold("Café Ñandú ĩ ũ ỉ ị ẽ ọ ự"), "cafe nandu i u i i e o u");
    }

    #[test]
    fn a_plain_scroll_is_one_screen() {
        for t in [
            "cuộn xuống", "Cuộn xuống.", "kéo xuống", "scroll down", "Scroll down!", "làm ơn cuộn xuống", "cuộn xuống đi", "cuộn xuống nhé", "giúp tôi cuộn xuống", "cuộn xuống giúp tôi với", "please scroll down", "scroll down please", "cuộn trang xuống", "cuộn xuống dưới",
            "cuon xuong", "KÉO XUỐNG", "lướt xuống", "can you scroll down", "oxidive cuộn xuống", "scroll the page down", "cuộn xuống nữa", "scroll down more", "cuộn xuống thêm một đoạn", "cuộn xuống nhanh",
        ] {
            assert_eq!(parse(t), Some(Nav::Page { down: true, little: false }), "{t}");
        }
        for t in ["cuộn lên", "kéo lên", "scroll up", "cuộn lên trên", "cuon len", "hãy kéo lên đi"] {
            assert_eq!(parse(t), Some(Nav::Page { down: false, little: false }), "{t}");
        }
        for t in ["cuộn xuống một chút", "scroll down a bit", "scroll down a little", "kéo xuống một tí", "cuộn xuống chút nữa"] {
            assert_eq!(parse(t), Some(Nav::Page { down: true, little: true }), "{t}");
        }
    }

    #[test]
    fn it_scrolls_on_only_when_the_words_say_so() {
        for t in [
            "cuộn liên tục", "cuộn mãi", "tự cuộn", "tự động cuộn", "bắt đầu cuộn", "cuộn đến khi tôi bảo dừng", "cuộn xuống đến khi tôi bảo dừng", "cuộn xuống liên tục", "keep scrolling", "start scrolling", "start scrolling down", "auto scroll", "autoscroll", "keep scrolling down",
            "cứ cuộn xuống", "tiếp tục cuộn xuống", "scroll down continuously", "cuộn trang liên tục đi", "scroll down until I say stop", "tu cuon", "bắt đầu cuộn xuống giúp tôi", "keep on scrolling",
        ] {
            assert_eq!(parse(t), Some(Nav::Glide { down: true, pace: 0 }), "{t}");
        }
        for t in ["cuộn từ từ", "cuộn xuống từ từ", "scroll down slowly", "tự cuộn chậm thôi", "cuộn từ từ thôi"] {
            assert_eq!(parse(t), Some(Nav::Glide { down: true, pace: -1 }), "{t}");
        }
        for t in ["cuộn lên liên tục", "start scrolling up", "tự cuộn lên"] {
            assert_eq!(parse(t), Some(Nav::Glide { down: false, pace: 0 }), "{t}");
        }
        assert_eq!(parse("cuộn liên tục nhanh"), Some(Nav::Glide { down: true, pace: 1 }));
    }

    #[test]
    fn once_more_is_its_own_request() {
        for t in ["nữa", "nữa đi", "tiếp", "tiếp đi", "more", "again", "cuộn tiếp", "cuộn nữa", "scroll more", "một lần nữa"] {
            assert_eq!(parse(t), Some(Nav::More), "{t}");
        }
        assert_eq!(parse("slide tiếp"), Some(Nav::Slide(Slide::Next)));
        assert_eq!(parse("kết quả tiếp"), Some(Nav::FindStep { next: true }));
        assert_eq!(parse("tiếp theo"), Some(Nav::Bare { next: true }));
    }

    #[test]
    fn a_number_keeps_the_one_jump() {
        for t in ["cuộn xuống 10", "scroll down 3", "kéo lên 2 lần"] {
            assert_eq!(parse(t), None, "{t}");
            assert!(crate::instant::parse(t).is_some_and(|l| l[0].0 == "scroll"), "{t}");
        }
    }

    #[test]
    fn slides() {
        for t in ["slide tiếp", "slide tiếp theo", "Slide sau", "chuyển slide", "chuyển sang slide tiếp theo", "qua slide tiếp theo đi", "next slide", "go to the next slide", "next slide please", "trang chiếu tiếp theo", "slide kế tiếp nhé"] {
            assert_eq!(parse(t), Some(Nav::Slide(Slide::Next)), "{t}");
        }
        for t in ["slide trước", "quay lại slide trước", "lùi lại một slide", "previous slide", "go back to the previous slide", "lùi slide", "về slide trước đó"] {
            assert_eq!(parse(t), Some(Nav::Slide(Slide::Prev)), "{t}");
        }
        for (t, n) in [("tới slide 12", 12), ("slide 5", 5), ("đến slide số 7", 7), ("go to slide 12", 12), ("slide mười hai", 12), ("nhảy đến slide hai mươi lăm", 25), ("jump to slide twenty one", 21), ("slide number three", 3), ("đi tới slide thứ ba", 3), ("chuyển đến slide mười", 10)] {
            assert_eq!(parse(t), Some(Nav::Slide(Slide::Goto(n))), "{t}");
        }
        for t in ["slide đầu", "về slide đầu tiên", "first slide", "go to the first slide"] {
            assert_eq!(parse(t), Some(Nav::Slide(Slide::First)), "{t}");
        }
        for t in ["slide cuối", "slide cuối cùng", "last slide", "đến slide cuối"] {
            assert_eq!(parse(t), Some(Nav::Slide(Slide::Last)), "{t}");
        }
        for (t, s) in [("trang tiếp theo", Slide::Next), ("trang sau", Slide::Next), ("next page", Slide::Next), ("chuyển sang trang số 15", Slide::Goto(15)), ("đến trang 3", Slide::Goto(3)), ("trang trước", Slide::Prev)] {
            assert_eq!(parse(t), Some(Nav::Sheet(s)), "{t}");
        }
        for t in ["trang này", "trang chủ", "trang web tiếp theo của tôi", "page down", "trang giá"] {
            assert!(!matches!(parse(t), Some(Nav::Sheet(_))), "{t}");
        }
        assert_eq!(parse("tiếp theo"), Some(Nav::Bare { next: true }));
        assert_eq!(parse("next"), Some(Nav::Bare { next: true }));
        assert_eq!(parse("lùi lại"), Some(Nav::Bare { next: false }));
    }

    #[test]
    fn jumps_to_the_ends() {
        for t in ["đầu trang", "lên đầu trang", "cuộn lên đầu trang", "về đầu trang đi", "top", "go to the top", "back to top", "scroll to the top of the page", "lên trên cùng", "top of the page", "len dau trang"] {
            assert_eq!(parse(t), Some(Nav::Jump(Edge::Top)), "{t}");
        }
        for t in ["cuối trang", "xuống cuối trang", "cuộn xuống cuối trang", "bottom", "scroll to the bottom", "scroll down to the bottom of the page", "xuống dưới cùng", "kéo xuống cuối", "nhảy đến cuối trang"] {
            assert_eq!(parse(t), Some(Nav::Jump(Edge::Bottom)), "{t}");
        }
        for t in ["giữa trang", "đến giữa trang", "middle of the page", "go to the middle of the page"] {
            assert_eq!(parse(t), Some(Nav::Jump(Edge::Middle)), "{t}");
        }
    }

    fn parts(list: &[(&str, &str, f64)]) -> Vec<Part> {
        list.iter().map(|(t, k, y)| Part { text: (*t).into(), kind: (*k).into(), y: *y }).collect()
    }

    #[test]
    fn a_part_is_picked_only_when_it_is_sure() {
        let p = parts(&[("Giới thiệu", "heading", -900.0), ("3. Bảng giá", "heading", 300.0), ("Giá trị cốt lõi", "heading", 900.0), ("Liên hệ", "heading", 1500.0), ("lien he", "id", 1490.0), ("Câu hỏi thường gặp", "heading", 2000.0)]);
        assert_eq!(pick(&p, "bảng giá", "phần bảng giá"), Some(1), "the number is not part of the name");
        assert_eq!(pick(&p, "giá", "phần giá"), None, "two titles have the word: ask the planner");
        assert_eq!(pick(&p, "lien he", "lien he"), Some(3), "a heading before an id");
        assert_eq!(pick(&p, "thường gặp", "thường gặp"), Some(5), "a piece of one title only");
        assert_eq!(pick(&p, "đánh giá", "phần đánh giá"), None);
        assert_eq!(pick(&p, "tuyển dụng", "phần tuyển dụng"), None);
        assert_eq!(pick(&p, "3", "phần 3"), Some(1));
        assert_eq!(pick(&[], "giá", "giá"), None);
    }

    #[test]
    fn numbers_and_accents_and_repeats() {
        let p = parts(&[("Chương 1: Mở đầu", "heading", 0.0), ("Chương 3: Kết quả", "heading", 500.0), ("3.1 Mẫu", "heading", 600.0), ("Chương 13: Hết", "heading", 700.0), ("30 ngày", "heading", 800.0)]);
        assert_eq!(pick(&p, "3", "chương 3"), Some(1));
        assert_eq!(pick(&p, "3.1", "mục 3.1"), Some(2));
        assert_eq!(pick(&p, "2", "chương 2"), None);
        let p = parts(&[("Già", "heading", 100.0), ("Giá", "heading", 200.0)]);
        assert_eq!(pick(&p, "giá", "phần giá"), Some(1), "the accents as said");
        let p = parts(&[("Example", "heading", -800.0), ("Example", "heading", 20.0), ("Example", "heading", 900.0), ("Example", "heading", 1900.0)]);
        assert_eq!(pick(&p, "example", "example"), Some(2), "the next one after the one in view");
        let p = parts(&[("Example", "heading", -800.0), ("Example", "heading", 20.0)]);
        assert_eq!(pick(&p, "example", "example"), Some(0), "around the end");
    }

    #[test]
    fn named_parts() {
        for (t, n) in [
            ("nhảy đến phần Giá", "giá"),
            ("đi đến phần bình luận", "bình luận"),
            ("tới mục Liên hệ", "liên hệ"),
            ("cuộn xuống phần đánh giá", "đánh giá"),
            ("nhảy đến phần giá đi", "giá"),
            ("nhảy đến phần hướng đi", "hướng đi"),
            ("jump to section Installation", "installation"),
            ("go to the pricing section", "pricing"),
            ("go to section Getting started", "getting started"),
            ("jump to pricing", "pricing"),
            ("scroll down to the comments", "comments"),
            ("scroll to FAQ", "faq"),
            ("đến chương 3", "3"),
            ("nhảy tới mục 2.1", "2.1"),
            ("nhay den phan gia ca", "gia ca"),
            ("làm ơn nhảy đến phần Điều khoản và Điều kiện giúp tôi", "điều khoản và điều kiện"),
            ("nhảy đến phần giá trong trang này", "giá"),
        ] {
            assert_eq!(sec(t).as_deref(), Some(n), "{t}");
        }
        assert_eq!(parse("đến chương 3"), Some(Nav::Section { name: "3".into(), full: "chương 3".into() }));
    }

    #[test]
    fn words_on_the_page() {
        for (t, q) in [
            ("tìm hoàn tiền trong trang", "hoàn tiền"),
            ("tìm chữ hoàn tiền", "hoàn tiền"),
            ("tìm chữ hoàn tiền trong trang này", "hoàn tiền"),
            ("tìm từ khóa bảo hành", "bảo hành"),
            ("tìm từ bảo hành trong trang này", "bảo hành"),
            ("find refund on this page", "refund"),
            ("find the word refund", "refund"),
            ("search for refund policy on this page", "refund policy"),
            ("search this page for refund", "refund"),
            ("tìm \"chính sách đổi trả\"", "chính sách đổi trả"),
            ("tìm chữ ký trong trang này", "chữ ký"),
            ("tìm giúp tôi chữ hoàn tiền trong bài", "hoàn tiền"),
            ("find the word google on this page", "google"),
            ("tìm chữ cuối tuần nhé", "cuối tuần"),
        ] {
            assert_eq!(fnd(t).as_deref(), Some(q), "{t}");
        }
        for t in ["kết quả tiếp", "kết quả tiếp theo", "next match", "go to the next result", "tìm tiếp"] {
            assert_eq!(parse(t), Some(Nav::FindStep { next: true }), "{t}");
        }
        assert_eq!(parse("previous match"), Some(Nav::FindStep { next: false }));
        assert_eq!(parse("kết quả trước"), Some(Nav::FindStep { next: false }));
    }

    #[test]
    fn tasks_still_reach_the_planner() {
        for t in [
            // Web searches and other places to look.
            "tìm thời tiết Hà Nội", "tìm nhà hàng gần đây", "tìm hoàn tiền trên Google", "tìm chữ hoàn tiền trên Google", "find cheap flights to Hanoi", "search for cats on YouTube", "tìm vé máy bay trên mạng", "tìm chữ hoàn tiền trong file báo cáo",
            "tìm chữ ký số", "tìm chữ ký của tôi", "find my keys", "tìm ảnh chụp màn hình trong Finder", "tìm email của Lan", "tìm từ điển tiếng Anh", "search for a new laptop", "find a flight", "find the file budget.xlsx",
            // Things to work out on the page, not words to look for.
            "tìm lỗi chính tả trong trang này", "find the cheapest hotel on this page", "tìm sản phẩm rẻ nhất trong trang này", "find all links on this page", "tìm và sửa lỗi trong trang", "tìm tất cả email trong trang này", "find out who wrote this page",
            // More than one request.
            "cuộn xuống rồi bấm Mua", "scroll down and click Buy", "scroll down to the comments, then like it", "nhảy đến phần giá rồi chụp màn hình", "slide tiếp rồi đọc nội dung", "tìm chữ giá rồi bấm vào đó", "cuộn xuống, bấm nút Gửi", "Cuộn xuống. Bấm Mua",
            "cuộn xuống và đọc cho tôi", "go to section Pricing then copy it", "next slide and read it to me", "tìm chữ giá sau đó sao chép",
            // Other places to go.
            "đi đến Cài đặt", "go to Settings", "nhảy đến phút 3", "jump to line 40", "go to github.com", "jump to github.com", "chuyển sang tab khác", "mở phần cài đặt", "đến ngày mai", "go to the store", "tới công ty lúc mấy giờ",
            "đi đến phần này", "go to the next section", "nhảy tới video tiếp theo", "đến thư mục Tải về", "go home",
            // Editing slides is not moving through them.
            "thêm slide mới", "xóa slide 3", "slide mới", "sao chép slide này", "đổi nền slide 2", "tạo 5 slide về mèo", "delete the next slide", "add a slide", "make slide 3 blue", "slide này nói gì", "bắt đầu trình chiếu", "slide show",
            // Moving things.
            "kéo file này xuống", "kéo xuống thùng rác", "kéo cửa sổ xuống dưới", "di chuyển đoạn này xuống cuối", "kéo thanh trượt lên 50", "chuyển đoạn này lên đầu", "move the first paragraph to the end",
            // Words that only look alike.
            "đầu", "cuối", "start", "end", "the end", "giữa", "stop", "dừng", "nhanh hơn", "lên", "xuống", "down", "up", "scroll", "cuộn", "kéo", "tìm", "find", "tìm trên trang", "tìm trong trang này", "find on page", "top 10 phim hay", "top songs", "bottom line", "back",
            "quay lại", "next tab", "tab tiếp", "next song", "bài tiếp theo", "page down", "giảm âm lượng xuống", "tăng độ sáng lên", "cuộn trang", "tiếp tục viết", "thêm nữa đường vào ghi chú", "cuộn lên xuống", "more details about this", "start recording", "keep the window on top", "scroll lock", "how do I scroll down", "tại sao không cuộn xuống được", "trang này nói về gì", "đọc phần kết luận", "tóm tắt phần 2",
            "gửi tin nhắn cho Lan", "gõ cuộn xuống", "type next slide", "viết phần mở đầu", "",
        ] {
            assert_eq!(parse(t), None, "{t:?}");
        }
    }

    #[test]
    fn the_one_jump_scroll_never_stands_in_for_a_place() {
        for t in ["cuộn xuống cuối trang", "cuộn xuống phần giá", "kéo lên đầu trang"] {
            assert!(crate::instant::parse(t).is_none(), "{t}");
        }
        assert!(crate::instant::parse("cuộn xuống").is_some(), "a clause of a longer request still scrolls once");
        assert_eq!(crate::instant::parse("tìm trên trang").unwrap()[0].1["combo"], "cmd+f");
        assert_eq!(crate::instant::parse("quay lại").unwrap()[0].1["combo"], "cmd+[");
    }

    #[test]
    fn steering_words() {
        use Steer::*;
        for t in ["dừng", "Dừng.", "dừng lại", "dừng đi", "dừng lại đi", "dừng dừng", "stop", "Stop!", "stop stop", "thôi", "đủ rồi", "stop scrolling", "please stop", "đứng lại", "ngừng", "dùng lại", "dừng lại nhé", "ok dừng", "dung lai"] {
            assert_eq!(steer(t), Some(Stop), "{t}");
        }
        for t in ["nhanh hơn", "nhanh lên", "faster", "nhanh hơn nữa đi", "speed up"] {
            assert_eq!(steer(t), Some(Faster), "{t}");
        }
        for t in ["chậm lại", "chậm hơn", "slower", "slow down", "từ từ thôi", "chậm thôi"] {
            assert_eq!(steer(t), Some(Slower), "{t}");
        }
        assert_eq!(steer("cuộn lên"), Some(Go { down: false, pace: 0 }));
        assert_eq!(steer("lên"), Some(Go { down: false, pace: 0 }));
        assert_eq!(steer("scroll down"), Some(Go { down: true, pace: 0 }));
        assert_eq!(steer("ngược lại"), Some(Reverse));
        // What a presenter says over a moving page.
        for t in ["như các bạn thấy ở đây", "đúng", "đúng rồi", "điểm dừng chân tiếp theo là Huế", "we never stop improving", "đừng dừng lại", "don't stop", "phần này nói về giá", "công ty lên sàn", "nhanh hơn đối thủ hai lần", "không dừng ở đó", "xuống giá", ""] {
            assert_eq!(steer(t), None, "{t}");
        }
    }

    #[test]
    fn misheard_scrolling() {
        for (said, meant) in [("Của liên tục", "cuộn liên tục"), ("cuốn xuống.", "cuộn xuống"), ("Cuộc lên một chút", "cuộn lên một chút")] {
            assert!(parse(said).is_some());
            assert_eq!(parse(said), parse(meant));
        }
        for t in ["của tôi", "cuốn sách này", "cuộc họp chiều nay", "của xe này"] {
            assert_eq!(parse(t), None);
        }
    }

    #[test]
    fn english_as_people_say_it() {
        assert_eq!(parse("Scroll back up."), Some(Nav::Page { down: false, little: false }));
        assert_eq!(parse("Can you scroll down, please?"), Some(Nav::Page { down: true, little: false }));
        assert_eq!(parse("Go down a bit"), Some(Nav::Page { down: true, little: true }));
        assert_eq!(parse("Go up a little"), Some(Nav::Page { down: false, little: true }));
        assert_eq!(parse("Scroll all the way down."), Some(Nav::Jump(Edge::Bottom)));
        assert_eq!(parse("scroll all the way up"), Some(Nav::Jump(Edge::Top)));
        assert_eq!(parse("A bit more."), Some(Nav::More));
        assert_eq!(sec("Show me the pricing section").as_deref(), Some("pricing"));
        assert_eq!(fnd("Where does it say warranty?").as_deref(), Some("warranty"));
        for t in ["go down", "show me the cheapest flight", "show me the next section", "where does it say how much I have to pay for this", "scroll down, then open the menu", "go down to the store", "ok, open the menu"] {
            assert_eq!(parse(t), None, "{t}");
        }
    }

    #[test]
    fn a_stuttered_first_word_is_forgiven() {
        assert_eq!(parse("Cu cuộn xuống xuống cuối trang"), Some(Nav::Jump(Edge::Bottom)));
        assert_eq!(parse("Cuộn xuống xuống cuối trang."), Some(Nav::Jump(Edge::Bottom)));
        assert_eq!(parse("Cu cuộn lên một chút"), Some(Nav::Page { down: false, little: true }));
        for t in ["ba ba bốn", "từ từ rồi tính", "go go go", "mua mua sắm đi"] {
            assert_eq!(parse(t), None, "{t}");
        }
    }

    #[test]
    fn half_english_half_vietnamese() {
        assert_eq!(parse("Scroll xuống cuối trang"), Some(Nav::Jump(Edge::Bottom)));
        assert_eq!(parse("scroll lên đầu trang"), Some(Nav::Jump(Edge::Top)));
        assert_eq!(parse("Scroll xuống một chút"), Some(Nav::Page { down: true, little: true }));
        assert_eq!(sec("scroll xuống phần pricing").as_deref(), Some("pricing"));
        assert_eq!(sec("Jump đến phần kết luận").as_deref(), Some("kết luận"));
        assert_eq!(parse("back lại slide trước"), Some(Nav::Slide(Slide::Prev)));
        assert_eq!(parse("Quay lại su lai trước"), Some(Nav::Slide(Slide::Prev)));
        assert_eq!(parse("Xuống một chút."), Some(Nav::Page { down: true, little: true }));
        assert_eq!(parse("lên một chút"), Some(Nav::Page { down: false, little: true }));
        assert_eq!(steer("stop lại"), Some(Steer::Stop));
        assert_eq!(steer("scroll nhanh hơn"), Some(Steer::Faster));
        assert_eq!(steer("scroll chậm lại"), Some(Steer::Slower));
        for t in ["back lại cho khách hàng số tiền", "jump sang dự án khác", "scroll điện thoại cả buổi tối", "xuống một chút rồi mở menu", "lên một chút âm lượng"] {
            assert_eq!(parse(t), None, "{t}");
        }
    }

    #[test]
    fn what_may_still_become_a_steer() {
        for t in ["", "dừng", "cuộn", "chậm", "slow", "ok"] {
            assert!(may_steer(t), "{t}");
        }
        for t in ["như các", "phần này", "công ty chúng tôi", "so as you can see here"] {
            assert!(!may_steer(t), "{t}");
        }
    }
}
