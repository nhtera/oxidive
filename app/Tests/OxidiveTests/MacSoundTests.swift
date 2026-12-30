import XCTest
@testable import Oxidive

final class MacSoundTests: XCTestCase {
    private func tone(_ secs: Double, _ level: Int16) -> [Int16] { (0..<Int(secs * 16000)).map { $0 % 2 == 0 ? level : -level } }

    func testTheRingKeepsTheLastTwoMinutesAndCountsGapsAsSilence() {
        var r = SoundRing()
        XCTAssertTrue(r.last(10, now: 5).isEmpty)
        for i in 1...150 { r.add(tone(1, Int16(i)), at: Double(i)) }
        XCTAssertEqual(r.last(500, now: 150).count, 120 * 16000)
        XCTAssertEqual(r.last(2, now: 150).first, 149)
        // Nothing came for 5 s, then a second of sound.
        r.add(tone(1, 900), at: 156)
        let s = r.last(6, now: 156)
        XCTAssertEqual(s.count, 6 * 16000)
        XCTAssertEqual(s[16000], 0)
        XCTAssertEqual(s.last.map { abs($0) }, 900)
        // Long after the last sound there is nothing left of it.
        XCTAssertTrue(r.last(10, now: 200).isEmpty)
        XCTAssertEqual(r.last(10, now: 160).count, 6 * 16000)
    }

    private func feed(_ p: inout SoundParts, _ secs: Double, _ level: Int16, _ speech: Double?) -> [[Int16]] {
        (0..<Int(secs * 10)).compactMap { _ in p.add(tone(0.1, level), speech: speech) }
    }

    func testAPartEndsAtAPauseAndMusicIsDropped() {
        var p = SoundParts()
        XCTAssertTrue(feed(&p, 5, 0, 0).isEmpty)
        XCTAssertTrue(feed(&p, 2, 5000, 0.9).isEmpty)
        let said = feed(&p, 1, 0, 0)
        XCTAssertEqual(said.count, 1)
        // What was said, the pause, and a moment before.
        XCTAssertEqual(Double(said[0].count) / 16000, 2.9, accuracy: 0.11)
        XCTAssertTrue(feed(&p, 3, 5000, 0.1).isEmpty)
        XCTAssertTrue(feed(&p, 1, 0, 0).isEmpty)
        // Somebody who never pauses is told in parts too.
        XCTAssertEqual(feed(&p, 31, 5000, 0.9).count, 2)
    }

    func testLongSoundIsCutWhereItIsQuietAndSilenceIsLeftOut() {
        let all = tone(14, 4000) + tone(1, 0) + tone(20, 4000)
        let p = SoundParts.pieces(all)
        XCTAssertEqual(p.reduce(0) { $0 + $1.count }, all.count)
        XCTAssertTrue((14...15).contains(Double(p[0].count) / 16000))
        XCTAssertTrue(p.allSatisfy { $0.count <= 20 * 16000 })
        XCTAssertTrue(SoundParts.pieces(tone(60, 5)).isEmpty)
        XCTAssertTrue(SoundParts.pieces([]).isEmpty)
    }

    func testTheHelperIsAskedInLinesAndADeadOneSaysNothing() {
        let h = SpeechHelper("sh -c 'echo \"{\\\"ready\\\": true}\"; while read l; do echo \"{\\\"text\\\": \\\"hello\\\"}\"; done'")
        XCTAssertEqual(h?.words(tone(1, 100)), "hello")
        XCTAssertEqual(h?.words(tone(1, 100)), "hello")
        XCTAssertNil(SpeechHelper("false"))
        let once = SpeechHelper("sh -c 'echo \"{\\\"ready\\\": true}\"'")
        XCTAssertNil(once?.words(tone(1, 100)))
    }

    func testAnExcludedAppThatTheRecordingDoesNotLeaveOutIsFound() {
        let running: [(name: String, pid: pid_t)] = [("Google Chrome", 10), ("Google Chrome", 11)]
        XCTAssertEqual(MacSound.stillIn(running, [10]).map(\.pid), [11])
        XCTAssertTrue(MacSound.stillIn(running, [10, 11, 12]).isEmpty)
        XCTAssertTrue(MacSound.stillIn([], []).isEmpty)
    }

    func testAnAppThatAnotherProgramStartedDoesNotStandAlone() throws {
        let p = Process()
        p.executableURL = URL(fileURLWithPath: "/bin/sleep")
        p.arguments = ["5"]
        try p.run()
        defer { p.terminate() }
        XCTAssertFalse(MacSound.standsAlone(p.processIdentifier))
        XCTAssertFalse(MacSound.standsAlone(-1))
        let finder = try XCTUnwrap(NSRunningApplication.runningApplications(withBundleIdentifier: "com.apple.finder").first)
        XCTAssertTrue(MacSound.standsAlone(finder.processIdentifier))
    }

    /// The Mac's sound is being written down; a phone's turn begins, ends, and
    /// its words come in; then the Mac's sound is begun again. Never two at once.
    func testAPhonesTurnComesBeforeTheMacsSound() {
        let turns = SoundTurns(), talk = UserTalk(), lock = NSLock()
        turns.step = 0.02
        var log: [String] = [], tell: ((String?) -> Void)?, making = false
        func add(_ s: String) { lock.withLock { log.append(s) } }
        func all() -> [String] { lock.withLock { log } }
        func until(_ n: Int) { let end = Date().addingTimeInterval(5); while all().count < n, Date() < end { RunLoop.main.run(until: Date().addingTimeInterval(0.01)) } }
        talk.phoneWords = { making }
        talk.onPhone = { add("phone begins"); turns.giveWay() }
        DispatchQueue.global().async {
            let t = turns.words({ DispatchQueue.main.sync { talk.now } }) { done in
                add("Mac begins")
                lock.withLock { tell = done }
                return { add("Mac breaks off"); done("half") }
            }
            add("Mac says \(t ?? "nothing")")
        }
        until(1)
        talk.phone = true
        until(3)
        RunLoop.main.run(until: Date().addingTimeInterval(0.2))
        XCTAssertEqual(all(), ["Mac begins", "phone begins", "Mac breaks off"], "it waits while the phone speaks")
        (making, talk.phone) = (true, false)
        RunLoop.main.run(until: Date().addingTimeInterval(0.2))
        XCTAssertEqual(all().count, 3, "and until its words are in")
        making = false
        until(4)
        lock.withLock { tell }?("the whole")
        until(5)
        XCTAssertEqual(all().suffix(2), ["Mac begins", "Mac says the whole"])
        // The key at the Mac counts as well.
        talk.atMac = { true }
        XCTAssertTrue(talk.now)
    }

    /// Somebody who speaks for long is not cut into; the Mac's sound goes without words.
    func testTheMacsSoundNeverBeginsInTheMiddleOfALongTurn() {
        let turns = SoundTurns()
        (turns.step, turns.steps) = (0.01, 5)
        XCTAssertNil(turns.words({ true }) { _ in XCTFail("it began"); return {} })
        // One that begins in the very moment that this does.
        var asked = 0, stopped = 0
        XCTAssertNil(turns.words({ asked += 1; return asked > 1 }) { done in { stopped += 1; done(nil) } })
        XCTAssertEqual(stopped, 1)
    }

    func testWhatIsSaidBeforeAPauseIsKept() {
        var s = SaidParts()
        XCTAssertEqual(s.text, "")
        for t in ["The train", "The train leaves at nine.", "", "Take platform three.", "Bring a ticket."] { s.add(t) }
        XCTAssertEqual(s.text, "The train leaves at nine. Take platform three. Bring a ticket.")
    }
}
