//! What the engine needs from the machine. `macos::MacDesktop` is the real
//! one; `fake::FakeDesktop` lets the whole loop run in tests.
use anyhow::Result;
use std::time::{Duration, Instant};

use crate::target::Element;
use crate::vision::Frame;

/// What a click at a point would reach first, from the window server.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TopWindow {
    pub owner: String,
    pub layer: i64,
    pub front: bool,
    /// Other apps' windows over the point that span the whole display (an
    /// overlay, a screen dimmer), passed over to find the real one.
    pub skipped_overlay: Vec<String>,
}

/// One on-screen window as the window server lists it, front to back.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WindowInfo {
    pub owner: String,
    pub layer: i64,
    pub front: bool,
    /// x, y, width, height in points.
    pub rect: [f64; 4],
}

/// The mouse pointer is at times a window of its own, right over what it
/// points at. It covers nothing.
pub const POINTER_LAYER: i64 = 2147483630;

/// The window a click at (x, y) reaches first, from a front-to-back list
/// (Oxidive's own windows already left out). The Dock is passed over: once
/// shown its window spans the screen, though it takes clicks only on its
/// icons, and stopping there would hide a real cover under it. So is
/// another app's window that spans the whole display (an overlay), which
/// is named in skipped_overlay.
pub fn top_window_in(list: &[WindowInfo], x: f64, y: f64, screen: (f64, f64)) -> Option<TopWindow> {
    let mut skipped = Vec::new();
    for w in list {
        let [bx, by, bw, bh] = w.rect;
        if !(x >= bx && x < bx + bw && y >= by && y < by + bh) || w.owner == "Dock" || w.layer >= POINTER_LAYER {
            continue;
        }
        if !w.front && bx <= 0.5 && by <= 0.5 && bx + bw >= screen.0 - 0.5 && by + bh >= screen.1 - 0.5 {
            skipped.push(w.owner.clone());
            continue;
        }
        return Some(TopWindow { owner: w.owner.clone(), layer: w.layer, front: w.front, skipped_overlay: skipped });
    }
    None
}

/// The part of the front window that scrolls: what of it is visible, in
/// points, and whether it is a web page.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Area {
    pub rect: [f64; 4],
    pub web: bool,
}

/// Turns the scroll wheel at one place, from a thread of its own.
pub trait Wheel: Send {
    /// Scroll by `dy` points; positive goes down.
    fn by(&mut self, dy: i32);
}

/// Input the system has counted so far: key presses, mouse presses and
/// wheel turns. Oxidive's own wheel turns may be among them.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Inputs {
    pub keys: u64,
    pub clicks: u64,
    pub wheel: u64,
}

/// Whether a control can be seen where Accessibility says it is.
#[derive(Debug, Clone, PartialEq)]
pub enum View {
    /// In view, or nothing says otherwise.
    Seen,
    /// Now in view, at this place.
    Moved(Element),
    /// Out of view, and it could not be scrolled there.
    Hidden,
}

/// The selected rows, files or messages of the list in use.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Selected {
    /// The first few.
    pub names: Vec<String>,
    pub count: usize,
    pub place: String,
    /// The same only while the same things are selected, in any order.
    pub mark: u64,
}

/// One number for a selection; the order of its items does not matter.
pub fn mark(items: impl Iterator<Item = String>) -> u64 {
    use std::hash::{DefaultHasher, Hash, Hasher};
    items.fold(0u64, |sum, i| {
        let mut h = DefaultHasher::new();
        i.hash(&mut h);
        sum.wrapping_add(h.finish())
    })
}

/// The lines of text in a part of a picture, and where they are, in points.
pub type LineReader = Box<dyn FnOnce(&crate::vision::Frame, [f64; 4]) -> Vec<([f64; 4], String)> + Send>;

/// The longest text read as a page's answer to a press.
pub const LONG: usize = 300;

pub trait Desktop {
    /// The last look before input is sent. None for a desktop that is only a
    /// page of its own (no system input).
    fn guard(&mut self) -> Option<&mut crate::guard::Guard> {
        None
    }
    /// Who would get an input sent now.
    fn receiver(&mut self, _to: crate::guard::To) -> crate::guard::Receiver {
        Default::default()
    }
    /// The window the keys would go to, in points, by the window server: by
    /// name alone, two running copies of one app are mixed up.
    fn front_window(&mut self) -> Option<[f64; 4]> {
        None
    }
    /// Asked right before every input. An error means it was not sent.
    fn gate(&mut self, to: crate::guard::To) -> Result<()> {
        if self.guard().is_none() {
            return Ok(());
        }
        let began = std::time::Instant::now();
        let r = self.receiver(to);
        // The keys of a step stay in the window they were planned for: one
        // that comes to the front by itself gets none of them.
        if to == crate::guard::To::Keys
            && r.dialog.is_none()
            && let Some(p) = self.guard().and_then(|g| g.keys_for.clone())
            && !p.is(&r, || self.window_title().unwrap_or_default())
        {
            return self.guard().map_or(Ok(()), |g| g.elsewhere(r.app));
        }
        self.guard().map_or(Ok(()), |g| {
            let said = g.check(to, &r);
            if g.only.is_some() {
                // A test copy also measures what the look costs.
                eprintln!("gate {:.2} ms", began.elapsed().as_secs_f64() * 1000.0);
            }
            said
        })
    }
    /// The window that has the keyboard now.
    fn place(&mut self) -> Option<crate::guard::Place> {
        self.guard()?;
        let r = self.receiver(crate::guard::To::Keys);
        Some(crate::guard::Place { app: r.app, pid: r.pid, window: r.window, title: self.window_title().unwrap_or_default() })
    }
    /// Before each piece of a text: the same window, the same field, and the
    /// user has not pressed Stop.
    fn next_piece(&mut self) -> Result<()> {
        if self.guard().and_then(|g| g.stop.as_ref()).is_some_and(|s| s.load(std::sync::atomic::Ordering::Relaxed)) {
            anyhow::bail!("stopped");
        }
        self.gate(crate::guard::To::Keys)?;
        if self.field_left() { self.guard().map_or(Ok(()), |g| g.field()) } else { Ok(()) }
    }
    /// The field a long text began in no longer has the focus.
    fn field_left(&mut self) -> bool {
        false
    }
    /// A piece of a text has gone out.
    fn sent_text(&mut self, part: &str) {
        if let Some(g) = self.guard() {
            g.sent += part.chars().count();
        }
    }
    /// What is at a point, innermost first, then what it lies in.
    fn around(&mut self, x: f64, y: f64) -> Vec<Element> {
        let holds = |e: &Element| x >= e.x && y >= e.y && x <= e.x + e.w && y <= e.y + e.h;
        let first = self.element_at(x, y);
        first.into_iter().chain(self.elements().into_iter().filter(holds)).collect()
    }
    /// What has the keyboard focus, then what it lies in.
    fn around_focus(&mut self) -> Vec<Element> {
        self.focused().into_iter().collect()
    }
    /// Asked before anything is pressed at a point: the gate, and no "I'm not
    /// a robot" check is ever answered for the user.
    fn gate_press(&mut self, x: f64, y: f64) -> Result<()> {
        self.gate(crate::guard::To::Point(x, y))?;
        // The pointer took a moment to get here, and a card may have waited
        // for minutes: a window that came over the point gets no press.
        if let Some(aim) = self.guard().and_then(|g| g.press_for.clone()) {
            let r = self.receiver(crate::guard::To::Point(x, y));
            if !aim.holds(&r, || self.element_at(x, y)) {
                return self.guard().map_or(Ok(()), |g| g.covered(r.app));
            }
        }
        let at = self.around(x, y);
        self.no_robot_check(&at, false)
    }
    /// A press at a point is decided now, for what is there now.
    fn aim_press(&mut self, x: f64, y: f64, el: Option<Element>) {
        if self.guard().is_none() {
            return;
        }
        let r = self.receiver(crate::guard::To::Point(x, y));
        if let Some(g) = self.guard() {
            g.press_for = Some(crate::guard::Aim { app: r.app, pid: r.pid, window: r.window, el });
        }
    }
    /// The same before a key: space and Return press what has the focus, and
    /// a paste fills it.
    fn gate_key(&mut self, combo: &str) -> Result<()> {
        self.gate(crate::guard::To::Keys)?;
        let main = combo.rsplit('+').next().unwrap_or("").trim().to_lowercase();
        let presses = matches!(main.as_str(), "space" | "return" | "enter" | "");
        if !presses && main != "v" {
            return Ok(());
        }
        let at = self.around_focus();
        self.no_robot_check(&at, !presses)
    }
    /// The same before text goes to what has the focus.
    fn gate_text(&mut self) -> Result<()> {
        self.gate(crate::guard::To::Keys)?;
        let at = self.around_focus();
        self.no_robot_check(&at, true)
    }
    fn no_robot_check(&mut self, at: &[Element], text: bool) -> Result<()> {
        let screen = self.points();
        let field = |e: &Element| crate::safety::robot_answer(&e.role, &e.name);
        let bare = at.first().filter(|e| e.role == "AXCheckBox" && e.name.trim().is_empty()).cloned();
        let theirs = crate::safety::robot_check(at, screen) || (text && at.first().is_some_and(field)) || bare.is_some_and(|b| crate::safety::robot_words_beside(&b, &self.window_texts()));
        match self.guard() {
            Some(g) if theirs => g.robot(),
            None if theirs => Err(anyhow::anyhow!("not sent: only the user answers a check that a person is there")),
            _ => Ok(()),
        }
    }
    /// Asked before an app or a page is opened, or a window placed.
    fn gate_open(&mut self, what: &str) -> Result<()> {
        self.guard().map_or(Ok(()), |g| g.check_open(what))
    }
    /// The largest scrolling part of the front app's focused window.
    fn scroll_area(&mut self) -> Option<Area> {
        None
    }
    /// How far down that part is, 0 to 1, when its scroll bar says so.
    fn scroll_pos(&mut self) -> Option<f64> {
        None
    }
    /// Move its scroll bar there. False when it has none.
    fn set_scroll_pos(&mut self, _to: f64) -> bool {
        false
    }
    /// A wheel over that part. The pointer moves there only when it is
    /// elsewhere.
    fn wheel(&mut self, _area: &Area) -> Option<Box<dyn Wheel>> {
        None
    }
    fn inputs(&mut self) -> Inputs {
        Inputs::default()
    }
    /// The headings of the page or document in front, in order, through
    /// Accessibility, with how far each is under the top of the view.
    fn headings(&mut self, _name: &str) -> Vec<crate::nav::Part> {
        Vec::new()
    }
    /// Bring one of the headings just listed into view. Returns how far it
    /// is under the top of the view then.
    fn show_heading(&mut self, _i: usize) -> Option<f64> {
        None
    }
    /// What the browser's open find bar counts: the match it is at (0 when it
    /// is at none yet) and how many there are. None when it does not say.
    fn find_count(&mut self) -> Option<(u32, u32)> {
        None
    }
    /// Whether the app in front is showing slides full screen now. None when
    /// it cannot be told: then nothing may be typed.
    fn slideshow(&mut self) -> Option<bool> {
        None
    }
    /// Run JavaScript in the page this desktop drives, when it is a
    /// browser lane (tests and benches check results this way).
    fn page_eval(&mut self, _expr: &str) -> Option<serde_json::Value> {
        None
    }
    /// The browser and DevTools target of the page this desktop drives, when
    /// the Chrome link can reach it (a background window): the web_* tools
    /// then act on that page, whatever is in front.
    fn web_page(&self) -> Option<(String, String)> {
        None
    }
    fn grab(&mut self) -> Result<Frame>;
    /// Screen size in points, the unit clicks and Accessibility use.
    fn points(&self) -> (f64, f64);
    /// Named controls of the frontmost app, with their frames.
    fn elements(&mut self) -> Vec<Element>;
    fn element_at(&mut self, x: f64, y: f64) -> Option<Element>;
    /// The full text shown by the element at a point (a result, a field's
    /// content), never a password field's. None when there is none.
    fn text_at(&mut self, x: f64, y: f64) -> Option<String> {
        self.element_at(x, y).map(|e| e.name).filter(|t| !t.is_empty())
    }
    /// Named controls of the app that owns the point, which may not be the
    /// frontmost app (a sheet, a panel, Spotlight still closing). Defaults to
    /// the frontmost app.
    /// The front app's controls with its focused window's frame and whether
    /// the read ran out of time or budget (so a twin may be missing).
    fn snapshot(&mut self) -> (Vec<Element>, Option<Element>, bool) {
        (self.elements(), None, false)
    }
    /// Whether a click at (x, y) would reach `el` (Jarhead trick B): the
    /// element a hit test finds there is `el`, lies inside its frame or has
    /// its name, and belongs to the frontmost app. None when it cannot tell.
    fn hit_ok(&mut self, _x: f64, _y: f64, _el: &Element) -> Option<bool> {
        None
    }
    /// The home folder the files tool works in; None: no files here.
    fn files_root(&mut self) -> Option<std::path::PathBuf> {
        Some(crate::files::home())
    }
    /// A control that its list or page has scrolled out of view still has a
    /// place, where a click would hit something else: scroll it into view.
    fn bring_into_view(&mut self, _el: &Element) -> View {
        View::Seen
    }
    /// Select everything in the focused one-line field, and say whether it is
    /// selected. False when the field does not tell.
    fn select_field(&mut self) -> Result<bool> {
        Ok(false)
    }
    /// Texts read from the picture itself, for a page that Accessibility says
    /// nothing about. Empty: not read here.
    fn picture_texts(&mut self, _excluded: &[String]) -> Vec<String> {
        Vec::new()
    }
    /// The lines of text in a part of a picture of the screen, read on this
    /// Mac, and where they are, in points. Empty: not read here.
    fn picture_lines(&mut self, _picture: &crate::vision::Frame, _part: [f64; 4]) -> Vec<([f64; 4], String)> {
        Vec::new()
    }
    /// What reads such lines on another thread, while this one waits for the
    /// screen to answer an action. None: not read here.
    fn line_reader(&mut self) -> Option<LineReader> {
        None
    }
    /// Other apps' windows that lie over a part of the front window. None: one
    /// of them must not be read, so neither may the picture.
    fn lying_over(&mut self, _part: [f64; 4], _excluded: &[String]) -> Option<Vec<[f64; 4]>> {
        Some(Vec::new())
    }
    /// Reads the front window's texts from a thread of its own (`watch.rs`).
    /// `excluded` apps are not read. None: this desktop can't be watched.
    fn watcher(&mut self, _excluded: Vec<String>) -> Option<crate::watch::Reader> {
        None
    }
    fn elements_near(&mut self, _x: f64, _y: f64) -> Vec<Element> {
        self.elements()
    }
    /// Elements of the front window only, without the menu bar: quicker,
    /// for reading a grid of texts between key presses. Defaults to elements().
    fn window_elements(&mut self) -> Vec<Element> {
        self.elements()
    }
    /// Whether the page in view tells nothing of what is on it, where
    /// elements() has no page of its own to tell it by.
    fn page_unread(&mut self) -> bool {
        false
    }
    /// Whether a point lies on something the page draws and says nothing
    /// about, though it may tell what is elsewhere on it.
    fn drawn_at(&mut self, _x: f64, _y: f64) -> bool {
        false
    }
    /// Every short text and control the window shows, with its place, for
    /// reading what a payment page says. Defaults to elements().
    fn window_texts(&mut self) -> Vec<Element> {
        self.elements()
    }
    /// The same with texts of up to LONG characters: a page may take a whole
    /// paragraph to say no.
    fn answer_texts(&mut self) -> Vec<Element> {
        self.window_texts()
    }
    /// The app (process) that owns the element at a point: a privacy prompt
    /// belongs to a system helper, not to the app in front.
    fn owner_at(&mut self, _x: f64, _y: f64) -> Option<String> {
        None
    }
    /// The element that has keyboard focus.
    fn focused(&mut self) -> Option<Element>;
    /// The buttons Return may press while `focused` has the focus: the default
    /// button of its window or sheet and, on a web page, those of the form
    /// around a one-line field.
    fn return_buttons(&mut self) -> Vec<Element> {
        Vec::new()
    }
    /// The text in the focused field (never a password field).
    fn focused_value(&mut self) -> Option<String> {
        None
    }
    /// Name of the frontmost app.
    fn front_app(&mut self) -> Option<String>;
    /// Click at screen points.
    fn click(&mut self, x: i32, y: i32) -> Result<()>;
    /// A right click, or a double (or triple) click.
    fn click_with(&mut self, x: i32, y: i32, _right: bool, _count: u32) -> Result<()> {
        self.click(x, y)
    }
    /// A click with any button (left, right, middle), a count and held
    /// modifier keys (cmd, shift, option, ctrl).
    fn click_full(&mut self, x: i32, y: i32, button: &str, count: u32, mods: &[String]) -> Result<()> {
        let _ = mods;
        self.click_with(x, y, button == "right", count)
    }
    fn clipboard(&mut self) -> Option<String> {
        None
    }
    fn set_clipboard(&mut self, _text: &str) -> Result<()> {
        Ok(())
    }
    /// Save a screenshot of the screen, the front window or (what "clipboard"
    /// via `to`) to the Desktop or the clipboard; returns where it went.
    fn save_screenshot(&mut self, _what: &str, _to: &str) -> Result<String> {
        Ok("nowhere (no screen)".into())
    }
    /// Bring an app's front window forward and place it: front, left,
    /// right, full or center. Returns its new frame.
    fn place_window(&mut self, _app: &str, _place: &str) -> Result<String> {
        Ok(String::new())
    }
    /// Move the pointer over a point without clicking (menus that open on hover, tooltips).
    fn hover(&mut self, _x: i32, _y: i32) -> Result<()> {
        Ok(())
    }
    /// Scroll sideways by whole wheel steps; positive `dx` scrolls right.
    fn scroll_x(&mut self, _x: i32, _y: i32, _dx: i32) -> Result<()> {
        Ok(())
    }
    /// Whether the left button is down, by the system; `None`: not known.
    fn button_down(&mut self) -> Option<bool> {
        None
    }
    /// Press (down) or release (up) the left button at a point, for a free-form drag or drawing.
    fn mouse_button(&mut self, x: i32, y: i32, down: bool) -> Result<()> {
        if down { Ok(()) } else { self.click(x, y) }
    }
    /// Press at `from`, move to `to` in steps, release.
    fn drag(&mut self, _from: (i32, i32), to: (i32, i32)) -> Result<()> {
        self.click(to.0, to.1)
    }
    fn type_text(&mut self, text: &str) -> Result<()>;
    /// A key or chord such as `cmd+space`, `return`.
    fn key(&mut self, combo: &str) -> Result<()>;
    /// Hold a key or chord down for `ms` milliseconds (move in a game).
    fn key_hold(&mut self, combo: &str, _ms: u64) -> Result<()> {
        self.key(combo)
    }
    /// Press a key and leave it down, until `key_up` (a fast local loop that
    /// must not wait for the key). The default taps it.
    fn key_down(&mut self, key: &str) -> Result<()> {
        self.key(key)
    }
    fn key_up(&mut self, _key: &str) -> Result<()> {
        Ok(())
    }
    /// A picture of one region (points), for a fast local loop. The default
    /// grabs the whole screen and crops it.
    fn grab_region(&mut self, x: f64, y: f64, w: f64, h: f64) -> Result<Frame> {
        let f = self.grab()?;
        let s = f.w as f64 / self.points().0.max(1.0);
        let (x0, y0) = (((x * s).max(0.0) as usize).min(f.w), ((y * s).max(0.0) as usize).min(f.h));
        let (x1, y1) = ((((x + w) * s) as usize).min(f.w).max(x0), (((y + h) * s) as usize).min(f.h).max(y0));
        let (cw, ch) = (x1 - x0, y1 - y0);
        let mut data = Vec::with_capacity(cw * ch * 4);
        for row in y0..y1 {
            data.extend_from_slice(&f.data[(row * f.w + x0) * 4..(row * f.w + x1) * 4]);
        }
        Ok(Frame { w: cw, h: ch, data, bgra: f.bgra })
    }
    fn cursor(&mut self) -> Option<(i32, i32)>;
    /// Where the user's pointer is, in points from the top left.
    fn pointer(&mut self) -> Option<(f64, f64)> {
        self.cursor().map(|(x, y)| (x as f64, y as f64))
    }
    /// Scroll at a point by whole wheel steps; positive `dy` scrolls down.
    fn scroll(&mut self, x: i32, y: i32, dy: i32) -> Result<()>;
    /// Launch or bring forward an app by name.
    fn open_app(&mut self, name: &str) -> Result<()>;
    /// Open an http(s) address in the default browser.
    fn open_url(&mut self, url: &str) -> Result<()>;
    /// Background mode: act on the control at a point through Accessibility
    /// (press it, or select its row) without moving the pointer. False when
    /// the control offers no such action.
    /// Choose a menu item of the front app by its path, such as
    /// ["File", "New"], through Accessibility. The names it found at the
    /// level where the path broke, when it did.
    fn choose_menu(&mut self, _path: &[String]) -> Result<std::result::Result<(), Vec<String>>> {
        Ok(Err(Vec::new()))
    }
    /// Bring the front app's first window forward and give it the focus,
    /// through Accessibility. False when there is no window.
    fn raise_front_window(&mut self) -> bool {
        false
    }
    /// In a browser whose address bar has the focus: give the focus to the
    /// page (its web area), so a single-letter shortcut reaches the page.
    fn focus_page(&mut self) -> bool {
        false
    }
    /// Seconds since the user last pressed a key on a real keyboard.
    /// Oxidive's own keystrokes are synthetic and do not count. None when
    /// unknown.
    fn user_key_idle(&mut self) -> Option<f64> {
        None
    }
    /// Seconds since the mouse last moved (Oxidive's own moves count too:
    /// compare with when it last moved it).
    fn mouse_idle(&mut self) -> Option<f64> {
        None
    }
    /// The pointer here is Oxidive's alone (a browser window of its own):
    /// when it is not where it was expected, the user did not move it.
    fn own_pointer(&self) -> bool {
        false
    }
    /// Drag through a path of points with the button held (a freehand
    /// stroke). The default drags from the first point to the last.
    fn draw_path(&mut self, pts: &[(i32, i32)]) -> Result<()> {
        match (pts.first(), pts.last()) {
            (Some(&a), Some(&b)) => self.drag(a, b),
            _ => Ok(()),
        }
    }
    fn ax_press(&mut self, _x: f64, _y: f64) -> Result<bool> {
        Ok(false)
    }
    /// Whether something at the point can be scrolled, as far as
    /// Accessibility tells.
    fn scrolls_at(&mut self, _x: f64, _y: f64) -> bool {
        true
    }
    /// Every text of the dialog that lies over the middle of the window, in
    /// its order, the part that is scrolled away too. Empty: none is open.
    fn dialog_text(&mut self) -> Vec<String> {
        Vec::new()
    }
    /// The field or list at a point, with the text or the choice it holds
    /// now in `value`. None for a password, for anything else, and when
    /// another app's window is there.
    fn field_at(&mut self, _x: f64, _y: f64) -> Option<Element> {
        None
    }
    /// The items of the list at a point whose menu cannot be shown here (a
    /// page in the background). None: open it like anybody else.
    fn list_items(&mut self, _x: f64, _y: f64) -> Option<Vec<String>> {
        None
    }
    /// Choose the item with that place in `list_items`.
    fn choose_item(&mut self, _x: f64, _y: f64, _item: usize) -> Result<()> {
        Ok(())
    }
    /// Give the text field under this point the keyboard focus through
    /// Accessibility (a click that landed but left the focus elsewhere).
    fn focus_field(&mut self, _x: f64, _y: f64) -> Result<bool> {
        Ok(false)
    }
    /// Background mode: insert text at the focused field's caret through
    /// Accessibility. False when the field does not take it.
    fn ax_insert(&mut self, _text: &str) -> Result<bool> {
        Ok(false)
    }
    /// Set a slider (a video timeline, a volume) to a value through
    /// Accessibility. Returns the value it reads back, None if not possible.
    fn set_value(&mut self, _x: f64, _y: f64, _value: f64) -> Result<Option<f64>> {
        Ok(None)
    }
    /// Whether an app with this name is still running.
    fn app_running(&mut self, _app: &str) -> bool {
        true
    }
    /// Private mode: the frames (points) of one app's windows.
    fn app_windows(&mut self, _app: &str) -> Vec<[f64; 4]> {
        Vec::new()
    }
    /// Private mode: named controls of one app, whether or not it is in front.
    fn app_elements(&mut self, _app: &str) -> Vec<Element> {
        self.elements()
    }
    /// The frontmost app and its on-screen windows (ids and frames), read
    /// from the window server in about a millisecond. Two equal signatures
    /// mean no window, sheet or dialog opened, closed or moved in between.
    fn window_signature(&mut self) -> Option<String> {
        None
    }
    /// Title of the frontmost app's focused window.
    fn window_title(&mut self) -> Option<String> {
        None
    }
    /// The window on top at a point (Oxidive's own skipped): whose it is,
    /// its window-server layer, and whether it belongs to the front app.
    /// A click there reaches that window, whatever the last look showed.
    fn top_window_at(&mut self, _x: f64, _y: f64) -> Option<TopWindow> {
        None
    }
    /// The close button that macOS gives the window at a point, where that is
    /// a smaller window over another one of the front app: never the button of
    /// the app's main window.
    fn close_button(&mut self, _x: f64, _y: f64) -> Option<Element> {
        None
    }
    /// What is selected in the list the keyboard is on: the first few names,
    /// how many, and the folder or window they are in.
    fn selected(&mut self) -> Option<Selected> {
        None
    }
    /// The text of the field in use in an app's window, brought forward
    /// inside its app first (never a password field).
    fn field_text(&mut self, _app: &str, _window: &str) -> Option<String> {
        None
    }
    /// Put `with` in place of `len` UTF-16 units from `at` in that field.
    fn replace_text(&mut self, app: &str, _at: usize, _len: usize, _with: &str) -> Result<()> {
        anyhow::bail!("{app} does not take text this way")
    }
    /// Undo in a given app and window by the app's own Edit > Undo, so the
    /// command reaches that window whatever has keyboard focus. Falls back
    /// to Cmd+Z after bringing the app forward.
    fn undo_in(&mut self, app: &str, _window: &str) -> Result<()> {
        if !app.is_empty() && self.front_app().as_deref() != Some(app) {
            self.open_app(app)?;
            std::thread::sleep(std::time::Duration::from_millis(400));
        }
        self.key("cmd+z")
    }
    /// How many left mouse presses the system has seen; a rise means the
    /// user clicked, however briefly.
    fn mouse_presses(&mut self) -> u64 {
        0
    }
}

/// Wait until a field has taken in all of a text that was sent to it: a key
/// after it could otherwise overtake its end, and a look would miss it. True
/// once it holds that many letters more and the end of the text; false when
/// it stopped growing before, or at `stop`.
pub fn taken_in(before: usize, text: &str, mut value: impl FnMut() -> Option<String>, stop: impl Fn() -> bool) -> bool {
    let (whole, last) = (before + text.trim_end().chars().count(), text.trim_end().lines().last().unwrap_or(""));
    let last: String = last.chars().rev().take(20).collect::<Vec<_>>().into_iter().rev().collect();
    let (start, mut still, mut was) = (Instant::now(), Instant::now(), 0);
    loop {
        let Some(now) = value() else { return false };
        let n = now.chars().count();
        if n >= whole && now.contains(&last) {
            return true;
        }
        if n != was {
            (was, still) = (n, Instant::now());
        }
        if cut_short(&now) {
            // Its end will never show: give the rest the time it takes.
            let rest = Duration::from_micros(500 * whole.saturating_sub(n) as u64).clamp(QUIET, Duration::from_secs(10));
            let from = Instant::now();
            while !stop() && from.elapsed() < rest {
                std::thread::sleep(Duration::from_millis(15));
            }
            return false;
        }
        if stop() || still.elapsed() > QUIET || start.elapsed() > Duration::from_secs(10) {
            return false;
        }
        std::thread::sleep(Duration::from_millis(15));
    }
}
/// Chrome and what is built on it tell other programs the first 10,000 bytes
/// of what a field holds, and no more. What stands after them cannot be read.
pub fn cut_short(value: &str) -> bool {
    (9_997..=10_000).contains(&value.len())
}

/// A field that shows nothing new for so long has taken in what it will take.
const QUIET: Duration = Duration::from_millis(600);

/// Pieces of a text of about three words each, cut after a space.
pub fn pieces(text: &str) -> Vec<&str> {
    let (mut out, mut from, mut n) = (Vec::new(), 0, 0);
    for (i, c) in text.char_indices() {
        n += 1;
        if n >= 16 && c == ' ' {
            out.push(&text[from..=i]);
            (from, n) = (i + 1, 0);
        }
    }
    if from < text.len() {
        out.push(&text[from..]);
    }
    out
}

#[cfg(test)]
mod taken_in_tests {
    use super::*;

    #[test]
    fn a_slow_field_is_waited_for_to_the_last_letter() {
        let text = "The club meets on Sunday. ".repeat(40) + "Bring a pot.";
        let full = format!("Old. {text}");
        // Its letters come in bit by bit, a quarter of a second apart.
        let t = Instant::now();
        let grows = |n: usize| full.chars().take(5 + n * 300).collect::<String>();
        let reads = std::cell::Cell::new(0);
        assert!(taken_in(5, &text, || { reads.set(reads.get() + 1); Some(grows((t.elapsed().as_millis() / 250) as usize)) }, || false));
        assert!(t.elapsed() >= Duration::from_millis(900) && reads.get() > 3, "{:?}", t.elapsed());
    }

    #[test]
    fn a_field_that_takes_no_more_and_stop_end_the_wait() {
        let t = Instant::now();
        assert!(!taken_in(0, "a longer text", || Some("a lon".into()), || false));
        assert!(t.elapsed() < Duration::from_millis(1500));
        let t = Instant::now();
        assert!(!taken_in(0, "a longer text", || Some("a lon".into()), || true));
        assert!(!taken_in(0, "a longer text", || None, || false));
        assert!(t.elapsed() < Duration::from_millis(300));
    }
}
