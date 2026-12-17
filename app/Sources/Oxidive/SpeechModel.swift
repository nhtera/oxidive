import Foundation

/// The Vietnamese speech model that runs on this Mac (sherpa-onnx zipformer,
/// about 57 MB), and the helper that uses it. With it, a spoken task never
/// leaves the Mac and needs no Gemini key.
enum SpeechModel {
    static let url = URL(string: "https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/sherpa-onnx-zipformer-vi-int8-2025-04-20.tar.bz2")!

    static var dir: URL {
        FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent("Library/Application Support/Oxidive/speech-models/zipformer-vi")
    }

    static var ready: Bool {
        let files = (try? FileManager.default.contentsOfDirectory(atPath: dir.path)) ?? []
        return files.contains("tokens.txt") && files.contains { $0.hasPrefix("encoder") } && files.contains { $0.hasPrefix("joiner") }
    }

    static var helper: URL { Bundle.main.executableURL!.deletingLastPathComponent().appendingPathComponent("oxidive-stt") }

    /// The command line oxidive-core runs for on-device speech.
    static var command: String? {
        guard ready, FileManager.default.isExecutableFile(atPath: helper.path) else { return nil }
        return "'\(helper.path)' '\(dir.path)'"
    }

    /// Download and unpack the model; `done` gets nil or what went wrong.
    static func download(done: @escaping (String?) -> Void) {
        DispatchQueue.global().async {
            let parent = dir.deletingLastPathComponent()
            try? FileManager.default.createDirectory(at: parent, withIntermediateDirectories: true)
            let tmp = parent.appendingPathComponent("zipformer-vi.tar.bz2")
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
            if !run("/usr/bin/curl", ["-fsSL", "--retry", "2", "-o", tmp.path, url.absoluteString]) {
                problem = L("The download failed. Check the connection and try again.")
            } else {
                try? FileManager.default.createDirectory(at: unpack, withIntermediateDirectories: true)
                if !run("/usr/bin/tar", ["-xjf", tmp.path, "-C", unpack.path]) {
                    problem = L("The downloaded file could not be unpacked.")
                } else if let inner = (try? FileManager.default.contentsOfDirectory(at: unpack, includingPropertiesForKeys: nil))?.first {
                    try? FileManager.default.removeItem(at: dir)
                    do { try FileManager.default.moveItem(at: inner, to: dir) } catch { problem = error.localizedDescription }
                }
            }
            try? FileManager.default.removeItem(at: tmp)
            try? FileManager.default.removeItem(at: unpack)
            if problem == nil && !ready { problem = L("The model files are missing after the download.") }
            DispatchQueue.main.async { done(problem) }
        }
    }
}
