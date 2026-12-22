//! The voice lane: push-to-talk speech to task text with Gemini's live
//! transcription model, on its own connection so a slow or failed voice
//! session never blocks a running task.
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use anyhow::Result;
use serde_json::{Value, json};

use crate::live::Live;
use crate::protocol::Event;

pub const MODEL: &str = "gemini-3.5-transcribe-live";

pub enum VoiceMsg {
    /// The talk key went down. Carries the key for the first connection, or
    /// the on-device helper's command line (the voice then never leaves the Mac).
    Start { key: Option<String>, local: Option<String>, hint: String, language: String },
    /// Base64 PCM16 mono at 16 kHz.
    Audio(String),
    /// The talk key came up.
    End,
}

pub fn setup(smart: bool, language: &str) -> Value {
    let mut transcription = json!({});
    if smart {
        transcription["mode"] = json!("SMART");
    }
    // The language the user speaks, as a hint (with English, for commands
    // and names said in English). Without it the language is guessed, and a
    // headset microphone's narrower sound made Vietnamese come out as
    // English words ("One swan, nine swans").
    if !language.is_empty() {
        let mut codes = vec![language.to_string()];
        if !language.starts_with("en") {
            codes.push("en-US".into());
        }
        transcription["languageCodes"] = json!(codes);
    }
    json!({"setup": {
        "model": format!("models/{MODEL}"),
        "generationConfig": {"responseModalities": ["TEXT"]},
        "realtimeInputConfig": {"automaticActivityDetection": {"disabled": !vad()}},
        "inputAudioTranscription": transcription,
    }})
}

/// OXIDIVE_STT_VAD=1: the server finds speech itself (to try words as
/// they are heard, before the talk key comes up).
fn vad() -> bool {
    std::env::var("OXIDIVE_STT_VAD").is_ok_and(|v| v == "1")
}

/// Text of an input transcription message, if this is one.
pub fn heard(v: &Value) -> Option<String> {
    v["serverContent"]["inputTranscription"]["text"].as_str().map(str::to_string)
}

/// Serve push-to-talk turns until the channel closes. Each turn emits
/// `Heard` events as words arrive and a final one when the turn ends.
pub fn run(url: &str, rx: Receiver<VoiceMsg>, emit: &dyn Fn(Event)) {
    let mut live: Option<Live> = None;
    let mut live_lang = String::new();
    // The connection has carried a turn.
    let mut spent = false;
    // On-device mode: the helper and the audio of the current turn.
    let mut local_cmd: Option<String> = None;
    let mut local: Option<crate::pointer::Pointer> = None;
    let (mut hint, mut language) = (String::new(), String::new());
    let mut pcm: Vec<u8> = Vec::new();
    let mut key: Option<String> = None;
    let mut text = String::new();
    let mut talking = false;
    let mut ending: Option<Instant> = None;
    let mut last_words = Instant::now();
    loop {
        let msg = match rx.recv_timeout(Duration::from_millis(15)) {
            Ok(m) => Some(m),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => return,
        };
        match msg {
            Some(VoiceMsg::Start { key: k, local: l, hint: h, language: lang }) => {
                hint = h;
                language = lang;
                if k.is_some() {
                    key = k;
                }
                text.clear();
                ending = None;
                pcm.clear();
                // Another model picked: the helper for the old one goes.
                let new_cmd = l.filter(|c| !c.trim().is_empty());
                if new_cmd != local_cmd {
                    local = None;
                }
                local_cmd = new_cmd;
                if let Some(cmd) = local_cmd.as_deref() {
                    if local.is_none() {
                        local = crate::pointer::Pointer::start(cmd).map_err(|e| emit(Event::Error { text: format!("on-device voice: {e:#}") })).ok();
                    }
                    talking = local.is_some();
                    continue;
                }
                if live_lang != language {
                    live = None;
                }
                if live.is_none() {
                    live_lang = language.clone();
                    live = connect(url, key.as_deref(), &language).map_err(|e| emit(Event::Error { text: format!("voice: {e:#}") })).ok();
                }
                if let Some(l) = live.as_mut() {
                    if !vad() && l.send_raw(&json!({"realtimeInput": {"activityStart": {}}})).is_err() {
                        live = None;
                    } else {
                        talking = true;
                    }
                }
            }
            Some(VoiceMsg::Audio(data)) if talking && local_cmd.is_some() => {
                use base64::Engine as _;
                if let Ok(b) = base64::engine::general_purpose::STANDARD.decode(data) {
                    pcm.extend_from_slice(&b);
                }
            }
            Some(VoiceMsg::Audio(data)) if talking => {
                if let Some(l) = live.as_mut() {
                    let _ = l.send_raw(&json!({"realtimeInput": {"audio": {"data": data, "mimeType": "audio/pcm;rate=16000"}}}));
                }
            }
            Some(VoiceMsg::Audio(_)) => {}
            Some(VoiceMsg::End) if local_cmd.is_some() => {
                talking = false;
                let path = std::env::temp_dir().join(format!("oxidive-voice-{}.raw", std::process::id()));
                let heard = std::fs::write(&path, &pcm)
                    .ok()
                    .and_then(|_| local.as_mut())
                    .and_then(|h| h.ask(&json!({"audio": path.to_string_lossy(), "prompt": hint, "language": Some(language.as_str()).filter(|l| !l.is_empty())})).ok())
                    .and_then(|v| v["text"].as_str().map(str::to_string))
                    .unwrap_or_default();
                let _ = std::fs::remove_file(&path);
                pcm.clear();
                emit(Event::Heard { text: heard.trim().to_string(), done: true, command: None, task: false });
            }
            Some(VoiceMsg::End) => {
                if let Some(l) = live.as_mut() {
                    let _ = l.send_raw(&json!({"realtimeInput": if vad() { json!({"audioStreamEnd": true}) } else { json!({"activityEnd": {}}) }}));
                }
                talking = false;
                ending = Some(Instant::now());
            }
            None => {}
        }
        // Read what has arrived without holding up the audio.
        if let Some(l) = live.as_mut() {
            if let Ok(Some(v)) = l.read_raw() {
                if v.get("__closed").is_some() {
                    live = None;
                } else {
                    if let Some(t) = heard(&v) {
                        last_words = Instant::now();
                        text.push_str(&t);
                        emit(Event::Heard { text: text.trim().to_string(), done: false, command: None, task: false });
                    }
                    if v["serverContent"]["turnComplete"].as_bool() == Some(true) && ending.is_some() {
                        emit(Event::Heard { text: text.trim().to_string(), done: true, command: None, task: false });
                        ending = None;
                        spent = true;
                    }
                }
            }
        }
        // After release, the turn is over once words stop arriving for a
        // moment; a turn whose end never comes still finishes.
        let quiet = !text.trim().is_empty() && last_words.elapsed() > Duration::from_millis(350);
        if ending.is_some_and(|t| (quiet && last_words > t) || t.elapsed() > Duration::from_millis(2500)) {
            emit(Event::Heard { text: text.trim().to_string(), done: true, command: None, task: false });
            ending = None;
            spent = true;
        }
        // The server writes a turn with the earlier turns of its connection
        // in mind and repeated them in it ("Scroll down. Go to the top."), so
        // an old command could run again. Each turn gets a connection of its
        // own, opened now so that the next turn does not wait for it.
        if std::mem::take(&mut spent) {
            live = connect(url, key.as_deref(), &live_lang).ok();
        }
    }
}

/// The words in a recording of one turn (base64 PCM16 at 16 kHz), on a
/// connection of its own. Empty when none were heard.
pub fn transcribe(url: &str, key: Option<&str>, language: &str, audio: &[String]) -> Result<String> {
    let mut l = connect(url, key, language)?;
    l.send_raw(&json!({"realtimeInput": {"activityStart": {}}}))?;
    for data in audio {
        l.send_raw(&json!({"realtimeInput": {"audio": {"data": data, "mimeType": "audio/pcm;rate=16000"}}}))?;
    }
    l.send_raw(&json!({"realtimeInput": {"activityEnd": {}}}))?;
    let (end, mut last, mut text) = (Instant::now(), Instant::now(), String::new());
    while end.elapsed() < Duration::from_millis(1300) && (text.trim().is_empty() || last.elapsed() < Duration::from_millis(350)) {
        let Some(v) = l.read_raw()? else { continue };
        if let Some(t) = heard(&v) {
            text.push_str(&t);
            last = Instant::now();
        }
        if v.get("__closed").is_some() || v["serverContent"]["turnComplete"].as_bool() == Some(true) {
            break;
        }
    }
    l.close();
    Ok(text.trim().to_string())
}

fn connect(url: &str, key: Option<&str>, language: &str) -> Result<Live> {
    match Live::connect(url, key, &setup(true, language)) {
        Ok(l) => Ok(l),
        // An older server may not know the SMART mode or the language list.
        Err(_) => Live::connect(url, key, &setup(false, language)).or_else(|_| Live::connect(url, key, &setup(false, ""))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn setup_disables_automatic_turns_and_asks_for_transcripts() {
        let s = setup(true, "");
        assert_eq!(s["setup"]["model"], "models/gemini-3.5-transcribe-live");
        assert_eq!(s["setup"]["realtimeInputConfig"]["automaticActivityDetection"]["disabled"], true);
        assert_eq!(s["setup"]["inputAudioTranscription"]["mode"], "SMART");
        assert!(setup(false, "")["setup"]["inputAudioTranscription"].get("mode").is_none());
        assert_eq!(setup(true, "vi-VN")["setup"]["inputAudioTranscription"]["languageCodes"], json!(["vi-VN", "en-US"]));
        assert!(setup(true, "")["setup"]["inputAudioTranscription"].get("languageCodes").is_none());
        assert_eq!(heard(&json!({"serverContent": {"inputTranscription": {"text": "open notes"}}})), Some("open notes".into()));
    }
}
