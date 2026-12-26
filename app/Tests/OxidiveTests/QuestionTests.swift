import AppKit
import SwiftUI
import XCTest
@testable import Oxidive

/// A question must not be answered by keys meant for another app, nor by a
/// click that was on its way before the card was there.
@MainActor
final class QuestionTests: XCTestCase {
    /// The real bar with a question, far outside every screen and never key.
    private func bar(_ kind: String = "confirm", _ answered: @escaping (Bool) -> Void, said: @escaping (String) -> Void = { _ in }) -> (BarPanel, Store) {
        let store = Store()
        store.beginTask("x")
        store.phase = .holding
        store.holdKind = kind
        QuestionGuard.shared.show(at: ProcessInfo.processInfo.systemUptime)
        store.hold = "Press “Send”?"
        let p = Windows.commandBar(CommandBarView(store: store, submit: said, stop: {}, pauseOrResume: {}, answer: answered))
        p.yes = { answered(true) }
        p.setFrameOrigin(NSPoint(x: -9000, y: -9000))
        p.orderFrontRegardless()
        RunLoop.main.run(until: Date().addingTimeInterval(0.3))
        return (p, store)
    }

    private func key(_ p: NSWindow, _ code: UInt16, _ s: String, at t: TimeInterval, again: Bool = false) {
        let e = NSEvent.keyEvent(with: .keyDown, location: .zero, modifierFlags: [], timestamp: t, windowNumber: p.windowNumber, context: nil, characters: s, charactersIgnoringModifiers: s, isARepeat: again, keyCode: code)!
        p.sendEvent(e)
        RunLoop.main.run(until: Date().addingTimeInterval(0.05))
    }

    private var now: TimeInterval { ProcessInfo.processInfo.systemUptime }

    override func tearDown() { QuestionGuard.shared.end() }

    func testReturnAsTheQuestionAppearsAnswersNothing() {
        for kind in ["confirm", "confirm_unchecked", "needs_you"] {
            var got: [Bool] = []
            let (p, store) = bar(kind) { got.append($0) }
            defer { p.orderOut(nil); _ = store }
            key(p, 36, "\r", at: now)
            key(p, 76, "\u{3}", at: now)
            // Held down since before: only repeats arrive, however late.
            key(p, 36, "\r", at: now + 5, again: true)
            XCTAssertEqual(got, [], kind)
        }
    }

    /// While the bar moves to its new shape the question is out of sight.
    func testNothingAnswersAQuestionBeforeItIsSeen() {
        let g = QuestionGuard()
        g.show(at: .infinity)
        g.pressed(at: 105); g.typed(at: 105)
        XCTAssertTrue(g.isUp)
        XCTAssertFalse(g.clickCounts(at: 106, byMouse: true)); XCTAssertFalse(g.clickCounts(at: 106, byMouse: false))
        XCTAssertFalse(g.accepts(at: 110, isRepeat: false)); XCTAssertFalse(g.came(before: 110))
        g.show(at: 200)
        g.pressed(at: 200.3); XCTAssertFalse(g.clickCounts(at: 200.6, byMouse: true))
        g.pressed(at: 200.5); XCTAssertTrue(g.clickCounts(at: 200.6, byMouse: true))
        XCTAssertTrue(g.came(before: 200.1)); XCTAssertTrue(g.accepts(at: 201.1, isRepeat: false))
    }

    /// The bar gives the keyboard back by going out for a moment; the shape
    /// under it must not get it then.
    func testTheMovingShapeNeverTakesTheKeyboard() {
        let p = BarMorph().make()
        XCTAssertFalse(p.canBecomeKey); XCTAssertFalse(p.canBecomeMain)
    }

    func testAFreshReturnAfterASecondSaysYesAndEscSaysNoAtOnce() {
        var got: [Bool] = []
        let (p, store) = bar { got.append($0) }
        defer { p.orderOut(nil); _ = store }
        key(p, 53, "\u{1b}", at: now)
        XCTAssertEqual(got, [false])
        key(p, 36, "\r", at: now + 1.2)
        XCTAssertEqual(got, [false, true])
    }

    func testWordsTypedForAnotherAppAreNotSentAsTheAnswer() {
        var got: [Bool] = [], said: [String] = []
        let (p, store) = bar("needs_you", { got.append($0) }, said: { said.append($0) })
        defer { p.orderOut(nil) }
        func box(_ v: NSView) -> NSTextField? { (v as? NSTextField).flatMap { $0.isEditable ? $0 : nil } ?? v.subviews.lazy.compactMap(box).first }
        p.makeFirstResponder(box(p.contentView!))
        let t = now
        // Typing that began before the question and goes on for three seconds.
        for i in 0..<12 { key(p, 0, "a", at: t + Double(i) * 0.25) }
        key(p, 36, "\r", at: t + 3)
        XCTAssertEqual(got, []); XCTAssertEqual(said, []); XCTAssertEqual(store.draft, String(repeating: "a", count: 12))
        // After a pause the user means the question.
        store.draft = "4711"
        RunLoop.main.run(until: Date().addingTimeInterval(0.1))
        key(p, 36, "\r", at: t + 5)
        XCTAssertEqual(got, [], "words are an answer, not a yes"); XCTAssertEqual(said, ["4711"])
    }

    func testTheRulesOfTime() {
        let g = QuestionGuard()
        XCTAssertTrue(g.accepts(at: 5, isRepeat: false), "no question: nothing to guard")
        g.show(at: 10)
        XCTAssertFalse(g.accepts(at: 10.9, isRepeat: false))
        XCTAssertTrue(g.accepts(at: 11.1, isRepeat: false))
        XCTAssertFalse(g.accepts(at: 20, isRepeat: true))
        // An answer typed after a look at the question goes without a wait.
        g.typed(at: 13); g.typed(at: 13.2)
        XCTAssertTrue(g.accepts(at: 13.4, isRepeat: false))
        XCTAssertFalse(g.clickCounts(at: 10.3, byMouse: false))
        g.pressed(at: 10.3)
        XCTAssertFalse(g.clickCounts(at: 10.6, byMouse: true), "the button went down too early")
        g.pressed(at: 10.7)
        XCTAssertTrue(g.clickCounts(at: 10.8, byMouse: true))
        // Another question starts over.
        g.show(at: 14)
        XCTAssertFalse(g.accepts(at: 14.5, isRepeat: false))
        XCTAssertFalse(g.came(before: 13.9)); XCTAssertTrue(g.came(before: 14.1))
        XCTAssertFalse(QuestionGuard.canSayYes(49, typing: true)); XCTAssertTrue(QuestionGuard.canSayYes(49, typing: false))
    }
}
