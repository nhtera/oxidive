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

/// OXIDIVE_LEAN_FREE=1: the free batch (Open Voice Cursor's rule, applied to
/// keys): up to 6 keys, one per line, each pressed as soon as its line is
/// complete, with one settle after the reply instead of one per key; the
/// model stops early when the next key depends on seeing the result.
/// OXIDIVE_LEAN_FREE=1 sends the screen (1280 px wide) with the grid text;
/// OXIDIVE_LEAN_FREE=text the grid text only. Bench, 60 seeds: screen + grid
/// 47/60 at 83 s a win, text only 36/60 at 32 s, the 0.12.7 lane 37/60 at
/// 111 s, an Open Voice Cursor replica 45/60 at 105 s.
pub fn free_batch() -> Option<FreeView> {
    // On by default (live race: 6 of 6 games to 256); "0" turns it off.
    match std::env::var("OXIDIVE_LEAN_FREE").as_deref().map(str::trim) {
        Err(_) | Ok("1") | Ok("screen") => Some(FreeView::Screen),
        Ok("text") => Some(FreeView::Text),
        _ => None,
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FreeView {
    Text,
    Screen,
}
/// The screen of a free turn: the long edge and JPEG quality of the bench.
pub const FREE_SHOT_WIDTH: usize = 1280;
pub const FREE_SHOT_QUALITY: u8 = 85;
pub const SCREEN_INTRO: &str = "You press keys for the user to do a task in an app. Each message shows the app's screen and the grid it shows as text: rows top to bottom, cells left to right, '.' is an empty cell. ";
pub const FREE_MAX: usize = 6;
/// The free batch's reply rule, for `n` keys. A model repeats the length of
/// its own earlier replies (live 0.12.10: a first reply of 3-4 keys held at
/// 3-4 for the whole game, 4.2 keys a reply; a replay of those turns with
/// the same history gave 4.27). "n lines, or fewer only when the grid is
/// nearly full" sets the length from the board instead. Bench r9 (60 seeds,
/// varied first board, measured clock), n = 6: 46/60 wins, median 35.3 s,
/// 5.69 keys a reply, against 45/60, 50.8 s and 4.54 with "plan as many keys
/// ahead as you can" (an Open Voice Cursor replica: 49/60, 116.8 s). Careful
/// turns of 1-2 keys when 2 or fewer cells are empty did not win more
/// (45/60, 39.4 s).
pub fn reply_free_for(n: usize) -> String {
    format!("Reply only with keys to press, one per line, from up, down, left, right: {n} lines, or fewer only when the grid is nearly full. Each key is pressed as soon as its line is complete, without looking in between; then you get the new state. No other text.")
}

/// Keys a free-batch reply may hold, and the number its rule asks for.
/// Bench r14 (seeds 40-59, same request otherwise): 3 keys won 18/20 at a
/// median of 61.1 s with 57 requests a game; 6 keys 14/20 at 38.8 s with 34;
/// 4 keys 14/20 at 50.8 s; 6 while 6 or more cells are empty, else 3, 15/20
/// at 39.5 s; an Open Voice Cursor replica 13/20 at 122.2 s.
pub const FREE_KEYS: usize = 3;

/// OXIDIVE_LEAN_KEYS=N (1 to FREE_MAX) overrides FREE_KEYS; 6 is the faster
/// lane of 0.12.10-lane2.
pub fn free_keys() -> usize {
    std::env::var("OXIDIVE_LEAN_KEYS").ok().and_then(|v| v.trim().parse().ok()).filter(|n| (1..=FREE_MAX).contains(n)).unwrap_or(FREE_KEYS)
}

/// The reply rule for the current setting.
pub fn reply_free() -> String {
    reply_free_for(free_keys())
}

/// Added to the reply rule of a task's first turn when the free lane takes
/// it (before any planner turn): the model itself says whether the task is
/// played with these keys. Headless gate test (imgbench/gate.mjs, 18 tasks
/// x 3): keys for 2048 and a sliding puzzle, "no" for every Finder,
/// spreadsheet and calendar task, 54 of 54.
pub const START_GATE: &str = " If the task is not done by pressing only these four keys in this app, reply with the single word no instead.";

/// Earlier turns a free-batch request carries (bench r6: 26/30 with the
/// last 20, 20/30 with the last 4 and the same wording).
pub const FREE_EARLIER: usize = 20;

/// The user message of one free-batch turn.
pub fn free_message(task: &str, grid: &str, moved_nothing: bool) -> String {
    let mut m = format!("Task: {}\nGrid:\n{grid}", task.trim());
    if moved_nothing {
        m.push_str("\nYour last keys changed nothing.");
    }
    m
}

/// One line of a free-batch reply as a key, or None for anything else.
pub fn key_line(line: &str) -> Option<String> {
    let t = line.trim().trim_start_matches(['-', '*', '•']).trim().trim_end_matches(['.', ',', ';']).to_lowercase();
    let t = t.strip_prefix("key ").unwrap_or(&t).trim().to_string();
    matches!(t.as_str(), "up" | "down" | "left" | "right").then_some(t)
}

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
    /// The request was sent a second time (no line after `hedge_ms`).
    pub hedged: bool,
}

/// One streamed request: the Responses API at api.openai.com, Chat
/// Completions anywhere else (DeepSeek: thinking off for effort none).
pub fn ask(base: &str, key: &str, model: &str, effort: &str, reply_rule: &str, input: &str, max_out: u32) -> Result<Reply> {
    ask_lines(base, key, model, effort, reply_rule, &[], input, max_out, &mut |_| {})
}

/// `ask`, handing over each line of the reply as soon as it is complete.
/// `earlier`: the last turns as (what the model was shown, what it replied), oldest first.
#[allow(clippy::too_many_arguments)]
pub fn ask_lines(base: &str, key: &str, model: &str, effort: &str, reply_rule: &str, earlier: &[(String, String)], input: &str, max_out: u32, on_line: &mut dyn FnMut(&str)) -> Result<Reply> {
    ask_full(base, key, model, effort, intro(), reply_rule, earlier, input, None, max_out, on_line)
}

/// `ask_lines` with its own intro and, after the input, the screen (a JPEG).
#[allow(clippy::too_many_arguments)]
pub fn ask_full(base: &str, key: &str, model: &str, effort: &str, intro: &str, reply_rule: &str, earlier: &[(String, String)], input: &str, jpeg: Option<&[u8]>, max_out: u32, on_line: &mut dyn FnMut(&str)) -> Result<Reply> {
    use base64::Engine as _;
    let url = jpeg.map(|j| format!("data:image/jpeg;base64,{}", base64::engine::general_purpose::STANDARD.encode(j)));
    if base.contains("api.openai.com") { ask_responses(base, key, model, effort, intro, reply_rule, earlier, input, url.as_deref(), max_out, on_line) } else { ask_chat(base, key, model, effort, intro, reply_rule, earlier, input, url.as_deref(), max_out, on_line) }
}

/// The body of a Chat Completions lean turn.
pub fn chat_body(base: &str, model: &str, effort: &str, reply_rule: &str, earlier: &[(String, String)], input: &str, max_out: u32) -> Value {
    chat_body_full(base, model, effort, intro(), reply_rule, earlier, input, None, max_out)
}

#[allow(clippy::too_many_arguments)]
fn chat_body_full(base: &str, model: &str, effort: &str, intro: &str, reply_rule: &str, earlier: &[(String, String)], input: &str, image: Option<&str>, max_out: u32) -> Value {
    let mut messages = vec![json!({"role": "system", "content": format!("{intro}{reply_rule}")})];
    for (shown, said) in earlier {
        messages.push(json!({"role": "user", "content": shown}));
        messages.push(json!({"role": "assistant", "content": said}));
    }
    match image {
        Some(url) => messages.push(json!({"role": "user", "content": [{"type": "text", "text": input}, {"type": "text", "text": "Current screen:"}, {"type": "image_url", "image_url": {"url": url}}]})),
        None => messages.push(json!({"role": "user", "content": input})),
    }
    let mut body = json!({
        "model": model,
        "stream": true,
        "max_tokens": max_out,
        "messages": messages,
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

#[allow(clippy::too_many_arguments)]
fn ask_chat(base: &str, key: &str, model: &str, effort: &str, intro: &str, reply_rule: &str, earlier: &[(String, String)], input: &str, image: Option<&str>, max_out: u32, on_line: &mut dyn FnMut(&str)) -> Result<Reply> {
    let body = chat_body_full(base, model, effort, intro, reply_rule, earlier, input, image, max_out);
    let url = format!("{}/chat/completions", base.trim_end_matches('/'));
    hedged(&url, key, &body, |ev| {
        let d = &ev["choices"][0]["delta"]["content"];
        (d.as_str().map(str::to_string), ev["choices"][0]["finish_reason"].is_string())
    }, on_line)
}

type Pick = fn(&Value) -> (Option<String>, bool);

/// Wait for the first line of a reply this long before the same request is
/// sent a second time (OXIDIVE_LEAN_HEDGE_MS; 0 sends it once). Replayed
/// live turns: the first line comes after 0.85 s (median, p90 1.05 s), but
/// 4% of requests wait 3-10 s for it, and a second copy rarely does.
/// Live 0.12.10 hedged 3-9 turns a game at 2 s (each about 2.9 s to the first
/// line); 1.2 s is above the p90 of an ordinary first line.
const HEDGE_MS: u64 = 1200;

fn hedge_ms() -> u64 {
    std::env::var("OXIDIVE_LEAN_HEDGE_MS").ok().and_then(|v| v.parse().ok()).unwrap_or(HEDGE_MS)
}

/// `stream`, sent again when no line has come after `hedge_ms`: the copy
/// that gives a line first is the reply, and only its lines are handed over.
fn hedged(url: &str, key: &str, body: &Value, pick: Pick, on_line: &mut dyn FnMut(&str)) -> Result<Reply> {
    let hedge = hedge_ms();
    if hedge == 0 {
        return stream(url, key, body, pick, on_line);
    }
    enum Msg {
        Line(usize, String),
        Done(usize, Result<Reply>),
    }
    let (tx, rx) = std::sync::mpsc::channel::<Msg>();
    let spawn = |i: usize| {
        let (tx, url, key, body) = (tx.clone(), url.to_string(), key.to_string(), body.clone());
        std::thread::spawn(move || {
            let lines = tx.clone();
            let r = stream(&url, &key, &body, pick, &mut |l: &str| {
                let _ = lines.send(Msg::Line(i, l.to_string()));
            });
            let _ = tx.send(Msg::Done(i, r));
        });
    };
    let t = Instant::now();
    spawn(0);
    let (mut started, mut chosen, mut first, mut ended) = (1usize, None::<usize>, None::<Duration>, 0usize);
    loop {
        let wait = if started == 1 && chosen.is_none() { Duration::from_millis(hedge).saturating_sub(t.elapsed()) } else { Duration::from_secs(90) };
        match rx.recv_timeout(wait) {
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) if started == 1 && chosen.is_none() => {
                spawn(1);
                started = 2;
            }
            Err(_) => bail!("lean turn: no answer"),
            Ok(Msg::Line(i, l)) => {
                if chosen.is_none() {
                    chosen = Some(i);
                    first = Some(t.elapsed());
                }
                if chosen == Some(i) {
                    on_line(&l);
                }
            }
            Ok(Msg::Done(i, r)) => {
                ended += 1;
                // A copy that ended without a line is the answer only when no other copy can still give one.
                if chosen == Some(i) || (chosen.is_none() && ended >= started) {
                    let ms = |d: Duration| d.as_secs_f64() * 1000.0;
                    return r.map(|mut rep| {
                        rep.first_ms = first.map(ms).unwrap_or(rep.first_ms);
                        rep.total_ms = ms(t.elapsed());
                        rep.hedged = started > 1;
                        rep
                    });
                }
            }
        }
    }
}

/// POST `body`, read the server-sent events, and collect the text that
/// `pick` finds in each (it also says when the reply has ended).
fn stream(url: &str, key: &str, body: &Value, pick: Pick, on_line: &mut dyn FnMut(&str)) -> Result<Reply> {
    static AGENT: std::sync::OnceLock<ureq::Agent> = std::sync::OnceLock::new();
    let agent = AGENT.get_or_init(|| ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(60))).build().into());
    let t = Instant::now();
    let resp = agent
        .post(url)
        .header("authorization", &format!("Bearer {key}"))
        .send_json(body)
        .map_err(|e| anyhow!("lean turn: {}", e.to_string().replace(key, "<key>")))?;
    let (mut text, mut first, mut cur) = (String::new(), None, String::new());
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
            for c in p.chars() {
                if c == '\n' {
                    if !cur.trim().is_empty() {
                        on_line(&cur);
                    }
                    cur.clear();
                } else {
                    cur.push(c);
                }
            }
        }
        if end {
            break;
        }
    }
    if !cur.trim().is_empty() {
        on_line(&cur);
    }
    let ms = |d: Duration| d.as_secs_f64() * 1000.0;
    Ok(Reply { text, first_ms: first.map(ms).unwrap_or(0.0), total_ms: ms(t.elapsed()), hedged: false })
}

/// One streamed Responses request to `base` (https://api.openai.com/v1).
#[allow(clippy::too_many_arguments)]
fn ask_responses(base: &str, key: &str, model: &str, effort: &str, intro: &str, reply_rule: &str, earlier: &[(String, String)], input: &str, image: Option<&str>, max_out: u32, on_line: &mut dyn FnMut(&str)) -> Result<Reply> {
    let mut turns = Vec::new();
    for (shown, said) in earlier {
        turns.push(json!({"role": "user", "content": [{"type": "input_text", "text": shown}]}));
        turns.push(json!({"role": "assistant", "content": said}));
    }
    let mut now = vec![json!({"type": "input_text", "text": input})];
    if let Some(url) = image {
        now.push(json!({"type": "input_text", "text": "Current screen:"}));
        now.push(json!({"type": "input_image", "image_url": url}));
    }
    turns.push(json!({"role": "user", "content": now}));
    let mut body = json!({
        "model": model,
        "instructions": format!("{intro}{reply_rule}"),
        "input": turns,
        "store": false,
        "stream": true,
        "service_tier": "fast",
        "max_output_tokens": max_out,
    });
    if !effort.is_empty() {
        body["reasoning"] = json!({"effort": effort});
    }
    let url = format!("{}/responses", base.trim_end_matches('/'));
    hedged(&url, key, &body, |ev| match ev["type"].as_str().unwrap_or("") {
        "response.output_text.delta" => (ev["delta"].as_str().map(str::to_string), false),
        "response.completed" | "response.incomplete" => (None, true),
        _ => (None, false),
    }, on_line)
}

/// Empty cells of a grid text.
pub fn empty_cells(grid: &str) -> usize {
    grid.split_whitespace().filter(|c| *c == ".").count()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_start_gate_answer_is_no_key() {
        assert!(START_GATE.contains("single word no"));
        assert_eq!(key_line("no"), None);
        assert_eq!(key_line("No."), None);
    }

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
        let b = chat_body("https://api.deepseek.com", "deepseek-flash", "none", REPLY_BATCH, &[], "Task: x", 24);
        assert_eq!((b["thinking"]["type"].as_str(), b["max_tokens"].as_u64(), b.get("reasoning_effort").is_none()), (Some("disabled"), Some(24), true));
        let b = chat_body("https://api.deepseek.com", "deepseek-flash", "low", REPLY_ONE, &[], "Task: x", 1500);
        assert_eq!((b["reasoning_effort"].as_str(), b["max_tokens"].as_u64(), b.get("thinking").is_none()), (Some("low"), Some(8000), true));
        let b = chat_body("http://localhost:11434/v1", "m", "", REPLY_BATCH, &[], "Task: x", 24);
        assert!(b.get("thinking").is_none() && b.get("reasoning_effort").is_none());
    }

    /// The whole request, headers and body: a server that closes with some of
    /// it unread resets the connection, and the reply is lost.
    fn read_request(c: &std::net::TcpStream) {
        use std::io::{BufRead, Read};
        let mut r = std::io::BufReader::new(c);
        let mut len = 0;
        let mut line = String::new();
        while r.read_line(&mut line).unwrap_or(0) > 2 {
            if let Some((k, v)) = line.split_once(':')
                && k.eq_ignore_ascii_case("content-length")
            {
                len = v.trim().parse().unwrap_or(0);
            }
            line.clear();
        }
        let _ = r.read_exact(&mut vec![0u8; len]);
    }

    #[test]
    fn streamed_lines_are_handed_over_as_they_complete() {
        use std::io::Write;
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        std::thread::spawn(move || {
            let (mut c, _) = l.accept().unwrap();
            read_request(&c);
            let ev = |t: &str| format!("data: {}\n\n", json!({"choices": [{"delta": {"content": t}}]}));
            let body = [ev("le"), ev("ft\ndo"), ev("wn\n"), ev("up"), "data: [DONE]\n\n".to_string()].concat();
            let _ = write!(c, "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\ncontent-length: {}\r\n\r\n{body}", body.len());
        });
        let mut got = Vec::new();
        let r = ask_lines(&format!("http://127.0.0.1:{port}/v1"), "k", "m", "none", &reply_free(), &[("Grid:\n2 .".into(), "left".into())], "Task: x", 60, &mut |line| got.push(line.to_string())).unwrap();
        assert_eq!(got, vec!["left", "down", "up"]);
        assert_eq!(r.text, "left\ndown\nup");
    }

    #[test]
    fn a_reply_that_waits_is_asked_again_and_the_quicker_copy_wins() {
        use std::io::Write;
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for n in 0..2 {
                let (mut c, _) = l.accept().unwrap();
                std::thread::spawn(move || {
                    read_request(&c);
                    let ev = |t: &str| format!("data: {}\n\n", json!({"choices": [{"delta": {"content": t}}]}));
                    // The first copy stalls before its first word; the second answers at once.
                    if n == 0 {
                        std::thread::sleep(Duration::from_millis(6000));
                    }
                    let body = [ev(if n == 0 { "left\n" } else { "down\nup\n" }), "data: [DONE]\n\n".to_string()].concat();
                    let _ = write!(c, "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\ncontent-length: {}\r\n\r\n{body}", body.len());
                });
            }
        });
        // SAFETY of the test: only this test reads the variable.
        unsafe { std::env::set_var("OXIDIVE_LEAN_HEDGE_MS", "300") };
        let mut got = Vec::new();
        let r = ask_lines(&format!("http://127.0.0.1:{port}/v1"), "k", "m", "none", &reply_free(), &[], "Task: x", 60, &mut |line| got.push(line.to_string())).unwrap();
        unsafe { std::env::remove_var("OXIDIVE_LEAN_HEDGE_MS") };
        assert_eq!(got, vec!["down", "up"]);
        assert!(r.hedged && r.total_ms < 5000.0, "{} ms", r.total_ms);
    }

    #[test]
    fn free_turns_carry_the_earlier_turns_in_order() {
        let earlier = vec![("Grid:\na".to_string(), "left".to_string()), ("Grid:\nb".to_string(), "up\nup".to_string())];
        let b = chat_body("http://localhost:1/v1", "m", "none", &reply_free(), &earlier, &free_message("Reach 256", "c", true), 60);
        let roles: Vec<&str> = b["messages"].as_array().unwrap().iter().map(|m| m["role"].as_str().unwrap()).collect();
        assert_eq!(roles, ["system", "user", "assistant", "user", "assistant", "user"]);
        assert_eq!(b["messages"][4]["content"], "up\nup");
        assert_eq!(b["messages"][5]["content"], "Task: Reach 256\nGrid:\nc\nYour last keys changed nothing.");
    }

    #[test]
    fn a_screen_turn_sends_the_grid_then_the_picture() {
        let b = chat_body_full("http://localhost:1/v1", "m", "none", SCREEN_INTRO, &reply_free(), &[], "Task: x\nGrid:\n2 .", Some("data:image/jpeg;base64,AA"), 60);
        assert!(b["messages"][0]["content"].as_str().unwrap().starts_with(SCREEN_INTRO));
        let parts = b["messages"][1]["content"].as_array().unwrap();
        assert_eq!((parts[0]["text"].as_str(), parts[1]["text"].as_str(), parts[2]["image_url"]["url"].as_str()), (Some("Task: x\nGrid:\n2 ."), Some("Current screen:"), Some("data:image/jpeg;base64,AA")));
    }

    #[test]
    fn the_reply_rule_asks_for_the_set_number_of_keys() {
        assert!(reply_free_for(FREE_KEYS).contains(": 3 lines, or fewer only when the grid is nearly full."));
        assert!(reply_free_for(6).contains(": 6 lines, or fewer"));
        assert!((1..=FREE_MAX).contains(&free_keys()));
    }

    #[test]
    fn free_batch_lines_are_keys_or_nothing() {
        assert_eq!(key_line("left"), Some("left".into()));
        assert_eq!(key_line(" - Down."), Some("down".into()));
        assert_eq!(key_line("key up"), Some("up".into()));
        assert_eq!(key_line("I would go left"), None);
        assert_eq!(key_line("look"), None);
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
