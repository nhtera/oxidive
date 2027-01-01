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

/// The Claude model when Settings names none.
const CLAUDE_DEFAULT: &str = "sonnet";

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

/// A tool written as a tag of its own: `<drag label="Logo" x="4"`.
fn tool_tag(t: &str) -> bool {
    ["click", "drag", "type_text", "key", "scroll", "mouse", "stroke", "set_value", "open_app", "open_url", "window", "read_text", "wait", "done"]
        .iter()
        .any(|n| {
            t.match_indices(&format!("<{n} ")).any(|(i, m)| t[i + m.len()..].split('>').next().is_some_and(|a| a.contains("=\"")))
                // Its values between two tags: `<drag>label: Logo x: 4</drag>`.
                || t.split_once(&format!("<{n}>")).and_then(|(_, r)| r.split_once(&format!("</{n}>"))).is_some_and(|(v, _)| v.contains(':'))
        })
}

/// A model that lost its way writes one line over and over, in place of the
/// call it had announced.
fn stuck_line(t: &str) -> bool {
    let lines: Vec<&str> = t.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    lines.windows(6).any(|w| w[0].chars().count() >= 8 && w.iter().all(|l| *l == w[0])) || mostly_one_piece(t)
}

/// Half a reply or more is one piece over and over, however short the piece:
/// a tag, a word, a mark. Not numbers, which may be an answer read off a page.
fn mostly_one_piece(t: &str) -> bool {
    let c: Vec<char> = t.split_whitespace().flat_map(|w| w.chars().chain([' '])).collect();
    (1..=60.min(c.len() / 12)).any(|p| {
        let (mut run, mut best, mut end) = (0, 0, 0);
        for i in p..c.len() {
            run = if c[i] == c[i - p] { run + 1 } else { 0 };
            if run > best {
                (best, end) = (run, i + 1);
            }
        }
        let long = best + p;
        let piece = &c[end - p.min(end)..end];
        long >= 120 && long >= p * 12 && long * 2 >= c.len() && !piece.iter().all(|c| c.is_numeric() || c.is_whitespace() || ".,:".contains(*c))
    })
}

/// Where to cut a reply, still being written, that has run away: Claude now
/// and then sends the same call dozens of times over, for up to a minute. Two
/// of them are kept: of a click that comes twice only the first is carried
/// out anyway, before the next look. The same key or word may be meant many
/// times (six presses of an arrow). Or it ends a call well and then goes on
/// closing it, without end. Or it writes the results of its calls itself, over
/// and over: nothing from the first of those on is its to say.
fn runs_away(t: &str) -> Option<usize> {
    if let Some(i) = own_results(t) {
        return Some(i);
    }
    const TIMES: usize = 5;
    const KEYS: usize = 60;
    const CLOSED: usize = 3;
    let ends: Vec<usize> = t.match_indices("</invoke>").map(|(i, m)| i + m.len()).collect();
    let alone = |w: &[usize]| t[w[0]..w[1]].trim() == "</invoke>";
    if let Some(i) = ends.windows(2).enumerate().find(|(i, _)| ends[*i..].windows(2).take(CLOSED).filter(|w| alone(w)).count() == CLOSED).map(|(i, _)| i) {
        return Some(ends[i]);
    }
    // A call that is closed twice is still one call.
    let ends: Vec<usize> = ends.iter().enumerate().filter(|(i, _)| *i == 0 || !alone(&ends[i - 1..=*i])).map(|(_, e)| *e).collect();
    ends.len().checked_sub(TIMES)?;
    let calls = parse_invokes(&t[..*ends.last()?], 0);
    let bare = |c: &FnCall| {
        let mut a = c.args.as_object().cloned().unwrap_or_default();
        a.remove("saw");
        (c.name.clone(), a)
    };
    let last = bare(calls.last()?);
    let first = calls.iter().rposition(|c| bare(c) != last).map_or(0, |i| i + 1);
    let times = if matches!(last.0.as_str(), "key" | "type_text") && !last.1.is_empty() { KEYS } else { TIMES };
    if calls.len() != ends.len() || calls.len() - first < times {
        return None;
    }
    Some(ends[first + 1])
}

/// The end of the calls, as JSON, after which a reply goes on with results
/// that it made up, or with long words that carry nothing out.
fn own_results(t: &str) -> Option<usize> {
    const WORDS: usize = 240;
    let a = t.find('{').filter(|a| matches!(t[..*a].trim(), "" | "```json" | "```"))?;
    let mut objects = serde_json::Deserializer::from_str(&t[a..]).into_iter::<Value>();
    let (mut end, mut acts) = (a, false);
    while let Some(Ok(v)) = objects.next() {
        acts |= v["calls"].as_array().is_some_and(|c| !c.is_empty());
        end = a + objects.byte_offset();
    }
    let after = t[end..].trim_start().trim_start_matches("```").trim_start();
    let results = ["<tool_result", "<execution_result", "<function_result"].iter().any(|r| after.starts_with(r));
    // More calls may be on their way, as another object or as markup.
    let words = after.len() > WORDS && !after.starts_with('{') && !after.contains("<invoke") && !after.contains("<function_calls");
    (acts && (results || words)).then_some(end)
}

/// Words that are a broken action: call markup, or the JSON of a call. Taken
/// for an answer they would end the task as done.
pub fn broken_action(words: &str) -> bool {
    let t = words.trim().trim_start_matches("```json").trim_start_matches("```").trim_start();
    let has = |k: &str| t.contains(&format!("\"{k}\""));
    ["<call>", "<invoke", "</invoke>", "<parameter name=", "<function_calls>"].iter().any(|m| t.contains(m))
        || tool_tag(t)
        || stuck_line(t)
        || (t.contains('{') && (has("calls") || (has("name") && (has("args") || has("arguments") || has("parameters")))))
}

/// The calls and words in a reply. Prose is kept as words, with no calls. A
/// reply that tried to act and cannot be read gives neither: silence is
/// asked again.
pub fn parse_answer(text: &str, turn: usize) -> (Vec<FnCall>, String) {
    let (calls, said, whole) = parse_reply(text, turn);
    if calls.is_empty() && !whole {
        return (calls, String::new());
    }
    (calls, said)
}

/// The last part: false when some of the reply was an action that could not
/// be read.
fn parse_reply(text: &str, turn: usize) -> (Vec<FnCall>, String, bool) {
    let t = text.trim();
    // Some models fall back to their native call markup: read it too.
    if t.contains("<invoke name=") {
        let calls = parse_invokes(t, turn);
        // A call that came out empty, with the whole reply in JSON after it:
        // the JSON is what was meant.
        let after = t.rfind("</invoke>").map_or("", |i| &t[i + "</invoke>".len()..]);
        if calls.iter().any(|c| c.args.as_object().is_none_or(|a| a.is_empty())) && after.contains('{') {
            let (meant, said, whole) = parse_reply(after, turn);
            if whole && !meant.is_empty() {
                return (meant, said, true);
            }
        }
        if !calls.is_empty() {
            let before = t[..t.find("<invoke").unwrap_or(0)].trim();
            if !before.contains("\"calls\"") {
                return (calls, before.to_string(), true);
            }
            // The first steps came as JSON and the rest as markup: all of them
            // count, in order. Steps that cannot be read end it there: a "done"
            // after them would tell of work that never happened.
            let (mut first, said, whole) = parse_reply(before, turn);
            if whole {
                first.extend(calls);
                for (i, c) in first.iter_mut().enumerate() {
                    c.id = format!("t{turn}c{i}");
                }
            }
            return (first, said, whole);
        }
    }
    // One object, or several in a row (some models send one per step):
    // the calls of all of them, in order.
    let Some(a) = t.find('{') else { return (Vec::new(), t.to_string(), !broken_action(t)) };
    let mut said = String::new();
    let mut calls = Vec::new();
    let mut any = false;
    let mut objects = serde_json::Deserializer::from_str(&t[a..]).into_iter::<Value>();
    while let Some(Ok(v)) = objects.next() {
        any = true;
        if let Some(s) = v["say"].as_str().map(str::trim).filter(|s| !s.is_empty()) {
            if !said.is_empty() {
                said.push(' ');
            }
            said.push_str(s);
        }
        if !v["calls"].is_array() && !v["calls"].is_null() {
            return (calls, said, false);
        }
        for c in v["calls"].as_array().into_iter().flatten() {
            // What comes after a call that cannot be read was planned to
            // follow it: none of it runs.
            let Some(name) = c["name"].as_str() else { return (calls, said, false) };
            let args = if c["args"].is_object() { c["args"].clone() } else { json!({}) };
            calls.push(FnCall { id: format!("t{turn}c{}", calls.len()), name: name.trim().to_string(), args });
        }
    }
    if !any {
        // Every reply should be one JSON object, so one that starts like it
        // is a broken one.
        let starts = t.trim_start_matches("```json").trim_start_matches("```").trim_start().starts_with('{');
        return (Vec::new(), t.to_string(), !starts && !broken_action(t));
    }
    let rest = &t[a + objects.byte_offset().min(t.len() - a)..];
    // The calls came as markup among the words.
    if calls.is_empty() && said.contains("<invoke name=\"") && !broken_action(rest) {
        return parse_reply(&said, turn);
    }
    let whole = !broken_action(rest) && !(calls.is_empty() && tool_tag(&said));
    (calls, said, whole)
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

/// A model a planner offers.
#[derive(Clone, Debug, PartialEq)]
pub struct Listed {
    /// What Settings saves and the planner is started with. For Claude Code
    /// an alias ("sonnet"), so it follows Claude's newest version.
    pub id: String,
    pub name: String,
    /// The exact model `id` stands for today; empty when the CLI does not say.
    pub exact: String,
    pub default: bool,
}

/// A model id as people write it: "claude-sonnet-5-6" is "Claude Sonnet 5.6"
/// and "gpt-6.3-astra" is "GPT-6.3-Astra". Any other id stays as it is.
pub fn pretty(id: &str) -> String {
    let title = |w: &str| w[..1].to_uppercase() + &w[1..];
    let id = id.trim();
    let (base, long) = match id.strip_suffix("[1m]") {
        Some(b) => (b, " (1M)"),
        None => (id, ""),
    };
    if !base.is_ascii() || base.split('-').any(str::is_empty) {
        return id.to_string();
    }
    if let Some(rest) = base.strip_prefix("claude-") {
        let number = |w: &str| w.bytes().all(|b| b.is_ascii_digit());
        // A date at the end ("-20261001") is not part of the version.
        let parts: Vec<&str> = rest.split('-').filter(|w| !(number(w) && w.len() >= 6)).collect();
        let words: Vec<String> = parts.iter().filter(|w| !number(w)).map(|w| title(w)).collect();
        let version: Vec<&str> = parts.iter().filter(|w| number(w)).copied().collect();
        if words.is_empty() || version.is_empty() {
            return id.to_string();
        }
        return format!("Claude {} {}{long}", words.join(" "), version.join("."));
    }
    if let Some(rest) = base.strip_prefix("gpt-") {
        return format!("GPT-{}{long}", rest.split('-').map(title).collect::<Vec<_>>().join("-"));
    }
    id.to_string()
}

/// Settings every run of a CLI gets.
fn quiet(cmd: &mut Command) {
    // No telemetry or update checks from a planner run.
    cmd.env("DISABLE_TELEMETRY", "1").env("DISABLE_AUTOUPDATER", "1").env("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "1");
    // A key in Oxidive's own environment must not take over the user's plan.
    cmd.env_remove("ANTHROPIC_API_KEY").env_remove("OPENAI_API_KEY").env_remove("GEMINI_API_KEY").env_remove("OXIDIVE_PLANNER_KEY").env_remove("CLAUDE_CONFIG_DIR");
}

/// A CLI started only to be asked something; it ends when this is dropped.
struct Asked {
    child: Child,
    stdin: ChildStdin,
    lines: Receiver<Value>,
}

impl Asked {
    fn start(kind: Kind, args: &[&str]) -> Result<Self> {
        let bin = find_binary(kind).ok_or_else(|| anyhow!("{} is not installed", label(kind)))?;
        let mut cmd = Command::new(&bin);
        cmd.args(args).current_dir(work_dir()?).env("PATH", path_for(&bin)).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
        quiet(&mut cmd);
        let mut child = cmd.spawn()?;
        let stdin = child.stdin.take().context("no stdin")?;
        let stdout = child.stdout.take().context("no stdout")?;
        let (tx, lines) = channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if serde_json::from_str::<Value>(&line).is_ok_and(|v| tx.send(v).is_err()) {
                    return;
                }
            }
        });
        Ok(Self { child, stdin, lines })
    }

    /// Send `line` and wait for the message that answers it.
    fn ask(&mut self, line: Value, answers: impl Fn(&Value) -> bool) -> Result<Value> {
        writeln!(self.stdin, "{line}")?;
        let start = Instant::now();
        loop {
            let left = Duration::from_secs(20).saturating_sub(start.elapsed());
            let v = self.lines.recv_timeout(left).map_err(|_| anyhow!("no answer from the CLI"))?;
            if answers(&v) {
                return Ok(v);
            }
        }
    }

    /// One JSON-RPC request to Codex.
    fn rpc(&mut self, id: u64, method: &str, params: Value) -> Result<Value> {
        let v = self.ask(json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}), |v| v.get("method").is_none() && v["id"].as_u64() == Some(id))?;
        match v.get("error") {
            Some(e) => Err(anyhow!("Codex: {e}")),
            None => Ok(v["result"].clone()),
        }
    }
}

impl Drop for Asked {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// The models a CLI offers, asked from the CLI itself; no model is called.
pub fn list_models(kind: Kind) -> Result<Vec<Listed>> {
    match kind {
        Kind::Claude => {
            let mut c = Asked::start(
                kind,
                &[
                    "-p", "--input-format", "stream-json", "--output-format", "stream-json", "--verbose", "--tools", "", "--setting-sources", "",
                    "--strict-mcp-config", "--no-session-persistence", "--disable-slash-commands",
                ],
            )?;
            let answer = c.ask(json!({"type": "control_request", "request_id": "models", "request": {"subtype": "initialize"}}), |v| v["type"] == "control_response");
            let list = answer.map(|v| claude_models(&v["response"]["response"]["models"])).unwrap_or_default();
            Ok(if list.is_empty() { claude_aliases() } else { list })
        }
        Kind::Codex => {
            let mut c = Asked::start(kind, &["app-server", "-c", "mcp_servers={}"])?;
            c.rpc(1, "initialize", json!({"clientInfo": {"name": "oxidive", "title": null, "version": env!("CARGO_PKG_VERSION")}, "capabilities": null}))?;
            writeln!(c.stdin, "{}", json!({"jsonrpc": "2.0", "method": "initialized"}))?;
            let list = c.rpc(2, "model/list", json!({}))?;
            // The user's own Codex settings can name another default than the
            // list does: a conversation that is never used tells which.
            let started = c.rpc(3, "thread/start", json!({"cwd": work_dir()?, "approvalPolicy": "never", "sandbox": "read-only", "ephemeral": true}));
            Ok(codex_models(&list["data"], started.ok().as_ref().and_then(|r| r["model"].as_str())))
        }
    }
}

/// For a Claude Code too old to list its models: the aliases it takes, with
/// no version, because it does not tell.
fn claude_aliases() -> Vec<Listed> {
    [("sonnet", "Sonnet (latest, balanced)"), ("opus", "Opus (latest, stronger)"), ("fable", "Fable (latest, strongest, slowest)"), ("haiku", "Haiku (latest, fastest)")]
        .map(|(id, name)| Listed { id: id.into(), name: name.into(), exact: String::new(), default: id == CLAUDE_DEFAULT })
        .into()
}

/// Claude Code's own list. Its "default" is Claude Code's, not Oxidive's: it
/// is kept, under its exact name, only when no other entry is that model.
fn claude_models(list: &Value) -> Vec<Listed> {
    let all: Vec<(&str, &str)> = list.as_array().into_iter().flatten().filter_map(|m| Some((m["value"].as_str()?, m["resolvedModel"].as_str()?))).filter(|(id, exact)| !id.is_empty() && !exact.is_empty()).collect();
    all.iter()
        .filter(|(id, exact)| *id != "default" || !all.iter().any(|(i, e)| *i != "default" && e == exact))
        .map(|(id, exact)| Listed { id: if *id == "default" { exact } else { id }.to_string(), name: pretty(exact), exact: exact.to_string(), default: *id == CLAUDE_DEFAULT })
        .collect()
}

/// Codex's own list (the models that see images, not hidden). `used` is the
/// model a conversation gets when none is named.
fn codex_models(list: &Value, used: Option<&str>) -> Vec<Listed> {
    let mut out: Vec<Listed> = list
        .as_array()
        .into_iter()
        .flatten()
        .filter(|m| !m["hidden"].as_bool().unwrap_or(false) || m["id"].as_str() == used)
        .filter(|m| m["inputModalities"].as_array().map(|a| a.iter().any(|x| x == "image")).unwrap_or(true))
        .filter_map(|m| {
            let id = m["id"].as_str().filter(|i| !i.is_empty())?;
            let name = m["displayName"].as_str().filter(|n| !n.is_empty()).unwrap_or(id);
            let exact = m["model"].as_str().filter(|x| !x.is_empty()).unwrap_or(id);
            Some(Listed { id: id.into(), name: name.into(), exact: exact.into(), default: m["isDefault"].as_bool().unwrap_or(false) })
        })
        .collect();
    if let Some(used) = used {
        if !out.iter().any(|m| m.id == used || m.exact == used) {
            out.insert(0, Listed { id: used.into(), name: pretty(used), exact: used.into(), default: true });
        }
        for m in &mut out {
            m.default = m.id == used || m.exact == used;
        }
    }
    out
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
    /// The exact model that answers, as the CLI reports it.
    exact: Arc<Mutex<String>>,
    dir: PathBuf,
    frame: Option<Vec<u8>>,
    waiting_frame: bool,
    inflight: bool,
    /// Tool results waiting to go with the next screenshot.
    pending: Vec<String>,
    turn: usize,
    /// The longest an answer has taken in this conversation; None before the first.
    slowest: Option<Duration>,
    /// Answers given up that are still to come: each turn ends with one,
    /// also when it was cut off, and these are dropped.
    given_up: usize,
    /// Codex: the turn it works on now; empty between turns.
    running: Arc<Mutex<String>>,
    /// Whether a silence before the first answer is cut short.
    quick: bool,
    /// Claude Code: the answer it is writing now, as far as it has come.
    so_far: Arc<Mutex<String>>,
}

/// A first answer takes 2 s in the middle and 6 s at the slow end with the
/// models that `quick` stands for; one that takes this long hardly ever comes.
const FIRST_PATIENCE: Duration = Duration::from_secs(if cfg!(test) { 1 } else { 10 });

/// No silence shorter than this is taken for a lost answer. Codex is not
/// heard while it writes, so a long answer of its own looks like silence.
const fn least_patience(kind: Kind) -> Duration {
    Duration::from_secs(if cfg!(test) { 1 } else if matches!(kind, Kind::Claude) { 8 } else { 10 })
}

/// How long to wait for an answer. A CLI now and then goes silent for good,
/// in a conversation that answered within seconds until then: that shows
/// long before `limit`. One without an answer yet gets `FIRST_PATIENCE` when
/// it is `quick`, else all of `limit`.
fn patience(kind: Kind, slowest: Option<Duration>, quick: bool, limit: Duration) -> Duration {
    match slowest {
        Some(s) => (s * 3).max(least_patience(kind)).min(limit),
        None if quick => FIRST_PATIENCE.min(limit),
        None => limit,
    }
}

/// The models whose first answers were measured. Others may need longer.
fn answers_quickly(kind: Kind, model: Option<&str>) -> bool {
    matches!(kind, Kind::Claude) && model.unwrap_or(CLAUDE_DEFAULT).contains("sonnet")
}

/// What Codex must not do in Oxidive's own session: use tools of its own, or
/// run what the user hooked to their own work with it.
const CODEX_OFF: [&str; 15] = [
    "shell_tool", "unified_exec", "apps", "plugins", "browser_use", "browser_use_external", "computer_use", "image_generation",
    "multi_agent", "view_image", "in_app_browser", "collaboration_modes", "shell_snapshot", "remote_plugin", "hooks",
];

impl CliSession {
    /// A conversation with a shell script in place of Claude Code.
    #[cfg(test)]
    pub fn scripted(sh: &str) -> Self {
        Self::scripted_as(Kind::Claude, sh)
    }

    /// The same for either CLI.
    #[cfg(test)]
    pub fn scripted_as(kind: Kind, sh: &str) -> Self {
        Self::scripted_with(kind, sh, channel().0)
    }

    #[cfg(test)]
    fn scripted_with(kind: Kind, sh: &str, rpc: Sender<(u64, Result<Value>)>) -> Self {
        let mut child = Command::new("/bin/sh").args(["-c", sh]).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
        let (tx, replies) = channel();
        let exact = Arc::new(Mutex::new(String::new()));
        let (out, e) = (child.stdout.take().unwrap(), exact.clone());
        let stdin = Arc::new(Mutex::new(child.stdin.take().unwrap()));
        let running = Arc::new(Mutex::new(String::new()));
        let (i, turn) = (stdin.clone(), running.clone());
        let so_far = Arc::new(Mutex::new(String::new()));
        let w = so_far.clone();
        std::thread::spawn(move || match kind {
            Kind::Claude => read_claude(out, tx, &e, &w),
            Kind::Codex => read_codex(out, i, tx, rpc, &e, &turn),
        });
        Self {
            kind,
            stdin,
            child,
            replies,
            thread: String::new(),
            next_id: Arc::new(Mutex::new(1)),
            model: None,
            exact,
            dir: std::env::temp_dir(),
            frame: None,
            waiting_frame: false,
            inflight: false,
            pending: Vec::new(),
            turn: 0,
            slowest: None,
            given_up: 0,
            running: running.clone(),
            quick: true,
            so_far,
        }
    }

    pub fn new(url: &str, system: &str, declarations: &Value) -> Result<Self> {
        let (kind, model) = parse(url).ok_or_else(|| anyhow!("not a command-line planner: {url}"))?;
        let bin = find_binary(kind).ok_or_else(|| {
            anyhow!("{} is not installed: install it and sign in, or pick another planner in Settings", label(kind))
        })?;
        let dir = work_dir()?;
        let text = instructions(system, declarations);
        let mut cmd = Command::new(&bin);
        cmd.current_dir(&dir).env("PATH", path_for(&bin)).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
        quiet(&mut cmd);
        match kind {
            Kind::Claude => {
                cmd.args([
                    "-p", "--input-format", "stream-json", "--output-format", "stream-json", "--verbose", "--include-partial-messages",
                    "--tools", "", "--setting-sources", "", "--strict-mcp-config", "--no-session-persistence",
                    "--disable-slash-commands", "--effort", "low", "--system-prompt",
                ]);
                cmd.arg(&text);
                cmd.args(["--model", model.as_deref().unwrap_or(CLAUDE_DEFAULT)]);
            }
            Kind::Codex => {
                cmd.arg("app-server");
                for f in CODEX_OFF {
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
        let exact = Arc::new(Mutex::new(String::new()));
        let quick = answers_quickly(kind, model.as_deref());
        let running = Arc::new(Mutex::new(String::new()));
        let so_far = Arc::new(Mutex::new(String::new()));
        let mut s = Self {
            so_far: so_far.clone(),
            kind,
            child,
            stdin: stdin.clone(),
            replies: rx,
            thread: String::new(),
            next_id,
            model,
            exact: exact.clone(),
            dir,
            frame: None,
            waiting_frame: false,
            inflight: false,
            pending: Vec::new(),
            turn: 0,
            slowest: None,
            given_up: 0,
            running: running.clone(),
            quick,
        };
        match kind {
            Kind::Claude => {
                std::thread::spawn(move || read_claude(stdout, tx, &exact, &so_far));
            }
            Kind::Codex => {
                let (rpc_tx, rpc_rx) = channel();
                std::thread::spawn(move || read_codex(stdout, stdin, tx, rpc_tx, &exact, &running));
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
                    Ok((_, Ok(r))) if signed_out(&r) => bail!(SIGNED_OUT),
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
        // The answer takes over a second: `read_codex` looks for it.
        self.rpc("account/read", json!({"refreshToken": false}))?;
        // The user's own servers: `mcp_servers={}` leaves them on.
        let id = self.rpc("config/read", json!({"includeLayers": false}))?;
        let off: serde_json::Map<String, Value> = match wait(id) {
            Ok(c) => c["config"]["mcp_servers"].as_object().into_iter().flatten().filter(|(k, _)| k.chars().all(|c| c.is_ascii_alphanumeric() || "-_".contains(c))).map(|(k, _)| (format!("mcp_servers.{k}.enabled"), json!(false))).collect(),
            Err(e) if e.to_string() == SIGNED_OUT => return Err(e),
            Err(_) => Default::default(),
        };
        let id = self.rpc(
            "thread/start",
            json!({"cwd": self.dir, "approvalPolicy": "never", "sandbox": "read-only", "ephemeral": true, "baseInstructions": text, "model": self.model, "config": off}),
        )?;
        let r = wait(id)?;
        self.thread = r["thread"]["id"].as_str().context("Codex gave no conversation id")?.to_string();
        note_model(&self.exact, &r["model"]);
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
                let input = codex_input(&body, frame.as_deref());
                self.rpc("turn/start", json!({"threadId": self.thread, "input": input, "effort": "low"}))?;
            }
        }
        self.inflight = true;
        Ok(())
    }
}

/// What a Codex turn is sent. The screenshot goes in the message, never as a
/// file: a picture of the screen must not stay on the disk after the task.
fn codex_input(text: &str, frame: Option<&[u8]>) -> Value {
    let mut input = vec![json!({"type": "text", "text": text, "text_elements": []})];
    if let Some(f) = frame {
        let data = base64::engine::general_purpose::STANDARD.encode(f);
        input.push(json!({"type": "image", "url": format!("data:image/jpeg;base64,{data}")}));
    }
    input.into()
}

/// Keep the model a CLI says it uses. Claude Code writes its own error
/// messages under the name "<synthetic>".
fn note_model(exact: &Mutex<String>, said: &Value) {
    if let Some(m) = said.as_str().map(str::trim).filter(|m| !m.is_empty() && !m.starts_with('<')) {
        *exact.lock().unwrap() = m.to_string();
    }
}

/// Claude Code: the assistant's text of each turn, sent when its result
/// line arrives. Until then what has come of it stands in `so_far`.
fn read_claude(out: impl std::io::Read, tx: Sender<Result<String>>, exact: &Mutex<String>, so_far: &Mutex<String>) {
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
                note_model(exact, &v["model"]);
            }
            Some("stream_event") => {
                if let Some(t) = v["event"]["delta"]["text"].as_str() {
                    so_far.lock().unwrap().push_str(t);
                }
            }
            Some("assistant") => {
                // The model of this very answer: Claude Code can fall back to another.
                note_model(exact, &v["message"]["model"]);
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
                so_far.lock().unwrap().clear();
                if tx.send(r).is_err() {
                    return;
                }
            }
            _ => {}
        }
    }
    let _ = tx.send(Err(anyhow!("Claude Code stopped. Is it signed in? Run `claude` in Terminal")));
}

const SIGNED_OUT: &str = "Codex: not logged in";

/// Codex's answer about the account when it needs one and has none.
fn signed_out(answer: &Value) -> bool {
    answer["account"].is_null() && answer["requiresOpenaiAuth"] == true
}

/// Codex app-server: answers to our requests go to `rpc`; each finished
/// turn's last message goes to `tx`. Every approval it asks for is declined.
fn read_codex(out: impl std::io::Read, stdin: Arc<Mutex<ChildStdin>>, tx: Sender<Result<String>>, rpc: Sender<(u64, Result<Value>)>, exact: &Mutex<String>, running: &Mutex<String>) {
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
            if r.as_ref().is_ok_and(signed_out) && tx.send(Err(anyhow!(SIGNED_OUT))).is_err() {
                return;
            }
            let _ = rpc.send((id, r));
            continue;
        }
        if !method.is_empty() && v.get("id").is_some() {
            // A request from Codex: a command, a file change, a permission.
            let _ = writeln!(stdin.lock().unwrap(), "{}", json!({"jsonrpc": "2.0", "id": v["id"], "result": {"decision": "decline"}}));
            continue;
        }
        match method {
            "turn/started" => *running.lock().unwrap() = v["params"]["turn"]["id"].as_str().unwrap_or("").to_string(),
            "item/completed" => {
                let item = &v["params"]["item"];
                if item["type"] == "agentMessage" {
                    text = item["text"].as_str().unwrap_or("").to_string();
                }
            }
            "turn/completed" => {
                let turn = &v["params"]["turn"];
                running.lock().unwrap().clear();
                let r = if turn["status"] == "failed" {
                    Err(anyhow!("Codex: {}", turn["error"]["message"].as_str().unwrap_or("the turn failed")))
                } else {
                    Ok(std::mem::take(&mut text))
                };
                if tx.send(r).is_err() {
                    return;
                }
            }
            "model/rerouted" => note_model(exact, &v["params"]["toModel"]),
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
    fn alive(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    /// The CLI shortens a long conversation by itself.
    fn forgets_unseen(&self) -> bool {
        true
    }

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
        let patience = patience(self.kind, self.slowest, self.quick, limit);
        let (mut read, mut heard) = (0, start);
        let text = loop {
            // What is still to come of a turn that was given up is not this one's.
            if self.given_up == 0 {
                let now = self.so_far.lock().unwrap().clone();
                let cut = (now.len() > read).then(|| runs_away(&now)).flatten();
                if now.len() != read {
                    heard = Instant::now();
                }
                read = now.len();
                if let Some(i) = cut {
                    self.give_up()?;
                    break now[..i].to_string();
                }
            }
            if cancel() {
                return Ok(vec![Event::Interrupted]);
            }
            // Still writing, but a dozen actions and no end: lost as well.
            let endless = start.elapsed() > patience && self.so_far.lock().unwrap().matches("</invoke>").count() > 12;
            if heard.elapsed() > patience || endless || start.elapsed() > limit {
                bail!("{} sent nothing for {} s", label(self.kind), start.elapsed().as_secs());
            }
            match self.replies.recv_timeout(Duration::from_millis(50)) {
                // The end of a turn that was given up, as an error or not.
                Ok(_) if self.given_up > 0 => self.given_up -= 1,
                Ok(r) => break r?,
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
                Err(_) => bail!("{} stopped", label(self.kind)),
            }
        };
        self.inflight = false;
        self.slowest = self.slowest.max(Some(start.elapsed()));
        let (calls, said) = parse_answer(&text, self.turn);
        if calls.is_empty() && said.is_empty() && !text.trim().is_empty() {
            self.pending.push("Your last reply had no action that could be read, so nothing was done. Reply with exactly one JSON object, as described under How to answer.".into());
        }
        let mut out = Vec::new();
        if !said.is_empty() {
            out.push(Event::Said(said));
        }
        out.push(if calls.is_empty() { Event::TurnComplete } else { Event::Calls(calls) });
        Ok(out)
    }

    fn model(&self) -> Option<String> {
        Some(self.exact.lock().unwrap().clone()).filter(|m| !m.is_empty())
    }

    fn can_give_up(&self) -> bool {
        true
    }

    /// Both CLIs take an order to stop the turn and keep the conversation:
    /// checked with Claude Code 2.1.358 and Codex 0.180.0. A turn that had
    /// just ended is no trouble: its answer is dropped like the others. A CLI
    /// that ignores the order answers late, and nothing is lost.
    fn give_up(&mut self) -> Result<()> {
        if !std::mem::take(&mut self.inflight) {
            return Ok(());
        }
        match self.kind {
            Kind::Claude => {
                let id = format!("stop-{}", self.turn);
                writeln!(self.stdin.lock().unwrap(), "{}", json!({"type": "control_request", "request_id": id, "request": {"subtype": "interrupt"}}))?;
                self.given_up += 1;
            }
            Kind::Codex => {
                // The turn's id comes a few milliseconds after it was sent.
                let start = Instant::now();
                loop {
                    match self.replies.recv_timeout(Duration::from_millis(5)) {
                        // An earlier turn that was given up.
                        Ok(_) if self.given_up > 0 => self.given_up -= 1,
                        Ok(_) => return Ok(()),
                        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                        Err(_) => bail!("{} stopped", label(self.kind)),
                    }
                    let turn = self.running.lock().unwrap().clone();
                    if self.given_up == 0 && !turn.is_empty() {
                        self.rpc("turn/interrupt", json!({"threadId": self.thread, "turnId": turn}))?;
                        self.given_up += 1;
                        return Ok(());
                    }
                    if start.elapsed() > Duration::from_secs(2) {
                        bail!("Codex did not start its turn");
                    }
                }
            }
        }
        Ok(())
    }

    fn handle(&self) -> Option<String> {
        None
    }

    fn take_your_time(&mut self) {
        self.quick = false;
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

    /// Codex's start against a script that answers each question by its name,
    /// the one about the account only after `account` has run.
    fn codex_starts(account: &str) -> (CliSession, Result<()>, Vec<Value>, Duration) {
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let asked = std::env::temp_dir().join(format!("oxidive-codex-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
        let sh = format!(
            r#"while read -r l; do printf '%s\n' "$l" >> '{}'; i=$(printf '%s' "$l" | sed -n 's/.*"id":\([0-9]*\).*/\1/p')
            case "$l" in
            *'"initialize"'*) echo '{{"id":'$i',"result":{{}}}}';;
            *'account/read'*) (i=$i; {account}) & ;;
            *'config/read'*) echo '{{"id":'$i',"result":{{"config":{{"mcp_servers":{{"notes":{{"command":"n"}},"a.b":{{"command":"m"}}}}}}}}}}';;
            *'thread/start'*) echo '{{"id":'$i',"result":{{"thread":{{"id":"t1"}},"model":"m"}}}}';;
            *'turn/start'*) echo '{{"id":'$i',"result":{{}}}}';;
            esac; done"#,
            asked.display()
        );
        let (tx, rpc) = channel();
        let mut s = CliSession::scripted_with(Kind::Codex, &sh, tx);
        let t = Instant::now();
        let r = s.codex_start(&rpc, "be brief");
        let took = t.elapsed();
        let lines = std::fs::read_to_string(&asked).unwrap_or_default().lines().filter_map(|l| serde_json::from_str(l).ok()).collect();
        let _ = std::fs::remove_file(&asked);
        (s, r, lines, took)
    }

    #[test]
    fn codex_starts_without_waiting_for_the_account() {
        let (_s, r, _, took) = codex_starts(r#"sleep 2; echo '{"id":'$i',"result":{"account":{"type":"chatgpt"},"requiresOpenaiAuth":true}}'"#);
        assert!(r.is_ok() && took < Duration::from_millis(1500), "{r:?} {took:?}");
    }

    #[test]
    fn signed_out_of_codex_is_told_whenever_it_is_known() {
        let out = |wait: &str| format!(r#"sleep {wait}; echo '{{"id":'$i',"result":{{"account":null,"requiresOpenaiAuth":true}}}}'"#);
        let (mut s, r, _, _) = codex_starts(&out("1"));
        assert!(r.is_ok(), "{r:?}");
        // On a slow machine the silence before a first answer is cut earlier.
        s.quick = false;
        s.send_text("open the notes").unwrap();
        let e = s.next_events(Duration::from_secs(10), &|| false).unwrap_err().to_string();
        assert!(e.contains("not logged in"), "{e}");
        // Codex with another provider needs no account.
        let (mut s, r, _, _) = codex_starts(r#"echo '{"id":'$i',"result":{"account":null,"requiresOpenaiAuth":false}}'"#);
        assert!(r.is_ok(), "{r:?}");
        s.send_text("open the notes").unwrap();
        let e = s.next_events(Duration::from_secs(2), &|| false).unwrap_err().to_string();
        assert!(e.contains("sent nothing"), "{e}");
    }

    #[test]
    fn oxidives_codex_leaves_the_users_own_servers_off() {
        let (_s, r, asked, _) = codex_starts(":");
        assert!(r.is_ok(), "{r:?}");
        let start = asked.iter().find(|v| v["method"] == "thread/start").unwrap();
        // A name with a dot can't be told in a setting's path.
        assert_eq!(start["params"]["config"], json!({"mcp_servers.notes.enabled": false}));
        assert!(CODEX_OFF.contains(&"hooks"));
    }

    #[test]
    fn a_tool_between_two_tags_is_a_broken_action() {
        assert!(broken_action("<drag>\nlabel: Logo\nx: 320\nto_x: 641\n</drag>"));
        assert!(!broken_action("Press <key> to go on: any key will do."));
        // One line over and over, after words that announce a step.
        let looped = format!("I'll open the list first.\n\n{}", "<note>next step</note>\n\n".repeat(8));
        assert!(broken_action(&looped) && parse_answer(&looped, 1).1.is_empty());
        // A short piece, on lines of its own or on one.
        let br = format!("The text ends with \"bread\" and no trailing newline. I'll type a blank line, then eggs.{}", "\n\n\n<br>".repeat(299));
        assert!(broken_action(&br) && parse_answer(&br, 1).1.is_empty());
        for piece in ["<br>", "I'll look. ", "- ", "\n\n…"] {
            assert!(broken_action(&format!("I'll open it now. {}", piece.repeat(130))), "{piece}");
        }
        // Long answers, lists and tables that repeat much and say something.
        let days = (1..=40).map(|d| format!("- {d} May: closed, no price given\n")).collect::<String>();
        let table = format!("| Name | Price |\n|{}|{}|\n{}", "-".repeat(30), "-".repeat(30), (1..=20).map(|i| format!("| Lamp {i} | {}.00 |\n", i * 7)).collect::<String>());
        let zeros = format!("The column reads: {}", "0 0 0 1 ".repeat(40));
        let rule = format!("Here is the note.\n{}\nMilk, bread and eggs are still on the list, and the shop closes at six today, so go before that. The rest can wait until the weekend, when it opens again at nine.", "-".repeat(130));
        for good in [days, table, zeros, rule, "ha ha ha ha ha ha ha ha ha".to_string()] {
            assert!(!broken_action(&good), "{good}");
        }
        assert!(!broken_action("0\n0\n0\n0\n0\n0\n0") && !broken_action("Monday: closed today\nMonday: closed today\nTuesday: open"));
    }

    #[test]
    fn steps_in_two_forms_in_one_reply_all_count() {
        let names = |t: &str| {
            let (calls, said) = parse_answer(t, 3);
            (calls.iter().map(|c| format!("{} {}", c.id, c.name)).collect::<Vec<_>>(), said)
        };
        let done = "<invoke name=\"done\">\n<parameter name=\"summary\">Typed 1040.</parameter>\n</invoke>";
        let json = "{\"say\":\"Typing.\",\"calls\":[{\"name\":\"type_text\",\"args\":{\"label\":\"Temperature\",\"text\":\"1040\"}}]}";
        assert_eq!(names(&format!("{json}\n\n{done}")), (vec!["t3c0 type_text".into(), "t3c1 done".into()], "Typing.".into()));
        // The first step cannot be read: nothing after it, least of all done.
        assert_eq!(names(&format!("{}\n{done}", &json[..json.len() - 12])).0, Vec::<String>::new());
        // Plain words before the markup are words, as before.
        assert_eq!(names(&format!("Ok.\n{done}")), (vec!["t3c0 done".into()], "Ok.".into()));
    }

    #[test]
    fn addresses_name_the_cli_and_model() {
        assert_eq!(parse("cli:claude"), Some((Kind::Claude, None)));
        assert_eq!(parse("cli:codex:gpt-6.1-sol"), Some((Kind::Codex, Some("gpt-6.1-sol".into()))));
        assert_eq!(parse("https://x"), None);
        assert_eq!(parse("cli:other"), None);
    }

    #[test]
    fn a_silence_is_cut_short_only_after_quick_answers() {
        let s = Duration::from_secs;
        assert_eq!(patience(Kind::Claude, None, false, s(45)), s(45), "a first answer gets all the time");
        assert_eq!(patience(Kind::Claude, None, true, s(45)), FIRST_PATIENCE, "unless the model is known to be quick");
        assert_eq!(patience(Kind::Claude, Some(Duration::from_millis(1)), true, s(45)), least_patience(Kind::Claude));
        assert_eq!(patience(Kind::Claude, Some(s(6)), true, s(45)), s(18), "a slower model gets more");
        assert_eq!(patience(Kind::Claude, Some(s(30)), true, s(45)), s(45));
    }

    #[test]
    fn only_a_measured_model_is_hurried_and_only_once() {
        assert!(answers_quickly(Kind::Claude, None));
        assert!(answers_quickly(Kind::Claude, Some("claude-sonnet-5-5")));
        assert!(!answers_quickly(Kind::Claude, Some("opus")));
        assert!(!answers_quickly(Kind::Codex, None));
        let slow = r#"read a; sleep 2; echo '{"type":"assistant","message":{"content":[{"type":"text","text":"{\"say\":\"hello\",\"calls\":[]}"}]}}'; echo '{"type":"result","is_error":false,"result":""}'; sleep 5"#;
        let wait = |renewed: bool| {
            let mut c = CliSession::scripted(slow);
            if renewed {
                c.take_your_time();
            }
            c.send_turn("hi").unwrap();
            c.next_events(Duration::from_secs(45), &|| false).map(|e| format!("{e:?}")).map_err(|e| format!("{e:#}"))
        };
        assert!(wait(false).unwrap_err().contains("sent nothing"));
        assert!(wait(true).unwrap().contains("hello"), "the one after a silence is not cut short");
    }

    #[test]
    fn a_long_answer_that_is_still_being_written_is_no_silence() {
        let part = |t: &str| json!({"type": "stream_event", "event": {"type": "content_block_delta", "delta": {"type": "text_delta", "text": t}}}).to_string();
        let sh = format!(
            r#"read a; for i in 1 2 3 4 5; do echo '{}'; sleep 0.4; done; echo '{{"type":"assistant","message":{{"content":[{{"type":"text","text":"{{\"say\":\"hello\",\"calls\":[]}}"}}]}}}}'; echo '{{"type":"result","is_error":false,"result":""}}'; sleep 5"#,
            part("more ")
        );
        let mut c = CliSession::scripted(&sh);
        c.send_turn("hi").unwrap();
        let got = c.next_events(Duration::from_secs(45), &|| false).map(|e| format!("{e:?}")).map_err(|e| format!("{e:#}"));
        assert!(got.as_ref().is_ok_and(|g| g.contains("hello")), "{got:?}");
    }

    #[test]
    fn a_reply_that_makes_up_its_own_results_ends_before_them() {
        let call = |x: &str| format!(r#"{{"say":"","calls":[{{"name":"click","args":{{"label":"{x}"}}}}]}}"#);
        for made in ["<tool_result>\nfield_now_reads: Green", "<execution_result>\nTool results:\n- click: ok", "<function_results>"] {
            // What it plans after results that never were does not count.
            let t = format!("{}\n{}\n\n\n{made}\n\n{}", call("Lưu"), call("Send"), call("Pay"));
            let cut = runs_away(&t).unwrap_or_else(|| panic!("{made}"));
            let (calls, _) = parse_answer(&t[..cut], 1);
            assert_eq!(calls.iter().map(|c| c.args["label"].as_str().unwrap()).collect::<Vec<_>>(), ["Lưu", "Send"]);
        }
        // Whatever they look like, and in a fence too: long words after the
        // calls carry nothing out.
        let t = format!("```json\n{}\n```\n\n{}", call("Lưu"), "Result: saved. The page shows it.\n".repeat(12));
        assert_eq!(parse_answer(&t[..runs_away(&t).expect("words without end")], 1).0.len(), 1);
        for t in [format!("{}\nI saved it.", call("a")), format!("{}\n<function_calls>\n<invoke name=\"type_text\"><parameter name=\"text\">{}", call("a"), "word ".repeat(100))] {
            assert_eq!(runs_away(&t), None, "{t}");
        }
        // Words of a page inside a call, a call still being written, and
        // another way to write the next call are none.
        for t in [call("<tool_result>"), format!("{}\n<tool_res", call("a")), format!("{}\n{{\"say\":\"<tool_result>", call("a")), format!("{}\n<invoke name=\"click\">", call("a")), "<tool_result>\nx".into()] {
            assert_eq!(runs_away(&t), None, "{t}");
        }
    }

    #[test]
    fn a_reply_that_runs_away_is_cut_off() {
        let wait = "<invoke name=\"wait\">\n<parameter name=\"saw\">still waiting</parameter>\n<parameter name=\"seconds\">60</parameter>\n</invoke>\n\n";
        let bare = "<invoke name=\"click\">\n</invoke>\n\n";
        let key = "<invoke name=\"key\">\n<parameter name=\"combo\">right</parameter>\n</invoke>\n\n";
        let head = "Asked.\n\n<invoke name=\"click\">\n<parameter name=\"label\">Ask</parameter>\n</invoke>\n\n";
        let scroll = "<invoke name=\"scroll\">\n<parameter name=\"label\">Old school</parameter>\n<parameter name=\"amount\">-8</parameter>\n</invoke>\n\n";
        let twice = format!("{}</invoke>\n\n", scroll.trim_end());
        for one in [wait, bare, scroll, twice.as_str()] {
            assert_eq!(runs_away(&format!("{head}{}", one.repeat(4))), None);
            let t = format!("{head}{}<invoke na", one.repeat(9));
            let (calls, said) = parse_answer(&t[..runs_away(&t).unwrap()], 1);
            assert_eq!((calls.len(), said.as_str()), (3, "Asked."), "{calls:?}");
        }
        // A call that is closed over and over: it is carried out as it stands.
        for gap in ["\n", "\n\n"] {
            let t = format!("{head}{key}{}</inv", format!("</invoke>{gap}").repeat(3));
            let (calls, said) = parse_answer(&t[..runs_away(&t).unwrap()], 1);
            assert_eq!((calls.len(), said.as_str(), calls[1].args["combo"].as_str()), (2, "Asked.", Some("right")), "{calls:?}");
        }
        assert_eq!(runs_away(&format!("{head}</invoke>\n{key}")), None);
        // The same key again and again may be meant, and so may waits between keys.
        assert_eq!(runs_away(&key.repeat(12)), None);
        assert!(runs_away(&key.repeat(60)).is_some());
        assert_eq!(runs_away(&format!("{key}{wait}").repeat(8)), None);
        // In a conversation: the turn is stopped, the next one is answered.
        let part = |t: &str| json!({"type": "stream_event", "event": {"type": "content_block_delta", "delta": {"type": "text_delta", "text": t}}}).to_string().replace('\\', "\\\\");
        let full = |t: &str| json!({"type": "assistant", "message": {"content": [{"type": "text", "text": t}]}}).to_string().replace('\\', "\\\\");
        let end = r#"{"type":"result","is_error":false,"result":""}"#;
        let sh = format!(
            "read a; for i in 1 2 3 4 5 6 7 8 9; do echo '{}'; done; read b; case \"$b\" in *interrupt*) echo '{end}';; esac; read c; echo '{}'; echo '{end}'; sleep 5",
            part(bare), full("{\"say\":\"hello\",\"calls\":[]}")
        );
        let mut c = CliSession::scripted(&sh);
        c.take_your_time();
        c.send_turn("hi").unwrap();
        let start = Instant::now();
        let got = c.next_events(Duration::from_secs(8), &|| false).unwrap();
        assert!(matches!(&got[..], [Event::Calls(l)] if l.len() == 2), "{got:?}");
        assert!(start.elapsed() < Duration::from_secs(4));
        c.send_turn("go on").unwrap();
        let got = format!("{:?}", c.next_events(Duration::from_secs(8), &|| false).unwrap());
        assert!(got.contains("hello"), "{got}");
    }

    #[test]
    fn answers_become_calls() {
        let (calls, said) = parse_answer("```json\n{\"say\":\"Opening it\",\"calls\":[{\"name\":\"open_app\",\"args\":{\"name\":\"Calculator\"}},{\"name\":\"done\",\"args\":{\"summary\":\"ok\"}}]}\n```", 3);
        assert_eq!(said, "Opening it");
        assert_eq!(calls.len(), 2);
        assert_eq!((calls[0].name.as_str(), calls[0].args["name"].as_str(), calls[1].id.as_str()), ("open_app", Some("Calculator"), "t3c1"));
        // The markup inside the words of a JSON reply that has no calls.
        let (calls, said, whole) = parse_reply("{\"say\":\"Undo it.\\n<invoke name=\\\"click\\\">\\n<parameter name=\\\"label\\\">7</parameter>\\n</invoke>\",\"calls\":[]}", 2);
        assert!(whole && calls.len() == 1 && calls[0].args["label"] == "7" && said == "Undo it.", "{calls:?} {said}");
        let (calls, _) = parse_answer("Ok.\n<invoke name=\"click\">\n<parameter name=\"label\">7</parameter>\n<parameter name=\"x\">120</parameter>\n</invoke>", 2);
        assert_eq!((calls[0].name.as_str(), calls[0].args["label"].as_str(), calls[0].args["x"].as_i64()), ("click", Some("7"), Some(120)));
        // An empty call before the real one, as Claude Code sends it at times.
        let (calls, _) = parse_answer("<invoke name=\"click\">\n</invoke>\n</invoke>\n\n{\"say\":\"\",\"calls\":[{\"name\":\"click\",\"args\":{\"label\":\"Save\",\"x\":80}}]}", 2);
        assert_eq!((calls.len(), calls[0].args["label"].as_str()), (1, Some("Save")));
        // Empty and nothing after it: the call is passed on, and goes back
        // to the planner as one without its arguments.
        for empty in ["<invoke name=\"click\">\n</invoke>", "{\"say\":\"\",\"calls\":[{\"name\":\"click\",\"args\":{}}]}", "{\"say\":\"\",\"calls\":[{\"name\":\"click\"}]}"] {
            let (calls, _) = parse_answer(empty, 2);
            assert_eq!((calls.len(), calls[0].name.as_str(), &calls[0].args), (1, "click", &json!({})), "{empty}");
        }
        // The same call in both ways runs once.
        let (calls, _) = parse_answer("<invoke name=\"click\">\n<parameter name=\"label\">7</parameter>\n</invoke>\n{\"say\":\"\",\"calls\":[{\"name\":\"click\",\"args\":{\"label\":\"7\"}}]}", 2);
        assert_eq!(calls.len(), 1);
        let (calls, said) = parse_answer("{\"say\":\"A\",\"calls\":[{\"name\":\"open_url\",\"args\":{\"url\":\"https://example.com\"}}]}\n{\"say\":\"B\",\"calls\":[{\"name\":\"done\",\"args\":{}}]}", 4);
        assert_eq!((calls.len(), calls[1].name.as_str(), said.as_str()), (2, "done", "A B"));
        for broken in ["<call>\n\n\n<call>\n\n\n<call>", "<drag label=\"title\" x=\"560\" y=\"410\" to_label=\"lane 2\" to_x=\"398\" to_y=\"410\"></drag>", "Now the end.\n<drag label=\"cạnh phải\" x=\"748\" />", "<click label=\"7\" x=\"1\"", "{\"say\":\"<drag label=\\\"title\\\" x=\\\"560\\\"></drag>\",\"calls\":[]}", "Đang sửa.<call>\n<call>", "<invoke name=", "<parameter name=\"scroll\">\n<parameter name=\"label\">Results</parameter>\n</parameter>\n</invoke>"] {
            assert_eq!(parse_answer(broken, 1), (Vec::new(), String::new()), "{broken}");
        }
        for broken in [
            // As Claude Code sent it once, and other ways to break it.
            "{{\"say\": \"Clicking\", \"calls\": [{\"name\": \"click\", \"args\": {\"x\": 1, \"y\": 2}}]}}",
            "{\"say\": \"Clicking\", \"calls\": [{\"name\": \"click\", \"args\": {\"x\": 1",
            "{\"say\": \"Clicking\"} {\"calls\": [{\"name\": \"click\"",
            "{\"say\": \"Clicking\", \"calls\": [{\"args\": {\"x\": 1}}]}",
            "{\"say\": \"Clicking\", \"calls\": {\"name\": \"click\"}}",
            "{\"name\": \"click\", \"args\": {\"x\": 1}}",
            "Now I click. {\"name\": \"click\", \"args\": {x: 1}}",
            "```json\n{say: \"Clicking\"}\n```",
        ] {
            assert_eq!(parse_answer(broken, 1), (Vec::new(), String::new()), "{broken}");
        }
        // What follows a broken call was planned to come after it.
        let (calls, _) = parse_answer("{\"say\":\"\",\"calls\":[{\"name\":\"key\",\"args\":{}},{\"args\":{}},{\"name\":\"done\",\"args\":{}}]}", 1);
        assert_eq!(calls.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["key"]);
        for words in ["{\"say\": \"The file has {\\\"name\\\": 1}\", \"calls\": []}", "The size is {small}."] {
            assert!(!parse_answer(words, 1).1.is_empty(), "{words}");
        }
        let (calls, said) = parse_answer("I am not sure what to do.", 1);
        assert!(calls.is_empty());
        assert_eq!(said, "I am not sure what to do.");
    }

    #[test]
    fn codex_gets_the_screen_in_the_message_not_as_a_file() {
        let v = codex_input("Go.", Some(b"abc"));
        assert_eq!(v[1], json!({"type": "image", "url": "data:image/jpeg;base64,YWJj"}));
        assert_eq!(codex_input("Go.", None).as_array().unwrap().len(), 1);
    }

    #[test]
    fn model_ids_read_as_names() {
        for (id, name) in [
            ("claude-sonnet-5-6", "Claude Sonnet 5.6"),
            ("claude-haiku-4-5-20251001", "Claude Haiku 4.5"),
            ("claude-opus-5-6[1m]", "Claude Opus 5.6 (1M)"),
            ("gpt-6.3-astra", "GPT-6.3-Astra"),
            ("gpt-6.1", "GPT-6.1"),
            ("sonnet", "sonnet"),
            ("claude-", "claude-"),
            ("gpt-", "gpt-"),
            ("gemini-3.8-live", "gemini-3.8-live"),
        ] {
            assert_eq!(pretty(id), name);
        }
    }

    #[test]
    fn claude_lists_the_version_behind_each_alias() {
        let l = claude_models(&json!([
            {"value": "default", "resolvedModel": "claude-opus-5-6"},
            {"value": "opus", "resolvedModel": "claude-opus-5-6"},
            {"value": "sonnet", "resolvedModel": "claude-sonnet-5-6"},
            {"value": "old"},
        ]));
        let l: Vec<_> = l.iter().map(|m| (m.id.as_str(), m.name.as_str(), m.exact.as_str(), m.default)).collect();
        assert_eq!(l, [("opus", "Claude Opus 5.6", "claude-opus-5-6", false), ("sonnet", "Claude Sonnet 5.6", "claude-sonnet-5-6", true)]);
        // The default is the only way to that model: kept, by its exact name.
        let l = claude_models(&json!([{"value": "default", "resolvedModel": "claude-opus-5-6"}, {"value": "haiku", "resolvedModel": "claude-haiku-5-5"}]));
        assert_eq!(l[0].id, "claude-opus-5-6");
        assert!(claude_models(&Value::Null).is_empty());
    }

    #[test]
    fn codex_default_is_the_one_a_conversation_gets() {
        let list = json!([
            {"id": "gpt-6.3-astra", "model": "gpt-6.3-astra", "displayName": "GPT-6.3-Astra", "isDefault": true, "inputModalities": ["text", "image"]},
            {"id": "gpt-6.2-sol", "model": "gpt-6.2-sol", "displayName": "GPT-6.2-Sol", "inputModalities": ["text", "image"]},
            {"id": "words", "inputModalities": ["text"]},
            {"id": "secret", "hidden": true},
        ]);
        let default = |used| codex_models(&list, used).into_iter().filter(|m| m.default).map(|m| m.name).collect::<Vec<_>>();
        assert_eq!(default(None), ["GPT-6.3-Astra"]);
        assert_eq!(default(Some("gpt-6.2-sol")), ["GPT-6.2-Sol"]);
        assert_eq!(default(Some("gpt-7-nova")), ["GPT-7-Nova"]);
        assert_eq!(codex_models(&list, None).len(), 2);
    }

    #[test]
    fn the_model_that_answers_is_kept() {
        let (tx, rx) = channel();
        let exact = Mutex::new(String::new());
        let out = [
            json!({"type": "system", "subtype": "init", "apiKeySource": "none", "model": "claude-sonnet-5-6"}),
            json!({"type": "assistant", "message": {"model": "claude-haiku-5-5", "content": [{"type": "text", "text": "hi"}]}}),
            json!({"type": "assistant", "message": {"model": "<synthetic>", "content": []}}),
            json!({"type": "result", "is_error": false, "result": "hi"}),
        ]
        .map(|v| v.to_string())
        .join("\n");
        read_claude(out.as_bytes(), tx, &exact, &Mutex::new(String::new()));
        assert_eq!(rx.recv().unwrap().unwrap(), "hi");
        assert_eq!(*exact.lock().unwrap(), "claude-haiku-5-5");
    }
}
