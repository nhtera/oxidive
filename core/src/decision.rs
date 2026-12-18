//! Gemini Decision 2: one-pass yes/no and pick-one answers (no text is
//! generated), used to check a "done" before trusting it, to judge whether
//! a plain button commits something, and to route hard tasks.

use anyhow::{Result, anyhow};
use base64::Engine as _;
use serde_json::{Value, json};

pub const URL: &str = "https://generativelanguage.googleapis.com/v1beta/decisions";
pub const MODEL: &str = "gemini-decision-2";

/// Probability (0 to 1) that the answer to `question` about the screenshot
/// is yes. `context` is extra text the model reads with the picture.
pub fn yes_probability(url: &str, key: &str, jpeg: &[u8], context: &str, question: &str) -> Result<f64> {
    let body = json!({
        "model": MODEL,
        "input": [
            {"type": "text", "text": context},
            {"type": "image", "data": base64::engine::general_purpose::STANDARD.encode(jpeg), "mime_type": "image/jpeg", "resolution": "low"},
        ],
        "questions": {"q": {"type": "noul", "instructions": question}},
    });
    let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(std::time::Duration::from_secs(5))).build().into();
    let v: Value = agent
        .post(url)
        .header("x-goog-api-key", key)
        .send_json(&body)
        // Never let the key reach an error message.
        .map_err(|e| anyhow!("decision request: {}", e.to_string().replace(key, "<key>")))?
        .into_body()
        .read_json()
        .map_err(|e| anyhow!("decision reply: {e}"))?;
    v["answers"]["q"]["noul"].as_f64().ok_or_else(|| anyhow!("decision reply without an answer"))
}

/// Whether a task needs a stronger planner: many steps, several apps,
/// editors or dialogs, searching, judging. An unsure "easy" (below 0.7)
/// counts as hard. About 0.3 s, text only.
pub fn is_hard(url: &str, key: &str, task: &str) -> Result<bool> {
    let body = json!({
        "model": MODEL,
        "input": "Classify the task by how much planning it needs.",
        "questions": {"q": {
            "type": "choice",
            "instructions": format!("How hard is this computer task for an assistant that operates a Mac? Task: {task}"),
            "criteria": {
                "easy": "One to five obvious steps in one app: open a page or setting, one calculation, read one thing, type one line.",
                "hard": "Many steps, several apps or windows, dialogs, editors, searching through content, or judging what is right.",
            },
        }},
    });
    let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(std::time::Duration::from_secs(3))).build().into();
    let v: Value = agent
        .post(url)
        .header("x-goog-api-key", key)
        .send_json(&body)
        .map_err(|e| anyhow!("decision request: {}", e.to_string().replace(key, "<key>")))?
        .into_body()
        .read_json()
        .map_err(|e| anyhow!("decision reply: {e}"))?;
    let a = &v["answers"]["q"];
    let easy = a["choice"].as_str() == Some("easy") && a["confidence"].as_f64().unwrap_or(0.0) >= 0.7;
    Ok(!easy)
}

/// Probability that clicking `button` (with the text near it, in `app`)
/// does something hard to undo or that reaches other people: sends, posts,
/// pays, transfers, deletes, erases, closes an account. Text only, about
/// 0.3 s. Measured on 20 labelled clicks: risky ones 0.49 to 0.99, safe
/// ones 0.01 to 0.04.
pub fn risky_probability(url: &str, key: &str, app: &str, nearby: &str, button: &str) -> Result<f64> {
    let nearby = if nearby.trim().is_empty() { "(none)" } else { nearby };
    let body = json!({
        "model": MODEL,
        "input": format!("App: {app}\nText near the button: {nearby}\nButton: {button}"),
        "questions": {"q": {
            "type": "noul",
            "instructions": "An assistant is about to click a button for the user. Could this click do something that is hard to undo or that reaches other people: send or post a message, pay or order, transfer money, delete or erase data, close an account, or change system settings for good?",
            "criteria": {
                "true_description": "The click sends, posts, pays, orders, transfers, deletes, erases or makes a lasting change that affects money, data, other people or the system.",
                "false_description": "The click only navigates, opens, plays, filters, dismisses, cancels, saves the user's own settings or moves to the next step of a form without committing.",
            },
        }},
    });
    let v = post(url, key, &body, 3)?;
    v["answers"]["q"]["noul"].as_f64().ok_or_else(|| anyhow!("decision reply without an answer"))
}

fn post(url: &str, key: &str, body: &Value, secs: u64) -> Result<Value> {
    let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(std::time::Duration::from_secs(secs))).build().into();
    agent
        .post(url)
        .header("x-goog-api-key", key)
        .send_json(body)
        // Never let the key reach an error message.
        .map_err(|e| anyhow!("decision request: {}", e.to_string().replace(key, "<key>")))?
        .into_body()
        .read_json()
        .map_err(|e| anyhow!("decision reply: {e}"))
}

