//! The text lane's lean turn: when the screen is a grid of texts and the
//! last reply only pressed keys, the next keys come from one fresh, stateless
//! request (short instructions, the task, the grid as text, the last keys),
//! answered in plain text and streamed. Measured with gpt-6.1-terra, effort
//! none: about 0.6-0.7 s to a complete reply, against 0.9 s unstreamed and
//! 0.85 s on the task's chained conversation with its tools and history.
use std::io::{BufRead, BufReader};
use std::time::{Duration, Instant};

use anyhow::{Result, anyhow, bail};
use serde_json::{Value, json};

/// What a grid-as-text turn is told: the grid and the reply rule, with no
/// rules of any game (what the keys do is the task's business).
pub const INSTRUCTIONS: &str = "You press keys for the user to do a task in an app. The app shows a grid; each message gives it as text: rows top to bottom, cells left to right, '.' is an empty cell. ";
/// OXIDIVE_LEAN_PROMPT=game: the wording that scored best in the bench
/// (exact3, 2048 named with its rules), against the generic one above. It is
/// game-specific, so it stays behind this switch (round 3: generic lean3 won
/// 13/30, this wording 38/60 over two runs).
pub const GAME_INTRO: &str = "You play a sliding-tile merge game (2048) for the user by pressing arrow keys. Each message shows the board as 4 rows of 4 cells, top row first, '.' is empty. A key slides every tile that way; two equal tiles that meet merge into their sum; then one new 2 or 4 appears. ";

fn intro() -> &'static str {
    if std::env::var("OXIDIVE_LEAN_PROMPT").is_ok_and(|v| v.trim() == "game") { GAME_INTRO } else { INSTRUCTIONS }
}

pub const BATCH: usize = 3;
/// Adaptive (OXIDIVE_LEAN_LOW_EMPTY=E, default 2, "off" turns it off): a careful turn, effort
/// low, when the grid has E or fewer empty cells or the last batch hit a key
/// that moved nothing. OXIDIVE_LEAN_LOW_KEYS (1 or 2, default 1) keys in it.
/// Bench: E=2 won 19/30 against 13/30 without it, at 107 s a win.
pub fn low_empty() -> Option<usize> {
    match std::env::var("OXIDIVE_LEAN_LOW_EMPTY") {
        Ok(v) => v.trim().parse().ok(),
        // Live: 4 of 10 games to 256 with it, 3 of 10 without.
        Err(_) => Some(2),
    }
}

pub fn low_keys() -> usize {
    std::env::var("OXIDIVE_LEAN_LOW_KEYS").ok().and_then(|v| v.trim().parse().ok()).filter(|k| (1..=3).contains(k)).unwrap_or(1)
}

/// Output tokens for a low-effort turn: its reasoning comes out of them.
pub const LOW_MAX_OUT: u32 = 1500;

/// The reply rule for `n` keys.
pub fn reply_rule(n: usize) -> String {
    match n {
        1 => REPLY_ONE.to_string(),
        3 => REPLY_BATCH.to_string(),
        n => REPLY_BATCH.replacen("exactly 3 keys", &format!("exactly {n} keys"), 1).replacen("(such as: left, down, left)", "(such as: left, down)", 1),
    }
}
pub const REPLY_BATCH: &str = "Reply with exactly 3 keys to press, comma separated (such as: left, down, left), from up, down, left, right. They are pressed in order without looking in between; the rest are skipped after one that changes nothing. Reply with the single word look instead when you need to see the screen (the task is done, nothing can move, or something unexpected). No other text.";
pub const REPLY_ONE: &str = "Reply with exactly one key to press: up, down, left or right. Reply with the single word look instead when you need to see the screen (the task is done, nothing can move, or something unexpected). No other text.";

/// The model's answer: keys to press, or a request for a full look.
#[derive(Debug, PartialEq)]
pub enum Answer {
    Keys(Vec<String>),
    Look,
}

/// Keys from a plain-text reply; anything that is not only key names (and
/// not the word look) is no answer, and the caller takes a full look.
pub fn parse(text: &str, max: usize) -> Option<Answer> {
    let t = text.trim().trim_end_matches('.').to_lowercase();
    if t == "look" {
        return Some(Answer::Look);
    }
    let keys: Vec<String> = t.split([',', '\n', ';']).map(|k| k.trim().trim_end_matches('.').to_string()).filter(|k| !k.is_empty()).collect();
    if keys.is_empty() || !keys.iter().all(|k| matches!(k.as_str(), "up" | "down" | "left" | "right")) {
        return None;
    }
    Some(Answer::Keys(keys.into_iter().take(max).collect()))
}

/// The user message of one lean turn.
pub fn message(task: &str, grid: &str, last: &[String], nochange: &[String]) -> String {
    let mut m = format!("Task: {}\nGrid:\n{grid}", task.trim());
    if !last.is_empty() {
        m.push_str(&format!("\nYour last keys: {}", last[last.len().saturating_sub(6)..].join(", ")));
    }
    if !nochange.is_empty() {
        m.push_str(&format!("\nThese keys changed nothing on this grid: {}", nochange.join(", ")));
    }
    m
}

pub struct Reply {
    pub text: String,
    /// Time to the first text, and to the end of the reply (ms).
    pub first_ms: f64,
    pub total_ms: f64,
}

/// One streamed request: the Responses API at api.openai.com, Chat
/// Completions anywhere else (DeepSeek: thinking off for effort none).
pub fn ask(base: &str, key: &str, model: &str, effort: &str, reply_rule: &str, input: &str, max_out: u32) -> Result<Reply> {
    if base.contains("api.openai.com") { ask_responses(base, key, model, effort, reply_rule, input, max_out) } else { ask_chat(base, key, model, effort, reply_rule, input, max_out) }
}

/// The body of a Chat Completions lean turn.
pub fn chat_body(base: &str, model: &str, effort: &str, reply_rule: &str, input: &str, max_out: u32) -> Value {
    let mut body = json!({
        "model": model,
        "stream": true,
        "max_tokens": max_out,
        "messages": [{"role": "system", "content": format!("{}{reply_rule}", intro())}, {"role": "user", "content": input}],
    });
    let thinking_off = effort.is_empty() || effort == "none";
    if base.contains("deepseek") {
        // DeepSeek thinks by default (1,500 tokens and 6 s for one move);
        // its switch: thinking disabled. Low thinking needs a large budget.
        if thinking_off {
            body["thinking"] = json!({"type": "disabled"});
        } else {
            body["reasoning_effort"] = json!(effort);
            body["max_tokens"] = json!(max_out.max(8000));
        }
    } else if !effort.is_empty() {
        body["reasoning_effort"] = json!(effort);
    }
    body
}

fn ask_chat(base: &str, key: &str, model: &str, effort: &str, reply_rule: &str, input: &str, max_out: u32) -> Result<Reply> {
    let body = chat_body(base, model, effort, reply_rule, input, max_out);
    let url = format!("{}/chat/completions", base.trim_end_matches('/'));
    stream(&url, key, &body, |ev| {
        let d = &ev["choices"][0]["delta"]["content"];
        (d.as_str().map(str::to_string), ev["choices"][0]["finish_reason"].is_string())
    })
}

/// POST `body`, read the server-sent events, and collect the text that
/// `pick` finds in each (it also says when the reply has ended).
fn stream(url: &str, key: &str, body: &Value, pick: impl Fn(&Value) -> (Option<String>, bool)) -> Result<Reply> {
    static AGENT: std::sync::OnceLock<ureq::Agent> = std::sync::OnceLock::new();
    let agent = AGENT.get_or_init(|| ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(60))).build().into());
    let t = Instant::now();
    let resp = agent
        .post(url)
        .header("authorization", &format!("Bearer {key}"))
        .send_json(body)
        .map_err(|e| anyhow!("lean turn: {}", e.to_string().replace(key, "<key>")))?;
    let (mut text, mut first) = (String::new(), None);
    for line in BufReader::new(resp.into_body().into_reader()).lines() {
        let line = line?;
        let Some(data) = line.strip_prefix("data: ") else { continue };
        if data.trim() == "[DONE]" {
            break;
        }
        let Ok(ev) = serde_json::from_str::<Value>(data) else { continue };
        if ev["type"] == "response.failed" || ev["type"] == "error" || ev.get("error").is_some_and(|e| !e.is_null()) {
            bail!("lean turn: {}", ev.to_string().chars().take(300).collect::<String>());
        }
        let (piece, end) = pick(&ev);
        if let Some(p) = piece.filter(|p| !p.is_empty()) {
            first.get_or_insert_with(|| t.elapsed());
            text.push_str(&p);
        }
        if end {
            break;
        }
    }
    let ms = |d: Duration| d.as_secs_f64() * 1000.0;
    Ok(Reply { text, first_ms: first.map(ms).unwrap_or(0.0), total_ms: ms(t.elapsed()) })
}

/// One streamed Responses request to `base` (https://api.openai.com/v1).
fn ask_responses(base: &str, key: &str, model: &str, effort: &str, reply_rule: &str, input: &str, max_out: u32) -> Result<Reply> {
    let mut body = json!({
        "model": model,
        "instructions": format!("{}{reply_rule}", intro()),
        "input": [{"role": "user", "content": [{"type": "input_text", "text": input}]}],
        "store": false,
        "stream": true,
        "service_tier": "fast",
        "max_output_tokens": max_out,
    });
    if !effort.is_empty() {
        body["reasoning"] = json!({"effort": effort});
    }
    let url = format!("{}/responses", base.trim_end_matches('/'));
    stream(&url, key, &body, |ev| match ev["type"].as_str().unwrap_or("") {
        "response.output_text.delta" => (ev["delta"].as_str().map(str::to_string), false),
        "response.completed" | "response.incomplete" => (None, true),
        _ => (None, false),
    })
}

/// Empty cells of a grid text.
pub fn empty_cells(grid: &str) -> usize {
    grid.split_whitespace().filter(|c| *c == ".").count()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replies_are_keys_look_or_nothing() {
        assert_eq!(parse("left, down, left", 3), Some(Answer::Keys(vec!["left".into(), "down".into(), "left".into()])));
        assert_eq!(parse("Up,down,left,right", 3), Some(Answer::Keys(vec!["up".into(), "down".into(), "left".into()])));
        assert_eq!(parse(" look. ", 3), Some(Answer::Look));
        assert_eq!(parse("I think left", 3), None);
        assert_eq!(parse("", 3), None);
    }

    #[test]
    fn deepseek_turns_think_only_when_asked() {
        let b = chat_body("https://api.deepseek.com", "deepseek-flash", "none", REPLY_BATCH, "Task: x", 24);
        assert_eq!((b["thinking"]["type"].as_str(), b["max_tokens"].as_u64(), b.get("reasoning_effort").is_none()), (Some("disabled"), Some(24), true));
        let b = chat_body("https://api.deepseek.com", "deepseek-flash", "low", REPLY_ONE, "Task: x", 1500);
        assert_eq!((b["reasoning_effort"].as_str(), b["max_tokens"].as_u64(), b.get("thinking").is_none()), (Some("low"), Some(8000), true));
        let b = chat_body("http://localhost:11434/v1", "m", "", REPLY_BATCH, "Task: x", 24);
        assert!(b.get("thinking").is_none() && b.get("reasoning_effort").is_none());
    }

    #[test]
    fn reply_rules_for_one_two_and_three_keys() {
        assert_eq!(reply_rule(1), REPLY_ONE);
        assert!(reply_rule(2).contains("exactly 2 keys") && reply_rule(2).contains("(such as: left, down)"));
        assert_eq!(reply_rule(3), REPLY_BATCH);
    }

    #[test]
    fn the_message_has_the_task_grid_and_recent_keys() {
        let m = message("Reach 256 in 2048", ". 2\n4 .", &["up".into(), "left".into()], &["down".into()]);
        assert_eq!(m, "Task: Reach 256 in 2048\nGrid:\n. 2\n4 .\nYour last keys: up, left\nThese keys changed nothing on this grid: down");
        assert_eq!(empty_cells(". 2\n4 ."), 2);
    }
}
