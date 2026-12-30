//! "Tell me when the download is done": one window is watched after the task
//! has ended, so that a long wait holds neither the task nor the screen, and
//! asks no model at all. The planner names the words that show, or go, once
//! it has happened; a thread reads that app's window about once a second and
//! tells the user. It only tells: nothing is pressed.
//! Trial, off unless OXIDIVE_TELL=1.
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::watch::Text;

/// The window's title and its texts. None: the app has quit or must not be read.
pub type Reader = Box<dyn FnMut() -> Option<(String, Vec<Text>)> + Send>;

const EVERY: Duration = Duration::from_secs(1);
/// At once, and for how long.
pub const MOST: usize = 3;
pub const LONGEST: Duration = Duration::from_secs(8 * 3600);
/// Readings in a row without the app, and with another page in its window
/// (the user may come back to the first one), before the user is told.
const CLOSED: u32 = 5;
const MOVED: u32 = 120;
/// Readings in a row without the words that were to go: a page that is being
/// drawn anew shows nothing for a moment.
const GONE: u32 = 3;

pub fn on() -> bool {
    std::env::var("OXIDIVE_TELL").is_ok_and(|v| v == "1")
}

#[derive(Clone, Debug, Default)]
pub struct Order {
    pub app: String,
    /// It has happened once one of these shows, or once `gone` shows no more.
    pub texts: Vec<String>,
    pub gone: String,
    /// What the user is told then.
    pub say: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum News {
    /// The text that showed, or the one that went.
    Happened(String),
    Closed,
    Moved,
    TooLong,
}

/// A number in it may run on (a percentage, a clock, a count of messages).
fn plain(t: &str) -> String {
    t.chars().filter(|c| !c.is_ascii_digit()).collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ")
}

fn shows<'a>(texts: &'a [Text], want: &str) -> Option<&'a str> {
    let want = want.trim();
    (!want.is_empty()).then(|| texts.iter().find(|(t, _)| crate::engine::holds(t, want)).map(|(t, _)| t.as_str())).flatten()
}

/// What stands in the way of an order on the window as it is now.
pub fn refusal(o: &Order, title: &str, texts: &[Text]) -> Option<String> {
    let _ = title;
    if o.texts.iter().all(|t| t.trim().is_empty()) && o.gone.trim().is_empty() {
        return Some("give texts (words that will show once it has happened), gone (words that show now and will go), or both".into());
    }
    if let Some((w, t)) = o.texts.iter().find_map(|w| shows(texts, w).map(|t| (w, t))) {
        return Some(format!("{w:?} shows already (in {t:?}): it has happened, or these words do not tell. Name words that only its end shows, or give gone"));
    }
    if !o.gone.trim().is_empty() && shows(texts, &o.gone).is_none() {
        return Some(format!("{:?} does not show in {} now, so its going would say nothing", o.gone, o.app));
    }
    None
}

struct Eye {
    order: Order,
    title: String,
    closed: u32,
    moved: u32,
    gone: u32,
}

impl Eye {
    fn new(order: Order, title: &str) -> Self {
        Self { order, title: plain(title), closed: 0, moved: 0, gone: 0 }
    }

    fn see(&mut self, read: Option<(String, Vec<Text>)>) -> Option<News> {
        let Some((title, texts)) = read else {
            self.closed += 1;
            return (self.closed >= CLOSED).then_some(News::Closed);
        };
        self.closed = 0;
        if texts.is_empty() {
            return None;
        }
        // On another page the words say nothing: a tab changed, not the work.
        if plain(&title) != self.title {
            // The page may put its news in its title.
            if self.moved == 0 && let Some(w) = self.order.texts.iter().find(|w| crate::engine::holds(&title, w) && !w.trim().is_empty()) {
                return Some(News::Happened(w.clone()));
            }
            self.moved += 1;
            self.gone = 0;
            return (self.moved >= MOVED).then_some(News::Moved);
        }
        self.moved = 0;
        if let Some(t) = self.order.texts.iter().find_map(|w| shows(&texts, w)) {
            return Some(News::Happened(t.to_string()));
        }
        if !self.order.gone.trim().is_empty() && shows(&texts, &self.order.gone).is_none() {
            self.gone += 1;
            return (self.gone >= GONE).then(|| News::Happened(self.order.gone.clone()));
        }
        self.gone = 0;
        None
    }
}

type Told = Arc<dyn Fn(&Order, &News) + Send + Sync>;

/// The orders being watched for, and who is told.
#[derive(Default)]
pub struct Desk {
    watched: Mutex<Vec<(Order, Arc<AtomicBool>)>>,
    told: Mutex<Option<Told>>,
}

impl Desk {
    pub fn on_news(&self, f: impl Fn(&Order, &News) + Send + Sync + 'static) {
        *self.told.lock().unwrap() = Some(Arc::new(f));
    }

    pub fn orders(&self) -> Vec<Order> {
        self.watched.lock().unwrap().iter().map(|w| w.0.clone()).collect()
    }

    /// Ends all of them; how many there were.
    pub fn end(&self) -> usize {
        let all = std::mem::take(&mut *self.watched.lock().unwrap());
        all.iter().for_each(|w| w.1.store(true, Ordering::SeqCst));
        all.len()
    }

    pub fn start(self: &Arc<Self>, order: Order, title: &str, mut read: Reader, limit: Duration) -> Result<(), String> {
        self.start_every(order, title, move || read(), limit, EVERY)
    }

    fn start_every(self: &Arc<Self>, order: Order, title: &str, mut read: impl FnMut() -> Option<(String, Vec<Text>)> + Send + 'static, limit: Duration, every: Duration) -> Result<(), String> {
        let stop = Arc::new(AtomicBool::new(false));
        {
            let mut w = self.watched.lock().unwrap();
            if w.len() >= MOST {
                return Err(format!("{MOST} things are being watched for already: end them first (cancel true)"));
            }
            w.push((order.clone(), stop.clone()));
        }
        let (desk, mut eye, t0) = (self.clone(), Eye::new(order, title), Instant::now());
        std::thread::spawn(move || {
            let news = loop {
                let t = Instant::now();
                let news = eye.see(read()).or_else(|| (t0.elapsed() >= limit).then_some(News::TooLong));
                if stop.load(Ordering::SeqCst) {
                    return;
                }
                if let Some(n) = news {
                    break n;
                }
                // Busy at most a tenth of the time.
                std::thread::sleep(every.max(t.elapsed() * 9));
            };
            // Ended by the user in the same moment: nothing more is said.
            let told = {
                let mut w = desk.watched.lock().unwrap();
                let n = w.len();
                w.retain(|o| !Arc::ptr_eq(&o.1, &stop));
                (w.len() < n).then(|| desk.told.lock().unwrap().clone()).flatten()
            };
            if let Some(f) = told {
                f(&eye.order, &news);
            }
        });
        Ok(())
    }
}

/// The process's own.
pub fn desk() -> &'static Arc<Desk> {
    static DESK: std::sync::OnceLock<Arc<Desk>> = std::sync::OnceLock::new();
    DESK.get_or_init(Default::default)
}

/// What the user is told.
pub fn words(o: &Order, n: &News) -> String {
    let what = if o.gone.trim().is_empty() { o.texts.join("” / “") } else { o.gone.clone() };
    match n {
        News::Happened(_) if !o.say.trim().is_empty() => o.say.trim().to_string(),
        News::Happened(t) => format!("{}: “{t}”", o.app),
        News::Closed => format!("{} was closed, so I stopped watching for “{what}”.", o.app),
        News::Moved => format!("{} shows another page now, so I stopped watching for “{what}”.", o.app),
        News::TooLong => format!("I stopped watching {}: “{what}” has not happened.", o.app),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(title: &str, t: &[&str]) -> Option<(String, Vec<Text>)> {
        Some((title.into(), t.iter().map(|s| (s.to_string(), false)).collect()))
    }

    fn order(texts: &[&str], gone: &str) -> Order {
        Order { app: "Chrome".into(), texts: texts.iter().map(|s| s.to_string()).collect(), gone: gone.into(), say: String::new() }
    }

    #[test]
    fn it_tells_once_the_words_show_whatever_runs_on_meanwhile() {
        let mut e = Eye::new(order(&["Completed", "Failed"], ""), "3% - Downloads");
        for i in 4..100 {
            assert_eq!(e.see(page(&format!("{i}% - Downloads"), &["film.mov", &format!("{i} of 100 MB")])), None);
        }
        assert_eq!(e.see(page("100% - Downloads", &["film.mov", "Failed: disk full"])), Some(News::Happened("Failed: disk full".into())));
    }

    #[test]
    fn words_that_go_count_only_on_the_same_page_and_not_for_a_blink() {
        let mut e = Eye::new(order(&[], "Uploading"), "Drive");
        assert_eq!(e.see(page("Drive", &["Uploading 1 of 3"])), None);
        // Drawn anew, a page not read yet, then another tab.
        assert_eq!(e.see(page("Drive", &["My files"])), None);
        assert_eq!(e.see(page("Drive", &[])), None);
        assert_eq!(e.see(page("Drive", &["Uploading 2 of 3"])), None);
        for _ in 0..MOVED - 1 {
            assert_eq!(e.see(page("Mail", &["Inbox"])), None);
        }
        assert_eq!(e.see(page("Drive", &["Uploading 3 of 3"])), None, "the user came back");
        let r: Vec<_> = (0..GONE).map(|_| e.see(page("Drive", &["My files"]))).collect();
        assert_eq!(r.last().unwrap(), &Some(News::Happened("Uploading".into())));
        assert!(r[..r.len() - 1].iter().all(Option::is_none));
    }

    #[test]
    fn a_closed_app_and_a_page_left_for_good_are_told() {
        let mut e = Eye::new(order(&["Completed"], ""), "Drive");
        assert_eq!((0..CLOSED).filter_map(|_| e.see(None)).collect::<Vec<_>>(), [News::Closed]);
        let mut e = Eye::new(order(&["Completed"], ""), "Drive");
        // The same word on another page is not this work's.
        assert_eq!((0..MOVED).filter_map(|_| e.see(page("Mail", &["Order completed"]))).collect::<Vec<_>>(), [News::Moved]);
    }

    #[test]
    fn an_order_that_would_say_nothing_is_refused() {
        let now = page("Drive", &["Uploading 1 of 3", "Completed yesterday"]).unwrap();
        let r = |o: &Order| refusal(o, &now.0, &now.1);
        assert!(r(&order(&["completed"], "")).unwrap().contains("shows already"));
        assert!(r(&order(&[], "Exporting")).unwrap().contains("does not show"));
        assert!(r(&order(&[" "], "")).is_some());
        assert_eq!(r(&order(&["Upload complete"], "Uploading")), None);
    }

    #[test]
    fn the_desk_tells_ends_and_holds_three() {
        let (desk, told) = (Arc::new(Desk::default()), Arc::new(Mutex::new(Vec::new())));
        let t = told.clone();
        desk.on_news(move |o, n| t.lock().unwrap().push(words(o, n)));
        let shown = Arc::new(Mutex::new("Working"));
        let go = |o: Order, limit: u64| {
            let s = shown.clone();
            desk.start_every(o, "Build", move || page("Build", &[&s.lock().unwrap()]), Duration::from_millis(limit), Duration::from_millis(5))
        };
        let say = |t: &str| Order { say: t.into(), ..order(&["Passed"], "") };
        go(say("The build passed"), 5000).unwrap();
        go(say("late"), 40).unwrap();
        go(say("c"), 5000).unwrap();
        assert!(go(say("d"), 5000).is_err());
        std::thread::sleep(Duration::from_millis(150));
        assert_eq!(*told.lock().unwrap(), ["I stopped watching Chrome: “Passed” has not happened."]);
        assert_eq!(desk.end(), 2);
        go(say("The build passed"), 5000).unwrap();
        *shown.lock().unwrap() = "Passed in 4 min";
        std::thread::sleep(Duration::from_millis(150));
        assert_eq!(told.lock().unwrap()[1..], ["The build passed"], "the ended ones say nothing");
        assert!(desk.orders().is_empty());
    }
}
