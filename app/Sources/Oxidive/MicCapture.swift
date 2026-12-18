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

    func stop() {
        guard let q = queue else { return }
        queue = nil
        AudioQueueStop(q, true)
        AudioQueueDispose(q, true)
    }

    var running: Bool { queue != nil }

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
