//! Any OpenAI-compatible chat API as the planner: OpenAI, OpenRouter (and
//! through it Anthropic, Google, xAI ...), Vercel AI Gateway, and local
//! servers such as Ollama, LM Studio and vLLM. Each look is one request with
//! the conversation so far, the tools, and the newest screenshot.
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use anyhow::{Result, anyhow, bail};
use base64::Engine as _;
use serde_json::{Value, json};

use crate::live::{Event, FnCall, Session};

/// Gemini-style declarations ("OBJECT", "STRING", behavior) to the JSON
/// Schema the OpenAI tools format wants.
pub fn tools_from(declarations: &Value) -> Value {
    fn schema(v: &Value) -> Value {
        match v {
            Value::Object(m) => {
                let mut out = serde_json::Map::new();
                for (k, x) in m {
                    if k == "type" {
                        out.insert(k.clone(), json!(x.as_str().unwrap_or("string").to_lowercase()));
                    } else {
                        out.insert(k.clone(), schema(x));
                    }
                }
                Value::Object(out)
            }
            Value::Array(a) => Value::Array(a.iter().map(schema).collect()),
            other => other.clone(),
        }
    }
    Value::Array(
        declarations
            .as_array()
            .map(|a| a.iter().map(|d| json!({"type": "function", "function": {"name": d["name"], "description": d["description"], "parameters": schema(&d["parameters"])}})).collect())
            .unwrap_or_default(),
    )
}

/// How much of a long task a planner is sent again on every turn. Each upper
/// limit cuts back to its lower one in one go: between cuts the start of the
/// conversation stays the same, so the provider's prompt cache keeps working.
#[derive(Clone, Copy)]
struct Memory {
    /// Screenshots: past the first number, only the second is kept.
    pictures: (usize, usize),
    /// User turns: the same.
    turns: (usize, usize),
    /// Send the model's own reasoning back with its turns.
    reasoning: bool,
}

impl Memory {
    /// Only the newest screenshot: every older picture made each turn slower
    /// to send and to read (Terra took about 2.2 s a turn).
    const SHORT: Self = Self { pictures: (1, 1), turns: (16, 12), reasoning: false };
    /// DeepSeek forgot what it had found out and opened the same windows again
    /// and again: it gets its reasoning and the last screens back.
    const LONG: Self = Self { pictures: (32, 16), turns: (100, 50), reasoning: true };

    /// Models on this computer have small contexts: they keep the short one.
    fn of(base: &str, model: &str) -> Self {
        let local = base.contains("://localhost") || base.contains("://127.0.0.1");
        if !local && model.to_lowercase().contains("deepseek") { Self::LONG } else { Self::SHORT }
    }
}

pub struct HttpSession {
    base: String,
    key: Option<String>,
    model: String,
    tools: Value,
    messages: Vec<Value>,
    /// The screenshot to attach to the next user turn.
    frame: Option<String>,
    /// Tool results waiting for their screenshot before the next request.
    waiting_frame: bool,
    inflight: Option<Receiver<Result<Value>>>,
    /// The task's notebook, for when old turns are left out.
    notebook: String,
    /// Calls of the last reply, kept to write the assistant turn.
    last_calls: Vec<FnCall>,
    /// Reasoning effort to ask for, when set.
    pub reasoning: Option<String>,
    memory: Memory,
    /// Ask for the prompt cache where it must be asked for (`takes_marks`).
    marks: bool,
}

impl HttpSession {
    pub fn new(base: &str, key: Option<&str>, model: &str, system: &str, declarations: &Value) -> Self {
        Self {
            base: base.trim_end_matches('/').to_string(),
            key: key.map(str::to_string),
            model: model.to_string(),
            tools: tools_from(declarations),
            messages: vec![json!({"role": "system", "content": system})],
            frame: None,
            waiting_frame: false,
            inflight: None,
            notebook: String::new(),
            last_calls: Vec::new(),
            reasoning: None,
            memory: Memory::of(base, model),
            marks: std::env::var("OXIDIVE_CACHE_MARKS").is_ok_and(|v| v == "1"),
        }
    }

    fn user_turn(&mut self, text: &str) {
        let mut content = vec![json!({"type": "text", "text": text})];
        if let Some(f) = self.frame.take() {
            content.push(json!({"type": "image_url", "image_url": {"url": format!("data:image/jpeg;base64,{f}")}}));
        }
        self.messages.push(json!({"role": "user", "content": content}));
    }

    /// Keep a long task's conversation small (see `Memory`): the last
    /// screenshots, the list of controls only from the newest look, and in a
    /// long task only the system prompt, the task, the notebook and the last
    /// turns. Cut at a user turn, so every tool result keeps the assistant
    /// call it answers.
    fn trim(&mut self) {
        let users: Vec<usize> = self.messages.iter().enumerate().filter(|(_, m)| m["role"] == "user").map(|(i, _)| i).collect();
        let Memory { pictures, turns, .. } = self.memory;
        let shown: Vec<usize> = users.iter().copied().filter(|&i| self.messages[i]["content"].as_array().is_some_and(|a| a.iter().any(|p| p["type"] == "image_url"))).collect();
        // The newest turn may have no picture of its own; an older one is then
        // out of date, and a planner that keeps one gets none.
        let old: Vec<usize> = if pictures.1 == 1 {
            shown.into_iter().filter(|i| Some(i) != users.last()).collect()
        } else if shown.len() > pictures.0 {
            shown[..shown.len() - pictures.1].to_vec()
        } else {
            Vec::new()
        };
        for i in old {
            if let Some(parts) = self.messages[i]["content"].as_array_mut() {
                for p in parts.iter_mut() {
                    if p["type"] == "image_url" {
                        *p = json!({"type": "text", "text": "[an older screenshot, removed]"});
                    }
                }
            }
        }
        // Nor the controls and the grid of a screen that is gone.
        if let Some(&before) = users.iter().rev().nth(1) {
            for m in self.messages[..before].iter_mut().filter(|m| m["role"] == "tool") {
                let Some(text) = m["content"].as_str().filter(|t| t.contains("\"visible_controls\"") || t.contains("\"grid_text\"")) else { continue };
                let Ok(Value::Object(mut r)) = serde_json::from_str::<Value>(text) else { continue };
                r.remove("visible_controls");
                r.remove("grid_text");
                m["content"] = json!(Value::Object(r).to_string());
            }
        }
        if users.len() > turns.0 {
            let first_user = users[0];
            let keep_from = users[users.len() - turns.1];
            if keep_from > first_user + 1 {
                self.messages.drain(first_user + 1..keep_from);
                // The task's first message may hold an older notebook.
                if let Some(t) = self.messages[first_user]["content"][0]["text"].as_str().map(crate::notebook::without) {
                    self.messages[first_user]["content"][0]["text"] = json!(t);
                }
                if let Some(parts) = self.messages[first_user + 1]["content"].as_array_mut() {
                    let notebook = if self.notebook.is_empty() { String::new() } else { format!("\n{}", self.notebook) };
                    parts.insert(0, json!({"type": "text", "text": format!("(Earlier steps of this task were done and are left out here to keep this short.){notebook}")}));
                }
            }
        }
    }

    /// Send the conversation in the background; next_events collects it.
    fn request(&mut self) {
        self.trim();
        let mut body = json!({"model": self.model, "messages": self.messages, "tools": self.tools, "tool_choice": "auto"});
        if self.marks && takes_marks(&self.base, &self.model)
            && let Some(m) = body["messages"].as_array_mut()
        {
            mark(m);
        }
        // OpenAI's newer models refuse max_tokens and want max_completion_tokens.
        body[if self.base.contains("api.openai.com") { "max_completion_tokens" } else { "max_tokens" }] = json!(2048);
        // OpenAI's fast tier answers sooner; Open Voice Cursor uses it too.
        if self.base.contains("api.openai.com") {
            body["service_tier"] = json!("fast");
        }
        // Local thinking models (Qwen3-VL in Ollama) spend the budget reasoning
        // and never call a tool: ask them not to think.
        if let Some(e) = self.reasoning.as_deref().filter(|e| !e.is_empty()) {
            body["reasoning_effort"] = json!(e);
        } else if self.base.contains("://localhost") || self.base.contains("://127.0.0.1") {
            body["reasoning_effort"] = json!("none");
        } else if let Ok(e) = std::env::var("OXIDIVE_REASONING") {
            body["reasoning_effort"] = json!(e);
        } else if self.base.contains("generativelanguage.googleapis.com") {
            // Measured on multi-step tasks: low thinking plans as well and
            // answers sooner (a 4-pane Settings tour 30 s instead of 48 s).
            body["reasoning_effort"] = json!("low");
        }
        // Gemini's newer models have no "none" (it maps to MINIMAL, which
        // they refuse with 400): the lowest they take is low.
        if self.base.contains("generativelanguage.googleapis.com") && body["reasoning_effort"] == "none" {
            body["reasoning_effort"] = json!("low");
        }
        // DeepSeek thinks by default and has no effort "none": its switch is
        // thinking disabled.
        if self.base.contains("deepseek") && body["reasoning_effort"].as_str().is_none_or(|e| e == "none") {
            body.as_object_mut().map(|o| o.remove("reasoning_effort"));
            body["thinking"] = json!({"type": "disabled"});
        }
        let url = format!("{}/chat/completions", self.base);
        let key = self.key.clone();
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let t = std::time::Instant::now();
            let r = post_with_retries(&url, key.as_deref(), &body, &[1000, 2000]);
            trace(t.elapsed(), body.to_string().len(), r.as_ref().ok());
            let _ = tx.send(r);
        });
        self.inflight = Some(rx);
    }
}

/// Claude models are only cached where the request asks for it, unlike
/// OpenAI's, Google's and DeepSeek's, which OpenRouter and Vercel AI Gateway
/// cache by themselves. (Anthropic's own OpenAI-compatible API has no cache.)
/// Trial, off unless OXIDIVE_CACHE_MARKS=1.
fn takes_marks(base: &str, model: &str) -> bool {
    (base.contains("openrouter.ai") || base.contains("ai-gateway.vercel.sh")) && model.to_lowercase().contains("claude")
}

/// Marks the two places up to which the next request will be the same: the
/// system prompt (the tools go before it), and the last user turn but one.
/// Not the newest turns: `trim` takes their picture and list of controls out
/// before the next request, so what is kept up to there is never read again
/// (the gateway's own `caching: "auto"` marks just those).
fn mark(messages: &mut [Value]) {
    let turn = messages.iter().enumerate().filter(|(_, m)| m["role"] == "user").map(|(i, _)| i).rev().nth(1);
    for i in [Some(0), turn].into_iter().flatten() {
        let Some(m) = messages.get_mut(i) else { continue };
        if let Some(t) = m["content"].as_str().map(str::to_string) {
            m["content"] = json!([{"type": "text", "text": t}]);
        }
        if let Some(p) = m["content"].as_array_mut().and_then(|a| a.last_mut()) {
            p["cache_control"] = json!({"type": "ephemeral"});
        }
    }
}

/// Time and token use of one planner request, appended to
/// ~/Library/Logs/Oxidive/http-trace.log only while that file exists.
pub fn trace(took: Duration, sent: usize, reply: Option<&Value>) {
    let file = std::path::PathBuf::from(std::env::var("HOME").unwrap_or_default()).join("Library/Logs/Oxidive/http-trace.log");
    let Some(v) = reply.filter(|_| !cfg!(test) && file.exists()) else { return };
    let u = &v["usage"];
    let pick = |a: &str, b: &str| if u[a].is_null() { u[b].clone() } else { u[a].clone() };
    let cached = if u["prompt_tokens_details"].is_null() { &u["input_tokens_details"] } else { &u["prompt_tokens_details"] };
    let line = format!("{} ms, sent {} KB, prompt {} (cached {}), out {}\n", took.as_millis(), sent / 1024, pick("prompt_tokens", "input_tokens"), cached["cached_tokens"], pick("completion_tokens", "output_tokens"));
    let _ = std::fs::OpenOptions::new().append(true).open(&file).and_then(|mut f| std::io::Write::write_all(&mut f, line.as_bytes()));
}

/// Events in one chat completion reply.
/// POST a chat request, trying again after each delay in `waits` (ms) when
/// the server is busy (429), failing (5xx) or unreachable. A refused key or
/// a used-up quota gets a message that says so.
/// Without a Gemini key, the planner itself is asked once at the start of a
/// task, in the background, what Decision 2 would answer: does the task need
/// look-ahead, and is the window a 2048-style tile game. One short request
/// with the first screen, no thinking.
pub const KIND_PROMPT: &str = "You operate a Mac for the user. Before you start the task, answer two things about it, as two words on one line.\nFirst word: deep if doing the task well needs thinking several moves ahead or solving a puzzle (a board game against an opponent such as chess, checkers or Connect Four, tic-tac-toe, sudoku, minesweeper, a crossword or word puzzle, a sliding puzzle), or quick for anything else (opening, finding, reading, filling in, clicking, typing, comparing a few items, a fast reflex game).\nSecond word: tiles if the app in front is a sliding number tile game played with the arrow keys where every key slides all tiles at once, like 2048, or other for anything else.\nReply with only the two words, like: quick other";

pub fn kind_body(model: &str, base: &str, jpeg: &[u8], task: &str) -> Value {
    let img = base64::engine::general_purpose::STANDARD.encode(jpeg);
    let mut body = json!({
        "model": model,
        "messages": [
            {"role": "system", "content": KIND_PROMPT},
            {"role": "user", "content": [
                {"type": "text", "text": format!("Task: {task}")},
                {"type": "image_url", "image_url": {"url": format!("data:image/jpeg;base64,{img}")}},
            ]},
        ],
    });
    body[if base.contains("api.openai.com") { "max_completion_tokens" } else { "max_tokens" }] = json!(16);
    if base.contains("api.openai.com") {
        body["reasoning_effort"] = json!("none");
        body["service_tier"] = json!("fast");
    }
    body
}

/// The two words of the planner's answer: (look-ahead, tile game), as
/// probabilities 0 or 1. None when the reply is not two such words.
pub fn parse_kind(text: &str) -> Option<crate::decision::TaskKind> {
    let t = text.to_lowercase();
    let w: Vec<&str> = t.split(|c: char| !c.is_alphabetic()).filter(|w| !w.is_empty()).collect();
    let deep = w.iter().find_map(|w| match *w { "deep" => Some(1.0), "quick" => Some(0.0), _ => None })?;
    let tile = w.iter().find_map(|w| match *w { "tiles" | "tile" => Some(1.0), "other" => Some(0.0), _ => None })?;
    Some(crate::decision::TaskKind { lookahead: deep, tile_game: tile })
}

pub fn task_kind(base: &str, key: Option<&str>, model: &str, jpeg: &[u8], task: &str) -> Result<crate::decision::TaskKind> {
    let v = post_with_retries(&format!("{base}/chat/completions"), key, &kind_body(model, base, jpeg, task), &[])?;
    let text = v["choices"][0]["message"]["content"].as_str().unwrap_or("");
    parse_kind(text).ok_or_else(|| anyhow::anyhow!("the planner's task kind was not two words: {}", text.chars().take(60).collect::<String>()))
}

pub fn post_with_retries(url: &str, key: Option<&str>, body: &Value, waits: &[u64]) -> Result<Value> {
    let hide = |e: String| match key {
        Some(k) if !k.is_empty() => e.replace(k, "<key>"),
        _ => e,
    };
    // One agent for the whole run: its kept-alive connection saves a new
    // TLS handshake on every turn.
    static AGENT: std::sync::OnceLock<ureq::Agent> = std::sync::OnceLock::new();
    let agent = AGENT.get_or_init(|| ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(90))).http_status_as_error(false).build().into());
    let mut attempt = 0;
    loop {
        let mut req = agent.post(url);
        if let Some(k) = key {
            req = req.header("authorization", &format!("Bearer {k}"));
        }
        // A refused request says why in its body: kept for the error.
        let mut said = String::new();
        let err = match req.send_json(body) {
            Ok(resp) if resp.status().is_success() => return resp.into_body().read_json::<Value>().map_err(|e| anyhow!("planner reply: {e}")),
            Ok(mut resp) => {
                let code = resp.status().as_u16();
                said = resp.body_mut().read_to_string().unwrap_or_default().chars().take(300).collect();
                ureq::Error::StatusCode(code)
            }
            Err(e) => e,
        };
        let status = match &err {
            ureq::Error::StatusCode(c) => Some(*c),
            _ => None,
        };
        let retry = matches!(status, Some(429) | Some(500..=504) | None);
        if retry && attempt < waits.len() {
            std::thread::sleep(Duration::from_millis(waits[attempt]));
            attempt += 1;
            continue;
        }
        bail!("{}", match status {
            Some(401) | Some(403) => "The planner refused the API key (401/403). Check the key in Settings > Planner.".to_string(),
            Some(429) => "The planner's rate limit or quota is used up (429), even after waiting. Try again in a minute, or check your plan's quota.".to_string(),
            Some(c) if (500..=599).contains(&c) => format!("The planner's server failed ({c}) three times. Try again in a minute."),
            _ => format!("planner request: {}{}", hide(err.to_string()), if said.is_empty() { String::new() } else { format!(": {}", hide(said.clone())) }),
        });
    }
}

pub fn parse_reply(v: &Value) -> (Vec<FnCall>, String) {
    let msg = &v["choices"][0]["message"];
    let calls = msg["tool_calls"]
        .as_array()
        .map(|a| {
            a.iter()
                .map(|c| FnCall {
                    id: c["id"].as_str().unwrap_or("").to_string(),
                    name: c["function"]["name"].as_str().unwrap_or("").to_string(),
                    args: c["function"]["arguments"].as_str().and_then(|s| serde_json::from_str(s).ok()).unwrap_or_else(|| json!({})),
                })
                .collect()
        })
        .unwrap_or_default();
    (calls, msg["content"].as_str().unwrap_or("").trim().to_string())
}

impl Session for HttpSession {
    fn set_notebook(&mut self, text: &str) {
        self.notebook = text.to_string();
    }

    fn set_reasoning(&mut self, effort: &str) -> bool {
        self.reasoning = Some(effort.to_string());
        true
    }

    fn send_frame(&mut self, jpeg: &[u8]) -> Result<()> {
        self.frame = Some(base64::engine::general_purpose::STANDARD.encode(jpeg));
        if self.waiting_frame {
            self.waiting_frame = false;
            self.user_turn("The screen now.");
            self.request();
        }
        Ok(())
    }

    fn send_text(&mut self, text: &str) -> Result<()> {
        let (text, _) = crate::redact::text(text);
        self.user_turn(&text);
        self.request();
        Ok(())
    }

    fn send_results(&mut self, results: &[(FnCall, Value)], jpeg: Option<&[u8]>) -> Result<()> {
        for (c, r) in results {
            let mut r = r.clone();
            crate::redact::value(&mut r);
            self.messages.push(json!({"role": "tool", "tool_call_id": c.id, "content": r.to_string()}));
        }
        match jpeg {
            Some(j) => {
                self.frame = Some(base64::engine::general_purpose::STANDARD.encode(j));
                self.user_turn("The screen now.");
                self.request();
            }
            // The screenshot follows with send_frame.
            None => self.waiting_frame = true,
        }
        Ok(())
    }

    fn next_events(&mut self, limit: Duration, cancel: &dyn Fn() -> bool) -> Result<Vec<Event>> {
        let start = Instant::now();
        let Some(rx) = self.inflight.as_ref() else { return Ok(vec![Event::Closed]) };
        let reply = loop {
            if cancel() {
                return Ok(vec![Event::Interrupted]);
            }
            if start.elapsed() > limit {
                bail!("the planner sent nothing for {} s", limit.as_secs());
            }
            match rx.recv_timeout(Duration::from_millis(50)) {
                Ok(r) => break r?,
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
                Err(_) => bail!("the planner request ended without a reply"),
            }
        };
        self.inflight = None;
        if let Some(e) = reply.get("error") {
            bail!("planner: {}", e["message"].as_str().unwrap_or(&e.to_string()));
        }
        let (calls, said) = parse_reply(&reply);
        // Keep the model's turn in the conversation, with its calls.
        let mut assistant = json!({"role": "assistant", "content": if said.is_empty() { Value::Null } else { json!(said) }});
        if !calls.is_empty() {
            assistant["tool_calls"] = Value::Array(
                calls.iter().map(|c| json!({"id": c.id, "type": "function", "function": {"name": c.name, "arguments": c.args.to_string()}})).collect(),
            );
        }
        // Its reasoning goes back in the field it came in.
        if self.memory.reasoning {
            for field in ["reasoning", "reasoning_content"] {
                if let Some(t) = reply["choices"][0]["message"][field].as_str().filter(|t| !t.is_empty()) {
                    assistant[field] = json!(t);
                }
            }
        }
        // An empty reply is not kept: some servers refuse an assistant turn
        // with neither words nor calls.
        if !said.is_empty() || !calls.is_empty() {
            self.messages.push(assistant);
        }
        self.last_calls = calls.clone();
        let mut out = Vec::new();
        if !said.is_empty() {
            out.push(Event::Said(said));
        }
        if calls.is_empty() {
            out.push(Event::TurnComplete);
        } else {
            out.push(Event::Calls(calls));
        }
        Ok(out)
    }

    fn can_give_up(&self) -> bool {
        true
    }

    /// The server keeps nothing between requests: the next one carries the
    /// whole conversation, this turn's message included.
    fn give_up(&mut self) -> Result<()> {
        self.inflight = None;
        Ok(())
    }

    fn handle(&self) -> Option<String> {
        None
    }

    fn close(self: Box<Self>) {}
}

#[cfg(test)]
pub(crate) mod tests {
    #[test]
    fn the_planner_names_the_task_kind_in_two_words() {
        let k = |l: f64, t: f64| Some(crate::decision::TaskKind { lookahead: l, tile_game: t });
        assert_eq!(parse_kind("deep other"), k(1.0, 0.0));
        assert_eq!(parse_kind("Quick, tiles."), k(0.0, 1.0));
        assert_eq!(parse_kind("quick other"), k(0.0, 0.0));
        assert_eq!(parse_kind("I will click the button"), None);
        assert_eq!(parse_kind("deep"), None, "both words are needed");
    }

    #[test]
    fn the_kind_question_asks_openai_for_no_thinking_and_others_plainly() {
        let o = kind_body("gpt-6.1-terra", "https://api.openai.com/v1", b"jpeg", "Play chess");
        assert_eq!((o["reasoning_effort"].as_str(), o["max_completion_tokens"].as_i64()), (Some("none"), Some(16)));
        assert_eq!(o["messages"][1]["content"][0]["text"], "Task: Play chess");
        let other = kind_body("qwen", "http://127.0.0.1:11434/v1", b"jpeg", "x");
        assert!(other.get("reasoning_effort").is_none() && other["max_tokens"] == 16);
    }

    use super::*;

    #[test]
    fn declarations_become_json_schema_tools() {
        let t = tools_from(&json!([{"name": "click", "description": "Click.", "behavior": "BLOCKING", "parameters": {"type": "OBJECT", "properties": {"label": {"type": "STRING"}, "x": {"type": "INTEGER"}}, "required": ["label"]}}]));
        assert_eq!(t[0]["type"], "function");
        assert_eq!(t[0]["function"]["parameters"]["type"], "object");
        assert_eq!(t[0]["function"]["parameters"]["properties"]["x"]["type"], "integer");
        assert!(t[0]["function"].get("behavior").is_none());
    }

    #[test]
    fn replies_give_calls_and_words() {
        let v = json!({"choices": [{"message": {"content": "On it", "tool_calls": [{"id": "c1", "type": "function", "function": {"name": "click", "arguments": "{\"label\":\"Wi-Fi\",\"x\":10,\"y\":20}"}}]}}]});
        let (calls, said) = parse_reply(&v);
        assert_eq!((calls[0].name.as_str(), calls[0].args["label"].as_str(), said.as_str()), ("click", Some("Wi-Fi"), "On it"));
    }

    /// A server that answers with the given statuses in turn.
    fn server(statuses: Vec<u16>) -> String {
        use std::io::{Read, Write};
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        std::thread::spawn(move || {
            // After the list, keep answering with its last status, so a
            // client that opens an extra connection is never refused.
            let last = *statuses.last().unwrap_or(&200);
            for code in statuses.into_iter().chain(std::iter::repeat(last).take(20)) {
                let Ok((mut c, _)) = l.accept() else { return };
                // Read the whole request before answering: closing with
                // unread bytes makes the client see "connection reset".
                let mut got: Vec<u8> = Vec::new();
                let mut buf = [0u8; 65536];
                loop {
                    let n = c.read(&mut buf).unwrap_or(0);
                    got.extend_from_slice(&buf[..n]);
                    let text = String::from_utf8_lossy(&got).to_lowercase();
                    if let Some(end) = text.find("\r\n\r\n") {
                        let len = text.lines().find_map(|l| l.strip_prefix("content-length:").and_then(|v| v.trim().parse::<usize>().ok())).unwrap_or(0);
                        if got.len() >= end + 4 + len {
                            break;
                        }
                    }
                    if n == 0 {
                        break;
                    }
                }
                let body = if code == 200 { r#"{"choices":[{"message":{"content":"hi"}}]}"# } else { r#"{"error":{"message":"busy"}}"# };
                let _ = write!(c, "HTTP/1.1 {code} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len());
            }
        });
        format!("http://{addr}/v1/chat/completions")
    }

    #[test]
    fn busy_and_failing_servers_are_tried_again() {
        let url = server(vec![429, 503, 200]);
        let v = post_with_retries(&url, Some("k"), &json!({}), &[10, 10]).unwrap();
        assert_eq!(v["choices"][0]["message"]["content"], "hi");
    }

    #[test]
    fn a_refused_key_says_so_without_retrying_forever() {
        let url = server(vec![401]);
        let e = post_with_retries(&url, Some("secret-key"), &json!({}), &[10, 10]).unwrap_err().to_string();
        assert!(e.contains("refused the API key"), "{e}");
        assert!(!e.contains("secret-key"));
    }

    #[test]
    fn a_quota_that_stays_used_up_says_so() {
        let url = server(vec![429, 429, 429]);
        let e = post_with_retries(&url, None, &json!({}), &[10, 10]).unwrap_err().to_string();
        assert!(e.contains("quota"), "{e}");
    }

    /// A task of `n` looks with `model`, trimmed before every request as in a run.
    fn after_looks(base: &str, model: &str, n: usize) -> (HttpSession, usize) {
        let mut h = HttpSession::new(base, None, model, "sys", &json!([]));
        h.frame = Some("AAAA".into());
        h.user_turn("the task");
        let mut kept_start = 0;
        for i in 0..n {
            h.messages.push(json!({"role": "assistant", "content": null, "tool_calls": [{"id": format!("c{i}"), "type": "function", "function": {"name": "click", "arguments": "{}"}}]}));
            h.messages.push(json!({"role": "tool", "tool_call_id": format!("c{i}"), "content": "{}"}));
            let before = h.messages.clone();
            h.frame = Some("AAAA".into());
            h.user_turn("The screen now.");
            h.trim();
            kept_start += usize::from(h.messages.starts_with(&before));
        }
        (h, kept_start)
    }

    fn pictures(h: &HttpSession) -> usize {
        h.messages.iter().filter_map(|m| m["content"].as_array()).flatten().filter(|p| p["type"] == "image_url").count()
    }

    #[test]
    fn deepseek_keeps_its_last_screens_and_drops_old_ones_in_batches() {
        let (h, _) = after_looks("https://ai-gateway.vercel.sh/v1", "deepseek/deepseek-v4.1-flash-1214", 31);
        assert_eq!(pictures(&h), 32, "all of them up to the limit");
        let (h, kept_start) = after_looks("https://ai-gateway.vercel.sh/v1", "deepseek/deepseek-v4.1-flash-1214", 32);
        assert_eq!(pictures(&h), 16, "then the last 16");
        assert_eq!(kept_start, 31, "the start of the conversation changed once, for the prompt cache");
        let (h, _) = after_looks("https://ai-gateway.vercel.sh/v1", "deepseek/deepseek-v4.1-flash-1214", 100);
        assert_eq!(h.messages.iter().filter(|m| m["role"] == "user").count(), 51, "the task and the last 50 turns");
        assert_eq!(h.messages[1]["content"][0]["text"], "the task");
    }

    #[test]
    fn other_and_local_planners_get_only_the_newest_screenshot() {
        for (base, model) in [("https://api.openai.com/v1", "gpt-5.4-mini"), ("http://localhost:11434/v1", "deepseek-r1")] {
            assert_eq!(pictures(&after_looks(base, model, 10).0), 1, "{model}");
        }
    }

    /// Tokens of a piece of a request, near enough for a comparison: four
    /// characters each, and a picture by Anthropic's width x height / 750.
    pub(crate) fn weight(v: &Value, picture: f64) -> f64 {
        match v {
            Value::Object(o) if o.get("type").is_some_and(|t| t == "image_url") => picture,
            Value::Object(o) => o.iter().filter(|(k, _)| *k != "cache_control").map(|(k, x)| k.len() as f64 / 4.0 + weight(x, picture)).sum(),
            Value::Array(a) => a.iter().map(|x| weight(x, picture)).sum(),
            Value::String(s) => s.chars().count() as f64 / 4.0,
            _ => 0.5,
        }
    }

    /// Anthropic's cache as documented: a request keeps its start up to each
    /// mark, and reads the longest start kept before that ends at one of its
    /// marks or up to 19 blocks before it. (read, written, neither) in tokens.
    struct Cache(std::collections::HashSet<String>);

    impl Cache {
        fn ask(&mut self, body: &Value, picture: f64) -> [f64; 3] {
            let mut blocks = vec![(body["tools"].clone(), false)];
            for m in body["messages"].as_array().unwrap() {
                match m["content"].as_array() {
                    Some(parts) => blocks.extend(parts.iter().map(|p| {
                        let mut plain = p.clone();
                        let marked = plain.as_object_mut().unwrap().remove("cache_control").is_some();
                        (json!([m["role"], plain]), marked)
                    })),
                    None => blocks.push((m.clone(), false)),
                }
            }
            let mut start = String::new();
            let starts: Vec<String> = blocks.iter().map(|(b, _)| {
                start.push_str(&b.to_string());
                start.clone()
            }).collect();
            let marks: Vec<usize> = (0..blocks.len()).filter(|&i| blocks[i].1).collect();
            let read = marks.iter().flat_map(|&m| m.saturating_sub(19)..=m).filter(|&i| self.0.contains(&starts[i])).max();
            for &m in &marks {
                self.0.insert(starts[m].clone());
            }
            let sum = |r: std::ops::Range<usize>| blocks[r].iter().map(|(b, _)| weight(b, picture)).sum::<f64>();
            let (r, w) = (read.map_or(0, |i| i + 1), marks.last().map_or(0, |i| i + 1));
            [sum(0..r), sum(r..w.max(r)), sum(w.max(r)..blocks.len())]
        }
    }

    /// Fresh tokens cost 1, written ones 1.25, read ones 0.1.
    fn cost(all: &[Value], picture: f64) -> ([f64; 3], f64) {
        let mut c = Cache(Default::default());
        let sum = all.iter().map(|b| c.ask(b, picture)).fold([0.0; 3], |a, b| [a[0] + b[0], a[1] + b[1], a[2] + b[2]]);
        (sum, sum[0] * 0.1 + sum[1] * 1.25 + sum[2])
    }

    #[test]
    fn marks_make_claude_cheaper_through_openrouter_and_the_gateway() {
        // What the gateway's own automatic marks do, by its documentation:
        // the last message, and the one before the last user message.
        let auto = |m: &mut Vec<Value>| {
            let n = m.len() - 1;
            for i in [n, n.saturating_sub(1)] {
                if let Some(t) = m[i]["content"].as_str().map(str::to_string) {
                    m[i]["content"] = json!([{"type": "text", "text": t}]);
                }
                m[i]["content"].as_array_mut().unwrap().last_mut().unwrap()["cache_control"] = json!({"type": "ephemeral"});
            }
        };
        // The engine's own requests for a task on a screen of 60 controls.
        let sent = crate::engine::tests::requests_of_a_long_task();
        let with = |marks: &dyn Fn(&mut Vec<Value>), n: usize| -> Vec<Value> {
            sent[..n].iter().map(|b| {
                let mut b = b.clone();
                marks(b["messages"].as_array_mut().unwrap());
                b
            }).collect()
        };
        for n in [5, 15, 40] {
            // A 1024 x 640 picture.
            let p = 1024.0 * 640.0 / 750.0;
            let (now, a, ours) = (cost(&with(&|_| {}, n), p), cost(&with(&auto, n), p), cost(&with(&|m| mark(m), n), p));
            println!("{n} looks: now {:?} = {:.0}; gateway's auto {:?} = {:.0} ({:+.0}%); ours {:?} = {:.0} ({:+.0}%)", now.0.map(f64::round), now.1, a.0.map(f64::round), a.1, (a.1 / now.1 - 1.0) * 100.0, ours.0.map(f64::round), ours.1, (ours.1 / now.1 - 1.0) * 100.0);
            // At worst only the tools and the system prompt are kept.
            let least = cost(&with(&|m| mark(&mut m[..1]), n), p);
            // OpenAI, Google and DeepSeek keep any start by themselves.
            let mut same = 0.0;
            let mut all = 0.0;
            for w in sent[..n].windows(2) {
                let [a, b] = [&w[0]["messages"], &w[1]["messages"]].map(|m| m.as_array().unwrap());
                let k = a.iter().zip(b).take_while(|(x, y)| x == y).count();
                same += weight(&w[1]["tools"], p) + b[..k].iter().map(|m| weight(m, p)).sum::<f64>();
                all += weight(&w[1], p);
            }
            println!("  only the system prompt kept: {:.0} ({:+.0}%); same start as the request before: {:.0}%", least.1, (least.1 / now.1 - 1.0) * 100.0, same / all * 100.0);
            assert!(ours.1 < now.1 * 0.6 && ours.1 < a.1 && ours.1 <= least.1 && least.1 < now.1, "{n}");
        }
    }

    #[test]
    fn only_claude_on_a_gateway_is_marked_and_only_the_request() {
        assert!(takes_marks("https://openrouter.ai/api/v1", "anthropic/claude-haiku-5.5") && takes_marks("https://ai-gateway.vercel.sh/v1", "anthropic/claude-opus-5.6"));
        assert!(!takes_marks("https://api.anthropic.com/v1", "claude-haiku-5.5") && !takes_marks("https://openrouter.ai/api/v1", "openai/gpt-5.4-mini"));
        let (h, _) = after_looks("https://openrouter.ai/api/v1", "anthropic/claude-haiku-5.5", 6);
        let mut m = h.messages.clone();
        mark(&mut m);
        let marked: Vec<usize> = (0..m.len()).filter(|&i| m[i].to_string().contains("cache_control")).collect();
        let users: Vec<usize> = (0..m.len()).filter(|&i| m[i]["role"] == "user").collect();
        assert_eq!(marked, [0, users[users.len() - 2]]);
        assert_eq!(m[0]["content"][0]["text"], "sys");
        // With one user turn, only the system prompt.
        let mut first = vec![json!({"role": "system", "content": "sys"}), json!({"role": "user", "content": [{"type": "text", "text": "go"}]})];
        mark(&mut first);
        assert_eq!(first.iter().filter(|m| m.to_string().contains("cache_control")).count(), 1);
    }

    #[test]
    fn only_deepseek_gets_its_reasoning_back() {
        for (model, back) in [("deepseek/deepseek-v4.1-flash-1214", true), ("openai/gpt-5.4-mini", false)] {
            for field in ["reasoning", "reasoning_content"] {
                let mut h = HttpSession::new("https://ai-gateway.vercel.sh/v1", None, model, "sys", &json!([]));
                let (tx, rx) = channel();
                tx.send(Ok(json!({"choices": [{"message": {"content": "On it", field: "The menu is open."}}]}))).unwrap();
                h.inflight = Some(rx);
                h.next_events(Duration::from_secs(1), &|| false).unwrap();
                assert_eq!(h.messages.last().unwrap()[field].as_str(), back.then_some("The menu is open."), "{model} {field}");
            }
        }
    }

    #[test]
    fn a_long_conversation_is_trimmed() {
        let mut h = HttpSession::new("http://127.0.0.1:9", None, "m", "sys", &json!([]));
        h.frame = Some("AAAA".into());
        h.user_turn("the task");
        for i in 0..40 {
            h.messages.push(json!({"role": "assistant", "content": null, "tool_calls": [{"id": format!("c{i}"), "type": "function", "function": {"name": "click", "arguments": "{}"}}]}));
            h.messages.push(json!({"role": "tool", "tool_call_id": format!("c{i}"), "content": "{}"}));
            h.frame = Some("AAAA".into());
            h.user_turn("The screen now.");
        }
        h.trim();
        let users = h.messages.iter().filter(|m| m["role"] == "user").count();
        assert_eq!(users, 13, "the task and the last 12 turns");
        let images = serde_json::to_string(&h.messages).unwrap().matches("image_url").count();
        assert_eq!(images, 2, "a screenshot only in the last turn (each names image_url twice): {}", serde_json::to_string(&h.messages).unwrap().chars().take(600).collect::<String>());
        // Every tool result still follows the assistant turn that called it.
        for (i, m) in h.messages.iter().enumerate() {
            if m["role"] == "tool" {
                assert_eq!(h.messages[i - 1]["role"], "assistant");
            }
        }
        assert_eq!(h.messages[1]["content"][0]["text"], "the task");
    }
}
