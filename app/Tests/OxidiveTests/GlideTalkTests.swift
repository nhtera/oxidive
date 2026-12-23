import XCTest
@testable import Oxidive

final class GlideTalkTests: XCTestCase {
    private func on() -> [String: Any] { ["ev": "glide", "on": true] }
    private func off(_ next: String? = nil) -> [String: Any] {
        var e: [String: Any] = ["ev": "glide", "on": false]
        if let next { e["next"] = next }
        return e
    }
    private let done: [String: Any] = ["ev": "done", "summary": ""]

    func testATurnWithNoScrollIsAnOrdinaryOne() {
        var g = GlideTalk()
        XCTAssertFalse(g.begin(byKey: true, local: true))
        XCTAssertEqual(g.end("mở Safari"), .nothing)
        _ = g.event(on())
        _ = g.event(done)
        XCTAssertFalse(g.begin(byKey: true, local: true), "the scroll is over")
    }

    func testWordsGoToTheScroll() {
        var g = GlideTalk()
        _ = g.event(on())
        XCTAssertTrue(g.begin(byKey: true, local: true))
        XCTAssertEqual(g.end(" nhanh hơn "), .tell("nhanh hơn"))
        XCTAssertEqual(g.end("nhanh hơn"), .nothing, "once")
        // A key tapped with no words is told too: it stops the scroll.
        XCTAssertTrue(g.begin(byKey: true, local: true))
        XCTAssertEqual(g.end(""), .tell(""))
    }

    func testStopThatAlreadyWorkedIsNotSaidAgain() {
        var g = GlideTalk()
        _ = g.event(on())
        _ = g.begin(byKey: true, local: true)
        _ = g.event(off())
        XCTAssertNil(g.event(done))
        XCTAssertEqual(g.end("Dừng lại."), .nothing)
    }

    func testARequestSaidOverTheScrollStartsOnceAfterIt() {
        var g = GlideTalk()
        _ = g.event(on())
        _ = g.begin(byKey: true, local: true)
        XCTAssertEqual(g.end("mở Safari"), .tell("mở Safari"))
        XCTAssertNil(g.event(off("mở Safari")), "not while its task still runs")
        XCTAssertEqual(g.event(done), "mở Safari")
        XCTAssertNil(g.event(done), "once")
    }

    func testAScrollThatEndedByItselfMidTurn() {
        var g = GlideTalk()
        _ = g.event(on())
        _ = g.begin(byKey: true, local: false)
        _ = g.event(off())
        _ = g.event(done)
        XCTAssertEqual(g.end("mở Safari"), .submit("mở Safari"))
        _ = g.event(on())
        _ = g.begin(byKey: false, local: false)
        _ = g.event(off())
        XCTAssertEqual(g.end("như các bạn thấy ở đây"), .nothing, "a presenter's talk is no request")
    }

    func testACoreThatRestartedForgetsTheScroll() {
        var g = GlideTalk()
        _ = g.event(on())
        _ = g.event(off("mở Safari"))
        _ = g.event(["ev": "error", "fatal": true])
        XCTAssertNil(g.event(done))
        XCTAssertFalse(g.gliding)
    }

    func testNavigationShowsNoReceipt() {
        let s = Store()
        s.beginTask("cuộn xuống")
        s.apply(["ev": "navigated", "what": "Cuộn xuống"])
        s.apply(["ev": "done", "summary": "Cuộn xuống"])
        XCTAssertFalse(s.showReceipt)
        XCTAssertEqual(s.phase, .done)
        s.beginTask("mở Notes")
        s.apply(["ev": "done", "summary": "Notes is open"])
        XCTAssertTrue(s.showReceipt)
    }
}
