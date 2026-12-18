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
    /// Hands-free: the microphone stays open between turns; audio goes out
    /// only while `gate` is open (a turn).
    private var openMic = false
    private var gate = true
    /// The last 0.4 s heard while the gate was closed: a turn starts a
    /// moment after speech does, and these are its first words.
    private var preroll = Data()
    /// The peak level of each buffer, for hands-free turn taking.
    var onLevel: ((Float) -> Void)?
    private var configObserver: NSObjectProtocol?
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
            if openMic { beginTurn() } else { start() }
        } else if !isDown && down {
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
        resamplePos = 0
        pending.removeAll()
        reopens = 0
        if let problem = openEngine() {
            // A Bluetooth input may be switching right now: one more try
            // once it has settled, then tell the user.
            Log.app("microphone did not start, trying again: \(problem)")
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.5) { [weak self] in
                guard let self, self.down || self.openMic else { return }
                if let problem = self.openEngine() {
                    // Still failing: listen with the Mac's own microphone
                    // for this request rather than not at all.
                    guard let mac = Microphones.builtInID(), self.openEngine(device: mac) == nil else {
                        self.onProblem?(problem)
                        return
                    }
                    Log.app("microphone would not start; using the Mac's own microphone for this request")
                }
                self.active = true
                if self.gate { self.onStart?() }
            }
            return
        }
        active = true
        if gate { onStart?() }
        // A chosen input that is not the system default can stop the
        // engine right after it starts (its graph is reconfigured).
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.15) { [weak self] in self?.restartIfStopped() }
    }

    /// Builds a fresh engine on the current input and starts it. Returns
    /// what went wrong, for the user, or nil.
    private func openEngine(device: AudioDeviceID? = nil) -> String? {
        if let o = configObserver { NotificationCenter.default.removeObserver(o) }
        engine = AVAudioEngine()
        // Starting a Bluetooth microphone (AirPods) switches its profile,
        // and the engine reports a configuration change right after its own
        // start. Most of these change nothing that matters: look again once
        // they stop coming, and act only if no sound is arriving.
        configObserver = NotificationCenter.default.addObserver(forName: .AVAudioEngineConfigurationChange, object: engine, queue: .main) { [weak self] _ in
            Log.app("audio configuration changed while listening")
            self?.checkSoon()
        }
        if let device {
            Microphones.use(device, on: engine)
        } else if !Microphones.apply(to: engine) {
            Log.app("chosen microphone not connected; using the system default")
        }
        return startTap()
    }

    /// Installs the tap in the device's current format, read right before
    /// (a format read earlier can be stale while Bluetooth switches), and
    /// starts.
    private func startTap() -> String? {
        let input = engine.inputNode
        let format = input.inputFormat(forBus: 0)
        guard format.sampleRate > 0, format.channelCount > 0 else {
            return "The microphone is not ready (no input format). Pick an input in System Settings > Sound."
        }
        // installTap and start raise Objective-C exceptions on a format or
        // device mismatch; caught here, they become a message, not a crash.
        // A Bluetooth input can change format between the read above and
        // the start ("Input HW format and tap format not matching"): then
        // try again with the input's own format (nil), read at install.
        var problem: String?
        for tapFormat in [format, nil] as [AVAudioFormat?] {
            var startError: Error?
            let failure = OXTry {
                input.removeTap(onBus: 0)
                input.installTap(onBus: 0, bufferSize: 2048, format: tapFormat) { [weak self] buf, _ in
                    self?.tapped(buf)
                }
                self.engine.prepare()
                do { try self.engine.start() } catch { startError = error }
            }
            if let failure {
                Log.app("audio exception at start: \(failure)")
                problem = "The microphone could not start (\(failure)). Try another input in Settings > Voice."
            } else if let startError {
                Log.app("audio error at start: \(startError.localizedDescription)")
                problem = "The microphone could not start: \(startError.localizedDescription)"
            } else {
                problem = nil
                break
            }
            _ = OXTry {
                input.removeTap(onBus: 0)
                if self.engine.isRunning { self.engine.stop() }
                self.engine.reset()
            }
        }
        if let problem { return problem }
        Log.app("microphone started: \(format.sampleRate) Hz, \(format.channelCount) ch")
        return nil
    }

    private var reopens = 0
    private var checkWork: DispatchWorkItem?
    private var lastSound = Date.distantPast

    /// After configuration changes: wait until they stop (a Bluetooth
    /// profile switch sends a burst), then, only if the engine stopped or
    /// no sound arrives, start the same engine again. After a few tries,
    /// fall back to the Mac's own microphone for the rest of this request.
    private func checkSoon() {
        checkWork?.cancel()
        let work = DispatchWorkItem { [weak self] in
            guard let self, self.active else { return }
            if self.engine.isRunning && Date().timeIntervalSince(self.lastSound) < 0.5 {
                return
            }
            self.reopens += 1
            if self.reopens <= 2 {
                _ = OXTry {
                    self.engine.inputNode.removeTap(onBus: 0)
                    if self.engine.isRunning { self.engine.stop() }
                    self.engine.reset()
                }
                self.resamplePos = 0
                if let problem = self.startTap() {
                    Log.app("microphone could not restart: \(problem)")
                    self.checkSoon()
                }
                return
            }
            guard self.reopens == 3, let mac = Microphones.builtInID() else {
                if self.reopens == 4 { self.onProblem?("The microphone keeps switching and stopped. Pick another input in Settings > Voice.") }
                return
            }
            Log.app("microphone will not hold still; using the Mac's own microphone for this request")
            _ = OXTry {
                self.engine.inputNode.removeTap(onBus: 0)
                if self.engine.isRunning { self.engine.stop() }
            }
            self.resamplePos = 0
            if let problem = self.openEngine(device: mac) {
                Log.app("Mac microphone could not start: \(problem)")
                self.onProblem?(problem)
            }
        }
        checkWork = work
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.6, execute: work)
    }

    private func restartIfStopped() {
        guard active, !engine.isRunning else { return }
        checkSoon()
    }

    private func tapped(_ buf: AVAudioPCMBuffer) {
        DispatchQueue.main.async { [weak self] in self?.lastSound = Date() }
        if let ch = buf.floatChannelData?[0], let cb = onLevel {
            var peak: Float = 0
            for i in 0..<Int(buf.frameLength) { peak = max(peak, abs(ch[i])) }
            DispatchQueue.main.async { cb(peak) }
        }
        if !gate {
            if openMic { convert(buf) }
            return
        }
        onBuffer?(buf)
        convert(buf)
    }

    /// Hands-free: open the microphone and keep it open, sending nothing
    /// until a turn starts.
    func openHandsFree() {
        guard !openMic else { return }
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

    var handsFreeOpen: Bool { openMic && active }

    /// A turn of speech starts (hands-free).
    func beginTurn() {
        guard openMic, active, !gate else { return }
        pending = preroll
        preroll.removeAll()
        gate = true
        onStart?()
    }

    /// The turn ends: flush its audio and finish it, keeping the mic open.
    func endTurn() {
        guard openMic, gate else { return }
        gate = false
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
        _ = OXTry {
            self.engine.inputNode.removeTap(onBus: 0)
            if self.engine.isRunning { self.engine.stop() }
        }
        if !pending.isEmpty {
            onChunk?(pending.base64EncodedString())
            pending.removeAll()
        }
        onEnd?()
    }
}
