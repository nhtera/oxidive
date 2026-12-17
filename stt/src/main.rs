//! On-device speech to text, as a helper process of oxidive-core.
//!
//! `oxidive-stt <model dir>` loads a sherpa-onnx zipformer transducer
//! (encoder*.onnx, decoder*.onnx, joiner*.onnx, tokens.txt), prints
//! `{"ready": true}`, then answers one JSON line per request:
//! `{"audio": "/path/to/pcm16-16k-mono.raw"}` -> `{"text": "..."}`.
//! Nothing leaves the Mac.

use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow};
use serde_json::{Value, json};
use sherpa_rs::zipformer::{ZipFormer, ZipFormerConfig};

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
    let cfg = ZipFormerConfig {
        encoder: pick(&dir, "encoder")?,
        decoder: pick(&dir, "decoder")?,
        joiner: pick(&dir, "joiner")?,
        tokens: dir.join("tokens.txt").to_string_lossy().to_string(),
        num_threads: Some(threads),
        ..Default::default()
    };
    let mut model = ZipFormer::new(cfg).map_err(|e| anyhow!("loading the model: {e}"))?;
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
            Ok(json!({"text": sentence(&model.decode(16000, samples))}))
        })()
        .unwrap_or_else(|e| json!({"error": format!("{e:#}")}));
        writeln!(out, "{reply}")?;
        out.flush()?;
    }
    Ok(())
}
