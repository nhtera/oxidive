import AVFoundation
import AppKit
import OxidiveObjC

/// Push-to-talk: while Right Option is held, the microphone is captured,
/// converted to 16 kHz mono PCM16 and handed over in 100 ms chunks.
final class Voice {
    var onStart: (() -> Void)?
    var onChunk: ((String) -> Void)?
    var onEnd: (() -> Void)?
    /// The microphone's own buffers, for the Mac's built-in recognizer.
    var onBuffer: ((AVAudioPCMBuffer) -> Void)?
    /// Why the microphone could not start, in words for the bar.
    var onProblem: ((String) -> Void)?
    /// The permission was just given: the next hold will listen.
    var onAllowed: (() -> Void)?
    /// The microphone (an Audio Queue; see MicCapture for why not
    /// AVAudioEngine).
    private lazy var mic = MicCapture { [weak self] buf in self?.tapped(buf) }
    private var watchdog: Timer?
    private var startedAt = Date()
    private var restarts = 0
    /// Where the next 16 kHz sample falls in the next microphone buffer.
    private var resampler = Resampler()
    private var pending = Data()
    private var monitors: [Any] = []
    private var down = false
    /// The turn was started by the microphone button on the bar: it lasts
    /// until the button is clicked again, not until a key comes up.
    private(set) var byButton = false {
        didSet { if byButton != oldValue { onButton?(byButton) } }
    }
    var onButton: ((Bool) -> Void)?
    /// The turn was dropped: its words are not wanted.
    var onCancel: (() -> Void)?
    /// A hold whose audio started: its end must always be reported, or the
    /// spoken task waits forever.
    private var active = false
    /// Hands-free: the microphone stays open between turns; audio goes out
    /// only while `gate` is open (a turn).
    private var openMic = false
    private var gate = true
    /// The last 0.4 s heard while the gate was closed: a turn starts a
    /// moment after speech does, and these are its first words.
    private var preroll = Data()
    /// The same first words as the microphone gave them, for the Mac's own
    /// recognizer: without them a short word such as "dừng" loses its start.
    /// Filled on the microphone's thread and emptied on the main one.
    private var early: [AVAudioPCMBuffer] = []
    private var keepEarly = false
    private let earlyLock = NSLock()
    /// The peak level of each buffer, for hands-free turn taking.
    var onLevel: ((Float) -> Void)?
    private let target = AVAudioFormat(commonFormat: .pcmFormatInt16, sampleRate: 16000, channels: 1, interleaved: true)!

    init() {
        #if DEBUG
        MicCapture.testKey = { [weak self] down in self?.talkKey(down) }
        // A test copy beside the installed app leaves the real key to it.
        if MicCapture.testing { return }
        #endif
        let handle: (NSEvent) -> Void = { [weak self] e in self?.flags(e) }
        if let g = NSEvent.addGlobalMonitorForEvents(matching: .flagsChanged, handler: handle) { monitors.append(g) }
        if let l = NSEvent.addLocalMonitorForEvents(matching: .flagsChanged, handler: { handle($0); return $0 }) { monitors.append(l) }
    }

    /// Right Option is key code 61; its own bit in the device-dependent flags.
    private func flags(_ e: NSEvent) {
        guard e.keyCode == 61, UserDefaults.standard.bool(forKey: "voice") else { return }
        talkKey(e.modifierFlags.contains(.option))
    }

    private func talkKey(_ isDown: Bool) {
        if isDown && !down {
            down = true
            if openMic { beginTurn() } else { start() }
        } else if isDown {
            // The key takes over a turn the button began: letting go sends it.
            byButton = false
        } else if down && !byButton {
            down = false
            if openMic { endTurn() } else { stop() }
        }
    }

    /// Hold and release the talk key from code (the Settings voice test).
    func press() {
        guard !down else { return }
        down = true
        start()
    }

    func release() {
        guard down else { return }
        down = false
        byButton = false
        stop()
    }

    /// The microphone button: start a turn, or finish the one it started.
    /// From there on it is the same turn as with the key held.
    func button() {
        if byButton { release(); return }
        guard !down, !openMic else { return }
        down = true
        byButton = true
        start()
    }

    /// Drop the turn that runs: close the microphone and send nothing more.
    func cancel() {
        guard down, !openMic else { return }
        down = false
        byButton = false
        guard active else { return }
        active = false
        VoiceMeter.shared.push(0)
        watchdog?.invalidate()
        mic.stop()
        pending.removeAll()
        onCancel?()
    }

    /// The microphone cannot be used. No key will come up to end a turn that
    /// the button started, so it ends here.
    private func problem(_ text: String) {
        onProblem?(text)
        if byButton { release() }
    }

    private func start() {
        switch AVCaptureDevice.authorizationStatus(for: .audio) {
        case .authorized:
            begin()
        case .notDetermined:
            // macOS asks now; the key is usually let go to answer, so the
            // next hold is the one that listens.
            AVCaptureDevice.requestAccess(for: .audio) { [weak self] ok in
                DispatchQueue.main.async {
                    guard let self else { return }
                    if !ok { self.problem(Voice.deniedText); return }
                    if self.down { self.begin() } else { self.onAllowed?() }
                }
            }
        default:
            problem(Voice.deniedText)
        }
    }

    static let deniedText = "Microphone access is off for Oxidive. Turn it on in System Settings > Privacy & Security > Microphone."

    private func begin() {
        guard AVCaptureDevice.default(for: .audio) != nil || Microphones.chosenID() != nil else {
            problem("No microphone found. Connect one, or pick an input in System Settings > Sound.")
            return
        }
        resampler = Resampler()
        pending.removeAll()
        restarts = 0
        if let problem = openMic(uid: Microphones.chosenID() != nil ? Microphones.chosen : nil) {
            // Let the Mac's own microphone take this request rather than
            // not listening at all.
            guard let mac = Microphones.builtInUID(), openMic(uid: mac) == nil else {
                self.problem(problem)
                return
            }
            Log.app("microphone would not start (\(problem)); using the Mac's own microphone")
        }
        active = true
        if gate { onStart?() }
        watchdog?.invalidate()
        watchdog = Timer.scheduledTimer(withTimeInterval: 0.5, repeats: true) { [weak self] _ in self?.checkFlow() }
    }

    private func openMic(uid: String?) -> String? {
        resampler = Resampler()
        startedAt = Date()
        if let problem = mic.start(deviceUID: uid) { return problem }
        Log.app("microphone started (audio queue, 16 kHz) on \(mic.deviceName.isEmpty ? "the system input" : mic.deviceName)")
        return nil
    }

    /// No audio for a while: restart the queue. A Bluetooth headset can
    /// take 2 to 3 s to bring its microphone up the first time, so the
    /// first wait is longer. After two restarts, the Mac's own microphone.
    private func checkFlow() {
        guard active, mic.running else { return }
        let quiet = Date().timeIntervalSince(mic.lastAudio)
        let limit = Date().timeIntervalSince(startedAt) < 5 ? 4.0 : 1.5
        guard quiet > limit else { return }
        restarts += 1
        Log.app("no audio for \(String(format: "%.1f", quiet)) s; restarting the microphone (\(restarts))")
        let mac = Microphones.builtInUID()
        let uid = restarts <= 2 ? (Microphones.chosenID() != nil ? Microphones.chosen : nil) : mac
        if restarts > 4 {
            watchdog?.invalidate()
            problem("The microphone gives no sound. Pick another input in Settings > Voice.")
            return
        }
        if let problem = openMic(uid: uid) { Log.app("microphone restart failed: \(problem)") }
    }

    private func tapped(_ buf: AVAudioPCMBuffer) {
        if let ch = buf.floatChannelData?[0] {
            var peak: Float = 0
            for i in 0..<Int(buf.frameLength) { peak = max(peak, abs(ch[i])) }
            DispatchQueue.main.async { [weak self] in
                guard let self else { return }
                self.onLevel?(peak)
                // Only while someone is being listened to: an open hands-free
                // microphone between turns moves nothing on screen.
                if self.gate && self.active { VoiceMeter.shared.push(peak) }
            }
        }
        earlyLock.lock()
        if openMic && (!gate || keepEarly) {
            if let c = Voice.copy(buf) { early.append(c) }
            var frames = early.reduce(0) { $0 + Double($1.frameLength) / $1.format.sampleRate }
            while !keepEarly, early.count > 1, frames > 0.5 {
                frames -= Double(early[0].frameLength) / early[0].format.sampleRate
                early.removeFirst()
            }
            earlyLock.unlock()
            convert(buf)
            return
        }
        earlyLock.unlock()
        guard gate else { return }
        onBuffer?(buf)
        convert(buf)
    }

    /// Hands-free: open the microphone and keep it open, sending nothing
    /// until a turn starts.
    func openHandsFree() {
        guard !openMic else { return }
        release()
        openMic = true
        gate = false
        down = false
        start()
    }

    func closeHandsFree() {
        guard openMic else { return }
        if gate && active { endTurn() }
        openMic = false
        gate = true
        stop()
    }

    /// The talk key is down (hands-free turns start without it).
    var keyDown: Bool { down }

    var handsFreeOpen: Bool { openMic && active }

    /// A turn of speech starts (hands-free).
    func beginTurn() {
        guard openMic, active, !gate else { return }
        pending = preroll
        preroll.removeAll()
        earlyLock.lock()
        keepEarly = true
        gate = true
        earlyLock.unlock()
        onStart?()
        // The recognizer listens now: first what came before, in order.
        earlyLock.lock()
        for b in early { onBuffer?(b) }
        early.removeAll()
        keepEarly = false
        earlyLock.unlock()
    }

    static func copy(_ b: AVAudioPCMBuffer) -> AVAudioPCMBuffer? {
        guard let c = AVAudioPCMBuffer(pcmFormat: b.format, frameCapacity: max(1, b.frameLength)), let from = b.floatChannelData, let to = c.floatChannelData else { return nil }
        c.frameLength = b.frameLength
        let n = Int(b.frameLength) * b.stride
        for i in 0..<(b.format.isInterleaved ? 1 : Int(b.format.channelCount)) { memcpy(to[i], from[i], n * MemoryLayout<Float>.size) }
        return c
    }

    /// The turn ends: flush its audio and finish it, keeping the mic open.
    func endTurn() {
        guard openMic, gate else { return }
        gate = false
        VoiceMeter.shared.push(0)
        if !pending.isEmpty {
            onChunk?(pending.base64EncodedString())
            pending.removeAll()
        }
        onEnd?()
    }

    /// Resample the microphone's float audio to 16 kHz PCM16 by linear
    /// interpolation. AVAudioConverter with a one-shot input block came out
    /// near silent (peak 1% of full scale) on this path.
    private func convert(_ buf: AVAudioPCMBuffer) {
        guard let src = buf.floatChannelData?[0], buf.frameLength > 0 else { return }
        let n = Int(buf.frameLength)
        let samples = resampler.pcm16(UnsafeBufferPointer(start: src, count: n), rate: buf.format.sampleRate)
        let bytes = samples.withUnsafeBufferPointer { Data(buffer: $0) }
        DispatchQueue.main.async { [weak self] in
            guard let self else { return }
            if !self.gate {
                self.preroll.append(bytes)
                if self.preroll.count > 12800 { self.preroll.removeFirst(self.preroll.count - 12800) }
                return
            }
            self.pending.append(bytes)
            // 100 ms of 16 kHz PCM16 is 3200 bytes.
            while self.pending.count >= 3200 {
                let chunk = self.pending.prefix(3200)
                self.pending.removeFirst(3200)
                self.onChunk?(chunk.base64EncodedString())
            }
        }
    }

    private func stop() {
        guard active else { return }
        active = false
        VoiceMeter.shared.push(0)
        watchdog?.invalidate()
        mic.stop()
        if !pending.isEmpty {
            onChunk?(pending.base64EncodedString())
            pending.removeAll()
        }
        onEnd?()
    }
}

/// Microphone buffers of any rate to 16 kHz PCM16, as one unbroken sound.
struct Resampler {
    /// Where the next output sample falls, from the start of the next buffer;
    /// between -1 and 0 it lies between the last buffer and that one.
    private var pos = 0.0
    private var last: Float = 0

    mutating func pcm16(_ src: UnsafeBufferPointer<Float>, rate: Double) -> [Int16] {
        guard let end = src.last else { return [] }
        let step = rate / 16000
        var out: [Int16] = []
        out.reserveCapacity(Int(Double(src.count) / step) + 1)
        while pos < Double(src.count - 1) {
            let at = pos.rounded(.down)
            let i = Int(at), f = Float(pos - at)
            // The sample before this buffer is the last one of the buffer
            // before. Read from src[-1] it was whatever lay in memory there:
            // a click every 50 ms, loud enough to pass for a voice.
            let a = i < 0 ? last : src[i]
            let v = a * (1 - f) + src[i + 1] * f
            out.append(v.isFinite ? Int16(max(-1, min(1, v)) * 32767) : 0)
            pos += step
        }
        pos -= Double(src.count)
        last = end
        return out
    }
}
