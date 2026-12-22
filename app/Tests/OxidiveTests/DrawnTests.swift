import AppKit
import SwiftUI
import XCTest
@testable import Oxidive

/// The core refuses to click on Oxidive's own bar. It has to know the drawn
/// pieces: too little and it presses Stop, too much and clicks beside a short
/// bar are refused for nothing.
@MainActor
final class DrawnTests: XCTestCase {
    private func pieces(_ set: (Store) -> Void, then change: ((Store) -> Void)? = nil) -> [CGRect] {
        let store = Store()
        set(store)
        var got: [CGRect] = []
        let p = Windows.commandBar(CommandBarView(store: store, submit: { _ in }, stop: {}, pauseOrResume: {}, answer: { _ in }, drawn: { got = $0 }))
        p.setFrame(NSRect(x: -9000, y: -9000, width: 508, height: 400), display: true)
        p.orderFrontRegardless()
        defer { p.orderOut(nil) }
        RunLoop.main.run(until: Date().addingTimeInterval(0.4))
        if let change {
            change(store)
            RunLoop.main.run(until: Date().addingTimeInterval(0.6))
        }
        return got.sorted { $0.minY < $1.minY }
    }

    private func check(_ r: CGRect?, width: CGFloat, _ why: String, line: UInt = #line) {
        guard let r else { return XCTFail(why, line: line) }
        XCTAssertEqual(r.width, width, accuracy: 1, why, line: line)
        XCTAssertEqual(r.midX, 254, accuracy: 1, why, line: line)
    }

    func testEveryPieceIsReportedAsWideAsItIsDrawn() {
        let idle = pieces { _ in }
        XCTAssertEqual(idle.count, 1)
        check(idle.first, width: CommandBarView.short, "the short bar")

        let result: (Store) -> Void = { $0.phase = .done; $0.receipt = .init(outcome: "done", summary: "Done", looks: 1, actions: 0, secs: 1); $0.showReceipt = true }
        let done = pieces(result)
        XCTAssertEqual(done.count, 1)
        check(done.first, width: CommandBarView.short, "a result alone")

        let again = pieces(result, then: { $0.asking = true })
        XCTAssertEqual(again.count, 2)
        check(again.first, width: CommandBarView.short, "the result")
        check(again.last, width: CommandBarView.short, "the bar the user asked for under it")

        let heard = pieces { $0.beginTask("x"); $0.showVoice(.heard, text: "open Mail", final: true); $0.step = 1 }
        XCTAssertEqual(heard.count, 2)
        check(heard.last, width: CommandBarView.short, "the bar under the heard sentence")

        let asked = pieces { $0.beginTask("x"); $0.phase = .holding; $0.holdKind = "confirm"; $0.hold = "Send?" }
        XCTAssertEqual(asked.count, 1)
        check(asked.first, width: CommandBarView.widest, "a question alone")

        XCTAssertEqual(pieces { $0.beginTask("x"); $0.compact = true }.count, 1, "the pill")
        XCTAssertEqual(pieces { $0.resting = true }.first?.width ?? 0, CommandBarView.height, accuracy: 1)
    }

    func testABarOpenedDuringATaskIsReportedAtItsNewWidth() {
        let r = pieces({ $0.beginTask("x"); $0.step = 1 }, then: { $0.opened = true })
        check(r.last, width: CommandBarView.widest, "opened: Stop is at its right end")
    }

    func testAQuestionThatNeedsWordsHasItsBoxReady() {
        let store = Store()
        store.beginTask("x")
        let p = Windows.commandBar(CommandBarView(store: store, submit: { _ in }, stop: {}, pauseOrResume: {}, answer: { _ in }))
        p.setFrame(NSRect(x: -9000, y: -9000, width: 508, height: 400), display: true)
        p.orderFrontRegardless()
        defer { p.orderOut(nil) }
        RunLoop.main.run(until: Date().addingTimeInterval(0.3))
        XCTAssertFalse(p.firstResponder is NSTextView, "the short bar has no box")
        store.phase = .holding
        store.holdKind = "needs_you"
        store.hold = "Type the code"
        RunLoop.main.run(until: Date().addingTimeInterval(0.4))
        XCTAssertTrue(p.firstResponder is NSTextView)
    }

    func testPiecesOnTheScreen() {
        let window = NSRect(x: 100, y: 30, width: 508, height: 200)
        let r = DrawnPieces.onScreen([CGRect(x: 94, y: 138, width: 320, height: 38), .zero], window: window, screenHeight: 1000)
        XCTAssertEqual(r, [CGRect(x: 190, y: 904, width: 328, height: 46)])
        XCTAssertFalse(r[0].contains(CGPoint(x: 150, y: 920)), "beside the short bar")
        XCTAssertEqual(DrawnPieces.onScreen([], window: window, screenHeight: 1000), [CGRect(x: 100, y: 770, width: 508, height: 200)], "not measured yet")
        XCTAssertEqual(DrawnPieces.onScreen([], window: .zero, screenHeight: 1000), [])
    }
}
