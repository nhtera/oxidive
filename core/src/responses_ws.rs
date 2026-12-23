//! OpenAI's Responses API over one WebSocket, for planners at
//! api.openai.com. A turn sends only what is new (the action results and
//! the screenshot) on top of the previous reply, on a connection that stays
//! open: about 1.0 s a turn for gpt-6.1-terra against 1.5 s for a full
//! Chat Completions request (measured on the 2048 page, effort none, fast
//! tier). Open Voice Cursor talks to OpenAI the same way.
use std::net::TcpStream;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use anyhow::{Result, anyhow, bail};
use base64::Engine as _;
use serde_json::{Value, json};
use tungstenite::stream::MaybeTlsStream;
use tungstenite::{Message, WebSocket};

use crate::live::{Event, FnCall, Session};

type Ws = WebSocket<MaybeTlsStream<TcpStream>>;

/// Pictures one chain may hold on the server; past it the context starts
/// over with only the task and the newest screen.
const MAX_PICTURES: usize = 6;
const TEXT_TURNS_PER_PICTURE: usize = 5;

pub struct WsResponses {
    url: String,
    key: String,
    model: String,
    instructions: String,
    tools: Value,
    reasoning: Option<String>,
    /// The last results had an action that did not run: think a little
    /// before the next reply (adaptive effort).
    stumbled: bool,
    ws: Option<Ws>,
    /// The reply the next request goes on from.
    prev: Option<String>,
    pictures: usize,
    /// Turns sent with text only (the text lane) since the context started over.
    text_turns: usize,
    /// What the next request adds.
    pending: Vec<Value>,
    /// The task's first words, kept to start the context over.
    task: Option<String>,
    /// The task's notebook, for when the context starts over.
    notebook: String,
    frame: Option<String>,
    waiting_frame: bool,
    inflight: Option<Receiver<(Option<Ws>, Result<Value>)>>,
}

impl WsResponses {
    pub fn new(base: &str, key: &str, model: &str, system: &str, tools_chat: &Value, reasoning: Option<String>) -> Self {
        // Chat Completions tools ({type, function: {...}}) to Responses tools ({type, name, ...}).
        let tools = Value::Array(
            tools_chat
                .as_array()
                .map(|a| {
                    a.iter()
                        .map(|t| {
                            let f = &t["function"];
                            json!({"type": "function", "name": f["name"], "description": f["description"], "parameters": f["parameters"]})
                        })
                        .collect()
                })
                .unwrap_or_default(),
        );
        let url = base.trim_end_matches('/').replacen("https://", "wss://", 1).replacen("http://", "ws://", 1) + "/responses";
        Self {
            url,
            key: key.to_string(),
            model: model.to_string(),
            instructions: system.to_string(),
            tools,
            reasoning,
            stumbled: false,
            ws: None,
            prev: None,
            pictures: 0,
            text_turns: 0,
            pending: Vec::new(),
            task: None,
            notebook: String::new(),
            frame: None,
            waiting_frame: false,
            inflight: None,
        }
    }

    fn user_turn(&mut self, text: &str) {
        if self.task.is_none() {
            self.task = Some(text.to_string());
        }
        let mut content = vec![json!({"type": "input_text", "text": text})];
        if let Some(f) = self.frame.take() {
            content.push(json!({"type": "input_image", "image_url": format!("data:image/jpeg;base64,{f}")}));
            self.pictures += 1;
        }
        self.pending.push(json!({"role": "user", "content": content}));
    }

    fn connect(url: &str, key: &str) -> Result<Ws> {
        use tungstenite::client::IntoClientRequest;
        let mut req = url.into_client_request()?;
        req.headers_mut().insert("authorization", format!("Bearer {key}").parse()?);
        let (ws, _) = crate::live::open(req).map_err(|e| anyhow!("connect to the planner: {}", e.to_string().replace(key, "<key>")))?;
        Ok(ws)
    }

    fn request(&mut self) {
        // Too many pictures on the server: start over with the task and
        // what is new (results as text, the newest screen).
        // Text-only turns are small: five of them weigh like one picture.
        if self.prev.is_some() && self.pictures + self.text_turns / TEXT_TURNS_PER_PICTURE > MAX_PICTURES {
            self.prev = None;
            self.text_turns = 0;
            let task = crate::notebook::without(self.task.as_deref().unwrap_or(""));
            let mut text = format!("{task}\n\n(Earlier steps of this task were done and are left out here.)");
            if !self.notebook.is_empty() {
                text.push_str(&format!("\n{}", self.notebook));
            }
            let mut image = None;
            for item in self.pending.drain(..) {
                if item["type"] == "function_call_output" {
                    text.push_str(&format!("\nResult of your last action: {}", item["output"].as_str().unwrap_or("")));
                } else if let Some(parts) = item["content"].as_array() {
                    for p in parts {
                        if p["type"] == "input_image" {
                            image = Some(p.clone());
                        } else if let Some(t) = p["text"].as_str() {
                            text.push_str(&format!("\n{t}"));
                        }
                    }
                }
            }
            let mut content = vec![json!({"type": "input_text", "text": text})];
            self.pictures = 0;
            if let Some(i) = image {
                content.push(i);
                self.pictures = 1;
            }
            self.pending = vec![json!({"role": "user", "content": content})];
        }
        let mut body = json!({
            "type": "response.create",
            "model": self.model,
            "instructions": self.instructions,
            "input": std::mem::take(&mut self.pending),
            "tools": self.tools,
            "tool_choice": "auto",
            "store": false,
            "service_tier": "fast",
            "max_output_tokens": 2048,
        });
        if let Some(p) = &self.prev {
            body["previous_response_id"] = json!(p);
        }
        // On unless OXIDIVE_ADAPTIVE_EFFORT=0, when no effort is chosen. Full
        // regression, 3 runs each with Terra: 92/105 in 438 s a run on average,
        // against 91/105 in 556 s at the model's default thinking.
        let adaptive = std::env::var("OXIDIVE_ADAPTIVE_EFFORT").map_or(true, |v| v != "0");
        let effort = self.reasoning.clone().or_else(|| std::env::var("OXIDIVE_REASONING").ok()).or_else(|| {
            // Easy steps without thinking (about 0.75 s a reply against 1.7 s
            // at the model's default); after a stumble, a little thinking.
            adaptive.then(|| if std::mem::take(&mut self.stumbled) { "low" } else { "none" }.to_string())
        });
        if let Some(e) = effort.filter(|e| !e.is_empty()) {
            body["reasoning"] = json!({"effort": e});
        }
        let ws = self.ws.take();
        let (url, key) = (self.url.clone(), self.key.clone());
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let t = Instant::now();
            let r = (|| -> Result<(Ws, Value)> {
                let mut ws = match ws {
                    Some(ws) => ws,
                    None => Self::connect(&url, &key)?,
                };
                ws.send(Message::text(body.to_string()))?;
                loop {
                    let m = ws.read()?;
                    let Message::Text(t) = m else { continue };
                    let ev: Value = serde_json::from_str(&t)?;
                    match ev["type"].as_str().unwrap_or("") {
                        "response.completed" | "response.incomplete" => return Ok((ws, ev["response"].clone())),
                        "response.failed" => bail!("planner: {}", ev["response"]["error"]["message"].as_str().unwrap_or("the reply failed")),
                        "error" => bail!("planner: {}", ev["error"]["message"].as_str().unwrap_or(&ev.to_string())),
                        _ => {}
                    }
                }
            })();
            crate::http_planner::trace(t.elapsed(), body.to_string().len(), r.as_ref().ok().map(|(_, v)| v));
            let _ = match r {
                Ok((ws, v)) => tx.send((Some(ws), Ok(v))),
                Err(e) => tx.send((None, Err(e))),
            };
        });
        self.inflight = Some(rx);
    }
}

/// The calls and the words of one Responses reply.
pub fn parse(resp: &Value) -> (Vec<FnCall>, String) {
    let mut calls = Vec::new();
    let mut said = String::new();
    for o in resp["output"].as_array().into_iter().flatten() {
        match o["type"].as_str() {
            Some("function_call") => calls.push(FnCall {
                id: o["call_id"].as_str().unwrap_or("").to_string(),
                name: o["name"].as_str().unwrap_or("").to_string(),
                args: o["arguments"].as_str().and_then(|s| serde_json::from_str(s).ok()).unwrap_or_else(|| json!({})),
            }),
            Some("message") => {
                for c in o["content"].as_array().into_iter().flatten() {
                    if let Some(t) = c["text"].as_str() {
                        said.push_str(t);
                    }
                }
            }
            _ => {}
        }
    }
    (calls, said.trim().to_string())
}

impl Session for WsResponses {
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
        self.stumbled = results.iter().any(|(_, r)| r["ok"] == json!(false));
        for (c, r) in results {
            let mut r = r.clone();
            crate::redact::value(&mut r);
            self.pending.push(json!({"type": "function_call_output", "call_id": c.id, "output": r.to_string()}));
        }
        match jpeg {
            Some(j) => {
                self.frame = Some(base64::engine::general_purpose::STANDARD.encode(j));
                self.user_turn("The screen now.");
                self.request();
            }
            None => self.waiting_frame = true,
        }
        Ok(())
    }

    fn text_turns(&self) -> bool {
        true
    }

    fn send_results_text(&mut self, results: &[(FnCall, Value)], text: &str) -> Result<()> {
        for (c, r) in results {
            let mut r = r.clone();
            crate::redact::value(&mut r);
            self.pending.push(json!({"type": "function_call_output", "call_id": c.id, "output": r.to_string()}));
        }
        self.waiting_frame = false;
        self.frame = None;
        self.text_turns += 1;
        let (text, _) = crate::redact::text(text);
        self.user_turn(&text);
        self.request();
        Ok(())
    }

    fn next_events(&mut self, limit: Duration, cancel: &dyn Fn() -> bool) -> Result<Vec<Event>> {
        let start = Instant::now();
        let Some(rx) = self.inflight.as_ref() else { return Ok(vec![Event::Closed]) };
        let (ws, reply) = loop {
            if cancel() {
                // The reply cannot be cancelled: drop its connection.
                self.inflight = None;
                return Ok(vec![Event::Interrupted]);
            }
            if start.elapsed() > limit {
                bail!("the planner sent nothing for {} s", limit.as_secs());
            }
            match rx.recv_timeout(Duration::from_millis(20)) {
                Ok(r) => break r,
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
                Err(_) => bail!("the planner request ended without a reply"),
            }
        };
        self.inflight = None;
        self.ws = ws;
        let resp = match reply {
            Ok(v) => v,
            Err(e) => {
                // Start over on a new connection next time.
                self.prev = None;
                return Err(e);
            }
        };
        self.prev = resp["id"].as_str().map(str::to_string);
        let (calls, said) = parse(&resp);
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

    fn close(self: Box<Self>) {
        if let Some(mut ws) = self.ws {
            let _ = ws.close(None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reply_gives_calls_and_words() {
        let r = json!({"id": "resp_1", "output": [
            {"type": "message", "content": [{"type": "output_text", "text": "On it"}]},
            {"type": "function_call", "call_id": "c1", "name": "key", "arguments": "{\"combo\":\"down, left\"}"}
        ]});
        let (calls, said) = parse(&r);
        assert_eq!((calls[0].id.as_str(), calls[0].name.as_str(), calls[0].args["combo"].as_str(), said.as_str()), ("c1", "key", Some("down, left"), "On it"));
    }

    #[test]
    fn chat_tools_become_responses_tools_and_the_address_a_socket() {
        let s = WsResponses::new("https://api.openai.com/v1", "k", "m", "sys", &json!([{"type": "function", "function": {"name": "key", "description": "Press", "parameters": {"type": "object"}}}]), None);
        assert_eq!(s.tools[0]["name"], "key");
        assert_eq!(s.url, "wss://api.openai.com/v1/responses");
    }

    #[test]
    fn past_six_pictures_the_context_starts_over_with_the_newest_screen() {
        let mut s = WsResponses::new("https://127.0.0.1:9/v1", "k", "m", "sys", &json!([]), None);
        s.user_turn("Reach 256");
        s.prev = Some("resp_9".into());
        s.pictures = MAX_PICTURES;
        s.pending.push(json!({"type": "function_call_output", "call_id": "c1", "output": "{\"ok\":true}"}));
        s.frame = Some("AAAA".into());
        s.user_turn("The screen now.");
        s.request();
        assert!(s.prev.is_none());
        assert_eq!(s.pictures, 1);
    }
}
