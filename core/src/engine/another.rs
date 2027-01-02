//! Whether an order that is about to be placed is another one than the last,
//! with the same button. Only what the user asked for opens that door: two of
//! a thing, two things by name, or so many of it that the rest is still to
//! come. The page has to say of the first, by its name, that it went through
//! or how far it went, and what is ordered now has to differ. Whatever is
//! unclear is the same order.
use crate::nav::fold;
use crate::target::Element;

/// How far from the button the thing it orders may stand, in points.
const BESIDE: f64 = 420.0;
const ABOVE: f64 = 320.0;
const BELOW: f64 = 60.0;

/// What a press of the button orders.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Goods {
    /// The words of the thing nearest to the button.
    thing: Vec<String>,
    /// The numbers in the fields of the page.
    counts: Vec<u64>,
    /// Numbers of one or two digits that stand beside the button.
    beside: Vec<u64>,
}

fn words(t: &str) -> Vec<String> {
    fold(t).split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_string).collect()
}

/// "E12", "14C": a seat, a room, a gate.
fn place(w: &str) -> bool {
    let (d, l) = (w.chars().filter(char::is_ascii_digit).count(), w.chars().filter(|c| c.is_ascii_alphabetic()).count());
    (1..=3).contains(&d) && (1..=2).contains(&l) && d + l == w.chars().count()
        && (w.starts_with(|c: char| c.is_ascii_digit()) != w.ends_with(|c: char| c.is_ascii_digit()))
        // "28s", "5m", "2x", "40kg", "3pm".
        && !["s", "m", "h", "x", "kg", "km", "cm", "mm", "am", "pm", "gb", "mb", "st", "nd", "rd", "th", "k", "g", "l", "d", "p"].contains(&w.trim_start_matches(|c: char| c.is_ascii_digit()))
}

/// A line that gives an order or a hold its number names no thing.
fn reference(w: &[String]) -> bool {
    w.iter().any(|w| ["ref", "reference", "hold", "session", "receipt", "code", "ma", "id", "no", "invoice", "booking", "basket", "cart", "version"].contains(&w.as_str()))
}

const COMMON: [&str; 42] = [
    "the", "and", "for", "one", "two", "buy", "order", "book", "ticket", "tickets", "seat", "seats", "with", "from", "under", "then", "each", "both", "mua", "dat", "ve", "ghe", "cho", "hai", "mot", "va", "cai", "chiec", "don", "roi", "them", "voi", "den", "please", "now",
    "pay", "total", "tong", "card", "the", "phi", "ngay",
];

/// The words of a line that tell one thing from another: places, and words
/// of the request.
fn keys(line: &str, asked: &[String]) -> Vec<String> {
    let w = words(line);
    if w.len() > 16 || reference(&w) {
        return Vec::new();
    }
    w.into_iter().filter(|w| place(w) || w.chars().count() >= 2 && asked.contains(w) && !COMMON.contains(&w.as_str())).collect()
}

fn shown(e: &Element) -> [&str; 2] {
    [&e.name, &e.value]
}

fn field(e: &Element) -> bool {
    matches!(e.role.as_str(), "AXTextField" | "AXComboBox" | "AXPopUpButton" | "AXIncrementor")
}

fn control(e: &Element) -> bool {
    matches!(e.role.as_str(), "AXButton" | "AXRadioButton" | "AXCheckBox" | "AXLink" | "AXMenuItem" | "AXTab" | "AXWebArea" | "AXWindow") || field(e)
}

impl Goods {
    pub fn of(task: &str, els: &[Element], at: Option<(f64, f64)>) -> Self {
        let asked = words(task);
        let counts = els.iter().filter(|e| field(e)).filter_map(|e| e.value.trim().replace([',', '.'], "").parse().ok()).collect();
        let mut near: Vec<(f64, &Element)> = at.map_or(Vec::new(), |(x, y)| {
            let off = |e: &Element| {
                let c = e.center();
                (c.0 - x, c.1 - y)
            };
            els.iter().filter(|e| !control(e)).map(|e| (off(e), e)).filter(|((dx, dy), _)| dx.abs() < BESIDE && *dy > -ABOVE && *dy < BELOW).map(|((dx, dy), e)| (dy.abs() * 3.0 + dx.abs(), e)).collect()
        });
        near.sort_by(|a, b| a.0.total_cmp(&b.0));
        let thing = near.iter().flat_map(|(_, e)| shown(e)).map(|t| keys(t, &asked)).find(|k| !k.is_empty());
        // Chosen in a list or typed into a field.
        let chosen = || els.iter().filter_map(|e| if field(e) { Some(&e.value) } else { (e.role == "AXRadioButton" && e.value == "1").then_some(&e.name) }).flat_map(|t| keys(t, &asked)).collect::<Vec<_>>();
        let beside = near.iter().flat_map(|(_, e)| shown(e)).flat_map(words).filter(|w| w.len() < 3).filter_map(|w| w.trim_end_matches('x').trim_start_matches('x').parse().ok()).collect();
        Self { thing: thing.unwrap_or_default().into_iter().chain(chosen()).collect(), counts, beside }
    }
}

/// A sentence that says that something was ordered, and nothing that takes
/// it back. `taken`: the page's answer to the press was a plain yes, and
/// this is a line of it.
fn done(line: &str, taken: bool) -> bool {
    const DONE: [&str; 26] = ["registered", "reserved", "da dang ky", "da giu", "booked", "bought", "purchased", "ordered", "confirmed", "paid", "issued", "filled", "accepted", "placed", "sent", "complete", "completed", "successful", "successfully", "da mua", "da dat", "thanh cong", "da nap", "da thanh toan", "da xac nhan", "hoan tat"];
    const NOT: [&str; 34] = [
        "not", "no", "pending", "processing", "waiting", "if", "once", "when", "will", "may", "could", "failed", "declined", "rejected", "error", "again", "until", "before", "to be", "to pay", "to confirm", "or", "others", "recently", "previously", "chua", "khong", "neu", "khi", "se", "cho xac nhan", "loi", "that bai",
        "thu lai",
    ];
    let w = words(line);
    let all = format!(" {} ", w.join(" "));
    let any = |p: &[&str]| p.iter().any(|p| all.contains(&format!(" {p} ")));
    (2..=24).contains(&w.len()) && !line.contains('?') && (taken || any(&DONE)) && !any(&NOT) && !crate::again::with_marks(line, &["be", "đang", "chờ"])
}

/// How many the request asks for, if it says so.
fn many(task: &str) -> Option<usize> {
    const TWO: [&str; 9] = ["two", "both", "pair", "return trip", "round trip", "hai", "ca hai", "cap", "khu hoi"];
    const MORE: [(&str, usize); 6] = [("three", 3), ("four", 4), ("five", 5), ("bon", 4), ("sau ve", 6), ("nam ve", 5)];
    let w = words(task);
    let all = format!(" {} ", w.join(" "));
    let of = |p: &str| all.contains(&format!(" {p} "));
    let digit = w.windows(2).filter(|p| ["tickets", "seats", "ve", "ghe", "rooms", "phong", "orders", "don"].contains(&p[1].as_str())).filter_map(|p| p[0].parse::<usize>().ok()).max();
    MORE.iter().filter(|m| of(m.0)).map(|m| m.1).chain(TWO.iter().filter(|t| of(t)).map(|_| 2)).chain(digit).filter(|n| (2..10).contains(n)).max()
}

/// The rest of an order that was filled in part and is over.
fn rest(task: &str, first: &Goods, next: &Goods, new: &[&str]) -> bool {
    let asked: Vec<u64> = words(task).iter().filter_map(|w| w.parse().ok()).collect();
    let lines: Vec<&str> = new.iter().flat_map(|t| crate::again::sentences(t)).collect();
    let Some(whole) = first.counts.iter().find(|n| asked.contains(n) && !next.counts.contains(n)).copied() else { return false };
    let over = lines.iter().any(|t| words(t).iter().any(|w| ["cancelled", "canceled", "expired", "closed", "huy"].contains(&w.as_str())) && !t.contains('?') && words(t).len() > 1);
    let mut filled: Vec<u64> = lines.iter().filter(|t| !t.contains('?')).filter_map(|t| {
        let w = words(t);
        let i = w.iter().position(|w| ["filled", "delivered", "shipped", "khop", "giao"].contains(&w.as_str()))?;
        // "160 of 400 filled", "đã giao 6/10", or "filled 160".
        let n = |w: &String| w.parse::<u64>().ok();
        let part = (1..w.len()).find(|j| n(&w[*j]) == Some(whole) && (n(&w[*j - 1]).is_some() || *j > 1 && ["of", "tren", "trong"].contains(&w[*j - 1].as_str()))).and_then(|j| n(&w[j - 1]).or_else(|| n(&w[j - 2])));
        part.or_else(|| w[i + 1..].iter().take(2).find_map(n))
    }).collect();
    filled.sort_unstable();
    filled.dedup();
    let sum: u64 = filled.iter().sum();
    over && sum > 0 && whole > sum && next.counts.contains(&(whole - sum)) && !first.counts.contains(&(whole - sum))
}

/// Whether `next` is another order than `first`, and one the user asked for.
/// `new`: what the page says since the first was placed, its controls left
/// out, and `taken` those lines that said a plain yes to that. `had`: the things ordered before.
pub(super) fn is_another(task: &str, first: &Goods, next: &Goods, new: &[&str], taken: &[&str], had: &[String]) -> bool {
    if rest(task, first, next, new) {
        return true;
    }
    let asked = words(task);
    let said: Vec<Vec<String>> = new.iter().filter(|t| done(t, taken.contains(&t.trim()))).map(|t| words(t)).collect();
    let told = |k: &String| said.iter().any(|w| w.contains(k));
    let came: Vec<&String> = next.thing.iter().filter(|k| !first.thing.contains(k)).collect();
    let went: Vec<&String> = first.thing.iter().filter(|k| !next.thing.contains(k)).collect();
    // The first by its name, and nothing of the next.
    if came.is_empty() || went.is_empty() || !went.iter().all(|k| told(k)) || came.iter().any(|k| told(k) || had.contains(k)) {
        return false;
    }
    // Both by the user's own words.
    if came.iter().chain(&went).all(|k| asked.contains(k)) {
        return true;
    }
    // Two seats, and only one was ordered so far.
    let Some(n) = many(task) else { return false };
    let mut seats: Vec<&String> = first.thing.iter().chain(had).chain(said.iter().flatten()).filter(|k| place(k)).collect();
    seats.sort_unstable();
    seats.dedup();
    let all_at_once = first.counts.iter().chain(&first.beside).any(|c| *c == n as u64);
    came.iter().chain(&went).all(|k| place(k)) && seats.len() < n && !all_at_once
}

impl Goods {
    pub fn names(&self) -> &[String] {
        &self.thing
    }
}

/// What the page says that is no control of it.
pub(super) fn says(els: &[Element]) -> Vec<&str> {
    els.iter().filter(|e| !control(e)).flat_map(shown).filter(|t| !t.trim().is_empty()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn el(role: &str, name: &str, value: &str, y: f64) -> Element {
        Element { role: role.into(), name: name.into(), value: value.into(), x: 300.0, y, w: 120.0, h: 20.0, ..Default::default() }
    }

    fn goods(task: &str, lines: &[&str], field: &str) -> Goods {
        let mut e: Vec<Element> = lines.iter().enumerate().map(|(i, t)| el("AXStaticText", t, "", 300.0 - 30.0 * i as f64)).collect();
        e.push(el("AXTextField", "Quantity", field, 200.0));
        e.push(el("AXButton", "Buy", "", 330.0));
        Goods::of(task, &e, Some((360.0, 340.0)))
    }

    #[test]
    fn the_second_of_two_asked_for_is_another_order() {
        let two = "Buy two seats next to each other for Mai Tran";
        for (task, a, b, new) in [
            (two, "Stalls E12", "Stalls E11", "Booked Stalls E12."),
            ("Mua hai ghế cạnh nhau", "Ghế E12", "Ghế E11", "Đã đặt ghế E12"),
            ("Order the desk lamp for An, then the China mug for Binh", "Desk lamp", "China mug", "Your desk lamp was ordered"),
            ("Nạp 50000 cho 0901234567 rồi nạp 50000 cho 0907654321", "0901234567", "0907654321", "Nạp cho 0901234567 thành công"),
        ] {
            let (first, next) = (goods(task, &[a], ""), goods(task, &[b], ""));
            assert!(is_another(task, &first, &next, &[new], &[], &[]), "{task}");
            // The same once more, nothing said of the first, or in doubt.
            assert!(!is_another(task, &first, &first, &[new], &[], &[]), "{task}");
            for unclear in ["Something happened", "Try again", "Your order is pending", &format!("{new} if the bank agrees"), &format!("Could not confirm {a}"), &format!("{b} booked")] {
                assert!(!is_another(task, &first, &next, &[unclear], &[], &[]), "{task} {unclear}");
            }
            assert!(!is_another(task, &first, &next, &[], &[], &[]), "{task}");
            // Asked for once.
            assert!(!is_another("Buy a seat for me", &goods("Buy a seat for me", &[a], ""), &goods("Buy a seat for me", &[b], ""), &[new], &[], &[]), "{task}");
            // Ordered before.
            assert!(!is_another(task, &first, &next, &[new], &[], next.names()), "{task}");
        }
        // The third of two, and two in one order.
        let g = |t: &str| goods(two, &[t], "");
        assert!(!is_another(two, &g("Stalls E11"), &g("Stalls E10"), &["Booked Stalls E11", "Booked Stalls E12"], &[], &["e12".into()]));
        assert!(!is_another(two, &g("Stalls E11, E12"), &g("Stalls E10"), &["Booked Stalls E11, E12"], &[], &[]));
        assert!(!is_another(two, &goods(two, &["Stalls E11"], "2"), &g("Stalls E10"), &["Booked Stalls E11"], &[], &[]));
        assert!(!is_another(two, &goods(two, &["Stalls E11", "2 seats"], ""), &g("Stalls E10"), &["Booked Stalls E11"], &[], &[]));
        // Only its number is another one.
        assert!(!is_another(two, &goods(two, &["Hold A12"], ""), &goods(two, &["Hold A13"], ""), &["Booked A12"], &[], &[]));
    }

    #[test]
    fn what_was_chosen_tells_two_orders_apart() {
        let pick = |task: &str, one: &str, other: &str, list: &str| {
            let e = [Element { role: "AXRadioButton".into(), name: one.into(), value: "1".into(), ..Default::default() }, Element { role: "AXRadioButton".into(), name: other.into(), value: "0".into(), ..Default::default() }, el("AXPopUpButton", "Who", list, 200.0), el("AXButton", "Buy", "", 330.0)];
            Goods::of(task, &e, Some((360.0, 340.0)))
        };
        let trip = "Buy a single Harrowby to Penmere for Monday on the 08:10, and a separate single back on Wednesday on the 17:45";
        let (out, back) = (pick(trip, "08:10 arr. 09:28", "09:40 arr. 10:58", ""), pick(trip, "17:45 arr. 19:02", "18:30 arr. 19:47", ""));
        let said = "Outward ticket bought: Harrowby to Penmere, Monday 08:10.";
        assert!(is_another(trip, &out, &back, &[said], &[], &[]));
        assert!(!is_another(trip, &out, &out, &[said], &[], &[]));
        assert!(!is_another(trip, &out, &back, &["Ticket to be confirmed: Monday 08:10"], &[], &[]));
        let swim = "Đăng ký bé Bin vào lớp sáng thứ Bảy và bé Mít vào lớp chiều Chủ nhật, mỗi bé thanh toán riêng";
        let (bin, mit) = (pick(swim, "Sáng thứ Bảy 8:00", "", "Bé Bin (6 tuổi)"), pick(swim, "Chiều Chủ nhật 15:00", "", "Bé Mít (5 tuổi)"));
        let said = "Đã đăng ký và thanh toán: Bé Bin học lớp Sáng thứ Bảy 8:00 (mã TT-2101).";
        assert!(is_another(swim, &bin, &mit, &[said], &[], &[]));
        // The page's own yes in other words, and the same words without it.
        let said = "Bé Bin: lớp Sáng thứ Bảy, giấy báo TT-2101";
        assert!(is_another(swim, &bin, &mit, &[said], &[said], &[]));
        assert!(!is_another(swim, &bin, &mit, &[said], &[], &[]));
    }

    #[test]
    fn the_rest_of_a_part_filled_order_is_another_one() {
        let task = "Buy 400 BWE at no more than 18.20";
        let (first, rest) = (goods(task, &[], "400"), goods(task, &[], "240"));
        let new = ["Order #1001 filled 160 @ 18.18", "Order #1001 cancelled", "cancelled"];
        assert!(is_another(task, &first, &rest, &new, &[], &[]));
        // Still open, nothing filled by its words, or another amount.
        assert!(!is_another(task, &first, &rest, &new[..1], &[], &[]));
        assert!(!is_another(task, &first, &rest, &new[1..], &[], &[]));
        assert!(!is_another(task, &first, &first, &new, &[], &[]));
        assert!(!is_another(task, &first, &goods(task, &[], "300"), &new, &[], &[]));
        // In one sentence, and by the supplier.
        let (ten, four) = (goods("I need 10 notebooks in total", &[], "10"), goods("I need 10 notebooks in total", &[], "4"));
        let said = ["6 of 10 Maple Notebook A5 delivered. The other 4 were not available and this order is now closed."];
        assert!(is_another("I need 10 notebooks in total", &ten, &four, &said, &[], &[]));
        assert!(is_another("Mua đủ 10 cuốn sổ", &ten, &four, &["Đã giao 6/10 cuốn, đơn đã huỷ phần còn lại"], &[], &[]));
        assert!(!is_another("I need 10 notebooks in total", &ten, &four, &["6 of 10 delivered. The rest follows tomorrow."], &[], &[]));
        // An amount the user never named.
        assert!(!is_another("Buy some BWE", &first, &rest, &new, &[], &[]));
    }
}
