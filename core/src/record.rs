//! Every text the screen has shown during a task, kept word for word in
//! memory only. The planner's conversation holds the last few screens; this
//! holds them all and costs no tokens until something in it is needed. Two
//! ways back: the planner asks (`recall`), or the core itself finds what an
//! earlier screen said about the things on this one (`related`), with no
//! model and in well under a millisecond.
//! Both are on; OXIDIVE_RECALL=tool or auto leaves one, 0 none.
use std::collections::{HashMap, HashSet};
use std::time::Instant;

/// Characters kept; the oldest screens go first.
const HELD: usize = 400_000;
/// Texts beside a match that go with it: the name over a price.
const BESIDE: usize = 2;
const LINE: usize = 260;

pub fn on(what: &str) -> bool {
    std::env::var("OXIDIVE_RECALL").map_or(true, |v| v.split(',').any(|w| w.trim() == what))
}

struct Screen {
    look: usize,
    at: Instant,
    place: String,
    texts: Vec<String>,
    words: Vec<HashSet<String>>,
}

#[derive(Default)]
pub struct Record {
    screens: Vec<Screen>,
    /// Everything the newest look shows.
    last: Vec<String>,
    size: usize,
}

/// A text's words, without accents and case: "Tổng: 45.000" is tong, 45.000.
fn words(t: &str) -> HashSet<String> {
    fold(t)
        .split(|c: char| !(c.is_alphanumeric() || matches!(c, '.' | ',' | ':' | '-')))
        .map(|w| w.trim_matches(|c: char| !c.is_alphanumeric()).trim_end_matches('s').to_string())
        .filter(|w| w.chars().count() > 1 || w.chars().any(|c| c.is_ascii_digit()))
        .collect()
}

/// Lower case, without accents.
pub fn fold(t: &str) -> String {
    t.chars().flat_map(char::to_lowercase).map(bare).collect()
}

fn bare(c: char) -> char {
    const OF: [(&str, char); 7] = [
        ("àáảãạăằắẳẵặâầấẩẫậäå", 'a'),
        ("èéẻẽẹêềếểễệë", 'e'),
        ("ìíỉĩịï", 'i'),
        ("òóỏõọôồốổỗộơờớởỡợöø", 'o'),
        ("ùúủũụưừứửữựü", 'u'),
        ("ỳýỷỹỵ", 'y'),
        ("đ", 'd'),
    ];
    OF.iter().find(|(l, _)| l.contains(c)).map_or(c, |f| f.1)
}

impl Record {
    /// What a look shows. A new page is kept whole; when little changed, the
    /// change and what stands beside it (a price that is the same in the next
    /// shop still belongs to that shop).
    pub fn look(&mut self, look: usize, place: &str, texts: Vec<String>) {
        let before: HashSet<&String> = self.last.iter().collect();
        let fresh: Vec<usize> = (0..texts.len()).filter(|i| !before.contains(&texts[*i])).collect();
        let whole = fresh.len() * 5 >= texts.len();
        let mut new: Vec<String> = Vec::new();
        for (i, t) in texts.iter().enumerate() {
            let kept = whole || fresh.iter().any(|f| f.abs_diff(i) <= BESIDE);
            if kept && !new.contains(t) && !crate::safety::injection_text(t) {
                new.push(t.clone());
            }
        }
        let none = fresh.is_empty();
        self.last = texts;
        if none {
            return;
        }
        self.size += new.iter().map(String::len).sum::<usize>();
        let words = new.iter().map(|t| words(t)).collect();
        self.screens.push(Screen { look, at: Instant::now(), place: crate::notebook::line(place, 60), texts: new, words });
        while self.size > HELD && self.screens.len() > 1 {
            self.size -= self.screens.remove(0).texts.iter().map(String::len).sum::<usize>();
        }
    }

    /// A text that showed only between two looks.
    pub fn passed(&mut self, text: &str) {
        if let Some(s) = self.screens.last_mut().filter(|_| !crate::safety::injection_text(text)) {
            self.size += text.len();
            s.words.push(words(text));
            s.texts.push(text.to_string());
        }
    }

    /// The screens up to `until` that share the rarest words with `query`,
    /// best first, at most `n`.
    fn find(&self, query: &HashSet<String>, until: usize, n: usize, rare: bool) -> Vec<(f64, &Screen)> {
        let mut on: HashMap<&str, usize> = HashMap::new();
        for s in &self.screens {
            for w in s.words.iter().flatten().collect::<HashSet<_>>() {
                *on.entry(w).or_default() += 1;
            }
        }
        let all = self.screens.len() as f64;
        let weight = |w: &str| on.get(w).map_or(0.0, |n| (1.0 + all / *n as f64).ln());
        // A word on a third of all screens says nothing about any of them.
        let common = (self.screens.len() / 3).max(6);
        let mut out: Vec<(f64, &Screen)> = Vec::new();
        for s in self.screens.iter().filter(|s| s.look <= until) {
            let shared: HashSet<&String> = s.words.iter().flatten().filter(|w| query.contains(*w) && !(rare && on.get(w.as_str()).is_some_and(|n| *n > common))).collect();
            let score: f64 = shared.iter().map(|w| weight(w)).sum();
            if score > 0.0 {
                out.push((score, s));
            }
        }
        // As good a match: the newer one.
        out.sort_by(|a, b| b.0.total_cmp(&a.0).then(b.1.look.cmp(&a.1.look)));
        out.truncate(n);
        out
    }

    /// A screen as one line: the texts that match and those beside them.
    fn line(s: &Screen, query: &HashSet<String>) -> String {
        let hit: Vec<usize> = (0..s.texts.len()).filter(|i| s.words[*i].iter().any(|w| query.contains(w))).collect();
        let near: Vec<&str> = (0..s.texts.len()).filter(|i| hit.iter().any(|h| h.abs_diff(*i) <= BESIDE)).map(|i| s.texts[i].as_str()).collect();
        format!("{} s ago, {}: {}", s.at.elapsed().as_secs(), s.place, crate::notebook::line(&near.join(" | "), LINE))
    }

    /// The planner asks for something it saw before.
    pub fn recall(&self, query: &str) -> Vec<String> {
        let q = words(query);
        let mut found = self.find(&q, usize::MAX, 8, false);
        found.sort_by_key(|f| f.1.look);
        found.iter().map(|(_, s)| Self::line(s, &q)).collect()
    }

    /// What screens older than the last few said about the things on this one,
    /// oldest first.
    pub fn related(&self, look: usize, older: usize) -> Vec<String> {
        // A text that stands on screen after screen (a menu, a footer) asks
        // for nothing.
        let often = |t: &String| self.screens.iter().filter(|s| s.texts.contains(t)).count() > 2;
        let q: HashSet<String> = self.last.iter().filter(|t| !often(t)).flat_map(|t| words(t)).collect();
        // A screen that shows nothing but what is here now is this one.
        let mut found = self.find(&q, look.saturating_sub(older), usize::MAX, true);
        found.retain(|(_, s)| s.texts.iter().any(|t| !self.last.contains(t)));
        found.truncate(6);
        let best = found.first().map_or(0.0, |f| f.0);
        found.retain(|f| f.0 >= best * 0.25);
        found.sort_by_key(|f| f.1.look);
        found.iter().map(|(_, s)| Self::line(s, &q)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(t: &[&str]) -> Vec<String> {
        t.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn an_earlier_screen_comes_back_when_this_one_is_about_it() {
        let mut r = Record::default();
        r.look(1, "Shop", v(&["Menu", "Alder shop", "Đèn bàn: 42 dollars", "Shipping: 9 dollars"]));
        r.look(2, "Shop", v(&["Menu", "Birch shop", "Đèn bàn: 47 dollars", "Shipping: 9 dollars"]));
        for i in 3..12 {
            r.look(i, "Shop", v(&["Menu", &format!("Tip number {i} for plants")]));
        }
        r.look(12, "Shop", v(&["Menu", "Choose one", "Alder", "Birch"]));
        let got = r.related(12, 3);
        assert_eq!(got.len(), 2, "{got:?}");
        assert!(got[0].contains("Alder shop | Đèn bàn: 42 dollars") && got[1].contains("47 dollars | Shipping: 9"), "{got:?}");
        // The planner's own words, without the accents.
        assert!(r.recall("den ban")[0].contains("42"));
        assert!(r.recall("nothing like it").is_empty());
        // The same screen again adds nothing, and is still told.
        let held = r.size;
        r.look(13, "Shop", v(&["Menu", "Choose one", "Alder", "Birch"]));
        assert_eq!((r.size, r.related(13, 3)), (held, got));
        // Nor is it told about itself.
        r.look(20, "Shop", v(&["Menu", "Choose one", "Alder", "Birch"]));
        assert_eq!(r.related(20, 3).len(), 2);
    }

    #[test]
    fn a_long_task_is_searched_fast_and_stays_within_its_room() {
        let mut r = Record::default();
        for i in 0..400 {
            r.look(i, "Mail", (0..60).map(|k| format!("Row {i} {k} from sender {} about item {}", i * k % 97, i + k)).collect());
        }
        assert!(r.size <= HELD);
        let t = Instant::now();
        r.related(399, 3);
        assert!(t.elapsed().as_millis() < 1500, "{:?}", t.elapsed());
        eprintln!("related over {} screens: {:?}", r.screens.len(), t.elapsed());
    }
}
