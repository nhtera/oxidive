@testable import Oxidive
import XCTest

final class HeardTests: XCTestCase {
    private func heard(_ s: Store, _ text: String, done: Bool, command: String? = nil) {
        var e: [String: Any] = ["ev": "heard", "text": text, "done": done]
        if let command { e["command"] = command }
        s.apply(e)
    }

    func testASpokenTaskTakesItsWordsAsTitle() {
        let s = Store()
        s.voiceStarted()
        s.beginTask("Listening…", live: true)
        XCTAssertEqual(s.voice, .listening, "the task runs already; the microphone is still open")
        s.heardSoFar("mở máy")
        XCTAssertEqual(s.heardText, "mở máy")
        XCTAssertFalse(s.heardFinal)
        s.voiceEnded()
        XCTAssertEqual(s.voice, .recognising)
        heard(s, "Mở máy tính", done: false)
        XCTAssertEqual(s.task, "Mở máy tính")
        heard(s, "Mở máy tính.", done: true)
        XCTAssertEqual(s.voice, .heard)
        XCTAssertTrue(s.heardFinal)
        s.heardSoFar("mở máy")
        XCTAssertEqual(s.heardText, "Mở máy tính.", "late partial words do not undo the final ones")
        s.beginTask("typed")
        XCTAssertEqual(s.voice, .off)
        XCTAssertEqual(s.heardText, "")
    }

    func testNothingHeardIsSaidPlainlyAndGoesAway() {
        let s = Store()
        s.voiceStarted()
        s.beginTask("Listening…", live: true)
        s.voiceEnded()
        heard(s, "", done: true)
        XCTAssertEqual(s.voice, .notHeard)
        XCTAssertEqual(s.heardText, "")
        XCTAssertNotEqual(s.task, "Listening…")
        s.apply(["ev": "done", "outcome": "needs_you", "summary": "Say it again", "actions": 0])
        XCTAssertFalse(s.showReceipt, "the bar says it; no second card")
        let gone = expectation(description: "off again")
        DispatchQueue.main.asyncAfter(deadline: .now() + 4.3) { gone.fulfill() }
        wait(for: [gone], timeout: 6)
        XCTAssertEqual(s.voice, .off)
    }

    func testWhyThereAreNoWordsComesAlongAndIsTranslated() {
        let s = Store()
        s.voiceStarted()
        s.voiceEnded()
        let why = "The speech service did not answer in time. Say it again."
        s.apply(["ev": "heard", "text": "", "done": true, "why": why])
        XCTAssertEqual(s.heardWhy, why)
        s.apply(["ev": "heard", "text": "open", "done": false])
        XCTAssertNil(s.heardWhy)
        for w in [why, "This Mac cannot reach the speech service. Check its internet connection, then say it again.", "The speech service did not take the sound. Try again in a moment."] {
            XCTAssertNotNil(Lang.vi[w], w)
        }
    }

    func testTheLogLineOfAPhoneTurnHasNoWords() {
        var p = PhoneSound()
        let tone = (0..<800).flatMap { i in withUnsafeBytes(of: Int16(i % 2 == 0 ? 3277 : -3277).littleEndian, Array.init) }
        for _ in 0..<40 { p.add(Data(tone)) }
        XCTAssertEqual(p.line(engine: "live", words: 3, why: nil), "iPhone voice: 2.0 s, average 0.1000, peak 0.100, 16000 Hz, engine live, 3 words")
        XCTAssertEqual(PhoneSound().line(engine: "live", words: 0, why: nil), "iPhone voice: 0.0 s, average 0.0000, peak 0.000, 16000 Hz, engine live, nothing heard")
        XCTAssertTrue(p.line(engine: "live", words: 0, why: "It is slow.").hasSuffix("no words: It is slow."))
    }

    func testANewTurnIsNotEndedByTheLastOnesTimer() {
        let s = Store()
        s.voiceStarted()
        s.heardAll("")
        s.voiceStarted()
        s.heardAll("")
        s.voiceStarted()
        let later = expectation(description: "timers over")
        DispatchQueue.main.asyncAfter(deadline: .now() + 4.3) { later.fulfill() }
        wait(for: [later], timeout: 6)
        XCTAssertEqual(s.voice, .listening)
    }

    func testTheCommandTheWordsBecame() {
        let s = Store()
        s.voiceStarted()
        s.voiceEnded()
        heard(s, "cuộn xuống", done: true, command: "Cuộn xuống")
        XCTAssertEqual(s.heardCommand, "Cuộn xuống")
        s.beginTask("cuộn xuống", said: true)
        XCTAssertEqual(s.heardText, "cuộn xuống", "the task is these words")
        XCTAssertEqual(s.voice, .heard)
    }

    func testATasksOwnWordsAreShownButNotHandedOnAgain() {
        let s = Store()
        s.voiceStarted()
        s.beginTask("Listening…", live: true)
        s.voiceEnded()
        s.apply(["ev": "heard", "text": "mở máy tính", "done": true, "task": true])
        XCTAssertEqual(s.heardText, "mở máy tính")
        XCTAssertFalse(s.heardDone, "else the words go back to the task as an addition")
        XCTAssertEqual(s.heard, "")
        s.apply(["ev": "heard", "text": "dừng lại", "done": true])
        XCTAssertTrue(s.heardDone, "a turn of the voice lane is handed on")
    }

    /// Buffers of a microphone make one unbroken sound: a slow sine stays a
    /// slow sine across their joints, and quiet stays quiet.
    func testTheResamplerLeavesNoClickBetweenBuffers() {
        for (rate, frames) in [(16000.0, 800), (24000, 1200), (44100, 2205), (48000, 512), (48000, 1), (8000, 400)] {
            var r = Resampler()
            var out: [Int16] = []
            let total = Int(rate), all = (0..<total).map { Float(0.5 * sin(2 * .pi * 50 * Double($0) / rate)) }
            for from in stride(from: 0, to: total, by: frames) {
                // Loud rubbish right before the buffer, as memory may hold.
                let mem = [Float](repeating: 9, count: 4) + all[from..<min(total, from + frames)]
                mem.withUnsafeBufferPointer { out += r.pcm16(UnsafeBufferPointer(rebasing: $0[4...]), rate: rate) }
            }
            XCTAssertEqual(Double(out.count), 16000, accuracy: 3, "\(rate)/\(frames)")
            let jump = zip(out, out.dropFirst()).map { abs(Int($0) - Int($1)) }.max() ?? 0
            XCTAssertLessThan(jump, 400, "\(rate)/\(frames)")
        }
    }

    func testTheRecorderShowsTheSoundTheWordsAndWhoWroteThemDown() {
        let s = Store()
        s.beginTask("Listening…", live: true)
        s.apply(["ev": "step", "entry": ["action": "listen", "args": ["seconds": 2.4, "level": 0.312, "language": "vi-VN"], "result": ["ok": true]] as [String: Any]])
        s.apply(["ev": "step", "entry": ["action": "heard", "args": ["text": "mở máy tính"], "result": ["ok": true, "by": "planner", "ms_after_key_up": 184.0] as [String: Any]] as [String: Any]])
        s.apply(["ev": "step", "entry": ["action": "heard", "args": ["text": ""], "result": ["ok": false, "error": "no clear words, so nothing was done"] as [String: Any]] as [String: Any]])
        s.apply(["ev": "step", "entry": ["action": "user_adds", "args": ["text": "rẻ hơn"], "result": ["ok": true]] as [String: Any]])
        XCTAssertEqual(s.recorder.map(\.detail), ["2.4 s · level 31% · vi-VN", "“mở máy tính”", "", "“rẻ hơn”"])
        XCTAssertTrue(s.recorder[1].how.hasSuffix("184 ms after you stopped"))
        XCTAssertFalse(s.recorder[2].ok)
        XCTAssertEqual(s.recorder[2].result, "no clear words, so nothing was done")
    }

    /// A card is answered by the user: a click, a key, or "go" said with the
    /// talk key held. Overheard talk answers none that sends or allows.
    @MainActor func testOverheardGoAnswersNoCard() {
        for kind in ["confirm", "confirm_unchecked", "permission", "injection"] {
            XCTAssertFalse(AppDelegate.goCounts(handsFree: true, holdKind: kind), kind)
            XCTAssertTrue(AppDelegate.goCounts(handsFree: false, holdKind: kind), kind)
        }
        XCTAssertTrue(AppDelegate.goCounts(handsFree: true, holdKind: "needs_you"))
    }
}
