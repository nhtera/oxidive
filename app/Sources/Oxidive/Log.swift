import Foundation

/// Plain-text logs in ~/Library/Logs/Oxidive: app.log for the app,
/// core.log for the core's own messages. Each file is cut at 2 MB, keeping
/// one older copy (.1). No API key, no task screenshots, no typed text of
/// password fields ever goes here.
enum Log {
    /// Tests keep theirs apart: they run as the same user as the real app.
    static let dir = NSClassFromString("XCTestCase") != nil
        ? FileManager.default.temporaryDirectory.appendingPathComponent("oxidive-test-logs")
        : FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent("Library/Logs/Oxidive")
    private static let queue = DispatchQueue(label: "oxidive.log")
    private static let limit = 2_000_000
    private static let stamp: DateFormatter = {
        let f = DateFormatter()
        f.dateFormat = "yyyy-MM-dd HH:mm:ss.SSS"
        return f
    }()

    static func app(_ text: String) { write("app.log", "\(stamp.string(from: Date())) \(text)\n") }

    /// Raw lines the core printed to stderr.
    static func core(_ data: Data) { queue.async { appendRaw("core.log", data) } }

    private static func write(_ file: String, _ line: String) {
        queue.async { appendRaw(file, Data(line.utf8)) }
    }

    private static func appendRaw(_ file: String, _ data: Data) {
        let fm = FileManager.default
        try? fm.createDirectory(at: dir, withIntermediateDirectories: true)
        let url = dir.appendingPathComponent(file)
        if let size = (try? fm.attributesOfItem(atPath: url.path))?[.size] as? Int, size > limit {
            let old = dir.appendingPathComponent(file + ".1")
            try? fm.removeItem(at: old)
            try? fm.moveItem(at: url, to: old)
        }
        if !fm.fileExists(atPath: url.path) { fm.createFile(atPath: url.path, contents: nil) }
        if let h = try? FileHandle(forWritingTo: url) {
            h.seekToEndOfFile()
            h.write(data)
            try? h.close()
        }
    }

    /// The last `n` lines of a log, for diagnostics.
    static func tail(_ file: String, _ n: Int) -> String {
        guard let s = try? String(contentsOf: dir.appendingPathComponent(file), encoding: .utf8) else { return "(none)" }
        return s.split(separator: "\n", omittingEmptySubsequences: false).suffix(n).joined(separator: "\n")
    }
}
