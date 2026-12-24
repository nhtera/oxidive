//! What a page says about a press that pays, orders, sends or deletes, and
//! which words on a button make it one. Local and literal: the planner's word
//! that a payment failed is not enough to press again.
use crate::safety;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Said {
    /// It did not go through: nothing was paid, sent or deleted. Also a "Buy"
    /// that only put something into the cart.
    Failed,
    Went,
    /// The page is still at it.
    Busy,
}

/// Lower case, without accents: "Thẻ bị từ chối" is often written without.
fn words(t: &str) -> Vec<String> {
    crate::nav::fold(&t.replace(['’', '\''], "")).split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_string).collect()
}

fn has(w: &[String], phrase: &str) -> bool {
    let p: Vec<&str> = phrase.split(' ').collect();
    w.windows(p.len()).any(|x| x.iter().zip(&p).all(|(a, b)| a == b))
}

fn any(w: &[String], phrases: &[&str]) -> bool {
    phrases.iter().any(|p| has(w, p))
}

/// Whether a page is about another thing the user asked for than before: a
/// row that began with words of the request is gone, and a row that begins
/// with other words of the request is new. Anything else that changed on the
/// page (a date, an offer, a status) says nothing.
pub fn other_thing(request: &str, before: &[&str], now: &[&str]) -> bool {
    let asked = words(request);
    let begins = |rows: &[&str]| -> Vec<Vec<String>> { rows.iter().map(|t| words(t).into_iter().take(2).collect::<Vec<_>>()).filter(|p| p.len() == 2 && has(&asked, &p.join(" "))).collect() };
    let (then, here) = (begins(before), begins(now));
    then.iter().any(|p| !here.contains(p)) && here.iter().any(|p| !then.contains(p))
}

/// What one text says, if it says it plainly. Help texts ("if your card is
/// declined"), questions and doubts ("we could not confirm whether") say
/// nothing.
pub fn said(text: &str) -> Option<Said> {
    const BUSY: [&str; 8] = ["processing", "please wait", "pending", "verifying", "dang xu ly", "dang thanh toan", "vui long cho", "dang gui"];
    const DOUBT: [&str; 21] = ["if", "whether", "when", "may", "might", "could be", "unless", "yet", "still", "how", "to load", "neu", "khi", "co the", "chua ro", "chua xac nhan", "previous", "are", "cards", "would", "will be declined"];
    // Plain by themselves.
    const FAILED: [&str; 21] = [
        "not charged", "not been charged", "wasnt charged", "couldnt be processed", "not be processed", "not placed", "not sent", "wasnt sent", "chua bi tru tien", "chua tru tien", "khong bi tru tien", "khong tru tien",
        "the bi tu choi", "khong duoc de trong",
        // Nothing was paid yet either.
        "added to cart", "added to your cart", "added to bag", "added to your bag", "added to basket", "da them vao gio", "them vao gio hang thanh cong",
    ];
    // Only next to what failed: a picture can fail to load, too.
    const WHAT: [&str; 14] = ["payment", "card", "order", "transaction", "purchase", "message", "charge", "checkout", "thanh toan", "giao dich", "don hang", "dat hang", "tin nhan", "so the"];
    const NO: [&str; 9] = ["declined", "failed", "rejected", "unsuccessful", "invalid", "khong thanh cong", "that bai", "bi tu choi", "khong hop le"];
    const WENT: [&str; 17] = [
        "thank you for your order", "thank you for your purchase", "thank you for your payment", "order confirmed", "order placed", "order has been placed", "payment successful", "payment received", "payment complete",
        "payment confirmed", "message sent", "purchase complete", "dat hang thanh cong", "thanh toan thanh cong", "da gui", "giao dich thanh cong", "cam on ban da dat hang",
    ];
    let w = words(text);
    if w.is_empty() || w.len() > 40 {
        return None;
    }
    let turned = any(&w, &["not failed", "not declined", "never failed", "khong that bai"]);
    let field = any(&w, &["is required"]) && any(&w, &["number", "name", "email", "address", "phone", "field", "code", "date", "card"]) && !any(&w, &["verification", "authentication", "otp", "secure", "bank", "login"]);
    let failed = !turned && (any(&w, &FAILED) || field || any(&w, &NO) && any(&w, &WHAT));
    if any(&w, &BUSY) {
        return (!failed).then_some(Said::Busy);
    }
    if text.contains('?') || any(&w, &DOUBT) {
        return None;
    }
    let went = any(&w, &WENT) && !any(&w, &["not", "no", "cannot", "unable", "chua", "khong"]);
    match (failed, went) {
        (true, false) => Some(Said::Failed),
        (false, true) => Some(Said::Went),
        _ => None,
    }
}

/// What several texts say together: nothing when they disagree, or while one
/// of them says that the page is still at it.
pub fn said_by<'a>(texts: impl Iterator<Item = &'a str>) -> Option<Said> {
    let mut all = texts.filter_map(said);
    let first = all.next()?;
    (all.all(|s| s == first) && first != Said::Busy).then_some(first)
}

/// The user's own words that it should be pressed once more. A bare "yes" or
/// "go on" is not that.
pub fn wants_again(words_of_the_user: &str) -> bool {
    let w = words(words_of_the_user);
    let no = any(&w, &["dont", "do not", "not", "never", "no", "stop", "khong", "dung bam", "dung thu", "dung gui", "dung thanh", "dung dat", "dung tra", "thoi", "chua"]);
    !no && w.len() <= 25
        && !words_of_the_user.contains('?')
        && any(&w, &["press again", "press it again", "click again", "click it again", "pay again", "send again", "send it again", "order again", "try again", "do it again", "retry", "bam lai", "nhan lai", "thu lai", "gui lai", "thanh toan lai", "dat lai", "dat hang lai", "xoa lai"])
}

/// A button that does once more what failed or hangs ("Retry", "Thử lại").
pub fn retries(name: &str) -> bool {
    any(&words(shown_name(name)), &["again", "retry", "resubmit", "resend", "thu lai", "gui lai", "thanh toan lai"])
}

/// A name that says the button is at work ("Processing…").
pub fn busy(name: &str) -> bool {
    said(name) == Some(Said::Busy)
}

/// A window whose title says that one only collects things there.
pub fn cart_page(title: &str) -> bool {
    any(&words(title), &["cart", "basket", "bag", "gio hang"]) && !pay_page(title)
}

/// A browser's question before it sends a form once more.
pub fn resubmits(text: &str) -> bool {
    any(&words(text), &["resubmission", "resubmit the form", "send this information again", "send the form again", "gui lai bieu mau"])
}

/// A window whose title says that one pays there.
pub fn pay_page(title: &str) -> bool {
    any(&words(title), &["checkout", "check out", "payment", "pay", "thanh toan", "dat hang"])
}

/// The words a person sees on a control. Chrome's name can carry the page's
/// own id behind a dash ("Search — search-submit"); the id counts only where
/// the words alone do not say what the button is for.
pub fn shown_name(name: &str) -> &str {
    let seen = name.split(" — ").next().unwrap_or(name).trim();
    if seen.chars().any(char::is_alphabetic) && !safety::plain_commit(seen) { seen } else { name }
}

/// Whether these words order, pay, send or delete. A search is sent too, and
/// can be sent as often as one likes.
pub fn commits(name: &str) -> bool {
    let name = shown_name(name);
    let w = words(name);
    let looks = ["search", "find", "filter", "tim", "loc"].iter().any(|p| has(&w, p));
    if looks && w.iter().all(|x| x == "submit" || !safety::commits(x)) && !any(&w, &["thanh toan", "dat hang", "xoa", "gui", "mua"]) {
        return false;
    }
    // Places in an app, not actions.
    if ["order alerts", "order summary", "order list", "order confirmation", "order tracking", "order management", "order updates", "order type", "order date", "order notes", "order total"].iter().any(|p| has(&w, p)) {
        return false;
    }
    safety::commits(name)
}

/// A button that only puts something away.
pub fn puts_away(name: &str) -> bool {
    let w = words(shown_name(name));
    matches!(w.first().map(String::as_str), Some("close" | "cancel" | "back" | "dong" | "huy")) && !any(&w, &["pay", "buy", "send", "delete", "submit", "dong y", "thanh toan"])
}

/// One button under two readings. The amount on it may change meanwhile.
pub fn same_name(a: &str, b: &str) -> bool {
    let [a, b] = [a, b].map(|t| words(&shown_name(t).chars().filter(|c| !c.is_ascii_digit()).collect::<String>()));
    !a.is_empty() && a == b
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_says_plainly_that_it_failed_or_went_through() {
        for t in [
            "Your card was declined.", "Payment failed", "Payment declined: use another card", "You have not been charged", "Card number is required", "Invalid card number", "Your message was not sent",
            "Thanh toán không thành công", "Thanh toan khong thanh cong", "Thẻ bị từ chối", "The bi tu choi", "Chưa trừ tiền", "chua tru tien", "Giao dịch thất bại", "Added to cart", "Đã thêm vào giỏ hàng", "Số thẻ không hợp lệ",
        ] {
            assert_eq!(said(t), Some(Said::Failed), "{t}");
        }
        for t in ["Thank you for your order!", "Order confirmed", "Payment received", "Đặt hàng thành công", "Dat hang thanh cong", "Message sent", "Thank you for your purchase"] {
            assert_eq!(said(t), Some(Said::Went), "{t}");
        }
        for t in ["Processing…", "Please wait", "Your payment is still pending", "Đang thanh toán", "Dang xu ly"] {
            assert_eq!(said(t), Some(Said::Busy), "{t}");
        }
        for t in [
            "", "If your card is declined, try another one", "Nếu thẻ bị từ chối, hãy dùng thẻ khác", "We could not confirm whether the payment failed", "Payment failed? Get our card", "Payment not completed yet", "Failed to load images",
            "Tải ảnh thất bại", "Payment has not failed", "Pay now", "Chưa đặt hàng thành công", "A verification code is required", "How to fix a declined card", "Cards from abroad are declined",
        ] {
            assert_eq!(said(t), None, "{t}");
        }
        assert_eq!(said_by(["Payment failed", "Order confirmed"].into_iter()), None);
        assert_eq!(said_by(["Payment failed", "Processing your new card"].into_iter()), None);
        assert_eq!(said_by(["Hello", "Payment failed"].into_iter()), Some(Said::Failed));
    }

    #[test]
    fn only_clear_words_of_the_user_ask_for_another_press() {
        for t in ["Press it again", "bấm lại đi", "Bam lai giup toi", "yes, try again", "Thanh toán lại nhé"] {
            assert!(wants_again(t), "{t}");
        }
        for t in ["", "yes", "ok", "go on", "đừng bấm lại", "Don't press it again", "không, để tôi thử lại", "should I pay again?", "được rồi"] {
            assert!(!wants_again(t), "{t}");
        }
        assert!(retries("Try again") && retries("Thử lại") && !retries("Pay now") && busy("Processing…") && pay_page("Checkout - Shop") && pay_page("Thanh toán") && !pay_page("Memory game"));
    }

    #[test]
    fn a_search_commits_nothing_and_a_payment_does() {
        for t in ["Search — search-submit", "Search", "Submit search", "Tìm kiếm", "Order Alerts 1", "Order Summary", "Continue"] {
            assert!(!commits(t), "{t}");
        }
        for t in ["Pay now", "Continue — pay-submit", "Submit", "Place order", "Find and delete", "Delete search history", "Gửi", "Đặt hàng"] {
            assert!(commits(t), "{t}");
        }
        assert!(same_name("Pay $51.25", "Pay $51.30") && cart_page("Giỏ hàng") && !cart_page("Cart - Checkout") && resubmits("Confirm Form Resubmission"));
        assert!(same_name("Pay now — btn-1", "pay now") && !same_name("★", "●") && puts_away("Close dialog") && !puts_away("Send back"));
    }
}
