//! A minimal MCP server over stdio (JSON-RPC 2.0, one message per line), so
//! other agents (Claude Code, Codex, Cursor) can watch the screen and run
//! tasks through the same engine and safety gate. Holds are answered "no":
//! nobody can press Go from an MCP client.
use std::io::{BufRead, Write};
use std::sync::{Arc, Mutex};

use anyhow::Result;
use base64::Engine as _;
use serde_json::{Value, json};

use crate::desktop::Desktop;
use crate::engine::{Control, Planner, run_task};
use crate::protocol::{Event, TaskConfig};
use crate::settle::Policy;
use crate::vision;

pub const PROTOCOL: &str = "2025-06-18";

pub fn tools() -> Value {
    json!([
        {"name": "oxidive_observe", "description": "The current screen: a JPEG screenshot, the frontmost app and the names of its visible controls.",
         "inputSchema": {"type": "object", "properties": {}}},
        {"name": "oxidive_run_task", "description": "Do a task on this Mac with Oxidive (Gemini Live planner, Accessibility, local safety gate). Risky actions are refused because nobody can confirm them here. Returns the receipt and the steps.",
         "inputSchema": {"type": "object", "properties": {
             "text": {"type": "string", "description": "What to do, in plain words"},
             "mode": {"type": "string", "enum": ["act", "dry_run"], "description": "dry_run plans and clicks nothing"},
             "background": {"type": "boolean", "description": "Act through Accessibility without moving the pointer (default true)"}},
           "required": ["text"]}},
    ])
}

fn text(s: String) -> Value {
    json!({"content": [{"type": "text", "text": s}]})
}

/// Answer one JSON-RPC request; `None` for notifications.
pub fn handle(req: &Value, planner: &dyn Fn(&TaskConfig) -> Result<Planner>, desktop: &dyn Fn() -> Result<Box<dyn Desktop>>) -> Option<Value> {
    let id = req.get("id")?.clone();
    let method = req["method"].as_str().unwrap_or("");
    let result = match method {
        "initialize" => Ok(json!({"protocolVersion": PROTOCOL, "capabilities": {"tools": {}}, "serverInfo": {"name": "oxidive", "version": env!("CARGO_PKG_VERSION")}})),
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({"tools": tools()})),
        "tools/call" => call(&req["params"], planner, desktop),
        _ => Err((-32601, format!("unknown method {method}"))),
    };
    Some(match result {
        Ok(r) => json!({"jsonrpc": "2.0", "id": id, "result": r}),
        Err((code, msg)) => json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": msg}}),
    })
}

fn call(params: &Value, planner: &dyn Fn(&TaskConfig) -> Result<Planner>, desktop: &dyn Fn() -> Result<Box<dyn Desktop>>) -> Result<Value, (i64, String)> {
    let args = &params["arguments"];
    match params["name"].as_str().unwrap_or("") {
        "oxidive_observe" => {
            let mut d = desktop().map_err(|e| (-32000, format!("{e:#}")))?;
            let frame = d.grab().map_err(|e| (-32000, format!("{e:#}")))?;
            let jpeg = vision::encode_jpeg(&frame, None, 1024, 70).map_err(|e| (-32000, format!("{e:#}")))?;
            let app = d.front_app().unwrap_or_default();
            let names: Vec<String> = d.elements().into_iter().map(|e| e.name).filter(|n| !n.trim().is_empty()).take(150).collect();
            Ok(json!({"content": [
                {"type": "image", "data": base64::engine::general_purpose::STANDARD.encode(jpeg), "mimeType": "image/jpeg"},
                {"type": "text", "text": format!("Frontmost app: {app}\nVisible controls: {}", names.join(" | "))},
            ]}))
        }
        "oxidive_run_task" => {
            let task = args["text"].as_str().unwrap_or("").trim().to_string();
            if task.is_empty() {
                return Err((-32602, "text is required".into()));
            }
            let cfg: TaskConfig = serde_json::from_value(json!({
                "task": task,
                "mode": args["mode"].as_str().unwrap_or("act"),
                "background": args["background"].as_bool().unwrap_or(true),
                "pointer_cmd": std::env::var("OXIDIVE_POINTER").unwrap_or_default(),
            }))
            .map_err(|e| (-32602, e.to_string()))?;
            let p = planner(&cfg).map_err(|e| (-32000, format!("{e:#}")))?;
            let mut d = desktop().map_err(|e| (-32000, format!("{e:#}")))?;
            let ctl = Control::new(Arc::new(Mutex::new(Vec::new())));
            let steps = Mutex::new(Vec::new());
            let receipt = run_task(&cfg, &p, d.as_mut(), &ctl, Policy::default(), &|e| match &e {
                Event::Hold { .. } => ctl.answer_hold(false),
                Event::State { state: crate::protocol::State::Paused, .. } => ctl.stop(),
                Event::Step { entry } => steps.lock().unwrap().push(entry.clone()),
                _ => {}
            });
            let steps = steps.into_inner().unwrap_or_default();
            Ok(text(serde_json::to_string_pretty(&json!({"receipt": receipt, "steps": steps})).unwrap_or_default()))
        }
        other => Err((-32602, format!("unknown tool {other}"))),
    }
}

/// Serve MCP on stdin and stdout until stdin closes.
pub fn serve(planner: &dyn Fn(&TaskConfig) -> Result<Planner>, desktop: &dyn Fn() -> Result<Box<dyn Desktop>>) -> Result<()> {
    let stdin = std::io::stdin();
    let mut out = std::io::stdout();
    for line in stdin.lock().lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let Ok(req) = serde_json::from_str::<Value>(&line) else {
            writeln!(out, "{}", json!({"jsonrpc": "2.0", "id": null, "error": {"code": -32700, "message": "parse error"}}))?;
            continue;
        };
        if let Some(resp) = handle(&req, planner, desktop) {
            writeln!(out, "{resp}")?;
            out.flush()?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fake::FakeDesktop;

    #[test]
    fn lists_tools_and_observes_the_screen() {
        let planner = |_: &TaskConfig| -> Result<Planner> { anyhow::bail!("no planner in this test") };
        let desktop = || -> Result<Box<dyn Desktop>> { Ok(Box::new(FakeDesktop::new())) };
        let init = handle(&json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {}}), &planner, &desktop).unwrap();
        assert_eq!(init["result"]["serverInfo"]["name"], "oxidive");
        let list = handle(&json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}), &planner, &desktop).unwrap();
        assert_eq!(list["result"]["tools"].as_array().unwrap().len(), 2);
        let obs = handle(&json!({"jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": {"name": "oxidive_observe", "arguments": {}}}), &planner, &desktop).unwrap();
        let content = obs["result"]["content"].as_array().unwrap();
        assert_eq!(content[0]["type"], "image");
        assert!(content[1]["text"].as_str().unwrap().contains("Appearance"));
        assert!(handle(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}), &planner, &desktop).is_none());
    }
}
