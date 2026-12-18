//! On-device speech to text, as a helper process of oxidive-core.
//!
//! `oxidive-stt <model dir> [family] [language]` loads a sherpa-onnx model,
//! family `zipformer` (the default: Vietnamese), `transducer` (NeMo
//! Parakeet), `whisper` or `sensevoice`, prints `{"ready": true}`, then
//! answers one JSON line per request:
//! `{"audio": "/path/to/pcm16-16k-mono.raw"}` -> `{"text": "..."}`.
//! Nothing leaves the Mac.

use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow};
use serde_json::{Value, json};
use sherpa_rs::sense_voice::{SenseVoiceConfig, SenseVoiceRecognizer};
use sherpa_rs::transducer::{TransducerConfig, TransducerRecognizer};
use sherpa_rs::whisper::{WhisperConfig, WhisperRecognizer};
use sherpa_rs::zipformer::{ZipFormer, ZipFormerConfig};

enum Model {
    Zipformer(ZipFormer),
    Transducer(TransducerRecognizer),
    Whisper(WhisperRecognizer),
    SenseVoice(SenseVoiceRecognizer),
}

impl Model {
    fn decode(&mut self, samples: Vec<f32>) -> String {
        match self {
            // Zipformer Vietnamese writes only upper case.
            Model::Zipformer(z) => sentence(&z.decode(16000, samples)),
            Model::Transducer(t) => t.transcribe(16000, &samples).trim().to_string(),
            Model::Whisper(w) => w.transcribe(16000, &samples).text.trim().to_string(),
            Model::SenseVoice(s) => s.transcribe(16000, &samples).text.trim().to_string(),
        }
    }
}

/// tokens.txt, or <prefix>-tokens.txt for Whisper.
fn tokens(dir: &Path) -> Result<String> {
    std::fs::read_dir(dir)?
        .flatten()
        .map(|e| e.path())
        .find(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.ends_with("tokens.txt")))
        .map(|p| p.to_string_lossy().to_string())
        .ok_or_else(|| anyhow!("no tokens.txt in {}", dir.display()))
}

/// The file whose name contains `part` (whisper: "turbo-encoder"), int8 first.
fn find(dir: &Path, part: &str) -> Result<String> {
    let mut found: Vec<PathBuf> = std::fs::read_dir(dir)?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.contains(part) && n.ends_with(".onnx")))
        .collect();
    found.sort_by_key(|p| !p.to_string_lossy().contains("int8"));
    found.first().map(|p| p.to_string_lossy().to_string()).ok_or_else(|| anyhow!("no *{part}*.onnx in {}", dir.display()))
}

/// The model file whose name starts with `prefix`, int8 when there is one.
fn pick(dir: &Path, prefix: &str) -> Result<String> {
    let mut found: Vec<PathBuf> = std::fs::read_dir(dir)?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with(prefix) && n.ends_with(".onnx")))
        .collect();
    found.sort_by_key(|p| !p.to_string_lossy().contains("int8"));
    found.first().map(|p| p.to_string_lossy().to_string()).ok_or_else(|| anyhow!("no {prefix}*.onnx in {}", dir.display()))
}

/// Model output is upper case ("TÔI MUỐN MỞ"): give the task sentence case.
fn sentence(text: &str) -> String {
    let lower = text.trim().to_lowercase();
    let mut c = lower.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}

fn main() -> Result<()> {
    let dir = PathBuf::from(std::env::args().nth(1).context("usage: oxidive-stt <model dir>")?);
    let threads = std::thread::available_parallelism().map(|n| n.get().min(4) as i32).unwrap_or(2);
    let family = std::env::args().nth(2).unwrap_or_else(|| "zipformer".into());
    let language = std::env::args().nth(3).unwrap_or_default();
    let mut model = match family.as_str() {
        "zipformer" => Model::Zipformer(
            ZipFormer::new(ZipFormerConfig {
                encoder: pick(&dir, "encoder")?,
                decoder: pick(&dir, "decoder")?,
                joiner: pick(&dir, "joiner")?,
                tokens: tokens(&dir)?,
                num_threads: Some(threads),
                ..Default::default()
            })
            .map_err(|e| anyhow!("loading the model: {e}"))?,
        ),
        "transducer" => Model::Transducer(
            TransducerRecognizer::new(TransducerConfig {
                encoder: pick(&dir, "encoder")?,
                decoder: pick(&dir, "decoder")?,
                joiner: pick(&dir, "joiner")?,
                tokens: tokens(&dir)?,
                num_threads: threads,
                sample_rate: 16000,
                feature_dim: 80,
                decoding_method: "greedy_search".into(),
                model_type: "nemo_transducer".into(),
                ..Default::default()
            })
            .map_err(|e| anyhow!("loading the model: {e}"))?,
        ),
        "whisper" => Model::Whisper(
            WhisperRecognizer::new(WhisperConfig {
                encoder: find(&dir, "encoder")?,
                decoder: find(&dir, "decoder")?,
                tokens: tokens(&dir)?,
                // Empty: Whisper finds the language itself.
                language: language.clone(),
                num_threads: Some(threads),
                ..Default::default()
            })
            .map_err(|e| anyhow!("loading the model: {e}"))?,
        ),
        "sensevoice" => Model::SenseVoice(
            SenseVoiceRecognizer::new(SenseVoiceConfig {
                model: find(&dir, "model")?,
                tokens: tokens(&dir)?,
                use_itn: true,
                num_threads: Some(threads),
                ..Default::default()
            })
            .map_err(|e| anyhow!("loading the model: {e}"))?,
        ),
        other => return Err(anyhow!("unknown model family {other}")),
    };
    let out = std::io::stdout();
    let mut out = out.lock();
    writeln!(out, "{}", json!({"ready": true}))?;
    out.flush()?;
    for line in std::io::stdin().lock().lines() {
        let line = line?;
        let reply = (|| -> Result<Value> {
            let req: Value = serde_json::from_str(&line)?;
            let path = req["audio"].as_str().context("no audio")?;
            let bytes = std::fs::read(path)?;
            let samples: Vec<f32> = bytes.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]]) as f32 / 32768.0).collect();
            if samples.len() < 1600 {
                return Ok(json!({"text": ""}));
            }
            Ok(json!({"text": model.decode(samples)}))
        })()
        .unwrap_or_else(|e| json!({"error": format!("{e:#}")}));
        writeln!(out, "{reply}")?;
        out.flush()?;
    }
    Ok(())
}
