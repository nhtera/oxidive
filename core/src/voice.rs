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
    /// Taken back: nobody wants its words.
    Drop,
    /// The Mac woke up or its network changed: what waits may be dead.
    Renew,
}

pub fn setup(smart: bool, language: &str) -> Value {
    // The language the user speaks, as a hint (with English, for commands
    // and names said in English). Without it the language is guessed, and a
    // headset microphone's narrower sound made Vietnamese come out as
    // English words ("One swan, nine swans").
    let mut transcription = crate::live::hint(language);
    if smart {
        transcription["mode"] = json!("SMART");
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

/// A connection opened ahead for the next turn is only good for this long.
/// Later it may have died without a word (sleep, a VPN that came or went, a
/// router that forgot it), and what is said into it is lost.
const FRESH: Duration = Duration::from_secs(30);
/// Nothing loud enough for a voice was sent: how long to wait for words all the same.
const SHORT: Duration = Duration::from_millis(2500);
/// The end of the sentence is not answered: all of it is sent once more on a
/// new connection, sooner when the one used had been waiting for a while, and
/// given up after `LONG`.
const AGAIN_WAITED: Duration = Duration::from_secs(3);
const AGAIN: Duration = Duration::from_secs(5);
const LONG: Duration = Duration::from_secs(10);
/// Words that came before the end of the sentence, and nothing for this long
/// after it: that was all, when no voice was sent since `LAG` before they came.
const QUIET: Duration = Duration::from_millis(1500);
/// Words follow the voice by this much at least.
const LAG: Duration = Duration::from_millis(300);
/// How long one look for an answer may hold up the sound.
const LOOK: Duration = Duration::from_millis(5);

pub const SLOW: &str = "The speech service did not answer in time. Say it again.";
pub const UNREACHED: &str = "This Mac cannot reach the speech service. Check its internet connection, then say it again.";
pub const REFUSED: &str = "The speech service did not take the sound. Try again in a moment.";

/// What to tell the user when the service cannot be used.
fn why(error: &str) -> String {
    if let Some(t) = crate::live::needs_the_user(error) {
        return t;
    }
    let t = error.to_lowercase();
    if error.contains(crate::live::NO_CONNECTION) || t.contains("timed out") || t.contains("temporarily unavailable") { UNREACHED.into() } else { REFUSED.into() }
}

/// One sentence, kept until its words are there, so that it can be sent again.
#[derive(Default)]
struct Turn {
    audio: Vec<String>,
    /// 50 ms pieces with a voice in them.
    loud: usize,
    /// When the last of them was sent.
    last_voice: Option<Instant>,
    ended: Option<Instant>,
    text: String,
    last_words: Option<Instant>,
    /// When all of it was sent again, if it was.
    again: Option<Instant>,
    why: Option<String>,
}

impl Turn {
    fn add(&mut self, data: String) {
        use base64::Engine as _;
        let pcm = base64::engine::general_purpose::STANDARD.decode(&data).unwrap_or_default();
        for w in pcm.chunks(1600) {
            let sum: f64 = w.chunks_exact(2).map(|b| (f64::from(i16::from_le_bytes([b[0], b[1]])) / 32768.0).powi(2)).sum();
            // About -48 dB.
            if (sum / (w.len() / 2).max(1) as f64).sqrt() > 0.004 {
                self.loud += 1;
                self.last_voice = Some(Instant::now());
            }
        }
        self.audio.push(data);
    }

    /// The words so far were written after all of the voice was sent. Words
    /// that more was said after are a part, and wait for the rest.
    fn whole(&self) -> bool {
        self.last_words.is_some_and(|w| w.elapsed() > QUIET && self.last_voice.is_none_or(|v| w.saturating_duration_since(v) >= LAG))
    }

    /// At least 0.3 s of it.
    fn voice(&self) -> bool {
        self.loud >= 6
    }
}

/// The connection to the service.
struct Line {
    live: Live,
    language: String,
    /// Opened ahead, for a turn that was still to come.
    waited: bool,
    opened: crate::live::Opened,
}

impl Line {
    fn open(url: &str, key: Option<&str>, language: &str) -> Result<Self> {
        let live = connect(url, key, language)?;
        live.patience(LOOK);
        Ok(Self { live, language: language.into(), waited: false, opened: crate::live::Opened::now() })
    }

    fn fresh(&self) -> bool {
        self.opened.within(FRESH)
    }

    fn begin(&mut self) -> Result<()> {
        if vad() { Ok(()) } else { self.live.send_raw(&json!({"realtimeInput": {"activityStart": {}}})) }
    }

    fn sound(&mut self, data: &str) -> Result<()> {
        self.live.send_raw(&json!({"realtimeInput": {"audio": {"data": data, "mimeType": "audio/pcm;rate=16000"}}}))
    }

    fn end(&mut self) -> Result<()> {
        self.live.send_raw(&json!({"realtimeInput": if vad() { json!({"audioStreamEnd": true}) } else { json!({"activityEnd": {}}) }}))
    }

    /// All of a turn so far, on this connection.
    fn repeat(&mut self, t: &Turn) -> Result<()> {
        self.begin()?;
        for d in &t.audio {
            self.sound(d)?;
        }
        if t.ended.is_some() { self.end() } else { Ok(()) }
    }
}

/// Opens a connection and sends what there is of the turn. Words that came
/// over the old one are forgotten: they may be a part only.
fn reopen(url: &str, key: Option<&str>, language: &str, t: &mut Turn) -> Option<Line> {
    t.text.clear();
    t.last_words = None;
    match Line::open(url, key, language).and_then(|mut l| l.repeat(t).map(|()| l)) {
        Ok(l) => {
            t.why = None;
            Some(l)
        }
        Err(e) => {
            let e = format!("{e:#}");
            // To the core's own log: the user is told at the end of the turn.
            eprintln!("voice: {e}");
            t.why = Some(why(&e));
            None
        }
    }
}

/// Serve push-to-talk turns until the channel closes. Each turn emits
/// `Heard` events as words arrive and a final one when the turn ends, with
/// the reason when the service was to blame for there being none.
pub fn run(url: &str, rx: Receiver<VoiceMsg>, emit: &dyn Fn(Event)) {
    let mut line: Option<Line> = None;
    let mut turn: Option<Turn> = None;
    // On-device mode: the helper and the audio of the current turn.
    let mut local_cmd: Option<String> = None;
    let mut local: Option<crate::pointer::Pointer> = None;
    let (mut hint, mut language) = (String::new(), String::new());
    let mut pcm: Vec<u8> = Vec::new();
    let mut key: Option<String> = None;
    let mut talking = false;
    let say = |text: &str, done: bool, why: Option<String>| emit(Event::Heard { text: text.trim().to_string(), done, command: None, task: false, why });
    loop {
        let mut next = match rx.recv_timeout(Duration::from_millis(if turn.is_some() { 5 } else { 100 })) {
            Ok(m) => Some(m),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => return,
        };
        // Everything that waits goes on at once: looking for an answer after
        // each piece of sound took longer than the piece did.
        while let Some(msg) = next {
            match msg {
                VoiceMsg::Start { key: k, local: l, hint: h, language: lang } => {
                    hint = h;
                    language = lang;
                    if k.is_some() {
                        key = k;
                    }
                    pcm.clear();
                    // Spoken over a sentence whose words are still to come: they
                    // would be taken for this one's.
                    if turn.take().is_some() {
                        line = None;
                    }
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
                    } else {
                        let mut t = Turn::default();
                        line = line.filter(|l| l.fresh() && l.language == language);
                        if line.as_mut().is_none_or(|l| l.begin().is_err()) {
                            line = reopen(url, key.as_deref(), &language, &mut t);
                        }
                        turn = Some(t);
                    }
                }
                VoiceMsg::Audio(data) if local_cmd.is_some() => {
                    use base64::Engine as _;
                    if talking && let Ok(b) = base64::engine::general_purpose::STANDARD.decode(data) {
                        pcm.extend_from_slice(&b);
                    }
                }
                VoiceMsg::Audio(data) => {
                    if let Some(t) = turn.as_mut().filter(|t| t.ended.is_none()) {
                        if line.as_mut().is_some_and(|l| l.sound(&data).is_err()) {
                            line = None;
                        }
                        t.add(data);
                    }
                }
                VoiceMsg::End if local_cmd.is_some() => {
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
                    say(&heard, true, None);
                }
                VoiceMsg::End => match turn.as_mut() {
                    Some(t) if t.ended.is_none() => {
                        t.ended = Some(Instant::now());
                        if line.as_mut().is_some_and(|l| l.end().is_err()) {
                            line = None;
                        }
                    }
                    Some(_) => {}
                    None => say("", true, None),
                },
                // A turn that is under way is sent again when it needs to be.
                VoiceMsg::Renew => line = line.filter(|_| turn.is_some()),
                VoiceMsg::Drop => {
                    // Its words would come into the next turn.
                    (turn, talking) = (None, false);
                    line = None;
                    pcm.clear();
                    say("", true, None);
                }
            }
            next = rx.try_recv().ok();
        }
        // What has arrived.
        let mut over = false;
        if let Some(l) = line.as_mut() {
            match l.live.read_raw() {
                Ok(None) => {}
                Ok(Some(v)) if v.get("__closed").is_none() => {
                    if let Some(t) = turn.as_mut() {
                        if let Some(w) = heard(&v) {
                            t.last_words = Some(Instant::now());
                            t.text.push_str(&w);
                            say(&t.text, false, None);
                        }
                        over = v["serverContent"]["turnComplete"].as_bool() == Some(true) && t.ended.is_some();
                    }
                }
                gone => {
                    // Lost for the second time: that was it. A used-up
                    // spending cap closes it with its reason.
                    if let Some(t) = turn.as_mut().filter(|t| t.again.is_some()) {
                        t.why = Some(gone.ok().flatten().and_then(|v| v["reason"].as_str().and_then(crate::live::needs_the_user)).unwrap_or_else(|| REFUSED.into()));
                    }
                    line = None;
                }
            }
        }
        let Some(t) = turn.as_mut() else {
            line = line.filter(Line::fresh);
            continue;
        };
        if !over {
            let ended = t.ended.map(|e| e.elapsed());
            let mut again = false;
            if line.is_none() {
                // It went away in the middle, or never opened: then what was
                // said meanwhile is tried once more at the end.
                again = t.again.is_none() && (t.why.is_none() || ended.is_some());
                over = !again && ended.is_some();
            } else if let (Some(l), Some(ended), Some(end)) = (line.as_ref(), ended, t.ended) {
                let none = t.text.trim().is_empty();
                // Some turns are not said to be over: words that came after
                // the end and then no more are all of them.
                if !none && t.last_words.is_some_and(|w| w > end && w.elapsed() > Duration::from_millis(350)) {
                    over = true;
                } else if !none && ended > QUIET && t.whole() {
                    over = true;
                } else if ended > LONG {
                    t.why = Some(SLOW.into());
                    over = true;
                } else if none && !t.voice() && !(l.waited && t.again.is_none()) {
                    over = t.again.map_or(ended, |a| a.elapsed()) > SHORT;
                } else {
                    again = t.again.is_none() && ended > if l.waited { AGAIN_WAITED } else { AGAIN };
                }
            }
            if again {
                t.again = Some(Instant::now());
                line = reopen(url, key.as_deref(), &language, t);
            }
        }
        if !over {
            continue;
        }
        let t = turn.take().unwrap_or_default();
        let ok = t.why.is_none();
        // What came before a failure is a part ("delete the file", with more
        // to follow) and must never be taken for the whole.
        say(if ok { &t.text } else { "" }, true, t.why);
        // The server writes a turn with the earlier turns of its connection
        // in mind and repeated them in it ("Scroll down. Go to the top."), so
        // an old command could run again. Each turn gets a connection of its
        // own, opened now so that the next turn does not wait for it.
        line = if ok { Line::open(url, key.as_deref(), &language).ok().map(|l| Line { waited: true, ..l }) } else { None };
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
    // Only a server that answered and said no is asked in another way.
    let odd = |e: &anyhow::Error| {
        let t = format!("{e:#}");
        !matches!(why(&t).as_str(), UNREACHED) && crate::live::needs_the_user(&t).is_none()
    };
    match Live::connect(url, key, &setup(true, language)) {
        Ok(l) => Ok(l),
        // An older server may not know the SMART mode or the language list.
        Err(e) if odd(&e) => Live::connect(url, key, &setup(false, language)).or_else(|_| Live::connect(url, key, &setup(false, ""))),
        Err(e) => Err(e),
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

    // MARK: whole turns, with a stand-in for the service

    use std::sync::mpsc::{Sender, channel};
    use std::sync::{Arc, Mutex};
    use tungstenite::Message;

    /// What connection number `n` (from 1) does.
    #[derive(Clone, Copy, PartialEq)]
    enum Does {
        Answers,
        /// Nothing comes back, and nobody says so.
        Dead,
        /// Goes away after so many pieces of sound, with some words sent.
        Leaves(usize),
        /// Closes with a reason a moment after it was opened.
        Closes,
        Refuses,
        /// Answers after so many ms.
        Late(u64),
        /// Heard nothing, and says that it is done.
        Empty,
        /// Sends words with the so manieth piece of sound, then nothing more.
        Early(usize),
    }

    struct Service {
        url: String,
        /// The sound of each turn that was ended: (connection, bytes, when).
        got: Arc<Mutex<Vec<(usize, usize, Instant)>>>,
    }

    fn service(does: &[Does]) -> Service {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("ws://{}/", l.local_addr().unwrap());
        let (got, does) = (Arc::new(Mutex::new(Vec::new())), does.to_vec());
        let all = got.clone();
        std::thread::spawn(move || {
            for (n, s) in l.incoming().enumerate() {
                let (does, all) = (*does.get(n).unwrap_or(does.last().unwrap()), all.clone());
                std::thread::spawn(move || {
                    let mut ws = tungstenite::accept(s.unwrap()).unwrap();
                    let (mut bytes, mut pieces) = (0, 0);
                    while let Ok(m) = ws.read() {
                        let Message::Text(t) = m else { continue };
                        let v: Value = serde_json::from_str(&t).unwrap();
                        let mut say = |v: Value| ws.send(Message::Text(v.to_string().into())).unwrap();
                        if v.get("setup").is_some() {
                            if does == Does::Refuses {
                                let _ = ws.close(Some(tungstenite::protocol::CloseFrame { code: 1008.into(), reason: "spending cap reached".into() }));
                                let _ = ws.flush();
                                std::thread::sleep(Duration::from_millis(100));
                                return;
                            }
                            say(json!({"setupComplete": {}}));
                            if does == Does::Closes {
                                std::thread::sleep(Duration::from_millis(300));
                                let _ = ws.close(Some(tungstenite::protocol::CloseFrame { code: 1008.into(), reason: "inactive".into() }));
                                let _ = ws.flush();
                                return;
                            }
                        }
                        if does == Does::Dead {
                            continue;
                        }
                        if let Some(d) = v["realtimeInput"]["audio"]["data"].as_str() {
                            use base64::Engine as _;
                            bytes += base64::engine::general_purpose::STANDARD.decode(d).unwrap().len();
                            pieces += 1;
                            if does == Does::Early(pieces) {
                                say(json!({"serverContent": {"inputTranscription": {"text": "delete the file"}}}));
                            }
                            if let Does::Leaves(n) = does {
                                if pieces == 2 {
                                    say(json!({"serverContent": {"inputTranscription": {"text": "delete the file"}}}));
                                }
                                if pieces == n {
                                    return;
                                }
                            }
                        }
                        if v["realtimeInput"].get("activityEnd").is_some() {
                            all.lock().unwrap().push((n + 1, bytes, Instant::now()));
                            if matches!(does, Does::Early(_)) {
                                continue;
                            }
                            if let Does::Late(ms) = does {
                                std::thread::sleep(Duration::from_millis(ms));
                            }
                            if does != Does::Empty {
                                say(json!({"serverContent": {"inputTranscription": {"text": "open notes"}}}));
                            }
                            say(json!({"serverContent": {"turnComplete": true}}));
                        }
                    }
                });
            }
        });
        Service { url, got }
    }

    struct Lane {
        tx: Sender<VoiceMsg>,
        rx: Receiver<Event>,
    }

    fn lane(s: &Service) -> Lane {
        let (tx, voice) = channel();
        let (out, rx) = channel();
        let url = s.url.clone();
        std::thread::spawn(move || run(&url, voice, &move |e| drop(out.send(e))));
        Lane { tx, rx }
    }

    impl Lane {
        fn start(&self) {
            self.tx.send(VoiceMsg::Start { key: Some("k".into()), local: None, hint: String::new(), language: "vi-VN".into() }).unwrap();
        }
        /// So many 50 ms pieces, as fast as they are spoken. Returns when the last one was in.
        fn speak(&self, pieces: usize, loud: i16) -> Instant {
            self.say(pieces, loud);
            self.tx.send(VoiceMsg::End).unwrap();
            Instant::now()
        }
        fn say(&self, pieces: usize, loud: i16) {
            use base64::Engine as _;
            let pcm: Vec<u8> = (0..800).flat_map(|i| (if i % 40 < 20 { loud } else { -loud }).to_le_bytes()).collect();
            let data = base64::engine::general_purpose::STANDARD.encode(pcm);
            let began = Instant::now();
            for i in 0..pieces {
                std::thread::sleep((Duration::from_millis(50) * (i as u32 + 1)).saturating_sub(began.elapsed()));
                self.tx.send(VoiceMsg::Audio(data.clone())).unwrap();
            }
        }
        /// The last words of the turn and the reason when there are none.
        fn ends(&self) -> (String, Option<String>) {
            loop {
                if let Event::Heard { text, done: true, why, .. } = self.rx.recv_timeout(Duration::from_secs(20)).expect("the turn never ended") {
                    return (text, why);
                }
            }
        }
    }

    #[test]
    fn sound_in_small_pieces_goes_on_as_fast_as_it_comes() {
        let s = service(&[Does::Answers]);
        let l = lane(&s);
        l.start();
        let end = l.speak(120, 3000);
        assert_eq!(l.ends(), ("open notes".into(), None));
        let (_, bytes, at) = s.got.lock().unwrap()[0];
        assert_eq!(bytes, 120 * 1600);
        assert!(at.saturating_duration_since(end) < Duration::from_millis(300), "the end arrived {:?} late", at - end);
    }

    #[test]
    fn a_waiting_connection_that_died_costs_no_words() {
        // The second one is opened ahead, for the second turn.
        let s = service(&[Does::Answers, Does::Dead, Does::Answers]);
        let l = lane(&s);
        for _ in 0..2 {
            l.start();
            l.speak(20, 3000);
            assert_eq!(l.ends(), ("open notes".into(), None));
        }
        assert_eq!(s.got.lock().unwrap().iter().map(|g| (g.0, g.1)).collect::<Vec<_>>(), [(1, 32000), (3, 32000)], "all of it, once more");
    }

    #[test]
    fn after_a_change_of_network_nothing_waits_for_the_old_one() {
        let s = service(&[Does::Answers, Does::Dead, Does::Answers]);
        let l = lane(&s);
        l.start();
        l.speak(10, 3000);
        assert_eq!(l.ends(), ("open notes".into(), None));
        std::thread::sleep(Duration::from_millis(300));
        l.tx.send(VoiceMsg::Renew).unwrap();
        l.start();
        let end = l.speak(10, 3000);
        assert_eq!(l.ends(), ("open notes".into(), None));
        assert!(end.elapsed() < Duration::from_secs(1), "it waited for the dead one: {:?}", end.elapsed());
    }

    #[test]
    fn a_connection_from_before_sleep_is_too_old() {
        let slept = crate::live::Opened::before_sleep(Duration::from_secs(60));
        assert!(!slept.within(FRESH));
        assert!(crate::live::Opened::now().within(FRESH));
    }

    #[test]
    fn a_waiting_connection_that_died_costs_no_quiet_words_either() {
        let s = service(&[Does::Answers, Does::Dead, Does::Answers]);
        let l = lane(&s);
        for _ in 0..2 {
            l.start();
            l.speak(10, 40);
            assert_eq!(l.ends(), ("open notes".into(), None));
        }
    }

    #[test]
    fn a_waiting_connection_that_closed_costs_no_words() {
        for closes_first in [true, false] {
            let s = service(&[Does::Answers, Does::Closes, Does::Answers]);
            let l = lane(&s);
            for n in 0..2 {
                l.start();
                l.speak(20, 3000);
                assert_eq!(l.ends(), ("open notes".into(), None));
                if n == 0 && closes_first {
                    std::thread::sleep(Duration::from_millis(600));
                }
            }
            let got = s.got.lock().unwrap();
            assert_eq!(got.len(), 2);
            assert_eq!(got[1].1, 32000, "all of it");
        }
    }

    #[test]
    fn a_connection_lost_in_mid_sentence_costs_no_words() {
        for does in [&[Does::Leaves(8), Does::Answers][..], &[Does::Answers, Does::Leaves(4), Does::Answers][..]] {
            let s = service(does);
            let l = lane(&s);
            for _ in 1..does.len() {
                l.start();
                l.speak(24, 3000);
                assert_eq!(l.ends(), ("open notes".into(), None));
            }
            assert_eq!(s.got.lock().unwrap().last().unwrap().1, 24 * 1600);
            assert_eq!(s.got.lock().unwrap().len(), does.len() - 1);
        }
    }

    #[test]
    fn all_words_before_the_end_and_no_word_that_it_is_over() {
        let s = service(&[Does::Early(35)]);
        let l = lane(&s);
        l.start();
        // The voice stops 0.75 s before the words come.
        l.say(20, 3000);
        let end = l.speak(20, 0);
        assert_eq!(l.ends(), ("delete the file".into(), None));
        eprintln!("answered {:?} after the end", end.elapsed());
        assert!(end.elapsed() < Duration::from_secs(2), "it took {:?}", end.elapsed());
        assert_eq!(s.got.lock().unwrap().len(), 1, "it was sent again");
    }

    #[test]
    fn words_that_more_was_said_after_are_not_all_of_them() {
        // Said to the end; right up to the words; with a breath in between.
        for (voice, quiet) in [(40, 0), (12, 20)] {
            let s = service(&[Does::Early(15), Does::Answers]);
            let l = lane(&s);
            l.start();
            l.say(voice, 3000);
            let end = l.speak(quiet, 0);
            assert_eq!(l.ends(), ("open notes".into(), None), "a part of it was taken for the whole");
            assert!(end.elapsed() > Duration::from_secs(3));
        }
    }

    /// Quiet speakers, and sentences that end more quietly than they began:
    /// what is under the mark for a voice may still be one.
    #[test]
    fn a_part_of_a_quiet_sentence_is_not_all_of_it() {
        // Below -48 dB all along; loud first, then below it.
        for (first, then) in [(100, 100), (3000, 100)] {
            let s = service(&[Does::Early(25), Does::Answers]);
            let l = lane(&s);
            l.start();
            l.say(10, first);
            l.speak(30, then);
            assert_eq!(l.ends(), ("open notes".into(), None), "a part was taken for the whole ({first}, {then})");
        }
    }

    #[test]
    fn a_part_is_never_taken_for_the_whole() {
        let s = service(&[Does::Leaves(8)]);
        let l = lane(&s);
        l.start();
        l.speak(10, 3000);
        assert_eq!(l.ends(), (String::new(), Some(REFUSED.into())), "a part of it was heard twice");
    }

    #[test]
    fn an_answer_3_s_late_counts_and_comes_once() {
        let s = service(&[Does::Late(3000)]);
        let l = lane(&s);
        for _ in 0..2 {
            l.start();
            l.speak(10, 3000);
            assert_eq!(l.ends(), ("open notes".into(), None));
        }
        assert!(l.rx.recv_timeout(Duration::from_secs(4)).is_err(), "it came twice");
    }

    #[test]
    fn a_slow_answer_is_waited_for() {
        let s = service(&[Does::Dead, Does::Late(4000)]);
        let l = lane(&s);
        l.start();
        l.speak(10, 3000);
        assert_eq!(l.ends(), ("open notes".into(), None));
    }

    #[test]
    fn no_answer_no_connection_and_no_words_are_three_things() {
        let s = service(&[Does::Dead]);
        let l = lane(&s);
        l.start();
        let end = l.speak(10, 3000);
        assert_eq!(l.ends(), (String::new(), Some(SLOW.into())));
        assert!(end.elapsed() < Duration::from_secs(11));
        // Silence is no reason to wait, nor to blame the service.
        l.start();
        let end = l.speak(10, 20);
        assert_eq!(l.ends(), (String::new(), None));
        assert!(end.elapsed() < Duration::from_secs(4));

        let s = service(&[Does::Empty]);
        let l = lane(&s);
        l.start();
        let end = l.speak(10, 3000);
        assert_eq!(l.ends(), (String::new(), None));
        assert!(end.elapsed() < Duration::from_secs(1));

        let s = service(&[Does::Refuses]);
        let l = lane(&s);
        l.start();
        let end = l.speak(10, 3000);
        let (text, why) = l.ends();
        assert_eq!(text, "");
        assert!(why.unwrap().contains("spending cap"));
        assert!(end.elapsed() < Duration::from_secs(3), "said {:?} after the end", end.elapsed());

        let l = lane(&Service { url: "ws://127.0.0.1:9/".into(), got: Default::default() });
        l.start();
        l.speak(4, 3000);
        assert_eq!(l.ends(), (String::new(), Some(UNREACHED.into())));
    }

    #[test]
    fn a_late_answer_is_never_the_next_sentence() {
        let s = service(&[Does::Late(1500), Does::Answers]);
        let l = lane(&s);
        l.start();
        l.speak(6, 3000);
        l.start();
        l.speak(12, 3000);
        assert_eq!(l.ends(), ("open notes".into(), None));
        assert!(s.got.lock().unwrap().iter().any(|g| (g.0, g.1) == (2, 12 * 1600)), "the second sentence, on a connection of its own");
        assert!(l.rx.recv_timeout(Duration::from_millis(1800)).is_err(), "the first one's words came after all");
    }

    #[test]
    fn a_turn_taken_back_ends_at_once_and_leaves_nothing_behind() {
        let s = service(&[Does::Late(800), Does::Answers]);
        let l = lane(&s);
        l.start();
        l.speak(6, 3000);
        l.tx.send(VoiceMsg::Drop).unwrap();
        assert_eq!(l.ends(), (String::new(), None));
        l.start();
        l.speak(6, 3000);
        assert_eq!(l.ends(), ("open notes".into(), None));
        assert!(l.rx.recv_timeout(Duration::from_millis(1200)).is_err(), "words of the first turn came after all");
    }
}
