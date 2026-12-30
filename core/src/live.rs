//! A Gemini Live session over its raw WebSocket protocol, and a local
//! stand-in server that speaks enough of it to test the loop without Google.
//!
//! Reads poll with a short timeout so a stop from the user is noticed while
//! the model is still thinking.
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail};
use base64::Engine as _;
use serde_json::{Value, json};
use tungstenite::stream::MaybeTlsStream;
use tungstenite::{Message, WebSocket};

pub const GOOGLE_WS: &str = "wss://generativelanguage.googleapis.com/ws/google.ai.generativelanguage.v1beta.GenerativeService.BidiGenerateContent";

#[derive(Debug, Clone, PartialEq)]
pub struct FnCall {
    pub id: String,
    pub name: String,
    pub args: Value,
}

#[derive(Debug, PartialEq)]
pub enum Event {
    /// One or more actions, to run in order.
    Calls(Vec<FnCall>),
    /// What the model said aloud, as text.
    Said(String),
    /// The model's voice: base64 PCM16 mono at 24 kHz.
    Audio(String),
    /// What the user said, when the task is spoken straight to the planner.
    Heard(String),
    TurnComplete,
    /// Calls the server took back (the user went on speaking), by id.
    Cancelled(Vec<String>),
    /// The server will close the connection soon.
    GoAway,
    Closed,
    /// The caller asked to stop waiting.
    Interrupted,
}

pub struct Live {
    ws: WebSocket<MaybeTlsStream<TcpStream>>,
    /// The latest token to resume this session on a new connection.
    pub handle: Option<String>,
}

const POLL: Duration = Duration::from_millis(100);

fn set_read_timeout(s: &MaybeTlsStream<TcpStream>, d: Duration) {
    // Writes get a bound too: on a connection that died without closing, a
    // screenshot frame filled the send buffer and the write waited forever
    // (a task sat on "Looking at the screen" for minutes).
    let tcp = match s {
        MaybeTlsStream::Plain(t) => Some(t),
        #[cfg(target_os = "macos")]
        MaybeTlsStream::NativeTls(t) => Some(t.get_ref()),
        _ => None,
    };
    if let Some(t) = tcp {
        let _ = t.set_read_timeout(Some(d));
        let _ = t.set_write_timeout(Some(Duration::from_secs(10)));
    }
}

/// Test builds: OXIDIVE_TRACE_LIVE=<file> notes what went over the planner's
/// connection and when, without sound, pictures or the key.
#[cfg(not(debug_assertions))]
fn trace(_: &str, _: &Value) {}
#[cfg(debug_assertions)]
fn trace(way: &str, v: &Value) {
    use std::io::Write as _;
    let Ok(path) = std::env::var("OXIDIVE_TRACE_LIVE") else { return };
    fn small(v: &Value) -> Value {
        match v {
            Value::String(s) if s.len() > 300 => json!(format!("<{}>", s.len())),
            Value::Array(a) => a.iter().map(small).collect(),
            Value::Object(o) => o.iter().map(|(k, v)| (k.clone(), small(v))).collect::<serde_json::Map<_, _>>().into(),
            v => v.clone(),
        }
    }
    let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0);
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(f, "{}", json!({"t": at, way: small(v)}));
    }
}

/// The setup message: model, voice-only replies with a transcript, tools,
/// resumable session, and a sliding context window for long tasks.
/// `language` is what the user speaks (BCP 47, or empty): without the hint
/// a short Vietnamese request was written down as Chinese.
pub fn setup_message(model: &str, system: &str, declarations: Value, resume: Option<&str>, language: &str) -> Value {
    let mut resumption = json!({});
    if let Some(h) = resume {
        resumption["handle"] = json!(h);
    }
    json!({"setup": {
        "model": format!("models/{}", model.trim_start_matches("models/")),
        "generationConfig": {"responseModalities": ["AUDIO"]},
        "outputAudioTranscription": {},
        "inputAudioTranscription": hint(language),
        "systemInstruction": {"parts": [{"text": system}]},
        "tools": [{"functionDeclarations": declarations}],
        "sessionResumption": resumption,
        "contextWindowCompression": {"slidingWindow": {}},
    }})
}

/// Transcription settings with the user's language, and English for the
/// commands and names said in it.
pub fn hint(language: &str) -> Value {
    // To compare settings on the same recordings; not in release builds.
    #[cfg(debug_assertions)]
    if let Ok(c) = std::env::var("OXIDIVE_LANGUAGE_CODES") {
        return if c == "none" { json!({}) } else { json!({"languageCodes": c.split(',').collect::<Vec<_>>()}) };
    }
    if language.is_empty() {
        return json!({});
    }
    let mut codes = vec![language];
    if !language.starts_with("en") {
        codes.push("en-US");
    }
    json!({"languageCodes": codes})
}

/// Turn one server message into events (a message can carry several).
pub fn parse_server(v: &Value) -> Vec<Event> {
    let mut out = Vec::new();
    if let Some(calls) = v["toolCall"]["functionCalls"].as_array() {
        let calls: Vec<FnCall> = calls
            .iter()
            .map(|c| FnCall {
                id: c["id"].as_str().unwrap_or("").to_string(),
                name: c["name"].as_str().unwrap_or("").to_string(),
                args: c["args"].clone(),
            })
            .collect();
        if !calls.is_empty() {
            out.push(Event::Calls(calls));
        }
    }
    if let Some(ids) = v["toolCallCancellation"]["ids"].as_array() {
        out.push(Event::Cancelled(ids.iter().filter_map(|i| i.as_str().map(str::to_string)).collect()));
    }
    let sc = &v["serverContent"];
    if let Some(parts) = sc["modelTurn"]["parts"].as_array() {
        for p in parts {
            let d = &p["inlineData"];
            if d["mimeType"].as_str().is_some_and(|m| m.starts_with("audio/pcm")) {
                if let Some(data) = d["data"].as_str() {
                    out.push(Event::Audio(data.to_string()));
                }
            }
        }
    }
    if let Some(t) = sc["inputTranscription"]["text"].as_str() {
        if !t.is_empty() {
            out.push(Event::Heard(t.to_string()));
        }
    }
    if let Some(t) = sc["outputTranscription"]["text"].as_str() {
        if !t.is_empty() {
            out.push(Event::Said(t.to_string()));
        }
    }
    if sc["turnComplete"].as_bool() == Some(true) {
        out.push(Event::TurnComplete);
    }
    if v.get("goAway").is_some() {
        out.push(Event::GoAway);
    }
    out
}

/// A new resumption token, if this message carries one.
pub fn parse_handle(v: &Value) -> Option<String> {
    let u = &v["sessionResumptionUpdate"];
    if u["resumable"].as_bool() == Some(false) {
        return None;
    }
    u["newHandle"].as_str().filter(|h| !h.is_empty()).map(str::to_string)
}

fn is_timeout(e: &tungstenite::Error) -> bool {
    matches!(e, tungstenite::Error::Io(io) if matches!(io.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut))
}

/// A planner conversation, whatever carries it: Gemini Live over a
/// WebSocket, or any OpenAI-compatible chat API over HTTP.
pub trait Session: Send {
    fn send_frame(&mut self, jpeg: &[u8]) -> Result<()>;
    fn send_text(&mut self, text: &str) -> Result<()>;
    fn send_results(&mut self, results: &[(FnCall, Value)], jpeg: Option<&[u8]>) -> Result<()>;
    /// Something the model should know that is no turn of its own: it must
    /// not answer yet. With `jpeg`, the screen as it is now.
    fn send_context(&mut self, text: &str, jpeg: Option<&[u8]>) -> Result<()> {
        if let Some(j) = jpeg {
            self.send_frame(j)?;
        }
        self.send_text(text)
    }
    /// Whether a turn can go with text only, no screenshot (the text lane).
    fn text_turns(&self) -> bool {
        false
    }
    /// The results and a text, without a screenshot, as the next turn.
    fn send_results_text(&mut self, _results: &[(FnCall, Value)], _text: &str) -> Result<()> {
        anyhow::bail!("this planner takes a screenshot every turn")
    }
    /// The spoken task, streamed as it is said. Planners without audio
    /// input cannot take a spoken task.
    fn send_audio(&mut self, _data: &str) -> Result<()> {
        anyhow::bail!("this planner cannot listen: pick Gemini Live, or speech to text")
    }
    fn end_audio(&mut self) -> Result<()> {
        Ok(())
    }
    /// The task's notebook as it is now. Sessions that cut their own
    /// history put it where the cut was.
    fn set_notebook(&mut self, _text: &str) {}
    /// Whether the other side drops or shortens old turns without saying
    /// so: the notebook is then repeated now and then.
    fn forgets_unseen(&self) -> bool {
        false
    }
    /// Think harder (or less) from the next turn on: a reasoning effort
    /// such as "high". Planners without an effort setting keep theirs and
    /// return false.
    fn set_reasoning(&mut self, _effort: &str) -> bool {
        false
    }
    fn next_events(&mut self, limit: Duration, cancel: &dyn Fn() -> bool) -> Result<Vec<Event>>;
    /// Whether a session opened ahead can still be used.
    fn alive(&mut self) -> bool {
        true
    }
    /// Whether an answer under way can be given up at no cost to the
    /// conversation (`give_up`). Without it, the answer is waited for.
    fn can_give_up(&self) -> bool {
        false
    }
    /// Give up the answer under way, because the user said something: it is
    /// never returned, and the next turn can be sent at once. The model still
    /// knows everything it was sent.
    fn give_up(&mut self) -> Result<()> {
        Ok(())
    }
    /// Whatever the model sent in the next moment (at most one read, about
    /// 0.1 s), without waiting for more: the user's words as they are heard.
    fn poll_events(&mut self) -> Result<Vec<Event>> {
        Ok(Vec::new())
    }
    /// Everything that is already here, without waiting (about 1 ms): used
    /// while the user is still speaking.
    fn arrived(&mut self) -> Result<Vec<Event>> {
        Ok(Vec::new())
    }
    /// The exact model that answers, when the planner itself reports it.
    fn model(&self) -> Option<String> {
        None
    }
    /// Said to a connection that replaces a silent one: its first answer is
    /// waited for in full.
    fn take_your_time(&mut self) {}
    /// A token to resume the conversation on a new connection, if any.
    fn handle(&self) -> Option<String>;
    fn close(self: Box<Self>);
}

impl Session for Live {
    fn send_frame(&mut self, jpeg: &[u8]) -> Result<()> {
        Live::send_frame(self, jpeg)
    }
    fn send_text(&mut self, text: &str) -> Result<()> {
        Live::send_text(self, text)
    }
    fn send_context(&mut self, text: &str, jpeg: Option<&[u8]>) -> Result<()> {
        let (text, _) = crate::redact::text(text);
        let mut parts = Vec::new();
        if let Some(j) = jpeg {
            parts.push(json!({"inlineData": {"mimeType": "image/jpeg", "data": base64::engine::general_purpose::STANDARD.encode(j)}}));
        }
        parts.push(json!({"text": text}));
        self.send(&json!({"clientContent": {"turns": [{"role": "user", "parts": parts}], "turnComplete": false}}))
    }
    fn send_results(&mut self, results: &[(FnCall, Value)], jpeg: Option<&[u8]>) -> Result<()> {
        Live::send_results(self, results, jpeg)
    }
    fn send_audio(&mut self, data: &str) -> Result<()> {
        Live::send_audio(self, data)
    }
    fn end_audio(&mut self) -> Result<()> {
        Live::end_audio(self)
    }
    /// The server's sliding window.
    fn forgets_unseen(&self) -> bool {
        true
    }
    fn next_events(&mut self, limit: Duration, cancel: &dyn Fn() -> bool) -> Result<Vec<Event>> {
        Live::next_events(self, limit, cancel)
    }
    fn poll_events(&mut self) -> Result<Vec<Event>> {
        match self.read_json()? {
            Some(v) if v.get("__closed").is_none() => {
                if let Some(h) = parse_handle(&v) {
                    self.handle = Some(h);
                }
                Ok(parse_server(&v))
            }
            _ => Ok(Vec::new()),
        }
    }
    fn arrived(&mut self) -> Result<Vec<Event>> {
        let mut all = Vec::new();
        set_read_timeout(self.ws.get_ref(), Duration::from_millis(1));
        let r = loop {
            match self.read_json() {
                Ok(Some(v)) if v.get("__closed").is_some() => {
                    all.push(Event::Closed);
                    break Ok(());
                }
                Ok(Some(v)) => {
                    if let Some(h) = parse_handle(&v) {
                        self.handle = Some(h);
                    }
                    all.extend(parse_server(&v));
                }
                Ok(None) => break Ok(()),
                Err(e) => break Err(e),
            }
        };
        set_read_timeout(self.ws.get_ref(), POLL);
        r.map(|_| all)
    }
    fn handle(&self) -> Option<String> {
        self.handle.clone()
    }
    fn close(self: Box<Self>) {
        Live::close(*self)
    }
}

/// How long an address may take to answer, and the server to shake hands.
/// Without a bound a network that takes connections and says nothing (a
/// sign-in page, a router that lost its line) held hands-free voice for good.
const OPEN: Duration = Duration::from_secs(6);

#[cfg(target_os = "macos")]
pub(crate) fn open(req: impl tungstenite::client::IntoClientRequest) -> Result<(WebSocket<MaybeTlsStream<TcpStream>>, tungstenite::handshake::client::Response)> {
    use std::net::ToSocketAddrs;
    let req = req.into_client_request()?;
    let host = req.uri().host().unwrap_or("").trim_matches(['[', ']']).to_string();
    let port = req.uri().port_u16().unwrap_or(if req.uri().scheme_str() == Some("wss") { 443 } else { 80 });
    let start = Instant::now();
    let mut tcp = None;
    let mut why = "no address".to_string();
    for a in (host.as_str(), port).to_socket_addrs()? {
        let left = OPEN.saturating_sub(start.elapsed());
        if left.is_zero() {
            break;
        }
        match TcpStream::connect_timeout(&a, left.min(OPEN / 2)) {
            Ok(t) => {
                tcp = Some(t);
                break;
            }
            Err(e) => why = e.to_string(),
        }
    }
    let Some(tcp) = tcp else { bail!("{why}") };
    let _ = tcp.set_nodelay(true);
    let _ = tcp.set_read_timeout(Some(OPEN));
    let _ = tcp.set_write_timeout(Some(OPEN));
    let bounds = tcp.try_clone()?;
    let ws = tungstenite::client_tls(req, tcp).map_err(|e| match e {
        tungstenite::HandshakeError::Failure(f) => anyhow!("{f}"),
        tungstenite::HandshakeError::Interrupted(_) => anyhow!("timed out"),
    })?;
    // From here on the caller says how long a read may take.
    let _ = bounds.set_read_timeout(None);
    let _ = bounds.set_write_timeout(None);
    Ok(ws)
}

#[cfg(not(target_os = "macos"))]
pub(crate) fn open(req: impl tungstenite::client::IntoClientRequest) -> Result<(WebSocket<MaybeTlsStream<TcpStream>>, tungstenite::handshake::client::Response)> {
    Ok(tungstenite::connect(req)?)
}

/// The internet or the planner's server cannot be reached.
pub const NO_CONNECTION: &str = "No connection to the planner. Check the internet, then try again.";

/// What to tell the user when the planner failed in a way that trying again
/// cannot mend: signed out, a refused key, a limit used up. None for a
/// failure that may pass by itself.
pub fn needs_the_user(error: &str) -> Option<String> {
    let t = error.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| t.contains(w));
    let cli = if t.contains("codex") { Some(("Codex", "codex login")) } else if t.contains("claude code") { Some(("Claude Code", "claude")) } else { None };
    if let Some((name, _)) = cli.filter(|_| has(&["usage limit", "hit your limit", "limit reached", "rate limit", "quota", "credit balance"])) {
        return Some(format!("The limit of your {name} plan is used up. Try again later, or choose another planner in Settings."));
    }
    if let Some((name, run)) = cli.filter(|_| has(&["401", "unauthorized", "not logged in", "/login", "authenticat", "invalid api key", "token has expired"])) {
        return Some(format!("{name} is not signed in. Run {run} in Terminal and sign in, then try again."));
    }
    if has(&["is not installed", "not your claude plan", "refused the api key"]) {
        return Some(error.to_string());
    }
    if has(&["spending cap", "spend cap", "quota", "billing", "resource_exhausted"]) {
        return Some(if t.contains("quota is used up") { error.to_string() } else { "The planner's quota or spending cap is used up. Raise it with your provider, or choose another planner in Settings.".into() });
    }
    None
}

/// When a connection was opened. `Instant` stands still while the Mac sleeps,
/// so the clock on the wall counts as well.
#[derive(Clone, Copy, PartialEq)]
pub struct Opened(Instant, std::time::SystemTime);

impl Opened {
    pub fn now() -> Self {
        Self(Instant::now(), std::time::SystemTime::now())
    }

    #[cfg(test)]
    pub fn before_sleep(d: Duration) -> Self {
        Self(Instant::now(), std::time::SystemTime::now() - d)
    }

    pub fn within(&self, d: Duration) -> bool {
        self.0.elapsed() < d && self.1.elapsed().is_ok_and(|e| e < d)
    }
}

impl Live {
    /// Connect and finish setup. `url` is `GOOGLE_WS` or a local `ws://` stand-in.
    /// Connect, trying again after 1 s and 2 s when the network or the
    /// server fails; a refused key or a used-up quota is said plainly.
    pub fn connect(url: &str, key: Option<&str>, setup: &Value) -> Result<Self> {
        let mut last = None;
        for (i, wait) in [0u64, 1000, 2000].iter().enumerate() {
            if i > 0 {
                std::thread::sleep(Duration::from_millis(*wait));
            }
            match Self::connect_once(url, key, setup) {
                Ok(l) => return Ok(l),
                Err(e) => {
                    let t = e.to_string();
                    if t.contains("401") || t.contains("403") {
                        bail!("The planner refused the API key (401/403). Check the key in Settings > Planner.");
                    }
                    if t.to_lowercase().contains("api key") {
                        bail!("The planner refused the API key. Check the key in Settings > Planner.");
                    }
                    // Nobody answers: asking twice more only doubles the wait.
                    let slow = t.contains("timed out") || t.contains("temporarily unavailable");
                    // Nor does a used-up spending cap come back in a second.
                    let slow = slow || needs_the_user(&t).is_some();
                    last = Some(e);
                    if slow {
                        break;
                    }
                }
            }
        }
        let e = last.unwrap();
        if e.to_string().contains("429") {
            bail!("The planner's rate limit or quota is used up (429). Try again in a minute, or check your plan's quota.");
        }
        if e.to_string().starts_with("connect to the planner") {
            eprintln!("{e:#}");
            bail!(NO_CONNECTION);
        }
        Err(e)
    }

    fn connect_once(url: &str, key: Option<&str>, setup: &Value) -> Result<Self> {
        let full = match key {
            Some(k) => format!("{url}?key={k}"),
            None => url.to_string(),
        };
        // Never let the key reach an error message.
        let hide = |e: String| match key {
            Some(k) if !k.is_empty() => e.replace(k, "<key>"),
            _ => e,
        };
        let (ws, _) = open(&full).map_err(|e| anyhow!("connect to the planner: {}", hide(e.to_string())))?;
        set_read_timeout(ws.get_ref(), POLL);
        let mut live = Self { ws, handle: None };
        live.send(setup)?;
        let start = Instant::now();
        loop {
            if start.elapsed() > Duration::from_secs(20) {
                bail!("the planner did not finish setup in 20 s");
            }
            let Some(v) = live.read_json()? else { continue };
            if let Some(h) = parse_handle(&v) {
                live.handle = Some(h);
            }
            if v.get("setupComplete").is_some() {
                return Ok(live);
            }
            if let Some(e) = v.get("error") {
                bail!("setup refused: {e}");
            }
            if v.get("__closed").is_some() {
                let reason = v["reason"].as_str().unwrap_or("").trim().to_string();
                bail!("closed during setup{}", if reason.is_empty() { String::new() } else { format!(": {reason}") });
            }
        }
    }

    /// Send any client message (the voice lane uses this).
    pub fn send_raw(&mut self, v: &Value) -> Result<()> {
        self.send(v)
    }

    /// How long a read waits for something to arrive.
    pub fn patience(&self, d: Duration) {
        set_read_timeout(self.ws.get_ref(), d);
    }

    /// The next server message, `None` when nothing arrived within the poll
    /// interval; a closed connection comes back as `{"__closed": true}`.
    pub fn read_raw(&mut self) -> Result<Option<Value>> {
        self.read_json()
    }

    fn send(&mut self, v: &Value) -> Result<()> {
        trace("send", v);
        self.ws.send(Message::Text(v.to_string().into())).context("send to the planner")?;
        Ok(())
    }

    /// `None` when nothing arrived within the poll interval. A closed
    /// connection is reported as `{"__closed": true}`.
    fn read_json(&mut self) -> Result<Option<Value>> {
        let text = match self.ws.read() {
            Ok(Message::Text(t)) => t.to_string(),
            // Google sends its JSON in binary frames.
            Ok(Message::Binary(b)) => String::from_utf8_lossy(&b).into_owned(),
            Ok(Message::Close(frame)) => {
                let reason = frame.map(|f| format!("{} {}", u16::from(f.code), f.reason)).unwrap_or_default();
                return Ok(Some(json!({"__closed": true, "reason": reason})));
            }
            Ok(_) => return Ok(None),
            Err(e) if is_timeout(&e) => return Ok(None),
            Err(tungstenite::Error::ConnectionClosed | tungstenite::Error::AlreadyClosed) => return Ok(Some(json!({"__closed": true}))),
            Err(tungstenite::Error::Io(_)) => return Ok(Some(json!({"__closed": true}))),
            Err(e) => return Err(anyhow!("read from the planner: {e}")),
        };
        let v: Value = serde_json::from_str(&text).context("planner sent non-JSON")?;
        trace("recv", &v);
        Ok(Some(v))
    }

    /// Block until the model does something we act on, `cancel` returns
    /// true, or `limit` passes (an error: the model went silent).
    pub fn next_events(&mut self, limit: Duration, cancel: &dyn Fn() -> bool) -> Result<Vec<Event>> {
        let start = Instant::now();
        loop {
            if cancel() {
                return Ok(vec![Event::Interrupted]);
            }
            if start.elapsed() > limit {
                bail!("the planner sent nothing for {} s", limit.as_secs());
            }
            let Some(v) = self.read_json()? else { continue };
            if v.get("__closed").is_some() {
                // A used-up spending cap closes the session with its reason.
                if let Some(m) = v["reason"].as_str().and_then(needs_the_user) {
                    bail!(m);
                }
                return Ok(vec![Event::Closed]);
            }
            if let Some(h) = parse_handle(&v) {
                self.handle = Some(h);
            }
            let ev = parse_server(&v);
            if !ev.is_empty() {
                return Ok(ev);
            }
        }
    }

    pub fn send_frame(&mut self, jpeg: &[u8]) -> Result<()> {
        let data = base64::engine::general_purpose::STANDARD.encode(jpeg);
        self.send(&json!({"realtimeInput": {"video": {"data": data, "mimeType": "image/jpeg"}}}))
    }

    pub fn send_text(&mut self, text: &str) -> Result<()> {
        let (text, _) = crate::redact::text(text);
        self.send(&json!({"realtimeInput": {"text": text}}))
    }

    /// The user's voice, base64 PCM16 mono 16 kHz; `end` flushes it so the
    /// model answers without waiting for more silence.
    pub fn send_audio(&mut self, data: &str) -> Result<()> {
        self.send(&json!({"realtimeInput": {"audio": {"data": data, "mimeType": "audio/pcm;rate=16000"}}}))
    }

    pub fn end_audio(&mut self) -> Result<()> {
        self.send(&json!({"realtimeInput": {"audioStreamEnd": true}}))
    }

    /// Answer tool calls. With `jpeg`, the new screen rides inside the first
    /// answer, where the model reads it together with the result.
    pub fn send_results(&mut self, results: &[(FnCall, Value)], jpeg: Option<&[u8]>) -> Result<()> {
        let mut rs: Vec<Value> = results.iter().map(|(c, r)| json!({"id": c.id, "name": c.name, "response": r})).collect();
        for r in rs.iter_mut() {
            crate::redact::value(&mut r["response"]);
        }
        if let (Some(j), Some(first)) = (jpeg, rs.first_mut()) {
            let data = base64::engine::general_purpose::STANDARD.encode(j);
            first["parts"] = json!([{"inlineData": {"mimeType": "image/jpeg", "data": data}}]);
        }
        self.send(&json!({"toolResponse": {"functionResponses": rs}}))
    }

    pub fn close(mut self) {
        let _ = self.ws.close(None);
    }
}

/// One model turn of the stand-in: the calls it makes, or `close` to drop
/// the connection instead of answering (to test reconnecting). `Heard` is the
/// transcript of the user's voice; it goes out before the turn after it.
#[derive(Clone)]
pub enum Turn {
    Heard(String),
    /// Words, and the end of the turn.
    Said(String),
    Calls(Vec<(String, Value)>),
    Close,
}

pub fn calls(list: &[(&str, Value)]) -> Turn {
    Turn::Calls(list.iter().map(|(n, a)| (n.to_string(), a.clone())).collect())
}

/// Local stand-in for Gemini Live. After setup it answers each text or tool
/// response with the next turn of `script`; once the script is used up it
/// only ends turns. It accepts new connections, so a closed session can be
/// resumed. Everything it receives is kept in `received`. It takes no more
/// connections once this is dropped; the ones it has go on to their end.
pub struct MockServer {
    pub url: String,
    pub received: Arc<Mutex<Vec<Value>>>,
    over: Arc<std::sync::atomic::AtomicBool>,
}

impl Drop for MockServer {
    fn drop(&mut self) {
        self.over.store(true, std::sync::atomic::Ordering::SeqCst);
        // It waits for a connection: this one lets it see that it is over.
        let _ = TcpStream::connect(self.url.trim_start_matches("ws://"));
    }
}

/// A recorded run as a planner script: the steps that worked, one per turn,
/// then its done. Replaying it needs no model; each step still goes through
/// name resolution, the safety gate and the settle wait.
pub fn replay_script(jsonl: &str) -> Result<(String, Vec<Turn>)> {
    let mut task = String::new();
    let mut turns = Vec::new();
    let mut summary = None;
    let mut last_app = String::new();
    for line in jsonl.lines() {
        let Ok(v) = serde_json::from_str::<Value>(line) else { continue };
        match v["ev"].as_str() {
            Some("task") => task = v["task"].as_str().unwrap_or("").to_string(),
            Some("step") => {
                let e = &v["entry"];
                let action = e["action"].as_str().unwrap_or("");
                let ok = e["result"]["ok"].as_bool().unwrap_or(false) && e.get("refused").is_none();
                match action {
                    "done" => summary = e["args"]["summary"].as_str().map(str::to_string),
                    "wait" | "ask_user" | "" => {}
                    _ if ok => {
                        // Bring the step's app forward first when it changes.
                        let app = e["app"].as_str().unwrap_or("");
                        if !app.is_empty() && app != last_app && action != "open_app" {
                            turns.push(Turn::Calls(vec![("open_app".into(), serde_json::json!({"name": app}))]));
                        }
                        last_app = if action == "open_app" { e["args"]["name"].as_str().unwrap_or("").to_string() } else if app.is_empty() { last_app } else { app.to_string() };
                        turns.push(Turn::Calls(vec![(action.to_string(), e["args"].clone())]));
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }
    if turns.is_empty() {
        anyhow::bail!("that run has no steps to replay");
    }
    let summary = summary.unwrap_or_else(|| format!("Replayed: {task}"));
    turns.push(Turn::Calls(vec![("done".into(), serde_json::json!({"summary": summary}))]));
    Ok((task, turns))
}

pub fn mock_server(script: Vec<Turn>, think: Duration) -> Result<MockServer> {
    mock_server_with(script, think, "")
}

/// With `second`, what a separate transcription of the same audio gives.
pub fn mock_server_with(script: Vec<Turn>, think: Duration, second: &str) -> Result<MockServer> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let addr = listener.local_addr()?;
    let received = Arc::new(Mutex::new(Vec::new()));
    let rec = received.clone();
    // (turns given, calls made): shared, because a spoken task has a second
    // connection open for the transcript.
    let at = Arc::new(Mutex::new((0usize, 0usize)));
    let (script, second) = (Arc::new(script), second.to_string());
    let over = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let ends = over.clone();
    std::thread::spawn(move || {
        for (conn, stream) in listener.incoming().enumerate() {
            let Ok(stream) = stream else { return };
            if ends.load(std::sync::atomic::Ordering::SeqCst) {
                return;
            }
            let (rec, at, script, second) = (rec.clone(), at.clone(), script.clone(), second.clone());
            std::thread::spawn(move || {
                let Ok(ws) = tungstenite::accept(stream) else { return };
                mock_talk(ws, conn + 1, &rec, &at, &script, think, &second);
            });
        }
    });
    Ok(MockServer { url: format!("ws://{addr}"), received, over })
}

fn mock_talk(mut ws: WebSocket<TcpStream>, conn: usize, rec: &Mutex<Vec<Value>>, at: &Mutex<(usize, usize)>, script: &[Turn], think: Duration, second: &str) {
    let heard = |t: &str| Message::Text(json!({"serverContent": {"inputTranscription": {"text": t}}}).to_string().into());
    let over = || Message::Text(json!({"serverContent": {"turnComplete": true}}).to_string().into());
    let mut transcribes = false;
    while let Ok(msg) = ws.read() {
        let Message::Text(t) = msg else { continue };
        let Ok(v) = serde_json::from_str::<Value>(&t) else { continue };
        if let Some(s) = v.get("setup") {
            transcribes = s["model"].as_str().is_some_and(|m| m.contains("transcribe"));
        }
        // What the transcription is sent is not the planner's.
        if !transcribes && let Ok(mut r) = rec.lock() {
            r.push(v.clone());
        }
        if v.get("setup").is_some() {
            let _ = ws.send(Message::Binary(json!({"setupComplete": {}}).to_string().into_bytes().into()));
            let upd = json!({"sessionResumptionUpdate": {"newHandle": format!("handle-{conn}"), "resumable": true}});
            let _ = ws.send(Message::Text(upd.to_string().into()));
            continue;
        }
        let input = &v["realtimeInput"];
        if transcribes {
            if input.get("activityEnd").is_some() {
                if !second.is_empty() {
                    let _ = ws.send(heard(second));
                }
                let _ = ws.send(over());
            }
            continue;
        }
        let spoke = input.get("audioStreamEnd").is_some() || input.get("activityEnd").is_some();
        if !(spoke || input["text"].is_string() || v.get("toolResponse").is_some()) {
            continue;
        }
        std::thread::sleep(think);
        let Ok(mut g) = at.lock() else { return };
        if let Some(Turn::Heard(t)) = script.get(g.0) {
            g.0 += 1;
            let _ = ws.send(heard(t));
        }
        match script.get(g.0) {
            None | Some(Turn::Heard(_)) => {
                let _ = ws.send(over());
            }
            Some(Turn::Said(t)) => {
                g.0 += 1;
                let _ = ws.send(Message::Text(json!({"serverContent": {"outputTranscription": {"text": t}}}).to_string().into()));
                let _ = ws.send(over());
            }
            Some(Turn::Close) => {
                g.0 += 1;
                let _ = ws.close(None);
                let _ = ws.flush();
                break;
            }
            Some(Turn::Calls(list)) => {
                g.0 += 1;
                let calls: Vec<Value> = list
                    .iter()
                    .map(|(name, args)| {
                        g.1 += 1;
                        json!({"id": format!("call-{}", g.1), "name": name, "args": args})
                    })
                    .collect();
                let _ = ws.send(Message::Binary(json!({"toolCall": {"functionCalls": calls}}).to_string().into_bytes().into()));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_only_the_user_can_mend_is_told_apart() {
        for (error, says) in [
            ("Codex: unexpected status 401 Unauthorized: Missing bearer", "codex login"),
            ("Claude Code: Not logged in · Please run /login", "Run claude in"),
            ("Codex: You've hit your usage limit", "Codex plan is used up"),
            ("closed during setup: 1011 Your project has exceeded its monthly spending cap", "spending cap is used up"),
            ("The planner refused the API key (401/403). Check the key in Settings > Planner.", "Check the key"),
        ] {
            assert!(needs_the_user(error).is_some_and(|m| m.contains(says)), "{error}");
        }
        for error in ["Codex: stream disconnected", "Claude Code sent nothing for 45 s", NO_CONNECTION, "closed during setup: 1011 internal error"] {
            assert_eq!(needs_the_user(error), None, "{error}");
        }
    }

    #[test]
    fn replay_keeps_only_the_steps_that_worked() {
        let log = r#"{"ev":"task","task":"Open Wi-Fi"}
{"ev":"step","entry":{"action":"click","args":{"label":"Nope"},"refused":"x","result":{"ok":false}}}
{"ev":"step","entry":{"action":"wait","args":{},"result":{"ok":true}}}
{"ev":"step","entry":{"action":"click","app":"System Settings","args":{"label":"Wi-Fi","x":1,"y":2},"result":{"ok":true}}}
{"ev":"step","entry":{"action":"done","args":{"summary":"Wi-Fi is open"},"result":{"ok":true}}}"#;
        let (task, turns) = replay_script(log).unwrap();
        assert_eq!(task, "Open Wi-Fi");
        assert_eq!(turns.len(), 3);
        assert!(matches!(&turns[0], Turn::Calls(c) if c[0].0 == "open_app" && c[0].1["name"] == "System Settings"));
        assert!(matches!(&turns[1], Turn::Calls(c) if c[0].0 == "click" && c[0].1["label"] == "Wi-Fi"));
        assert!(matches!(&turns[2], Turn::Calls(c) if c[0].0 == "done" && c[0].1["summary"] == "Wi-Fi is open"));
        assert!(replay_script(r#"{"ev":"task","task":"x"}"#).is_err());
    }

    const NEVER: &dyn Fn() -> bool = &|| false;

    #[test]
    fn one_message_can_carry_calls_speech_and_turn_end() {
        let v = json!({
            "toolCall": {"functionCalls": [{"id": "a", "name": "click", "args": {"x": 1}}, {"id": "b", "name": "done", "args": {}}]},
            "serverContent": {"outputTranscription": {"text": "ok"}, "turnComplete": true},
        });
        let ev = parse_server(&v);
        assert_eq!(ev.len(), 3);
        let Event::Calls(c) = &ev[0] else { panic!("calls first") };
        assert_eq!((c.len(), c[0].name.as_str(), c[1].id.as_str()), (2, "click", "b"));
        assert_eq!(ev[1], Event::Said("ok".into()));
        assert_eq!(ev[2], Event::TurnComplete);
    }

    #[test]
    fn audio_is_its_own_event() {
        let v = json!({"serverContent": {"modelTurn": {"parts": [{"inlineData": {"mimeType": "audio/pcm;rate=24000", "data": "AAAA"}}]}}});
        assert_eq!(parse_server(&v), vec![Event::Audio("AAAA".into())]);
        assert_eq!(parse_server(&json!({"goAway": {"timeLeft": "5s"}})), vec![Event::GoAway]);
    }

    /// Hundreds of tests each start one: those that never ended used up all
    /// the threads a test machine has.
    #[test]
    fn a_stand_in_server_ends_when_it_is_dropped() {
        let m = mock_server(vec![], Duration::ZERO).unwrap();
        let at = m.url.trim_start_matches("ws://").to_string();
        assert!(TcpStream::connect(&at).is_ok());
        drop(m);
        let gone = (0..100).any(|_| {
            std::thread::sleep(Duration::from_millis(10));
            TcpStream::connect(&at).is_err()
        });
        assert!(gone, "it still takes connections");
    }

    #[test]
    fn resumption_handles_are_read_only_when_resumable() {
        assert_eq!(parse_handle(&json!({"sessionResumptionUpdate": {"newHandle": "h", "resumable": true}})), Some("h".into()));
        assert_eq!(parse_handle(&json!({"sessionResumptionUpdate": {"newHandle": "h", "resumable": false}})), None);
        assert_eq!(parse_handle(&json!({"other": 1})), None);
    }

    #[test]
    fn setup_names_the_model_once_and_carries_the_handle() {
        let a = setup_message("gemini-3.8-live", "s", json!([]), None, "");
        let b = setup_message("models/gemini-3.8-live", "s", json!([]), None, "");
        assert_eq!(a["setup"]["model"], "models/gemini-3.8-live");
        assert_eq!(a, b);
        assert!(a["setup"]["sessionResumption"].get("handle").is_none());
        let r = setup_message("m", "s", json!([]), Some("tok"), "");
        assert_eq!(r["setup"]["sessionResumption"]["handle"], "tok");
    }

    #[test]
    fn a_session_against_the_stand_in_runs_its_script_then_ends() {
        let script = vec![calls(&[("click", json!({"x": 5}))]), calls(&[("done", json!({}))])];
        let m = mock_server(script, Duration::from_millis(1)).unwrap();
        let mut live = Live::connect(&m.url, None, &setup_message("m", "s", json!([]), None, "")).unwrap();
        live.send_frame(&[0xFF, 0xD8]).unwrap(); // a frame alone asks nothing
        live.send_text("go").unwrap();
        let ev = live.next_events(Duration::from_secs(5), NEVER).unwrap();
        let Event::Calls(c) = &ev[0] else { panic!("expected calls, got {ev:?}") };
        assert_eq!(c[0].args["x"], 5);
        assert_eq!(live.handle.as_deref(), Some("handle-1"));
        live.send_results(&[(c[0].clone(), json!({"ok": true}))], Some(&[1, 2, 3])).unwrap();
        let ev = live.next_events(Duration::from_secs(5), NEVER).unwrap();
        let Event::Calls(c) = &ev[0] else { panic!("expected done, got {ev:?}") };
        assert_eq!(c[0].name, "done");
        live.send_results(&[(c[0].clone(), json!({}))], None).unwrap();
        assert_eq!(live.next_events(Duration::from_secs(5), NEVER).unwrap(), vec![Event::TurnComplete]);
    }

    /// A network that takes the connection and never answers.
    #[test]
    #[cfg(target_os = "macos")]
    fn a_silent_network_is_given_up_on() {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let t = Instant::now();
        let e = Live::connect(&format!("ws://{}", l.local_addr().unwrap()), None, &json!({})).err().unwrap();
        assert!(t.elapsed() < Duration::from_secs(9), "{:?}", t.elapsed());
        assert!(e.to_string().contains("Check the internet"), "{e}");
    }

    #[test]
    fn waiting_can_be_cancelled_and_a_dropped_connection_is_seen() {
        let m = mock_server(vec![Turn::Close], Duration::from_millis(300)).unwrap();
        let mut live = Live::connect(&m.url, None, &setup_message("m", "s", json!([]), None, "")).unwrap();
        live.send_text("go").unwrap();
        assert_eq!(live.next_events(Duration::from_secs(5), &|| true).unwrap(), vec![Event::Interrupted]);
        assert_eq!(live.next_events(Duration::from_secs(5), NEVER).unwrap(), vec![Event::Closed]);
    }
}
