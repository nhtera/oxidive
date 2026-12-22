//! Stop, then Start at once, through the real command loop on the fake
//! desktop: the new task runs, never beside the old one, and Stop stays quick.
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

struct Core {
    child: Child,
    stdin: ChildStdin,
    out: Receiver<(Instant, Value)>,
}

impl Core {
    fn start(name: &str, env: &[(&str, &str)]) -> Self {
        let home = std::env::temp_dir().join(format!("oxidive-stop-start-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&home).unwrap();
        let mut child = Command::new(env!("CARGO_BIN_EXE_oxidive-core"))
            // Without --fake this would be the real desktop.
            .args(["serve", "--fake"])
            .env("HOME", &home)
            .envs(env.iter().copied())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let stdin = child.stdin.take().unwrap();
        let stdout = BufReader::new(child.stdout.take().unwrap());
        let (tx, out) = channel();
        std::thread::spawn(move || {
            for l in stdout.lines().map_while(Result::ok) {
                if let Ok(v) = serde_json::from_str(&l) {
                    let _ = tx.send((Instant::now(), v));
                }
            }
        });
        Core { child, stdin, out }
    }

    fn send(&mut self, v: Value) {
        writeln!(self.stdin, "{v}").unwrap();
    }

    fn begin(&mut self, task: &str) {
        self.send(json!({"cmd": "start", "task": task, "mode": "act", "key": "test"}));
    }

    /// The next `done`, and every event before it.
    fn done(&mut self, within: Duration) -> (Instant, Value, Vec<Value>) {
        let (end, mut before) = (Instant::now() + within, Vec::new());
        loop {
            let left = end.saturating_duration_since(Instant::now());
            let (at, v) = self.out.recv_timeout(left).unwrap_or_else(|_| panic!("no done in {within:?} after {before:?}"));
            if v["ev"] == "done" {
                return (at, v, before);
            }
            // The practice task asks before it sends.
            if v["ev"] == "hold" {
                self.send(json!({"cmd": "hold", "go": true}));
            }
            before.push(v);
        }
    }
}

impl Drop for Core {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn no_busy(events: &[Value]) {
    assert!(!events.iter().any(|e| e["ev"] == "error"), "{events:?}");
}

#[test]
fn a_task_starts_right_after_a_stopped_one() {
    let mut c = Core::start("quick", &[]);
    for round in 0..5 {
        c.begin("first");
        std::thread::sleep(Duration::from_millis(30 * round));
        c.send(json!({"cmd": "stop"}));
        c.begin("second");
        let (_, first, e) = c.done(Duration::from_secs(5));
        no_busy(&e);
        assert_eq!(first["outcome"], "stopped", "round {round}");
        let (_, second, e) = c.done(Duration::from_secs(20));
        no_busy(&e);
        assert_ne!(second["outcome"], "stopped", "round {round}: {second}");
    }
}

#[test]
fn a_running_task_still_refuses_another() {
    let mut c = Core::start("busy", &[]);
    c.begin("first");
    c.begin("second");
    let (_, _, e) = c.done(Duration::from_secs(20));
    assert!(e.iter().any(|e| e["ev"] == "error" && e["text"] == "a task is already running"), "{e:?}");
}

#[test]
fn one_hanging_in_the_network_is_waited_for_and_then_reported() {
    // Accepts and never answers: the task sits in its handshake.
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("ws://{}", l.local_addr().unwrap());
    let hold = std::thread::spawn(move || {
        let mut open = Vec::new();
        while open.len() < 8 {
            match l.accept() {
                Ok(s) => open.push(s),
                Err(_) => break,
            }
        }
    });
    let mut c = Core::start("hang", &[("OXIDIVE_LIVE_URL", &url), ("OXIDIVE_FAKE_PLANNER", "real")]);
    c.begin("first");
    std::thread::sleep(Duration::from_millis(800));
    c.send(json!({"cmd": "stop"}));
    let t = Instant::now();
    c.begin("second");
    let (at, r, _) = c.done(Duration::from_secs(4));
    let took = at.duration_since(t);
    if r["outcome"] == "failed" {
        assert!(took >= Duration::from_millis(1900) && took < Duration::from_millis(2600), "{took:?}");
        assert!(r["summary"].as_str().unwrap().contains("still stopping"), "{r}");
        // Stop while waiting is answered at once, not after the 2 s.
        c.begin("third");
        std::thread::sleep(Duration::from_millis(200));
        let t = Instant::now();
        c.send(json!({"cmd": "stop"}));
        let (at, r, _) = c.done(Duration::from_secs(1));
        assert_eq!(r["outcome"], "stopped");
        assert!(at.duration_since(t) < Duration::from_millis(200));
    } else {
        // The hung call gave way to Stop by itself.
        assert_eq!(r["outcome"], "stopped", "{r}");
    }
    drop(hold);
}
