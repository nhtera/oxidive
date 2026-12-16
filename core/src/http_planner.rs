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
    /// Calls of the last reply, kept to write the assistant turn.
    last_calls: Vec<FnCall>,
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
            last_calls: Vec::new(),
        }
    }

    fn user_turn(&mut self, text: &str) {
        let mut content = vec![json!({"type": "text", "text": text})];
        if let Some(f) = self.frame.take() {
            content.push(json!({"type": "image_url", "image_url": {"url": format!("data:image/jpeg;base64,{f}")}}));
        }
        self.messages.push(json!({"role": "user", "content": content}));
    }

    /// Send the conversation in the background; next_events collects it.
    fn request(&mut self) {
        let mut body = json!({"model": self.model, "messages": self.messages, "tools": self.tools, "tool_choice": "auto", "max_tokens": 2048});
        // Local thinking models (Qwen3-VL in Ollama) spend the budget reasoning
        // and never call a tool: ask them not to think.
        if self.base.contains("://localhost") || self.base.contains("://127.0.0.1") {
            body["reasoning_effort"] = json!("none");
        }
        let url = format!("{}/chat/completions", self.base);
        let key = self.key.clone();
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let agent = ureq::Agent::new_with_defaults();
            let mut req = agent.post(&url);
            if let Some(k) = key.as_deref() {
                req = req.header("authorization", &format!("Bearer {k}"));
            }
            let r = req
                .send_json(&body)
                .map_err(|e| anyhow!("planner request: {}", key.as_deref().map(|k| e.to_string().replace(k, "<key>")).unwrap_or_else(|| e.to_string())))
                .and_then(|resp| resp.into_body().read_json::<Value>().map_err(|e| anyhow!("planner reply: {e}")));
            let _ = tx.send(r);
        });
        self.inflight = Some(rx);
    }
}

/// Events in one chat completion reply.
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
        self.user_turn(text);
        self.request();
        Ok(())
    }

    fn send_results(&mut self, results: &[(FnCall, Value)], jpeg: Option<&[u8]>) -> Result<()> {
        for (c, r) in results {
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

    fn handle(&self) -> Option<String> {
        None
    }

    fn close(self: Box<Self>) {}
}

#[cfg(test)]
mod tests {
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
}
