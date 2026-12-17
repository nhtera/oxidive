//! Gemini Decision 2: one-pass yes/no and pick-one answers about a
//! screenshot, used to check a "done" before trusting it.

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
