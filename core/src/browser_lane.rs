//! Background browser lane: a window of its own in the user's Chrome, that
//! the engine drives entirely through the DevTools
//! Protocol. Pictures come from `Page.captureScreenshot`, clicks and keys
//! from `Input.*`, controls from the page's DOM. Nothing touches the real
//! mouse, keyboard or the windows in front, so the user keeps working while
//! a web task runs. The app shows the page in a floating panel
//! (`Page.startScreencast`) and can hand control to the user (Take over).
use std::time::Duration;

use anyhow::{Context, Result, anyhow};
use serde_json::{Value, json};

use crate::chrome::Cdp;
use crate::desktop::Desktop;
use crate::target::Element;
use crate::vision::Frame;

/// Reads as a browser to the engine (`is_browser`), but is not the user's
/// Chrome, so the Chrome link never reaches for the user's profile.
pub const APP_NAME: &str = "Oxidive Web (Chromium)";
const T: Duration = Duration::from_secs(10);

/// How commands reach the page.
enum Link {
    /// A DevTools connection of our own: a Chrome Oxidive started, or the
    /// user's Chrome through the Chrome link, on a page in its own window.
    Ws { cdp: Cdp, session: String },
}

pub struct BrowserDesktop {
    link: Link,
    target: String,
    w: f64,
    h: f64,
    cursor: (i32, i32),
    link_app: Option<String>,
    /// The address of the browser, for a second connection to the page.
    endpoint: Option<String>,
    guard: crate::guard::Guard,
}

/// The picture in the answer to `Page.captureScreenshot`.
fn picture(r: &Value) -> Result<Frame> {
    use base64::Engine;
    let bytes = base64::engine::general_purpose::STANDARD.decode(r["data"].as_str().context("no screenshot")?)?;
    let img = image::load_from_memory(&bytes)?.to_rgba8();
    Ok(Frame { w: img.width() as usize, h: img.height() as usize, data: img.into_raw(), bgra: false })
}

/// What lies at a point or has the focus, innermost first, with the frames of
/// other sites (known by their title only).
const AROUND_JS: &str = r#"(() => {
  const roles = {a:'AXLink',button:'AXButton',textarea:'AXTextArea',label:'AXStaticText',h1:'AXHeading',h2:'AXHeading',h3:'AXHeading',html:'AXWebArea',body:'AXWebArea'};
  const aria = {button:'AXButton',link:'AXLink',checkbox:'AXCheckBox',textbox:'AXTextField'};
  const out = [];
  for (const el of FROM) {
    if (!el) continue;
    const r = el.getBoundingClientRect(), tag = el.tagName.toLowerCase(), type = (el.getAttribute('type') || '').toLowerCase();
    const role = aria[el.getAttribute('role')] || (tag === 'input' ? (type === 'checkbox' ? 'AXCheckBox' : ['submit','button'].includes(type) ? 'AXButton' : 'AXTextField') : roles[tag] || 'AXGroup');
    const l = el.labels && el.labels[0];
    const own = tag === 'iframe' ? el.title || el.name : el.getAttribute('aria-label') || (l && l.innerText) || el.getAttribute('placeholder') || (role === 'AXGroup' || role === 'AXWebArea' ? '' : el.innerText) || (el.childElementCount ? '' : el.innerText) || '';
    out.push([role, String(own).replace(/\s+/g, ' ').trim().slice(0, 120), '', r.left, r.top, r.width, r.height]);
  }
  return out;
})()"#;

const ELEMENTS_JS: &str = r#"(() => {
  const sel = 'a,button,input,textarea,select,summary,label,[role=button],[role=link],[role=tab],[role=checkbox],[role=menuitem],[role=option],[role=textbox],[role=combobox],[aria-haspopup=listbox],[contenteditable=true],[onclick],h1,h2,h3';
  // A tool button that is only a picture with a tooltip. These come last and
  // are few, so a calendar of coloured days cannot crowd out the real buttons.
  const tip = (el) => { const r = el.getBoundingClientRect(); return el.title && r.width <= 80 && r.height <= 80 && ['DIV', 'SPAN', 'LI', 'TD', 'I', 'svg'].includes(el.tagName) && !(el.innerText || '').trim() && !el.closest('a,button,[role=button],label') && !el.querySelector(sel); };
  const lab = (el) => { const l = el.labels && el.labels[0]; if (!l) return ''; const c = l.cloneNode(true); c.querySelectorAll('input,select,textarea,button').forEach(x => x.remove()); return c.innerText || c.textContent || ''; };
  const out = [];
  const own = [...document.querySelectorAll(sel)];
  let tips = 0;
  for (const el of [...own, ...[...document.querySelectorAll('[title]')].filter(el => !el.matches(sel))]) {
    if (out.length >= 300 || tips >= 60) break;
    const drawn = !el.matches(sel);
    if (drawn && !tip(el)) continue;
    const r = el.getBoundingClientRect();
    if (r.width < 2 || r.height < 2 || r.bottom < 0 || r.right < 0 || r.top > innerHeight || r.left > innerWidth) continue;
    const s = getComputedStyle(el);
    if (s.visibility === 'hidden' || s.display === 'none') continue;
    const tag = el.tagName.toLowerCase();
    const type = (el.getAttribute('type') || '').toLowerCase();
    const aria = {button:'AXButton',link:'AXLink',tab:'AXTab',checkbox:'AXCheckBox',menuitem:'AXMenuItem',option:'AXMenuItem',textbox:'AXTextField'};
    const pops = el.getAttribute('role') === 'combobox' || el.getAttribute('aria-haspopup') === 'listbox', types = tag === 'input' || tag === 'textarea' || el.isContentEditable;
    let role = pops ? (types ? 'AXComboBox' : 'AXPopUpButton') : aria[el.getAttribute('role')] || ({a:'AXLink',button:'AXButton',select:'AXPopUpButton',textarea:'AXTextArea',summary:'AXDisclosureTriangle',label:'AXStaticText',h1:'AXHeading',h2:'AXHeading',h3:'AXHeading'})[tag]
      || (tag === 'input' ? (type === 'checkbox' ? 'AXCheckBox' : type === 'radio' ? 'AXRadioButton' : ['submit','button','reset'].includes(type) ? 'AXButton' : type === 'search' ? 'AXSearchField' : 'AXTextField') : el.isContentEditable ? 'AXTextArea' : 'AXGroup');
    let name = el.getAttribute('aria-label') || lab(el) || el.getAttribute('placeholder') || (tag === 'select' ? '' : el.innerText || el.value) || el.getAttribute('name') || el.title || '';
    name = String(name).replace(/\s+/g, ' ').trim().slice(0, 80);
    if (type === 'password') role = 'AXSecureTextField';
    if (drawn) { role = 'AXButton'; tips++; }
    let value = '';
    if (tag === 'select') value = el.options[el.selectedIndex] ? el.options[el.selectedIndex].text : '';
    else if (pops && !types) value = String(el.innerText).replace(/\s+/g, ' ').trim().slice(0, 80);
    else if (type === 'checkbox' || type === 'radio') value = el.checked ? 'on' : 'off';
    else if ((tag === 'input' || tag === 'textarea') && type !== 'password') value = String(el.value).slice(0, 80);
    out.push([role, name, value, r.left, r.top, r.width, r.height]);
  }
  return out;
})()"#;

/// The page's plain texts with their places (elements() lists controls and
/// headings only): each run of text once, also the ones scrolled out of
/// view, since a checkout's total may stand above or below its button.
/// Struck-through text (an old price) is left out.
const TEXTS_JS: &str = r#"(() => {
  const out = [], w = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT), range = document.createRange();
  for (let n = w.nextNode(); n && out.length < 1500; n = w.nextNode()) {
    const t = n.textContent.replace(/\s+/g, ' ').trim();
    const p = n.parentElement;
    if (!t || t.length > 80 || !p || p.closest('script,style,noscript,option,s,del,strike')) continue;
    const s = getComputedStyle(p);
    if (s.visibility === 'hidden' || s.display === 'none' || s.textDecorationLine.includes('line-through')) continue;
    range.selectNodeContents(n);
    const r = range.getBoundingClientRect();
    if (r.width < 2 || r.height < 2) continue;
    out.push(['AXStaticText', t, '', r.left, r.top, r.width, r.height]);
  }
  return out;
})()"#;

/// The texts of the dialog at a point, the ones scrolled away too.
const DIALOG_JS: &str = r#"(() => {
  const d = document.elementFromPoint(AT)?.closest('dialog,[role=dialog],[role=alertdialog],[aria-modal=true]'), out = [];
  if (!d) return out;
  const w = document.createTreeWalker(d, NodeFilter.SHOW_TEXT);
  for (let n = w.nextNode(); n && out.length < 1500; n = w.nextNode()) {
    const t = n.textContent.replace(/\s+/g, ' ').trim(), p = n.parentElement;
    if (t && p && !p.closest('script,style,noscript,option,[aria-hidden=true]') && p.checkVisibility({visibilityProperty: true})) out.push(t);
  }
  return out;
})()"#;

/// Whether the innermost thing at a point is a picture, or a page within the
/// page, that no named control holds: what it shows is in no list above. A
/// small picture is an icon, known by what stands around it.
const DRAWN_JS: &str = r#"(() => {
  const el = document.elementFromPoint(AT);
  if (!el) return false;
  const tag = el.tagName.toLowerCase(), r = el.getBoundingClientRect();
  if (!['canvas','iframe','embed','object','video','img'].includes(tag) || tag === 'img' && (el.alt.trim() || r.width <= 64 && r.height <= 64)) return false;
  const c = tag !== 'iframe' && el.closest('a,button,label,summary,[role=button],[role=link],[role=tab],[role=menuitem],[role=option]');
  return !(c && (c.getAttribute('aria-label') || c.innerText || c.title || '').trim());
})()"#;

/// A control that its list, menu or page has scrolled away still has a place,
/// where a click would hit something else (and close the menu): scrolled to
/// where it can be hit. "seen", "hidden", or its new place.
const INTO_VIEW_JS: &str = r#"(() => {
  const [X, Y, W, H] = AT;
  const near = (r) => Math.abs(r.left - X) < 1.5 && Math.abs(r.top - Y) < 1.5 && Math.abs(r.width - W) < 1.5 && Math.abs(r.height - H) < 1.5;
  const all = [...document.querySelectorAll('*')].filter(e => near(e.getBoundingClientRect()));
  if (!all.length) return 'seen';
  const el = all[0];
  const mid = () => { const r = el.getBoundingClientRect(); return [r.left + r.width / 2, r.top + r.height / 2]; };
  const hit = () => { const h = document.elementFromPoint(...mid()); return !!h && (el.contains(h) || h.contains(el) && all.includes(h)); };
  if (hit()) return 'seen';
  const [x, y] = mid();
  let away = x < 0 || y < 0 || x > innerWidth || y > innerHeight;
  for (let p = el.parentElement; p && p !== document.body && p !== document.documentElement && !away; p = p.parentElement) {
    if (getComputedStyle(p).overflow === 'visible') continue;
    const r = p.getBoundingClientRect();
    away = x < r.left || x > r.right || y < r.top || y > r.bottom;
  }
  if (!away) return 'seen';
  el.scrollIntoView({block: 'center', inline: 'nearest', behavior: 'instant'});
  if (!hit()) return 'hidden';
  const r = el.getBoundingClientRect();
  return [r.left, r.top, r.width, r.height];
})()"#;

/// Run in every page of the background window, before the page's own
/// scripts: a link, form or window.open that would open a new tab or window
/// opens in this one, so Chrome never comes to the front.
const SAME_TAB_JS: &str = r#"(() => {
  if (window.__oxidiveSameTab) return;
  window.__oxidiveSameTab = true;
  const fix = (e) => { const t = e.target && e.target.closest && e.target.closest('a[target],area[target],form[target]'); if (!t) return;
    if (t.target && t.target !== '_self') t.target = '_self';
    if (t.href && (e.metaKey || e.ctrlKey || e.shiftKey || e.button === 1)) { e.preventDefault(); location.href = t.href; } };
  for (const ev of ['click', 'auxclick', 'submit']) document.addEventListener(ev, fix, true);
  const open = window.open;
  window.open = function (url) { if (url) { location.href = url; return window; } return open.apply(this, arguments); };
})()"#;

impl BrowserDesktop {
    fn ws_endpoint(endpoint: &str) -> Result<String> {
        Ok(if endpoint.starts_with("http") {
            let v: Value = ureq::get(&format!("{}/json/version", endpoint.trim_end_matches('/'))).call()?.body_mut().read_json()?;
            v["webSocketDebuggerUrl"].as_str().context("no webSocketDebuggerUrl")?.to_string()
        } else {
            endpoint.to_string()
        })
    }

    /// Attach to the first page of a Chrome Oxidive started itself
    /// (`endpoint` is its ws:// or http://host:port address).
    pub fn attach(endpoint: &str, w: u32, h: u32) -> Result<Self> {
        let mut cdp = Cdp::connect(&Self::ws_endpoint(endpoint)?)?;
        let r = cdp.send("Target.getTargets", json!({}), None, T)?;
        let target = r["targetInfos"]
            .as_array()
            .and_then(|a| a.iter().find(|t| t["type"] == "page"))
            .and_then(|t| t["targetId"].as_str())
            .context("no page in the background browser")?
            .to_string();
        let session = cdp.session(&target)?;
        let mut me = Self::ready(Link::Ws { cdp, session }, target, w, h)?;
        me.endpoint = Some(endpoint.to_string());
        Ok(me)
    }

    /// A new window of its own, behind the user's work, in a Chrome that is
    /// already open (the user's, through the Chrome link): their cookies and
    /// sign-ins, none of their tabs.
    pub fn space(endpoint: &str, w: u32, h: u32) -> Result<Self> {
        let mut cdp = Cdp::connect(&Self::ws_endpoint(endpoint)?)?;
        let r = cdp.send("Target.createTarget", json!({"url": "about:blank", "newWindow": true, "background": true, "width": w, "height": h}), None, T)?;
        let target = r["targetId"].as_str().context("no new window")?.to_string();
        let session = cdp.session(&target)?;
        let mut me = Self::ready(Link::Ws { cdp, session }, target, w, h)?;
        me.endpoint = Some(endpoint.to_string());
        Ok(me)
    }

    /// Like `space`, in the user's Chrome through the Chrome link (the
    /// shared link holder, so Chrome asks Allow once, not every task).
    pub fn space_via_link(app: &str, w: u32, h: u32) -> Result<Self> {
        let ep = crate::chrome::endpoint_for(app)?;
        let mut cdp = crate::chrome::open_link(&ep)?;
        let r = cdp.send("Target.createTarget", json!({"url": "about:blank", "newWindow": true, "background": true, "width": w, "height": h}), None, T)?;
        let target = r["targetId"].as_str().context("no new window")?.to_string();
        let session = cdp.session(&target)?;
        let mut me = Self::ready(Link::Ws { cdp, session }, target, w, h)?;
        me.link_app = Some(app.to_string());
        Ok(me)
    }

    /// The background window for a task, when it should get one: the
    /// setting is on, the Chrome link is on, and the task is a web task.
    /// Any failure here leaves the task on the normal path.
    pub fn for_task(cfg: &crate::protocol::TaskConfig) -> Option<Self> {
        if !cfg.bg_web || !cfg.web_link || cfg.game || !is_web_task(&cfg.task) {
            return None;
        }
        let app = "Google Chrome";
        let ep = crate::chrome::endpoint_for(app).ok()?;
        // Only on a link Chrome already allowed: a new one makes Chrome ask
        // (and come to the front), which a task behind the user's work would
        // wait on unseen. The first web task runs in front and makes the link.
        #[cfg(unix)]
        if std::env::var("OXIDIVE_LINK").as_deref() != Ok("direct") && !crate::chrome_hold::linked(&crate::chrome_hold::socket_path(), &ep) {
            // Start the link now (no wait), so Chrome asks while this task
            // runs in front and the next web task can go behind.
            let _ = crate::chrome::open_link(&ep);
            return None;
        }
        let mut d = Self::space_via_link(app, 1280, 800).ok()?;
        if let Some(url) = first_url(&cfg.task) {
            let _ = d.open_url(&url);
        }
        Some(d)
    }

    /// Run a script that returns [role, name, value, x, y, w, h] rows.
    fn read_rows(&mut self, js: &str) -> Vec<Element> {
        let Ok(v) = self.eval(js) else { return Vec::new() };
        v.as_array()
            .map(|a| {
                a.iter()
                    .map(|e| Element {
                        role: e[0].as_str().unwrap_or("").into(),
                        name: e[1].as_str().unwrap_or("").into(),
                        value: e[2].as_str().unwrap_or("").into(),
                        x: e[3].as_f64().unwrap_or(0.0),
                        y: e[4].as_f64().unwrap_or(0.0),
                        w: e[5].as_f64().unwrap_or(0.0),
                        h: e[6].as_f64().unwrap_or(0.0),
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    fn ready(link: Link, target: String, w: u32, h: u32) -> Result<Self> {
        let mut me = Self { link, target, w: w as f64, h: h as f64, cursor: (0, 0), link_app: None, endpoint: None, guard: Default::default() };
        me.call("Page.enable", json!({}))?;
        me.at_scale()?;
        // A window behind others (or a headless page) still acts focused, so
        // pages that pause when they lose focus keep running.
        let _ = me.call("Emulation.setFocusEmulationEnabled", json!({"enabled": true}));
        // Links and scripts that open a new tab or window would bring Chrome
        // to the front: in this window they open in place instead.
        me.call("Page.addScriptToEvaluateOnNewDocument", json!({"source": SAME_TAB_JS}))?;
        let _ = me.eval(SAME_TAB_JS);
        Ok(me)
    }

    pub fn target(&self) -> &str {
        &self.target
    }

    fn call(&mut self, method: &str, params: Value) -> Result<Value> {
        self.call_wait(method, params, T)
    }

    fn call_wait(&mut self, method: &str, params: Value, wait: Duration) -> Result<Value> {
        let Link::Ws { cdp, session } = &mut self.link;
        let s = session.clone();
        cdp.send(method, params, Some(&s), wait)
    }

    pub fn eval(&mut self, expr: &str) -> Result<Value> {
        let r = self.call("Runtime.evaluate", json!({"expression": expr, "returnByValue": true, "awaitPromise": true}))?;
        if let Some(e) = r.get("exceptionDetails") {
            return Err(anyhow!("page error: {e}"));
        }
        Ok(r["result"]["value"].clone())
    }

    /// Said again before the mouse acts: on a screen that draws two points for
    /// one, Chrome forgets it for the mouse when a picture is taken while the
    /// page changes, and a press then lands at twice its place.
    fn at_scale(&mut self) -> Result<()> {
        self.call("Emulation.setDeviceMetricsOverride", json!({"width": self.w as u32, "height": self.h as u32, "deviceScaleFactor": 1, "mobile": false}))?;
        Ok(())
    }

    fn mouse(&mut self, ty: &str, x: i32, y: i32, button: &str, count: u32, mods: u32) -> Result<()> {
        self.call("Input.dispatchMouseEvent", json!({"type": ty, "x": x, "y": y, "button": button, "clickCount": count, "modifiers": mods}))?;
        Ok(())
    }

    /// Down, up, or both.
    fn key_event(&mut self, key: &str, mods: u32, (press, release): (bool, bool)) -> Result<()> {
        let named: Option<(&str, i32, &str)> = match key.to_lowercase().as_str() {
            "return" | "enter" => Some(("Enter", 13, "\r")),
            "tab" => Some(("Tab", 9, "")),
            "escape" | "esc" => Some(("Escape", 27, "")),
            "delete" | "backspace" => Some(("Backspace", 8, "")),
            "space" => Some((" ", 32, " ")),
            "left" => Some(("ArrowLeft", 37, "")),
            "up" => Some(("ArrowUp", 38, "")),
            "right" => Some(("ArrowRight", 39, "")),
            "down" => Some(("ArrowDown", 40, "")),
            "pagedown" => Some(("PageDown", 34, "")),
            "pageup" => Some(("PageUp", 33, "")),
            "home" => Some(("Home", 36, "")),
            "end" => Some(("End", 35, "")),
            _ => None,
        };
        let (k, code, vk, text): (String, String, i32, String) = match named {
            Some((k, vk, t)) => (k.into(), if k == " " { "Space".into() } else { k.into() }, vk, t.into()),
            None => {
                let c = key.chars().next().unwrap_or(' ').to_ascii_uppercase();
                let code = if c.is_ascii_alphabetic() { format!("Key{c}") } else if c.is_ascii_digit() { format!("Digit{c}") } else { String::new() };
                (key.into(), code, c as i32, if mods & 6 == 0 { key.into() } else { String::new() })
            }
        };
        let mut down = json!({"type": if text.is_empty() { "rawKeyDown" } else { "keyDown" }, "key": k, "code": code, "windowsVirtualKeyCode": vk, "modifiers": mods});
        if !text.is_empty() {
            down["text"] = json!(text);
        }
        if press {
            self.call("Input.dispatchKeyEvent", down)?;
        }
        if release {
            self.call("Input.dispatchKeyEvent", json!({"type": "keyUp", "key": k, "code": code, "windowsVirtualKeyCode": vk, "modifiers": mods}))?;
        }
        Ok(())
    }
}

/// CDP modifier bits: Alt=1, Ctrl=2, Meta=4, Shift=8.
fn mods_of(parts: &[&str]) -> u32 {
    parts.iter().fold(0, |m, p| m | match p.to_lowercase().as_str() {
        "alt" | "option" | "opt" => 1,
        "ctrl" | "control" => 2,
        "cmd" | "command" | "meta" => 4,
        "shift" => 8,
        _ => 0,
    })
}

impl Drop for BrowserDesktop {
    /// The window goes with the task.
    fn drop(&mut self) {
        if std::env::var("OXIDIVE_BG_KEEP").is_ok() {
            return;
        }
        let Link::Ws { cdp, .. } = &mut self.link;
        let _ = cdp.send("Target.closeTarget", json!({"targetId": self.target}), None, Duration::from_secs(2));
    }
}

impl Desktop for BrowserDesktop {
    fn guard(&mut self) -> Option<&mut crate::guard::Guard> {
        Some(&mut self.guard)
    }
    fn around(&mut self, x: f64, y: f64) -> Vec<Element> {
        self.read_rows(&AROUND_JS.replace("FROM", &format!("document.elementsFromPoint({x}, {y})")))
    }
    fn around_focus(&mut self) -> Vec<Element> {
        self.read_rows(&AROUND_JS.replace("FROM", "[document.activeElement]"))
    }
    fn web_page(&self) -> Option<(String, String)> {
        Some((self.link_app.clone()?, self.target.clone()))
    }
    fn page_eval(&mut self, expr: &str) -> Option<Value> {
        self.eval(expr).ok()
    }

    fn grab(&mut self) -> Result<Frame> {
        // A capture asked for while a form submit swaps the document can go
        // unanswered: ask again rather than wait the full 10 s.
        let p = json!({"format": "jpeg", "quality": 85, "optimizeForSpeed": true});
        let r = match self.call_wait("Page.captureScreenshot", p.clone(), Duration::from_secs(2)) {
            Ok(r) => r,
            Err(_) => {
                std::thread::sleep(Duration::from_millis(200));
                self.call("Page.captureScreenshot", p)?
            }
        };
        picture(&r)
    }

    fn eyes(&mut self, _excluded: Vec<String>) -> Option<crate::flash::Eyes> {
        let mut cdp = match (&self.link_app, &self.endpoint) {
            (Some(app), _) => crate::chrome::open_link(&crate::chrome::endpoint_for(app).ok()?).ok()?,
            (None, Some(e)) => Cdp::connect(&Self::ws_endpoint(e).ok()?).ok()?,
            _ => return None,
        };
        let session = cdp.session(&self.target).ok()?;
        Some(Box::new(move || {
            let p = json!({"format": "jpeg", "quality": 60, "optimizeForSpeed": true});
            picture(&cdp.send("Page.captureScreenshot", p, Some(&session), Duration::from_secs(1)).ok()?).ok()
        }))
    }

    fn points(&self) -> (f64, f64) {
        (self.w, self.h)
    }

    fn elements(&mut self) -> Vec<Element> {
        self.read_rows(ELEMENTS_JS)
    }

    #[cfg(target_os = "macos")]
    fn picture_lines(&mut self, picture: &Frame, part: [f64; 4]) -> Vec<([f64; 4], String)> {
        crate::macos::read::reader(self.w)(picture, part)
    }

    #[cfg(target_os = "macos")]
    fn line_reader(&mut self) -> Option<crate::desktop::LineReader> {
        Some(crate::macos::read::reader(self.w))
    }

    fn page_unread(&mut self) -> bool {
        let (w, h) = (self.w, self.h);
        let told = |e: &Element| {
            let (x, y) = e.center();
            !(e.name.trim().is_empty() && e.value.trim().is_empty()) && x > 0.0 && x < w && y > 0.0 && y < h
        };
        !self.elements().iter().any(told) && !self.read_rows(TEXTS_JS).iter().any(told)
    }

    fn drawn_at(&mut self, x: f64, y: f64) -> bool {
        self.eval(&DRAWN_JS.replace("AT", &format!("{x}, {y}"))).is_ok_and(|v| v.as_bool() == Some(true))
    }

    fn window_texts(&mut self) -> Vec<Element> {
        let mut all = self.read_rows(TEXTS_JS);
        all.extend(self.read_rows(ELEMENTS_JS));
        all
    }

    fn answer_texts(&mut self) -> Vec<Element> {
        let mut all = self.read_rows(&TEXTS_JS.replace("t.length > 80", &format!("t.length > {}", crate::desktop::LONG)));
        all.extend(self.read_rows(ELEMENTS_JS));
        all
    }

    fn element_at(&mut self, x: f64, y: f64) -> Option<Element> {
        self.elements()
            .into_iter()
            .filter(|e| x >= e.x && x <= e.x + e.w && y >= e.y && y <= e.y + e.h)
            .min_by(|a, b| (a.w * a.h).total_cmp(&(b.w * b.h)))
    }

    fn dialog_text(&mut self) -> Vec<String> {
        let js = DIALOG_JS.replace("AT", &format!("{}, {}", self.w / 2.0, self.h / 2.0));
        self.eval(&js).ok().and_then(|v| Some(v.as_array()?.iter().filter_map(|t| t.as_str().map(String::from)).collect())).unwrap_or_default()
    }

    fn field_at(&mut self, x: f64, y: f64) -> Option<Element> {
        self.element_at(x, y).filter(|e| matches!(e.role.as_str(), "AXPopUpButton" | "AXTextField" | "AXTextArea" | "AXComboBox" | "AXSearchField"))
    }

    fn list_items(&mut self, x: f64, y: f64) -> Option<Vec<String>> {
        let v = self.eval(&format!("(() => {{ const s = document.elementsFromPoint({x}, {y}).map(e => e.closest('select')).find(Boolean); return s && !s.multiple && !s.disabled ? [...s.options].filter(o => !o.disabled).map(o => o.text.replace(/\\s+/g, ' ').trim()) : null; }})()")).ok()?;
        Some(v.as_array()?.iter().filter_map(|t| t.as_str().map(String::from)).collect())
    }

    fn choose_item(&mut self, x: f64, y: f64, item: usize) -> Result<()> {
        self.gate_press(x, y)?;
        self.eval(&format!("(() => {{ const s = document.elementsFromPoint({x}, {y}).map(e => e.closest('select')).find(Boolean), o = s && [...s.options].filter(o => !o.disabled)[{item}]; if (!o) return false; s.focus(); s.selectedIndex = o.index; for (const k of ['input', 'change']) s.dispatchEvent(new Event(k, {{bubbles: true}})); return true; }})()"))?;
        Ok(())
    }

    fn bring_into_view(&mut self, el: &Element) -> crate::desktop::View {
        use crate::desktop::View;
        let js = INTO_VIEW_JS.replace("AT", &format!("[{}, {}, {}, {}]", el.x, el.y, el.w, el.h));
        match self.eval(&js) {
            Ok(Value::Array(a)) if a.len() == 4 => {
                let n = |i: usize| a[i].as_f64().unwrap_or(0.0);
                View::Moved(Element { x: n(0), y: n(1), w: n(2), h: n(3), ..el.clone() })
            }
            Ok(Value::String(s)) if s == "hidden" => View::Hidden,
            _ => View::Seen,
        }
    }

    // A drawing or a plain box takes keys too (a game does): it is no field.
    fn focused(&mut self) -> Option<Element> {
        let v = self.eval("(() => { const e = document.activeElement; if (!e || e === document.body) return null; const r = e.getBoundingClientRect(); return [e.type === 'password' ? 'AXSecureTextField' : e.tagName === 'TEXTAREA' ? 'AXTextArea' : (e.tagName === 'BUTTON' || e.getAttribute('role') === 'button' || ['submit', 'button', 'image', 'reset'].includes(e.type)) ? 'AXButton' : e.tagName === 'A' ? 'AXLink' : e.tagName === 'CANVAS' ? 'AXCanvas' : ['DIV', 'SECTION', 'MAIN', 'svg'].includes(e.tagName) && !e.isContentEditable && !['textbox', 'searchbox', 'combobox', 'spinbutton'].includes(e.getAttribute('role')) ? 'AXGroup' : e.getAttribute('role') === 'combobox' && 'value' in e ? 'AXComboBox' : 'AXTextField', e.getAttribute('aria-label') || (['BUTTON', 'A'].includes(e.tagName) || e.getAttribute('role') === 'button' ? e.innerText : ['submit', 'button', 'reset'].includes(e.type) ? e.value : '') || e.name || '', r.left, r.top, r.width, r.height]; })()").ok()?;
        let a = v.as_array()?;
        Some(Element { role: a[0].as_str()?.into(), name: a[1].as_str()?.into(), x: a[2].as_f64()?, y: a[3].as_f64()?, w: a[4].as_f64()?, h: a[5].as_f64()?, ..Default::default() })
    }

    fn return_buttons(&mut self) -> Vec<Element> {
        let js = "(() => { const f = document.activeElement && document.activeElement.form; const b = f && [...f.elements].find(x => x.type === 'submit' || x.type === 'image'); if (!b) return null; const r = b.getBoundingClientRect(); return [b.getAttribute('aria-label') || b.innerText || b.value || b.alt || 'Submit', r.left, r.top, r.width, r.height]; })()";
        let read = |a: &Vec<Value>| Some(Element { role: "AXButton".into(), name: a.first()?.as_str()?.trim().into(), x: a.get(1)?.as_f64()?, y: a.get(2)?.as_f64()?, w: a.get(3)?.as_f64()?, h: a.get(4)?.as_f64()?, ..Default::default() });
        self.eval(js).ok().and_then(|v| v.as_array().and_then(read)).into_iter().collect()
    }

    fn focused_value(&mut self) -> Option<String> {
        self.eval("(() => { const e = document.activeElement; return e && 'value' in e && e.type !== 'password' ? String(e.value) : null; })()").ok()?.as_str().map(String::from)
    }

    fn front_app(&mut self) -> Option<String> {
        Some(APP_NAME.into())
    }

    fn click(&mut self, x: i32, y: i32) -> Result<()> {
        self.click_full(x, y, "left", 1, &[])
    }

    fn click_with(&mut self, x: i32, y: i32, right: bool, count: u32) -> Result<()> {
        self.click_full(x, y, if right { "right" } else { "left" }, count.max(1), &[])
    }

    fn click_full(&mut self, x: i32, y: i32, button: &str, count: u32, mods: &[String]) -> Result<()> {
        self.gate_press(x as f64, y as f64)?;
        self.at_scale()?;
        let m = mods_of(&mods.iter().map(String::as_str).collect::<Vec<_>>());
        // A <select> would open a native popup that a background page never
        // draws (and Return would then pick the highlighted row): focus it
        // instead, then type_text picks the option by its text.
        if button == "left" && count <= 1 {
            let sel = self.eval(&format!("(() => {{ const s = document.elementsFromPoint({x}, {y}).map(e => e.closest('select')).find(Boolean); if (!s) return false; s.focus(); return true; }})()"))?;
            if sel == json!(true) {
                self.cursor = (x, y);
                return Ok(());
            }
        }
        self.mouse("mouseMoved", x, y, "none", 0, m)?;
        for n in 1..=count.max(1) {
            self.mouse("mousePressed", x, y, button, n, m)?;
            self.mouse("mouseReleased", x, y, button, n, m)?;
        }
        self.cursor = (x, y);
        Ok(())
    }

    fn hover(&mut self, x: i32, y: i32) -> Result<()> {
        self.at_scale()?;
        self.mouse("mouseMoved", x, y, "none", 0, 0)?;
        self.cursor = (x, y);
        Ok(())
    }

    fn drag(&mut self, from: (i32, i32), to: (i32, i32)) -> Result<()> {
        self.gate_press(from.0 as f64, from.1 as f64)?;
        self.at_scale()?;
        self.mouse("mousePressed", from.0, from.1, "left", 1, 0)?;
        for i in 1..=10 {
            let f = i as f64 / 10.0;
            let (x, y) = (from.0 as f64 + (to.0 - from.0) as f64 * f, from.1 as f64 + (to.1 - from.1) as f64 * f);
            self.call("Input.dispatchMouseEvent", json!({"type": "mouseMoved", "x": x, "y": y, "button": "left", "buttons": 1}))?;
        }
        self.mouse("mouseReleased", to.0, to.1, "left", 1, 0)?;
        self.cursor = to;
        Ok(())
    }

    /// A freehand stroke: the button stays down through every point, as with
    /// the real mouse. Without this a curve became one straight line.
    fn draw_path(&mut self, pts: &[(i32, i32)]) -> Result<()> {
        let (&from, rest) = match pts {
            [] => return Ok(()),
            [from, to] => return self.drag(*from, *to),
            [from, rest @ ..] => (from, rest),
        };
        self.gate_press(from.0 as f64, from.1 as f64)?;
        self.at_scale()?;
        self.mouse("mouseMoved", from.0, from.1, "none", 0, 0)?;
        self.mouse("mousePressed", from.0, from.1, "left", 1, 0)?;
        let mut at = from;
        let mut ok = Ok(());
        for &(x, y) in rest {
            ok = self.gate(crate::guard::To::Point(x as f64, y as f64))
                .and_then(|_| self.call("Input.dispatchMouseEvent", json!({"type": "mouseMoved", "x": x, "y": y, "button": "left", "buttons": 1})).map(|_| ()));
            if ok.is_err() {
                break;
            }
            at = (x, y);
        }
        // Whatever stopped the stroke, the button never stays down.
        let up = self.mouse("mouseReleased", at.0, at.1, "left", 1, 0);
        self.cursor = at;
        ok.and(up)
    }

    fn type_text(&mut self, text: &str) -> Result<()> {
        self.gate_text()?;
        // A <select>'s list is a separate popup that a headless page never
        // draws: pick the option by its text instead, as typing would on a Mac.
        let picked = self.eval(&format!(
            "(() => {{ const e = document.activeElement; if (!e || e.tagName !== 'SELECT') return null; const t = {}.toLowerCase(); \
             const o = [...e.options].find(o => o.text.toLowerCase() === t) || [...e.options].find(o => o.text.toLowerCase().startsWith(t)); \
             if (!t || !o) return false; e.value = o.value; e.dispatchEvent(new Event('input', {{bubbles: true}})); e.dispatchEvent(new Event('change', {{bubbles: true}})); return true; }})()",
            json!(text.trim_end_matches('\n'))
        ))?;
        if picked == json!(false) {
            return Err(anyhow!("nothing was chosen: this list has no item “{}”", text.trim()));
        }
        if picked == json!(true) {
            return Ok(());
        }
        // A line end put in as text is dropped by a one-line field: those at
        // the very end are pressed, as on the Mac.
        let (text, returns) = returns_at_end(text);
        if !text.is_empty() {
            self.call("Input.insertText", json!({"text": text}))?;
        }
        for _ in 0..returns {
            self.key("return")?;
        }
        Ok(())
    }

    fn key(&mut self, combo: &str) -> Result<()> {
        self.gate_key(combo)?;
        let parts: Vec<&str> = combo.split('+').map(str::trim).collect();
        let (key, mods) = parts.split_last().context("empty key")?;
        // cmd+a / cmd+c etc. on a page: Chrome needs the editing command.
        let m = mods_of(mods);
        if m & 4 != 0 && key.len() == 1 {
            let cmd = match key.to_lowercase().as_str() { "a" => "selectAll", "c" => "copy", "v" => "paste", "x" => "cut", "z" => "undo", _ => "" };
            if !cmd.is_empty() {
                self.call("Input.dispatchKeyEvent", json!({"type": "rawKeyDown", "key": key, "modifiers": m, "commands": [cmd]}))?;
                self.call("Input.dispatchKeyEvent", json!({"type": "keyUp", "key": key, "modifiers": m}))?;
                return Ok(());
            }
            if key.eq_ignore_ascii_case("l") || key.eq_ignore_ascii_case("t") {
                return Ok(()); // no address bar: open_url is the way
            }
        }
        self.key_event(key, m, (true, true))
    }

    fn key_down(&mut self, key: &str) -> Result<()> {
        if key.contains('+') {
            return self.key(key);
        }
        self.gate_key(key)?;
        self.key_event(key, 0, (true, false))
    }

    fn key_hold(&mut self, combo: &str, ms: u64) -> Result<()> {
        self.key_down(combo)?;
        std::thread::sleep(Duration::from_millis(ms));
        self.key_up(combo)
    }

    fn key_up(&mut self, key: &str) -> Result<()> {
        if key.contains('+') { Ok(()) } else { self.key_event(key, 0, (false, true)) }
    }

    fn cursor(&mut self) -> Option<(i32, i32)> {
        Some(self.cursor)
    }

    fn scroll(&mut self, x: i32, y: i32, dy: i32) -> Result<()> {
        // The engine's dy is in notches, positive = down (enigo on the Mac).
        self.at_scale()?;
        self.call("Input.dispatchMouseEvent", json!({"type": "mouseWheel", "x": x, "y": y, "deltaX": 0, "deltaY": dy * 100}))?;
        Ok(())
    }

    fn scroll_x(&mut self, x: i32, y: i32, dx: i32) -> Result<()> {
        self.at_scale()?;
        self.call("Input.dispatchMouseEvent", json!({"type": "mouseWheel", "x": x, "y": y, "deltaX": dx * 100, "deltaY": 0}))?;
        Ok(())
    }

    fn open_app(&mut self, name: &str) -> Result<()> {
        Err(anyhow!("the background browser cannot open {name}; only web pages run here"))
    }

    fn open_url(&mut self, url: &str) -> Result<()> {
        self.call("Page.navigate", json!({"url": url}))?;
        // Wait for the load, at most 8 s.
        let t = std::time::Instant::now();
        while t.elapsed() < Duration::from_secs(8) {
            if self.eval("document.readyState").ok().and_then(|v| v.as_str().map(|s| s == "complete")).unwrap_or(false) {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        Ok(())
    }

    fn window_title(&mut self) -> Option<String> {
        self.eval("document.title").ok()?.as_str().map(String::from)
    }

    fn app_running(&mut self, app: &str) -> bool {
        app == APP_NAME
    }

    fn user_key_idle(&mut self) -> Option<f64> {
        // The user's keys never reach this browser: always idle.
        Some(1e6)
    }

    fn mouse_idle(&mut self) -> Option<f64> {
        Some(1e6)
    }

    fn own_pointer(&self) -> bool {
        true
    }
}

/// Besides a web address, words that make a task a web search, in English
/// and Vietnamese. A task about "the page" or "the website" with no address
/// means one the user already has open, so it stays on the normal path.
const WEB_WORDS: &[&str] = &["google", "search the web", "on the web", "look up online", "tìm trên mạng", "tìm trên web", "tra trên mạng"];
/// Words that tie a task to the user's own windows or another app: those
/// stay on the normal path.
const LOCAL_WORDS: &[&str] = &[
    "tab", "this page", "current page", "my chrome", "safari", "firefox", "textedit", "finder", "notes", "calculator", "numbers", "pages", "keynote", "mail", "messages",
    "calendar", "reminders", "settings", "terminal", "slack", "spotify", "music", "photos", "preview", "shortcuts", "word", "excel", "desktop", "file", "folder", "download",
    "clipboard", "paste", "trang này", "thẻ", "tệp", "thư mục", "dán",
];

/// Those of them that are ordinary words too ("the parcel notes").
const COMMON_WORDS: &[&str] = &["notes", "numbers", "pages", "mail", "messages", "music", "photos", "word"];

/// In a task with a web address: whether one of those words, at `i`, means
/// the app. It does when written as a name, or said as a place to go to.
fn means_app(raw: &[&str], i: usize) -> bool {
    const TO: &[&str] = &["open", "launch", "in", "into", "to", "from", "with", "using", "via", "my", "then", "mở", "vào", "trong", "bằng", "sang", "qua", "app", "ứng"];
    let clean = |w: &str| w.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase();
    let word = raw[i].trim_start_matches(|c: char| !c.is_alphanumeric());
    // "in the notes", "to my notes".
    let before = raw[..i].iter().rev().map(|w| clean(w)).find(|w| !matches!(w.as_str(), "the" | "a" | "an" | "new" | "apple"));
    word.starts_with(char::is_uppercase) || i == 0 || before.is_some_and(|w| TO.contains(&w.as_str())) || raw.get(i + 1).is_some_and(|w| clean(w) == "app")
}

/// A task that only needs web pages: it names a site (or a web search),
/// and no other app, file or window of the user's.
pub fn is_web_task(task: &str) -> bool {
    let t = task.to_lowercase();
    let words: Vec<&str> = t.split(|c: char| !c.is_alphanumeric() && c != '.' && c != '/' && c != ':').filter(|w| !w.is_empty()).collect();
    // Beside a web address an ordinary word is an app only when it is meant so.
    let raw: Vec<&str> = task.split_whitespace().collect();
    let app = |word: &str| (0..raw.len()).any(|i| raw[i].to_lowercase().split(|c: char| !c.is_alphanumeric()).any(|w| w == word) && means_app(&raw, i));
    let ordinary = |word: &str| COMMON_WORDS.contains(&word) && first_url(task).is_some() && !app(word);
    let local = LOCAL_WORDS.iter().filter(|w| !ordinary(w)).any(|w| if w.contains(' ') || !w.is_ascii() { t.contains(w) } else { words.iter().any(|x| x.trim_end_matches(['.', ':']) == *w) });
    let spaced = format!(" {} ", words.join(" "));
    !local && (WEB_WORDS.iter().any(|w| spaced.contains(&format!(" {w} "))) || first_url(task).is_some())
}

/// The first web address in a task, with https:// added when it has none.
pub fn first_url(task: &str) -> Option<String> {
    const TLDS: &[&str] = &["com", "org", "net", "io", "dev", "app", "vn", "co", "ai", "edu", "gov", "info", "me", "uk"];
    task.split_whitespace()
        .map(|w| w.trim_matches(|c: char| matches!(c, '"' | '\'' | '(' | ')' | ',' | '<' | '>' | '“' | '”')).trim_end_matches(['.', '!', '?', ':', ';']))
        .find_map(|w| {
            if w.starts_with("http://") || w.starts_with("https://") {
                return Some(w.to_string());
            }
            let host = w.split('/').next()?;
            let tld = host.rsplit('.').next()?;
            (host.contains('.') && !host.starts_with('.') && TLDS.contains(&tld.to_lowercase().as_str()) && host.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')).then(|| format!("https://{w}"))
        })
}

/// A text without the line ends at its very end, and how many those were.
fn returns_at_end(text: &str) -> (&str, usize) {
    let words = text.trim_end_matches('\n');
    (words, text.len() - words.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_ends_at_the_very_end_are_pressed() {
        assert_eq!(returns_at_end("12.36\n"), ("12.36", 1));
        assert_eq!(returns_at_end("one\ntwo"), ("one\ntwo", 0));
        assert_eq!(returns_at_end("\n"), ("", 1));
    }

    /// Paint in a page: its tools are plain boxes with a tooltip. Aimed one
    /// row too low, "Fill With Color" pressed the tool under it. Needs Chrome,
    /// which stays hidden and has a profile of its own:
    ///     cargo test -p oxidive-core named_by_its_tooltip -- --ignored
    #[test]
    #[ignore = "starts a hidden Chrome"]
    fn a_tool_is_named_by_its_tooltip() {
        let dir = std::env::temp_dir().join(format!("oxidive-tooltip-{}", std::process::id()));
        let mut chrome = std::process::Command::new("/Applications/Google Chrome.app/Contents/MacOS/Google Chrome")
            .args(["--headless=new", "--no-first-run", "--use-mock-keychain", "--remote-debugging-port=0", "about:blank"])
            .arg(format!("--user-data-dir={}", dir.display()))
            .stderr(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let read = || std::fs::read_to_string(dir.join("DevToolsActivePort")).ok().and_then(|t| Some(format!("ws://127.0.0.1:{}{}", t.lines().next()?, t.lines().nth(1)?)));
        let url = (0..100).find_map(|_| { std::thread::sleep(Duration::from_millis(100)); read() });
        let seen = url.map(|url| {
            let mut d = BrowserDesktop::attach(&url, 1280, 800).unwrap();
            d.eval("document.body.innerHTML = '<div style=\"position:absolute;left:0;top:60px;width:25px;height:25px\" title=\"Fill With Color\"><span></span></div><div style=\"position:absolute;left:0;top:85px;width:25px;height:25px\" title=\"Pick Color\"></div><div style=\"position:absolute;left:100px;top:60px;width:600px;height:400px\" title=\"Canvas\"></div><p title=\"More\">Words</p>'").unwrap();
            let under = d.element_at(12.0, 92.0);
            let all = d.elements();
            d.eval("document.body.innerHTML = '<div style=\"display:inline-block;width:9px;height:9px\" title=\"Day\"></div>'.repeat(400) + '<button>Save</button>'").unwrap();
            let days = d.elements();
            assert!(days.len() == 61 && days[0].name == "Save", "{} {:?}", days.len(), days.first());
            (all.iter().map(|e| (e.role.clone(), e.name.clone())).collect::<Vec<_>>(), crate::target::resolve("Fill With Color", (12.0, 92.0), under.as_ref(), &all))
        });
        let _ = chrome.kill();
        let _ = chrome.wait();
        let _ = std::fs::remove_dir_all(&dir);
        let (names, press) = seen.expect("Chrome did not start");
        assert_eq!(names, [("AXButton".to_string(), "Fill With Color".to_string()), ("AXButton".into(), "Pick Color".into())]);
        assert!(matches!(press, crate::target::Resolved::Click { y, verified: true, .. } if (60.0..85.0).contains(&y)), "{press:?}");
    }

    /// A stand-in for Chrome that answers everything and keeps the mouse
    /// events it got.
    #[test]
    fn a_curve_reaches_the_page_point_by_point() {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("ws://{}", l.local_addr().unwrap());
        let chrome = std::thread::spawn(move || {
            let mut ws = tungstenite::accept(l.accept().unwrap().0).unwrap();
            let mut got = vec![];
            while let Ok(m) = ws.read() {
                let Ok(v) = serde_json::from_str::<Value>(m.to_text().unwrap_or("")) else { continue };
                let result = match v["method"].as_str().unwrap() {
                    "Target.getTargets" => json!({"targetInfos": [{"type": "page", "targetId": "T"}]}),
                    "Target.attachToTarget" => json!({"sessionId": "S"}),
                    "Runtime.evaluate" => json!({"result": {"value": []}}),
                    "Input.dispatchMouseEvent" => {
                        let p = &v["params"];
                        got.push((p["type"].as_str().unwrap().to_string(), p["x"].as_i64().unwrap(), p["y"].as_i64().unwrap(), p["buttons"].as_i64().unwrap_or(0)));
                        json!({})
                    }
                    _ => json!({}),
                };
                if ws.send(tungstenite::Message::Text(json!({"id": v["id"], "result": result}).to_string().into())).is_err() {
                    break;
                }
            }
            got
        });
        let mut d = BrowserDesktop::attach(&url, 1280, 800).unwrap();
        let wave = [(100, 300), (150, 200), (200, 300), (250, 400), (300, 300)];
        d.draw_path(&wave).unwrap();
        assert_eq!(d.cursor(), Some((300, 300)));
        drop(d);
        let got = chrome.join().unwrap();
        let down = got.iter().position(|e| e.0 == "mousePressed").unwrap();
        assert_eq!((got[down].1, got[down].2), (100, 300));
        let held: Vec<_> = got[down + 1..].iter().filter(|e| e.0 == "mouseMoved").map(|e| (e.1 as i32, e.2 as i32, e.3)).collect();
        assert_eq!(held, wave[1..].iter().map(|p| (p.0, p.1, 1)).collect::<Vec<_>>());
        assert_eq!(got.iter().filter(|e| e.0 == "mouseReleased").count(), 1);
        let up = got.last().unwrap();
        assert_eq!((up.0.as_str(), up.1, up.2), ("mouseReleased", 300, 300));
    }

    /// On a screen that draws two points for one, a picture taken while the
    /// page changes left every later press at twice its place.
    #[test]
    #[ignore = "starts a Chrome without a window"]
    fn a_press_lands_where_it_was_aimed_after_the_page_has_changed() {
        let dir = std::env::temp_dir().join(format!("oxidive-two-points-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let page = |next: &str| format!("<title>{next}</title><body style='margin:0'><a href='{next}.html' style='position:absolute;left:400px;top:400px;width:150px;height:140px'>go</a><script>at=[];addEventListener('mousedown',e=>at=[e.clientX,e.clientY],true)</script>");
        std::fs::create_dir_all(&dir).unwrap();
        for (name, next) in [("a", "b"), ("b", "c"), ("c", "d"), ("d", "e")] {
            std::fs::write(dir.join(format!("{name}.html")), page(next)).unwrap();
        }
        let mut chrome = std::process::Command::new("/Applications/Google Chrome.app/Contents/MacOS/Google Chrome")
            .args(["--headless=new", "--no-first-run", "--use-mock-keychain", "--remote-debugging-port=0", "--force-device-scale-factor=2"])
            .arg(format!("--user-data-dir={}", dir.display()))
            .arg(format!("file://{}/a.html", dir.display()))
            .stderr(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let read = || std::fs::read_to_string(dir.join("DevToolsActivePort")).ok().and_then(|t| Some(format!("ws://127.0.0.1:{}{}", t.lines().next()?, t.lines().nth(1)?)));
        let url = (0..100).find_map(|_| { std::thread::sleep(Duration::from_millis(100)); read() });
        let got = url.map(|url| {
            std::thread::sleep(Duration::from_millis(500));
            let mut d = BrowserDesktop::attach(&url, 1280, 800).unwrap();
            (0..3).map(|_| {
                let _ = d.grab();
                d.click_full(100, 90, "left", 1, &[]).unwrap();
                let at = (d.eval("document.title").unwrap(), d.eval("at").unwrap());
                d.click_full(470, 470, "left", 1, &[]).unwrap();
                let _ = d.grab();
                std::thread::sleep(Duration::from_millis(400));
                at
            }).collect::<Vec<_>>()
        });
        let _ = chrome.kill();
        let _ = chrome.wait();
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(got.expect("Chrome did not start"), ["b", "c", "d"].map(|t| (json!(t), json!([100, 90]))));
    }

    #[test]
    fn web_tasks_are_told_apart() {
        for t in ["Open example.com and tell me the main heading", "Go to https://news.ycombinator.com and read the top story", "Search Google for the weather in Hanoi", "Mở trang web vnexpress.net và đọc tin đầu"] {
            assert!(is_web_task(t), "{t}");
        }
        for t in ["Copy the heading of example.com into a new TextEdit document", "Close my other tabs", "Open Calculator and add 2 and 3", "Save this page as a file", "Read the page in Safari", "Open Notes", "What does this do?", "Sign up on the website with name Test", "On the action test page in the browser, hover over Products"] {
            assert!(!is_web_task(t), "{t}");
        }
        // The names of some apps are ordinary words too: beside a web address
        // they mean an app only when the sentence says so.
        for t in [
            "On example.com/depot, read the parcel notes and pick the lightest one", "Open https://example.com and tell me how many unread messages the inbox page shows",
            "Go to shop.example.com, find the pages about returns and the numbers to call", "On example.com press the word that means dog", "At example.com choose the music lesson on Friday",
        ] {
            assert!(is_web_task(t), "{t}");
        }
        for t in [
            "Copy the heading of example.com into Notes", "read example.com and put the heading into notes", "Read example.com and add it to my notes", "open notes and type the title of example.com",
            "Send the heading of example.com with the mail app", "Đọc example.com rồi ghi vào notes", "Download the report from example.com", "Read example.com in a new tab", "Read the parcel notes", "put the title of example.com in the notes",
            "Search Google for the parcel notes", "read example.com, then notes: add the title", "Read example.com and message it to Lan in messages",
        ] {
            assert!(!is_web_task(t), "{t}");
        }
        assert_eq!(first_url("Open example.com/pricing, then sign up."), Some("https://example.com/pricing".into()));
        assert_eq!(first_url("Read version 1.2 notes"), None);
    }
}
