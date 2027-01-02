//! A pretend Mac for tests and for driving the app shell offline: a small
//! screen that changes when clicked, a fixed list of controls, and a record
//! of everything done to it.
use anyhow::Result;

use crate::desktop::Desktop;
use crate::target::Element;
use crate::vision::Frame;

/// A long page behind the fake desktop's front window, for scrolling.
pub struct FakePage {
    pub len: f64,
    pub view: f64,
    pub pos: f64,
    /// Whether the scroll bar can be read and set.
    pub bar: bool,
    /// Turns of the wheel that reach nothing.
    pub deaf: u32,
    /// Every turn of the wheel and when.
    pub log: Vec<(std::time::Instant, i32)>,
    pub inputs: crate::desktop::Inputs,
}

impl FakePage {
    pub fn new(len: f64) -> std::sync::Arc<std::sync::Mutex<Self>> {
        std::sync::Arc::new(std::sync::Mutex::new(Self { len, view: 600.0, pos: 0.0, bar: false, deaf: 0, log: Vec::new(), inputs: Default::default() }))
    }
    fn max(&self) -> f64 {
        (self.len - self.view).max(0.0)
    }
}

struct FakeWheel(std::sync::Arc<std::sync::Mutex<FakePage>>);

impl crate::desktop::Wheel for FakeWheel {
    fn by(&mut self, dy: i32) {
        if let Ok(mut p) = self.0.lock() {
            if p.deaf > 0 {
                p.deaf -= 1;
                return;
            }
            p.pos = (p.pos + dy as f64).clamp(0.0, p.max());
            p.inputs.wheel += 1;
            p.log.push((std::time::Instant::now(), dy));
        }
    }
}

/// Trial only: a pretend app of several screens. Clicking a control with a
/// `go` shows that screen; every click is written to `log`.
pub struct Deck {
    pub dir: std::path::PathBuf,
    pub screens: serde_json::Value,
    pub at: usize,
    pub log: std::path::PathBuf,
}

pub struct FakeDesktop {
    /// What fields hold, where a list of controls tells only their names
    /// (as the Mac's does).
    pub fields_hold: Vec<([f64; 4], String)>,
    /// The texts of an open dialog, the ones scrolled away too.
    pub dialog: Vec<String>,
    /// The lines in the picture, until the screen first changes and after it.
    pub drawn: Option<(Vec<([f64; 4], String)>, Vec<([f64; 4], String)>)>,
    /// The lines after the second change.
    pub drawn_then: Option<Vec<([f64; 4], String)>>,
    /// The lines before the first change, after it, after the second, and on.
    pub drawn_steps: Vec<Vec<([f64; 4], String)>>,
    /// What a small part cut out of the picture reads.
    pub alone: String,
    /// It is read only in a cutting this many points tall.
    pub alone_tall: f64,
    /// What the page shows from so long after the first click on.
    pub stages: Vec<(std::time::Duration, Vec<Element>)>,
    /// A stage waits for a press between these two heights, if given.
    pub stage_of: Option<(i32, i32)>,
    /// Other windows over the page (None: one that must not be read).
    pub over: Option<Vec<[f64; 4]>>,
    /// Windows of apps that must not be read, wherever they are.
    pub private_over: Vec<[f64; 4]>,
    /// The parts of pictures that were read, and the front app's window
    /// (None: the left half of the screen).
    pub parts_read: Vec<[f64; 4]>,
    pub window_at: Option<[f64; 4]>,
    /// Texts that show by themselves, from and until (ms from the start of
    /// the watching), for a desktop that can be watched.
    pub passing: Option<Vec<(u64, u64, String)>>,
    /// A countdown on the page: its words, where it stands, the seconds it
    /// starts with, and since when it runs.
    pub countdown: Option<(Element, f64, std::time::Instant)>,
    /// A form that works: fields that hold text, lists, a button that sends.
    pub form: Option<Form>,
    pub deck: Option<Deck>,
    /// The pretend home folder of the files tool. Without one a pretend
    /// desktop (a test, `run --fake`) has no files: never the user's.
    pub home: Option<std::path::PathBuf>,
    /// Controls scrolled out of view: the name, and where scrolling puts it
    /// (None: it cannot be scrolled there).
    pub out_of_view: Vec<(String, Option<Element>)>,
    /// What the focused field holds, when a test follows its text: selecting
    /// it works only if `selects` says so.
    pub field: Option<String>,
    pub selects: bool,
    pub selected: bool,
    /// The screen's picture, from a file, for the checks that look at it.
    pub shot: Option<String>,
    /// The window in front, when it is not the app's first one.
    pub in_front: Option<[f64; 4]>,
    /// The app says nothing about its focus until this time.
    pub focus_from: Option<std::time::Instant>,
    /// A page that scrolls, if set.
    pub page: Option<std::sync::Arc<std::sync::Mutex<FakePage>>>,
    /// Another app comes to the front at this time.
    pub front_at: Option<(std::time::Instant, String)>,
    pub headings: Vec<crate::nav::Part>,
    pub shown: Vec<usize>,
    pub slideshow: Option<bool>,
    pub title: String,
    /// How the focused element changes after Cmd+F: its role.
    pub find_role: Option<String>,
    /// What the find bar counts; Return goes to the next match.
    pub find_count: Option<(u32, u32)>,
    /// The app that owns every point (a privacy prompt's helper), if set.
    pub owner: Option<String>,
    /// Small spots of the picture that change: where, and after every action
    /// (None) or by themselves, every so many ms (a clock, a spinner).
    pub dabs: Vec<([f64; 4], Option<u64>)>,
    /// A figure that walks right by itself: where it began, and points a second.
    pub walker: Option<([f64; 4], f64)>,
    /// Draws over the picture, given the seconds since the start.
    pub scene: Option<fn(f64, &mut Frame)>,
    /// Colours the page draws: where, which, and from the first press on only.
    pub tints: Vec<([f64; 4], [u8; 3], bool)>,
    /// The close button of a small window over the app.
    pub close_button: Option<Element>,
    acts: usize,
    pub born: std::time::Instant,
    pub size: (usize, usize),
    /// Pixels per point of the pretend screen's pictures (2: Retina).
    pub pixels: usize,
    pub elements: Vec<Element>,
    /// What the page shows once `hold_shown` is set (a total that changes
    /// while a card waits for the user).
    pub elements_after_hold: Option<Vec<Element>>,
    /// What the screen shows from that moment on (a page still opening).
    pub elements_at: Option<(std::time::Instant, Vec<Element>)>,
    /// After this many presses the dialog is closed and the page shows these.
    pub dialog_closes: Option<(usize, Vec<Element>)>,
    pub hold_shown: std::sync::Arc<std::sync::atomic::AtomicBool>,
    /// How the page answers a click: after this long, with these controls
    /// (None: only the picture changes).
    pub answer: Option<(std::time::Duration, Option<Vec<Element>>)>,
    /// What stands where after a scroll, told only this long after it.
    pub scrolled_to: Option<(std::time::Duration, Vec<Element>)>,
    pub clicked_at: Option<std::time::Instant>,
    /// Another tab: its title and controls. Ctrl+Tab changes to it and back.
    pub tab: Option<(String, Vec<Element>)>,
    pub front: String,
    /// The background browser: a page that gives no text, and one that only
    /// draws what is on it but tells the rest.
    pub page_unread: bool,
    pub only_drawn: bool,
    /// The controls once a drag was made.
    pub after_drag: Option<Vec<Element>>,
    pub focused_role: String,
    /// The front window's default button.
    pub default_button: Option<Element>,
    pub clicks: Vec<(i32, i32)>,
    /// Right clicks and double clicks: (x, y, right, count).
    pub fancy_clicks: Vec<(i32, i32, bool, u32)>,
    /// click_full, hover, scroll_x and mouse_button, as text, in order.
    pub extra: Vec<String>,
    pub drags: Vec<((i32, i32), (i32, i32))>,
    /// After this many typed strings, the front app becomes this one (it quit).
    pub quit_after_types: Option<(usize, String)>,
    /// When this many pieces of text have gone out, another window comes to
    /// the front by itself: its app, window number and title.
    pub comes_after: Option<(usize, String, u32, String)>,
    /// The field takes a text in bit by bit: so many letters show
    /// by now, and so many more at each look.
    pub slow_field: Option<(usize, usize)>,
    /// The field tells no more than so many bytes of what it holds.
    pub tells_most: Option<usize>,
    /// After so many pieces of a text its field loses the focus.
    pub leaves_after: Option<usize>,
    /// After so many pieces of a text the user presses Stop.
    pub stops_after: Option<usize>,
    /// The same at this grab of the screen.
    pub comes_at_grab: Option<(usize, String, u32, String)>,
    pub quit: Vec<String>,
    /// Actions change nothing on screen (to test the stuck detector).
    pub static_screen: bool,
    pub own_pointer: bool,
    /// Every look finds another picture.
    pub moves_between_looks: bool,
    /// Its pictures take turns: every other one a shade lighter.
    pub takes_turns: bool,
    /// How long the words of a picture take to read.
    pub reading_takes: std::time::Duration,
    /// Every action is answered, and a moment later the screen is the one
    /// from before again (a next question that looks like the last one).
    pub same_again: bool,
    /// The pages an action opens, one after the other, from the start again
    /// after the last.
    pub pages: Vec<Vec<Element>>,
    page_at: usize,
    back_at: usize,
    /// VS Code: says yes to text through Accessibility, shows nothing, and
    /// reports an empty field whatever it holds.
    pub ax_deaf: bool,
    pub set_values: Vec<(i32, i32, f64)>,
    pub typed: Vec<String>,
    pub keys: Vec<String>,
    /// The keys that were held, and for how many ms.
    pub holds: Vec<(String, u64)>,
    pub scrolls: Vec<(i32, i32, i32)>,
    /// Presses and inserts done through Accessibility (background mode).
    pub ax_presses: Vec<(i32, i32)>,
    /// An Accessibility press is taken and does nothing.
    pub ax_idle: bool,
    /// Where something scrolls; `None`: everywhere.
    pub scrollable: Option<[f64; 4]>,
    pub ax_inserted: Vec<String>,
    pub opened: Vec<String>,
    /// The text of the field in use; typing goes to its end.
    pub document: Option<String>,
    /// What is selected, read by read; the last one stays.
    pub selections: Vec<crate::desktop::Selected>,
    /// After this many clicks, the pointer moves by itself (the user takes over).
    pub user_moves_after: Option<usize>,
    /// The user's own clicks, for Guide mode: each is (x, y) in points.
    pub user_clicks: Vec<(i32, i32)>,
    /// The user moves the real mouse while the planner looks at this
    /// screenshot (1 = the first look), so after Oxidive's last input.
    pub user_moves_on_look: Option<usize>,
    /// The controls of the page come without its long texts, as on a Mac.
    pub no_long: bool,
    /// The first try to select a field's text fails.
    pub selects_late: bool,
    /// Called with the name of a call right before it is done: a test may
    /// press Stop there.
    pub on_call: Option<Box<dyn FnMut(&str) + Send>>,
    grabs: usize,
    user_moved_at: Option<std::time::Instant>,
    /// The screen changes by itself right after this look (1 = the first),
    /// while the planner is thinking about it.
    pub change_after_look: Option<usize>,
    /// Windows that opened by themselves (a dialog), for window_signature.
    pub windows_opened: usize,
    /// Another window on top at every point (a banner, another app).
    pub cover: Option<crate::desktop::TopWindow>,
    /// The window list front to back; when set, it decides what is on top.
    pub windows: Vec<crate::desktop::WindowInfo>,
    sig_reads: usize,
    presses: u64,
    version: u8,
    cursor: Option<(i32, i32)>,
    pub guard: crate::guard::Guard,
    /// The front app's window number.
    pub window: u32,
}

/// A form as Chrome shows one to Accessibility: a press on a list opens it
/// and leaves the keyboard with no field, and keys go to the open list.
#[derive(Default)]
pub struct Form {
    /// Every control, with the text or the choice it holds in `value`.
    pub els: Vec<Element>,
    pub options: Vec<String>,
    pub focus: Option<usize>,
    /// A native form: the focus stays in the field when a list opens.
    pub keeps_focus: bool,
    /// The app does not give up the focus for a click on a field.
    pub stubborn: bool,
    /// The page draws its list itself: the items are plain texts under it,
    /// each listed once, and a second press on the list closes it.
    pub drawn_list: bool,
    /// Chrome's second telling of the items lies on the list itself, and the
    /// chosen one is told there while the list is closed too.
    pub slivers: bool,
    /// A number above the first list that is another one at every look.
    pub ticks: Option<u32>,
    /// A page that draws its list puts this behind what was chosen.
    pub arrow: String,
    /// A field that has the keyboard and takes no text.
    pub deaf: String,
    /// A field that offers items for what is typed holds only one of them:
    /// text alone is no choice. What was chosen in it.
    pub picked: Option<String>,
    /// The page writes this into a field by itself after the first typing.
    pub rewrites: Option<(usize, String)>,
    /// A field that holds this many letters hands the focus to the next one.
    pub jumps: Option<usize>,
    /// The name of the button that sends the form.
    pub button: String,
    /// The button empties the fields once it took them.
    pub empties: bool,
    /// Return takes the text of the field with the focus as one more entry,
    /// and the emptied field stands behind it.
    pub entries: Option<Vec<String>>,
    pub open: Option<usize>,
    pub selected: bool,
    /// What every press on the button sent.
    pub sent: Vec<Vec<(String, String)>>,
    /// Texts a field took that was not asked for, at any moment.
    pub history: Vec<(String, String)>,
}

impl Form {
    /// What a field or list holds.
    pub fn held(&self, name: &str) -> &str {
        self.els.iter().find(|e| e.name == name && e.role != "AXStaticText").map_or("", |e| &e.value)
    }
    pub fn index(&self, name: &str) -> usize {
        self.els.iter().position(|e| e.name == name && e.role != "AXStaticText").unwrap()
    }
    /// What each press on the button sent for a field.
    pub fn sent(&self, name: &str) -> Vec<&str> {
        self.sent.iter().map(|s| s.iter().find(|(n, _)| n == name).map_or("", |(_, v)| v.as_str())).collect()
    }
    fn items(&self) -> Vec<Element> {
        let Some(l) = self.open.map(|i| &self.els[i]) else { return Vec::new() };
        let role = if self.drawn_list { "AXStaticText" } else { "AXMenuItem" };
        let typed = if l.role == "AXComboBox" { l.value.to_lowercase() } else { String::new() };
        self.options.iter().filter(|o| o.to_lowercase().contains(&typed)).enumerate().map(|(k, o)| Element { role: role.into(), name: o.clone(), x: l.x - 8.0, y: l.y + 6.0 + 28.0 * k as f64, w: l.w, h: 28.0, ..Default::default() }).collect()
    }
    fn at(els: &[Element], x: f64, y: f64) -> Option<usize> {
        els.iter().position(|e| x >= e.x && y >= e.y && x <= e.x + e.w && y <= e.y + e.h)
    }
    /// Chrome lists every item of an open list a second time, at places
    /// where another item is.
    fn ghosts(&self) -> Vec<Element> {
        if self.drawn_list {
            return Vec::new();
        }
        if self.slivers {
            let on = |l: &Element, name: &String| Element { role: "AXMenuItem".into(), name: name.clone(), value: String::new(), h: 5.0, ..l.clone() };
            let open = self.open.map(|i| &self.els[i]);
            let lists = self.els.iter().filter(|e| e.role == "AXPopUpButton" && !e.value.is_empty());
            return lists.flat_map(|l| if open == Some(l) { self.options.iter().map(|o| on(l, o)).collect() } else { vec![on(l, &l.value)] }).collect();
        }
        self.items().into_iter().map(|e| Element { y: e.y - 56.0, ..e }).collect()
    }
    /// The controls as a look reads them: a text field does not tell its text.
    fn shown(&self) -> Vec<Element> {
        let bare = |e: &Element| if crate::target::editable(e) { Element { value: String::new(), ..e.clone() } } else { e.clone() };
        self.items().into_iter().chain(self.els.iter().map(bare)).collect()
    }
    fn press(&mut self, x: f64, y: f64) {
        let items = self.items();
        if let Some(l) = self.open.take() {
            if let Some(k) = Self::at(&items, x, y) {
                self.els[l].value = format!("{}{}", items[k].name, self.arrow);
                self.picked = Some(items[k].name.clone());
            }
            return;
        }
        let Some(mut i) = Self::at(&self.els, x, y) else { return };
        if self.els[i].role == "AXStaticText" {
            // The label of a field or a list gives it the focus, no more.
            let name = self.els[i].name.clone();
            let Some(of) = self.els.iter().position(|e| e.role != "AXStaticText" && e.name == name) else {
                // A text that belongs to nothing: the page has the keyboard.
                self.focus = None;
                return;
            };
            i = of;
            self.focus = Some(i);
            return;
        }
        match self.els[i].role.as_str() {
            "AXComboBox" => {
                self.open = Some(i);
                self.focus = Some(i);
            }
            "AXPopUpButton" => {
                self.open = Some(i);
                if !self.keeps_focus {
                    self.focus = None;
                }
            }
            "AXCheckBox" | "AXRadioButton" => self.els[i].value = "1".into(),
            "AXButton" if self.els[i].name == self.button => {
                self.sent.push(self.els.iter().filter(|e| !matches!(e.role.as_str(), "AXStaticText" | "AXButton")).map(|e| (e.name.clone(), e.value.clone())).collect());
                if self.empties {
                    self.els.iter_mut().filter(|e| crate::target::editable(e)).for_each(|e| e.value.clear());
                }
            }
            _ if self.stubborn => {}
            _ => self.focus = Some(i),
        }
    }
    fn write(&mut self, text: &str) {
        if self.open.is_some_and(|i| self.els[i].role != "AXComboBox") {
            return;
        }
        let Some(e) = self.focus.map(|i| &mut self.els[i]).filter(|e| crate::target::editable(e)) else { return };
        if e.name == self.deaf {
            return;
        }
        if std::mem::take(&mut self.selected) {
            e.value.clear();
        }
        e.value.push_str(text);
        self.history.push((e.name.clone(), e.value.clone()));
        if self.jumps.is_some_and(|n| e.value.chars().count() >= n) {
            self.focus = self.focus.map(|i| i + 1).filter(|i| self.els.get(*i).is_some_and(crate::target::editable)).or(self.focus);
        }
    }
}

/// A pretend process id for an app's name.
pub fn pid_of(app: &str) -> i32 {
    app.bytes().fold(7i32, |a, b| a.wrapping_mul(31).wrapping_add(b as i32)) & 0xffff
}

impl FakeDesktop {
    /// A 1000x600 point screen (scale 1) with a few named controls.
    pub fn new() -> Self {
        let el = |role: &str, name: &str, x: f64, y: f64| Element { role: role.into(), name: name.into(), x, y, w: 120.0, h: 30.0, ..Default::default() };
        Self {
            drawn: None,
            dialog: Vec::new(),
            drawn_then: None,
            drawn_steps: Vec::new(),
            alone: String::new(),
            alone_tall: 0.0,
            stages: Vec::new(),
            stage_of: None,
            over: Some(Vec::new()),
            private_over: Vec::new(),
            parts_read: Vec::new(),
            window_at: None,
            passing: None,
            countdown: None,
            form: None,
            deck: None,
            shot: None,
            pixels: 1,
            in_front: None,
            focus_from: None,
            page: None,
            front_at: None,
            home: None,
            out_of_view: Vec::new(),
            field: None,
            selects: false,
            selected: false,
            headings: Vec::new(),
            shown: Vec::new(),
            slideshow: None,
            title: String::new(),
            find_role: None,
            find_count: None,
            owner: None,
            dabs: Vec::new(),
            walker: None,
            scene: None,
            tints: Vec::new(),
            close_button: None,
            acts: 0,
            born: crate::clock::now(),
            size: (1000, 600),
            elements: vec![
                el("AXRow", "Appearance", 40.0, 100.0),
                el("AXRow", "Wi-Fi", 40.0, 140.0),
                el("AXButton", "Send", 800.0, 40.0),
                el("AXTextField", "Search", 400.0, 40.0),
                el("AXSecureTextField", "Password", 400.0, 300.0),
            ],
            elements_after_hold: None,
            answer: None,
            scrolled_to: None,
            clicked_at: None,
            tab: None,
            hold_shown: Default::default(),
            elements_at: None,
            dialog_closes: None,
            front: "System Settings".into(),
            page_unread: false,
            only_drawn: false,
            after_drag: None,
            focused_role: "AXTextField".into(),
            default_button: None,
            clicks: Vec::new(),
            fancy_clicks: Vec::new(),
            extra: Vec::new(),
            drags: Vec::new(),
            quit_after_types: None,
            comes_after: None,
            slow_field: None,
            tells_most: None,
            leaves_after: None,
            stops_after: None,
            comes_at_grab: None,
            quit: Vec::new(),
            static_screen: false,
            own_pointer: false,
            moves_between_looks: false,
            takes_turns: false,
            reading_takes: std::time::Duration::ZERO,
            same_again: false,
            pages: Vec::new(),
            page_at: 0,
            back_at: 0,
            fields_hold: Vec::new(),
            ax_deaf: false,
            set_values: Vec::new(),
            typed: Vec::new(),
            keys: Vec::new(),
            holds: Vec::new(),
            scrolls: Vec::new(),
            ax_presses: Vec::new(),
            ax_idle: false,
            scrollable: None,
            ax_inserted: Vec::new(),
            opened: Vec::new(),
            document: None,
            selections: Vec::new(),
            user_moves_after: None,
            user_moves_on_look: None,
            no_long: false,
            selects_late: false,
            on_call: None,
            grabs: 0,
            user_moved_at: None,
            change_after_look: None,
            windows_opened: 0,
            cover: None,
            windows: Vec::new(),
            sig_reads: 0,
            user_clicks: Vec::new(),
            presses: 0,
            version: 0,
            cursor: None,
            guard: Default::default(),
            window: 1,
        }
    }

    /// Show screen `i` of the deck.
    pub fn show_screen(&mut self, i: usize) {
        let Some(d) = self.deck.as_mut() else { return };
        d.at = i;
        let s = d.screens[i].clone();
        self.shot = Some(d.dir.join(s["png"].as_str().unwrap_or("")).display().to_string());
        self.title = s["title"].as_str().unwrap_or("").to_string();
        self.elements = s["elements"].as_array().into_iter().flatten().map(|e| {
            let n = |k: &str| e[k].as_f64().unwrap_or(0.0);
            Element { role: e["role"].as_str().unwrap_or("AXButton").into(), name: e["name"].as_str().unwrap_or("").into(), x: n("x"), y: n("y"), w: n("w"), h: n("h"), ..Default::default() }
        }).collect();
    }

    fn deck_click(&mut self, x: f64, y: f64) {
        let Some(d) = self.deck.as_ref() else { return };
        let hit = d.screens[d.at]["elements"].as_array().into_iter().flatten().find(|e| {
            let n = |k: &str| e[k].as_f64().unwrap_or(0.0);
            !e["go"].is_null() && x >= n("x") && y >= n("y") && x <= n("x") + n("w") && y <= n("y") + n("h")
        }).cloned();
        let line = serde_json::json!({"screen": d.at, "click": hit.as_ref().map(|e| e["name"].clone())});
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&d.log) {
            let _ = std::io::Write::write_all(&mut f, format!("{line}\n").as_bytes());
        }
        if let Some(to) = hit.and_then(|e| e["go"].as_u64()) {
            self.show_screen(to as usize);
        }
    }

    fn changed(&mut self) {
        self.acts += 1;
        if !self.pages.is_empty() {
            self.elements = self.pages[self.page_at % self.pages.len()].clone();
            self.page_at += 1;
        }
        if self.static_screen {
            return;
        }
        self.version = self.version.wrapping_add(1);
        self.back_at = self.grabs + 3;
    }
}

impl FakeDesktop {
    fn answer_click(&mut self) {
        while let (Some(at), Some((after, _))) = (self.clicked_at.filter(|_| self.stage_of.is_none_or(|(a, b)| self.clicks.last().is_some_and(|c| (a..b).contains(&c.1)))), self.stages.first())
            && crate::clock::since(at) >= *after
        {
            self.elements = self.stages.remove(0).1;
        }
        let due = matches!((&self.answer, self.clicked_at), (Some((after, _)), Some(at)) if crate::clock::since(at) >= *after);
        if due && let Some((_, els)) = self.answer.take() {
            self.version = self.version.wrapping_add(60);
            if let Some(e) = els {
                self.elements = e;
            }
        }
    }
    pub fn move_pointer(&mut self, x: i32, y: i32) {
        self.cursor = Some((x, y));
    }
}

impl Default for FakeDesktop {
    fn default() -> Self {
        Self::new()
    }
}

impl FakeDesktop {
    fn all_elements(&mut self) -> Vec<Element> {
        if let Some(f) = &mut self.form {
            if !f.history.is_empty() && let Some((i, t)) = f.rewrites.take() {
                f.els[i].value = t;
            }
            let mut all: Vec<Element> = f.ghosts().into_iter().chain(f.shown()).collect();
            crate::target::drop_slivers(&mut all);
            if let Some(n) = &mut f.ticks
                && let Some(l) = f.els.iter().find(|e| e.role == "AXPopUpButton" && !e.value.is_empty())
            {
                *n += 1;
                all.push(Element { role: "AXStaticText".into(), name: format!("{n}°"), x: l.x, y: l.y - 90.0, w: 30.0, h: 15.0, ..Default::default() });
            }
            return all;
        }
        self.answer_click();
        self.close_dialog();
        if let Some((_, e)) = self.elements_at.take_if(|(t, _)| std::time::Instant::now() >= *t) {
            self.elements = e;
        }
        if self.hold_shown.load(std::sync::atomic::Ordering::SeqCst)
            && let Some(e) = self.elements_after_hold.take()
        {
            self.elements = e;
        }
        let mut all = self.elements.clone();
        if let Some((e, from, since)) = &self.countdown {
            let left = (from - since.elapsed().as_secs_f64()).max(0.0).ceil();
            all.push(Element { name: format!("{} {left}", e.name), ..e.clone() });
        }
        all
    }
    fn called(&mut self, name: &str) {
        if let Some(f) = &mut self.on_call {
            f(name);
        }
    }
    fn close_dialog(&mut self) {
        let pressed = self.clicks.len() + self.ax_presses.len();
        if let Some((_, e)) = self.dialog_closes.take_if(|(n, _)| pressed >= *n) {
            self.elements = e;
            self.dialog.clear();
        }
    }
}

impl Desktop for FakeDesktop {
    fn field_left(&mut self) -> bool {
        self.leaves_after == Some(0)
    }
    fn guard(&mut self) -> Option<&mut crate::guard::Guard> {
        Some(&mut self.guard)
    }
    fn receiver(&mut self, to: crate::guard::To) -> crate::guard::Receiver {
        let app = match to {
            crate::guard::To::Keys => self.front_app(),
            crate::guard::To::Point(x, y) => self.owner.clone().or_else(|| self.top_window_at(x, y).map(|w| w.owner)),
        }
        .unwrap_or_default();
        let dialog = self.windows.iter().map(|w| w.owner.clone()).find(|o| crate::safety::system_dialog(o));
        crate::guard::Receiver { pid: pid_of(&app), app, window: self.window, dialog }
    }
    fn owner_at(&mut self, _x: f64, _y: f64) -> Option<String> {
        self.owner.clone()
    }

    fn grab(&mut self) -> Result<Frame> {
        self.answer_click();
        #[cfg(test)]
        crate::clock::pass(std::time::Duration::from_millis(10));
        self.grabs += 1;
        if self.comes_at_grab.as_ref().is_some_and(|c| c.0 == self.grabs)
            && let Some((_, app, w, t)) = self.comes_at_grab.take()
        {
            (self.front, self.window, self.title) = (app, w, t);
        }
        if self.moves_between_looks {
            self.version = self.version.wrapping_add(40);
        }
        if self.same_again && self.grabs > self.back_at {
            self.version = 0;
        }
        if self.user_moves_on_look == Some(self.grabs) {
            std::thread::sleep(std::time::Duration::from_millis(5));
            self.user_moved_at = Some(std::time::Instant::now());
        }
        if let Some(i) = self.shot.as_ref().and_then(|p| image::open(p).ok()) {
            let i = i.to_rgba8();
            return Ok(Frame { w: i.width() as usize, h: i.height() as usize, data: i.into_raw(), bgra: false });
        }
        let (w, h) = (self.size.0 * self.pixels, self.size.1 * self.pixels);
        let at = self.page.as_ref().and_then(|p| p.lock().ok().map(|p| (p.pos as i64 % 251) as u8)).unwrap_or(0);
        let mut f = Frame { w, h, data: vec![self.version.wrapping_add(at).wrapping_add(if self.takes_turns && self.grabs % 2 == 1 { 60 } else { 0 }); w * h * 4], bgra: false };
        for (r, every) in &self.dabs {
            let n = every.map_or(self.acts, |ms| (crate::clock::since(self.born).as_millis() as u64 / ms) as usize);
            let [x, y, dw, dh] = r.map(|v| v as usize * self.pixels);
            for row in y..(y + dh).min(h) {
                f.data[(row * w + x) * 4..(row * w + (x + dw).min(w)) * 4].fill((40 + n % 5 * 40) as u8);
            }
        }
        if let Some(([x, y, dw, dh], speed)) = self.walker {
            let x = ((x + speed * crate::clock::since(self.born).as_secs_f64()) * self.pixels as f64) as usize;
            for row in (y as usize * self.pixels..(y + dh) as usize * self.pixels).take_while(|r| *r < h) {
                f.data[(row * w + x.min(w)) * 4..(row * w + (x + dw as usize * self.pixels).min(w)) * 4].fill(250);
            }
        }
        if let Some(draw) = self.scene {
            draw(crate::clock::since(self.born).as_secs_f64(), &mut f);
        }
        for (r, colour, after) in &self.tints {
            if *after && self.clicked_at.is_none() {
                continue;
            }
            let [x, y, dw, dh] = r.map(|v| v as usize * self.pixels);
            for row in y..(y + dh).min(h) {
                for px in f.data[(row * w + x) * 4..(row * w + (x + dw).min(w)) * 4].chunks_exact_mut(4) {
                    px[..3].copy_from_slice(colour);
                }
            }
        }
        Ok(f)
    }
    fn points(&self) -> (f64, f64) {
        (self.size.0 as f64, self.size.1 as f64)
    }
    fn eyes(&mut self, _excluded: Vec<String>) -> Option<crate::flash::Eyes> {
        let (draw, born, (w, h)) = (self.scene?, self.born, (self.size.0 * self.pixels, self.size.1 * self.pixels));
        Some(Box::new(move || {
            let mut f = Frame { w, h, data: vec![0; w * h * 4], bgra: false };
            draw(born.elapsed().as_secs_f64(), &mut f);
            Some(f)
        }))
    }
    fn watcher(&mut self, _excluded: Vec<String>) -> Option<crate::watch::Reader> {
        let passing = self.passing.clone()?;
        let still = crate::watch::texts(&self.elements, self.points());
        let t = std::time::Instant::now();
        Some(Box::new(move || {
            let now = t.elapsed().as_millis() as u64;
            Some(still.iter().cloned().chain(passing.iter().filter(|p| p.0 <= now && now < p.1).map(|p| (p.2.clone(), false))).collect())
        }))
    }
    fn picture_lines(&mut self, picture: &Frame, part: [f64; 4]) -> Vec<([f64; 4], String)> {
        self.parts_read.push(part);
        if picture.w < 400 && self.deck.is_none() {
            return Some(self.alone.clone()).filter(|t| !t.is_empty() && picture.h as f64 >= self.alone_tall * self.pixels as f64).map(|t| (part, t)).into_iter().collect();
        }
        if !self.drawn_steps.is_empty() {
            let i = picture.data.first().map_or(0, |v| *v as usize).min(self.drawn_steps.len() - 1);
            return self.drawn_steps[i].clone();
        }
        let Some((before, after)) = &self.drawn else { return Vec::new() };
        match (picture.data.first(), &self.drawn_then) {
            (Some(0), _) => before.clone(),
            (Some(2..), Some(then)) => then.clone(),
            _ => after.clone(),
        }
    }
    fn line_reader(&mut self) -> Option<crate::desktop::LineReader> {
        let (drawn, takes) = (self.drawn.clone()?, self.reading_takes);
        Some(Box::new(move |picture, _| {
            std::thread::sleep(takes);
            if picture.data.first() == Some(&0) { drawn.0 } else { drawn.1 }
        }))
    }
    fn lying_over(&mut self, part: [f64; 4], _excluded: &[String]) -> Option<Vec<[f64; 4]>> {
        if self.private_over.iter().any(|w| w[0] < part[0] + part[2] && part[0] < w[0] + w[2] && w[1] < part[1] + part[3] && part[1] < w[1] + w[3]) {
            return None;
        }
        self.over.clone()
    }
    fn picture_texts(&mut self, _excluded: &[String]) -> Vec<String> {
        self.deck.as_ref().and_then(|d| d.screens[d.at]["ocr"].as_array().cloned()).into_iter().flatten().filter_map(|t| t.as_str().map(str::to_string)).collect()
    }
    fn page_unread(&mut self) -> bool {
        self.page_unread
    }

    fn drawn_at(&mut self, _x: f64, _y: f64) -> bool {
        self.only_drawn
    }

    fn window_texts(&mut self) -> Vec<Element> {
        self.elements().into_iter().filter(|e| e.name.chars().count() <= 80).collect()
    }

    fn answer_texts(&mut self) -> Vec<Element> {
        self.all_elements().into_iter().filter(|e| e.name.chars().count() <= crate::desktop::LONG).collect()
    }

    fn elements(&mut self) -> Vec<Element> {
        let short = self.no_long;
        self.all_elements().into_iter().filter(|e| !short || e.name.chars().count() <= 80).collect()
    }
    fn files_root(&mut self) -> Option<std::path::PathBuf> {
        self.home.clone()
    }
    fn bring_into_view(&mut self, el: &Element) -> crate::desktop::View {
        let Some(i) = self.out_of_view.iter().position(|(n, _)| *n == el.name) else { return crate::desktop::View::Seen };
        let Some(to) = self.out_of_view[i].1.clone() else { return crate::desktop::View::Hidden };
        self.out_of_view.remove(i);
        if let Some(e) = self.elements.iter_mut().find(|e| e.name == el.name) {
            *e = to.clone();
        }
        crate::desktop::View::Moved(to)
    }
    fn select_field(&mut self) -> Result<bool> {
        self.called("select_field");
        self.gate(crate::guard::To::Keys)?;
        if let Some(f) = &mut self.form {
            f.selected = true;
            return Ok(true);
        }
        self.selected = self.selects && !std::mem::take(&mut self.selects_late);
        Ok(self.selected)
    }
    fn text_at(&mut self, x: f64, y: f64) -> Option<String> {
        let held = self.fields_hold.iter().find(|(r, _)| x >= r[0] && y >= r[1] && x <= r[0] + r[2] && y <= r[1] + r[3]).map(|(_, t)| t.clone());
        held.or_else(|| self.element_at(x, y).map(|e| e.name)).filter(|t| !t.is_empty())
    }
    fn element_at(&mut self, x: f64, y: f64) -> Option<Element> {
        if let Some(f) = &self.form {
            let els = f.shown();
            return Form::at(&els, x, y).map(|i| els[i].clone());
        }
        self.elements.iter().find(|e| x >= e.x && y >= e.y && x <= e.x + e.w && y <= e.y + e.h).cloned()
    }
    fn field_at(&mut self, x: f64, y: f64) -> Option<Element> {
        let f = self.form.as_ref()?;
        if f.open.is_some() {
            return None;
        }
        Form::at(&f.els, x, y).map(|i| f.els[i].clone())
    }
    fn focus_field(&mut self, x: f64, y: f64) -> Result<bool> {
        self.called("focus_field");
        self.gate(crate::guard::To::Point(x, y))?;
        let Some(f) = self.form.as_mut().filter(|f| !f.stubborn) else { return Ok(false) };
        f.open = None;
        f.focus = Form::at(&f.els, x, y);
        Ok(true)
    }
    fn dialog_text(&mut self) -> Vec<String> {
        self.close_dialog();
        self.dialog.clone()
    }
    fn focused(&mut self) -> Option<Element> {
        if let Some(f) = &self.form {
            let page = Element { role: "AXWebArea".into(), name: "Page".into(), ..Default::default() };
            return Some(f.focus.map_or(page, |i| Element { value: String::new(), ..f.els[i].clone() }));
        }
        if self.focus_from.is_some_and(|t| std::time::Instant::now() < t) {
            return None;
        }
        let role = self.focused_role.clone();
        self.elements.iter().find(|e| e.role == role).cloned()
    }
    fn front_app(&mut self) -> Option<String> {
        if let Some((t, app)) = self.front_at.clone().filter(|(t, _)| std::time::Instant::now() >= *t) {
            let _ = t;
            self.front = app;
            self.front_at = None;
        }
        Some(self.front.clone())
    }
    fn field_text(&mut self, _app: &str, _window: &str) -> Option<String> {
        self.document.clone()
    }
    fn replace_text(&mut self, _app: &str, at: usize, len: usize, with: &str) -> Result<()> {
        let mut u: Vec<u16> = self.document.clone().unwrap_or_default().encode_utf16().collect();
        u.splice(at..at + len, with.encode_utf16());
        self.document = Some(String::from_utf16(&u)?);
        Ok(())
    }
    fn selected(&mut self) -> Option<crate::desktop::Selected> {
        if self.selections.len() > 1 { Some(self.selections.remove(0)) } else { self.selections.first().cloned() }
    }
    fn close_button(&mut self, _x: f64, _y: f64) -> Option<Element> {
        self.close_button.clone()
    }
    fn window_title(&mut self) -> Option<String> {
        (!self.title.is_empty()).then(|| self.title.clone())
    }
    fn scroll_area(&mut self) -> Option<crate::desktop::Area> {
        self.page.as_ref().map(|_| crate::desktop::Area { rect: [0.0, 0.0, self.size.0 as f64, self.size.1 as f64], web: true })
    }
    fn scroll_pos(&mut self) -> Option<f64> {
        let p = self.page.as_ref()?.lock().ok()?;
        (p.bar && p.max() > 0.0).then(|| p.pos / p.max())
    }
    fn set_scroll_pos(&mut self, to: f64) -> bool {
        if self.gate(crate::guard::To::Keys).is_err() {
            return false;
        }
        let Some(mut p) = self.page.as_ref().and_then(|p| p.lock().ok()) else { return false };
        if p.bar {
            p.pos = p.max() * to;
        }
        p.bar
    }
    fn wheel(&mut self, _area: &crate::desktop::Area) -> Option<Box<dyn crate::desktop::Wheel>> {
        self.page.clone().map(|p| Box::new(FakeWheel(p)) as Box<dyn crate::desktop::Wheel>)
    }
    fn inputs(&mut self) -> crate::desktop::Inputs {
        self.page.as_ref().and_then(|p| p.lock().ok().map(|p| p.inputs)).unwrap_or_default()
    }
    fn headings(&mut self, _name: &str) -> Vec<crate::nav::Part> {
        self.headings.clone()
    }
    fn show_heading(&mut self, i: usize) -> Option<f64> {
        self.gate(crate::guard::To::Keys).ok()?;
        self.shown.push(i);
        self.headings.get(i).map(|_| 10.0)
    }
    fn find_count(&mut self) -> Option<(u32, u32)> {
        let returns = self.keys.iter().filter(|k| *k == "return").count() as u32;
        self.find_count.map(|(i, n)| (i + returns, n))
    }
    fn slideshow(&mut self) -> Option<bool> {
        self.slideshow
    }
    fn return_buttons(&mut self) -> Vec<Element> {
        self.default_button.clone().into_iter().collect()
    }
    fn focused_value(&mut self) -> Option<String> {
        if let Some(f) = &self.form {
            return f.focus.map(|i| f.els[i].value.clone());
        }
        if self.ax_deaf {
            return Some(String::new());
        }
        if let Some(f) = &self.field {
            return Some(f.clone());
        }
        if self.document.is_some() {
            return self.document.clone();
        }
        let all = format!("{}{}", self.typed.concat(), self.ax_inserted.concat());
        if let Some((n, more)) = &mut self.slow_field {
            // Each look finds some more letters taken in.
            *n += if all.is_empty() { 0 } else { *more };
            return Some(all.chars().take(*n).collect());
        }
        if let Some(most) = self.tells_most.filter(|m| *m < all.len()) {
            return Some(all[..all.floor_char_boundary(most)].to_string());
        }
        Some(all)
    }
    fn click(&mut self, x: i32, y: i32) -> Result<()> {
        self.gate_press(x as f64, y as f64)?;
        self.clicks.push((x, y));
        self.clicked_at.get_or_insert_with(crate::clock::now);
        self.cursor = Some((x, y));
        self.deck_click(x as f64, y as f64);
        if let Some(f) = &mut self.form {
            f.press(x as f64, y as f64);
        }
        self.changed();
        Ok(())
    }
    fn click_with(&mut self, x: i32, y: i32, right: bool, count: u32) -> Result<()> {
        self.gate_press(x as f64, y as f64)?;
        self.fancy_clicks.push((x, y, right, count));
        self.cursor = Some((x, y));
        self.changed();
        Ok(())
    }
    fn click_full(&mut self, x: i32, y: i32, button: &str, count: u32, mods: &[String]) -> Result<()> {
        self.gate_press(x as f64, y as f64)?;
        self.extra.push(format!("click {button} x{count} [{}] at {x},{y}", mods.join("+")));
        self.cursor = Some((x, y));
        self.changed();
        Ok(())
    }
    fn clipboard(&mut self) -> Option<String> {
        Some(self.extra.iter().rev().find_map(|e| e.strip_prefix("copy ").map(str::to_string)).unwrap_or_default())
    }
    fn set_clipboard(&mut self, text: &str) -> Result<()> {
        self.extra.push(format!("copy {text}"));
        Ok(())
    }
    fn save_screenshot(&mut self, what: &str, to: &str) -> Result<String> {
        self.extra.push(format!("screenshot {what} to {to}"));
        Ok(format!("{to} (pretend)"))
    }
    fn place_window(&mut self, app: &str, place: &str) -> Result<String> {
        self.gate_open(app)?;
        self.extra.push(format!("window {app} {place}"));
        Ok(place.into())
    }
    fn hover(&mut self, x: i32, y: i32) -> Result<()> {
        self.gate(crate::guard::To::Point(x as f64, y as f64))?;
        self.extra.push(format!("hover {x},{y}"));
        self.cursor = Some((x, y));
        self.changed();
        Ok(())
    }
    fn scroll_x(&mut self, x: i32, y: i32, dx: i32) -> Result<()> {
        self.gate(crate::guard::To::Point(x as f64, y as f64))?;
        self.extra.push(format!("scroll_x {dx} at {x},{y}"));
        self.changed();
        Ok(())
    }
    fn mouse_button(&mut self, x: i32, y: i32, down: bool) -> Result<()> {
        if down {
            self.gate_press(x as f64, y as f64)?;
        }
        self.extra.push(format!("mouse {} at {x},{y}", if down { "down" } else { "up" }));
        self.cursor = Some((x, y));
        self.changed();
        Ok(())
    }
    fn drag(&mut self, from: (i32, i32), to: (i32, i32)) -> Result<()> {
        self.gate_press(from.0 as f64, from.1 as f64)?;
        self.drags.push((from, to));
        if let Some(e) = self.after_drag.take() {
            self.elements = e;
        }
        self.cursor = Some(to);
        self.changed();
        Ok(())
    }
    fn set_value(&mut self, x: f64, y: f64, value: f64) -> Result<Option<f64>> {
        self.gate_press(x, y)?;
        self.set_values.push((x as i32, y as i32, value));
        self.changed();
        Ok(Some(value))
    }
    fn app_running(&mut self, app: &str) -> bool {
        !self.quit.iter().any(|q| q == app)
    }
    fn type_text(&mut self, text: &str) -> Result<()> {
        self.called("type_text");
        self.gate_text()?;
        if self.comes_after.is_some() || self.leaves_after.is_some() || self.stops_after.is_some() {
            let mut sent = String::new();
            for part in crate::desktop::pieces(text) {
                if let Err(e) = self.next_piece() {
                    self.typed.push(sent);
                    return Err(e);
                }
                sent.push_str(part);
                self.sent_text(part);
                self.leaves_after = self.leaves_after.map(|n| n.saturating_sub(1));
                self.stops_after = self.stops_after.map(|n| n.saturating_sub(1));
                if self.stops_after == Some(0)
                    && let Some(s) = &self.guard.stop
                {
                    s.store(true, std::sync::atomic::Ordering::Relaxed);
                }
                if let Some((n, app, w, t)) = self.comes_after.take() {
                    if n <= 1 {
                        (self.front, self.window, self.title) = (app, w, t);
                    } else {
                        self.comes_after = Some((n - 1, app, w, t));
                    }
                }
            }
            self.typed.push(sent);
            self.changed();
            return Ok(());
        }
        self.typed.push(text.into());
        if let Some(f) = &mut self.form {
            f.write(text);
        }
        if let Some(f) = &mut self.field {
            if std::mem::take(&mut self.selected) {
                f.clear();
            }
            f.push_str(text);
        }
        if let Some(t) = self.document.as_mut() {
            t.push_str(text);
        }
        if let Some((n, app)) = self.quit_after_types.clone() {
            if self.typed.len() == n {
                self.quit.push(std::mem::replace(&mut self.front, app));
            }
        }
        self.changed();
        Ok(())
    }
    fn key_hold(&mut self, combo: &str, ms: u64) -> Result<()> {
        self.holds.push((combo.into(), ms));
        self.key(combo)
    }
    fn key(&mut self, combo: &str) -> Result<()> {
        self.gate_key(combo)?;
        self.keys.push(combo.into());
        if let Some(f) = &mut self.form {
            match combo {
                "escape" => f.open = None,
                "cmd+a" => f.selected = true,
                "return" if f.entries.is_some() => {
                    if let Some(i) = f.focus {
                        let took = std::mem::take(&mut f.els[i].value);
                        f.els[i].x += 40.0;
                        f.entries.as_mut().unwrap().push(took);
                    }
                }
                _ => {}
            }
        }
        if combo == "ctrl+tab"
            && let Some((title, els)) = &mut self.tab
        {
            std::mem::swap(title, &mut self.title);
            std::mem::swap(els, &mut self.elements);
        }
        if combo == "backspace" {
            for t in [self.field.as_mut(), self.document.as_mut()].into_iter().flatten() {
                t.pop();
            }
        }
        // Return presses the button it stands for.
        if combo == "return" && self.default_button.is_some() && !self.stages.is_empty() {
            self.clicked_at.get_or_insert_with(crate::clock::now);
        }
        if combo == "cmd+f"
            && let Some(r) = self.find_role.clone()
        {
            self.focused_role = r;
        }
        self.changed();
        Ok(())
    }
    fn front_window(&mut self) -> Option<[f64; 4]> {
        self.in_front
    }
    fn app_windows(&mut self, app: &str) -> Vec<[f64; 4]> {
        // The pretend app has one window over the left half of the screen.
        if app.eq_ignore_ascii_case(&self.front) { vec![self.window_at.unwrap_or([0.0, 0.0, self.size.0 as f64 / 2.0, self.size.1 as f64])] } else { Vec::new() }
    }
    fn ax_press(&mut self, x: f64, y: f64) -> Result<bool> {
        self.gate_press(x, y)?;
        if self.element_at(x, y).is_none() {
            return Ok(false);
        }
        self.ax_presses.push((x as i32, y as i32));
        if self.ax_idle {
            self.clicked_at.get_or_insert_with(crate::clock::now);
            return Ok(true);
        }
        self.deck_click(x, y);
        if let Some(f) = &mut self.form {
            f.press(x, y);
        }
        self.changed();
        Ok(true)
    }
    fn ax_insert(&mut self, text: &str) -> Result<bool> {
        self.gate_text()?;
        self.ax_inserted.push(text.into());
        if let Some(f) = &mut self.form {
            f.write(text);
            return Ok(true);
        }
        if self.ax_deaf {
            return Ok(true);
        }
        if let Some(f) = &mut self.field {
            if std::mem::take(&mut self.selected) {
                f.clear();
            }
            f.push_str(text);
        }
        if let Some(t) = self.document.as_mut() {
            t.push_str(text);
        }
        self.changed();
        Ok(true)
    }
    fn scrolls_at(&mut self, x: f64, y: f64) -> bool {
        self.scrollable.is_none_or(|r| x >= r[0] && y >= r[1] && x <= r[0] + r[2] && y <= r[1] + r[3])
    }
    fn scroll(&mut self, x: i32, y: i32, dy: i32) -> Result<()> {
        self.gate(crate::guard::To::Point(x as f64, y as f64))?;
        self.scrolls.push((x, y, dy));
        if let Some((after, e)) = self.scrolled_to.take() {
            self.elements_at = Some((std::time::Instant::now() + after, e));
        }
        if !self.scrolls_at(x as f64, y as f64) {
            return Ok(());
        }
        if let Some(mut p) = self.page.as_ref().and_then(|p| p.lock().ok()) {
            p.pos = (p.pos + dy as f64).clamp(0.0, p.max());
        }
        self.changed();
        Ok(())
    }
    fn open_app(&mut self, name: &str) -> Result<()> {
        self.gate_open(name)?;
        self.opened.push(name.into());
        self.front = name.into();
        self.changed();
        Ok(())
    }
    fn open_url(&mut self, url: &str) -> Result<()> {
        self.gate_open(url)?;
        self.opened.push(url.into());
        self.changed();
        Ok(())
    }
    fn mouse_presses(&mut self) -> u64 {
        // Each call performs the next pending user click.
        if !self.user_clicks.is_empty() {
            let p = self.user_clicks.remove(0);
            self.cursor = Some(p);
            self.presses += 1;
            self.changed();
        }
        self.presses
    }
    fn own_pointer(&self) -> bool {
        self.own_pointer
    }
    fn mouse_idle(&mut self) -> Option<f64> {
        self.user_moved_at.map(|t| t.elapsed().as_secs_f64())
}

    fn top_window_at(&mut self, x: f64, y: f64) -> Option<crate::desktop::TopWindow> {
        if !self.windows.is_empty() {
            return crate::desktop::top_window_in(&self.windows, x, y, self.points());
        }
        Some(self.cover.clone().unwrap_or(crate::desktop::TopWindow { owner: self.front.clone(), layer: 0, front: true, ..Default::default() }))
    }

    fn window_signature(&mut self) -> Option<String> {
        // A dialog opens right after the look that read the list (the
        // `change_after_look`-th read), while the planner thinks.
        let now = format!("{} windows", 1 + self.windows_opened);
        self.sig_reads += 1;
        if self.change_after_look == Some(self.sig_reads) {
            self.version = self.version.wrapping_add(60);
            self.windows_opened += 1;
        }
        Some(now)
    }
    fn cursor(&mut self) -> Option<(i32, i32)> {
        let moved = self.user_moves_after.is_some_and(|n| self.clicks.len() >= n);
        self.cursor.map(|(x, y)| if moved { (x + 50, y + 50) } else { (x, y) })
    }
}
