import Foundation

/// Reads replies aloud with a Gemini TTS voice, streamed: the first sound
/// plays about half a second after the request (2.5 s when waiting for the
/// whole clip). Falls back to the Mac's own voice with no key or network.
final class GeminiVoice {
    static let voices = ["Aoede", "Kore", "Leda", "Zephyr", "Puck", "Charon", "Fenrir", "Orus"]
    private let speaker = Speaker()
    private let fallback = MacVoice()
    private var task: Task<Void, Never>?

    func say(_ text: String) {
        let t = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !t.isEmpty else { return }
        hush()
        _ = Talking.elsewhere?(.begin)
        let env = ProcessInfo.processInfo.environment
        guard let key = Keychain.read("gemini") ?? env["GEMINI_API_KEY"], !key.isEmpty,
              let url = URL(string: "https://generativelanguage.googleapis.com/v1beta/models/gemini-3.8-flash-tts:streamGenerateContent?alt=sse") else {
            fallback.say(t)
            return
        }
        let voice = UserDefaults.standard.string(forKey: "geminiVoice") ?? "Aoede"
        let body: [String: Any] = [
            "contents": [["parts": [["text": t]]]],
            "generationConfig": [
                "responseModalities": ["AUDIO"],
                "speechConfig": ["voiceConfig": ["prebuiltVoiceConfig": ["voiceName": voice]]],
            ],
        ]
        var req = URLRequest(url: url, timeoutInterval: 15)
        req.httpMethod = "POST"
        req.setValue("application/json", forHTTPHeaderField: "Content-Type")
        req.setValue(key, forHTTPHeaderField: "x-goog-api-key")
        req.httpBody = try? JSONSerialization.data(withJSONObject: body)
        task = Task { [weak self] in
            guard let self else { return }
            var played = false
            do {
                let (bytes, _) = try await URLSession.shared.bytes(for: req)
                for try await line in bytes.lines {
                    if Task.isCancelled { return }
                    guard line.hasPrefix("data:"),
                          let json = try? JSONSerialization.jsonObject(with: Data(line.dropFirst(5).utf8)) as? [String: Any],
                          let cands = json["candidates"] as? [[String: Any]],
                          let content = cands.first?["content"] as? [String: Any],
                          let parts = content["parts"] as? [[String: Any]],
                          let inline = parts.first?["inlineData"] as? [String: Any],
                          let b64 = inline["data"] as? String else { continue }
                    played = true
                    await MainActor.run { self.speaker.play(base64: b64) }
                }
            } catch {}
            if !played && !Task.isCancelled {
                await MainActor.run { self.fallback.say(t) }
            }
        }
    }

    func hush() {
        task?.cancel()
        speaker.hush()
        fallback.hush()
    }
}
