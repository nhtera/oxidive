//! MCP servers the user added in Settings, offered to the planner as extra
//! tools next to Oxidive's own. Only local (stdio) servers: each one is
//! started for the task and stopped when it ends.
//!
//! The configuration is the usual `mcpServers` JSON:
//! `{"mcpServers": {"name": {"command": "npx", "args": ["-y", "pkg"], "env": {}}}}`
//! (the inner map alone works too).
//!
//! A tool its server marks read-only runs freely; any other asks the user
//! first, unless bypass is on. After text on screen gave orders to an AI,
//! every tool that is not read-only asks, even in bypass mode.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{channel, Receiver};
use std::time::Duration;

use anyhow::{anyhow, bail, Context, Result};
use serde_json::{json, Map, Value};

const PROTOCOL: &str = "2025-06-18";

struct Server {
    name: String,
    child: Child,
    stdin: ChildStdin,
    replies: Receiver<Value>,
    next_id: u64,
}

impl Server {
    fn start(name: &str, spec: &Value) -> Result<Self> {
        let command = spec["command"].as_str().filter(|c| !c.trim().is_empty()).ok_or_else(|| anyhow!("no command (only local servers are supported)"))?;
        let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
        // An app opened from Finder has a short PATH: add the usual places
        // for npx, uvx, node and python.
        let mut path = vec![home.join(".local/bin"), PathBuf::from("/opt/homebrew/bin"), PathBuf::from("/usr/local/bin"), home.join(".cargo/bin")];
        if let Some(p) = std::env::var_os("PATH") {
            path.extend(std::env::split_paths(&p));
        }
        let mut cmd = Command::new(command);
        cmd.args(spec["args"].as_array().into_iter().flatten().filter_map(Value::as_str))
            .env("PATH", std::env::join_paths(path)?)
            .current_dir(&home)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        // Oxidive's own keys stay out of other programs.
        cmd.env_remove("GEMINI_API_KEY").env_remove("OXIDIVE_PLANNER_KEY");
        for (k, v) in spec["env"].as_object().into_iter().flatten() {
            if let Some(v) = v.as_str() {
                cmd.env(k, v);
            }
        }
        let mut child = cmd.spawn().with_context(|| format!("starting {command}"))?;
        let stdin = child.stdin.take().context("no stdin")?;
        let stdout = child.stdout.take().context("no stdout")?;
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if let Ok(v) = serde_json::from_str::<Value>(&line) {
                    if tx.send(v).is_err() {
                        return;
                    }
                }
            }
        });
        let mut s = Self { name: name.to_string(), child, stdin, replies: rx, next_id: 0 };
        s.request("initialize", json!({"protocolVersion": PROTOCOL, "capabilities": {}, "clientInfo": {"name": "oxidive", "version": env!("CARGO_PKG_VERSION")}}), Duration::from_secs(60))?;
        writeln!(s.stdin, "{}", json!({"jsonrpc": "2.0", "method": "notifications/initialized"}))?;
        Ok(s)
    }

    fn request(&mut self, method: &str, params: Value, wait: Duration) -> Result<Value> {
        self.next_id += 1;
        let id = self.next_id;
        writeln!(self.stdin, "{}", json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}))?;
        let deadline = std::time::Instant::now() + wait;
        loop {
            let left = deadline.saturating_duration_since(std::time::Instant::now());
            if left.is_zero() {
                bail!("{} did not answer {method} within {} s", self.name, wait.as_secs());
            }
            let v = self.replies.recv_timeout(left).map_err(|_| anyhow!("{} stopped", self.name))?;
            // A request from the server (sampling, roots): not supported.
            if v.get("method").is_some() {
                if let Some(rid) = v.get("id") {
                    let _ = writeln!(self.stdin, "{}", json!({"jsonrpc": "2.0", "id": rid, "error": {"code": -32601, "message": "not supported by Oxidive"}}));
                }
                continue;
            }
            if v["id"].as_u64() != Some(id) {
                continue;
            }
            if let Some(e) = v.get("error") {
                bail!("{}: {}", self.name, e["message"].as_str().unwrap_or(&e.to_string()));
            }
            return Ok(v["result"].clone());
        }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

struct Tool {
    server: usize,
    name: String,
    read_only: bool,
}

#[derive(Default)]
pub struct McpClients {
    servers: Vec<Server>,
    tools: HashMap<String, Tool>,
    declarations: Vec<Value>,
}

/// The servers in a configuration, by name.
pub fn servers_in(config: &Value) -> Vec<(String, Value)> {
    let map = config.get("mcpServers").unwrap_or(config);
    map.as_object().map(|m| m.iter().filter(|(_, v)| !v["disabled"].as_bool().unwrap_or(false)).map(|(k, v)| (k.clone(), v.clone())).collect()).unwrap_or_default()
}

fn safe(s: &str) -> String {
    s.chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' { c } else { '_' }).collect()
}

/// A JSON schema as the planners' function declarations take it
/// (Gemini's subset: upper-case types, no extras).
pub fn to_declared_schema(v: &Value) -> Value {
    let ty = match &v["type"] {
        Value::String(t) => t.clone(),
        Value::Array(a) => a.iter().filter_map(Value::as_str).find(|t| *t != "null").unwrap_or("string").to_string(),
        _ if v.get("properties").is_some() => "object".into(),
        _ => "string".into(),
    };
    let mut out = Map::new();
    out.insert("type".into(), json!(ty.to_uppercase()));
    if let Some(d) = v["description"].as_str() {
        out.insert("description".into(), json!(d.chars().take(500).collect::<String>()));
    }
    if let Some(e) = v["enum"].as_array() {
        let e: Vec<Value> = e.iter().filter(|x| x.is_string()).cloned().collect();
        if !e.is_empty() && ty == "string" {
            out.insert("enum".into(), Value::Array(e));
        }
    }
    match ty.as_str() {
        "object" => {
            let mut props = Map::new();
            for (k, p) in v["properties"].as_object().into_iter().flatten() {
                props.insert(k.clone(), to_declared_schema(p));
            }
            let req: Vec<Value> = v["required"].as_array().into_iter().flatten().filter(|r| r.as_str().is_some_and(|r| props.contains_key(r))).cloned().collect();
            out.insert("properties".into(), Value::Object(props));
            if !req.is_empty() {
                out.insert("required".into(), Value::Array(req));
            }
        }
        "array" => {
            out.insert("items".into(), to_declared_schema(v.get("items").unwrap_or(&json!({"type": "string"}))));
        }
        _ => {}
    }
    Value::Object(out)
}

impl McpClients {
    /// Start every server in the configuration. Servers that fail are
    /// left out and named in the returned notes.
    pub fn start(config: &Value) -> (Self, Vec<String>) {
        let mut me = Self::default();
        let mut notes = Vec::new();
        for (name, spec) in servers_in(config) {
            let started = Server::start(&name, &spec).and_then(|mut s| {
                let list = s.request("tools/list", json!({}), Duration::from_secs(30))?;
                Ok((s, list))
            });
            let (server, list) = match started {
                Ok(x) => x,
                Err(e) => {
                    notes.push(format!("MCP server {name} was not used: {e}"));
                    continue;
                }
            };
            let idx = me.servers.len();
            me.servers.push(server);
            for t in list["tools"].as_array().into_iter().flatten() {
                let Some(tool) = t["name"].as_str() else { continue };
                let mut full = format!("mcp__{}__{}", safe(&name), safe(tool));
                full.truncate(64);
                let read_only = t["annotations"]["readOnlyHint"].as_bool().unwrap_or(false);
                let desc = format!(
                    "[MCP server {name}{}] {}",
                    if read_only { ", read-only" } else { "" },
                    t["description"].as_str().unwrap_or("").chars().take(800).collect::<String>()
                );
                me.declarations.push(json!({"name": full, "description": desc, "behavior": "BLOCKING", "parameters": to_declared_schema(t.get("inputSchema").unwrap_or(&json!({"type": "object"})))}));
                me.tools.insert(full, Tool { server: idx, name: tool.to_string(), read_only });
            }
        }
        (me, notes)
    }

    pub fn is_empty(&self) -> bool {
        self.tools.is_empty()
    }

    pub fn declarations(&self) -> &[Value] {
        &self.declarations
    }

    pub fn has(&self, name: &str) -> bool {
        self.tools.contains_key(name)
    }

    /// (server, tool, read-only) for a declared name.
    pub fn describe(&self, name: &str) -> Option<(String, String, bool)> {
        self.tools.get(name).map(|t| (self.servers[t.server].name.clone(), t.name.clone(), t.read_only))
    }

    /// Call a tool; its text content, and whether the server said it failed.
    pub fn call(&mut self, name: &str, args: &Value) -> Result<(String, bool)> {
        let t = self.tools.get(name).ok_or_else(|| anyhow!("no MCP tool {name}"))?;
        let (server, tool) = (t.server, t.name.clone());
        let r = self.servers[server].request("tools/call", json!({"name": tool, "arguments": if args.is_object() { args.clone() } else { json!({}) }}), Duration::from_secs(120))?;
        let mut text = String::new();
        for c in r["content"].as_array().into_iter().flatten() {
            match c["type"].as_str() {
                Some("text") => text.push_str(c["text"].as_str().unwrap_or("")),
                Some(other) => text.push_str(&format!("[{other} content not shown]")),
                None => {}
            }
            text.push('\n');
        }
        if text.trim().is_empty() {
            if let Some(s) = r.get("structuredContent") {
                text = s.to_string();
            }
        }
        Ok((text.trim().chars().take(8000).collect(), r["isError"].as_bool().unwrap_or(false)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_schemas_become_declared_schemas() {
        let s = to_declared_schema(&json!({"type": "object", "$schema": "x", "additionalProperties": false,
            "properties": {"path": {"type": "string", "description": "File"}, "n": {"type": ["integer", "null"]}, "tags": {"type": "array", "items": {"type": "string"}}},
            "required": ["path", "gone"]}));
        assert_eq!(s["type"], "OBJECT");
        assert_eq!(s["properties"]["n"]["type"], "INTEGER");
        assert_eq!(s["properties"]["tags"]["items"]["type"], "STRING");
        assert_eq!(s["required"], json!(["path"]));
        assert!(s.get("additionalProperties").is_none());
    }

    #[test]
    fn both_config_shapes_are_read() {
        assert_eq!(servers_in(&json!({"mcpServers": {"a": {"command": "x"}}})).len(), 1);
        assert_eq!(servers_in(&json!({"a": {"command": "x"}, "b": {"command": "y", "disabled": true}})).len(), 1);
        assert!(servers_in(&Value::Null).is_empty());
    }

    /// A real stdio server: oxidive-core's own `mcp` command is not usable
    /// here (it needs a desktop), so a tiny shell script stands in.
    #[test]
    fn a_stdio_server_is_listed_and_called() {
        let dir = std::env::temp_dir().join(format!("oxmcp-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let script = dir.join("server.py");
        std::fs::write(&script, r#"import json,sys
for line in sys.stdin:
    m=json.loads(line); i=m.get("id")
    if i is None: continue
    if m["method"]=="initialize": r={"protocolVersion":"2025-06-18","capabilities":{"tools":{}},"serverInfo":{"name":"t","version":"1"}}
    elif m["method"]=="tools/list": r={"tools":[{"name":"echo","description":"Echo","inputSchema":{"type":"object","properties":{"text":{"type":"string"}}},"annotations":{"readOnlyHint":True}}]}
    elif m["method"]=="tools/call": r={"content":[{"type":"text","text":"echo: "+m["params"]["arguments"].get("text","")}]}
    else: r={}
    print(json.dumps({"jsonrpc":"2.0","id":i,"result":r}),flush=True)
"#).unwrap();
        let (mut c, notes) = McpClients::start(&json!({"mcpServers": {"my tools": {"command": "python3", "args": [script.to_str().unwrap()]}}}));
        assert!(notes.is_empty(), "{notes:?}");
        assert!(c.has("mcp__my_tools__echo"));
        assert_eq!(c.describe("mcp__my_tools__echo").unwrap().2, true);
        let (text, err) = c.call("mcp__my_tools__echo", &json!({"text": "hi"})).unwrap();
        assert_eq!((text.as_str(), err), ("echo: hi", false));
        let (_, notes) = McpClients::start(&json!({"bad": {"command": "/no/such/server"}}));
        assert_eq!(notes.len(), 1);
        let _ = std::fs::remove_dir_all(dir);
    }
}
