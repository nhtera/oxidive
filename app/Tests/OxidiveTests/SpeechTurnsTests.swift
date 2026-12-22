import XCTest
@testable import Oxidive

final class SpeechTurnsTests: XCTestCase {
    /// Runs 50 ms steps; returns what happened and when.
    private func run(_ s: inout SpeechTurns, from t0: Double = 0, _ parts: [(secs: Double, peak: Float, speech: Double?)], held: Bool = false, words: String = "") -> [(Double, SpeechTurns.Act)] {
        var t = t0, out: [(Double, SpeechTurns.Act)] = [], open = s.inTurn
        for p in parts {
            for _ in 0..<Int((p.secs * 20).rounded()) {
                t += 0.05
                let a = s.hear(p.peak, at: t, speech: p.speech, held: held, open: open, words: words)
                if a == .begin { open = true }
                if a == .end { open = false }
                if a != .none { out.append((t, a)) }
            }
        }
        return out
    }

    func testQuietSpeechStartsATurnAndAPauseEndsIt() {
        var s = SpeechTurns()
        let a = run(&s, [(2, 0.003, 0), (0.5, 0.03, 0.9), (0.5, 0.045, 0.9), (2, 0.003, 0)])
        XCTAssertEqual(a.map(\.1), [.begin, .end])
        XCTAssertEqual(a[1].0, 4.5, accuracy: 0.11)
    }

    func testTalkAcrossTheRoomIsNoTurnUnlessThisMicrophoneIsQuiet() {
        var s = SpeechTurns()
        XCTAssertTrue(run(&s, [(1, 0.003, 0), (60, 0.035, 0.9)]).isEmpty)
        // The user holds the key and is as quiet as that: now it is their level.
        XCTAssertFalse(s.inTurn)
        for i in 0..<20 { _ = s.hear(0.034, at: 70 + Double(i) * 0.05, speech: 0.9, held: true, open: true) }
        _ = s.hear(0.003, at: 71.1, speech: 0, open: false)
        XCTAssertEqual(run(&s, from: 80, [(1, 0.003, 0), (1, 0.03, 0.9), (0.5, 0.003, 0)]).map(\.1), [.begin])
    }

    func testSomebodyNearerTakesTheTurnFromAQuietTelevision() {
        var s = SpeechTurns()
        let a = run(&s, [(1, 0.003, 0), (2, 0.05, 0.9), (1, 0.4, 0.9)])
        XCTAssertEqual(a.map(\.1), [.begin])
        XCTAssertEqual(a[0].0, 3.05, accuracy: 0.06)
        XCTAssertEqual(s.keep, 0.3, "only the nearer one's words")
        // A quiet person alone: all they said, at their first pause.
        var q = SpeechTurns()
        let b = run(&q, [(1, 0.003, 0), (2, 0.05, 0.9), (0.5, 0.003, 0)])
        XCTAssertEqual(b.map(\.1), [.begin])
        XCTAssertGreaterThan(q.keep, 2)
    }

    func testNoiseIsNoTurn() {
        var s = SpeechTurns()
        XCTAssertTrue(run(&s, [(1, 0.003, 0), (60, 0.2, 0.2), (0.2, 0.9, 0.3), (5, 0.003, 0)]).isEmpty)
    }

    func testTheTurnEndsWhileTheFanGoesOn() {
        var s = SpeechTurns()
        let a = run(&s, [(20, 0.1, 0.1), (2, 0.4, 0.9), (5, 0.1, 0.1)])
        XCTAssertEqual(a.map(\.1), [.begin, .end])
        XCTAssertLessThan(a[1].0, 23.7)
    }

    func testATelevisionBehindTheSpeakerDoesNotHoldTheTurn() {
        var s = SpeechTurns()
        let a = run(&s, [(1, 0.003, 0), (2, 0.4, 0.9), (1.6, 0.08, 0.9)])
        XCTAssertEqual(a.map(\.1), [.begin, .end])
    }

    func testATelevisionDoesNotInterruptTheRequestJustMade() {
        var s = SpeechTurns()
        XCTAssertEqual(run(&s, [(1, 0.05, 0.9), (2, 0.4, 0.9), (3.5, 0.05, 0.9)]).map(\.1), [.begin, .end])
        // The same person goes on, or says "dừng" a little quieter.
        XCTAssertEqual(run(&s, from: 6.5, [(0.5, 0.003, 0), (0.6, 0.15, 0.9)]).map(\.1), [.begin])
        // While the request is carried out the television goes on and on.
        var b = SpeechTurns(), open = false, begun = 0
        for i in 0..<600 {
            let t = Double(i) * 0.05
            let a = b.hear(t < 2 ? 0.4 : 0.05, at: t, speech: 0.9, open: open, busy: t > 2)
            if a == .begin { open = true; begun += 1 }
            if a == .end { open = false }
        }
        XCTAssertEqual(begun, 1)
        // Soon after, a quiet voice counts again.
        var q = SpeechTurns()
        XCTAssertEqual(run(&q, [(1, 0.003, 0), (2, 0.4, 0.9), (6, 0.003, 0), (1, 0.045, 0.9), (0.5, 0.003, 0)]).map(\.1), [.begin, .end, .begin])
    }

    func testAThinkingPauseAfterAnOpenWord() {
        var s = SpeechTurns()
        XCTAssertEqual(run(&s, [(1, 0.2, 0.9), (1.5, 0.003, 0), (1, 0.2, 0.9)], words: "mở ghi chú và").map(\.1), [.begin])
        for (w, p) in [("cuộn xuống", 1.5), ("", 1.5), ("zoom in", 1.5), ("scroll to the", 2.0), ("mua sắm gồm", 2.0), ("Turn on", 1.5), ("mở", 2.0)] { XCTAssertEqual(SpeechTurns.pause(after: w), p, w) }
        for (w, p) in [("cuộn xuống", 0.9), ("zoom in", 0.9), ("slide cuối", 0.9), ("cuộn xuống cuối", 2.0)] { XCTAssertEqual(SpeechTurns.pause(after: w, whole: true), p, w) }
        // 1.2 s to think in the middle of a sentence.
        var b = SpeechTurns()
        XCTAssertEqual(run(&b, [(1, 0.2, 0.9), (1.4, 0.003, 0), (1, 0.2, 0.9)], words: "mở ghi chú").map(\.1), [.begin])
    }

    func testAHeldKeyDecides() {
        var s = SpeechTurns()
        var t = 0.0, acts: [SpeechTurns.Act] = []
        for i in 0..<200 { t += 0.05; acts.append(s.hear(i < 20 ? 0.3 : 0.002, at: t, speech: 0, held: true, open: true)) }
        XCTAssertTrue(acts.allSatisfy { $0 == .none })
        // The key came up and closed the turn: the next one starts afresh.
        XCTAssertEqual(s.hear(0.002, at: t + 0.05, speech: 0, open: false), .none)
        XCTAssertFalse(s.inTurn)
        XCTAssertEqual(run(&s, from: t + 1, [(1, 0.2, 0.9)]).map(\.1), [.begin])
    }

    func testATurnHasALimit() {
        var s = SpeechTurns()
        let a = run(&s, [(100, 0.3, 0.9)])
        XCTAssertEqual(a.map(\.1), [.begin, .end])
        XCTAssertEqual(a[1].0, 60, accuracy: 0.6)
        XCTAssertEqual(run(&s, from: 101, [(1, 0.003, 0), (1, 0.3, 0.9)]).map(\.1), [.begin], "after a gap it listens again")
    }

    func testWithoutAClassifierLoudnessCounts() {
        var s = SpeechTurns()
        XCTAssertEqual(run(&s, [(1, 0.003, nil), (1, 0.1, nil), (2, 0.003, nil)]).map(\.1), [.begin, .end])
    }

    func testItsOwnVoiceIsNotAPerson() {
        var s = SpeechTurns(), e = Echo()
        for i in 0..<200 { e.plays(i % 5 == 0 ? 0.05 : 0.5, at: Double(i) * 0.05) }
        var acts: [SpeechTurns.Act] = [], open = false
        for i in 0..<200 {
            let t = Double(i) * 0.05, person: Float = i >= 120 && i < 150 ? 0.5 : 0
            let heard = max((i % 5 == 0 ? 0.05 : 0.5) * 0.3, person)
            let a = s.hear(heard, at: t, speech: 0.95, open: open, echo: e.expected(at: t, heard: heard))
            if a == .begin { open = true }
            if a == .end { open = false }
            if a != .none { acts.append(a) }
            if i < 118 { XCTAssertEqual(a, .none, "\(i)") }
        }
        XCTAssertEqual(acts.first, .begin, "a person over it is heard")
    }

    @MainActor func testASoundWithNoWordsIsPassedOver() {
        let s = Store()
        s.handsFreeTurn = true
        s.voiceStarted(); s.voiceEnded(); s.heardAll("")
        XCTAssertEqual(s.voice, .off)
        s.handsFreeTurn = false
        s.voiceStarted(); s.voiceEnded(); s.heardAll("")
        XCTAssertEqual(s.voice, .notHeard)
    }
}
