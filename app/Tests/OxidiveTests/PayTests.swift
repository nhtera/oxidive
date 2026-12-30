import XCTest
@testable import Oxidive

/// The payment lines on a hold card, from the core's own event.
final class PayTests: XCTestCase {
    override func setUp() { UserDefaults.standard.set("vi", forKey: "uiLanguage") }
    override func tearDown() { UserDefaults.standard.removeObject(forKey: "uiLanguage") }

    func testTheCardSaysHowMuchAndWhatPays() {
        XCTAssertEqual(Pay(["amount": "199.000 ₫", "total": true, "method": "Ví MoMo", "was": ""])?.line, "Tổng tiền: 199.000 ₫ · Ví MoMo")
        XCTAssertEqual(Pay(["amount": "199 CUTO", "total": false, "method": "", "was": ""])?.line, "Giá đang hiện: 199 CUTO")
        XCTAssertEqual(Pay(["amount": "$61.25", "total": true, "method": "", "was": "$51.25"])?.line, "Tổng tiền: $61.25 (trước đó $51.25)")
        XCTAssertEqual(Pay(["amount": "", "total": false, "method": "", "was": ""])?.line, "Không đọc được số tiền. Xem lại trang trước khi đồng ý.")
        XCTAssertNil(Pay(nil), "a card that is no payment has no payment line")
    }

    func testAChangedAmountIsSaidInTheUsersLanguage() {
        XCTAssertEqual(L("The amount changed. Click “Đặt hàng”"), "Số tiền đã đổi. " + L("Click “Đặt hàng”"))
        XCTAssertEqual(L("This could happen twice: a button like this was pressed already. Click “Đặt hàng”"), "Việc này có thể xảy ra hai lần: một nút như vậy đã được bấm rồi. " + L("Click “Đặt hàng”"))
    }
}
