use super::*;
use crate::engine::{Planner, Policy, run_task};
use crate::fake::{FakeDesktop, FakePage};
use crate::live::{Turn, calls, mock_server};
use crate::nav::Part;
use crate::protocol::{Receipt, TaskConfig};
use serde_json::Value;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, MutexGuard};

/// "Nữa" remembers across tasks: these tests run one at a time.
static ONE: Mutex<()> = Mutex::new(());

fn alone() -> MutexGuard<'static, ()> {
    let g = ONE.lock().unwrap_or_else(|e| e.into_inner());
    forget();
    g
}

fn fast() -> Policy {
    Policy { quiet: Duration::from_millis(15), react: Duration::from_millis(60), patience: Duration::from_millis(60), timeout: Duration::from_millis(500), near: 0, first_change: false }
}

fn cfg(task: &str) -> TaskConfig {
    serde_json::from_value(json!({"task": task, "speed": "fast", "mode": "act"})).unwrap()
}

type Page = Arc<Mutex<FakePage>>;

/// What the user says to a card, in the tests that show one.
static ANSWER: AtomicBool = AtomicBool::new(false);

/// Run a request on a page. `user` acts beside it on its own thread, from
/// the moment the task starts. Returns the receipt, the events with their
/// times, and what the planner was sent.
fn go(c: TaskConfig, d: &mut FakeDesktop, script: Vec<Turn>, user: impl FnOnce(&Control) + Send) -> (Receipt, Vec<(Instant, Event)>, Vec<Value>) {
    let m = mock_server(script, Duration::from_millis(1)).unwrap();
    let ctl = Control::new(Arc::new(Mutex::new(Vec::new())));
    let events = Mutex::new(Vec::new());
    let r = std::thread::scope(|s| {
        s.spawn(|| user(&ctl));
        run_task(&c, &Planner { url: m.url.clone(), key: None }, d, &ctl, fast(), &|e| {
            if let Event::Hold { .. } = e {
                ctl.answer_hold(ANSWER.load(Ordering::SeqCst));
            }
            events.lock().unwrap().push((Instant::now(), e))
        })
    });
    std::thread::sleep(Duration::from_millis(60));
    let got = m.received.lock().unwrap().clone();
    (r, events.into_inner().unwrap(), got)
}

fn finished() -> Vec<Turn> {
    vec![calls(&[("done", json!({"summary": "the planner did it"}))])]
}

fn page(d: &mut FakeDesktop, len: f64) -> Page {
    let p = FakePage::new(len);
    d.page = Some(p.clone());
    p
}

fn wait(ctl: &Control, on: bool) {
    let t = Instant::now();
    while ctl.gliding() != on && t.elapsed() < Duration::from_secs(30) {
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// How late this machine wakes a sleeping thread, in ms: 1 or 2 here, some
/// 50 on a busy CI machine. Measured once; what must happen "within" a time
/// gets as much more of it as the machine needs.
fn lag() -> f64 {
    static LAG: std::sync::OnceLock<f64> = std::sync::OnceLock::new();
    *LAG.get_or_init(|| {
        let t = Instant::now();
        (0..20).for_each(|_| std::thread::sleep(TICK));
        (t.elapsed().as_secs_f64() / 20.0 - TICK.as_secs_f64()) * 1000.0
    })
}

/// `n` ms, and `turns` late wake-ups more.
fn within(n: u64, turns: f64) -> Duration {
    Duration::from_secs_f64((n as f64 + lag() * turns) / 1000.0)
}

fn ms_(n: u64) {
    std::thread::sleep(Duration::from_millis(n));
}

fn turns(p: &Page, from: Instant, to: Instant) -> Vec<(Instant, f64)> {
    p.lock().unwrap().log.iter().filter(|(t, _)| *t >= from && *t < to).map(|(t, d)| (*t, *d as f64)).collect()
}

/// How far the page went between two moments, in points a second.
fn travel(p: &Page, from: Instant, to: Instant) -> f64 {
    turns(p, from, to).iter().map(|(_, d)| d).sum::<f64>() / (to - from).as_secs_f64()
}

/// The speed of the wheel between two moments, in points a second. A busy
/// machine (CI) wakes the wheel's thread late, and `turn_wheel` counts no
/// more than 50 ms of a late step, so that the page never jumps: neither does
/// this. The speed is then the same on any machine.
fn speed(p: &Page, from: Instant, to: Instant) -> f64 {
    let t = turns(p, from, to);
    let awake: f64 = t.windows(2).map(|w| (w[1].0 - w[0].0).as_secs_f64().min(0.05)).sum();
    if awake > 0.0 { t[1..].iter().map(|(_, d)| d).sum::<f64>() / awake } else { travel(p, from, to) }
}

/// At once: within `ms`, or on a busy machine at most the turn that was
/// already on its way.
fn ended_at_once(p: &Page, at: Instant, ms: u64) -> bool {
    moved_after(p, at) <= 1 || moved_after(p, at + Duration::from_millis(ms)) == 0
}

fn moved_after(p: &Page, t: Instant) -> usize {
    p.lock().unwrap().log.iter().filter(|(at, _)| *at > t).count()
}

// --- one screen

#[test]
fn a_plain_scroll_is_one_smooth_screen() {
    let _g = alone();
    for (task, want) in [("cuộn xuống", 480.0), ("kéo xuống đi", 480.0), ("scroll down", 480.0), ("cuộn xuống một chút", 162.0)] {
        let mut d = FakeDesktop::new();
        let p = page(&mut d, 5000.0);
        let (r, _, got) = go(cfg(task), &mut d, finished(), |_| {});
        assert_eq!(r.outcome, Outcome::Done, "{task}: {}", r.summary);
        let p = p.lock().unwrap();
        assert_eq!(p.pos, want, "{task}");
        // 0.4 s eased in and out, so never faster than twice the mean. A
        // machine that wakes late makes fewer and longer turns, never more
        // than the time since the last one allows.
        let top = want / 0.4 * 2.0;
        let least = 0.4 * 400.0 / (TICK.as_secs_f64() * 1000.0 + lag());
        assert!(p.log.len() as f64 >= least, "{task}: smooth, not a jump: {} turns", p.log.len());
        for w in p.log.windows(2) {
            let gap = (w[1].0 - w[0].0).as_secs_f64();
            assert!((w[1].1 as f64) <= top * (gap + 0.012), "{task}: a jump of {} after {:.0} ms", w[1].1, gap * 1000.0);
        }
        assert!(got.is_empty(), "{task}: the planner is not asked");
    }
}

#[test]
fn a_scroll_up_and_the_ends_of_the_page() {
    let _g = alone();
    let mut d = FakeDesktop::new();
    let p = page(&mut d, 5000.0);
    p.lock().unwrap().pos = 1000.0;
    go(cfg("cuộn lên"), &mut d, finished(), |_| {});
    assert_eq!(p.lock().unwrap().pos, 520.0);
    p.lock().unwrap().pos = 4400.0;
    p.lock().unwrap().bar = true;
    let (r, _, _) = go(cfg("scroll down"), &mut d, finished(), |_| {});
    assert_eq!(r.summary, "Already at the end of the page");
}

#[test]
fn a_scroll_that_misses_is_tried_again_and_never_called_the_end() {
    let _g = alone();
    for bar in [true, false] {
        // The first scroll reaches nothing, the second does.
        let mut d = FakeDesktop::new();
        let p = page(&mut d, 5000.0);
        p.lock().unwrap().bar = bar;
        let q = p.clone();
        p.lock().unwrap().deaf = u32::MAX;
        let (r, _, _) = go(cfg("cuộn xuống"), &mut d, finished(), move |ctl| {
            let _ = ctl;
            while q.lock().unwrap().deaf == u32::MAX { ms_(1) }
            ms_(500);
            q.lock().unwrap().deaf = 0;
        });
        assert_eq!(r.outcome, Outcome::Done, "bar {bar}: {}", r.summary);
        assert!(p.lock().unwrap().pos > 0.0);
        // Nothing ever lands.
        let mut d = FakeDesktop::new();
        let p = page(&mut d, 5000.0);
        p.lock().unwrap().bar = bar;
        p.lock().unwrap().deaf = u32::MAX;
        let (r, e, _) = go(cfg("scroll down"), &mut d, finished(), |_| {});
        assert_eq!((r.outcome, r.summary.as_str()), (Outcome::Failed, "The page did not move"), "bar {bar}");
        assert!(!e.iter().any(|(_, e)| matches!(e, Event::Navigated { .. })), "not ticked off");
        let tries = e.iter().filter(|(_, e)| matches!(e, Event::Step { entry } if entry["action"] == "scroll_check")).count();
        assert_eq!(tries, 2);
    }
}

#[test]
fn more_repeats_the_last_one_and_only_that() {
    let _g = alone();
    let mut d = FakeDesktop::new();
    let p = page(&mut d, 5000.0);
    go(cfg("cuộn xuống"), &mut d, finished(), |_| {});
    let (_, _, got) = go(cfg("nữa"), &mut d, finished(), |_| {});
    assert_eq!(p.lock().unwrap().pos, 960.0);
    assert!(got.is_empty());
    go(cfg("cuộn lên"), &mut d, finished(), |_| {});
    go(cfg("tiếp"), &mut d, finished(), |_| {});
    assert_eq!(p.lock().unwrap().pos, 0.0, "the direction of the last one");
    // Another app, or nothing before it: the planner has it.
    d.front = "Notes".into();
    let (r, _, got) = go(cfg("nữa"), &mut d, finished(), |_| {});
    assert_eq!(r.summary, "the planner did it");
    assert!(!got.is_empty());
    forget();
    d.front = "System Settings".into();
    let (r, _, _) = go(cfg("tiếp"), &mut d, finished(), |_| {});
    assert_eq!(r.summary, "the planner did it");
    // "Nữa" long after is about something else.
    go(cfg("cuộn xuống"), &mut d, finished(), |_| {});
    LAST.lock().unwrap().as_mut().unwrap().0 = Instant::now() - AGAIN - Duration::from_secs(1);
    let (r, _, _) = go(cfg("nữa"), &mut d, finished(), |_| {});
    assert_eq!(r.summary, "the planner did it");
}

// --- on and on

#[test]
fn a_glide_keeps_its_speed_and_stops_at_once() {
    let _g = alone();
    let mut d = FakeDesktop::new();
    let p = page(&mut d, 100_000.0);
    let stopped = Mutex::new(None);
    let (r, ev, got) = go(cfg("cuộn liên tục"), &mut d, finished(), |c| {
        wait(c, true);
        ms_(1500);
        *stopped.lock().unwrap() = Some(Instant::now());
        c.stop();
    });
    let at = stopped.into_inner().unwrap().unwrap();
    let v = speed(&p, at - Duration::from_millis(1000), at);
    println!("measured {v:.0} pt/s, wanted {}", SPEED_TABLE[USUAL]);
    assert!((v - SPEED_TABLE[USUAL] as f64).abs() < 12.0, "{v}");
    let last = p.lock().unwrap().log.last().unwrap().0;
    println!("last wheel turn {:.1} ms after stop", last.saturating_duration_since(at).as_secs_f64() * 1000.0);
    assert!(ended_at_once(&p, at, 40));
    assert_eq!(r.summary, "Stopped scrolling");
    assert!(got.is_empty());
    assert!(ev.iter().any(|(_, e)| matches!(e, Event::Glide { on: true, .. })) && ev.iter().any(|(_, e)| matches!(e, Event::Glide { on: false, .. })));
}

#[test]
fn a_glide_ends_at_the_end_of_the_page_with_and_without_a_scroll_bar() {
    let _g = alone();
    for bar in [true, false] {
        let mut d = FakeDesktop::new();
        let p = page(&mut d, 800.0);
        p.lock().unwrap().bar = bar;
        let (r, _, _) = go(cfg("cuộn liên tục"), &mut d, finished(), |c| {
            wait(c, true);
            wait(c, false);
            c.stop();
        });
        assert_eq!(r.summary, "Reached the end of the page", "bar {bar}");
        assert_eq!(p.lock().unwrap().pos, 200.0);
    }
}

#[test]
fn the_users_own_hands_end_a_glide() {
    let _g = alone();
    for (what, want) in [("key", "the keyboard"), ("click", "the mouse"), ("wheel", "the scroll wheel")] {
        let mut d = FakeDesktop::new();
        let p = page(&mut d, 100_000.0);
        let q = p.clone();
        let did = Mutex::new(None);
        let (r, _, _) = go(cfg("tự cuộn đi"), &mut d, finished(), |c| {
            wait(c, true);
            // Long enough to learn whether the system counts our own turns.
            std::thread::sleep(within(700, 40.0));
            for _ in 0..if what == "wheel" { 8 } else { 1 } {
                let i = &mut q.lock().unwrap().inputs;
                match what {
                    "key" => i.keys += 1,
                    "click" => i.clicks += 1,
                    _ => i.wheel += 1,
                }
            }
            *did.lock().unwrap() = Some(Instant::now());
            std::thread::sleep(within(500, 15.0));
            c.stop();
        });
        let at = did.into_inner().unwrap().unwrap();
        assert!(r.summary.contains(want), "{what}: {}", r.summary);
        // Seen by the watching thread, which may be late as well: 3 turns.
        assert!(moved_after(&p, at + Duration::from_millis(60)) <= 3, "{what}");
    }
}

#[test]
fn pause_and_resume_on_oxidives_own_bar_do_not_end_a_glide() {
    let _g = alone();
    let mut d = FakeDesktop::new();
    let p = page(&mut d, 100_000.0);
    let (ctl, m) = (Control::new(Arc::new(Mutex::new(Vec::new()))), mock_server(finished(), Duration::from_millis(1)).unwrap());
    let v = Mutex::new(Vec::new());
    let r = std::thread::scope(|s| {
        s.spawn(|| {
            wait(&ctl, true);
            ms_(300);
            // The pointer is on the bar for both clicks.
            *ctl.own_rects.lock().unwrap() = vec![[0.0, 0.0, 1000.0, 600.0]];
            for resume in [false, true] {
                p.lock().unwrap().inputs.clicks += 1;
                if resume { ctl.resume() } else { ctl.pause() }
                ms_(300);
                let a = Instant::now();
                ms_(300);
                v.lock().unwrap().push(speed(&p, a, Instant::now()));
            }
            ctl.stop();
        });
        d.move_pointer(500, 300);
        run_task(&cfg("cuộn liên tục"), &Planner { url: m.url.clone(), key: None }, &mut d, &ctl, fast(), &|_| {})
    });
    let v = v.into_inner().unwrap();
    assert_eq!(v[0], 0.0, "paused");
    assert!((v[1] - 160.0).abs() < 25.0, "on again: {v:?}, {}", r.summary);
    assert_eq!(r.summary, "Stopped scrolling");
}

#[test]
fn another_app_in_front_ends_a_glide() {
    let _g = alone();
    let mut d = FakeDesktop::new();
    page(&mut d, 100_000.0);
    d.front_at = Some((Instant::now() + Duration::from_millis(900), "Slack".into()));
    let (r, _, _) = go(cfg("keep scrolling"), &mut d, finished(), |c| {
        wait(c, true);
        wait(c, false);
        c.stop();
    });
    assert!(r.summary.contains("Slack"), "{}", r.summary);
}

#[test]
fn words_steer_a_glide() {
    let _g = alone();
    let mut d = FakeDesktop::new();
    let p = page(&mut d, 100_000.0);
    p.lock().unwrap().pos = 50_000.0;
    let marks = Mutex::new(Vec::new());
    let (r, _, got) = go(cfg("cuộn liên tục"), &mut d, finished(), |c| {
        wait(c, true);
        ms_(500);
        for w in ["nhanh hơn", "chậm lại", "cuộn lên", "dừng lại"] {
            c.say(w.into());
            std::thread::sleep(within(450, 10.0));
            let a = Instant::now();
            std::thread::sleep(within(400, 5.0));
            marks.lock().unwrap().push((a, Instant::now()));
        }
    });
    let v: Vec<f64> = marks.into_inner().unwrap().into_iter().map(|(a, b)| speed(&p, a, b)).collect();
    println!("faster, slower, up, stop: {v:.0?} pt/s");
    assert!((v[0] - 260.0).abs() < 25.0 && (v[1] - 160.0).abs() < 20.0 && (v[2] + 160.0).abs() < 20.0 && v[3] == 0.0, "{v:?}");
    assert_eq!(r.summary, "Stopped scrolling");
    assert!(got.is_empty());
}

// --- speech while it scrolls

fn still(p: &Page, from: Instant, to: Instant) -> bool {
    // One turn may have been on its way.
    turns(p, from, to).len() <= 1
}

#[test]
fn the_page_holds_when_speech_starts_and_stop_needs_no_key_up() {
    let _g = alone();
    let mut d = FakeDesktop::new();
    let p = page(&mut d, 100_000.0);
    let t = Mutex::new(None);
    let (r, _, _) = go(cfg("cuộn liên tục"), &mut d, finished(), |c| {
        wait(c, true);
        ms_(600);
        let on = Instant::now();
        c.talk(true, true, "", false);
        ms_(250);
        c.talk_words("dừng");
        let word = Instant::now();
        wait(c, false);
        *t.lock().unwrap() = Some((on, word, Instant::now()));
    });
    let (on, word, end) = t.into_inner().unwrap().unwrap();
    assert!(ended_at_once(&p, on, 20), "held from the first sound");
    println!("held at once; ended {:.0} ms after the word", (end - word).as_secs_f64() * 1000.0);
    assert!(end - word < within(450, 10.0), "{:?}", end - word);
    assert_eq!(r.summary, "Stopped scrolling");
}

#[test]
fn a_presenter_who_talks_on_barely_disturbs_the_scroll() {
    let _g = alone();
    let mut d = FakeDesktop::new();
    let p = page(&mut d, 100_000.0);
    let span = Mutex::new(None);
    let (r, _, got) = go(cfg("cuộn liên tục"), &mut d, finished(), |c| {
        wait(c, true);
        ms_(400);
        let a = Instant::now();
        // Three sentences; the recognizer has the first words after 0.4 s.
        for s in ["như các bạn thấy ở đây", "doanh thu quý ba tăng mạnh", "và chúng ta sẽ dừng ở con số này một lát"] {
            c.talk(true, true, "", false);
            ms_(400);
            let words: Vec<&str> = s.split(' ').collect();
            for i in 1..=words.len() {
                c.talk_words(&words[..i].join(" "));
                ms_(200);
            }
            c.talk(false, true, s, false);
            ms_(300);
        }
        *span.lock().unwrap() = Some((a, Instant::now()));
        c.stop();
    });
    let (a, b) = span.into_inner().unwrap().unwrap();
    let share = travel(&p, a, b) / SPEED_TABLE[USUAL] as f64;
    println!("a talking presenter: the page moved {:.0}% of the way it would have", share * 100.0);
    // `turn_wheel` counts at most 50 ms of a late step.
    let can = (50.0 / (TICK.as_secs_f64() * 1000.0 + lag())).min(1.0);
    assert!(share > 0.55 * can, "{share}, and this machine can do {can}");
    assert_eq!(r.summary, "Stopped scrolling", "only the user's own stop ended it");
    assert!(got.is_empty());
}

#[test]
fn hands_free_noise_without_words_resumes() {
    let _g = alone();
    let mut d = FakeDesktop::new();
    let p = page(&mut d, 100_000.0);
    let t = Mutex::new(None);
    go(cfg("cuộn liên tục"), &mut d, finished(), |c| {
        wait(c, true);
        ms_(300);
        c.talk(true, true, "", false);
        let on = Instant::now();
        std::thread::sleep(within(1900, 15.0));
        *t.lock().unwrap() = Some((on, Instant::now()));
        c.stop();
    });
    let (on, end) = t.into_inner().unwrap().unwrap();
    assert!(still(&p, on + Duration::from_millis(20), on + Duration::from_millis(1150)));
    // Long enough for several turns, however late they come.
    assert!(speed(&p, end - within(300, 5.0), end) > 100.0, "on again after a second of nothing");
}

#[test]
fn the_talk_key_holds_until_the_words_are_in() {
    let _g = alone();
    // Steered; then a request of its own; then nothing at all.
    for (text, want, next) in [("nhanh hơn", "", None), ("mở Safari", "next request", Some("mở Safari")), ("", "Stopped scrolling", None)] {
        let mut d = FakeDesktop::new();
        let p = page(&mut d, 100_000.0);
        let v = Mutex::new((0.0, false));
        let (r, ev, _) = go(cfg("cuộn liên tục"), &mut d, finished(), |c| {
            wait(c, true);
            ms_(300);
            let on = Instant::now();
            c.talk(true, false, "", false);
            ms_(1500);
            let quiet = still(&p, on + Duration::from_millis(20), Instant::now());
            c.talk(false, false, text, false);
            std::thread::sleep(within(500, 10.0));
            let a = Instant::now();
            ms_(300);
            *v.lock().unwrap() = (speed(&p, a, Instant::now()), quiet);
            c.stop();
        });
        let (v, quiet) = v.into_inner().unwrap();
        assert!(quiet, "{text:?}: held as long as the key is");
        if want.is_empty() {
            assert!((v - 260.0).abs() < 30.0, "{text:?}: {v}");
        } else {
            assert_eq!(v, 0.0);
            assert!(r.summary.contains(want), "{text:?}: {}", r.summary);
        }
        let got = ev.iter().find_map(|(_, e)| if let Event::Glide { on: false, next } = e { Some(next.clone()) } else { None }).unwrap();
        assert_eq!(got.as_deref(), next, "{text:?}");
    }
}

#[test]
fn a_late_transcript_of_the_same_words_does_nothing_more() {
    let _g = alone();
    let mut d = FakeDesktop::new();
    let p = page(&mut d, 100_000.0);
    let v = Mutex::new(0.0);
    go(cfg("cuộn liên tục"), &mut d, finished(), |c| {
        wait(c, true);
        c.talk(true, false, "", false);
        ms_(200);
        c.talk(false, false, "nhanh hơn", true);
        ms_(300);
        c.say("Nhanh hơn.".into());
        ms_(400);
        let a = Instant::now();
        ms_(400);
        *v.lock().unwrap() = speed(&p, a, Instant::now());
        c.stop();
    });
    let v = v.into_inner().unwrap();
    assert!((v - 260.0).abs() < 25.0, "faster once, not twice: {v}");
}

#[test]
fn a_word_that_may_go_on_is_not_a_stop_yet() {
    let now = Instant::now();
    let t = |words: &str, ago: u64| Talk { since: Some(now - Duration::from_millis(600)), hands_free: true, words: words.into(), words_at: Some(now - Duration::from_millis(ago)), ended: None, also: None };
    assert_eq!(t("dừng", 50).decide(now), Do::Hold, "the next word may follow");
    assert_eq!(t("dừng", 320).decide(now), Do::Steer(Steer::Stop));
    assert_eq!(t("dừng chân ở Huế", 320).decide(now), Do::Run);
    let mut e = t("", 0);
    e.ended = Some((now, "hôm nay trời đẹp".into(), false));
    assert_eq!(e.decide(now), Do::Resume);
    e.hands_free = false;
    assert_eq!(e.decide(now), Do::Leave("hôm nay trời đẹp".into()));
}

// --- gates

#[test]
fn navigation_obeys_every_gate() {
    let _g = alone();
    for task in ["cuộn xuống", "cuộn liên tục", "cuối trang", "slide tiếp", "tìm giá trong trang", "tới phần Giá"] {
        // An excluded app.
        let mut d = FakeDesktop::new();
        let p = page(&mut d, 5000.0);
        d.front = "Keynote".into();
        let mut c = cfg(task);
        c.excluded_apps = vec!["Keynote".into()];
        let (r, ev, got) = go(c, &mut d, finished(), |_| {});
        assert_eq!(r.outcome, Outcome::Failed, "{task}: {}", r.summary);
        assert!(p.lock().unwrap().log.is_empty() && d.keys.is_empty() && got.is_empty(), "{task}");
        assert!(ev.iter().any(|(_, e)| matches!(e, Event::Refused { .. })), "{task}");
        // Dry run and Guide touch nothing.
        for mode in [Mode::DryRun, Mode::Guide] {
            let mut d = FakeDesktop::new();
            let p = page(&mut d, 5000.0);
            d.front = "Keynote".into();
            let mut c = cfg(task);
            c.mode = mode;
            go(c, &mut d, finished(), |_| {});
            assert!(p.lock().unwrap().log.is_empty() && d.keys.is_empty() && d.shown.is_empty(), "{task} {mode:?}");
        }
    }
}

#[test]
fn private_mode_scrolls_only_its_own_app() {
    let _g = alone();
    let mut d = FakeDesktop::new();
    let p = page(&mut d, 5000.0);
    let mut c = cfg("cuộn xuống");
    c.private_app = "Notes".into();
    let (r, _, _) = go(c.clone(), &mut d, finished(), |_| {});
    assert_eq!(r.outcome, Outcome::Failed, "{}", r.summary);
    assert!(p.lock().unwrap().log.is_empty());
}

#[test]
fn a_scroll_never_lands_on_oxidives_own_bar() {
    let _g = alone();
    let mut d = FakeDesktop::new();
    let p = page(&mut d, 5000.0);
    let m = mock_server(finished(), Duration::from_millis(1)).unwrap();
    let ctl = Control::new(Arc::new(Mutex::new(vec![[0.0, 0.0, 1000.0, 600.0]])));
    run_task(&cfg("cuộn xuống"), &Planner { url: m.url.clone(), key: None }, &mut d, &ctl, fast(), &|_| {});
    assert!(p.lock().unwrap().log.is_empty());
}

// --- slides

#[test]
fn slides_move_only_where_there_are_slides() {
    let _g = alone();
    for (task, key) in [("slide tiếp", "pagedown"), ("next slide", "pagedown"), ("slide trước", "pageup"), ("lùi lại một slide", "pageup")] {
        for app in ["Keynote", "Microsoft PowerPoint"] {
            for playing in [None, Some(false), Some(true)] {
                let mut d = FakeDesktop::new();
                d.front = app.into();
                d.slideshow = playing;
                let (_, _, got) = go(cfg(task), &mut d, finished(), |_| {});
                assert_eq!(d.keys, vec![key.to_string()], "{task} {app} {playing:?}");
                assert!(got.is_empty());
            }
        }
        // Not a slide app, and a browser on another page: no key at all.
        for (app, title) in [("Notes", ""), ("Google Chrome", "Tin tức")] {
            let mut d = FakeDesktop::new();
            d.front = app.into();
            d.title = title.into();
            let (r, _, _) = go(cfg(task), &mut d, finished(), |_| {});
            assert!(d.keys.is_empty(), "{task} {app}");
            assert_eq!(r.summary, "the planner did it");
        }
    }
}

#[test]
fn a_slide_number_is_typed_only_in_a_running_show() {
    let _g = alone();
    for (playing, typed) in [(Some(true), true), (Some(false), false), (None, false)] {
        for (task, keys) in [("tới slide 12", vec!["1", "2", "return"]), ("slide đầu", vec!["home"]), ("last slide", vec!["end"])] {
            let mut d = FakeDesktop::new();
            d.front = "Keynote".into();
            d.slideshow = playing;
            let (r, _, _) = go(cfg(task), &mut d, finished(), |_| {});
            if typed {
                assert_eq!(d.keys, keys, "{task}");
            } else {
                assert!(d.keys.is_empty(), "{task} {playing:?}: nothing is typed into the editor");
                assert_eq!(r.summary, "the planner did it");
            }
        }
    }
}

#[test]
fn next_after_a_slide_is_the_next_slide() {
    let _g = alone();
    let mut d = FakeDesktop::new();
    d.front = "Keynote".into();
    for t in ["slide tiếp", "tiếp", "tiếp theo", "slide trước", "nữa"] {
        go(cfg(t), &mut d, finished(), |_| {});
    }
    assert_eq!(d.keys, ["pagedown", "pagedown", "pagedown", "pageup", "pageup"]);
}

#[test]
fn asking_before_every_action_covers_slides() {
    let _g = alone();
    let mut d = FakeDesktop::new();
    d.front = "Keynote".into();
    let mut c = cfg("slide tiếp");
    c.confirm_all = true;
    go(c, &mut d, finished(), |ctl| {
        for _ in 0..40 {
            ms_(20);
            ctl.answer_hold(false);
        }
    });
    assert!(d.keys.is_empty());
}

// --- parts, ends, words, without the Chrome link

#[test]
fn a_named_part_is_shown_or_handed_over() {
    let _g = alone();
    let part = |t: &str, y: f64| Part { text: t.into(), kind: "heading".into(), y };
    let mut d = FakeDesktop::new();
    page(&mut d, 5000.0);
    d.headings = vec![part("Giới thiệu", 0.0), part("2. Bảng giá", 900.0), part("Liên hệ", 2000.0)];
    let (r, _, got) = go(cfg("nhảy đến phần bảng giá"), &mut d, finished(), |_| {});
    assert_eq!(d.shown, vec![1], "{}", r.summary);
    assert!(got.is_empty());
    let (r, _, _) = go(cfg("tới mục tuyển dụng"), &mut d, finished(), |_| {});
    assert_eq!(d.shown, vec![1], "no guess");
    assert_eq!(r.summary, "the planner did it");
}

#[test]
fn the_ends_of_a_page() {
    let _g = alone();
    for bar in [true, false] {
        let mut d = FakeDesktop::new();
        let p = page(&mut d, 5000.0);
        p.lock().unwrap().bar = bar;
        go(cfg("xuống cuối trang"), &mut d, finished(), |_| {});
        assert_eq!(p.lock().unwrap().pos, 4400.0, "bar {bar}");
        go(cfg("lên đầu trang"), &mut d, finished(), |_| {});
        assert_eq!(p.lock().unwrap().pos, 0.0, "bar {bar}");
        let (r, _, _) = go(cfg("giữa trang"), &mut d, finished(), |_| {});
        if bar {
            assert_eq!(p.lock().unwrap().pos, 2200.0);
        } else {
            assert_eq!(r.summary, "the planner did it", "the middle cannot be known");
        }
        assert!(d.keys.is_empty());
    }
}

#[test]
fn a_page_number_is_a_slide_only_in_a_slide_app() {
    let _g = alone();
    for (app, words, keys) in [("Keynote", "trang tiếp theo", vec!["pagedown"]), ("Google Chrome", "trang tiếp theo", vec![]), ("Google Chrome", "đi đến trang 5", vec![]), ("Preview", "next page", vec![])] {
        let mut d = FakeDesktop::new();
        d.front = app.into();
        let (r, _, _) = go(cfg(words), &mut d, finished(), |_| {});
        assert_eq!(d.keys, keys, "{app}: {words}");
        assert_eq!(r.summary == "the planner did it", keys.is_empty());
    }
}

#[test]
fn find_types_only_into_a_find_field() {
    let _g = alone();
    let mut d = FakeDesktop::new();
    page(&mut d, 5000.0);
    d.front = "Safari".into();
    d.find_role = Some("AXTextField".into());
    let (r, _, got) = go(cfg("tìm chữ bảo hành"), &mut d, finished(), |_| {});
    assert_eq!((d.keys.clone(), d.typed.clone()), (vec!["cmd+f".to_string()], vec!["bảo hành".to_string()]), "{}", r.summary);
    assert!(got.is_empty());
    go(cfg("kết quả tiếp"), &mut d, finished(), |_| {});
    assert_eq!(d.keys.last().unwrap(), "cmd+g");
    // Return only when the bar counts matches and stands at none of them.
    for (count, keys, said) in [((0, 3), 2, "“bảo hành”: match 1 of 3"), ((2, 3), 1, "“bảo hành”: match 2 of 3")] {
        let mut d = FakeDesktop::new();
        d.front = "Safari".into();
        d.find_role = Some("AXTextField".into());
        d.find_count = Some(count);
        let (r, _, _) = go(cfg("tìm chữ bảo hành"), &mut d, finished(), |_| {});
        assert_eq!((d.keys.len(), r.summary.as_str()), (keys, said));
    }
    // Asked again after scrolling away: the page goes back to the match.
    let mut d = FakeDesktop::new();
    d.front = "Safari".into();
    d.find_role = Some("AXTextField".into());
    d.typed.push("bảo hành".into());
    go(cfg("tìm chữ bảo hành"), &mut d, finished(), |_| {});
    assert_eq!(d.keys, ["cmd+f", "cmd+g", "cmd+shift+g"]);
    // No field took the keyboard: nothing is typed.
    let mut d = FakeDesktop::new();
    d.front = "Safari".into();
    d.focused_role = "AXWebArea".into();
    let (r, _, _) = go(cfg("tìm chữ bảo hành"), &mut d, finished(), |_| {});
    assert!(d.typed.is_empty());
    assert_eq!(r.summary, "the planner did it");
    // An app whose Cmd+F is unknown.
    let mut d = FakeDesktop::new();
    d.front = "Notes".into();
    go(cfg("tìm chữ bảo hành"), &mut d, finished(), |_| {});
    assert!(d.keys.is_empty());
}

// --- a spoken request

fn spoken(d: &mut FakeDesktop, partial: &'static str, last: Option<(&'static str, u64)>) -> (Receipt, Vec<(Instant, Event)>, Vec<Value>) {
    spoken_as(cfg("(spoken task)"), d, partial, last)
}

fn spoken_as(mut c: TaskConfig, d: &mut FakeDesktop, partial: &'static str, last: Option<(&'static str, u64)>) -> (Receipt, Vec<(Instant, Event)>, Vec<Value>) {
    c.spoken = true;
    c.local_words = true;
    use base64::Engine as _;
    let loud: Vec<u8> = (0..1600i16).flat_map(|i| (if i % 2 == 0 { 9000i16 } else { -9000 }).to_le_bytes()).collect();
    let loud = base64::engine::general_purpose::STANDARD.encode(loud);
    // What the planner writes down of the same words.
    let words = last.map_or(partial, |l| l.0);
    let mut script = finished();
    script.insert(0, Turn::Heard(if words.is_empty() { "mở giúp mình trang báo" } else { words }.into()));
    go(c, d, script, move |ctl| {
        for _ in 0..8 {
            ctl.push_audio(loud.clone());
            ms_(40);
        }
        ctl.set_partial(partial);
        ms_(60);
        ctl.end_audio();
        let up = Instant::now();
        if let Some((w, after)) = last {
            ms_(after);
            ctl.set_final(w);
            // How long Oxidive waits for them, from what it had heard so far.
            let waits = if partial.is_empty() { 400 } else { 250 };
            LATE.fetch_or(up.elapsed() >= Duration::from_millis(waits - 25), Ordering::SeqCst);
        }
    })
}

/// The last words of a spoken request came later than the test meant them to:
/// a busy machine (CI) wakes a sleeping thread late.
static LATE: AtomicBool = AtomicBool::new(false);

/// A test about words that come in time needs them in time. When this machine
/// was too slow for that the scene is set once more, from the start; what it
/// must show stays the same.
fn in_time<T>(mut scene: impl FnMut() -> T) -> T {
    for _ in 0..20 {
        LATE.store(false, Ordering::SeqCst);
        let seen = scene();
        if !LATE.load(Ordering::SeqCst) {
            return seen;
        }
    }
    panic!("the words came late 20 times in a row");
}

/// Whether the planner was told that the words are over, so that it may act.
fn planner_heard(got: &[Value]) -> bool {
    got.iter().any(|v| v["realtimeInput"].get("audioStreamEnd").is_some() || v["realtimeInput"].get("activityEnd").is_some())
}

#[test]
fn a_spoken_scroll_runs_here_and_only_once() {
    let _g = alone();
    let (p, (r, _, got)) = in_time(|| {
        let mut d = FakeDesktop::new();
        (page(&mut d, 5000.0), spoken(&mut d, "cuộn", Some(("Cuộn xuống.", 120))))
    });
    assert_eq!(p.lock().unwrap().pos, 480.0, "{}", r.summary);
    assert!(!planner_heard(&got), "the planner never hears the end, so it cannot act too");
    // The recognizer's last words never came: what it had is settled.
    let mut d = FakeDesktop::new();
    let p = page(&mut d, 5000.0);
    let (_, _, got) = spoken(&mut d, "cuộn xuống", None);
    assert_eq!(p.lock().unwrap().pos, 480.0);
    assert!(!planner_heard(&got));
}

#[test]
fn a_spoken_undo_is_pressed_here_and_only_once() {
    let _g = alone();
    for (partial, last) in [("hoàn", Some(("Hoàn tác.", 120))), ("undo", None), ("", Some(("undo please", 200)))] {
        let (d, (r, _, got)) = in_time(|| {
            let mut d = FakeDesktop::new();
            let seen = spoken(&mut d, partial, last);
            (d, seen)
        });
        assert_eq!(d.keys, ["cmd+z"], "{partial}: {}", r.summary);
        assert!(!planner_heard(&got), "{partial}: the planner cannot undo again");
    }
    for last in ["hoàn tác rồi lưu lại", "đừng hoàn tác", "hoàn tất đơn hàng này", "ừ"] {
        let mut d = FakeDesktop::new();
        let (r, _, got) = spoken(&mut d, "hoàn", Some((last, 100)));
        assert!(d.keys.is_empty() && planner_heard(&got), "{last}: {}", r.summary);
    }
}

/// "Hoàn tất" said alone may be a misheard "hoàn tác": nothing is pressed,
/// the planner is not asked, and the app asks. "Ừ" then answers it, but not
/// from the open microphone.
#[test]
fn a_spoken_hoan_tat_asks_whether_to_undo() {
    let _g = alone();
    for words in ["Hoàn tất.", "Hoàn tất bước trước"] {
        let (d, (r, ev, got)) = in_time(|| {
            let mut d = FakeDesktop::new();
            let seen = spoken(&mut d, "hoàn", Some((words, 100)));
            (d, seen)
        });
        assert!(d.keys.is_empty() && !planner_heard(&got), "{words}: {}", r.summary);
        assert!(ev.iter().any(|(_, e)| matches!(e, Event::MaybeUndo { .. })), "{words}");
    }
    for (hands_free, keys) in [(false, 1), (true, 0)] {
        for yes in ["Ừ.", "đúng rồi", "Yes"] {
            let d = in_time(|| {
                let mut c = cfg("(spoken task)");
                (c.undo_asked, c.hands_free) = (true, hands_free);
                let mut d = FakeDesktop::new();
                spoken_as(c, &mut d, "", Some((yes, 100)));
                d
            });
            assert_eq!(d.keys.len(), keys, "{yes}, hands-free {hands_free}");
        }
    }
}

/// Right after work on files, "hoàn tác" puts the files back, said or typed,
/// and presses nothing. Without such work it is Cmd+Z as before.
#[test]
fn undo_after_files_puts_the_files_back() {
    use crate::protocol::UndoStep;
    let _g = alone();
    let home = crate::engine::tests::files_home("undo");
    let dir = home.join("Documents");
    std::fs::create_dir_all(dir.join("Archive")).unwrap();
    let (was, now) = (dir.join("a.txt"), dir.join("Archive/a.txt"));
    let after = |task: &str, asked: bool, hands_free: bool| {
        let _ = std::fs::remove_file(&was);
        std::fs::write(&now, "a").unwrap();
        let mut c = cfg(task);
        c.last_files = vec![UndoStep::MoveBack { from: was.display().to_string(), to: now.display().to_string() }];
        (c.undo_asked, c.hands_free) = (asked, hands_free);
        c
    };
    for (words, asked) in [("Hoàn tác.", false), ("quay lại bước trước", false), ("Undo", false), ("Ừ.", true)] {
        let (d, (r, _, got)) = in_time(|| {
            let mut d = FakeDesktop::new();
            d.home = Some(home.clone());
            let seen = spoken_as(after("(spoken task)", asked, false), &mut d, "", Some((words, 100)));
            (d, seen)
        });
        assert!(was.exists() && !now.exists(), "{words}: {}", r.summary);
        assert!(d.keys.is_empty() && !planner_heard(&got) && r.outcome == Outcome::Done, "{words}");
    }
    for words in ["hoàn tác", "Undo", "quay lại bước trước", "hoàn tác đi"] {
        let mut d = FakeDesktop::new();
        d.home = Some(home.clone());
        let (r, _, _) = go(after(words, false, false), &mut d, finished(), |_| {});
        assert!(was.exists() && d.keys.is_empty() && r.actions == 1, "{words}: {}", r.summary);
    }
    // A while later it asks, said or typed, and hands-free too. A no presses
    // nothing and counts as no action, so that the undo is still there.
    for (spoken_, hands_free, yes) in [(false, false, true), (false, false, false), (true, false, true), (true, true, true), (true, true, false)] {
        ANSWER.store(yes, Ordering::SeqCst);
        let (d, (r, ev, _)) = in_time(|| {
            let mut c = after(if spoken_ { "(spoken task)" } else { "hoàn tác" }, false, hands_free);
            c.last_files_old = true;
            let mut d = FakeDesktop::new();
            d.home = Some(home.clone());
            let seen = if spoken_ { spoken_as(c, &mut d, "", Some(("Hoàn tác.", 100))) } else { go(c, &mut d, finished(), |_| {}) };
            (d, seen)
        });
        let what = format!("spoken {spoken_}, hands-free {hands_free}, {yes}: {}", r.summary);
        let cards: Vec<_> = ev.iter().filter_map(|(_, e)| if let Event::Hold { kind, text, .. } = e { Some((kind.as_str(), text)) } else { None }).collect();
        assert_eq!(cards.len(), 1, "{what}");
        assert!(cards[0].0 == "confirm_unchecked" && cards[0].1.contains("1 "), "{cards:?}");
        assert!(d.keys.is_empty() && was.exists() == yes && now.exists() != yes, "{what}");
        assert_eq!(r.actions, usize::from(yes), "{what}");
    }
    // Moved on by the user since: said so, and still no key.
    let c = after("hoàn tác", false, false);
    std::fs::remove_file(&now).unwrap();
    let mut d = FakeDesktop::new();
    d.home = Some(home.clone());
    let (r, _, _) = go(c, &mut d, finished(), |_| {});
    assert!(r.outcome == Outcome::Failed && d.keys.is_empty(), "{}", r.summary);
    // "Hoàn tất" only asks, "ừ" from the open microphone is no answer, and a
    // dry run or other words leave the files alone.
    for (words, asked, hands_free) in [("Hoàn tất.", false, false), ("Ừ.", true, true), ("đừng hoàn tác", false, false)] {
        let mut d = FakeDesktop::new();
        d.home = Some(home.clone());
        spoken_as(after("(spoken task)", asked, hands_free), &mut d, "", Some((words, 100)));
        assert!(now.exists() && !was.exists(), "{words}");
    }
    let mut c = after("hoàn tác", false, false);
    c.mode = Mode::DryRun;
    go(c, &mut FakeDesktop::new(), finished(), |_| {});
    assert!(now.exists() && !was.exists());
    let mut d = FakeDesktop::new();
    d.home = Some(home.clone());
    go(cfg("hoàn tác"), &mut d, finished(), |_| {});
    assert_eq!(d.keys, ["cmd+z"]);
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn other_spoken_words_go_to_the_planner_alone() {
    let _g = alone();
    for (partial, last) in [("mở", Some(("mở Safari", 100))), ("cuộn xuống", Some(("cuộn xuống rồi bấm nút Mua", 100))), ("", None)] {
        let mut d = FakeDesktop::new();
        let p = page(&mut d, 5000.0);
        let (r, _, got) = spoken(&mut d, partial, last);
        assert_eq!(p.lock().unwrap().log.len(), 0, "{partial}");
        assert!(planner_heard(&got), "{partial}: {}", r.summary);
        assert_eq!(r.summary, "the planner did it");
    }
}

#[test]
fn a_spoken_jump_nothing_matches_is_handed_over() {
    let _g = alone();
    let mut d = FakeDesktop::new();
    page(&mut d, 5000.0);
    let (r, _, got) = spoken(&mut d, "tới phần tuyển dụng", Some(("tới phần tuyển dụng", 50)));
    assert!(planner_heard(&got));
    assert_eq!(r.summary, "the planner did it");
    assert!(d.shown.is_empty());
}

#[test]
fn english_words_count_only_when_the_others_are_no_command() {
    let c = Control::new(Default::default());
    assert_eq!(also_words(&c, "rau dao"), None);
    c.set_also("Scroll down", true);
    assert_eq!(also_words(&c, "rau dao").as_deref(), Some("Scroll down"));
    assert_eq!(also_words(&c, "tôi muốn đọc thêm về cách cài đặt"), None);
    c.set_also("Go soon", true);
    assert_eq!(also_words(&c, "rau dao"), None);
    // Asked, and never answered.
    c.set_also("", false);
    assert_eq!(also_words(&c, "rau dao"), None);
    c.talk(true, true, "", false);
    c.set_also("Stop", true);
    let said = |c: &Control| c.talk.lock().unwrap().decide(Instant::now());
    assert_eq!(said(&c), Do::Hold);
    c.set_also("", false);
    c.talk(false, true, "tốt", false);
    assert_eq!(said(&c), Do::Hold);
    c.set_also("Stop", true);
    assert_eq!(said(&c), Do::Steer(Steer::Stop));
    c.talk(true, true, "", false);
    c.set_also("Stop", true);
    c.talk(false, true, "phần này nói về cách chúng ta làm", false);
    assert_ne!(said(&c), Do::Steer(Steer::Stop));
}
