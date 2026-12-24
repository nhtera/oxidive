//! The Chrome link: a small DevTools Protocol (CDP) client for the
//! user's own Chrome, used when Settings > Chrome link is on.
//!
//! It does three things for the tab in front:
//! - lists the tools the page offers through WebMCP (a site declares
//!   them with `document.modelContext.registerTool` or a `<form toolname>`)
//!   and calls them, with no aiming and no clicks;
//! - clicks a link or button by its text through the page itself;
//! - fills fields by their label, placeholder or name.
//!
//! The user turns the link on in Chrome once, at
//! chrome://inspect/#remote-debugging (Chrome 144 or later). Chrome then
//! writes `DevToolsActivePort` into its profile folder and asks the user to
//! allow each new connection, so the connection is kept for the life of
//! the core and shared by every task. `OXIDIVE_CDP` (a ws:// address, or
//! http://host:port of a Chrome started with --remote-debugging-port)
//! overrides the lookup, for tests.
use std::collections::HashMap;
use std::net::TcpStream;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail};
use serde_json::{Value, json};
use tungstenite::stream::MaybeTlsStream;
use tungstenite::{Message, WebSocket};

/// Browsers built on Chromium, by the app name macOS shows, and their
/// profile folders under ~/Library/Application Support.
const BROWSERS: [(&str, &str); 9] = [
    ("Google Chrome Canary", "Google/Chrome Canary"),
    ("Google Chrome Beta", "Google/Chrome Beta"),
    ("Google Chrome Dev", "Google/Chrome Dev"),
    ("Google Chrome", "Google/Chrome"),
    ("Chromium", "Chromium"),
    ("Brave Browser", "BraveSoftware/Brave-Browser"),
    ("Microsoft Edge", "Microsoft Edge"),
    ("Vivaldi", "Vivaldi"),
    ("Arc", "Arc/User Data"),
];

/// The browser an app name stands for. macOS does not always show the
/// full name: Chrome 159's own Accessibility title is just "Chrome", so a
/// name also matches the end of a full one ("Chrome" is "Google Chrome",
/// "Edge" is "Microsoft Edge"), never the middle ("Chrome Remote Desktop").
fn browser(app: &str) -> Option<&'static (&'static str, &'static str)> {
    let a = app.trim();
    if a.is_empty() {
        return None;
    }
    BROWSERS.iter().find(|(name, _)| a.eq_ignore_ascii_case(name)).or_else(|| {
        let tail = format!(" {}", a.to_lowercase());
        BROWSERS.iter().find(|(name, _)| name.to_lowercase().ends_with(&tail))
    })
}

/// Whether an app is a Chromium browser the link can reach.
pub fn is_chromium(app: &str) -> bool {
    browser(app).is_some()
}

/// A tool a page offers through WebMCP.
#[derive(Debug, Clone)]
pub struct WebTool {
    pub name: String,
    pub description: String,
    pub input_schema: Value,
    pub frame_id: String,
    /// The site says the tool only reads.
    pub read_only: bool,
    /// The site says the tool has consequences the user should confirm
    /// (a purchase, a booking).
    pub consequential: bool,
    /// The site says the output holds content it does not vouch for.
    pub untrusted: bool,
    /// A form tool that submits (the page usually navigates).
    pub autosubmit: bool,
}

impl WebTool {
    /// One line for the planner: name, what it does, its inputs.
    pub fn line(&self) -> String {
        let mut inputs: Vec<String> = Vec::new();
        let req: Vec<&str> = self.input_schema["required"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
        for (k, v) in self.input_schema["properties"].as_object().into_iter().flatten() {
            let ty = v["type"].as_str().unwrap_or("any");
            let mut s = format!("{k}{}: {ty}", if req.contains(&k.as_str()) { "" } else { "?" });
            if let Some(e) = v["enum"].as_array() {
                let opts: Vec<String> = e.iter().take(8).map(|x| x.as_str().map(str::to_string).unwrap_or_else(|| x.to_string())).collect();
                s.push_str(&format!(" ({})", opts.join("|")));
            }
            if let Some(d) = v["description"].as_str().filter(|d| !d.is_empty()) {
                s.push_str(&format!(" = {}", clip(d, 60)));
            }
            inputs.push(s);
        }
        let mut flags = Vec::new();
        if self.read_only {
            flags.push("read-only");
        }
        if self.consequential {
            flags.push("asks the user");
        }
        let flags = if flags.is_empty() { String::new() } else { format!(" [{}]", flags.join(", ")) };
        format!("{}: {}{flags}; input {{{}}}", self.name, clip(&self.description, 200), inputs.join(", "))
    }
}

fn clip(s: &str, n: usize) -> String {
    let one = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if one.chars().count() <= n { one } else { format!("{}…", one.chars().take(n - 1).collect::<String>()) }
}

/// What a tool call came back with.
#[derive(Debug, Clone)]
pub struct ToolOutput {
    pub ok: bool,
    pub text: String,
    /// The page went to another address while the tool ran (a form that
    /// submits), so no answer came.
    pub navigated: bool,
}

/// A page element found by its text.
#[derive(Debug, Clone, Default)]
pub struct Found {
    pub name: String,
    pub role: String,
    pub password: bool,
    /// An "I'm not a robot" check, by its name or the words beside it: only
    /// the user answers it.
    pub robot: bool,
}

/// Said by `fill` when a field is such a check.
pub const ROBOT: &str = "that is a check that a person is there, which only the user answers";

struct Page {
    session: String,
    webmcp: bool,
    page_events: bool,
    tools: Vec<WebTool>,
    navigations: u64,
}

/// How a client reaches Chrome: straight, or through the link holder.
enum Conn {
    Ws(Box<WebSocket<MaybeTlsStream<TcpStream>>>),
    #[cfg(unix)]
    Holder(crate::chrome_hold::LineConn),
}

/// One CDP connection to a browser.
pub struct Cdp {
    conn: Conn,
    /// How long a read waits for a message.
    wait: Duration,
    next_id: u64,
    /// Attached pages by target id.
    pages: HashMap<String, Page>,
    /// Events read while waiting for a reply, by session (responses to
    /// tool calls).
    responded: HashMap<String, Value>,
    pub endpoint: String,
}

const POLL: Duration = Duration::from_millis(50);
/// What a client hears while Chrome's Allow prompt is still open: the task
/// goes on without the page tools, and gets them once the user (or bypass)
/// answers Allow.
pub const PENDING: &str = "Chrome is asking to allow Oxidive's link (Allow remote debugging?): the page tools work once Allow is answered in Chrome; go on without them meanwhile";
/// How long to wait for the user to answer Chrome's Allow prompt.
const HANDSHAKE: Duration = Duration::from_secs(60);
/// After a failed connection, how long before trying again (each try can
/// wait for the Allow prompt).
const RETRY_AFTER: Duration = Duration::from_secs(60);

/// Open a DevTools WebSocket to Chrome. Chrome holds the handshake while
/// it asks the user to allow the connection.
pub(crate) fn open_ws(endpoint: &str) -> Result<WebSocket<MaybeTlsStream<TcpStream>>> {
    open_ws_within(endpoint, HANDSHAKE)
}

/// `open_ws`, giving the user `wait` to answer Chrome's prompt.
pub(crate) fn open_ws_within(endpoint: &str, wait: Duration) -> Result<WebSocket<MaybeTlsStream<TcpStream>>> {
    let hostport = endpoint.strip_prefix("ws://").and_then(|r| r.split('/').next()).context("Chrome's address must be ws://")?;
    let addr = std::net::ToSocketAddrs::to_socket_addrs(hostport)?.next().context("no address")?;
    let tcp = TcpStream::connect_timeout(&addr, Duration::from_secs(2)).map_err(|e| anyhow!("Chrome's link is not open ({e}); allow remote debugging at chrome://inspect/#remote-debugging"))?;
    // Chrome holds the handshake while it asks the user to allow it. A
    // read that times out (WouldBlock) only pauses the handshake: it is
    // resumed until the deadline, so the user has HANDSHAKE to answer. On
    // the Mac one long read timeout once ended it in seconds instead.
    let _ = tcp.set_read_timeout(Some(Duration::from_secs(1)));
    let _ = tcp.set_write_timeout(Some(Duration::from_secs(5)));
    let _ = tcp.set_nodelay(true);
    let deadline = Instant::now() + wait;
    let mut step = tungstenite::client(endpoint, MaybeTlsStream::Plain(tcp));
    let ws = loop {
        match step {
            Ok((ws, _)) => break ws,
            Err(tungstenite::HandshakeError::Interrupted(mid)) if Instant::now() < deadline => step = mid.handshake(),
            Err(tungstenite::HandshakeError::Interrupted(_)) => bail!("Chrome did not allow the link within {} s (answer Allow in Chrome)", wait.as_secs()),
            Err(tungstenite::HandshakeError::Failure(e)) => bail!("Chrome did not allow the link (answer Allow in Chrome): {e}"),
        }
    };
    if let MaybeTlsStream::Plain(t) = ws.get_ref() {
        let _ = t.set_read_timeout(Some(POLL));
    }
    Ok(ws)
}

impl Cdp {
    /// A connection of this process's own (each one makes Chrome ask the
    /// user again; `with_link` goes through the holder instead).
    pub fn connect(endpoint: &str) -> Result<Self> {
        Ok(Self::new(Conn::Ws(Box::new(open_ws(endpoint)?)), endpoint))
    }

    fn new(conn: Conn, endpoint: &str) -> Self {
        Self { conn, wait: POLL, next_id: 0, pages: HashMap::new(), responded: HashMap::new(), endpoint: endpoint.to_string() }
    }

    /// Through the link holder at `sock`, which shares its one connection.
    #[cfg(unix)]
    pub fn via_holder(sock: &std::path::Path, endpoint: &str) -> Result<Self> {
        let s = std::os::unix::net::UnixStream::connect(sock).with_context(|| format!("the Chrome link holder at {}", sock.display()))?;
        let _ = s.set_write_timeout(Some(Duration::from_secs(5)));
        let mut c = crate::chrome_hold::LineConn::new(s);
        c.send(&json!({"hello": {"endpoint": endpoint}}))?;
        // The holder may be waiting for the user to answer Chrome's prompt.
        let deadline = Instant::now() + HANDSHAKE + Duration::from_secs(5);
        loop {
            if let Some(v) = c.read(Duration::from_millis(200))? {
                if v["hello"] == "ok" {
                    return Ok(Self::new(Conn::Holder(c), endpoint));
                }
                if v["hello"] == "pending" {
                    bail!("{PENDING}");
                }
                bail!("{}", v["error"].as_str().unwrap_or("the Chrome link holder refused"));
            }
            if Instant::now() > deadline {
                bail!("Chrome did not allow the link (answer Allow in Chrome)");
            }
        }
    }

    /// Send a command and wait for its reply. Events that arrive meanwhile
    /// update the pages' tool lists.
    pub fn send(&mut self, method: &str, params: Value, session: Option<&str>, wait: Duration) -> Result<Value> {
        self.next_id += 1;
        let id = self.next_id;
        let mut msg = json!({"id": id, "method": method, "params": params});
        if let Some(s) = session {
            msg["sessionId"] = json!(s);
        }
        match &mut self.conn {
            Conn::Ws(ws) => ws.send(Message::Text(msg.to_string().into())).with_context(|| format!("send {method} to Chrome"))?,
            #[cfg(unix)]
            Conn::Holder(c) => c.send(&msg).with_context(|| format!("send {method} to Chrome"))?,
        }
        let deadline = Instant::now() + wait;
        loop {
            if let Some(v) = self.read_one()? {
                if v["id"].as_u64() == Some(id) {
                    if let Some(e) = v.get("error") {
                        bail!("{method}: {}", e["message"].as_str().unwrap_or("error"));
                    }
                    return Ok(v["result"].clone());
                }
                self.event(&v);
            }
            if Instant::now() > deadline {
                bail!("Chrome did not answer {method} in {} s", wait.as_secs());
            }
        }
    }

    /// Read events for a while.
    fn pump(&mut self, d: Duration) -> Result<()> {
        let end = Instant::now() + d;
        loop {
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break;
            }
            self.set_timeout(left.min(POLL));
            let got = self.read_one();
            self.set_timeout(POLL);
            if let Some(v) = got? {
                self.event(&v);
            }
        }
        Ok(())
    }

    fn set_timeout(&mut self, d: Duration) {
        self.wait = d.max(Duration::from_millis(1));
        if let Conn::Ws(ws) = &self.conn
            && let MaybeTlsStream::Plain(t) = ws.get_ref()
        {
            let _ = t.set_read_timeout(Some(self.wait));
        }
    }

    fn read_one(&mut self) -> Result<Option<Value>> {
        let ws = match &mut self.conn {
            Conn::Ws(ws) => ws,
            #[cfg(unix)]
            Conn::Holder(c) => {
                return match c.read(self.wait) {
                    Ok(v) => Ok(v),
                    Err(e) => Err(anyhow!("Chrome link: {e}")),
                };
            }
        };
        match ws.read() {
            Ok(Message::Text(t)) => Ok(serde_json::from_str(t.as_str()).ok()),
            Ok(Message::Close(_)) => bail!("Chrome closed the link"),
            Ok(_) => Ok(None),
            Err(tungstenite::Error::Io(e)) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => Ok(None),
            Err(e) => Err(anyhow!("Chrome link: {e}")),
        }
    }

    fn event(&mut self, v: &Value) {
        let session = v["sessionId"].as_str().unwrap_or("");
        let page = self.pages.values_mut().find(|p| p.session == session);
        match v["method"].as_str().unwrap_or("") {
            "WebMCP.toolsAdded" => {
                if let Some(p) = page {
                    for t in v["params"]["tools"].as_array().into_iter().flatten() {
                        let a = &t["annotations"];
                        let tool = WebTool {
                            name: t["name"].as_str().unwrap_or("").to_string(),
                            description: t["description"].as_str().unwrap_or("").to_string(),
                            input_schema: t["inputSchema"].clone(),
                            frame_id: t["frameId"].as_str().unwrap_or("").to_string(),
                            read_only: a["readOnly"].as_bool().unwrap_or(false),
                            consequential: a["consequential"].as_bool().unwrap_or(false),
                            untrusted: a["untrustedContent"].as_bool().unwrap_or(false),
                            autosubmit: a["autosubmit"].as_bool().unwrap_or(false),
                        };
                        p.tools.retain(|x| !(x.name == tool.name && x.frame_id == tool.frame_id));
                        p.tools.push(tool);
                    }
                }
            }
            "WebMCP.toolsRemoved" => {
                if let Some(p) = page {
                    for t in v["params"]["tools"].as_array().into_iter().flatten() {
                        let (n, f) = (t["name"].as_str().unwrap_or(""), t["frameId"].as_str().unwrap_or(""));
                        p.tools.retain(|x| !(x.name == n && (f.is_empty() || x.frame_id == f)));
                    }
                }
            }
            "WebMCP.toolResponded" => {
                if let Some(id) = v["params"]["invocationId"].as_str() {
                    self.responded.insert(id.to_string(), v["params"].clone());
                }
            }
            "Page.frameNavigated" => {
                if let Some(p) = page
                    && v["params"]["frame"]["parentId"].is_null()
                {
                    p.navigations += 1;
                }
            }
            "Target.detachedFromTarget" => {
                let s = v["params"]["sessionId"].as_str().unwrap_or("").to_string();
                self.pages.retain(|_, p| p.session != s);
            }
            _ => {}
        }
    }

    /// The session for a page, attaching once.
    pub(crate) fn session(&mut self, target: &str) -> Result<String> {
        if let Some(p) = self.pages.get(target) {
            return Ok(p.session.clone());
        }
        let r = self.send("Target.attachToTarget", json!({"targetId": target, "flatten": true}), None, Duration::from_secs(5))?;
        let s = r["sessionId"].as_str().context("no session")?.to_string();
        self.pages.insert(target.to_string(), Page { session: s.clone(), webmcp: false, page_events: false, tools: Vec::new(), navigations: 0 });
        Ok(s)
    }

    /// Send a command without waiting; its answer comes through `collect`.
    fn post(&mut self, method: &str, params: Value, session: Option<&str>) -> Result<u64> {
        self.next_id += 1;
        let id = self.next_id;
        let mut msg = json!({"id": id, "method": method, "params": params});
        if let Some(s) = session {
            msg["sessionId"] = json!(s);
        }
        match &mut self.conn {
            Conn::Ws(ws) => ws.send(Message::Text(msg.to_string().into())).with_context(|| format!("send {method} to Chrome"))?,
            #[cfg(unix)]
            Conn::Holder(c) => c.send(&msg).with_context(|| format!("send {method} to Chrome"))?,
        }
        Ok(id)
    }

    /// The answers to posted commands that come before `deadline`. A tab
    /// that never answers (frozen in the background) is simply left out.
    fn collect(&mut self, ids: &[u64], deadline: Instant) -> Result<HashMap<u64, Value>> {
        self.collect_until(ids, deadline, |_| false)
    }

    /// Like `collect`, but stops at the first answer `enough` accepts.
    fn collect_until(&mut self, ids: &[u64], deadline: Instant, enough: impl Fn(&Value) -> bool) -> Result<HashMap<u64, Value>> {
        let mut got = HashMap::new();
        while got.len() < ids.len() {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break;
            }
            self.set_timeout(left.min(POLL));
            let v = self.read_one();
            self.set_timeout(POLL);
            let Some(v) = v? else { continue };
            match v["id"].as_u64() {
                Some(id) if ids.contains(&id) => {
                    let stop = enough(&v);
                    got.insert(id, v);
                    if stop {
                        break;
                    }
                }
                _ => self.event(&v),
            }
        }
        Ok(got)
    }

    /// Page events for one tab, asked for once (they tell a tool call that
    /// submitted a form from one that hangs). Not waited for.
    fn page_events(&mut self, target: &str) -> Result<()> {
        let s = self.session(target)?;
        if let Some(p) = self.pages.get_mut(target)
            && !p.page_events
        {
            p.page_events = true;
            self.post("Page.enable", json!({}), Some(&s))?;
        }
        Ok(())
    }

    /// The tab the user is looking at: the page whose document has focus,
    /// else a visible one (the front window's title, when given, decides
    /// between several). `url_prefix` keeps only tabs at that address.
    /// Every tab is asked at once with one short deadline, so tabs Chrome
    /// froze in the background cannot hold it up.
    pub fn front_page(&mut self, window_title: &str) -> Result<String> {
        self.front_page_at(window_title, "")
    }

    pub fn front_page_at(&mut self, window_title: &str, url_prefix: &str) -> Result<String> {
        let r = self.send("Target.getTargets", json!({}), None, Duration::from_secs(5))?;
        let pages: Vec<(String, String)> = r["targetInfos"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|t| t["type"] == "page" && !t["url"].as_str().unwrap_or("").starts_with("devtools://") && t["url"].as_str().unwrap_or("").starts_with(url_prefix))
            .map(|t| (t["targetId"].as_str().unwrap_or("").to_string(), t["title"].as_str().unwrap_or("").to_string()))
            .collect();
        if pages.is_empty() {
            bail!("Chrome has no open tab{}", if url_prefix.is_empty() { String::new() } else { format!(" at {url_prefix}") });
        }
        // Tabs closed since: forget their sessions.
        self.pages.retain(|id, _| pages.iter().any(|(p, _)| p == id));
        let wt = window_title.trim();
        let title_fits = |t: &str| !wt.is_empty() && !t.is_empty() && wt.starts_with(t);
        let titled: Vec<&(String, String)> = pages.iter().filter(|(_, t)| title_fits(t)).collect();
        if titled.len() == 1 {
            return Ok(titled[0].0.clone());
        }
        if pages.len() == 1 {
            return Ok(pages[0].0.clone());
        }
        // Attach the tabs not attached yet, all at once.
        let mut asks: Vec<(u64, String)> = Vec::new();
        let new: Vec<String> = pages.iter().filter(|(id, _)| !self.pages.contains_key(id)).map(|(id, _)| id.clone()).collect();
        for id in &new {
            asks.push((self.post("Target.attachToTarget", json!({"targetId": id, "flatten": true}), None)?, id.clone()));
        }
        let ids: Vec<u64> = asks.iter().map(|(n, _)| *n).collect();
        let got = self.collect(&ids, Instant::now() + Duration::from_secs(2))?;
        for (n, id) in &asks {
            if let Some(s) = got.get(n).and_then(|v| v["result"]["sessionId"].as_str()) {
                self.pages.insert(id.clone(), Page { session: s.to_string(), webmcp: false, page_events: false, tools: Vec::new(), navigations: 0 });
            }
        }
        // Ask every tab whether it has focus, all at once.
        let mut asks: Vec<(u64, String, String)> = Vec::new();
        for (id, title) in &pages {
            let Some(s) = self.pages.get(id).map(|p| p.session.clone()) else { continue };
            let n = self.post("Runtime.evaluate", json!({"expression": "[document.hasFocus(), document.visibilityState]", "returnByValue": true}), Some(&s))?;
            asks.push((n, id.clone(), title.clone()));
        }
        let ids: Vec<u64> = asks.iter().map(|(n, ..)| *n).collect();
        // The focused tab ends the wait at once.
        let got = self.collect_until(&ids, Instant::now() + Duration::from_millis(800), |v| v["result"]["result"]["value"][0] == true)?;
        let mut visible: Vec<(String, String)> = Vec::new();
        for (n, id, title) in &asks {
            let Some(v) = got.get(n) else { continue };
            let val = &v["result"]["result"]["value"];
            if val[0] == true {
                return Ok(id.clone());
            }
            if val[1] == "visible" {
                visible.push((id.clone(), title.clone()));
            }
        }
        if let Some((id, _)) = visible.iter().find(|(_, t)| title_fits(t)) {
            return Ok(id.clone());
        }
        visible.first().map(|(id, _)| id.clone()).or_else(|| titled.first().map(|(id, _)| id.clone())).context("no tab in front (is Chrome's window open?)")
    }

    /// The WebMCP tools of a page.
    pub fn tools(&mut self, target: &str) -> Result<Vec<WebTool>> {
        let s = self.session(target)?;
        let first = !self.pages.get(target).is_some_and(|p| p.webmcp);
        if first {
            self.send("WebMCP.enable", json!({}), Some(&s), Duration::from_secs(5)).context("this Chrome has no WebMCP (Chrome 149 or later)")?;
            if let Some(p) = self.pages.get_mut(target) {
                p.webmcp = true;
            }
            // The page's tools come as events right after enabling.
            self.pump(Duration::from_millis(120))?;
        } else {
            self.pump(Duration::from_millis(5))?;
        }
        Ok(self.pages.get(target).map(|p| p.tools.clone()).unwrap_or_default())
    }

    /// Call a WebMCP tool. `input` is the tool's argument object.
    pub fn call_tool(&mut self, target: &str, name: &str, input: &Value, wait: Duration) -> Result<ToolOutput> {
        let tools = self.tools(target)?;
        let Some(tool) = tools.iter().find(|t| t.name == name) else {
            let names: Vec<&str> = tools.iter().map(|t| t.name.as_str()).collect();
            bail!("the page has no tool {name:?} (it has: {})", if names.is_empty() { "none".into() } else { names.join(", ") });
        };
        self.page_events(target)?;
        self.pump(Duration::from_millis(5))?;
        let s = self.session(target)?;
        let navs = self.pages.get(target).map(|p| p.navigations).unwrap_or(0);
        let r = self.send("WebMCP.invokeTool", json!({"frameId": tool.frame_id, "toolName": name, "input": input}), Some(&s), Duration::from_secs(5))?;
        let id = r["invocationId"].as_str().context("no invocation id")?.to_string();
        let deadline = Instant::now() + wait;
        loop {
            if let Some(p) = self.responded.remove(&id) {
                let ok = p["status"].as_str() == Some("Completed");
                let text = if ok { output_text(&p["output"]) } else { p["errorText"].as_str().map(str::to_string).unwrap_or_else(|| p["exception"].to_string()) };
                return Ok(ToolOutput { ok, text, navigated: false });
            }
            let now_navs = self.pages.get(target).map(|p| p.navigations).unwrap_or(navs);
            if now_navs > navs {
                // A form tool that submits leaves the page: that is its answer.
                self.pump(Duration::from_millis(50))?;
                if let Some(p) = self.responded.remove(&id) {
                    return Ok(ToolOutput { ok: p["status"].as_str() == Some("Completed"), text: output_text(&p["output"]), navigated: true });
                }
                return Ok(ToolOutput { ok: true, text: "the page submitted and moved to a new address".into(), navigated: true });
            }
            if Instant::now() > deadline {
                let _ = self.send("WebMCP.cancelInvocation", json!({"invocationId": id}), Some(&s), Duration::from_secs(2));
                bail!("the page's tool {name} gave no answer in {} s", wait.as_secs());
            }
            if let Some(v) = self.read_one()? {
                self.event(&v);
            }
        }
    }

    fn eval(&mut self, target: &str, expr: &str) -> Result<Value> {
        let s = self.session(target)?;
        let r = self.send("Runtime.evaluate", json!({"expression": expr, "returnByValue": true, "awaitPromise": true}), Some(&s), Duration::from_secs(10))?;
        if let Some(e) = r.get("exceptionDetails") {
            bail!("page script failed: {}", e["exception"]["description"].as_str().or(e["text"].as_str()).unwrap_or("error"));
        }
        Ok(r["result"]["value"].clone())
    }

    /// Run a script in the page and return its value (tests and checks).
    pub fn evaluate(&mut self, target: &str, expr: &str) -> Result<Value> {
        self.eval(target, expr)
    }

    /// Find a clickable element by its text, scroll it into view and say
    /// what it is, without clicking. Errors list the nearest names.
    pub fn find_clickable(&mut self, target: &str, text: &str) -> Result<Found> {
        let v = self.eval(target, &format!("{FIND}\n__oxFind({}, 'click')", json!(text)))?;
        found_from(&v, text)
    }

    /// Click the element `find_clickable` found, with real mouse events at
    /// its centre (frameworks see a user's click), or through the element
    /// itself when something covers it.
    pub fn click_found(&mut self, target: &str) -> Result<()> {
        let v = self.eval(target, POINT)?;
        let s = self.session(target)?;
        if v["covered"] == false {
            let (x, y) = (v["x"].as_f64().unwrap_or(0.0), v["y"].as_f64().unwrap_or(0.0));
            for (ty, n) in [("mouseMoved", 0), ("mousePressed", 1), ("mouseReleased", 1)] {
                self.send("Input.dispatchMouseEvent", json!({"type": ty, "x": x, "y": y, "button": if n > 0 { "left" } else { "none" }, "clickCount": n}), Some(&s), Duration::from_secs(5))?;
            }
        } else {
            self.eval(target, "window.__oxEl && window.__oxEl.click(), true")?;
        }
        Ok(())
    }

    /// Put a value in the field named `label`. Returns what it reads now.
    pub fn fill(&mut self, target: &str, label: &str, value: &str) -> Result<String> {
        let v = self.eval(target, &format!("{FIND}\n__oxFind({}, 'field')", json!(label)))?;
        let f = found_from(&v, label)?;
        if f.password {
            bail!("that is a password field, which Oxidive never touches");
        }
        if f.robot {
            bail!(ROBOT);
        }
        let kind = v["kind"].as_str().unwrap_or("text");
        if kind == "text" {
            // Select what is there, then type over it as the keyboard
            // would: frameworks (React, Vue) see real input events.
            self.eval(target, SELECT_ALL)?;
            let s = self.session(target)?;
            self.send("Input.insertText", json!({"text": value}), Some(&s), Duration::from_secs(5))?;
            let now = self.eval(target, READ_VALUE)?;
            let now = now.as_str().unwrap_or("").to_string();
            if now != value && !value.is_empty() {
                // A field that ignored the typing: set it the way scripts do.
                let r = self.eval(target, &format!("{SET_VALUE}\n__oxSet({})", json!(value)))?;
                return Ok(r.as_str().unwrap_or("").to_string());
            }
            return Ok(now);
        }
        let r = self.eval(target, &format!("{SET_VALUE}\n__oxSet({})", json!(value)))?;
        Ok(r.as_str().unwrap_or("").to_string())
    }
}

fn output_text(o: &Value) -> String {
    // MCP-style {content: [{type: text, text}]}, or anything else as JSON.
    let parts: Vec<String> = o["content"].as_array().into_iter().flatten().filter_map(|c| c["text"].as_str().map(str::to_string)).collect();
    if !parts.is_empty() {
        return parts.join("\n");
    }
    match o {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

fn found_from(v: &Value, wanted: &str) -> Result<Found> {
    if v["found"] != true {
        let near: Vec<&str> = v["near"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
        bail!("nothing on the page is named {wanted:?}{}", if near.is_empty() { String::new() } else { format!("; nearest: {}", near.join(" | ")) });
    }
    let (name, role) = (v["name"].as_str().unwrap_or("").to_string(), v["role"].as_str().unwrap_or("").to_string());
    let beside = v["beside"].as_array().into_iter().flatten().filter_map(Value::as_str);
    let robot = !matches!(role.as_str(), "a" | "link") && beside.chain([name.as_str()]).any(crate::safety::says_not_a_robot) || v["kind"] == "text" && role != "button" && crate::safety::robot_answer("AXTextField", &name);
    Ok(Found { name, role, password: v["password"] == true, robot })
}

/// Finds an element by what a person would call it. Kept on
/// window.__oxEl for the click or fill that follows.
const FIND: &str = r#"
function __oxFind(want, mode) {
  const norm = s => (s || '').replace(/\s+/g, ' ').trim().toLowerCase();
  const w = norm(want);
  const vis = el => { const r = el.getBoundingClientRect(); if (r.width < 1 || r.height < 1) return false; const s = getComputedStyle(el); return s.visibility !== 'hidden' && s.display !== 'none' && s.opacity !== '0'; };
  const byId = id => { const e = id && document.getElementById(id); return e ? e.innerText || e.textContent : ''; };
  const names = el => {
    const out = [el.getAttribute('aria-label'), (el.getAttribute('aria-labelledby') || '').split(' ').map(byId).join(' ')];
    if (mode === 'field') {
      for (const l of (el.labels || [])) out.push(l.innerText);
      out.push(el.getAttribute('placeholder'), el.getAttribute('name'), el.id, el.getAttribute('title'));
      const prev = el.closest('label'); if (prev) out.push(prev.innerText);
    } else {
      out.push(el.innerText, el.value, el.getAttribute('title'), el.getAttribute('alt'));
      const img = el.querySelector && el.querySelector('img[alt]'); if (img) out.push(img.alt);
    }
    return out.map(s => (s || '').replace(/\s+/g, ' ').trim()).filter(Boolean);
  };
  const sel = mode === 'field'
    ? 'input:not([type=hidden]):not([type=submit]):not([type=button]):not([type=reset]):not([type=image]),textarea,select,[contenteditable=""],[contenteditable=true],[role=textbox],[role=combobox],[role=searchbox]'
    : 'a[href],button,input[type=button],input[type=submit],input[type=reset],input[type=checkbox],input[type=radio],summary,[role=button],[role=link],[role=tab],[role=menuitem],[role=checkbox],[role=radio],[role=option],[role=switch],[onclick],label';
  let best = null, bestScore = 0; const all = [];
  for (const el of document.querySelectorAll(sel)) {
    if (!vis(el) || el.disabled) continue;
    const ns = names(el); if (!ns.length) continue;
    all.push(ns[0].slice(0, 40));
    let s = 0;
    for (const n of ns) { const t = norm(n).slice(0, 200); s = Math.max(s, t === w ? 4 : t.startsWith(w) ? 3 : t.includes(w) ? 2 : (w.includes(t) && t.length > 2) ? 1 : 0); }
    if (!s) continue;
    const r = el.getBoundingClientRect();
    const inView = r.bottom > 0 && r.top < innerHeight ? 0.5 : 0;
    const score = s + inView - Math.min(r.width * r.height, 1e6) / 1e7;
    if (score > bestScore) { best = el; bestScore = score; }
  }
  if (!best) { const near = [...new Set(all)].filter(n => n.split(' ').some(p => w.includes(p) && p.length > 2)).slice(0, 8); return {found: false, near: near.length ? near : [...new Set(all)].slice(0, 8)}; }
  best.scrollIntoView({block: 'center', inline: 'center', behavior: 'instant'});
  window.__oxEl = best;
  const tag = best.tagName.toLowerCase(), type = (best.getAttribute('type') || '').toLowerCase();
  const text = n => n ? String(n.innerText || n.textContent || '').replace(/\s+/g, ' ').trim() : '';
  const box = type === 'checkbox' || best.getAttribute('role') === 'checkbox';
  const beside = [...(best.labels || [])].map(text).concat(text(best.closest('label')), box ? [text(best.nextSibling), text(best.nextElementSibling), text(best.parentElement)] : []).filter(t => t && t.length < 200);
  const kind = tag === 'select' ? 'select' : (type === 'checkbox' || type === 'radio') ? 'check' : 'text';
  return {found: true, name: names(best)[0].slice(0, 80), role: best.getAttribute('role') || tag + (type ? ':' + type : ''), password: type === 'password', kind, beside};
}
"#;

/// Centre of the found element and whether something else covers it.
const POINT: &str = r#"(() => { const el = window.__oxEl; if (!el) return {covered: true};
  const r = el.getBoundingClientRect(); const x = r.left + r.width / 2, y = r.top + r.height / 2;
  const top = document.elementFromPoint(x, y);
  return {x, y, covered: !(top && (top === el || el.contains(top) || top.contains(el)))}; })()"#;

const SELECT_ALL: &str = r#"(() => { const el = window.__oxEl; el.focus();
  if (el.isContentEditable) { const r = document.createRange(); r.selectNodeContents(el); const s = getSelection(); s.removeAllRanges(); s.addRange(r); }
  else if (el.select) el.select(); return true; })()"#;

const READ_VALUE: &str = r#"(() => { const el = window.__oxEl; return el.isContentEditable ? el.innerText : String(el.value ?? ''); })()"#;

/// Sets a select (by option text or value), a checkbox or radio ("on",
/// "off", "true", "false"), or a text field, firing input and change.
const SET_VALUE: &str = r#"
function __oxSet(v) {
  const el = window.__oxEl;
  const fire = () => { el.dispatchEvent(new Event('input', {bubbles: true})); el.dispatchEvent(new Event('change', {bubbles: true})); };
  if (el.tagName === 'SELECT') {
    const n = s => (s || '').replace(/\s+/g, ' ').trim().toLowerCase();
    const o = [...el.options].find(o => n(o.text) === n(v) || n(o.value) === n(v)) || [...el.options].find(o => n(o.text).includes(n(v)));
    if (!o) return 'no option ' + JSON.stringify(v) + '; options: ' + [...el.options].map(o => o.text.trim()).slice(0, 12).join(' | ');
    el.value = o.value; fire(); return o.text.trim();
  }
  const t = (el.getAttribute('type') || '').toLowerCase();
  if (t === 'checkbox' || t === 'radio') {
    const want = !/^(off|false|no|0|unchecked)$/i.test(String(v).trim());
    if (el.checked !== want) el.click();
    return el.checked ? 'on' : 'off';
  }
  if (el.isContentEditable) { el.innerText = v; fire(); return el.innerText; }
  const proto = el.tagName === 'TEXTAREA' ? HTMLTextAreaElement.prototype : HTMLInputElement.prototype;
  Object.getOwnPropertyDescriptor(proto, 'value').set.call(el, v); fire(); return String(el.value);
}
"#;

/// Where the browser's DevTools endpoint is: `OXIDIVE_CDP`, else the
/// `DevToolsActivePort` file Chrome writes when the user allows remote
/// debugging at chrome://inspect/#remote-debugging.
pub fn endpoint_for(app: &str) -> Result<String> {
    if let Ok(e) = std::env::var("OXIDIVE_CDP") {
        let e = e.trim().to_string();
        if e.starts_with("ws://") {
            return Ok(e);
        }
        if e.starts_with("http://") {
            let mut r = ureq::get(&format!("{}/json/version", e.trim_end_matches('/'))).call()?;
            let v: Value = r.body_mut().read_json()?;
            return v["webSocketDebuggerUrl"].as_str().map(str::to_string).context("no webSocketDebuggerUrl");
        }
        bail!("OXIDIVE_CDP must be ws:// or http://");
    }
    let home = std::path::PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
    let dirs: Vec<std::path::PathBuf> = if cfg!(target_os = "macos") {
        // The named browser's folder first, then the others: an app name
        // macOS shows differently must not hide a link that is on.
        let first = browser(app);
        first.into_iter().chain(BROWSERS.iter().filter(|b| Some(*b) != first)).map(|(_, d)| home.join("Library/Application Support").join(d)).collect()
    } else {
        ["google-chrome", "chromium", "BraveSoftware/Brave-Browser", "microsoft-edge"].iter().map(|d| home.join(".config").join(d)).collect()
    };
    for d in &dirs {
        if let Ok(t) = std::fs::read_to_string(d.join("DevToolsActivePort")) {
            let mut lines = t.lines().map(str::trim).filter(|l| !l.is_empty());
            if let (Some(port), Some(path)) = (lines.next(), lines.next())
                && port.parse::<u16>().is_ok()
            {
                return Ok(format!("ws://127.0.0.1:{port}{path}"));
            }
        }
    }
    bail!("Chrome's link is off: open chrome://inspect/#remote-debugging in {} and allow remote debugging", if app.is_empty() { "Chrome" } else { app })
}

/// The shared link, kept across tasks so Chrome asks to allow it once.
static LINK: Mutex<Option<Cdp>> = Mutex::new(None);
static FAILED_AT: Mutex<Option<(Instant, String)>> = Mutex::new(None);

/// Whether the link is open now (a first connection may wait for the
/// user to allow it in Chrome).
pub fn connected() -> bool {
    LINK.lock().is_ok_and(|g| g.is_some())
}

/// One shared connection for every process: through the resident link
/// holder, started if needed (`OXIDIVE_LINK=direct` connects straight).
pub(crate) fn open_link(ep: &str) -> Result<Cdp> {
    #[cfg(unix)]
    if std::env::var("OXIDIVE_LINK").as_deref() != Ok("direct") {
        let sock = crate::chrome_hold::socket_path();
        crate::chrome_hold::ensure_running(&sock)?;
        return Cdp::via_holder(&sock, ep);
    }
    Cdp::connect(ep)
}

/// Run `f` on the link to `app` (a Chromium browser), connecting the
/// first time. A broken link is dropped and made again once.
pub fn with_link<T>(app: &str, mut f: impl FnMut(&mut Cdp) -> Result<T>) -> Result<T> {
    let mut g = LINK.lock().map_err(|_| anyhow!("Chrome link lock"))?;
    for attempt in 0..2 {
        if g.is_none() {
            if let Ok(f) = FAILED_AT.lock()
                && let Some((at, why)) = f.as_ref()
                && at.elapsed() < RETRY_AFTER
            {
                bail!("{why}");
            }
            // No DevToolsActivePort is cheap to find out: no wait for that.
            let ep = endpoint_for(app)?;
            match open_link(&ep) {
                Ok(c) => *g = Some(c),
                Err(e) => {
                    // Still asking: the next call looks again (cheap).
                    if !format!("{e:#}").contains(PENDING)
                        && let Ok(mut f) = FAILED_AT.lock()
                    {
                        *f = Some((Instant::now(), format!("{e:#}")));
                    }
                    return Err(e);
                }
            }
        }
        let Some(c) = g.as_mut() else { continue };
        match f(c) {
            Ok(v) => return Ok(v),
            Err(e) => {
                let broken = format!("{e:#}");
                let dead = broken.contains("Chrome link") || broken.contains("closed the link") || broken.contains("send ");
                if dead && attempt == 0 {
                    *g = None;
                    continue;
                }
                return Err(e);
            }
        }
    }
    Err(anyhow!("Chrome link failed"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tool_line_lists_inputs_and_flags() {
        let t = WebTool {
            name: "add_to_cart".into(),
            description: "Add a product   to the cart".into(),
            input_schema: json!({"type": "object", "properties": {"id": {"type": "string", "description": "product id"}, "qty": {"type": "number"}, "size": {"type": "string", "enum": ["S", "M"]}}, "required": ["id"]}),
            frame_id: "F".into(),
            read_only: false,
            consequential: true,
            untrusted: false,
            autosubmit: false,
        };
        let l = t.line();
        assert!(l.starts_with("add_to_cart: Add a product to the cart [asks the user]"), "{l}");
        assert!(l.contains("id: string = product id"), "{l}");
        assert!(l.contains("qty?: number"), "{l}");
        assert!(l.contains("size?: string (S|M)"), "{l}");
    }

    #[test]
    fn output_text_reads_mcp_content() {
        assert_eq!(output_text(&json!({"content": [{"type": "text", "text": "a"}, {"type": "text", "text": "b"}]})), "a\nb");
        assert_eq!(output_text(&json!("plain")), "plain");
        assert_eq!(output_text(&json!({"n": 1})), "{\"n\":1}");
    }

    #[test]
    fn chromium_names() {
        assert!(is_chromium("Google Chrome"));
        assert!(is_chromium("Brave Browser"));
        assert!(!is_chromium("Safari"));
        assert!(!is_chromium("Chrome Remote Desktop"));
        // What Chrome 159 on macOS calls itself to Accessibility.
        assert!(is_chromium("Chrome"));
        assert!(is_chromium("chrome"));
        assert!(is_chromium("Edge"));
        assert!(!is_chromium(""));
        assert!(!is_chromium("Safari"));
        assert_eq!(browser("Chrome").map(|b| b.0), Some("Google Chrome"));
        assert_eq!(browser("Chrome Beta").map(|b| b.0), Some("Google Chrome Beta"));
    }

    /// Chrome answers the handshake only once the user allows it: a wait
    /// longer than one read timeout must not end it.
    #[test]
    fn handshake_waits_for_allow() {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        std::thread::spawn(move || {
            let (s, _) = l.accept().unwrap();
            std::thread::sleep(Duration::from_millis(2500));
            let _ws = tungstenite::accept(s).unwrap();
            std::thread::sleep(Duration::from_millis(500));
        });
        let t = Instant::now();
        let ws = open_ws(&format!("ws://127.0.0.1:{port}/devtools/browser/x"));
        assert!(ws.is_ok(), "{:?}", ws.err());
        assert!(t.elapsed() >= Duration::from_secs(2));
    }

    #[test]
    fn endpoint_from_env() {
        // SAFETY: tests in this module do not read OXIDIVE_CDP concurrently.
        unsafe { std::env::set_var("OXIDIVE_CDP", "ws://127.0.0.1:1/devtools/browser/x") };
        assert_eq!(endpoint_for("Google Chrome").unwrap(), "ws://127.0.0.1:1/devtools/browser/x");
        unsafe { std::env::remove_var("OXIDIVE_CDP") };
    }
}
