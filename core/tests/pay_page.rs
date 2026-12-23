//! What a payment card reads from checkout pages, against a headless Chrome
//! with a profile of its own. Local pages only: nothing is bought. Ignored
//! by default (needs Chrome; set CHROME to its path outside macOS):
//! `cargo test -p oxidive-core --test pay_page -- --ignored --nocapture`
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use oxidive_core::browser_lane::BrowserDesktop;
use oxidive_core::desktop::Desktop;
use oxidive_core::pay;

/// (page, button, amount, is it called the total, method, html)
const PAGES: [(&str, &str, &str, bool, &str, &str); 14] = [
    ("table", "Place your order", "$51.25", true, "Visa ending in 4242", "<table width=500><tr><td>Items:<td>$45.00<tr><td>Shipping:<td>$5.00<tr><td>Total before tax:<td>$50.00<tr><td>Tax:<td>$1.25<tr><td><b>Order total:</b><td><b>$51.25</b></table><p>Paying with <span>Visa ending in 4242</span></p><button>Place your order</button>"),
    ("flex_split", "Pay now", "$1,051.25", true, "", "<div class=r><span>Subtotal</span><span>$1,000.00</span></div><div class=r><span>Total</span><span><span>$</span><span>1,051</span><span>.25</span></span></div><button>Pay now</button>"),
    ("vi_shop", "Đặt hàng", "199.000₫", true, "Thanh toán khi nhận hàng", "<div class=r><span>Tổng tiền hàng</span><span>180.000₫</span></div><div class=r><span>Phí vận chuyển</span><span>19.000₫</span></div><div class=r><span>Tổng thanh toán</span><span>199.000<sup>₫</sup></span></div><label><input type=radio name=m checked>Thanh toán khi nhận hàng</label><br><label><input type=radio name=m>Ví MoMo</label><br><button>Đặt hàng</button>"),
    ("vi_vnd", "Thanh toán", "1.200.000 VND", true, "", "<div class=r><b>Tổng cộng</b><b>1.200.000&nbsp;VND</b></div><div class=r><span>Bạn tiết kiệm</span><span>300.000 VND</span></div><button>Thanh toán</button>"),
    ("own_coin", "Mua bằng ví CUTO", "199 CUTO", false, "", "<h1>Video Vũ Trụ: Từ chủ đề tới phim hoạt hình</h1><div style='width:260px'><div>Giá bán</div><h2>199 CUTO</h2><button>Mua bằng ví CUTO</button></div>"),
    ("button_amount", "Pay €12,50", "€12,50", true, "", "<div class=r><span>Total</span><span>€12,50</span></div><button>Pay €12,50</button>"),
    ("stacked", "Buy now", "$9.99", true, "", "<div style='text-align:left'><div>Total due today</div><div style='font-size:32px'>$9.99</div></div><button>Buy now</button>"),
    ("trial", "Confirm", "$0.00", true, "Mastercard •••• 1881", "<div class=r><span>Due today</span><span>$0.00</span></div><div class=r><span>Then per month</span><span>$20.00</span></div><p>Mastercard •••• 1881</p><button>Confirm</button>"),
    ("sale", "Buy now", "$15.00", false, "", "<div><s>$20.00</s> <span>$15.00</span></div><button>Buy now</button>"),
    ("below_fold", "Place order", "£30.00", true, "", "<button>Place order</button><div style='height:1500px'></div><div class=r><span>Total</span><span>£30.00</span></div>"),
    // Unclear pages: the card must say no amount rather than a wrong one.
    ("two_carts", "Checkout", "", false, "", "<div class=r><span>Total</span><span>$10.00</span></div><div class=r><span>Total</span><span>$99.00</span></div><button>Checkout</button>"),
    ("price_list", "Buy", "", false, "", "<div class=r><span>Basic</span><span>$10</span></div><div class=r><span>Pro</span><span>$20</span></div><button>Buy</button>"),
    ("no_price", "Mua ngay", "", false, "", "<h1>Áo thun</h1><p>Còn 12 sản phẩm</p><button>Mua ngay</button>"),
    ("two_cards", "Pay", "$5.00", true, "", "<div class=r><span>Total</span><span>$5.00</span></div><label><input type=radio name=m>Visa ending in 4242</label><br><label><input type=radio name=m>Visa ending in 1111</label><br><button>Pay</button>"),
];

#[test]
#[ignore = "needs Chrome"]
fn checkout_pages_are_read_right_or_not_at_all() {
    let chrome = std::env::var("CHROME").unwrap_or_else(|_| "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome".into());
    let dir = std::env::temp_dir().join(format!("oxidive-pay-page-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut child = Command::new(chrome)
        .args(["--headless=new", "--no-first-run", "--use-mock-keychain", "--remote-debugging-port=0", "--window-size=1200,900"])
        .args(std::env::var("CHROME_ARGS").unwrap_or_default().split_whitespace())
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
    for (name, button, amount, total, method, html) in PAGES {
        let f = dir.join(format!("{name}.html"));
        std::fs::write(&f, format!("<!doctype html><meta charset=utf-8><style>body{{margin:40px;width:600px;font:16px/1.5 sans-serif}}.r{{display:flex;justify-content:space-between}}</style>{html}")).unwrap();
        d.open_url(&format!("file://{}", f.display())).unwrap();
        std::thread::sleep(Duration::from_millis(150));
        let at = d.elements().iter().find(|e| e.name == button).map(|e| e.center());
        assert!(at.is_some(), "{name}: no button {button}");
        let t = Instant::now();
        let p = pay::read(&[button], at, &d.window_texts()).unwrap_or_default();
        println!("{name}: {:?} total={} method={:?} in {} ms", p.amount, p.total, p.method, t.elapsed().as_millis());
        if (p.amount.replace('\u{a0}', " ").as_str(), p.total, p.method.as_str()) != (amount, total, method) {
            wrong.push(format!("{name}: got {p:?}, want {amount:?} total={total} method={method:?}"));
        }
    }
    let _ = child.kill();
    let _ = child.wait();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
