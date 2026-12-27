//! What a payment card says besides the button's name: how much, and what
//! pays for it. Read from the page's own texts on this Mac, with no model
//! call. When the page does not say it clearly (two different totals, a
//! list of prices), the card says so instead of picking one.
use serde::Serialize;

use crate::target::Element;

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct PayInfo {
    /// The amount as the page writes it ("$51.25", "199.000 ₫"); empty when
    /// no single amount could be read.
    pub amount: String,
    /// Whether the page calls it the total (or the button names it). False
    /// for a lone price near the button.
    pub total: bool,
    /// What pays: the selected method, or the one card the page shows.
    pub method: String,
    /// The amount the user said yes to, when it has changed since.
    pub was: String,
}

impl PayInfo {
    /// Whether a yes to `self` still covers what the page shows now.
    pub fn covers(&self, now: &PayInfo) -> bool {
        key(&self.amount) == key(&now.amount) && self.method == now.method
    }
}

fn words(text: &str) -> Vec<String> {
    text.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_string).collect()
}

fn has(words: &[String], phrase: &str) -> bool {
    let want: Vec<&str> = phrase.split(' ').collect();
    words.windows(want.len()).any(|w| w.iter().zip(&want).all(|(a, b)| a == b))
}

/// A button that spends money. It only decides what the card shows: whether
/// a click is held at all is `safety::risky`'s job.
pub fn pays(label: &str) -> bool {
    let w = words(label);
    if ["mua sắm", "order history", "order details", "order status", "order by", "my orders"].iter().any(|p| has(&w, p)) {
        return false;
    }
    let order = has(&w, "order") && (w.len() == 1 || ["place", "submit", "complete", "confirm", "now", "pre"].iter().any(|p| has(&w, p)));
    order || ["pay", "buy", "purchase", "checkout", "check out", "mua", "thanh toán", "đặt hàng", "chuyển khoản", "chuyển tiền", "trả tiền"].iter().any(|p| has(&w, p))
}

/// A request that orders or pays for something ("order a pizza", "đặt vé").
pub fn orders(task: &str) -> bool {
    let w = words(task);
    pays(task) || ["order", "book", "subscribe", "donate", "đặt mua", "đặt món", "đặt vé", "đặt phòng", "đặt xe", "đặt bàn", "đặt đơn", "thanh toan", "dat hang"].iter().any(|p| has(&w, p))
}

/// A button that books something ("Đặt phòng", "Book room", "Reserve"), in a
/// task that asks for it: elsewhere the same words can open a form.
pub fn books(name: &str) -> bool {
    let w = words(name);
    // "Lịch đặt phòng", "Booking details": a place in an app, no action.
    (1..=5).contains(&w.len()) && (matches!(w[0].as_str(), "book" | "reserve") || ["đặt phòng", "đặt vé", "đặt bàn", "đặt xe", "đặt chỗ", "đặt lịch"].iter().any(|p| w.join(" ").starts_with(p)))
}

/// Words on a button that lead to a purchase: buying, a plan, an upgrade, a
/// trial. Not a lone "Pro" or "plan", which may only be a mark or a drawing.
fn sells(w: &[String]) -> bool {
    const SELLS: [&str; 42] = [
        "subscribe", "subscription", "upgrade", "trial", "see plans", "view plans", "compare plans", "our plans", "choose plan", "choose a plan", "select plan", "select a plan", "change plan", "your plan", "monthly plan", "yearly plan", "annual plan", "pro plan", "premium plan",
        "go pro", "get pro", "try pro", "go premium", "get premium", "try premium", "nâng cấp", "dùng thử", "trả phí", "tính phí", "có phí", "mất phí", "gói tháng", "gói năm", "gói cước",
        "gói dịch vụ", "gói pro", "gói premium", "chọn gói", "các gói", "đăng ký gói", "nghìn đồng", "triệu đồng",
    ];
    SELLS.iter().any(|p| has(w, p))
}

/// Whether the words on a button speak of money: buying, paying, a price, a
/// plan, an upgrade or a trial.
pub fn costs(shown: &str) -> bool {
    let w = words(shown);
    let spelled = w.windows(2).any(|p| p[0].chars().all(|c| c.is_ascii_digit()) && ["dollar", "dollars", "euro", "euros", "pounds", "cents"].contains(&p[1].as_str()));
    // "4K" is a picture size, "99k" a price.
    let price = amounts(shown, false).iter().any(|a| !matches!(a.to_lowercase().as_str(), "2k" | "4k" | "5k" | "6k" | "8k"));
    orders(shown) && !(w.len() > 1 && has(&w, "order") && !pays(shown)) || sells(&w) || spelled || price
}

/// Whether the request itself is to buy, subscribe, upgrade or start a trial.
pub fn asks_to_buy(task: &str) -> bool {
    let w = words(task);
    orders(task) || ["upgrade", "trial", "nâng cấp", "dùng thử", "đăng ký gói", "mua gói"].iter().any(|p| has(&w, p))
}

const SYMBOLS: [&str; 9] = ["$", "€", "£", "¥", "₫", "₩", "₹", "₱", "฿"];
const CODES: [&str; 16] = ["usd", "eur", "gbp", "jpy", "vnd", "vnđ", "đ", "aud", "cad", "sgd", "krw", "inr", "thb", "idr", "cny", "đồng"];
/// Upper-case words after a number that are measures, not money.
const UNITS: [&str; 26] = [
    "GB", "MB", "KB", "TB", "AM", "PM", "PCS", "KG", "CM", "MM", "ML", "HD", "FPS", "MP", "HZ", "GHZ", "MHZ", "MAH", "PX", "DPI", "XL", "XXL", "OFF", "RAM", "SSD", "UTC",
];

/// Digits and currency, for comparing two readings of one amount.
fn key(amount: &str) -> String {
    amount.to_lowercase().chars().filter(|c| c.is_alphanumeric() || SYMBOLS.contains(&c.to_string().as_str())).collect()
}

/// Every amount of money in a text, as written. `loose` also takes a number
/// followed by an unknown upper-case code (a site's own coin: "199 CUTO").
pub fn amounts(text: &str, loose: bool) -> Vec<String> {
    let c: Vec<char> = text.chars().map(|c| if c == '\u{a0}' || c == '\u{202f}' { ' ' } else { c }).collect();
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;
    while i < c.len() {
        if !c[i].is_ascii_digit() || (i > 0 && (c[i - 1].is_alphanumeric() && !is_code_before(&c, i))) {
            i += 1;
            continue;
        }
        let start = i;
        while i < c.len() && (c[i].is_ascii_digit() || (matches!(c[i], '.' | ',') && c.get(i + 1).is_some_and(|n| n.is_ascii_digit()))) {
            i += 1;
        }
        let end = i;
        let skip = |mut at: usize| {
            while c.get(at) == Some(&' ') {
                at += 1;
            }
            at
        };
        // Currency before: "$51.25", "US$ 51.25", "VND 1.000".
        let mut b = start;
        while b > 0 && c[b - 1] == ' ' {
            b -= 1;
        }
        let mut from = None;
        if b > 0 && SYMBOLS.contains(&c[b - 1].to_string().as_str()) {
            b -= 1;
            while b > 0 && c[b - 1].is_ascii_uppercase() {
                b -= 1;
            }
            from = Some(b);
        } else {
            let mut w = b;
            while w > 0 && c[w - 1].is_alphabetic() {
                w -= 1;
            }
            let word: String = c[w..b].iter().collect();
            if w < b && word.chars().count() > 1 && CODES.contains(&word.to_lowercase().as_str()) {
                from = Some(w);
            }
        }
        // Currency after: "199.000 ₫", "199,000 VND", "199k", "199 CUTO".
        let a = skip(end);
        let mut to = None;
        if c.get(a).is_some_and(|s| SYMBOLS.contains(&s.to_string().as_str())) && from.is_none() {
            // "5 $10": the symbol belongs to the number after it.
            if !c.get(skip(a + 1)).is_some_and(|n| n.is_ascii_digit()) {
                to = Some(a + 1);
            }
        } else {
            let mut w = a;
            while w < c.len() && c[w].is_alphabetic() {
                w += 1;
            }
            let word: String = c[a..w].iter().collect();
            let known = CODES.contains(&word.to_lowercase().as_str()) || (a == end && matches!(word.as_str(), "k" | "K"));
            let own = loose && (3..=6).contains(&word.chars().count()) && word.chars().all(|ch| ch.is_ascii_uppercase()) && !UNITS.contains(&word.as_str());
            if w > a && (known || (own && from.is_none())) {
                to = Some(w);
            }
        }
        if from.is_some() || to.is_some() {
            out.push(c[from.unwrap_or(start)..to.unwrap_or(end)].iter().collect());
            i = to.unwrap_or(end);
        }
    }
    out
}

/// Whether the letters right before a digit are a currency code ("VND1000").
fn is_code_before(c: &[char], at: usize) -> bool {
    let mut w = at;
    while w > 0 && c[w - 1].is_alphabetic() {
        w -= 1;
    }
    let word: String = c[w..at].iter().collect();
    word.chars().count() > 1 && CODES.contains(&word.to_lowercase().as_str())
}

/// How surely a text names the amount to pay: 2 the final total, 1 a total,
/// 0 not one (a subtotal, a saving, a shipping fee).
fn total_rank(text: &str) -> u8 {
    if text.chars().count() > 60 {
        return 0;
    }
    let w = words(text);
    const NOT: [&str; 21] = [
        "subtotal", "sub total", "items total", "item total", "before", "savings", "saved", "save", "discount", "shipping", "points", "tạm tính", "tiền hàng", "tiết kiệm", "giảm",
        "giảm giá", "trước", "phí", "vận chuyển", "điểm", "số lượng",
    ];
    if NOT.iter().any(|p| has(&w, p)) {
        return 0;
    }
    if ["grand total", "order total", "total due", "amount due", "due today", "total to pay", "amount to pay", "you pay", "tổng thanh toán", "tổng cộng", "cần thanh toán", "phải trả"].iter().any(|p| has(&w, p)) {
        return 2;
    }
    u8::from(["total", "tổng", "tổng tiền", "thành tiền", "số tiền"].iter().any(|p| has(&w, p)))
}

fn text_of(e: &Element) -> &str {
    let (n, v) = (e.name.trim(), e.value.trim());
    if e.role.contains("Text") && v.chars().count() > n.chars().count() { v } else { n }
}

/// The one amount in `found`, or none when they differ.
fn only(found: &[String]) -> Option<String> {
    let first = found.first()?;
    found.iter().all(|f| key(f) == key(first)).then(|| first.clone())
}

/// The texts on `label`'s line to its right, left to right, as one text: a
/// page may split "$51" and ".25". A text that repeats its parent's is
/// skipped.
fn rest_of_line(label: &Element, all: &[Element]) -> String {
    let (_, cy) = label.center();
    let mut line: Vec<&Element> = all.iter().filter(|e| e.x >= label.x + label.w - 2.0 && (e.center().1 - cy).abs() <= label.h.max(e.h) / 2.0 && e.h <= label.h * 3.0 && !text_of(e).is_empty()).collect();
    line.sort_by(|a, b| a.x.total_cmp(&b.x).then(b.w.total_cmp(&a.w)));
    let (mut out, mut edge) = (String::new(), f64::MIN);
    for e in line {
        if e.x < edge - 2.0 {
            continue;
        }
        if e.x > edge + 4.0 {
            out.push(' ');
        }
        out.push_str(text_of(e));
        edge = e.x + e.w;
    }
    out
}

/// The first text right under `label`, when it starts within its width.
fn below(label: &Element, all: &[Element]) -> String {
    let bottom = label.y + label.h;
    all.iter()
        .filter(|e| e.y >= bottom - 2.0 && e.y - bottom <= label.h * 1.5 && e.x < label.x + label.w && e.x + e.w > label.x && !text_of(e).is_empty())
        .min_by(|a, b| a.y.total_cmp(&b.y))
        .map(|e| text_of(e).to_string())
        .unwrap_or_default()
}

fn total(all: &[Element]) -> Option<String> {
    for rank in [2u8, 1] {
        let mut found: Vec<String> = Vec::new();
        for e in all.iter().filter(|e| total_rank(text_of(e)) == rank) {
            let own = amounts(text_of(e), true);
            let line = if own.is_empty() { amounts(&rest_of_line(e, all), true) } else { own };
            found.extend(if line.is_empty() { amounts(&below(e, all), true) } else { line });
        }
        if !found.is_empty() {
            return only(&found);
        }
    }
    None
}

/// The only price near the button (a "Buy now" page has no total).
fn lone_price(all: &[Element], at: (f64, f64)) -> Option<String> {
    let mut found: Vec<String> = Vec::new();
    for e in all {
        let (x, y) = e.center();
        let t = text_of(e);
        if (x - at.0).abs() <= 300.0 && (y - at.1).abs() <= 250.0 && t.chars().count() <= 40 {
            // A saving or a fee is an amount too: it leaves no lone price.
            found.extend(amounts(t, true));
        }
    }
    only(&found)
}

/// "Visa ending in 4242", "•••• 4242", "thẻ đuôi 4242".
fn card_ending(text: &str) -> bool {
    let t = text.to_lowercase();
    if t.chars().count() > 60 {
        return false;
    }
    let c: Vec<char> = t.chars().collect();
    let four = (0..c.len()).any(|i| c[i..].iter().take_while(|d| d.is_ascii_digit()).count() == 4 && (i == 0 || !c[i - 1].is_ascii_digit()));
    four && (["ending", "đuôi", "kết thúc", "••", "**", "xxxx", "····"].iter().any(|m| t.contains(m)))
}

fn method_word(text: &str) -> bool {
    let w = words(text);
    ["card", "visa", "mastercard", "amex", "paypal", "apple pay", "google pay", "bank", "wallet", "cash", "momo", "zalopay", "vnpay", "shopeepay", "cod", "thẻ", "ví", "chuyển khoản", "ngân hàng", "tiền mặt", "nhận hàng"].iter().any(|p| has(&w, p))
}

/// What pays, when the page is clear about it: the one selected choice, or
/// the only saved card it shows. Never one of several unselected choices.
fn method(all: &[Element]) -> String {
    let one = |mut v: Vec<String>| {
        v.sort();
        v.dedup();
        if v.len() == 1 { v.pop() } else { None }
    };
    let radios: Vec<&Element> = all.iter().filter(|e| e.role == "AXRadioButton" && (method_word(text_of(e)) || card_ending(text_of(e)))).collect();
    let short = |e: &Element| crate::safety::short(e.name.trim());
    if !radios.is_empty() {
        return one(radios.iter().filter(|e| matches!(e.value.trim(), "1" | "true" | "on")).map(|e| short(e)).collect()).unwrap_or_default();
    }
    one(all.iter().filter(|e| card_ending(text_of(e))).map(|e| crate::safety::short(text_of(e))).collect()).unwrap_or_default()
}

/// What to show on the card for a click on a button with these names at
/// `at`. None when the click is no payment: a plain "Confirm" counts as one
/// only when the page names a total.
pub fn read(names: &[&str], at: Option<(f64, f64)>, all: &[Element]) -> Option<PayInfo> {
    let spends = names.iter().any(|n| pays(n));
    if !spends && !names.iter().any(|n| crate::safety::plain_commit(n)) {
        return None;
    }
    // The button's own amount is what it charges ("Pay $51.25").
    let named: Vec<String> = names.iter().flat_map(|n| amounts(n, true)).collect();
    let (amount, sure) = match only(&named).or_else(|| total(all)) {
        Some(a) => (a, true),
        None if !spends => return None,
        None => (at.and_then(|p| lone_price(all, p)).unwrap_or_default(), false),
    };
    Some(PayInfo { amount, total: sure, method: method(all), was: String::new() })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn el(role: &str, name: &str, x: f64, y: f64, w: f64) -> Element {
        Element { role: role.into(), name: name.into(), x, y, w, h: 20.0, ..Default::default() }
    }
    fn t(name: &str, x: f64, y: f64) -> Element {
        el("AXStaticText", name, x, y, name.chars().count() as f64 * 8.0)
    }
    fn radio(name: &str, y: f64, on: bool) -> Element {
        Element { value: if on { "1" } else { "0" }.into(), ..el("AXRadioButton", name, 100.0, y, 200.0) }
    }
    const AT: Option<(f64, f64)> = Some((500.0, 500.0));

    #[test]
    fn amounts_are_read_as_written() {
        for (text, want) in [
            ("$51.25", vec!["$51.25"]),
            ("Total: US$1,051.25 today", vec!["US$1,051.25"]),
            ("199.000 ₫", vec!["199.000 ₫"]),
            ("199.000\u{a0}₫", vec!["199.000 ₫"]),
            ("1.200.000đ", vec!["1.200.000đ"]),
            ("Giá 250,000 VND/tháng", vec!["250,000 VND"]),
            ("VND 1.000.000", vec!["VND 1.000.000"]),
            ("€12,50", vec!["€12,50"]),
            ("12,50 €", vec!["12,50 €"]),
            ("199k", vec!["199k"]),
            ("199 CUTO", vec!["199 CUTO"]),
            ("$20.00 $15.00", vec!["$20.00", "$15.00"]),
            ("USD $51.25", vec!["$51.25"]),
        ] {
            assert_eq!(amounts(text, true), want, "{text}");
        }
        for text in ["16 GB RAM", "3 items", "20/12/2026", "Order 12345", "iPhone 17", "50% OFF", "11:02 AM", "4K", "Visa ending in 4242", "0901 234 567", ""] {
            assert!(amounts(text, true).iter().all(|a| a == "4K"), "{text}: {:?}", amounts(text, true));
        }
        assert!(amounts("199 CUTO", false).is_empty());
    }

    #[test]
    fn the_final_total_wins_over_the_other_lines_of_a_checkout() {
        let page = [
            t("Subtotal", 100.0, 100.0), t("$45.00", 400.0, 100.0),
            t("Shipping", 100.0, 130.0), t("$5.00", 400.0, 130.0),
            t("Total before tax", 100.0, 160.0), t("$50.00", 400.0, 160.0),
            t("Order total", 100.0, 190.0), t("$51.25", 400.0, 190.0),
            t("Visa ending in 4242", 100.0, 250.0),
        ];
        assert_eq!(read(&["Place your order"], AT, &page), Some(PayInfo { amount: "$51.25".into(), total: true, method: "Visa ending in 4242".into(), was: String::new() }));
    }

    #[test]
    fn a_vietnamese_checkout_is_read() {
        let page = [
            t("Tổng tiền hàng", 100.0, 100.0), t("180.000₫", 400.0, 100.0),
            t("Phí vận chuyển", 100.0, 130.0), t("19.000₫", 400.0, 130.0),
            t("Tổng thanh toán", 100.0, 160.0), t("199.000", 400.0, 160.0), t("₫", 457.0, 160.0),
            radio("Thanh toán khi nhận hàng", 220.0, false), radio("Ví MoMo", 250.0, true),
        ];
        let p = read(&["Đặt hàng"], AT, &page).unwrap();
        assert_eq!((p.amount.as_str(), p.total, p.method.as_str()), ("199.000₫", true, "Ví MoMo"));
    }

    #[test]
    fn a_total_under_its_label_or_in_one_text_is_read() {
        assert_eq!(read(&["Pay"], AT, &[t("Amount due", 100.0, 100.0), t("€12,50", 100.0, 124.0)]).unwrap().amount, "€12,50");
        assert_eq!(read(&["Pay"], AT, &[t("Total (2 items): $30.00", 100.0, 100.0)]).unwrap().amount, "$30.00");
        // The button's own amount is what it charges.
        assert_eq!(read(&["Pay $10.00 deposit"], AT, &[t("Total: $100.00", 100.0, 100.0)]).unwrap().amount, "$10.00");
    }

    #[test]
    fn an_unclear_page_gives_no_amount() {
        // Two totals that differ (two carts).
        let two = [t("Total: $10.00", 100.0, 100.0), t("Total: $99.00", 100.0, 300.0)];
        assert_eq!(read(&["Buy"], AT, &two).unwrap().amount, "");
        // An old and a new price next to the button.
        let sale = [t("$20.00", 450.0, 450.0), t("$15.00", 520.0, 450.0)];
        assert_eq!(read(&["Buy now"], AT, &sale).unwrap().amount, "");
        // No unselected or one-of-several method is named.
        let methods = [t("Visa ending in 4242", 100.0, 100.0), t("Visa ending in 1111", 100.0, 130.0)];
        assert_eq!(read(&["Buy"], AT, &methods).unwrap().method, "");
        assert_eq!(read(&["Buy"], AT, &[radio("PayPal", 100.0, false), radio("Credit card", 130.0, false)]).unwrap().method, "");
    }

    #[test]
    fn a_lone_price_is_shown_as_a_price_not_a_total() {
        let page = [t("Video Vũ Trụ", 400.0, 380.0), t("199 CUTO", 450.0, 420.0), t("Ví: 5.000đ", 450.0, 20.0)];
        let p = read(&["Mua bằng ví CUTO"], AT, &page).unwrap();
        assert_eq!((p.amount.as_str(), p.total), ("199 CUTO", false));
    }

    #[test]
    fn only_paying_buttons_get_the_payment_lines() {
        for l in ["Pay now", "Buy", "Place your order", "Order", "Checkout", "Mua ngay", "Thanh toán", "Đặt hàng"] {
            assert!(pays(l), "{l}");
        }
        for l in ["Order history", "Send", "Payment methods", "Mua sắm", "Delete", "Sort order", "Order details"] {
            assert!(!pays(l), "{l}");
        }
        assert_eq!(read(&["Send"], AT, &[t("Total: $5.00", 0.0, 0.0)]), None);
        assert_eq!(read(&["Confirm"], AT, &[t("$5.00", 500.0, 480.0)]), None, "a plain Confirm is no payment without a total");
        assert_eq!(read(&["Confirm"], AT, &[t("Total: $5.00", 0.0, 0.0)]).unwrap().amount, "$5.00");
    }

    #[test]
    fn a_yes_covers_only_the_same_amount_and_method() {
        let p = |a: &str, m: &str| PayInfo { amount: a.into(), total: true, method: m.into(), was: String::new() };
        assert!(p("199.000 ₫", "").covers(&p("199.000₫", "")));
        assert!(!p("$51.25", "").covers(&p("$61.25", "")));
        assert!(!p("$51.25", "").covers(&p("", "")));
        assert!(!p("$51.25", "Visa ending in 4242").covers(&p("$51.25", "Visa ending in 1111")));
    }
}
