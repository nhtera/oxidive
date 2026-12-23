import Foundation

/// The microphone level the bar moves with. The voice path pushes the peak of
/// each buffer (about 20 a second) and the views read it once per drawn frame.
/// It is deliberately not @Published: every push would redraw the whole bar.
/// Main thread only.
final class VoiceMeter {
    static let shared = VoiceMeter()

    /// Scaled level (0…1) above which a buffer counts as somebody speaking.
    static let speech = 0.35
    /// Drawing runs this far behind the microphone, so there is nearly always
    /// a next sample to move towards instead of a jump.
    private static let lag = 0.08
    /// 30 pictures a second: the levels come 20 times a second, and a screen
    /// that draws 120 would only cost the task its processor time.
    static let frame = 1.0 / 30
    private static let rise = 0.03
    private static let fall = 0.16

    private var samples: [(at: TimeInterval, level: Double)] = []
    /// When speech was last heard, for "no sound from the microphone".
    private(set) var lastSpeech: TimeInterval = 0
    /// When there was last any sound worth drawing.
    private(set) var lastSound: TimeInterval = 0

    /// Peak amplitude to 0…1 on a decibel scale: -46 dB is still, -6 dB full.
    /// Loudness is heard in decibels; on a linear scale quiet voices and
    /// Bluetooth microphones barely move the bars.
    static func scale(_ peak: Float) -> Double {
        guard peak.isFinite, peak > 0 else { return 0 }
        return min(1, max(0, (20 * log10(Double(peak)) + 46) / 40))
    }

    /// The raw peak (0…1) of one microphone buffer.
    func push(_ peak: Float, at now: TimeInterval = Date().timeIntervalSinceReferenceDate) {
        let target = Self.scale(peak)
        if target >= Self.speech { lastSpeech = now }
        if target > 0.05 { lastSound = now }
        let from = samples.last.map { now - $0.at > 0.3 ? 0 : $0.level } ?? 0
        let dt = samples.last.map { max(0, now - $0.at) } ?? 0.05
        let tau = target > from ? Self.rise : Self.fall
        samples.append((now, from + (target - from) * (1 - exp(-dt / tau))))
        samples.removeAll { now - $0.at > 3 }
    }

    /// The level to draw at `now`, or as it was `ago` seconds earlier.
    func drawn(at now: TimeInterval, ago: TimeInterval = 0) -> Double {
        level(at: now - Self.lag - ago)
    }

    private func level(at t: TimeInterval) -> Double {
        guard let last = samples.last else { return 0 }
        // A buffer a little late holds the level; the microphone closed or
        // stalled settles it to still.
        if t >= last.at { return last.level * exp(-max(0, t - last.at - 0.1) / Self.fall) }
        guard let i = samples.lastIndex(where: { $0.at <= t }) else { return 0 }
        let a = samples[i], b = samples[i + 1]
        return a.level + (b.level - a.level) * (t - a.at) / max(b.at - a.at, 0.001)
    }
}
