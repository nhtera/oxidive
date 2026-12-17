import AVFoundation
import Speech

/// The Mac's built-in speech recognizer (Speech framework). English runs on
/// the Mac; languages without an on-device model, such as Vietnamese on
/// macOS 15, go through Apple's servers.
final class MacListener {
    private var task: SFSpeechRecognitionTask?
    private var request: SFSpeechAudioBufferRecognitionRequest?
    private var latest = ""
    private var finish: ((String) -> Void)?
    /// Why the last recognition ended without words, for the voice test.
    var lastError = ""

    static func authorize() {
        if SFSpeechRecognizer.authorizationStatus() == .notDetermined {
            SFSpeechRecognizer.requestAuthorization { _ in }
        }
    }

    /// Whether this language is recognized without leaving the Mac.
    static func onDevice(_ locale: String) -> Bool {
        SFSpeechRecognizer(locale: Locale(identifier: locale))?.supportsOnDeviceRecognition ?? false
    }

    func start(locale: String, onPartial: @escaping (String) -> Void) {
        MacListener.authorize()
        guard let rec = SFSpeechRecognizer(locale: Locale(identifier: locale)), rec.isAvailable else { lastError = "recognizer unavailable for \(locale)"; return }
        let req = SFSpeechAudioBufferRecognitionRequest()
        req.shouldReportPartialResults = true
        req.requiresOnDeviceRecognition = rec.supportsOnDeviceRecognition
        req.addsPunctuation = true
        latest = ""
        lastError = ""
        request = req
        task = rec.recognitionTask(with: req) { [weak self] result, error in
            guard let self else { return }
            if let r = result {
                self.latest = r.bestTranscription.formattedString
                DispatchQueue.main.async { onPartial(self.latest) }
            }
            if let error { self.lastError = (error as NSError).localizedDescription + " (\((error as NSError).code))" }
            if result?.isFinal == true || error != nil {
                let text = self.latest
                DispatchQueue.main.async {
                    self.finish?(text)
                    self.finish = nil
                }
            }
        }
    }

    /// Load the recognizer once at launch: the first recognition after
    /// launch came back empty while the on-device model was still loading.
    func warmUp(locale: String) {
        guard SFSpeechRecognizer.authorizationStatus() == .authorized,
              let rec = SFSpeechRecognizer(locale: Locale(identifier: locale)), rec.isAvailable,
              let fmt = AVAudioFormat(standardFormatWithSampleRate: 16000, channels: 1),
              let buf = AVAudioPCMBuffer(pcmFormat: fmt, frameCapacity: 8000) else { return }
        buf.frameLength = 8000
        let req = SFSpeechAudioBufferRecognitionRequest()
        req.requiresOnDeviceRecognition = rec.supportsOnDeviceRecognition
        req.append(buf)
        req.endAudio()
        warm = rec.recognitionTask(with: req) { [weak self] _, _ in self?.warm = nil }
    }
    private var warm: SFSpeechRecognitionTask?

    func append(_ buf: AVAudioPCMBuffer) {
        request?.append(buf)
    }

    /// The talk key came up: wait for the final words (at most 2 s).
    func end(_ done: @escaping (String) -> Void) {
        guard request != nil else { done(""); return }
        finish = done
        request?.endAudio()
        request = nil
        DispatchQueue.main.asyncAfter(deadline: .now() + 2) { [weak self] in
            guard let self, let f = self.finish else { return }
            self.finish = nil
            self.task?.cancel()
            f(self.latest)
        }
    }
}

/// Reads replies aloud with the Mac's own voices, offline: Vietnamese with
/// a Vietnamese voice (Linh), everything else in English.
final class MacVoice {
    private let synth = AVSpeechSynthesizer()

    func say(_ text: String) {
        let t = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !t.isEmpty else { return }
        let u = AVSpeechUtterance(string: t)
        u.voice = AVSpeechSynthesisVoice(language: MacVoice.isVietnamese(t) ? "vi-VN" : "en-US")
        synth.stopSpeaking(at: .immediate)
        synth.speak(u)
        // About 14 characters a second, plus a margin.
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
