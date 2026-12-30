import Foundation
import Gateway
import OxidiveLink

/// Keeps what is said into a phone in order. Writing a sentence down takes up
/// to a few seconds after it ends, and the next one would wipe it out. So the
/// next one waits here, sound and all, until the words of the one before have
/// been handed on. Main thread.
final class PhoneTurns {
    private let out: (VoiceInput) -> Void
    /// Nil when nothing is being written down, else how long to wait for it at most.
    private let busy: () -> Double?
    private var waiting: [VoiceInput] = []
    private var late: DispatchWorkItem?
    /// One was handed on that has not ended yet.
    private var open = false

    init(busy: @escaping () -> Double?, out: @escaping (VoiceInput) -> Void) { (self.busy, self.out) = (busy, out) }

    func take(_ v: VoiceInput) {
        if v == .drop, let i = waiting.lastIndex(of: .begin) {
            // None of it was used yet.
            waiting.removeSubrange(i...)
            if waiting.isEmpty { late?.cancel(); late = nil }
            return
        }
        waiting.append(v)
        go()
    }

    /// The words that were waited for are there.
    func free() { if late != nil { go() } }

    /// A turn that has begun is dropped, or its end would never come.
    func clear() {
        waiting = []
        if open { open = false; out(.drop) }
        late?.cancel()
        late = nil
    }

    private func go(anyway: Bool = false) {
        var anyway = anyway
        if anyway || busy() == nil { late?.cancel(); late = nil }
        while let v = waiting.first {
            if v == .begin, !anyway, let secs = busy() {
                guard late == nil else { return }
                let w = DispatchWorkItem { [weak self] in self?.late = nil; self?.go(anyway: true) }
                late = w
                return DispatchQueue.main.asyncAfter(deadline: .now() + secs, execute: w)
            }
            if v == .begin { anyway = false }
            waiting.removeFirst()
            switch v {
            case .begin: open = true
            case .end, .drop: open = false
            default: break
            }
            out(v)
        }
    }
}

/// How much was said into a phone and how loud, for the log. Never the words.
struct PhoneSound {
    static let rate = 16000
    private var samples = 0, squares = 0.0, peak = 0

    mutating func add(_ pcm: Data) {
        pcm.withUnsafeBytes { raw in
            for i in 0..<raw.count / 2 {
                let v = Int(Int16(littleEndian: raw.loadUnaligned(fromByteOffset: i * 2, as: Int16.self)))
                squares += Double(v * v)
                peak = max(peak, abs(v))
            }
            samples += raw.count / 2
        }
    }

    func line(engine: String, words: Int, why: String?) -> String {
        let average = samples == 0 ? 0 : (squares / Double(samples)).squareRoot() / 32768
        return String(format: "iPhone voice: %.1f s, average %.4f, peak %.3f, %d Hz, engine %@, ", Double(samples) / Double(Self.rate), average, Double(peak) / 32768, Self.rate, engine)
            + (words > 0 ? "\(words) words" : why.map { "no words: \($0)" } ?? "nothing heard")
    }
}
