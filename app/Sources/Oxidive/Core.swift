import Foundation

/// The Rust core as a child process, spoken to in JSON lines. As a child of
/// the app it shares the app's Screen Recording and Accessibility grants.
final class Core {
    var onEvent: (([String: Any]) -> Void)?
    var onExit: (() -> Void)?
    private var process: Process?
    private var input: FileHandle?
    private var buffer = Data()
    let fake: Bool

    init() {
        fake = ProcessInfo.processInfo.environment["OXIDIVE_FAKE"] == "1"
    }

    private var executable: URL {
        if let p = ProcessInfo.processInfo.environment["OXIDIVE_CORE"] { return URL(fileURLWithPath: p) }
        return Bundle.main.executableURL!.deletingLastPathComponent().appendingPathComponent("oxidive-core")
    }

    func start() {
        let p = Process()
        p.executableURL = executable
        p.arguments = ["serve"] + (fake ? ["--fake"] : [])
        let inPipe = Pipe(), outPipe = Pipe()
        p.standardInput = inPipe
        p.standardOutput = outPipe
        p.standardError = FileHandle.standardError
        outPipe.fileHandleForReading.readabilityHandler = { [weak self] h in
            let chunk = h.availableData
            DispatchQueue.main.async { self?.consume(chunk) }
        }
        p.terminationHandler = { [weak self] _ in
            DispatchQueue.main.async { self?.onExit?() }
        }
        do {
            try p.run()
            process = p
            input = inPipe.fileHandleForWriting
        } catch {
            onEvent?(["ev": "error", "text": "Could not start the Oxidive core: \(error.localizedDescription)"])
        }
    }

    private func consume(_ chunk: Data) {
        buffer.append(chunk)
        while let nl = buffer.firstIndex(of: 0x0A) {
            let line = buffer[buffer.startIndex..<nl]
            buffer.removeSubrange(buffer.startIndex...nl)
            if let obj = try? JSONSerialization.jsonObject(with: line) as? [String: Any] {
                onEvent?(obj)
            }
        }
    }

    /// Send one command. The `start` command carries the key over this pipe
    /// only; it is never logged.
    func send(_ cmd: [String: Any]) {
        guard let input, var data = try? JSONSerialization.data(withJSONObject: cmd) else { return }
        data.append(0x0A)
        try? input.write(contentsOf: data)
    }

    func quit() {
        send(["cmd": "quit"])
        process?.terminate()
    }
}
