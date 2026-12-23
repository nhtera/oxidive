//! Voice navigation over the Chrome link, against a headless Chrome with a
//! profile of its own. Ignored by default (needs Chrome):
//! `cargo test -p oxidive-core --test page_nav -- --ignored --nocapture`
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use oxidive_core::chrome::Cdp;
use oxidive_core::nav::Edge;
use oxidive_core::page_nav;
use serde_json::{Value, json};

struct Browser {
    child: Child,
    dir: PathBuf,
    cdp: Cdp,
}

impl Browser {
    fn open(name: &str) -> Self {
        let chrome = std::env::var("CHROME").unwrap_or_else(|_| "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome".into());
        let dir = std::env::temp_dir().join(format!("oxidive-page-nav-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let child = Command::new(chrome)
            .args(std::env::var("CHROME_ARGS").unwrap_or_default().split_whitespace())
            .args(["--headless=new", "--no-first-run", "--mute-audio", "--use-mock-keychain", "--remote-debugging-port=0", "--window-size=1200,900"])
            .arg(format!("--user-data-dir={}", dir.display()))
            .arg("about:blank")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let t = Instant::now();
        let at = loop {
            if let Ok(s) = std::fs::read_to_string(dir.join("DevToolsActivePort")) {
                let l: Vec<&str> = s.lines().collect();
                if l.len() >= 2 {
                    break format!("ws://127.0.0.1:{}{}", l[0], l[1]);
                }
            }
            assert!(t.elapsed() < Duration::from_secs(20), "Chrome did not start");
            std::thread::sleep(Duration::from_millis(50));
        };
        let cdp = Cdp::connect(&at).unwrap();
        Self { child, dir, cdp }
    }

    fn page(&mut self, url: &str) -> String {
        let r = self.cdp.send("Target.createTarget", json!({"url": url}), None, Duration::from_secs(20)).unwrap();
        let id = r["targetId"].as_str().unwrap().to_string();
        let t = Instant::now();
        while t.elapsed() < Duration::from_secs(20) {
            if self.cdp.evaluate(&id, "document.readyState === 'complete' && location.href !== 'about:blank'").is_ok_and(|v| v == true) {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        id
    }

    fn html(&mut self, name: &str, body: &str) -> String {
        let f = self.dir.join(format!("{name}.html"));
        std::fs::write(&f, format!("<!doctype html><meta charset=utf-8><title>{name}</title><style>body{{margin:0;font:16px/1.5 sans-serif}}p{{margin:0 0 16px}}</style>{body}")).unwrap();
        self.page(&format!("file://{}", f.display()))
    }

    fn js(&mut self, page: &str, expr: &str) -> Value {
        self.cdp.evaluate(page, expr).unwrap()
    }

    /// Where the title now stands and whether it can be read there: the
    /// point in its middle belongs to it and is not under a header.
    fn seen(&mut self, page: &str, find: &str) -> (bool, i64) {
        let v = self.js(
            page,
            &format!("(() => {{ const e = {find}; const r = e.getBoundingClientRect(); const h = document.elementFromPoint(r.left + Math.min(8, r.width / 2), r.top + Math.min(8, r.height / 2)); return [!!h && (h === e || e.contains(h) || h.contains(e)) && r.top >= 0 && r.top < innerHeight, Math.round(r.top)]; }})()"),
        );
        (v[0] == true, v[1].as_i64().unwrap_or(-1))
    }
}

impl Drop for Browser {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn filler(n: usize) -> String {
    (0..n).map(|i| format!("<p>Đoạn văn số {i} chỉ để trang dài ra, không có gì đáng chú ý ở đây.</p>")).collect()
}

fn heading(id: &str) -> String {
    format!("document.getElementById('{id}')")
}

#[test]
#[ignore = "needs Chrome"]
fn jump_and_find_on_pages_of_every_shape() {
    let mut b = Browser::open("shapes");
    let f = filler(40);

    // 1. A plain page, Vietnamese titles, with and without marks.
    let p = b.html("plain", &format!("<h1 id=a>Giới thiệu</h1>{f}<h2 id=b>Bảng giá</h2>{f}<h2 id=c>Câu hỏi thường gặp</h2>{f}<p id=w>Chế độ <b>bảo</b> hành 24 tháng.</p>{f}<h2 id=d>Đánh giá</h2>{f}"));
    for (say, id) in [("bảng giá", "b"), ("bang gia", "b"), ("câu hỏi thường gặp", "c"), ("đánh giá", "d"), ("danh gia", "d"), ("thường gặp", "c")] {
        let (title, _) = page_nav::section(&mut b.cdp, &p, say, say).unwrap().unwrap_or_else(|| panic!("{say}: not found"));
        let (ok, top) = b.seen(&p, &heading(id));
        assert!(ok && top < 60, "{say}: {title} at {top}");
    }
    let at = b.js(&p, "scrollY");
    for no in ["giá", "tuyển dụng", "bảng"] {
        let r = page_nav::section(&mut b.cdp, &p, no, no).unwrap();
        if no != "bảng" {
            assert!(r.is_none(), "{no}: {r:?}");
            assert_eq!(b.js(&p, "scrollY"), at, "{no}: nothing moves when it is not sure");
        }
    }
    // Words across an inline element; then the ends and one screen.
    let v = page_nav::find(&mut b.cdp, &p, "bảo hành", 0).unwrap().unwrap();
    assert_eq!((v["count"].as_i64(), v["text"].as_str()), (Some(1), Some("bảo hành")), "{v}");
    assert!(b.seen(&p, &heading("w")).0);
    assert_eq!(b.js(&p, "CSS.highlights.has('oxidive-find')"), true);
    assert!(page_nav::find(&mut b.cdp, &p, "không hề có", 0).unwrap().is_none());
    page_nav::edge(&mut b.cdp, &p, Edge::Bottom).unwrap().unwrap();
    assert_eq!(b.js(&p, "Math.abs(scrollY + innerHeight - document.documentElement.scrollHeight) < 2"), true);
    page_nav::edge(&mut b.cdp, &p, Edge::Middle).unwrap().unwrap();
    assert_eq!(b.js(&p, "Math.abs(scrollY - (document.documentElement.scrollHeight - innerHeight) / 2) < 2"), true);
    page_nav::edge(&mut b.cdp, &p, Edge::Top).unwrap().unwrap();
    assert_eq!(b.js(&p, "scrollY"), 0);
    let v = page_nav::page(&mut b.cdp, &p, 0.8).unwrap().unwrap();
    let share = v["y"].as_f64().unwrap() / b.js(&p, "innerHeight").as_f64().unwrap();
    println!("one screen: {v}, {share:.2} of the view");
    assert!((share - 0.8).abs() < 0.02);

    // 2. A long documentation page with a menu that repeats every title.
    let mut menu = String::new();
    let mut body = String::new();
    for i in 1..=60 {
        menu += &format!("<li><a href='#s{i}'>Chapter topic {i}</a></li>");
        body += &format!("<h2 id=s{i}>{i}. Chapter topic {i}<a href='#s{i}'>¶</a></h2>{}<h3 id=e{i}>Example</h3>{}", filler(6), filler(4));
    }
    let p = b.html("docs", &format!("<nav style='position:fixed;left:0;top:0;bottom:0;width:240px;overflow:auto'><ul>{menu}</ul></nav><main style='margin-left:260px'>{body}</main>"));
    let t = Instant::now();
    page_nav::section(&mut b.cdp, &p, "chapter topic 37", "chapter topic 37").unwrap().unwrap();
    println!("a jump on a page of 120 titles: {} ms", t.elapsed().as_millis());
    let (ok, top) = b.seen(&p, &heading("s37"));
    assert!(ok && top < 60, "{top}");
    page_nav::section(&mut b.cdp, &p, "42", "phần 42").unwrap().unwrap();
    assert!(b.seen(&p, &heading("s42")).0);

    // 3. Repeated titles: the next one each time, then around.
    for want in ["e42", "e43", "e44"] {
        page_nav::section(&mut b.cdp, &p, "example", "example").unwrap().unwrap();
        let (ok, top) = b.seen(&p, &heading(want));
        assert!(ok && top < 60, "{want}: {top}");
    }

    // 4. A sticky header must not cover the title or the match.
    let p = b.html("sticky", &format!("<header style='position:sticky;top:0;height:90px;background:#ddd;z-index:9'>Menu</header>{f}<h2 id=b>Liên hệ</h2>{f}<p id=w>Gọi tổng đài miễn phí.</p>{f}"));
    page_nav::section(&mut b.cdp, &p, "lien he", "lien he").unwrap().unwrap();
    let (ok, top) = b.seen(&p, &heading("b"));
    assert!(ok && (90..150).contains(&top), "under the header: {top}");
    page_nav::find(&mut b.cdp, &p, "tổng đài", 0).unwrap().unwrap();
    assert!(b.seen(&p, &heading("w")).0);
    page_nav::edge(&mut b.cdp, &p, Edge::Top).unwrap();
    let v = page_nav::page(&mut b.cdp, &p, 0.8).unwrap().unwrap();
    assert!(v["y"].as_f64().unwrap() < 0.8 * (v["view"].as_f64().unwrap() + 1.0), "the header is not counted: {v}");

    // 5. An app-like page: the document stands still, a box scrolls.
    let p = b.html("box", &format!("<style>html,body{{height:100%;overflow:hidden}}</style><div style='display:flex;height:100%'><div id=side style='width:220px;overflow:auto'>{f}</div><div id=box style='flex:1;overflow:auto'>{f}<h2 id=b>Cài đặt</h2>{f}<p id=w>Từ khoá hiếm gặp.</p>{f}</div></div>"));
    page_nav::section(&mut b.cdp, &p, "cài đặt", "mục cài đặt").unwrap().unwrap();
    let (ok, top) = b.seen(&p, &heading("b"));
    assert!(ok && top < 60, "{top}");
    page_nav::find(&mut b.cdp, &p, "tu khoa hiem", 0).unwrap().unwrap();
    assert!(b.seen(&p, &heading("w")).0);
    page_nav::edge(&mut b.cdp, &p, Edge::Bottom).unwrap().unwrap();
    assert_eq!(b.js(&p, "(b => Math.abs(b.scrollTop + b.clientHeight - b.scrollHeight) < 2)(document.getElementById('box')) && document.getElementById('side').scrollTop === 0"), true);

    // 6. Many matches: marks before look-alikes, next, previous, around;
    //    hidden words, scripts and form fields are not on the page.
    let p = b.html("words", &format!("<script>var x='giá'</script><p style='display:none'>giá</p><textarea>giá</textarea><p>già và gia đình</p>{f}<p id=m1>Giá một</p>{f}<p id=m2>GIÁ hai</p>{f}<p id=m3>giá ba, giám đốc</p>{f}<p>chạy <br>nhanh</p>"));
    let mut got = Vec::new();
    for step in [0, 1, 1, 1, -1] {
        let v = page_nav::find(&mut b.cdp, &p, "giá", step).unwrap().unwrap();
        assert_eq!(v["count"], 3, "{v}");
        got.push(v["index"].as_i64().unwrap());
        assert!(b.seen(&p, &heading(&format!("m{}", v["index"]))).0, "{v}");
    }
    assert_eq!(got, [1, 2, 3, 1, 3]);
    assert_eq!(b.js(&p, "document.querySelector('textarea').value + getSelection().toString()"), "giá", "nothing was typed or selected");

    // 7. Inside an open shadow root, and a page that scrolls smoothly.
    let p = b.html("shadow", &format!("<style>html{{scroll-behavior:smooth}}</style>{f}<div id=host></div>{f}<script>document.getElementById('host').attachShadow({{mode:'open'}}).innerHTML='<h2>Thông số kỹ thuật</h2><p>pin dùng 18 giờ</p>'</script>"));
    page_nav::section(&mut b.cdp, &p, "thông số kỹ thuật", "thông số kỹ thuật").unwrap().unwrap();
    assert!(b.seen(&p, "document.getElementById('host')").1 < 60);
    assert!(page_nav::find(&mut b.cdp, &p, "18 giờ", 0).unwrap().is_some());
    assert_eq!(page_nav::slides(&mut b.cdp, &p).unwrap(), None);
}

/// Pages on the web, read only. Set by hand: they change, and a site may
/// refuse automated visits (en.wikipedia.org answered "Too many requests").
#[test]
#[ignore = "needs Chrome and the network"]
fn jump_and_find_on_real_pages() {
    let mut b = Browser::open("real");
    let mut bad = Vec::new();
    for (url, section, words) in [
        ("https://vi.wikipedia.org/wiki/H%C3%A0_N%E1%BB%99i", "khí hậu", "sông Hồng"),
        ("https://www.rfc-editor.org/rfc/rfc9110.html", "content negotiation", "idempotent"),
        ("https://developer.mozilla.org/en-US/docs/Web/CSS/position", "sticky positioning", "containing block"),
        ("https://react.dev/reference/react/useState", "troubleshooting", "initializer function"),
        ("https://doc.rust-lang.org/book/ch04-01-what-is-ownership.html", "the string type", "stack"),
        ("https://docs.python.org/3/library/json.html", "standard compliance and interoperability", "separators"),
        ("https://github.com/rust-lang/rust", "installing from source", "license"),
    ] {
        let p = b.page(url);
        std::thread::sleep(Duration::from_millis(1500));
        println!("{}", b.js(&p, "document.title + ' ' + document.querySelectorAll('*').length + ' ' + location.href"));
        let t = Instant::now();
        let s = page_nav::section(&mut b.cdp, &p, section, section);
        let s_ms = t.elapsed().as_millis();
        let t = Instant::now();
        let w = page_nav::find(&mut b.cdp, &p, words, 0);
        println!("{url}\n  jump {section:?}: {s_ms} ms {s:?}\n  find {words:?}: {} ms {w:?}", t.elapsed().as_millis());
        if !matches!(s, Ok(Some(_))) || !matches!(w, Ok(Some(_))) {
            bad.push(url);
        }
    }
    assert!(bad.is_empty(), "{bad:?}");
}
