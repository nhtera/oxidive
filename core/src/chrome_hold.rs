//! The link holder: one small resident process (`oxidive-core web-link`)
//! that keeps the only DevTools connection to the user's Chrome and shares
//! it with every task, `oxidive-core web` call and bench check.
//!
//! Chrome asks the user to allow each new DevTools connection, so without
//! this every new process would ask again. The holder is started the first
//! time something needs the link and outlives core restarts. It keeps an
//! allowed link for as long as Chrome runs, and exits after a while with no
//! link and no client (2 h, `OXIDIVE_LINK_IDLE` seconds). Chrome so asks
//! once per Chrome session.
//!
//! Clients talk to it over a Unix socket only the user can open, one JSON
//! message per line: first `{"hello": {"endpoint": "ws://…"}}`, answered
//! with `{"hello": "ok"}` once Chrome allowed the link (or an error), then
//! plain CDP messages both ways. The holder renumbers command ids, sends
//! each session's events to the client that attached it, and detaches a
//! client's sessions when it goes away.
use std::collections::{HashMap, HashSet};
use std::io::{ErrorKind, Read, Write};
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::net::TcpStream;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use serde_json::{Value, json};
use tungstenite::stream::MaybeTlsStream;
use tungstenite::protocol::Role;
use tungstenite::{Message, WebSocket};

/// Where the holder listens: `OXIDIVE_LINK_SOCK`, else Oxidive's support
/// folder.
pub fn socket_path() -> PathBuf {
    if let Some(p) = std::env::var_os("OXIDIVE_LINK_SOCK") {
        return PathBuf::from(p);
    }
    let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
    if cfg!(target_os = "macos") { home.join("Library/Application Support/Oxidive/chrome-link-3.sock") } else { home.join(".local/state/oxidive/chrome-link-3.sock") }
}

/// Read a line with a short timeout, keeping partial lines.
pub(crate) struct LineConn {
    stream: UnixStream,
    buf: Vec<u8>,
}

impl LineConn {
    pub(crate) fn new(stream: UnixStream) -> Self {
        Self { stream, buf: Vec::new() }
    }

    pub(crate) fn send(&mut self, v: &Value) -> std::io::Result<()> {
        let mut line = v.to_string();
        line.push('\n');
        self.stream.write_all(line.as_bytes())
    }

    /// The next whole line, waiting at most `wait`. Err when the other side
    /// closed.
    pub(crate) fn read(&mut self, wait: Duration) -> std::io::Result<Option<Value>> {
        loop {
            if let Some(i) = self.buf.iter().position(|&b| b == b'\n') {
                let line: Vec<u8> = self.buf.drain(..=i).collect();
                return Ok(serde_json::from_slice(&line).ok());
            }
            let _ = self.stream.set_read_timeout(Some(wait.max(Duration::from_millis(1))));
            let mut chunk = [0u8; 65536];
            match self.stream.read(&mut chunk) {
                Ok(0) => return Err(std::io::Error::new(ErrorKind::UnexpectedEof, "closed")),
                Ok(n) => self.buf.extend_from_slice(&chunk[..n]),
                Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => return Ok(None),
                Err(e) => return Err(e),
            }
        }
    }
}

enum Msg {
    Line(u64, Value),
    Gone(u64),
    Chrome(String, Value),
    ChromeGone(String),
    /// A link Chrome allowed (or the reason it did not).
    Up(String, std::result::Result<WebSocket<MaybeTlsStream<TcpStream>>, String>),
}

/// How long one connection waits for the user to answer Chrome's prompt.
/// It runs on its own thread: tasks never wait on it, and an Allow given
/// late still makes the link.
const ASK_WAIT: Duration = Duration::from_secs(60 * 60);

struct Client {
    out: UnixStream,
    endpoint: Option<String>,
    sessions: HashSet<String>,
}

fn send_line(s: &mut UnixStream, v: &Value) -> std::io::Result<()> {
    let mut line = v.to_string();
    line.push('\n');
    s.write_all(line.as_bytes())
}

/// Connect to Chrome and start a thread that reads it. The returned
/// socket writes to Chrome; reads come on the channel. Nothing polls.
fn open_up(ep: &str, tx: &Sender<Msg>) -> Result<WebSocket<MaybeTlsStream<TcpStream>>> {
    let ws = crate::chrome::open_ws_within(ep, ASK_WAIT)?;
    let MaybeTlsStream::Plain(tcp) = ws.get_ref() else { anyhow::bail!("not a plain socket") };
    let reader_tcp = tcp.try_clone()?;
    let _ = reader_tcp.set_read_timeout(None);
    let writer_tcp = tcp.try_clone()?;
    let _ = writer_tcp.set_write_timeout(Some(Duration::from_secs(5)));
    // The handshake is done: two plain framers on the same connection, one
    // that only reads and one that only writes.
    let mut reader = WebSocket::from_raw_socket(MaybeTlsStream::Plain(reader_tcp), Role::Client, None);
    let writer = WebSocket::from_raw_socket(MaybeTlsStream::Plain(writer_tcp), Role::Client, None);
    drop(ws);
    let (tx, ep) = (tx.clone(), ep.to_string());
    std::thread::spawn(move || {
        loop {
            match reader.read() {
                Ok(Message::Text(t)) => {
                    if let Ok(v) = serde_json::from_str(t.as_str())
                        && tx.send(Msg::Chrome(ep.clone(), v)).is_err()
                    {
                        return;
                    }
                }
                Ok(Message::Close(_)) | Err(_) => {
                    let _ = tx.send(Msg::ChromeGone(ep));
                    return;
                }
                Ok(_) => {}
            }
        }
    });
    Ok(writer)
}

/// Bind the socket, unless a live holder already has it. None when one does.
pub fn bind(path: &Path) -> Result<Option<UnixListener>> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    if path.exists() {
        if UnixStream::connect(path).is_ok() {
            return Ok(None);
        }
        // Left by a holder that died.
        let _ = std::fs::remove_file(path);
    }
    let l = UnixListener::bind(path).with_context(|| format!("binding {}", path.display()))?;
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    Ok(Some(l))
}

/// Run the holder on a bound socket until it has been unused for `idle`
/// (None: forever). Threads read the clients and Chrome; this thread routes.
pub fn serve(listener: UnixListener, path: &Path, idle: Option<Duration>) -> Result<()> {
    let (tx, rx) = channel::<Msg>();
    let (ctx, crx) = channel::<(u64, UnixStream)>();
    {
        let tx = tx.clone();
        std::thread::spawn(move || {
            let mut n = 0u64;
            for s in listener.incoming().flatten() {
                n += 1;
                let Ok(out) = s.try_clone() else { continue };
                let _ = out.set_write_timeout(Some(Duration::from_secs(5)));
                if ctx.send((n, out)).is_err() {
                    return;
                }
                let tx = tx.clone();
                std::thread::spawn(move || {
                    let mut conn = LineConn::new(s);
                    loop {
                        match conn.read(Duration::from_secs(3600)) {
                            Ok(Some(v)) => {
                                if tx.send(Msg::Line(n, v)).is_err() {
                                    return;
                                }
                            }
                            Ok(None) => {}
                            Err(_) => {
                                let _ = tx.send(Msg::Gone(n));
                                return;
                            }
                        }
                    }
                });
            }
        });
    }
    let mut clients: HashMap<u64, Client> = HashMap::new();
    let mut ups: HashMap<String, WebSocket<MaybeTlsStream<TcpStream>>> = HashMap::new();
    // Endpoints whose connection waits for the user's Allow: one at a time,
    // so Chrome shows one prompt, not one per task.
    let mut asking: HashSet<String> = HashSet::new();
    // Holder id -> (client, the client's own id, was an attach).
    let mut pending: HashMap<u64, (u64, Value, bool)> = HashMap::new();
    let mut next_id = 1_000_000u64;
    let mut last_used = Instant::now();
    loop {
        let msg = rx.recv_timeout(Duration::from_secs(5));
        // Clients are registered before their first line can arrive.
        while let Ok((n, out)) = crx.try_recv() {
            clients.insert(n, Client { out, endpoint: None, sessions: HashSet::new() });
        }
        let mut gone: Vec<u64> = Vec::new();
        match msg {
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return Ok(()),
            Ok(Msg::Gone(cid)) => gone.push(cid),
            Ok(Msg::Line(cid, msg)) => {
                last_used = Instant::now();
                let Some(c) = clients.get_mut(&cid) else { continue };
                // Whether Chrome already allowed a link to this endpoint: a
                // background task only starts on one, so it never waits on
                // Chrome's prompt where the user cannot see it.
                if let Some(ep) = msg.get("linked").and_then(Value::as_str) {
                    let _ = send_line(&mut c.out, &json!({"linked": ups.contains_key(ep)}));
                    continue;
                }
                if let Some(h) = msg.get("hello") {
                    let ep = h["endpoint"].as_str().unwrap_or("").to_string();
                    if !ups.contains_key(&ep) {
                        // The connection waits for the user's Allow on its
                        // own thread; the client hears "pending" at once.
                        if asking.insert(ep.clone()) {
                            let (tx2, ep2) = (tx.clone(), ep.clone());
                            std::thread::spawn(move || {
                                let r = open_up(&ep2, &tx2).map_err(|e| format!("{e:#}"));
                                let _ = tx2.send(Msg::Up(ep2, r));
                            });
                        }
                        let _ = send_line(&mut c.out, &json!({"hello": "pending"}));
                        continue;
                    }
                    c.endpoint = Some(ep);
                    let _ = send_line(&mut c.out, &json!({"hello": "ok"}));
                    continue;
                }
                let Some(ep) = c.endpoint.clone() else {
                    let _ = send_line(&mut c.out, &json!({"id": msg["id"], "error": {"message": "say hello first"}}));
                    continue;
                };
                next_id += 1;
                pending.insert(next_id, (cid, msg["id"].clone(), msg["method"] == "Target.attachToTarget"));
                let mut out = msg.clone();
                out["id"] = json!(next_id);
                let sent = ups.get_mut(&ep).is_some_and(|w| w.send(Message::Text(out.to_string().into())).is_ok());
                if !sent {
                    pending.remove(&next_id);
                    ups.remove(&ep);
                    let _ = send_line(&mut c.out, &json!({"id": msg["id"], "error": {"message": "Chrome link closed"}}));
                    gone.push(cid);
                }
            }
            Ok(Msg::Up(ep, r)) => {
                asking.remove(&ep);
                if let Ok(w) = r {
                    ups.insert(ep, w);
                }
            }
            Ok(Msg::ChromeGone(ep)) => {
                // Chrome went away: its clients reconnect (and Chrome asks
                // again when it comes back).
                ups.remove(&ep);
                gone.extend(clients.iter().filter(|(_, c)| c.endpoint.as_deref() == Some(ep.as_str())).map(|(id, _)| *id));
            }
            Ok(Msg::Chrome(ep, v)) => {
                if let Some(id) = v["id"].as_u64() {
                    if let Some((cid, orig, attach)) = pending.remove(&id)
                        && let Some(c) = clients.get_mut(&cid)
                    {
                        if attach && let Some(s) = v["result"]["sessionId"].as_str() {
                            c.sessions.insert(s.to_string());
                        }
                        let mut back = v.clone();
                        back["id"] = orig;
                        if send_line(&mut c.out, &back).is_err() {
                            gone.push(cid);
                        }
                    }
                } else if let Some(s) = v["sessionId"].as_str() {
                    if let Some((cid, c)) = clients.iter_mut().find(|(_, c)| c.sessions.contains(s))
                        && send_line(&mut c.out, &v).is_err()
                    {
                        gone.push(*cid);
                    }
                } else {
                    let s = v["params"]["sessionId"].as_str().unwrap_or("");
                    for (cid, c) in clients.iter_mut().filter(|(_, c)| c.endpoint.as_deref() == Some(ep.as_str())) {
                        // A detach goes only to the session's owner.
                        if v["method"] == "Target.detachedFromTarget" && !c.sessions.contains(s) {
                            continue;
                        }
                        if send_line(&mut c.out, &v).is_err() {
                            gone.push(*cid);
                        }
                    }
                }
            }
        }
        // Clients that left: detach their sessions so tabs are not kept
        // attached for nobody.
        gone.sort_unstable();
        gone.dedup();
        for cid in gone {
            if let Some(c) = clients.remove(&cid) {
                let _ = c.out.shutdown(std::net::Shutdown::Both);
                if let Some(ep) = c.endpoint
                    && let Some(w) = ups.get_mut(&ep)
                {
                    for s in c.sessions {
                        next_id += 1;
                        let _ = w.send(Message::Text(json!({"id": next_id, "method": "Target.detachFromTarget", "params": {"sessionId": s}}).to_string().into()));
                    }
                }
            }
            pending.retain(|_, (c, ..)| *c != cid);
        }
        // A link Chrome allowed is kept while Chrome runs: a new one would
        // make Chrome ask the user again.
        if !clients.is_empty() || !ups.is_empty() || !asking.is_empty() {
            last_used = Instant::now();
        }
        if let Some(idle) = idle
            && last_used.elapsed() > idle
        {
            let _ = std::fs::remove_file(path);
            return Ok(());
        }
    }
}

/// Start a holder in this process, on a thread (tests and benches).
pub fn serve_in_thread(path: PathBuf) -> Result<()> {
    if let Some(l) = bind(&path)? {
        std::thread::spawn(move || serve(l, &path, None));
    }
    Ok(())
}

/// Start the resident holder as its own process, unless one is running,
/// and wait until it listens.
pub fn ensure_running(path: &Path) -> Result<()> {
    if UnixStream::connect(path).is_ok() {
        return Ok(());
    }
    use std::os::unix::process::CommandExt;
    let exe = std::env::current_exe()?;
    std::process::Command::new(exe)
        .arg("web-link")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        // Its own process group: it outlives the core and the shell that
        // started it.
        .process_group(0)
        .spawn()
        .context("starting the Chrome link holder")?;
    let t = Instant::now();
    while t.elapsed() < Duration::from_secs(3) {
        if UnixStream::connect(path).is_ok() {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    anyhow::bail!("the Chrome link holder did not start")
}

/// The idle time after which a resident holder exits.
pub fn idle() -> Duration {
    Duration::from_secs(std::env::var("OXIDIVE_LINK_IDLE").ok().and_then(|s| s.parse().ok()).unwrap_or(2 * 3600))
}

/// Whether the resident holder already has a link Chrome allowed to
/// `endpoint`. Starts nothing and never makes Chrome ask.
pub fn linked(path: &Path, endpoint: &str) -> bool {
    let Ok(s) = UnixStream::connect(path) else { return false };
    let _ = s.set_write_timeout(Some(Duration::from_secs(1)));
    let mut c = LineConn::new(s);
    if c.send(&json!({"linked": endpoint})).is_err() {
        return false;
    }
    let t = Instant::now();
    while t.elapsed() < Duration::from_secs(1) {
        match c.read(Duration::from_millis(100)) {
            Ok(Some(v)) => return v["linked"] == json!(true),
            Ok(None) => {}
            Err(_) => return false,
        }
    }
    false
}

#[cfg(test)]
mod tests {
    #[test]
    fn linked_never_opens_a_link() {
        let path = std::env::temp_dir().join(format!("oxidive-linked-{}.sock", std::process::id()));
        let _ = std::fs::remove_file(&path);
        assert!(!super::linked(&path, "ws://127.0.0.1:9/devtools/browser/x"), "no holder: not linked");
        super::serve_in_thread(path.clone()).unwrap();
        assert!(!super::linked(&path, "ws://127.0.0.1:9/devtools/browser/x"), "a holder with no link says so");
        let _ = std::fs::remove_file(&path);
    }
}
