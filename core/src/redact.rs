//! Secrets never leave the Mac in text: API keys, tokens, JWTs, private
//! keys and card numbers read from the screen, a document or the clipboard
//! are replaced with a placeholder before anything goes to a planner. The
//! screenshot itself is not changed here.

use serde_json::Value;

/// Prefixes of API keys and tokens, with the shortest key body after them.
const KEY_PREFIXES: [(&str, usize); 14] = [
    ("sk-ant-", 20), ("sk-proj-", 20), ("sk-", 20), ("AIza", 30), ("ghp_", 30), ("gho_", 30), ("ghs_", 30), ("github_pat_", 30),
    ("xoxb-", 20), ("xoxp-", 20), ("AKIA", 16), ("glpat-", 20), ("hf_", 30), ("npm_", 30),
];

fn token_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '=' | '+' | '/')
}

/// Replace every secret in `s`; returns the text and how many were hidden.
pub fn text(s: &str) -> (String, usize) {
    let mut hidden = 0;
    let mut out = pem(s, &mut hidden);
    out = words(&out, &mut hidden);
    out = cards(&out, &mut hidden);
    (out, hidden)
}

/// A whole PEM private key block.
fn pem(s: &str, hidden: &mut usize) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find("-----BEGIN") {
        let head = &rest[i..];
        let is_key = head.lines().next().is_some_and(|l| l.contains("PRIVATE KEY"));
        let end = head.find("-----END").and_then(|e| head[e..].find("-----\n").map(|k| e + k + 6).or_else(|| head[e + 8..].find("-----").map(|k| e + 8 + k + 5)));
        match (is_key, end) {
            (true, Some(e)) => {
                out.push_str(&rest[..i]);
                out.push_str("[private key hidden]");
                *hidden += 1;
                rest = &head[e.min(head.len())..];
            }
            _ => {
                out.push_str(&rest[..i + 10]);
                rest = &rest[i + 10..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// API keys by prefix, and JWTs (three base64url parts, the first two
/// starting with eyJ).
fn words(s: &str, hidden: &mut usize) -> String {
    let mut out = String::with_capacity(s.len());
    let mut word = String::new();
    let flush = |word: &mut String, out: &mut String, hidden: &mut usize| {
        if !word.is_empty() {
            if secret_word(word) {
                out.push_str("[secret hidden]");
                *hidden += 1;
            } else {
                out.push_str(word);
            }
            word.clear();
        }
    };
    for c in s.chars() {
        if token_char(c) {
            word.push(c);
        } else {
            flush(&mut word, &mut out, hidden);
            out.push(c);
        }
    }
    flush(&mut word, &mut out, hidden);
    out
}

fn secret_word(w: &str) -> bool {
    let w = w.trim_matches(|c: char| c == '.' || c == '=');
    if KEY_PREFIXES.iter().any(|(p, n)| w.starts_with(p) && w.len() >= p.len() + n && w[p.len()..].chars().all(token_char)) {
        return true;
    }
    let parts: Vec<&str> = w.split('.').collect();
    parts.len() == 3 && parts[0].starts_with("eyJ") && parts[1].starts_with("eyJ") && parts.iter().all(|p| p.len() >= 8)
}

/// Card numbers: 13 to 19 digits (spaces or dashes between groups) that
/// pass the Luhn check.
fn cards(s: &str, hidden: &mut usize) -> String {
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < chars.len() {
        let starts = chars[i].is_ascii_digit() && (i == 0 || !chars[i - 1].is_ascii_alphanumeric());
        if starts {
            let mut j = i;
            let mut digits = String::new();
            while j < chars.len() && (chars[j].is_ascii_digit() || ((chars[j] == ' ' || chars[j] == '-') && j + 1 < chars.len() && chars[j + 1].is_ascii_digit())) {
                if chars[j].is_ascii_digit() {
                    digits.push(chars[j]);
                }
                j += 1;
            }
            let ends = j == chars.len() || !chars[j].is_ascii_alphanumeric();
            if ends && (13..=19).contains(&digits.len()) && luhn(&digits) {
                out.push_str("[card number hidden]");
                *hidden += 1;
                i = j;
                continue;
            }
            out.extend(&chars[i..j.max(i + 1)]);
            i = j.max(i + 1);
            continue;
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

fn luhn(d: &str) -> bool {
    let sum: u32 = d.chars().rev().filter_map(|c| c.to_digit(10)).enumerate().map(|(i, n)| if i % 2 == 1 { let m = n * 2; if m > 9 { m - 9 } else { m } } else { n }).sum();
    sum % 10 == 0 && !d.chars().all(|c| c == d.chars().next().unwrap_or('0'))
}

/// Redact every string inside a JSON value; returns how many were hidden.
pub fn value(v: &mut Value) -> usize {
    match v {
        Value::String(s) => {
            let (t, n) = text(s);
            if n > 0 {
                *s = t;
            }
            n
        }
        Value::Array(a) => a.iter_mut().map(value).sum(),
        Value::Object(o) => o.iter_mut().filter(|(k, _)| k.as_str() != "data").map(|(_, v)| value(v)).sum(),
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_tokens_and_cards_are_hidden_and_ordinary_text_is_not() {
        let jwt = format!("eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.{}", "abcdefghijklmnop");
        let s = format!("key AIza{} and sk-proj-{} jwt {} card 4111 1111 1111 1111 order 1234567890123", "x".repeat(35), "y".repeat(30), jwt);
        let (t, n) = text(&s);
        assert_eq!(n, 4, "{t}");
        assert!(!t.contains("AIza") && !t.contains("sk-proj") && !t.contains("eyJ") && !t.contains("4111"), "{t}");
        assert!(t.contains("order 1234567890123"), "a number that fails Luhn stays: {t}");
        let (t, n) = text("The result is 69104. Wi-Fi is on. Version 0.11.3, build 2026-12-18.");
        assert_eq!(n, 0, "{t}");
    }

    #[test]
    fn a_private_key_block_is_hidden_whole() {
        let s = "before\n-----BEGIN RSA PRIVATE KEY-----\nMIIabc\ndef\n-----END RSA PRIVATE KEY-----\nafter";
        let (t, n) = text(s);
        assert_eq!(n, 1);
        assert!(t.starts_with("before\n[private key hidden]") && t.ends_with("after"), "{t}");
        let (t, n) = text("-----BEGIN CERTIFICATE-----\nabc\n-----END CERTIFICATE-----");
        assert_eq!(n, 0, "{t}");
    }

    #[test]
    fn json_strings_are_redacted_but_image_data_is_left() {
        let mut v = serde_json::json!({"text": format!("ghp_{}", "a".repeat(36)), "parts": [{"data": "eyJ...."}], "n": 5});
        assert_eq!(value(&mut v), 1);
        assert_eq!(v["text"], "[secret hidden]");
    }
}
