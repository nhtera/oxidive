@testable import Oxidive
import XCTest

/// Correcting the heard sentence, and when the bar gets out of the way.
final class CorrectTests: XCTestCase {
    func testWordsAddedToATaskAreNotItsTitleAndCannotBeCorrectedAfterIt() {
        let s = Store()
        s.voiceStarted()
        s.beginTask("Listening…", live: true)
        s.voiceEnded()
        s.heardAll("find a flight")
        XCTAssertEqual(s.task, "find a flight")
        XCTAssertFalse(s.heardAdds)
        XCTAssertTrue(s.canCorrect)
        s.voiceStarted()
        XCTAssertTrue(s.heardAdds)
        s.heardSoFar("a cheaper one")
        XCTAssertFalse(s.canCorrect, "still talking")
        s.voiceEnded()
        s.heardAll("a cheaper one")
        XCTAssertEqual(s.task, "find a flight")
        XCTAssertTrue(s.canCorrect)
        s.phase = .done
        XCTAssertFalse(s.canCorrect)
    }

    func testACorrectedTaskKeepsItsWordsAndDropsTheOldCommand() {
        let s = Store()
        s.voiceStarted()
        s.heardAll("open male", command: "Scroll")
        s.corrected("open Mail")
        s.beginTask("open Mail", said: true)
        XCTAssertEqual(s.heardText, "open Mail")
        XCTAssertNil(s.heardCommand)
        XCTAssertEqual(s.voice, .heard)
        s.heardSoFar("open male")
        XCTAssertEqual(s.heardText, "open Mail")
    }

    func testADroppedTurnLeavesNothing() {
        let s = Store()
        s.voiceStarted()
        s.heardSoFar("never mind")
        s.voiceDropped()
        XCTAssertEqual(s.voice, .off)
        XCTAssertEqual(s.heardText, "")
        s.heardAll("never mind")
        XCTAssertEqual(s.heardText, "")
    }

    func testTheBarRestsOnlyWhenNothingIsUnread() {
        let s = Store()
        XCTAssertTrue(AppDelegate.mayRest(s))
        XCTAssertEqual(AppDelegate.restDelay(s), 6)
        s.draft = "open"
        XCTAssertFalse(AppDelegate.mayRest(s), "typing")
        s.draft = ""
        s.notice = "Update ready"
        XCTAssertFalse(AppDelegate.mayRest(s))
        s.notice = nil
        s.phase = .done
        s.receipt = .init(outcome: "done", summary: String(repeating: "word ", count: 40), looks: 1, actions: 0, secs: 1)
        s.showReceipt = true
        XCTAssertTrue(AppDelegate.mayRest(s))
        XCTAssertEqual(AppDelegate.restDelay(s), 18, accuracy: 0.01, "long enough to read")
        s.receipt?.outcome = "needs_you"
        XCTAssertFalse(AppDelegate.mayRest(s), "the user has to see it")
        s.receipt = nil
        s.phase = .thinking
        XCTAssertFalse(AppDelegate.mayRest(s))
    }

    func testTheBarIsAsWideAsItNeeds() {
        let s = Store()
        XCTAssertEqual(CommandBarView.width(s), CommandBarView.short)
        s.resting = true
        XCTAssertEqual(CommandBarView.width(s), CommandBarView.height)
        s.resting = false
        s.draft = "find a train ticket to Hue"
        XCTAssertEqual(CommandBarView.width(s), CommandBarView.widest)
        s.draft = ""
        s.beginTask("open Mail")
        XCTAssertEqual(CommandBarView.width(s), CommandBarView.short)
        s.hold = "Send?"
        XCTAssertEqual(CommandBarView.width(s), CommandBarView.widest)
    }

    func testTheResultAndTheBarAreEquallyWide() {
        let s = Store()
        func both(_ w: CGFloat, _ why: String, line: UInt = #line) {
            XCTAssertEqual(CommandBarView.cardWidth(s), w, why, line: line)
            XCTAssertEqual(CommandBarView.width(s), w, why, line: line)
        }
        s.phase = .done
        s.receipt = .init(outcome: "done", summary: String(repeating: "a", count: 24), looks: 1, actions: 0, secs: 1)
        s.showReceipt = true
        both(CommandBarView.short, "a short answer")
        s.receipt?.summary += "a"
        both(CommandBarView.widest, "a longer one")
        s.receipt?.summary = "Done"
        s.showVoice(.heard, text: String(repeating: "a", count: 26))
        both(CommandBarView.short, "a short request")
        s.showVoice(.heard, text: String(repeating: "a", count: 27))
        both(CommandBarView.widest, "a longer one")
        s.showVoice(.off)
        s.correcting = true
        both(CommandBarView.widest, "the sentence is open for typing")
        s.correcting = false
        s.showVoice(.notHeard)
        both(CommandBarView.short, "not heard")
        s.showVoice(.off)
        s.draft = "find a train ticket to Hue"
        both(CommandBarView.widest, "a long draft")
        s.draft = ""
        s.selection = "text"
        both(CommandBarView.widest, "selected text")
        s.selection = nil
        s.mode = .guide
        both(CommandBarView.widest, "another mode")
        s.mode = .act
        s.receipt?.summary = String(repeating: "a", count: 60)
        s.showReceipt = false
        XCTAssertEqual(CommandBarView.width(s), CommandBarView.short, "dismissed")
        s.showReceipt = true
        s.phase = .thinking
        XCTAssertEqual(CommandBarView.width(s), CommandBarView.short, "the next task runs")
    }

    func testAQuestionStandsAlone() {
        let s = Store()
        XCTAssertTrue(CommandBarView.showsBar(s))
        s.beginTask("open Mail")
        s.phase = .holding
        s.hold = "Send?"
        s.holdKind = "confirm"
        XCTAssertFalse(CommandBarView.showsBar(s))
        s.showVoice(.listening)
        XCTAssertTrue(CommandBarView.showsBar(s), "the user is speaking")
        s.showVoice(.notHeard)
        XCTAssertTrue(CommandBarView.showsBar(s))
        s.showVoice(.heard)
        XCTAssertFalse(CommandBarView.showsBar(s))
        s.draft = "to An"
        XCTAssertTrue(CommandBarView.showsBar(s), "Return must not press Go while the user types")
        s.draft = ""
        s.asking = true
        XCTAssertTrue(CommandBarView.showsBar(s), "the shortcut brings the box")
        s.asking = false
        s.holdKind = "needs_you"
        XCTAssertTrue(CommandBarView.showsBar(s), "the answer is typed there")
    }

    func testAResultStandsAloneUntilTheUserAsksAgain() {
        let s = Store()
        s.phase = .done
        s.receipt = .init(outcome: "done", summary: "Done", looks: 1, actions: 0, secs: 1)
        s.showReceipt = true
        XCTAssertFalse(CommandBarView.showsBar(s))
        s.asking = true
        XCTAssertTrue(CommandBarView.showsBar(s), "the shortcut or the button")
        s.asking = false
        s.showVoice(.listening)
        XCTAssertTrue(CommandBarView.showsBar(s), "the user is speaking")
        s.showVoice(.off)
        s.draft = "and"
        XCTAssertTrue(CommandBarView.showsBar(s))
        s.draft = ""
        s.showReceipt = false
        XCTAssertTrue(CommandBarView.showsBar(s), "dismissed")
        s.asking = true
        s.beginTask("open Mail")
        XCTAssertFalse(s.asking, "the next result stands alone again")
    }

    func testNoRawNamesOnScreen() {
        XCTAssertEqual(Store.plain("AXScrollArea"), "scroll area")
        XCTAssertEqual(Store.plain("Click AXButton"), "Click button")
        XCTAssertEqual(Store.plain("Click “TAXES”"), "Click “TAXES”")
        XCTAssertTrue(OverlayView.vast(CGRect(x: 0, y: 80, width: 1100, height: 800), on: CGSize(width: 1512, height: 982)))
        XCTAssertFalse(OverlayView.vast(CGRect(x: 0, y: 80, width: 600, height: 40), on: CGSize(width: 1512, height: 982)))
    }

    func testTheBarStaysWhileItIsNeeded() {
        let s = Store()
        XCTAssertFalse(AppDelegate.mayShrink(s), "nothing runs")
        s.voiceStarted()
        s.beginTask("Listening…", live: true)
        XCTAssertFalse(AppDelegate.mayShrink(s), "listening")
        s.voiceEnded()
        XCTAssertFalse(AppDelegate.mayShrink(s), "the words are not in yet")
        s.heardAll("open Mail")
        XCTAssertTrue(AppDelegate.mayShrink(s))
        s.correcting = true
        XCTAssertFalse(AppDelegate.mayShrink(s))
        s.correcting = false
        s.draft = "and"
        XCTAssertFalse(AppDelegate.mayShrink(s), "typing")
        s.draft = ""
        s.hold = "Send?"
        XCTAssertFalse(AppDelegate.mayShrink(s))
        s.hold = nil
        s.phase = .paused
        XCTAssertFalse(AppDelegate.mayShrink(s))
        s.phase = .acting
        s.mode = .guide
        XCTAssertFalse(AppDelegate.mayShrink(s), "the user follows the bar")
    }

    func testLongSentencesStayLonger() {
        XCTAssertEqual(AppDelegate.shrinkDelay(heard: "open Mail", note: false), 2)
        XCTAssertEqual(AppDelegate.shrinkDelay(heard: "open Mail", note: false, hung: true), 2)
        XCTAssertEqual(AppDelegate.shrinkDelay(heard: "", note: false, hung: true), 0.3)
        XCTAssertEqual(AppDelegate.shrinkDelay(heard: Array(repeating: "a", count: 15).joined(separator: " "), note: false), 3, accuracy: 0.001)
        XCTAssertEqual(AppDelegate.shrinkDelay(heard: Array(repeating: "a", count: 80).joined(separator: " "), note: true), 6.5, accuracy: 0.001)
    }
}
