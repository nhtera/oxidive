import XCTest
@testable import Oxidive

final class BareVerbTests: XCTestCase {
    func testAVerbAloneIsAskedAbout() {
        for (t, q) in ["Open.": "Open what?", "mở": "Mở gì?", "Mở đi!": "Mở gì?", "Bạn mở giúp tôi với": "Mở gì?", "please open": "Open what?", "Tìm": "Tìm gì?", "write": "Write what?"] {
            XCTAssertEqual(BareVerb.verb(t).map(BareVerb.question), q, t)
        }
    }

    func testAnythingWithAThingIsATask() {
        for t in ["mở Notes", "open Mail", "mở nó", "open it", "Safari", "đóng", "gửi", "đọc", "dừng", "stop", "undo", "hoàn tác", "scroll down", "", "ok", "giúp tôi"] { XCTAssertNil(BareVerb.verb(t), t) }
    }

    func testTheAnswerIsMadeWhole() {
        XCTAssertEqual(BareVerb.whole("mở", "Notes"), "mở Notes")
        XCTAssertEqual(BareVerb.whole("open", "the Mail app"), "open the Mail app")
        XCTAssertEqual(BareVerb.whole("mở", "mở Notes"), "mở Notes")
        XCTAssertEqual(BareVerb.whole("mở", "dừng"), "dừng")
        XCTAssertEqual(BareVerb.whole("open", "find the invoice"), "find the invoice")
    }

    func testANewRecipeWritesOverNone() {
        XCTAssertEqual(Recipes.free("Gửi a/b", among: []), "Gửi a-b")
        XCTAssertEqual(Recipes.free("Gửi a/b", among: ["gửi a-b"]), "Gửi a-b 2")
        XCTAssertEqual(Recipes.free("x", among: ["x", "x 2"]), "x 3")
    }
}
