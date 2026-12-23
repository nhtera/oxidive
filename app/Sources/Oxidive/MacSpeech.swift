import AVFoundation
import Speech

/// The Mac's built-in speech recognizer (Speech framework). English runs on
/// the Mac; languages without an on-device model, such as Vietnamese on
/// macOS 15, go through Apple's servers.
final class MacListener {
    /// One turn of speech. Each has its own words: the last ones of a turn
    /// can come after the next has begun.
    private final class Turn {
        let request = SFSpeechAudioBufferRecognitionRequest()
        var task: SFSpeechRecognitionTask?
        var latest = ""
        var finish: ((String) -> Void)?
        /// What was said, kept until the words are in. It comes on the
        /// microphone's thread and is taken on the main one.
        private var sound: [AVAudioPCMBuffer] = []
        private let lock = NSLock()
        func keep(_ b: AVAudioPCMBuffer) { lock.lock(); sound.append(b); lock.unlock() }
        func takeSound() -> [AVAudioPCMBuffer] { lock.lock(); defer { sound = []; lock.unlock() }; return sound }
    }
    private var turn: Turn?
    /// Why the last recognition ended without words, for the voice test.
    var lastError = ""

    static func authorize() {
        guard Fence.open("speech recognizer") else { return }
        if SFSpeechRecognizer.authorizationStatus() == .notDetermined {
            SFSpeechRecognizer.requestAuthorization { _ in }
        }
    }

    /// Whether this language is recognized without leaving the Mac.
    static func onDevice(_ locale: String) -> Bool {
        SFSpeechRecognizer(locale: Locale(identifier: locale))?.supportsOnDeviceRecognition ?? false
    }

    /// Whether speech will be recognized now, on this Mac, without asking.
    static func ready(_ locale: String) -> Bool {
        SFSpeechRecognizer.authorizationStatus() == .authorized && onDevice(locale)
    }

    /// Short commands the recognizer should expect: without them "dừng" came
    /// out as "rừng" and "cuộn liên tục" as "của liên tục".
    static func expected(_ locale: String, steering: Bool) -> [String] {
        let vi = locale.hasPrefix("vi")
        let steer = vi
            ? ["dừng", "dừng lại", "dừng cuộn", "nhanh hơn", "chậm lại", "chậm hơn", "cuộn lên", "cuộn xuống", "ngược lại", "thôi", "đủ rồi", "stop"]
            : ["stop", "stop scrolling", "faster", "slower", "slow down", "speed up", "scroll up", "scroll down", "go back up", "reverse", "that's enough"]
        if steering { return steer }
        return steer + (vi
            ? ["cuộn xuống một chút", "cuộn lên một chút", "cuộn liên tục", "cuộn lên liên tục", "tự cuộn", "bắt đầu cuộn", "kéo xuống", "kéo lên", "nữa", "tiếp", "tiếp tục", "làm tiếp", "tiếp theo", "đầu trang", "cuối trang", "giữa trang", "lên đầu trang", "xuống cuối trang", "slide tiếp theo", "slide trước", "trang tiếp theo", "trang trước", "đến slide", "slide cuối", "slide đầu tiên", "nhảy đến phần", "tới mục", "tìm chữ", "kết quả tiếp theo", "kết quả trước", "scroll down", "scroll up", "next slide", "hoàn tác", "tab tiếp", "tab trước", "quay lại", "tải lại", "phóng to", "thu nhỏ", "sao chép", "dán", "chọn tất cả", "bật game mode", "tắt game mode", "game mode", "bật chế độ game", "tắt chế độ game", "chế độ game tự động", "chơi trò này đi", "ván nữa"]
            : ["start scrolling", "start scrolling down", "keep scrolling", "scroll down a little", "scroll up a little", "more", "again", "continue", "resume", "next slide", "previous slide", "go to slide", "first slide", "last slide", "go to the top", "go to the bottom", "jump to the section", "find on this page", "next match", "previous match", "undo", "redo", "next tab", "previous tab", "go back", "go forward", "reload", "zoom in", "zoom out", "copy", "paste", "select all", "turn on game mode", "turn off game mode", "turn game mode on", "turn game mode off", "play this game", "play again"])
    }

    func start(locale: String, steering: Bool = false, onPartial: @escaping (String) -> Void) {
        MacListener.authorize()
        guard let rec = SFSpeechRecognizer(locale: Locale(identifier: locale)), rec.isAvailable else { lastError = "recognizer unavailable for \(locale)"; return }
        let t = Turn()
        let req = t.request
        req.shouldReportPartialResults = true
        req.requiresOnDeviceRecognition = rec.supportsOnDeviceRecognition
        req.addsPunctuation = true
        req.contextualStrings = MacListener.expected(locale, steering: steering)
        lastError = ""
        turn = t
        t.task = rec.recognitionTask(with: req) { [weak self] result, error in
            guard let self else { return }
            if let r = result {
                let text = r.bestTranscription.formattedString
                t.latest = text
                DispatchQueue.main.async { if self.turn === t { onPartial(text) } }
            }
            if let error { self.lastError = (error as NSError).localizedDescription + " (\((error as NSError).code))" }
            if result?.isFinal == true || error != nil {
                let text = t.latest
                DispatchQueue.main.async {
                    t.finish?(text)
                    t.finish = nil
                }
            }
        }
    }

    /// Load the recognizer once at launch: the first recognition after
    /// launch came back empty while the on-device model was still loading.
    /// `then`: a second language to load after it.
    func warmUp(locale: String, then next: String? = nil) {
        guard Fence.open("speech recognizer"), SFSpeechRecognizer.authorizationStatus() == .authorized,
              let rec = SFSpeechRecognizer(locale: Locale(identifier: locale)), rec.isAvailable,
              let fmt = AVAudioFormat(standardFormatWithSampleRate: 16000, channels: 1),
              let buf = AVAudioPCMBuffer(pcmFormat: fmt, frameCapacity: 8000) else { return }
        buf.frameLength = 8000
        let req = SFSpeechAudioBufferRecognitionRequest()
        req.requiresOnDeviceRecognition = rec.supportsOnDeviceRecognition
        req.append(buf)
        req.endAudio()
        warm = rec.recognitionTask(with: req) { [weak self] r, e in
            guard r?.isFinal == true || e != nil else { return }
            DispatchQueue.main.async {
                self?.warm = nil
                if let next { self?.warmUp(locale: next) }
            }
        }
    }
    private var warm: SFSpeechRecognitionTask?

    func append(_ buf: AVAudioPCMBuffer) {
        turn?.request.append(buf)
        turn?.keep(buf)
    }

    /// What was said in the turn that just ended, heard once more in another
    /// language: macOS runs one recognition at a time, so it is done after
    /// the first, on the kept sound (about 0.15 s for a short command).
    func again(_ locale: String, _ done: @escaping (String) -> Void) {
        let sound = last
        last = []
        guard !sound.isEmpty else { done(""); return }
        start(locale: locale) { _ in }
        sound.forEach(append)
        end(done)
        last = []
    }
    private var last: [AVAudioPCMBuffer] = []
    /// Seconds of the turn that just ended.
    var lastSeconds: Double { last.reduce(0) { $0 + Double($1.frameLength) / $1.format.sampleRate } }

    /// The talk key came up: wait for the final words (at most 2 s).
    func end(_ done: @escaping (String) -> Void) {
        guard let t = turn else { done(""); return }
        t.finish = done
        t.request.endAudio()
        last = t.takeSound()
        turn = nil
        DispatchQueue.main.asyncAfter(deadline: .now() + 2) {
            guard let f = t.finish else { return }
            t.finish = nil
            t.task?.cancel()
            f(t.latest)
        }
    }
}

/// Reads replies aloud with the Mac's own voices, offline: Vietnamese with
/// a Vietnamese voice (Linh), everything else in English.
final class MacVoice {
    private let synth = AVSpeechSynthesizer()

    func say(_ text: String) {
        let t = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !t.isEmpty, Talking.elsewhere?(.words(t)) != true else { return }
        let u = AVSpeechUtterance(string: t)
        u.voice = AVSpeechSynthesisVoice(language: MacVoice.isVietnamese(t) ? "vi-VN" : "en-US")
        synth.stopSpeaking(at: .immediate)
        synth.speak(u)
        // About 14 characters a second, plus a margin.
        Talking.unknown = true
        Talking.until = Date().addingTimeInterval(Double(t.count) / 14 + 1)
    }

    var isSpeaking: Bool { synth.isSpeaking }

    func hush() {
        synth.stopSpeaking(at: .immediate)
    }

    static func isVietnamese(_ t: String) -> Bool {
        let marks = "ăâđêôơưàáảãạằắẳẵặầấẩẫậèéẻẽẹềếểễệìíỉĩịòóỏõọồốổỗộờớởỡợùúủũụừứửữựỳýỷỹỵ"
        return t.lowercased().contains { marks.contains($0) }
    }
}
