import Foundation

/// Speech-to-text models that run on this Mac (sherpa-onnx), downloaded when
/// picked, and the helper that uses them. With one, a spoken task never
/// leaves the Mac and needs no Gemini key. The list and the Vietnamese
/// numbers come from OxiMux's dictation catalog and its benchmark (40 clips
/// of real Vietnamese speech, word error rate, lower is better).
struct LocalModel: Identifiable, Equatable {
    let id: String
    let name: String
    /// sherpa family for the helper: zipformer, transducer, whisper, sensevoice.
    let family: String
    let sizeMB: Int
    let url: String
    /// What it is good at, in a line.
    let note: String
    /// Language codes it handles ("*" for many).
    let languages: [String]
    /// A file that must exist once unpacked.
    let marker: String

    static let all: [LocalModel] = [
        LocalModel(id: "zipformer-vi", name: "Zipformer Vietnamese", family: "zipformer", sizeMB: 57,
                   url: "https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/sherpa-onnx-zipformer-vi-int8-2025-04-20.tar.bz2",
                   note: L("Best for Vietnamese: 10.2% of words wrong, and fast. Vietnamese only."), languages: ["vi"], marker: "tokens.txt"),
        LocalModel(id: "whisper-turbo", name: "Whisper Turbo", family: "whisper", sizeMB: 537,
                   url: "https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/sherpa-onnx-whisper-turbo.tar.bz2",
                   note: L("99 languages, mixes them freely. Vietnamese: 19.8% of words wrong. About 2.5 s a sentence."), languages: ["*"], marker: "turbo-tokens.txt"),
        LocalModel(id: "whisper-large-v3", name: "Whisper Large v3", family: "whisper", sizeMB: 1018,
                   url: "https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/sherpa-onnx-whisper-large-v3.tar.bz2",
                   note: L("99 languages, the most accurate Whisper; slower and larger."), languages: ["*"], marker: "large-v3-tokens.txt"),
        LocalModel(id: "whisper-small", name: "Whisper Small", family: "whisper", sizeMB: 610,
                   url: "https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/sherpa-onnx-whisper-small.tar.bz2",
                   note: L("99 languages, quicker than Turbo; weak at Vietnamese (31.7% of words wrong)."), languages: ["*"], marker: "small-tokens.txt"),
        LocalModel(id: "parakeet-v2", name: "Parakeet v2", family: "transducer", sizeMB: 460,
                   url: "https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/sherpa-onnx-nemo-parakeet-tdt-0.6b-v2-int8.tar.bz2",
                   note: L("English only, the most accurate English."), languages: ["en"], marker: "tokens.txt"),
        LocalModel(id: "parakeet-v3", name: "Parakeet v3", family: "transducer", sizeMB: 465,
                   url: "https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/sherpa-onnx-nemo-parakeet-tdt-0.6b-v3-int8.tar.bz2",
                   note: L("25 European languages. No Vietnamese."), languages: ["en", "fr", "de", "es", "it", "pt", "nl", "pl"], marker: "tokens.txt"),
        LocalModel(id: "sensevoice", name: "SenseVoice", family: "sensevoice", sizeMB: 158,
                   url: "https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/sherpa-onnx-sense-voice-zh-en-ja-ko-yue-int8-2025-09-09.tar.bz2",
                   note: L("Chinese, English, Japanese, Korean, Cantonese."), languages: ["zh", "en", "ja", "ko"], marker: "tokens.txt"),
    ]

    static func by(_ id: String) -> LocalModel? { all.first { $0.id == id } }

    /// The best one to suggest for a language ("vi-VN" -> Zipformer).
    static func recommended(for language: String) -> String {
        switch String(language.prefix(2)) {
        case "vi": return "zipformer-vi"
        case "en": return "parakeet-v2"
        default: return "whisper-turbo"
        }
    }

    var dir: URL {
        FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent("Library/Application Support/Oxidive/speech-models/\(id)")
    }

    var ready: Bool {
        let files = (try? FileManager.default.contentsOfDirectory(atPath: dir.path)) ?? []
        return files.contains(marker) && files.contains { $0.hasSuffix(".onnx") }
    }

    static var helper: URL { Bundle.main.executableURL!.deletingLastPathComponent().appendingPathComponent("oxidive-stt") }

    /// The command line oxidive-core runs for this model, if it is here.
    func command(language: String) -> String? {
        guard ready, FileManager.default.isExecutableFile(atPath: LocalModel.helper.path) else { return nil }
        let lang = family == "whisper" ? String(language.prefix(2)) : ""
        return "'\(LocalModel.helper.path)' '\(dir.path)' \(family) \(lang)".trimmingCharacters(in: .whitespaces)
    }

    func remove() {
        try? FileManager.default.removeItem(at: dir)
    }

    /// Download and unpack; `done` gets nil or what went wrong.
    func download(done: @escaping (String?) -> Void) {
        let model = self
        DispatchQueue.global().async {
            let parent = model.dir.deletingLastPathComponent()
            try? FileManager.default.createDirectory(at: parent, withIntermediateDirectories: true)
            let tmp = parent.appendingPathComponent("\(model.id).tar.bz2")
            let unpack = parent.appendingPathComponent("unpack-\(UUID().uuidString)")
            func run(_ path: String, _ args: [String]) -> Bool {
                let p = Process()
                p.executableURL = URL(fileURLWithPath: path)
                p.arguments = args
                p.standardOutput = FileHandle.nullDevice
                p.standardError = FileHandle.nullDevice
                guard (try? p.run()) != nil else { return false }
                p.waitUntilExit()
                return p.terminationStatus == 0
            }
            var problem: String?
            if !run("/usr/bin/curl", ["-fsSL", "--retry", "2", "-o", tmp.path, model.url]) {
                problem = L("The download failed. Check the connection and try again.")
            } else {
                try? FileManager.default.createDirectory(at: unpack, withIntermediateDirectories: true)
                if !run("/usr/bin/tar", ["-xjf", tmp.path, "-C", unpack.path]) {
                    problem = L("The downloaded file could not be unpacked.")
                } else if let inner = (try? FileManager.default.contentsOfDirectory(at: unpack, includingPropertiesForKeys: nil))?.first(where: { $0.hasDirectoryPath }) {
                    try? FileManager.default.removeItem(at: model.dir)
                    do { try FileManager.default.moveItem(at: inner, to: model.dir) } catch { problem = error.localizedDescription }
                }
            }
            try? FileManager.default.removeItem(at: tmp)
            try? FileManager.default.removeItem(at: unpack)
            // Test recordings that come with some models are not needed.
            try? FileManager.default.removeItem(at: model.dir.appendingPathComponent("test_wavs"))
            if problem == nil && !model.ready { problem = L("The model files are missing after the download.") }
            DispatchQueue.main.async { done(problem) }
        }
    }
}

/// The Vietnamese model, under the name older code uses.
enum SpeechModel {
    static var model: LocalModel { LocalModel.by("zipformer-vi")! }
    static var ready: Bool { model.ready }
    static var command: String? { model.command(language: "vi") }
    static func download(done: @escaping (String?) -> Void) { model.download(done: done) }
}
