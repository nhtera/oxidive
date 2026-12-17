import AVFoundation
import OxidiveObjC

/// Plays the planner's spoken replies (PCM16 mono at 24 kHz) as they arrive.
final class Speaker {
    private let engine = AVAudioEngine()
    private let player = AVAudioPlayerNode()
    private let format = AVAudioFormat(commonFormat: .pcmFormatFloat32, sampleRate: 24000, channels: 1, interleaved: false)!
    private var started = false

    func play(base64 data: String) {
        guard let bytes = Data(base64Encoded: data), bytes.count >= 2 else { return }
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
        if let failure = OXTry({ self.player.scheduleBuffer(buf, completionHandler: nil) }) {
            Log.app("audio exception scheduling the reply voice: \(failure)")
        }
    }

    /// Stop talking at once (on Stop).
    func hush() {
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
