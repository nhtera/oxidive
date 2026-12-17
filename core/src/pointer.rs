//! The local pointing model (Holo on MLX), a helper process kept running.
//! Used only when Accessibility has no named control for a click.
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::Mutex;

use anyhow::{Context, Result, bail};
use serde_json::{Value, json};

pub struct Pointer {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
}

impl Pointer {
    /// `cmd` is the helper's command line, such as
    /// `/path/.venv/bin/python /path/scripts/pointer.py`.
    pub fn start(cmd: &str) -> Result<Self> {
        if cmd.trim().is_empty() {
            bail!("empty pointer command");
        }
        // Through the shell, so quoted paths with spaces work.
        let mut child = Command::new("/bin/sh").arg("-c").arg(format!("exec {cmd}")).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn()?;
        let stdin = child.stdin.take().context("no stdin")?;
        let mut stdout = BufReader::new(child.stdout.take().context("no stdout")?);
        let mut line = String::new();
        stdout.read_line(&mut line)?;
        let v: Value = serde_json::from_str(line.trim()).context("pointer helper did not start")?;
        if v["ready"] != true {
            bail!("pointer helper did not start");
        }
        Ok(Self { child, stdin, stdout })
    }

    /// Send one JSON request and read one JSON answer (any helper that
    /// speaks the same ready-then-lines protocol, such as scripts/stt.py).
    pub fn ask(&mut self, req: &Value) -> Result<Value> {
        writeln!(self.stdin, "{req}")?;
        self.stdin.flush()?;
        let mut line = String::new();
        if self.stdout.read_line(&mut line)? == 0 {
            bail!("helper exited");
        }
        let v: Value = serde_json::from_str(line.trim())?;
        if let Some(e) = v["error"].as_str() {
            bail!("{e}");
        }
        Ok(v)
    }

    /// Where `target` is in the image at `png`, on a 0-1000 grid.
    pub fn point(&mut self, png: &str, target: &str) -> Result<(f64, f64)> {
        writeln!(self.stdin, "{}", json!({"image": png, "target": target}))?;
        self.stdin.flush()?;
        let mut line = String::new();
        if self.stdout.read_line(&mut line)? == 0 {
            bail!("pointer helper exited");
        }
        let v: Value = serde_json::from_str(line.trim())?;
        if let Some(e) = v["error"].as_str() {
            bail!("pointer: {e}");
        }
        Ok((v["x"].as_f64().context("no x")?, v["y"].as_f64().context("no y")?))
    }
}

impl Drop for Pointer {
    fn drop(&mut self) {
        let _ = self.child.kill();
    }
}

/// One helper for the whole process, started on first use and kept.
static SHARED: Mutex<Option<Pointer>> = Mutex::new(None);

/// Ask the shared helper, starting it with `cmd` if needed. `None` when no
/// command is configured or the helper fails (the click then stays unverified).
pub fn point_shared(cmd: &str, png: &str, target: &str) -> Option<(f64, f64)> {
    if cmd.trim().is_empty() {
        return None;
    }
    let mut g = SHARED.lock().ok()?;
    if g.is_none() {
        *g = Pointer::start(cmd).ok();
    }
    match g.as_mut()?.point(png, target) {
        Ok(p) => Some(p),
        Err(_) => {
            *g = None;
            None
        }
    }
}

/// Start the shared helper and run one throwaway request, in the
/// background, so the first real point is fast.
pub fn warm(cmd: &str) {
    if cmd.trim().is_empty() {
        return;
    }
    let cmd = cmd.to_string();
    std::thread::spawn(move || {
        let blank = crate::vision::Frame { w: 64, h: 40, data: vec![128; 64 * 40 * 4], bgra: false };
        let Ok(jpeg) = crate::vision::encode_jpeg(&blank, None, 64, 80) else { return };
        let path = std::env::temp_dir().join("oxidive-point-warm.jpg");
        if std::fs::write(&path, jpeg).is_ok() {
            let _ = point_shared(&cmd, &path.to_string_lossy(), "the center");
        }
    });
}
