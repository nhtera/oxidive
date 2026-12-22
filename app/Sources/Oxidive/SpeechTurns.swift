import AVFoundation
import SoundAnalysis

/// Decides when a hands-free turn starts and ends, from the loudness of each
/// 50 ms of sound and whether it sounds like speech. Holds no clock and no
/// microphone, so it can be tested with numbers.
struct SpeechTurns {
    enum Act { case none, begin, end }

    /// Quieter than this is nothing, in any room (peak, 0…1).
    static let least: Float = 0.012
    /// An open microphone answers a voice only when it gets this loud: talk
    /// from across the room reaches 0.03 to 0.04 at a Mac's microphone.
    static let near: Float = 0.04
    /// The same for this user's microphone: one that gives a quieter sound is
    /// known from what they said with the talk key held.
    private(set) var close = SpeechTurns.near
    private var loudest: Float = 0
    /// A voice quieter than this may be a television: its turn opens at its
    /// first pause, so that somebody nearer can still take it.
    static let clear: Float = 0.1
    /// Since when such a voice has been heard, and how loud it is.
    private var faintAt: TimeInterval?
    private var faint: Float = 0
    var waiting: Bool { faintAt != nil }
    /// With `.begin`: how many seconds of what was just heard belong to it.
    private(set) var keep: TimeInterval = 1.2
    /// The turn began with such a voice, and nobody nearer took it over.
    private(set) var faintTurn = false
    /// Talk that asked for nothing, a television: how loud it gets, and when
    /// it was last heard. For a minute only a louder voice opens a turn.
    private var talk: Float = 0
    private var talkAt: TimeInterval = -1000
    static let remember: TimeInterval = 60
    private var byHand = false
    /// A turn never lasts longer than this.
    static let longest: TimeInterval = 60

    private(set) var inTurn = false
    /// The room's own noise: falls fast, rises slowly.
    private(set) var floor: Float = 0.006
    private var began: TimeInterval = 0
    /// The last sound of the person who speaks.
    private var lastVoice: TimeInterval = 0
    private var lastLoud: TimeInterval = -10
    private var loudSince: TimeInterval?
    /// How loud the person of this turn is: a television behind them is
    /// quieter and does not keep the turn open.
    private var speaker: Float = 0
    /// The last turn, until its request is carried out and a little longer.
    private var spokeAt: TimeInterval = -1000
    /// After a turn that ran into the limit: wait for a gap first.
    private var needsGap = false

    /// Whether it is worth asking if this is speech.
    func worthAsking(_ peak: Float, at t: TimeInterval) -> Bool {
        inTurn || peak >= Self.least || t - lastLoud < 1
    }

    /// `speech`: how sure the classifier is, or nil where there is none.
    /// `held`: a key or button keeps the turn open. `open`: the turn was not
    /// closed by anyone else. `busy`: the last request is still being carried
    /// out. `echo`: what Oxidive's own voice may sound like
    /// in the microphone now.
    mutating func hear(_ peak: Float, at t: TimeInterval, speech: Double?, held: Bool = false, open: Bool, busy: Bool = false, words: String = "", whole: Bool = false, echo: Float = 0) -> Act {
        // Speech is not the room's noise, however long it goes on.
        if peak < floor { floor += (peak - floor) * 0.2 } else if (speech ?? 0) < 0.5 { floor = min(0.3, floor * 1.01 + 0.00001) }
        let loud = peak >= max(Self.least, floor * 1.5, echo * 2)
        if loud { lastLoud = t }
        if byHand && !held {
            byHand = false
            if speaker > Self.least { close = min(Self.near, speaker * 0.5) }
        }
        if inTurn && !open { inTurn = false; loudSince = nil; spokeAt = t }
        if busy { spokeAt = max(spokeAt, t - Self.after) }
        if !inTurn && open {
            // A key or the button started it.
            faintAt = nil
            start(t, peak)
        }
        guard inTurn else {
            if let from = faintAt {
                if loud && peak >= max(Self.clear, faint * 3) {
                    // Somebody nearer speaks over it: only their words count.
                    faintAt = nil
                    keep = 0.3
                } else if loud && peak >= Self.clear || t - lastLoud >= 0.4 || t - from > 8 {
                    faintAt = nil
                    keep = t - from + 0.3
                } else {
                    if loud { faint = max(faint, peak) }
                    return .none
                }
                start(t, max(peak, faint))
                if keep == 0.3 { speaker = peak } else { faintTurn = true }
                lastVoice = lastLoud
                return .begin
            }
            if t - lastLoud > 0.25 { loudSince = nil; needsGap = false }
            if loudSince == nil { loudest = 0 }
            let over = t - talkAt < Self.remember ? talk * 1.3 : 0
            if over > 0 && loud && peak < over {
                // The television again; nothing of it counts as a beginning.
                if (speech ?? 0) >= 0.6 { talkAt = t }
                if loudSince == nil { return .none }
            }
            // Someone just spoke: a voice four times quieter is a television or
            // a person across the room, not them going on.
            if loud && loudSince == nil && peak >= speaker * background(t) { loudSince = t }
            if loudSince != nil { loudest = max(loudest, peak) }
            guard let since = loudSince, !needsGap, loudest >= max(close, over) else { return .none }
            let sure = speech.map { $0 >= (echo > 0 ? 0.75 : 0.6) } ?? (t - since >= (echo > 0 ? 0.4 : 0.15))
            guard sure, echo == 0 || t - since >= 0.2 else { return .none }
            if echo == 0 && speech != nil && loudest < Self.clear {
                faintAt = since
                faint = loudest
                return .none
            }
            // Over a television only their own words count.
            keep = over > 0 ? min(1.2, t - since + 0.3) : 1.2
            start(t, peak)
            if over > 0 { speaker = max(speaker, loudest) }
            // The words may be over by the time they are known to be words.
            lastVoice = lastLoud
            return .begin
        }
        if loud && peak > speaker { speaker += (peak - speaker) * 0.5 }
        if loud && peak >= speaker * 0.3 && (speech ?? 1) >= 0.35 { lastVoice = t }
        if held { lastVoice = t; byHand = true; return .none }
        if t - began > Self.longest {
            inTurn = false
            loudSince = nil
            spokeAt = t
            needsGap = true
            return .end
        }
        guard t - lastVoice >= Self.pause(after: words, whole: whole) else { return .none }
        inTurn = false
        loudSince = nil
        spokeAt = t
        return .end
    }

    /// How long after their request the last speaker's loudness counts in
    /// full; then it is soon forgotten: the next one may be said quietly.
    static let after: TimeInterval = 2

    private func background(_ t: TimeInterval) -> Float {
        Float(0.25 * pow(0.5, max(0, t - spokeAt - Self.after) / 1.5))
    }

    /// What was just heard asked for nothing.
    mutating func wasTalk(at t: TimeInterval) {
        talk = min(0.12, max(speaker, Self.near))
        talkAt = t
        inTurn = false
        loudSince = nil
        needsGap = true
    }

    private mutating func start(_ t: TimeInterval, _ peak: Float) {
        inTurn = true
        faintTurn = false
        began = t
        lastVoice = t
        speaker = peak
    }

    /// The quiet that ends a turn: short after a whole local command ("cuộn
    /// xuống"), longer after anything else, as people stop to think in the
    /// middle of a request, and longest when the last word asks for more
    /// ("mở ghi chú và …").
    static func pause(after words: String, whole: Bool = false) -> TimeInterval {
        let w = words.lowercased().split { !$0.isLetter }.suffix(2).map(String.init)
        let done = whole ? 0.9 : 1.5
        guard let last = w.last else { return done }
        let open: Set<String> = ["và", "rồi", "gồm", "với", "của", "cho", "vào", "là", "hoặc", "hay", "từ", "trong", "đến", "tới", "ừm", "à", "ờ", "mở", "tìm", "viết", "bấm", "nhấn", "gửi", "chữ", "phần", "cuối", "đầu",
                                 "and", "then", "with", "the", "a", "an", "to", "of", "for", "in", "on", "or", "from", "my", "um", "uh", "open", "find", "write", "click", "press", "send", "type"]
        // "scroll in", "zoom in", "log in" and "turn on" are whole.
        if ["in", "on"].contains(last), let before = w.dropLast().last, ["zoom", "log", "sign", "turn"].contains(before) { return done }
        // "Cuộn xuống cuối" goes on with "trang"; "slide cuối" does not.
        if whole, w.first == "slide" { return done }
        return open.contains(last) ? 2.0 : done
    }
}

/// How loud Oxidive's own voice may be in the microphone: what it plays,
/// times how much of that has been coming back.
struct Echo {
    /// Peak of each 50 ms that is played, with its time.
    private var played: [(at: TimeInterval, peak: Float)] = []
    /// Unknown until heard: as if all of it came back.
    private(set) var back: Float = 1
    private var ratios: [Float] = []

    mutating func plays(_ peak: Float, at t: TimeInterval) {
        played.append((t, peak))
        if played.count > 4000 { played.removeFirst(2000) }
    }

    mutating func hushed(at t: TimeInterval) { played.removeAll { $0.at > t } }

    /// The most that can be heard of it now. Sound takes up to 0.4 s through
    /// the output, the room and the input.
    mutating func expected(at t: TimeInterval, heard: Float) -> Float {
        let near = played.filter { $0.at > t - 0.45 && $0.at <= t + 0.05 }.map(\.peak).max() ?? 0
        guard near > 0 else { return 0 }
        if near > 0.05 {
            ratios.append(heard / near)
            if ratios.count > 60 { ratios.removeFirst() }
            // Most of the time only the echo is there: a person who joins in
            // moves the top of the list, not its middle.
            if ratios.count >= 8 { back = min(1, max(0.01, ratios.sorted()[ratios.count * 6 / 10] * 1.5)) }
        }
        return max(0.006, near * back)
    }
}

/// The Mac's own sound classifier: does this half second sound like speech?
/// It runs on this Mac and keeps nothing.
final class SpeechSense: NSObject, SNResultsObserving {
    private let queue = DispatchQueue(label: "speech-sense", qos: .userInitiated)
    private var analyzer: SNAudioStreamAnalyzer?
    private var position: AVAudioFramePosition = 0
    private let lock = NSLock()
    private var sure = 0.0
    private var at = Date.distantPast
    private(set) var works = true

    /// How sure it is, now; 0 when it has not listened for a moment, nil when
    /// this Mac has no classifier.
    var speech: Double? {
        lock.lock(); defer { lock.unlock() }
        guard works else { return nil }
        return Date().timeIntervalSince(at) < 0.6 ? sure : 0
    }

    func listen(_ b: AVAudioPCMBuffer) {
        queue.async { [weak self] in
            guard let self, self.works else { return }
            if self.analyzer == nil { self.open(b.format) }
            self.analyzer?.analyze(b, atAudioFramePosition: self.position)
            self.position += AVAudioFramePosition(b.frameLength)
        }
    }

    private func open(_ f: AVAudioFormat) {
        do {
            let r = try SNClassifySoundRequest(classifierIdentifier: .version1)
            r.windowDuration = CMTime(seconds: 0.5, preferredTimescale: 16000)
            r.overlapFactor = 0.8
            let a = SNAudioStreamAnalyzer(format: f)
            try a.add(r, withObserver: self)
            analyzer = a
        } catch { fail(error) }
    }

    private func fail(_ e: Error) {
        Log.app("no speech classifier, hands-free goes by loudness: \(e.localizedDescription)")
        lock.lock(); works = false; lock.unlock()
    }

    func request(_ request: SNRequest, didProduce result: SNResult) {
        guard let r = result as? SNClassificationResult else { return }
        let s = ["speech", "whispering", "shout", "child_speech"].compactMap { r.classification(forIdentifier: $0)?.confidence }.max() ?? 0
        lock.lock(); sure = s; at = Date(); lock.unlock()
    }

    func request(_ request: SNRequest, didFailWithError error: Error) { fail(error) }
}
