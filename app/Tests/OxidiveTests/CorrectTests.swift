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
        XCTAssertEqual(AppDelegate.shrinkDelay(heard: Array(repeating: "a", count: 15).joined(separator: " "), note: false), 3, accuracy: 0.001)
        XCTAssertEqual(AppDelegate.shrinkDelay(heard: Array(repeating: "a", count: 80).joined(separator: " "), note: true), 6.5, accuracy: 0.001)
    }
}
