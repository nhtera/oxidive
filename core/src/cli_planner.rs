//! A planner that runs through a command-line agent already installed and
//! signed in on this Mac: Claude Code (`claude`) or Codex (`codex`). The
//! user's own subscription plans the task; Oxidive needs no key of its own
//! and never reads the CLI's login: the CLI reads it, as when the user runs
//! it in a terminal.
//!
//! The CLI only plans. Its own tools are off (Claude Code: `--tools ""`;
//! Codex: shell, apps, browser and the rest turned off, a read-only
//! sandbox, every approval declined), it does not load the user's settings,
//! hooks or MCP servers, and it runs in an empty folder of Oxidive's. It
//! answers each screenshot with a JSON list of Oxidive tool calls, which
//! go through the same engine and safety checks as every other planner.
//!
//! Addresses: `cli:claude`, `cli:claude:<model>`, `cli:codex`,
//! `cli:codex:<model>`.

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Context, Result};
use base64::Engine as _;
use serde_json::{json, Value};

use crate::live::{Event, FnCall, Session};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Claude,
    Codex,
}

/// The CLI and model an address names, if it is a `cli:` address.
pub fn parse(url: &str) -> Option<(Kind, Option<String>)> {
    let rest = url.trim().strip_prefix("cli:")?;
    let (name, model) = match rest.split_once(':') {
        Some((n, m)) => (n, Some(m.trim().to_string()).filter(|m| !m.is_empty())),
        None => (rest, None),
    };
    let kind = match name.trim() {
        "claude" | "claude-code" => Kind::Claude,
        "codex" => Kind::Codex,
        _ => return None,
    };
    Some((kind, model))
}

pub fn label(kind: Kind) -> &'static str {
    match kind {
        Kind::Claude => "Claude Code",
        Kind::Codex => "Codex",
    }
}

fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/"))
}

/// Where the CLI is: the usual install folders first (an app opened from
/// Finder has a short PATH), then the PATH.
pub fn find_binary(kind: Kind) -> Option<PathBuf> {
    let name = match kind {
        Kind::Claude => "claude",
        Kind::Codex => "codex",
    };
    let mut dirs = vec![home().join(".local/bin"), PathBuf::from("/opt/homebrew/bin"), PathBuf::from("/usr/local/bin"), home().join(".npm-global/bin")];
    if let Some(p) = std::env::var_os("PATH") {
        dirs.extend(std::env::split_paths(&p));
    }
    dirs.into_iter().map(|d| d.join(name)).find(|p| p.is_file())
}

/// An empty folder of Oxidive's for the CLI to run in, so it never picks
/// up a project's settings or notes.
fn work_dir() -> Result<PathBuf> {
    let d = home().join("Library/Application Support/Oxidive/cli-work");
    std::fs::create_dir_all(&d)?;
    Ok(d)
}

/// The PATH the CLI gets: its own folder and the system's.
fn path_for(bin: &Path) -> String {
    let mut p = vec![bin.parent().map(|d| d.display().to_string()).unwrap_or_default()];
    p.extend(["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin", "/bin", "/usr/sbin", "/sbin"].map(String::from));
    p.join(":")
}

/// The rule that replaces native tool calls: one JSON object per reply.
pub fn instructions(system: &str, declarations: &Value) -> String {
    let tools: Vec<Value> = declarations
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .map(|d| json!({"name": d["name"], "description": d["description"], "parameters": d["parameters"]}))
        .collect();
    format!(
        "{system}\n\n# Tools\nYou act on the user's Mac only through these tools:\n{}\n\n# How to answer\nEvery reply is exactly one JSON object and nothing else (no prose before or after, no code fence):\n{{\"say\": \"one short sentence for the user, or empty\", \"calls\": [{{\"name\": \"<tool>\", \"args\": {{...}}}}]}}\nPut the next action or actions in \"calls\", in order. After your calls run you get their results and a new screenshot. When the task is finished, call the tool that reports it is done. You have no other tools: never try to run commands or read files.",
        serde_json::to_string(&tools).unwrap_or_default()
    )
}

/// The calls and words in a reply. A reply that is not the JSON object is
/// kept as words, with no calls.
pub fn parse_answer(text: &str, turn: usize) -> (Vec<FnCall>, String) {
    let t = text.trim();
    // Some models fall back to their native call markup: read it too.
    if t.contains("<invoke name=") {
        let calls = parse_invokes(t, turn);
        if !calls.is_empty() {
            let said = t[..t.find("<invoke").unwrap_or(0)].trim().to_string();
            return (calls, said);
        }
    }
    // One object, or several in a row (some models send one per step):
    // the calls of all of them, in order.
    let Some(a) = t.find('{') else { return (Vec::new(), t.to_string()) };
    let mut said = String::new();
    let mut calls = Vec::new();
    let mut any = false;
    for v in serde_json::Deserializer::from_str(&t[a..]).into_iter::<Value>() {
        let Ok(v) = v else { break };
        any = true;
        if let Some(s) = v["say"].as_str().map(str::trim).filter(|s| !s.is_empty()) {
            if !said.is_empty() {
                said.push(' ');
            }
            said.push_str(s);
        }
        for c in v["calls"].as_array().into_iter().flatten() {
            let Some(name) = c["name"].as_str() else { continue };
            let args = if c["args"].is_object() { c["args"].clone() } else { json!({}) };
            calls.push(FnCall { id: format!("t{turn}c{}", calls.len()), name: name.trim().to_string(), args });
        }
    }
    if !any {
        return (Vec::new(), t.to_string());
    }
    (calls, said)
}

/// `<invoke name="x"><parameter name="k">v</parameter></invoke>` calls.
fn parse_invokes(t: &str, turn: usize) -> Vec<FnCall> {
    let mut calls = Vec::new();
    for (i, part) in t.split("<invoke name=\"").skip(1).enumerate() {
        let Some((name, rest)) = part.split_once('"') else { continue };
        let body = rest.split("</invoke>").next().unwrap_or(rest);
        let mut args = serde_json::Map::new();
        for p in body.split("<parameter name=\"").skip(1) {
            let Some((k, rest)) = p.split_once('"') else { continue };
            let v = rest.trim_start_matches('>').split("</parameter>").next().unwrap_or("").trim();
            // Numbers and lists stay strings unless the key is a number by nature.
            let numeric = matches!(k, "x" | "y" | "x2" | "y2" | "dx" | "dy" | "amount" | "count" | "seconds" | "times" | "index" | "width" | "height" | "ms");
            let v = match serde_json::from_str::<Value>(v) {
                Ok(n) if (numeric && n.is_number()) || n.is_boolean() || n.is_object() || n.is_array() => n,
                _ => json!(v),
            };
            args.insert(k.to_string(), v);
        }
        calls.push(FnCall { id: format!("t{turn}c{i}"), name: name.to_string(), args: Value::Object(args) });
        // One done is enough.
        if name == "done" {
            break;
        }
    }
    calls
}

/// The models a CLI offers, as (id, name, is default). Claude Code takes
/// aliases for its latest models; Codex lists its own (those that see
/// images, not hidden).
pub fn list_models(kind: Kind) -> Result<Vec<(String, String, bool)>> {
    match kind {
        Kind::Claude => Ok(vec![
            ("sonnet".into(), "Sonnet (latest, balanced)".into(), true),
            ("opus".into(), "Opus (latest, stronger)".into(), false),
            ("fable".into(), "Fable (latest, strongest, slowest)".into(), false),
            ("haiku".into(), "Haiku (latest, fastest)".into(), false),
        ]),
        Kind::Codex => {
            let bin = find_binary(kind).ok_or_else(|| anyhow!("Codex is not installed"))?;
            let mut child = Command::new(&bin)
                .args(["app-server", "-c", "mcp_servers={}"])
                .current_dir(work_dir()?)
                .env("PATH", path_for(&bin))
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()?;
            let mut stdin = child.stdin.take().context("no stdin")?;
            let stdout = child.stdout.take().context("no stdout")?;
            let (tx, rx) = channel();
            std::thread::spawn(move || {
                for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                    if let Ok(v) = serde_json::from_str::<Value>(&line) {
                        if v.get("method").is_none() && tx.send(v).is_err() {
                            return;
                        }
                    }
                }
            });
            let wait = |id: u64| -> Result<Value> {
                loop {
                    let v = rx.recv_timeout(Duration::from_secs(20)).map_err(|_| anyhow!("Codex did not answer"))?;
                    if v["id"].as_u64() == Some(id) {
                        return v.get("error").map(|e| Err(anyhow!("Codex: {e}"))).unwrap_or_else(|| Ok(v["result"].clone()));
                    }
                }
            };
            writeln!(stdin, "{}", json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"clientInfo": {"name": "oxidive", "title": null, "version": env!("CARGO_PKG_VERSION")}, "capabilities": null}}))?;
            let r = wait(1).and_then(|_| {
                writeln!(stdin, "{}", json!({"jsonrpc": "2.0", "method": "initialized"}))?;
                writeln!(stdin, "{}", json!({"jsonrpc": "2.0", "id": 2, "method": "model/list", "params": {}}))?;
                wait(2)
            });
            let _ = child.kill();
            let _ = child.wait();
            Ok(r?["data"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|m| !m["hidden"].as_bool().unwrap_or(false))
                .filter(|m| m["inputModalities"].as_array().map(|a| a.iter().any(|x| x == "image")).unwrap_or(true))
                .map(|m| {
                    let id = m["id"].as_str().unwrap_or("").to_string();
                    let name = m["displayName"].as_str().filter(|n| !n.is_empty()).unwrap_or(&id).to_string();
                    (id, name, m["isDefault"].as_bool().unwrap_or(false))
                })
                .filter(|(id, _, _)| !id.is_empty())
                .collect())
        }
    }
}

pub struct CliSession {
    kind: Kind,
    child: Child,
    stdin: Arc<Mutex<ChildStdin>>,
    replies: Receiver<Result<String>>,
    /// Codex: the conversation's id, and the next request id.
    thread: String,
    next_id: Arc<Mutex<u64>>,
    model: Option<String>,
    dir: PathBuf,
    frame: Option<Vec<u8>>,
    waiting_frame: bool,
    inflight: bool,
    /// Tool results waiting to go with the next screenshot.
    pending: Vec<String>,
    turn: usize,
}

impl CliSession {
    pub fn new(url: &str, system: &str, declarations: &Value) -> Result<Self> {
        let (kind, model) = parse(url).ok_or_else(|| anyhow!("not a command-line planner: {url}"))?;
        let bin = find_binary(kind).ok_or_else(|| {
            anyhow!("{} is not installed: install it and sign in, or pick another planner in Settings", label(kind))
        })?;
        let dir = work_dir()?;
        let text = instructions(system, declarations);
        let mut cmd = Command::new(&bin);
        cmd.current_dir(&dir).env("PATH", path_for(&bin)).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
        // No telemetry or update checks from a planner run.
        cmd.env("DISABLE_TELEMETRY", "1").env("DISABLE_AUTOUPDATER", "1").env("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "1");
        // A key in Oxidive's own environment must not take over the user's plan.
        cmd.env_remove("ANTHROPIC_API_KEY").env_remove("OPENAI_API_KEY").env_remove("GEMINI_API_KEY").env_remove("OXIDIVE_PLANNER_KEY").env_remove("CLAUDE_CONFIG_DIR");
        match kind {
            Kind::Claude => {
                cmd.args([
                    "-p", "--input-format", "stream-json", "--output-format", "stream-json", "--verbose",
                    "--tools", "", "--setting-sources", "", "--strict-mcp-config", "--no-session-persistence",
                    "--disable-slash-commands", "--effort", "low", "--system-prompt",
                ]);
                cmd.arg(&text);
                cmd.args(["--model", model.as_deref().unwrap_or("sonnet")]);
            }
            Kind::Codex => {
                cmd.arg("app-server");
                for f in [
                    "shell_tool", "unified_exec", "apps", "plugins", "browser_use", "browser_use_external", "computer_use", "image_generation",
                    "multi_agent", "view_image", "in_app_browser", "collaboration_modes", "shell_snapshot", "remote_plugin",
                ] {
                    cmd.args(["-c", &format!("features.{f}=false")]);
                }
                cmd.args(["-c", "web_search=\"disabled\"", "-c", "mcp_servers={}"]);
            }
        }
        let mut child = cmd.spawn().with_context(|| format!("starting {}", bin.display()))?;
        let stdin = Arc::new(Mutex::new(child.stdin.take().context("no stdin")?));
        let stdout = child.stdout.take().context("no stdout")?;
        let (tx, rx) = channel();
        let next_id = Arc::new(Mutex::new(1u64));
        let mut s = Self {
            kind,
            child,
            stdin: stdin.clone(),
            replies: rx,
            thread: String::new(),
            next_id,
            model,
            dir,
            frame: None,
            waiting_frame: false,
            inflight: false,
            pending: Vec::new(),
            turn: 0,
        };
        match kind {
            Kind::Claude => {
                std::thread::spawn(move || read_claude(stdout, tx));
            }
            Kind::Codex => {
                let (rpc_tx, rpc_rx) = channel();
                std::thread::spawn(move || read_codex(stdout, stdin, tx, rpc_tx));
                s.codex_start(&rpc_rx, &text)?;
            }
        }
        Ok(s)
    }

    fn rpc(&self, method: &str, params: Value) -> Result<u64> {
        let id = {
            let mut n = self.next_id.lock().unwrap();
            *n += 1;
            *n
        };
        let line = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
        writeln!(self.stdin.lock().unwrap(), "{line}")?;
        Ok(id)
    }

    fn codex_start(&mut self, rpc: &Receiver<(u64, Result<Value>)>, text: &str) -> Result<()> {
        let wait = |id: u64| -> Result<Value> {
            let start = Instant::now();
            while start.elapsed() < Duration::from_secs(30) {
                match rpc.recv_timeout(Duration::from_millis(200)) {
                    Ok((got, r)) if got == id => return r,
                    Ok(_) => continue,
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
                    Err(_) => bail!("Codex stopped while starting: is it signed in? Run `codex login` in Terminal"),
                }
            }
            bail!("Codex did not start within 30 s")
        };
        let id = self.rpc("initialize", json!({"clientInfo": {"name": "oxidive", "title": "Oxidive", "version": env!("CARGO_PKG_VERSION")}, "capabilities": null}))?;
        wait(id)?;
        writeln!(self.stdin.lock().unwrap(), "{}", json!({"jsonrpc": "2.0", "method": "initialized"}))?;
        // Signed out, a turn would fail only after 15 s of its own retries.
        let id = self.rpc("account/read", json!({"refreshToken": false}))?;
        if wait(id).is_ok_and(|a| a["account"].is_null() && a["requiresOpenaiAuth"] == true) {
            bail!("Codex: not logged in");
        }
        let id = self.rpc(
            "thread/start",
            json!({"cwd": self.dir, "approvalPolicy": "never", "sandbox": "read-only", "ephemeral": true, "baseInstructions": text, "model": self.model}),
        )?;
        let r = wait(id)?;
        self.thread = r["thread"]["id"].as_str().context("Codex gave no conversation id")?.to_string();
        Ok(())
    }

    /// Send what is waiting, with the screenshot if there is one.
    fn send_turn(&mut self, text: &str) -> Result<()> {
        let mut body = std::mem::take(&mut self.pending).join("\n");
        if !body.is_empty() {
            body.push('\n');
        }
        body.push_str(text);
        self.turn += 1;
        let frame = self.frame.take();
        match self.kind {
            Kind::Claude => {
                let mut content = vec![json!({"type": "text", "text": body})];
                if let Some(f) = frame {
                    let data = base64::engine::general_purpose::STANDARD.encode(f);
                    content.push(json!({"type": "image", "source": {"type": "base64", "media_type": "image/jpeg", "data": data}}));
                }
                let line = json!({"type": "user", "message": {"role": "user", "content": content}});
                writeln!(self.stdin.lock().unwrap(), "{line}")?;
            }
            Kind::Codex => {
                let mut input = vec![json!({"type": "text", "text": body, "text_elements": []})];
                if let Some(f) = frame {
                    // One file per turn, the last few kept for the conversation.
                    let p = self.dir.join(format!("screen-{}-{}.jpg", std::process::id(), self.turn % 4));
                    std::fs::write(&p, f)?;
                    input.push(json!({"type": "localImage", "path": p}));
                }
                self.rpc("turn/start", json!({"threadId": self.thread, "input": input, "effort": "low"}))?;
            }
        }
        self.inflight = true;
        Ok(())
    }
}

/// Claude Code: the assistant's text of each turn, sent when its result
/// line arrives.
fn read_claude(out: impl std::io::Read, tx: Sender<Result<String>>) {
    let mut text = String::new();
    for line in BufReader::new(out).lines() {
        let Ok(line) = line else { break };
        let Ok(v) = serde_json::from_str::<Value>(&line) else { continue };
        match v["type"].as_str() {
            Some("system") if v["subtype"] == "init" => {
                // The plan, never a key: a key would bill the user's API account.
                let src = v["apiKeySource"].as_str().unwrap_or("none");
                if src != "none" && src != "/login managed key" {
                    let _ = tx.send(Err(anyhow!("Claude Code is set to use an API key ({src}), not your Claude plan: Oxidive will not use it")));
                    return;
                }
            }
            Some("assistant") => {
                for c in v["message"]["content"].as_array().into_iter().flatten() {
                    if c["type"] == "text" {
                        text.push_str(c["text"].as_str().unwrap_or(""));
                    }
                }
            }
            Some("result") => {
                let r = if v["is_error"].as_bool().unwrap_or(false) {
                    let why = v["result"].as_str().unwrap_or("an error").to_string();
                    Err(anyhow!("Claude Code: {}", if why.to_lowercase().contains("login") || why.to_lowercase().contains("auth") { format!("{why}. Run `claude` in Terminal and sign in") } else { why }))
                } else if text.trim().is_empty() {
                    Ok(v["result"].as_str().unwrap_or("").to_string())
                } else {
                    Ok(std::mem::take(&mut text))
                };
                text.clear();
                if tx.send(r).is_err() {
                    return;
                }
            }
            _ => {}
        }
    }
    let _ = tx.send(Err(anyhow!("Claude Code stopped. Is it signed in? Run `claude` in Terminal")));
}

/// Codex app-server: answers to our requests go to `rpc`; each finished
/// turn's last message goes to `tx`. Every approval it asks for is declined.
fn read_codex(out: impl std::io::Read, stdin: Arc<Mutex<ChildStdin>>, tx: Sender<Result<String>>, rpc: Sender<(u64, Result<Value>)>) {
    let mut text = String::new();
    for line in BufReader::new(out).lines() {
        let Ok(line) = line else { break };
        let Ok(v) = serde_json::from_str::<Value>(&line) else { continue };
        let method = v["method"].as_str().unwrap_or("");
        if let Some(id) = v.get("id").filter(|_| method.is_empty()).and_then(Value::as_u64) {
            let r = match v.get("error") {
                Some(e) => Err(anyhow!("Codex: {}", e["message"].as_str().unwrap_or(&e.to_string()))),
                None => Ok(v["result"].clone()),
            };
            let _ = rpc.send((id, r));
            continue;
        }
        if !method.is_empty() && v.get("id").is_some() {
            // A request from Codex: a command, a file change, a permission.
            let _ = writeln!(stdin.lock().unwrap(), "{}", json!({"jsonrpc": "2.0", "id": v["id"], "result": {"decision": "decline"}}));
            continue;
        }
        match method {
            "item/completed" => {
                let item = &v["params"]["item"];
                if item["type"] == "agentMessage" {
                    text = item["text"].as_str().unwrap_or("").to_string();
                }
            }
            "turn/completed" => {
                let turn = &v["params"]["turn"];
                let r = if turn["status"] == "failed" {
                    Err(anyhow!("Codex: {}", turn["error"]["message"].as_str().unwrap_or("the turn failed")))
                } else {
                    Ok(std::mem::take(&mut text))
                };
                if tx.send(r).is_err() {
                    return;
                }
            }
            "error" => {
                let m = v["params"]["error"]["message"].as_str().unwrap_or("").to_string();
                if !v["params"]["willRetry"].as_bool().unwrap_or(false) && !m.is_empty() {
                    let _ = tx.send(Err(anyhow!("Codex: {m}")));
                }
            }
            _ => {}
        }
    }
    let _ = tx.send(Err(anyhow!("Codex stopped. Is it signed in? Run `codex login` in Terminal")));
}

impl Session for CliSession {
    fn send_frame(&mut self, jpeg: &[u8]) -> Result<()> {
        self.frame = Some(jpeg.to_vec());
        if self.waiting_frame {
            self.waiting_frame = false;
            self.send_turn("The screen now.")?;
        }
        Ok(())
    }

    fn send_text(&mut self, text: &str) -> Result<()> {
        let (text, _) = crate::redact::text(text);
        self.send_turn(&text)
    }

    fn send_results(&mut self, results: &[(FnCall, Value)], jpeg: Option<&[u8]>) -> Result<()> {
        for (c, r) in results {
            let mut r = r.clone();
            crate::redact::value(&mut r);
            self.pending.push(format!("Result of {}: {}", c.name, r));
        }
        match jpeg {
            Some(j) => {
                self.frame = Some(j.to_vec());
                self.send_turn("The screen now.")
            }
            None => {
                self.waiting_frame = true;
                Ok(())
            }
        }
    }

    fn next_events(&mut self, limit: Duration, cancel: &dyn Fn() -> bool) -> Result<Vec<Event>> {
        if !self.inflight {
            return Ok(vec![Event::Closed]);
        }
        let start = Instant::now();
        let text = loop {
            if cancel() {
                return Ok(vec![Event::Interrupted]);
            }
            if start.elapsed() > limit {
                bail!("{} sent nothing for {} s", label(self.kind), limit.as_secs());
            }
            match self.replies.recv_timeout(Duration::from_millis(50)) {
                Ok(r) => break r?,
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
                Err(_) => bail!("{} stopped", label(self.kind)),
            }
        };
        self.inflight = false;
        let (calls, said) = parse_answer(&text, self.turn);
        let mut out = Vec::new();
        if !said.is_empty() {
            out.push(Event::Said(said));
        }
        out.push(if calls.is_empty() { Event::TurnComplete } else { Event::Calls(calls) });
        Ok(out)
    }

    fn handle(&self) -> Option<String> {
        None
    }

    fn close(mut self: Box<Self>) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Drop for CliSession {
    fn drop(&mut self) {
        let _ = self.child.kill();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_name_the_cli_and_model() {
        assert_eq!(parse("cli:claude"), Some((Kind::Claude, None)));
        assert_eq!(parse("cli:codex:gpt-6.1-sol"), Some((Kind::Codex, Some("gpt-6.1-sol".into()))));
        assert_eq!(parse("https://x"), None);
        assert_eq!(parse("cli:other"), None);
    }

    #[test]
    fn answers_become_calls() {
        let (calls, said) = parse_answer("```json\n{\"say\":\"Opening it\",\"calls\":[{\"name\":\"open_app\",\"args\":{\"name\":\"Calculator\"}},{\"name\":\"done\",\"args\":{\"summary\":\"ok\"}}]}\n```", 3);
        assert_eq!(said, "Opening it");
        assert_eq!(calls.len(), 2);
        assert_eq!((calls[0].name.as_str(), calls[0].args["name"].as_str(), calls[1].id.as_str()), ("open_app", Some("Calculator"), "t3c1"));
        let (calls, _) = parse_answer("Ok.\n<invoke name=\"click\">\n<parameter name=\"label\">7</parameter>\n<parameter name=\"x\">120</parameter>\n</invoke>", 2);
        assert_eq!((calls[0].name.as_str(), calls[0].args["label"].as_str(), calls[0].args["x"].as_i64()), ("click", Some("7"), Some(120)));
        let (calls, said) = parse_answer("{\"say\":\"A\",\"calls\":[{\"name\":\"open_url\",\"args\":{\"url\":\"https://example.com\"}}]}\n{\"say\":\"B\",\"calls\":[{\"name\":\"done\",\"args\":{}}]}", 4);
        assert_eq!((calls.len(), calls[1].name.as_str(), said.as_str()), (2, "done", "A B"));
        let (calls, said) = parse_answer("I am not sure what to do.", 1);
        assert!(calls.is_empty());
        assert_eq!(said, "I am not sure what to do.");
    }
}
