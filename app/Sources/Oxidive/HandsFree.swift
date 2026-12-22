import AVFoundation

/// Hands-free voice: the microphone stays open and a short pause after
/// speech ends the turn, with no key to hold. Turns go the same way as with
/// the talk key (a task, or words added to a running one). Oxidive's own
/// voice does not start a turn; someone who talks over it does, and it
/// stops talking.
final class HandsFree {
    private let voice: Voice
    /// The words of the turn so far, where they are known before its end.
    var words: () -> String = { "" }
    /// Those words are a whole local command, as the core reads them.
    var whole: () -> Bool = { false }
    /// A request is being carried out.
    var busy: () -> Bool = { false }
    private var on = false
    /// The turn began over Oxidive's own voice, some of which is in it.
    private(set) var overOwn = false
    private var turns = SpeechTurns()
    /// The turn that opens now is a quiet voice's, maybe a television's.
    var faint: Bool { on && turns.faintTurn }

    /// The last turn asked for nothing.
    func wasTalk() { turns.wasTalk(at: Date().timeIntervalSinceReferenceDate) }
    private let sense = SpeechSense()
    private var maxPeak: Float = 0
    private var peakLogged = Date()

    init(voice: Voice) {
        self.voice = voice
        voice.onLevel = { [weak self] p, b in self?.level(p, b) }
    }

    func setEnabled(_ enabled: Bool) {
        guard enabled != on else { return }
        on = enabled
        turns = SpeechTurns()
        if enabled { voice.openHandsFree() } else { voice.closeHandsFree() }
        Log.app("hands-free listening \(enabled ? "on" : "off")")
    }

    private func level(_ peak: Float, _ buf: AVAudioPCMBuffer) {
        guard on else { return }
        let now = Date(), t = now.timeIntervalSinceReferenceDate
        if ProcessInfo.processInfo.environment["OXIDIVE_LOG_LEVELS"] != nil {
            maxPeak = max(maxPeak, peak)
            if now.timeIntervalSince(peakLogged) > 1 {
                Log.app(String(format: "hands-free peak %.3f, room %.3f, speech %.2f", maxPeak, turns.floor, sense.speech ?? -1))
                maxPeak = 0
                peakLogged = now
            }
        }
        if turns.worthAsking(peak, at: t) { sense.listen(buf) }
        // The Mac's own voice gives no sound to compare with: wait for it.
        let echo = Talking.echo(at: t, heard: peak)
        if Talking.now && Talking.unknown && !voice.turnOpen { return }
        switch turns.hear(peak, at: t, speech: sense.speech, held: voice.held, open: voice.turnOpen, busy: busy(), words: words(), whole: whole(), echo: echo) {
        case .begin:
            overOwn = echo > 0
            if overOwn { Log.app("spoken to while speaking: hushed") }
            voice.beginTurn(keep: turns.keep)
        case .end: voice.endTurn()
        case .none: break
        }
        voice.keepLonger = turns.waiting
    }
}
