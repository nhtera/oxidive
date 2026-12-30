//! What the background browser says of pages that draw what is on them,
//! against a headless Chrome with a profile of its own. Local pages only.
//! Ignored by default (needs Chrome; set CHROME to its path outside macOS):
//! `cargo test -p oxidive-core --test drawn_page -- --ignored --nocapture`
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use oxidive_core::browser_lane::BrowserDesktop;
use oxidive_core::desktop::Desktop;

const DRAW: &str = "<canvas id=c width=600 height=300 style='display:block'></canvas><script>const g=c.getContext('2d');g.fillStyle='#15c';g.fillRect(50,50,300,100)</script>";

/// (page, whether it gives no text at all, whether (150, 100) is only drawn, html)
const PAGES: [(&str, bool, bool, &str); 12] = [
    ("all_drawn", true, true, DRAW),
    ("heading", false, true, "HEAD<h1 style='position:absolute;top:320px'>Parcel office</h1>"),
    ("plain_text", false, true, "HEAD<div style='position:absolute;top:320px'>Parcel office</div>"),
    ("button", false, false, "<button style='width:400px;height:200px'>Send</button>"),
    ("div_button", false, false, "<div style='width:400px;height:200px'>Send</div>"),
    ("icon", false, false, "<p>Mail</p><img width=48 height=48 style='position:absolute;left:130px;top:80px' src='data:image/gif;base64,R0lGODlhAQABAAAAACw='>"),
    ("picture", false, true, "<p>Mail</p><img width=300 height=150 style='position:absolute;left:50px;top:50px' src='data:image/gif;base64,R0lGODlhAQABAAAAACw='>"),
    ("named_picture", false, false, "<p>Mail</p><img alt='Send' width=300 height=150 style='position:absolute;left:50px;top:50px' src='data:image/gif;base64,R0lGODlhAQABAAAAACw='>"),
    ("picture_in_button", false, false, "<button aria-label='Send' style='position:absolute;left:0;top:0'><img width=300 height=150 src='data:image/gif;base64,R0lGODlhAQABAAAAACw='></button>"),
    ("frame", false, true, "<p>Shop</p><iframe style='position:absolute;left:0;top:40px' width=400 height=200 srcdoc='<button>Pay</button>'></iframe>"),
    ("hidden_text", true, true, "HEAD<p style='visibility:hidden'>Parcel office</p>"),
    ("text_out_of_view", true, true, "HEAD<p style='position:absolute;top:3000px'>Parcel office</p>"),
];

#[test]
#[ignore = "needs Chrome"]
fn a_page_that_only_draws_is_told_apart() {
    let chrome = std::env::var("CHROME").unwrap_or_else(|_| "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome".into());
    let dir = std::env::temp_dir().join(format!("oxidive-drawn-page-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut child = Command::new(chrome)
        .args(["--headless=new", "--no-first-run", "--use-mock-keychain", "--remote-debugging-port=0", "--window-size=1200,900"])
        .arg(format!("--user-data-dir={}", dir.display()))
        .arg("about:blank")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let t = Instant::now();
    let at = loop {
        if let Ok(s) = std::fs::read_to_string(dir.join("DevToolsActivePort"))
            && let [port, path, ..] = s.lines().collect::<Vec<_>>()[..]
        {
            break format!("ws://127.0.0.1:{port}{path}");
        }
        if t.elapsed() > Duration::from_secs(20) {
            let _ = child.kill();
            panic!("Chrome did not start");
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    let mut d = BrowserDesktop::attach(&at, 1200, 900).unwrap();
    let mut wrong = Vec::new();
    for (name, unread, drawn, html) in PAGES {
        let f = dir.join(format!("{name}.html"));
        std::fs::write(&f, format!("<!doctype html><meta charset=utf-8><title>Parcels</title><style>body{{margin:0}}</style>{}", html.replace("HEAD", DRAW))).unwrap();
        d.open_url(&format!("file://{}", f.display())).unwrap();
        std::thread::sleep(Duration::from_millis(200));
        let t = Instant::now();
        let got = (d.page_unread(), d.drawn_at(150.0, 100.0));
        println!("{name}: {got:?} in {} ms", t.elapsed().as_millis());
        if got != (unread, drawn) {
            wrong.push(format!("{name}: got {got:?}, want {:?}", (unread, drawn)));
        }
    }
    // The words of a drawn button are read from the picture, on macOS.
    #[cfg(target_os = "macos")]
    {
        let f = dir.join("word.html");
        std::fs::write(&f, format!("<!doctype html><style>body{{margin:0}}</style>{}", DRAW.replace("</script>", ";g.fillStyle='#fff';g.font='600 28px Helvetica';g.fillText('Send note',120,110)</script>"))).unwrap();
        d.open_url(&format!("file://{}", f.display())).unwrap();
        std::thread::sleep(Duration::from_millis(200));
        let picture = d.grab().unwrap();
        let lines = d.picture_lines(&picture, [40.0, 60.0, 320.0, 80.0]);
        println!("read: {lines:?}");
        if !lines.iter().any(|(r, t)| t.contains("Send note") && (r[0] - 120.0).abs() < 12.0 && (r[1] - 90.0).abs() < 14.0) {
            wrong.push(format!("read {lines:?}"));
        }
    }
    drop(d);
    let _ = child.kill();
    let _ = child.wait();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(wrong.is_empty(), "{wrong:#?}");
}
