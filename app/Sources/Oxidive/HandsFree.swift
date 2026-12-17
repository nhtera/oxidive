import Foundation

/// Hands-free voice: the microphone stays open and a short pause after
/// speech ends the turn, with no key to hold. Turns go the same way as with
/// the talk key (a task, or words added to a running one). While Oxidive's
/// own voice talks it does not start a turn, so it never takes its own
/// reply for a request.
final class HandsFree {
    private let voice: Voice
    private var on = false
    private var loudSince: Date?
    private var quietSince: Date?
    private var inTurn = false
    /// Level that counts as speech (peak, 0…1) and the times that make a turn.
    private let speechLevel: Float = Float(ProcessInfo.processInfo.environment["OXIDIVE_SPEECH_LEVEL"] ?? "") ?? 0.06
    private let startAfter: TimeInterval = 0.15
    private let endAfter: TimeInterval = 0.9
    private var maxPeak: Float = 0
    private var peakLogged = Date()

    init(voice: Voice) {
        self.voice = voice
        voice.onLevel = { [weak self] p in self?.level(p) }
    }

    func setEnabled(_ enabled: Bool) {
        guard enabled != on else { return }
        on = enabled
        if enabled { voice.openHandsFree() } else { voice.closeHandsFree() }
        Log.app("hands-free listening \(enabled ? "on" : "off")")
    }

    private func level(_ peak: Float) {
        guard on else { return }
        let now = Date()
        if ProcessInfo.processInfo.environment["OXIDIVE_LOG_LEVELS"] != nil {
            maxPeak = max(maxPeak, peak)
            if now.timeIntervalSince(peakLogged) > 1 {
                Log.app(String(format: "hands-free peak %.3f", maxPeak))
                maxPeak = 0
                peakLogged = now
            }
        }
        if Talking.now && !inTurn {
            loudSince = nil
            return
        }
        if peak >= speechLevel {
            quietSince = nil
            if !inTurn, loudSince != nil, let q = quietSince, now.timeIntervalSince(q) > 0.25 { loudSince = nil }
            if loudSince == nil { loudSince = now }
            if !inTurn, let s = loudSince, now.timeIntervalSince(s) >= startAfter {
                inTurn = true
                voice.beginTurn()
            }
        } else {
            // Speech dips between syllables: forget a start only after a
            // real gap.
            if !inTurn {
                if quietSince == nil { quietSince = now }
                if let q = quietSince, now.timeIntervalSince(q) > 0.25 { loudSince = nil }
                return
            }
            if inTurn {
                if quietSince == nil { quietSince = now }
                if let q = quietSince, now.timeIntervalSince(q) >= endAfter {
                    inTurn = false
                    quietSince = nil
                    voice.endTurn()
                }
            }
        }
    }
}
