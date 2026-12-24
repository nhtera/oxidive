//! Trial, off by default (OXIDIVE_AGAIN=1): a typed request that went well
//! before, asked again in the same words, begins with the steps that worked
//! last time, without a model. They stop at the first one that does not fit
//! the screen of today. The planner then looks at the screen once, ends the
//! task or finishes it: a repeat alone never counts as done.
//!
//! Nothing that sends, pays, deletes, grants access or was asked about is ever
//! repeated: the repeat ends before such a step, and the planner comes to it
//! as it always does.
use std::path::Path;

use serde_json::Value;

use crate::safety;

/// What the recording says when a repeat begins, and when it is over.
pub const BEGINS: &str = "Repeating the steps that worked last time";
pub const CHECKS: &str = "Checking the repeated steps";

/// Recordings looked through, newest first, and how old one may be.
const FILES: usize = 400;
const DAYS: u64 = 30;
const MOST: usize = 30;

#[derive(Debug, Clone, PartialEq)]
pub struct Step {
    pub name: String,
    pub args: Value,
    pub app: String,
    /// A tick box or switch, and what it read before it was pressed.
    pub switch: Option<(String, String)>,
    /// How much of the screen it changed, in percent.
    pub changed: f64,
}

impl Step {
    /// The control it needs, by name.
    pub fn label(&self) -> &str {
        match self.name.as_str() {
            "fill_form" => self.args["fields"][0]["label"].as_str().unwrap_or(""),
            _ => self.args["label"].as_str().unwrap_or(""),
        }
    }
    pub fn told(&self) -> String {
        let a = &self.args;
        let s = |k: &str| a[k].as_str().unwrap_or("").to_string();
        let what = match self.name.as_str() {
            "type_text" => format!("{:?} {}", s("text"), s("label")),
            "key" => s("combo"),
            "menu" => s("path"),
            "open_app" => s("name"),
            "open_url" => s("url"),
            "scroll" => a["amount"].to_string(),
            "fill_form" => a["fields"].to_string(),
            "set_value" => format!("{} {}", s("label"), a["value"]),
            _ => s("label"),
        };
        crate::notebook::line(&format!("{} {}", self.name, what.trim()), 120)
    }
}

pub fn on() -> bool {
    std::env::var("OXIDIVE_AGAIN").is_ok_and(|v| v == "1")
}

fn norm(t: &str) -> String {
    t.split_whitespace().collect::<Vec<_>>().join(" ").trim_end_matches(['.', '!']).to_lowercase()
}

/// Words whose meaning is another one each time: "this window", "tomorrow",
/// "the newest mail", "cái rẻ nhất". Last time's steps say nothing about them.
fn shifts(task: &str) -> bool {
    const ONE: [&str; 40] = [
        "this", "these", "those", "here", "selected", "current", "today", "tomorrow", "yesterday", "tonight", "now", "next", "previous", "last", "first", "latest", "newest",
        "recent", "best", "most", "least", "cheapest", "lowest", "highest", "top", "random", "any", "another", "này", "đó", "kia", "đây", "đấy", "nay", "nãy", "nhất", "khác", "vừa", "ấy", "đang",
    ];
    const TWO: [&str; 8] = ["ngày mai", "sáng mai", "chiều mai", "tối mai", "hôm qua", "bây giờ", "đầu tiên", "tiếp theo"];
    let t = norm(task);
    let words: Vec<&str> = t.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    // "Close it", but not "add milk and mark it done"; "at most an hour".
    words.iter().take(2).any(|w| matches!(*w, "it" | "that" | "nó"))
        || words.iter().enumerate().any(|(i, w)| ONE.contains(w) && !(matches!(*w, "most" | "least") && i > 0 && words[i - 1] == "at"))
        || words.windows(2).any(|w| TWO.contains(&format!("{} {}", w[0], w[1]).as_str()))
}

/// The steps of the newest run of this very request, if it went well and all
/// it did may be repeated. When the newest one went wrong, or had to mend
/// what a repeat did, there are none: the request is planned anew.
pub fn find(dir: &Path, task: &str, now: u64) -> Vec<Step> {
    if norm(task).is_empty() || shifts(task) || safety::risky(task) || safety::commits(task) || crate::pay::orders(task) {
        return Vec::new();
    }
    let mut files: Vec<(u64, std::path::PathBuf)> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| Some((e.path().file_name()?.to_str()?.strip_suffix(".jsonl")?.parse().ok()?, e.path())))
        .collect();
    files.sort_by(|a, b| b.cmp(a));
    for (at, path) in files.into_iter().take(FILES) {
        if at + DAYS * 86_400 < now {
            break;
        }
        if !first_line(&path).is_some_and(|t| norm(&t) == norm(task)) {
            continue;
        }
        let Ok(log) = std::fs::read_to_string(&path) else { continue };
        // The recording of the run that is starting now holds no step yet.
        if let Some(steps) = read(&log) {
            return steps;
        }
    }
    Vec::new()
}

fn first_line(path: &Path) -> Option<String> {
    use std::io::BufRead as _;
    let mut line = String::new();
    std::io::BufReader::new(std::fs::File::open(path).ok()?).read_line(&mut line).ok()?;
    let v: Value = serde_json::from_str(&line).ok()?;
    (v["ev"] == "task").then(|| v["task"].as_str().unwrap_or("").to_string())
}

/// None: the run did nothing, so an older one may tell. Some of nothing: it
/// did something, and too little of it can be repeated.
fn read(log: &str) -> Option<Vec<Step>> {
    let (mut steps, mut acted, mut whole, mut done, mut checking) = (Vec::new(), false, true, false, false);
    for v in log.lines().filter_map(|l| serde_json::from_str::<Value>(l).ok()) {
        match v["ev"].as_str().unwrap_or("") {
            "state" if v["text"] == CHECKS => checking = true,
            // Someone had to say yes, or no.
            "hold" => whole = false,
            "done" => done = v["outcome"] == "done" && v["unverified"].as_u64().unwrap_or(0) == 0,
            "step" => {
                let (e, a) = (&v["entry"], &v["entry"]["args"]);
                let name = e["action"].as_str().unwrap_or("");
                let ok = e["result"]["ok"] == true && e.get("refused").is_none();
                // Those that only look, or whose failure left nothing behind.
                if !ok || matches!(name, "" | "done" | "wait" | "read_text" | "zoom" | "recall" | "hover" | "instant_click_check") {
                    continue;
                }
                acted = true;
                let label = a["label"].as_str().unwrap_or("");
                let words = [label, a["path"].as_str().unwrap_or(""), a["says"].as_str().unwrap_or(""), e["target"]["what"].as_str().unwrap_or(""), e["presses"].as_str().unwrap_or("")];
                let theirs = words.iter().any(|w| safety::risky(w) || safety::commits(w)) || a["commits"] == true || e.get("permission_prompt").is_some();
                let role = e["target"]["role"].as_str().unwrap_or("");
                let known = match name {
                    // By its name, and by nothing else.
                    "click" => !label.trim().is_empty() && e["target"]["verified"] == true && a["button"].as_str().is_none_or(|b| b == "left"),
                    "key" => !safety::risky_key(a["combo"].as_str().unwrap_or("")),
                    "open_app" | "open_url" | "type_text" | "scroll" | "set_value" | "fill_form" | "menu" | "window" => true,
                    _ => false,
                };
                // From the first step that cannot be repeated, the planner's.
                whole &= known && !theirs && steps.len() < MOST;
                // The planner had to mend the repeat, and did more than the
                // step it had been left with: not again.
                if checking && whole {
                    return Some(Vec::new());
                }
                if whole {
                    let mut args = a.clone();
                    if let Some(o) = args.as_object_mut() {
                        // Row numbers are those of the lists of that day.
                        for k in ["row", "saw"] {
                            o.remove(k);
                        }
                    }
                    let switch = matches!(role, "AXCheckBox" | "AXSwitch" | "AXRadioButton").then(|| (role.to_string(), e["target"]["was"].as_str().unwrap_or("").to_string()));
                    let app = if matches!(name, "open_app" | "open_url") { "" } else { e["app"].as_str().unwrap_or("") };
                    steps.push(Step { name: name.into(), args, app: app.into(), switch, changed: e["result"]["screen_changed_percent"].as_f64().unwrap_or(0.0) });
                }
            }
            _ => {}
        }
    }
    if !acted {
        return None;
    }
    // One step saves less than the look that checks it.
    Some(if done && steps.len() >= 2 { steps } else { Vec::new() })
}

/// What the planner is told after the repeat.
pub fn note(ran: &[String], stopped: Option<&str>) -> String {
    let list: String = ran.iter().enumerate().map(|(i, s)| format!("\n{}. {s}", i + 1)).collect();
    let end = match stopped {
        Some(why) => format!("The next step did not fit the screen ({why}), so go on from here."),
        None => "Those are all of them.".into(),
    };
    format!(
        "(This was done before, and these steps from last time were just carried out again, without anyone looking at the screen:{list}\n{end} They may not have fitted this time. Look at the screen now and check every part of the request. If all of it shows, call done at once, with the answer the screen gives now. Otherwise do only what is missing or wrong, and do not repeat a step that worked.)"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn step(action: &str, args: Value, target: Value) -> Value {
        json!({"ev": "step", "entry": {"action": action, "app": "Safari", "args": args, "target": target, "result": {"ok": true, "screen_changed_percent": 3.0}}})
    }
    fn click(label: &str) -> Value {
        step("click", json!({"label": label, "row": 4, "x": 1, "y": 2}), json!({"verified": true, "role": "AXButton"}))
    }
    fn done(outcome: &str) -> Value {
        json!({"ev": "done", "outcome": outcome, "unverified": 0})
    }
    fn log(list: &[Value]) -> String {
        list.iter().map(|v| format!("{v}\n")).collect()
    }

    #[test]
    fn only_a_run_that_went_well_and_sent_nothing_is_repeated() {
        let (a, b) = (click("Add"), click("Dark mode"));
        assert_eq!(read(&log(&[a.clone(), b.clone(), done("done")])).unwrap().len(), 2);
        assert!(read(&log(&[a.clone(), b.clone(), done("done")])).unwrap()[0].args.get("row").is_none());
        assert_eq!(read(&log(&[done("done")])), None, "nothing done: an older run may tell");
        for bad in [
            vec![a.clone(), b.clone(), done("needs_you")],
            vec![a.clone(), b.clone()],
            vec![a.clone(), done("done")],
            vec![a.clone(), click("Send"), b.clone(), done("done")],
            vec![a.clone(), json!({"ev": "hold"}), b.clone(), done("done")],
            // The planner had to mend the last repeat.
            vec![a.clone(), b.clone(), json!({"ev": "state", "text": CHECKS}), click("Undo it"), done("done")],
        ] {
            assert_eq!(read(&log(&bad)), Some(vec![]), "{bad:?}");
        }
        // The repeat stood: good for the next time too.
        assert_eq!(read(&log(&[a.clone(), b.clone(), json!({"ev": "state", "text": CHECKS}), done("done")])).unwrap().len(), 2);
        // What sends, or was asked about, is left to the planner; that it did
        // so after the last repeat is no mending.
        let meant = step("click", json!({"label": "Save changes", "commits": true}), json!({"verified": true}));
        for last in [click("Send"), click("Gửi"), meant] {
            for between in [None, Some(json!({"ev": "state", "text": CHECKS}))] {
                let mut l = vec![a.clone(), b.clone()];
                l.extend(between);
                l.extend([last.clone(), done("done")]);
                assert_eq!(read(&log(&l)).unwrap().len(), 2, "{l:?}");
            }
        }
        // Up to the first step that has no name to find it by.
        let nameless = step("click", json!({"label": "the blue one"}), json!({"verified": false}));
        assert_eq!(read(&log(&[a.clone(), b, nameless, a, done("done")])).unwrap().len(), 2);
    }

    #[test]
    fn the_newest_run_of_the_same_words_decides() {
        let dir = std::env::temp_dir().join(format!("oxidive-again-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let write = |at: u64, task: &str, rest: &[Value]| std::fs::write(dir.join(format!("{at}.jsonl")), format!("{}\n{}", json!({"ev": "task", "task": task}), log(rest))).unwrap();
        let good = [click("Add"), click("Dark mode"), done("done")];
        write(1_000_000, "Turn on dark mode.", &good);
        write(1_000_010, "Something else", &good);
        write(1_000_020, "turn on  dark mode", &[]);
        assert_eq!(find(&dir, "Turn on dark mode", 1_000_030).len(), 2);
        assert!(find(&dir, "Turn on light mode", 1_000_030).is_empty());
        assert!(find(&dir, "Turn on dark mode", 1_000_030 + 31 * 86_400).is_empty(), "too old");
        write(1_000_025, "Turn on dark mode", &[click("Add"), click("Dark mode"), done("failed")]);
        assert!(find(&dir, "Turn on dark mode", 1_000_030).is_empty(), "it went wrong last time");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn words_that_mean_something_else_each_time_are_planned() {
        for t in ["Close this tab", "Open the newest mail", "Đặt lịch họp ngày mai", "mở email đầu tiên", "chọn cái rẻ nhất", "Dịch đoạn này", "What is on today", "Close it", "Open that file"] {
            assert!(shifts(t), "{t}");
        }
        for t in ["Turn on dark mode", "On the Recipes page, show recipes that take at most 60 minutes", "Add the todo milk and mark it done", "Thêm việc mua sữa rồi đánh dấu xong", "Bật chế độ tối", "Find flights from Hanoi to Ho Chi Minh City on 24 December 2026"] {
            assert!(!shifts(t), "{t}");
        }
    }
}
