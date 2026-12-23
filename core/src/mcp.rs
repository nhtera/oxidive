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
use crate::engine::{Control, Planner, Steps, run_task};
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

/// OXIDIVE_MCP_STEPS=1 (trial): the agent acts itself, step by step.
pub fn step_tools() -> Value {
    json!([
        {"name": "oxidive_look", "description": "What is on screen: the app in front and its visible controls, each with a row number [n]. Exact and quick. Set picture to true only when the names are not enough.",
         "inputSchema": {"type": "object", "properties": {"picture": {"type": "boolean"}}}},
        {"name": "oxidive_do", "description": "Act on this Mac: one or more steps in order, stopping at the first that fails. Returns each result and the controls visible afterwards, so no look is needed in between. Send all steps you are already sure of together. Steps that send, pay, delete or grant access are refused: ask the user to do those.",
         "inputSchema": {"type": "object", "properties": {"steps": {"type": "array", "maxItems": 20, "items": {"type": "object", "properties": {
             "do": {"type": "string", "enum": STEPS, "description": "click (label, or row; count 2 double-clicks; button; modifiers), type_text (text; label clicks that field first; replace clears a one-line field), key (combo such as return, cmd+s), scroll (label of a control in the list, amount: positive is down), drag (label to to_label), open_app (name), open_url (url), menu (path such as File > New), read_text (label: the exact text there), wait (text or label to wait for, seconds)"},
             "label": {"type": "string", "description": "The control's name exactly as listed"},
             "row": {"type": "integer", "description": "Its row number from the last list"},
             "x": {"type": "integer", "description": "Only for things without a name: 0-999 across the picture"}, "y": {"type": "integer"},
             "text": {"type": "string"}, "replace": {"type": "boolean"}, "combo": {"type": "string"}, "amount": {"type": "integer"},
             "count": {"type": "integer"}, "button": {"type": "string", "enum": ["left", "right", "middle"]}, "modifiers": {"type": "array", "items": {"type": "string"}},
             "to_label": {"type": "string"}, "to_x": {"type": "integer"}, "to_y": {"type": "integer"},
             "name": {"type": "string"}, "url": {"type": "string"}, "path": {"type": "string"}, "seconds": {"type": "integer"}
         }, "required": ["do"]}}}, "required": ["steps"]}},
    ])
}

const STEPS: [&str; 10] = ["click", "type_text", "key", "scroll", "drag", "open_app", "open_url", "menu", "read_text", "wait"];

pub fn steps_on() -> bool {
    std::env::var("OXIDIVE_MCP_STEPS").is_ok_and(|v| v == "1")
}

/// One call of a step tool.
fn step_call(params: &Value, s: &mut Steps) -> Result<Value, (i64, String)> {
    let args = &params["arguments"];
    match params["name"].as_str().unwrap_or("") {
        "oxidive_look" => {
            let (state, jpeg) = s.look(args["picture"].as_bool() == Some(true)).map_err(|e| (-32000, format!("{e:#}")))?;
            let mut out = text(state.to_string());
            if let (Some(j), Some(c)) = (jpeg, out["content"].as_array_mut()) {
                c.push(json!({"type": "image", "data": base64::engine::general_purpose::STANDARD.encode(j), "mimeType": "image/jpeg"}));
            }
            Ok(out)
        }
        "oxidive_do" => {
            let steps = args["steps"].as_array().filter(|v| !v.is_empty()).ok_or((-32602, "steps is required".to_string()))?;
            let mut results = Vec::new();
            for step in steps.iter().take(20) {
                let name = step["do"].as_str().unwrap_or("");
                if !STEPS.contains(&name) {
                    results.push(json!({"ok": false, "error": format!("unknown step {name:?}")}));
                    break;
                }
                let mut a = step.clone();
                if let Some(o) = a.as_object_mut() {
                    o.remove("do");
                }
                let r = s.act(name, a);
                let ok = r["ok"].as_bool() == Some(true);
                results.push(r);
                if !ok {
                    break;
                }
            }
            let (state, _) = s.look(false).map_err(|e| (-32000, format!("{e:#}")))?;
            Ok(text(json!({"results": results, "not_run": steps.len() - results.len(), "now": state}).to_string()))
        }
        other => Err((-32602, format!("unknown tool {other}"))),
    }
}

/// Answer one request in a step session.
fn handle_step(req: &Value, s: &mut Steps) -> Option<Value> {
    let id = req.get("id")?.clone();
    let r = match req["method"].as_str().unwrap_or("") {
        "tools/list" => Ok(json!({"tools": step_tools()})),
        "tools/call" => step_call(&req["params"], s),
        _ => return handle(req, &|_| anyhow::bail!("no planner here"), &|| anyhow::bail!("no desktop here")),
    };
    Some(match r {
        Ok(r) => json!({"jsonrpc": "2.0", "id": id, "result": r}),
        Err((code, msg)) => json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": msg}}),
    })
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
    if steps_on() {
        let mut d = desktop()?;
        let cfg: TaskConfig = serde_json::from_value(json!({"task": "", "mode": "act", "background": std::env::var("OXIDIVE_MCP_BACKGROUND").map_or(true, |v| v != "0")}))?;
        let nobody = Planner { url: String::new(), key: None };
        let ctl = Control::new(Arc::new(Mutex::new(Vec::new())));
        let emit = |e: Event| if matches!(e, Event::Hold { .. }) { ctl.answer_hold(false) };
        let mut s = Steps::new(&cfg, &nobody, d.as_mut(), &ctl, Policy::default(), &emit);
        return lines(&mut |req| handle_step(req, &mut s));
    }
    lines(&mut |req| handle(req, planner, desktop))
}

fn lines(answer: &mut dyn FnMut(&Value) -> Option<Value>) -> Result<()> {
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
        if let Some(resp) = answer(&req) {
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

    #[test]
    fn steps_run_in_order_stop_at_a_failure_and_never_send() {
        let cfg: TaskConfig = serde_json::from_value(json!({"task": "", "mode": "act"})).unwrap();
        let nobody = Planner { url: String::new(), key: None };
        let ctl = Control::new(Arc::new(Mutex::new(Vec::new())));
        let emit = |e: Event| if matches!(e, Event::Hold { .. }) { ctl.answer_hold(false) };
        let mut d = FakeDesktop::new();
        {
            let mut s = Steps::new(&cfg, &nobody, &mut d, &ctl, Policy::default(), &emit);
            let mut ask = |name: &str, args: Value| -> Value {
                let r = handle_step(&json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": name, "arguments": args}}), &mut s).unwrap();
                serde_json::from_str(r["result"]["content"][0]["text"].as_str().unwrap_or_else(|| panic!("{r}"))).unwrap()
            };
            let seen = ask("oxidive_look", json!({}));
            assert!(seen["visible_controls"].as_str().unwrap().contains("Appearance"), "{seen}");
            let r = ask("oxidive_do", json!({"steps": [{"do": "click", "label": "Appearance"}, {"do": "type_text", "text": "dark"}]}));
            assert!(r["results"].as_array().unwrap().iter().all(|r| r["ok"] == true), "{r}");
            let r = ask("oxidive_do", json!({"steps": [{"do": "click", "label": "Send"}, {"do": "type_text", "text": "never"}]}));
            assert_eq!((r["results"].as_array().unwrap().len(), &r["not_run"]), (1, &json!(1)), "{r}");
            assert_eq!(r["results"][0]["ok"], false);
            let r = ask("oxidive_do", json!({"steps": [{"do": "files", "op": "trash"}]}));
            assert_eq!(r["results"][0]["ok"], false, "only the listed steps");
        }
        assert_eq!(d.clicks, vec![(100, 115)]);
        assert_eq!(d.typed, vec!["dark".to_string()]);
    }
}
