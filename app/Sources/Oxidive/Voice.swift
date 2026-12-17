import AVFoundation
import AppKit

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
    /// A new engine for each hold: one kept across a change of input device
    /// (AirPods connecting, a USB mic) can hold a stale format, and a tap in
    /// the wrong format raises and ends the app.
    private var engine = AVAudioEngine()
    /// Where the next 16 kHz sample falls in the next microphone buffer.
    private var resamplePos = 0.0
    private var pending = Data()
    private var monitors: [Any] = []
    private var down = false
    /// A hold whose audio started: its end must always be reported, or the
    /// spoken task waits forever.
    private var active = false
    private let target = AVAudioFormat(commonFormat: .pcmFormatInt16, sampleRate: 16000, channels: 1, interleaved: true)!

    init() {
        let handle: (NSEvent) -> Void = { [weak self] e in self?.flags(e) }
        if let g = NSEvent.addGlobalMonitorForEvents(matching: .flagsChanged, handler: handle) { monitors.append(g) }
        if let l = NSEvent.addLocalMonitorForEvents(matching: .flagsChanged, handler: { handle($0); return $0 }) { monitors.append(l) }
    }

    /// Right Option is key code 61; its own bit in the device-dependent flags.
    private func flags(_ e: NSEvent) {
        guard e.keyCode == 61, UserDefaults.standard.bool(forKey: "voice") else { return }
        let isDown = e.modifierFlags.contains(.option)
        if isDown && !down {
            down = true
            start()
        } else if !isDown && down {
            down = false
            stop()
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
        stop()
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
                    if !ok { self.onProblem?(Voice.deniedText); return }
                    if self.down { self.begin() } else { self.onAllowed?() }
                }
            }
        default:
            onProblem?(Voice.deniedText)
        }
    }

    static let deniedText = "Microphone access is off for Oxidive. Turn it on in System Settings > Privacy & Security > Microphone."

    private func begin() {
        guard AVCaptureDevice.default(for: .audio) != nil || Microphones.chosenID() != nil else {
            onProblem?("No microphone found. Connect one, or pick an input in System Settings > Sound.")
            return
        }
        engine = AVAudioEngine()
        if !Microphones.apply(to: engine) {
            onProblem?("The microphone chosen in Settings is not connected. Using the system default.")
        }
        let input = engine.inputNode
        let format = input.inputFormat(forBus: 0)
        guard format.sampleRate > 0, format.channelCount > 0 else {
            onProblem?("The microphone is not ready (no input format). Pick an input in System Settings > Sound.")
            return
        }
        resamplePos = 0
        pending.removeAll()
        input.removeTap(onBus: 0)
        input.installTap(onBus: 0, bufferSize: 2048, format: format) { [weak self] buf, _ in
            self?.onBuffer?(buf)
            self?.convert(buf)
        }
        do {
            try engine.start()
            active = true
            onStart?()
            // A chosen input that is not the system default can stop the
            // engine right after it starts (its graph is reconfigured): start
            // it again once with the input's settled format.
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.15) { [weak self] in self?.restartIfStopped() }
        } catch {
            input.removeTap(onBus: 0)
            onProblem?("The microphone could not start: \(error.localizedDescription)")
        }
    }

    private func restartIfStopped() {
        guard active, !engine.isRunning else { return }
        let input = engine.inputNode
        input.removeTap(onBus: 0)
        let format = input.inputFormat(forBus: 0)
        guard format.sampleRate > 0 else { return }
        resamplePos = 0
        input.installTap(onBus: 0, bufferSize: 2048, format: format) { [weak self] buf, _ in
            self?.onBuffer?(buf)
            self?.convert(buf)
        }
        try? engine.start()
    }

    /// Resample the microphone's float audio to 16 kHz PCM16 by linear
    /// interpolation. AVAudioConverter with a one-shot input block came out
    /// near silent (peak 1% of full scale) on this path.
    private func convert(_ buf: AVAudioPCMBuffer) {
        guard let src = buf.floatChannelData?[0], buf.frameLength > 0 else { return }
        let n = Int(buf.frameLength)
        let step = buf.format.sampleRate / 16000
        var samples: [Int16] = []
        samples.reserveCapacity(Int(Double(n) / step) + 1)
        var pos = resamplePos
        while pos < Double(n - 1) {
            let i = Int(pos)
            let f = Float(pos - Double(i))
            let v = src[i] * (1 - f) + src[i + 1] * f
            samples.append(Int16(max(-1, min(1, v)) * 32767))
            pos += step
        }
        resamplePos = pos - Double(n)
        let bytes = samples.withUnsafeBufferPointer { Data(buffer: $0) }
        DispatchQueue.main.async { [weak self] in
            guard let self else { return }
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
        engine.inputNode.removeTap(onBus: 0)
        if engine.isRunning { engine.stop() }
        if !pending.isEmpty {
            onChunk?(pending.base64EncodedString())
            pending.removeAll()
        }
        onEnd?()
    }
}
