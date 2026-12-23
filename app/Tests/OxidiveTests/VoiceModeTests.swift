import Carbon.HIToolbox
import Testing
@testable import Oxidive

@Suite struct VoiceModeTests {
    /// Presses as (seconds, down); the "still held" question is asked where
    /// the app's timer would ask it.
    private func run(_ presses: [(Double, Bool)], alone: Bool = true, otherAt: Double? = nil) -> [TalkKey.Move] {
        var events: [(Double, Int)] = presses.map { ($0.0, $0.1 ? 0 : 1) }
        events += presses.filter(\.1).map { ($0.0 + TalkKey.tap, 2) }
        if let otherAt { events.append((otherAt, 3)) }
        var k = TalkKey()
        return events.sorted { $0.0 < $1.0 }.map { t, e in
            switch e {
            case 0: k.down(t, alone: alone)
            case 1: k.up(t)
            case 2: k.held(t)
            default: k.other()
            }
        }.filter { $0 != .none }
    }

    @Test func aHoldTalksAndSends() {
        #expect(run([(0, true), (2, false)]) == [.ready, .talk, .send])
    }

    @Test func oneTapDoesNothing() {
        #expect(run([(0, true), (0.1, false)]) == [.ready, .drop])
    }

    @Test func twoTapsSwitch() {
        #expect(run([(0, true), (0.08, false), (0.2, true), (0.28, false)]) == [.ready, .drop, .ready, .toggle])
    }

    @Test func aSlowSecondTapDoesNot() {
        #expect(run([(0, true), (0.08, false), (0.5, true), (0.58, false)]) == [.ready, .drop, .ready, .drop])
    }

    @Test func threeTapsSwitchOnce() {
        let m = run([(0, true), (0.06, false), (0.15, true), (0.21, false), (0.3, true), (0.36, false)])
        #expect(m.filter { $0 == .toggle }.count == 1)
    }

    @Test func aTapThenAHoldTalks() {
        #expect(run([(0, true), (0.08, false), (0.2, true), (1.5, false)]) == [.ready, .drop, .ready, .talk, .send])
    }

    @Test func aSpecialCharacterIsNeitherATapNorSpeech() {
        #expect(run([(0, true), (0.1, false)], otherAt: 0.05) == [.ready, .drop])
        // Typed while held: the turn that had begun is dropped, not sent.
        #expect(run([(0, true), (1, false)], otherAt: 0.6) == [.ready, .talk, .drop])
        // A character between two taps.
        #expect(!run([(0, true), (0.06, false), (0.2, true), (0.26, false)], otherAt: 0.1).contains(.toggle))
        // With Command or Left Option down it is a shortcut.
        #expect(run([(0, true), (0.1, false), (0.2, true), (0.3, false)], alone: false).isEmpty)
    }

    @Test func aDroppedTurnIsNotSentWhenTheKeyComesUp() {
        var k = TalkKey()
        _ = k.down(0, alone: true); _ = k.held(TalkKey.tap)
        k.forget()
        #expect(k.up(1) == .none)
        #expect(k.down(2, alone: true) == .ready)
    }

    @Test func aKeyMacOSKeepsIsTaken() {
        let keys = [SystemKeys.Key(code: kVK_Space, modifiers: controlKey, enabled: true), SystemKeys.Key(code: kVK_Space, modifiers: optionKey, enabled: false)]
        #expect(SystemKeys.taken(kVK_Space, controlKey, in: keys))
        #expect(!SystemKeys.taken(kVK_Space, optionKey, in: keys))
        #expect(!SystemKeys.taken(kVK_Space, optionKey | shiftKey, in: keys))
    }

    @Test func theHintNamesOnlyKeysThatWork() {
        #expect(VoiceMode.hint("off", tap: true, off: true).contains("⌥⇧Space"))
        #expect(!VoiceMode.hint("off", tap: true, off: false).contains("⌥"))
        #expect(!VoiceMode.hint("push", tap: false, off: true).contains("double"))
        do {
            for m in VoiceMode.allCases { for t in [true, false] { for o in [true, false] {
                #expect(Lang.vi[VoiceMode.hint(m.rawValue, tap: t, off: o)] != nil)
            } } }
        }
    }
}
