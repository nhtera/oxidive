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

    func clear() {
        waiting = []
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
            out(v)
        }
    }
}
