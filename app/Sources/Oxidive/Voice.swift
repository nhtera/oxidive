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
    /// Hands-free has no sound to listen to, and the user was told.
    private var lost = false {
        didSet { if lost != oldValue { Log.app("hands free hears \(lost ? "nothing" : "again")"); onLost?(lost) } }
    }
    /// Hands-free stopped hearing, or hears again.
    var onLost: ((Bool) -> Void)?
    private var retryAfter: TimeInterval { min(15, 4 * pow(2, Double(restarts - 5))) }
    private var again: Timer?
    /// Where the next 16 kHz sample falls in the next microphone buffer.
    private var resampler = Resampler()
    private var pending = Data()
    private var monitors: [Any] = []
    private var down = false
    /// Right Option is down and may still be a tap: the microphone keeps what
    /// it hears, and nothing shows yet.
    private var waiting = false
    private var key = TalkKey()
    /// Right Option was tapped twice.
    var onDoubleTap: (() -> Void)?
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
    /// The last 1.2 s heard while the gate was closed: a turn starts a
    /// moment after speech does, and these are its first words.
    private var preroll = Data()
    /// The same first words as the microphone gave them, for the Mac's own
    /// recognizer: without them a short word such as "dừng" loses its start.
    /// Filled on the microphone's thread and emptied on the main one.
    private var early: [AVAudioPCMBuffer] = []
    private var keepEarly = false
    /// A faint voice is waited on: keep all of it, not only the last moment.
    var keepLonger = false
    private var keptBytes: Int { keepLonger ? 320_000 : 38400 }
    private let earlyLock = NSLock()
    /// Each buffer with its peak level, for hands-free turn taking.
    var onLevel: ((Float, AVAudioPCMBuffer) -> Void)?
    private let target = AVAudioFormat(commonFormat: .pcmFormatInt16, sampleRate: 16000, channels: 1, interleaved: true)!

    init() {
        #if DEBUG
        MicCapture.testKey = { [weak self] down in self?.optionKey(down) }
        MicCapture.testOther = { [weak self] in self?.otherKey() }
        // A test copy beside the installed app leaves the real key to it.
        if MicCapture.testing { return }
        #endif
        let handle: (NSEvent) -> Void = { [weak self] e in self?.flags(e) }
        if let g = NSEvent.addGlobalMonitorForEvents(matching: .flagsChanged, handler: handle) { monitors.append(g) }
        if let l = NSEvent.addLocalMonitorForEvents(matching: .flagsChanged, handler: { handle($0); return $0 }) { monitors.append(l) }
        let typed: (NSEvent) -> Void = { [weak self] _ in self?.otherKey() }
        if let g = NSEvent.addGlobalMonitorForEvents(matching: .keyDown, handler: typed) { monitors.append(g) }
        if let l = NSEvent.addLocalMonitorForEvents(matching: .keyDown, handler: { typed($0); return $0 }) { monitors.append(l) }
    }

    /// Right Option is key code 61; its own bit in the device-dependent flags.
    private func flags(_ e: NSEvent) {
        // The global and local monitors can both see one event.
        guard e.timestamp != lastEvent else { return }
        lastEvent = e.timestamp
        guard e.keyCode == 61 else {
            // Another modifier: a shortcut, not a tap.
            if !e.modifierFlags.intersection([.command, .control, .shift]).isEmpty { otherKey() }
            return
        }
        // 0x40 is Right Option's own bit: Left Option may be down as well.
        let isDown = e.modifierFlags.rawValue & 0x40 != 0
        let alone = e.modifierFlags.intersection([.command, .control, .shift, .function]).isEmpty && e.modifierFlags.rawValue & 0x20 == 0
        optionKey(isDown, alone: alone)
    }
    private var lastEvent = -1.0

    func optionKey(_ isDown: Bool, alone: Bool = true) {
        let now = ProcessInfo.processInfo.systemUptime
        let voiceOn = UserDefaults.standard.bool(forKey: "voice")
        // With the double tap switched off, or voice off, there is nothing to
        // wait for.
        if !isDown || !voiceOn || VoiceMode.tapKey {
            act(isDown ? key.down(now, alone: alone) : key.up(now), voiceOn)
            guard isDown, voiceOn, key.isDown else { return }
            DispatchQueue.main.asyncAfter(deadline: .now() + TalkKey.tap) { [weak self] in
                guard let self else { return }
                self.act(self.key.held(ProcessInfo.processInfo.systemUptime), true)
            }
        } else {
            act(key.down(now, alone: alone), true)
            act(key.held(now + TalkKey.tap), true)
        }
    }

    /// A key typed while Right Option is down: a special character.
    func otherKey() { act(key.other(), UserDefaults.standard.bool(forKey: "voice")) }

    private func act(_ m: TalkKey.Move, _ voiceOn: Bool) {
        switch m {
        case .none: break
        case .toggle:
            unready()
            if VoiceMode.tapKey { onDoubleTap?() }
        case .ready where voiceOn && !down: ready()
        case .talk where voiceOn:
            if down { talkKey(true); return }
            guard waiting else { return }
            waiting = false
            down = true
            // Not open yet (no permission, no microphone): this says so.
            if openMic { beginTurn() } else if active { openTurn() } else { gate = true; start() }
        case .send where voiceOn: talkKey(false)
        case .drop:
            if waiting { unready() } else if down && !byButton { cancel() }
        default: break
        }
    }

    private func ready() {
        waiting = true
        guard !openMic else { return }
        gate = false
        preroll.removeAll()
        earlyLock.lock(); early.removeAll(); earlyLock.unlock()
        if AVCaptureDevice.authorizationStatus(for: .audio) == .authorized { start() }
    }

    private func unready() {
        guard waiting else { return }
        waiting = false
        guard !openMic else { return }
        gate = true
        guard active else { return }
        active = false
        watchdog?.invalidate()
        mic.stop()
        pending.removeAll()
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
        if openMic { endTurn() } else { stop() }
    }

    /// The microphone button: start a turn, or finish the one it started.
    /// From there on it is the same turn as with the key held.
    func button() {
        if byButton { release(); return }
        guard !down else { return }
        down = true
        byButton = true
        if openMic { beginTurn() } else { start() }
    }

    /// Drop the turn that runs: close the microphone and send nothing more.
    func cancel() {
        if openMic {
            // The microphone stays open; only this turn is dropped.
            guard gate else { return }
            key.forget()
            down = false
            byButton = false
            gate = false
            VoiceMeter.shared.push(0)
            pending.removeAll()
            onCancel?()
            return
        }
        guard down else { return }
        key.forget()
        down = false
        byButton = false
        gate = true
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
        if waiting { return }
        if !lost { onProblem?(text) }
        if byButton { release() }
        // No microphone now (its headset is off, say): hands-free waits for
        // one instead of staying on in name only.
        if openMic, !active, AVCaptureDevice.authorizationStatus(for: .audio) == .authorized {
            lost = true
            again?.invalidate()
            again = Timer.scheduledTimer(withTimeInterval: 10, repeats: false) { [weak self] _ in
                guard let self, self.openMic, !self.active else { return }
                self.start()
            }
        }
    }

    private func start() {
        guard Fence.open("microphone") else { return }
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
        if openMic && lost { lost = false; Log.app("the microphone is back") }
        if gate { onStart?() }
        watchdog?.invalidate()
        watchdog = Timer.scheduledTimer(withTimeInterval: 0.5, repeats: true) { [weak self] _ in self?.checkFlow() }
    }

    /// The Mac woke up, or a device came: do not sit out the wait.
    func tryNow() {
        guard openMic else { return }
        if active {
            if lost || restarts > 0 { restarts = lost ? 4 : 0; startedAt = .distantPast; checkFlow() }
        } else {
            again?.invalidate()
            start()
        }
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
        // A restart that failed leaves the microphone closed: that is no reason
        // to stop trying.
        guard active else { return }
        let quiet = Date().timeIntervalSince(mic.lastAudio)
        let limit = Date().timeIntervalSince(startedAt) < 5 ? 4.0 : 1.5
        guard quiet > limit else {
            // Five hiccups in a day of listening are not a broken microphone.
            if restarts > 0, Date().timeIntervalSince(startedAt) > 20 { restarts = 0 }
            if lost, mic.lastAudio.timeIntervalSince(startedAt) > 1 { lost = false; Log.app("the microphone is back") }
            return
        }
        if openMic && restarts > 4 && Date().timeIntervalSince(startedAt) < retryAfter { return }
        restarts += 1
        Log.app("no audio for \(String(format: "%.1f", quiet)) s; restarting the microphone (\(restarts))")
        let mac = Microphones.builtInUID()
        let uid = restarts <= 2 ? (Microphones.chosenID() != nil ? Microphones.chosen : nil) : mac
        if restarts > 4 && openMic {
            // Hands-free keeps trying, less and less often, and says so once.
            if !lost {
                lost = true
                onProblem?("The microphone gives no sound. Pick another input in Settings > Voice.")
            }
            if gate { endTurn() }
            if let problem = openMic(uid: restarts % 2 == 0 ? (Microphones.chosenID() != nil ? Microphones.chosen : nil) : mac) { Log.app("microphone restart failed: \(problem)") }
            return
        }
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
                self.onLevel?(peak, buf)
                // Only while someone is being listened to: an open hands-free
                // microphone between turns moves nothing on screen.
                if self.gate && self.active { VoiceMeter.shared.push(peak) }
            }
        }
        earlyLock.lock()
        if !gate || keepEarly {
            if let c = Voice.copy(buf) { early.append(c) }
            var frames = early.reduce(0) { $0 + Double($1.frameLength) / $1.format.sampleRate }
            while !keepEarly, early.count > 1, frames > (keepLonger ? 10 : 1.2) {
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
        unready()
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
        lost = false
        again?.invalidate()
        pending.removeAll()
        // No turn is open: the microphone closes and nothing ends.
        stop(turn: false)
    }

    /// The talk key is down (hands-free turns start without it).
    var keyDown: Bool { down }

    var handsFreeOpen: Bool { openMic && active }

    /// Hands-free: a turn is open. `held`: until the key comes up, or the
    /// button is clicked again.
    var turnOpen: Bool { openMic && active && gate }
    var held: Bool { down }

    /// A turn of speech starts (hands-free).
    /// `keep`: how many seconds of what was just heard belong to it.
    func beginTurn(keep: TimeInterval = 1.2) {
        guard openMic, active, !gate else { return }
        let bytes = Int(keep * 16000) * 2
        if preroll.count > bytes { preroll.removeFirst(preroll.count - bytes) }
        earlyLock.lock()
        var secs = early.reduce(0) { $0 + Double($1.frameLength) / $1.format.sampleRate }
        while early.count > 1, secs > keep {
            secs -= Double(early[0].frameLength) / early[0].format.sampleRate
            early.removeFirst()
        }
        earlyLock.unlock()
        openTurn()
    }

    /// The turn starts now, with what was just heard as its first words.
    private func openTurn() {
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
                if self.preroll.count > self.keptBytes { self.preroll.removeFirst(self.preroll.count - self.keptBytes) }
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

    private func stop(turn: Bool = true) {
        gate = true
        guard active else { return }
        active = false
        VoiceMeter.shared.push(0)
        watchdog?.invalidate()
        mic.stop()
        if !pending.isEmpty {
            onChunk?(pending.base64EncodedString())
            pending.removeAll()
        }
        if turn { onEnd?() }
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
