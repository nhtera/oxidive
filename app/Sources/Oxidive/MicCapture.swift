import AVFoundation
import AudioToolbox

/// Microphone capture with an Audio Queue, asking for 16 kHz mono float.
///
/// Not AVAudioEngine: its input node also drives an output, and a Bluetooth
/// headset (AirPods) switches profile the moment its microphone opens (the
/// rate falls from 44.1/48 kHz to 24 or 16 kHz). The engine then stops
/// itself, or its tap no longer matches the hardware ("Input HW format and
/// tap format not matching", error -10868). An input queue converts from
/// whatever the device delivers to the format asked for, so a rate change
/// underneath does not break it. Other Mac dictation apps moved off the
/// engine for the same reason.
final class MicCapture {
    /// Called on the queue's own thread with each buffer, 16 kHz mono float.
    private let onAudio: (AVAudioPCMBuffer) -> Void
    private var queue: AudioQueueRef?
    private let format = AVAudioFormat(commonFormat: .pcmFormatFloat32, sampleRate: 16000, channels: 1, interleaved: false)!
    /// When the last buffer arrived (any thread writes, main reads).
    private let lock = NSLock()
    private var last = Date.distantPast
    private(set) var deviceName = ""

    #if DEBUG
    static var testing: Bool { ProcessInfo.processInfo.environment["OXIDIVE_MIC_SCRIPT"] != nil }
    /// Nothing on screen either, unless OXIDIVE_TEST_SHOW is set.
    static var hidden: Bool { testing && ProcessInfo.processInfo.environment["OXIDIVE_TEST_SHOW"] == nil }
    #endif

    init(onAudio: @escaping (AVAudioPCMBuffer) -> Void) {
        self.onAudio = onAudio
    }

    var lastAudio: Date {
        lock.lock(); defer { lock.unlock() }
        return last
    }

    /// Starts on the device with this UID, or the system input when nil.
    /// Returns what went wrong, for the user, or nil.
    func start(deviceUID: String?) -> String? {
        stop()
        #if DEBUG
        if let path = ProcessInfo.processInfo.environment["OXIDIVE_MIC_SCRIPT"] { startTest(path); return nil }
        #endif
        var asbd = AudioStreamBasicDescription(
            mSampleRate: 16000, mFormatID: kAudioFormatLinearPCM,
            mFormatFlags: kAudioFormatFlagIsFloat | kAudioFormatFlagIsPacked,
            mBytesPerPacket: 4, mFramesPerPacket: 1, mBytesPerFrame: 4, mChannelsPerFrame: 1, mBitsPerChannel: 32, mReserved: 0)
        var q: AudioQueueRef?
        let me = Unmanaged.passUnretained(self).toOpaque()
        var status = AudioQueueNewInput(&asbd, { user, q, buf, _, _, _ in
            guard let user else { return }
            let cap = Unmanaged<MicCapture>.fromOpaque(user).takeUnretainedValue()
            cap.deliver(buf)
            AudioQueueEnqueueBuffer(q, buf, 0, nil)
        }, me, nil, nil, 0, &q)
        guard status == noErr, let q else { return "The microphone could not start (Audio Queue error \(status))." }
        if let uid = deviceUID, !uid.isEmpty {
            var cf = uid as CFString
            let s = AudioQueueSetProperty(q, kAudioQueueProperty_CurrentDevice, &cf, UInt32(MemoryLayout<CFString>.size))
            if s != noErr { Log.app("could not pick microphone \(uid) (\(s)); using the system input") }
        }
        // Three buffers of 50 ms.
        for _ in 0..<3 {
            var b: AudioQueueBufferRef?
            if AudioQueueAllocateBuffer(q, 3200, &b) == noErr, let b { AudioQueueEnqueueBuffer(q, b, 0, nil) }
        }
        lock.lock(); last = Date(); lock.unlock()
        status = AudioQueueStart(q, nil)
        guard status == noErr else {
            AudioQueueDispose(q, true)
            return "The microphone could not start (Audio Queue error \(status)). Try another input in Settings > Voice."
        }
        queue = q
        deviceName = Self.name(of: q)
        return nil
    }

    #if DEBUG
    /// Voice tests without a microphone: with OXIDIVE_MIC_SCRIPT=<file>, what
    /// is "heard" is faint noise plus the audio the lines of that file name,
    /// at real speed: `play <16 kHz mono float32 file>`, `down`, `up` (the
    /// talk key). Not in release builds.
    static var testKey: ((Bool) -> Void)?
    private static var samples: [Float] = []
    private static let testLock = NSLock()
    private static var reader: Timer?
    private var test: DispatchSourceTimer?

    static func readTest(_ path: String) {
        guard reader == nil else { return }
        var done = 0
        reader = Timer.scheduledTimer(withTimeInterval: 0.01, repeats: true) { _ in
            guard let all = try? String(contentsOfFile: path, encoding: .utf8) else { return }
            let lines = all.split(separator: "\n")
            while done < lines.count, all.hasSuffix("\n") || done < lines.count - 1 {
                let l = lines[done]
                done += 1
                if l == "down" || l == "up" { testKey?(l == "down") }
                if l.hasPrefix("play "), let d = try? Data(contentsOf: URL(fileURLWithPath: String(l.dropFirst(5)))) {
                    let s = d.withUnsafeBytes { Array($0.bindMemory(to: Float.self)) }
                    testLock.lock(); samples += s; testLock.unlock()
                }
            }
        }
    }

    private func startTest(_ path: String) {
        let t = DispatchSource.makeTimerSource(queue: DispatchQueue(label: "test-mic"))
        t.schedule(deadline: .now(), repeating: .milliseconds(50), leeway: .milliseconds(1))
        t.setEventHandler { [weak self] in
            guard let self, let pcm = AVAudioPCMBuffer(pcmFormat: self.format, frameCapacity: 800), let dst = pcm.floatChannelData?[0] else { return }
            MicCapture.testLock.lock()
            let n = min(800, MicCapture.samples.count)
            for i in 0..<800 { dst[i] = (i < n ? MicCapture.samples[i] : 0) + Float.random(in: -0.002...0.002) }
            MicCapture.samples.removeFirst(n)
            MicCapture.testLock.unlock()
            pcm.frameLength = 800
            self.lock.lock(); self.last = Date(); self.lock.unlock()
            self.onAudio(pcm)
        }
        t.resume()
        test = t
    }
    #endif

    func stop() {
        #if DEBUG
        test?.cancel()
        test = nil
        #endif
        guard let q = queue else { return }
        queue = nil
        AudioQueueStop(q, true)
        AudioQueueDispose(q, true)
    }

    var running: Bool {
        #if DEBUG
        if test != nil { return true }
        #endif
        return queue != nil
    }

    private func deliver(_ b: AudioQueueBufferRef) {
        let frames = Int(b.pointee.mAudioDataByteSize) / 4
        guard frames > 0, let pcm = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: AVAudioFrameCount(frames)), let dst = pcm.floatChannelData?[0] else { return }
        memcpy(dst, b.pointee.mAudioData, frames * 4)
        pcm.frameLength = AVAudioFrameCount(frames)
        lock.lock(); last = Date(); lock.unlock()
        onAudio(pcm)
    }

    private static func name(of q: AudioQueueRef) -> String {
        var uid: CFString?
        var size = UInt32(MemoryLayout<CFString?>.size)
        guard AudioQueueGetProperty(q, kAudioQueueProperty_CurrentDevice, &uid, &size) == noErr, let uid else { return "" }
        return uid as String
    }
}
