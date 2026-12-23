import XCTest
@testable import Oxidive
import OxidiveLink

final class HoldAboutTests: XCTestCase {
    private var was: Any?
    override func setUp() { was = UserDefaults.standard.object(forKey: "uiLanguage") }
    override func tearDown() { language(nil) }
    private func language(_ l: String?) {
        var d = UserDefaults.standard.volatileDomain(forName: UserDefaults.argumentDomain)
        d["uiLanguage"] = l
        UserDefaults.standard.setVolatileDomain(d, forName: UserDefaults.argumentDomain)
    }
    private func words(_ a: [String: Any]) -> String { HoldAbout.words(["ev": "hold", "text": "Press cmd+backspace", "about": a]) }

    func testTheNamesTheCountAndTheFolder() {
        language("vi")
        XCTAssertEqual(words(["deed": "delete", "items": ["a.txt"], "count": 1, "place": "oxidive-thu"]), "Sẽ xoá: a.txt, trong “oxidive-thu”")
        XCTAssertEqual(words(["deed": "delete", "items": ["a", "b", "c"], "count": 12, "place": "Tải về"]), "Sẽ xoá: a, b, c và 9 mục nữa, trong “Tải về”")
        language("en")
        XCTAssertEqual(words(["deed": "delete", "items": ["a"], "count": 3, "place": ""]), "To be deleted: a and 2 more")
    }

    func testItSaysWhenItDoesNotKnow() {
        language("en")
        XCTAssertEqual(words(["deed": "delete", "items": [String](), "count": 0, "place": "Inbox"]), "Oxidive could not read what will be deleted. Look at “Inbox” on the Mac first.")
        XCTAssertTrue(words(["deed": "send", "place": ""]).contains("to whom"))
        XCTAssertTrue(words(["deed": "pay", "place": ""]).contains("how much"))
        XCTAssertEqual(HoldAbout.words(["text": "Type “example.com” and press Return"]), "")
        language("vi")
        for d in ["delete", "send", "pay"] { XCTAssertFalse(words(["deed": d, "place": "x"]).contains("could"), d) }
    }

    func testTheDialogsWordsAndNoTricksInAName() {
        language("en")
        XCTAssertEqual(words(["deed": "delete", "question": "Delete “Trip”?", "items": ["x"], "count": 1]), "The dialog asks: “Delete “Trip”?”")
        XCTAssertEqual(words(["deed": "delete", "items": ["a\n\u{202E}txt.exe"], "count": 1, "place": ""]), "To be deleted: a txt.exe")
    }

    func testTheCardAndItsLineComeAndGoTogether() {
        let s = Store()
        s.apply(["ev": "hold", "kind": "confirm", "text": "Press cmd+backspace", "about": ["deed": "delete", "items": ["a.txt"], "count": 1, "place": ""]])
        XCTAssertTrue(s.holdAbout.contains("a.txt"))
        s.apply(["ev": "hold", "kind": "confirm", "text": "Type “x” and press Return"])
        XCTAssertEqual(s.holdAbout, "")
    }

    func testThePhonesCardNamesItToo() {
        language("vi")
        let e: [String: Any] = ["ev": "hold", "kind": "confirm", "text": "Press cmd+backspace", "x": -1, "y": -1, "w": 0, "h": 0,
                                "about": ["deed": "delete", "items": ["a.txt"], "count": 1, "place": "thu"]]
        var s = PhoneStory()
        guard case .hold(let h)? = s.take(e, display: .init(width: 1000, height: 600)).last else { return XCTFail() }
        XCTAssertTrue(h.text.hasPrefix("Sẽ xoá: a.txt, trong “thu”\n"), h.text)
    }

    func testThePhoneIsToldTheAmountToo() {
        language("en")
        var s = PhoneStory()
        let e: [String: Any] = ["ev": "hold", "kind": "confirm_unchecked", "text": "Click “Pay now”", "x": 0, "y": 0, "w": 0, "h": 0, "pay": ["amount": "$51.25", "total": true, "method": "Visa 4242", "was": ""]]
        guard case .hold(let h)? = s.take(e, display: .init(width: 1000, height: 600)).last else { return XCTFail("no card") }
        XCTAssertEqual(h.text, L("Click “Pay now”") + "\n" + L("Total") + ": $51.25 · Visa 4242")
    }
}
