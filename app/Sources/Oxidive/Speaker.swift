import AVFoundation
import OxidiveObjC

/// When Oxidive's own voice stops talking, as best known: hands-free
/// listening waits until then so it does not hear itself.
enum Talking {
    static var until = Date.distantPast
    /// What is played now cannot be told from other voices (the Mac's own
    /// voice, which gives no samples).
    static var unknown = false
    private static var echoes = Echo()

    /// Samples at 24 kHz that play from `start` on.
    static func plays(_ s: UnsafeBufferPointer<Float>, from start: Date) {
        let t = start.timeIntervalSinceReferenceDate
        for i in stride(from: 0, to: s.count, by: 1200) {
            echoes.plays(s[i..<min(s.count, i + 1200)].reduce(0) { max($0, abs($1)) }, at: t + Double(i) / 24000)
        }
    }

    static func echo(at t: TimeInterval, heard: Float) -> Float { echoes.expected(at: t, heard: heard) }

    static func hushed() {
        until = .distantPast
        unknown = false
        echoes.hushed(at: Date().timeIntervalSinceReferenceDate)
        #if DEBUG
        MicCapture.hushTest()
        #endif
    }
    static var now: Bool { Date() < until }
    /// The iPhone asked, so it gets the voice and this Mac stays silent:
    /// sound (PCM16 mono at 24 kHz) or words to read out. False: say it here.
    static var elsewhere: ((Said) -> Bool)?
    enum Said { case begin, sound(Data), words(String) }
}

/// Plays the planner's spoken replies (PCM16 mono at 24 kHz) as they arrive.
final class Speaker {
    private let engine = AVAudioEngine()
    private let player = AVAudioPlayerNode()
    private let format = AVAudioFormat(commonFormat: .pcmFormatFloat32, sampleRate: 24000, channels: 1, interleaved: false)!
    private var started = false
    /// When what was handed over so far has been played.
    private var playsUntil = Date.distantPast

    func play(base64 data: String) {
        guard let bytes = Data(base64Encoded: data), bytes.count >= 2, Talking.elsewhere?(.sound(bytes)) != true else { return }
        if !started {
            engine.attach(player)
            engine.connect(player, to: engine.mainMixerNode, format: format)
            started = true
        }
        // The engine stops when the output device changes (headphones in or
        // out); playing on a stopped engine raises and ends the app.
        var ok = false
        if let failure = OXTry({ ok = self.ensureRunning() }) {
            Log.app("audio exception in reply voice: \(failure)")
            return
        }
        guard ok else { return }
        let n = bytes.count / 2
        guard let buf = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: AVAudioFrameCount(n)), let out = buf.floatChannelData?[0] else { return }
        buf.frameLength = AVAudioFrameCount(n)
        bytes.withUnsafeBytes { raw in
            let src = raw.bindMemory(to: Int16.self)
            for i in 0..<n { out[i] = Float(Int16(littleEndian: src[i])) / 32768 }
        }
        let secs = Double(n) / 24000
        let from = max(playsUntil, Date())
        playsUntil = from.addingTimeInterval(secs)
        Talking.unknown = false
        Talking.until = playsUntil.addingTimeInterval(0.3)
        Talking.plays(UnsafeBufferPointer(start: out, count: n), from: from)
        if let failure = OXTry({ self.player.scheduleBuffer(buf, completionHandler: nil) }) {
            Log.app("audio exception scheduling the reply voice: \(failure)")
        }
    }

    /// Stop talking at once (on Stop).
    func hush() {
        Talking.hushed()
        playsUntil = .distantPast
        guard started else { return }
        _ = OXTry {
            self.player.stop()
            if self.engine.isRunning { self.player.play() }
        }
    }

    private func ensureRunning() -> Bool {
        if !engine.isRunning {
            engine.reset()
            guard (try? engine.start()) != nil else { return false }
        }
        if !player.isPlaying { player.play() }
        return true
    }
}
