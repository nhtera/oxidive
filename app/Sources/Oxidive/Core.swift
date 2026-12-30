import Foundation

/// The Rust core as a child process, spoken to in JSON lines. As a child of
/// the app it shares the app's Screen Recording and Accessibility grants.
///
/// Supervised: if it exits it is started again after 1, 2 then 4 s; after
/// 3 exits within 60 s it is left stopped and the app says so. A ping every
/// 5 s catches a core that hangs: no answer for 20 s and it is restarted.
final class Core {
    var onEvent: (([String: Any]) -> Void)?
    /// The core stopped for good (it kept exiting); words for the bar.
    var onGaveUp: ((String) -> Void)?
    private var process: Process?
    private var input: FileHandle?
    private var buffer = Data()
    private var exits: [Date] = []
    private var quitting = false
    private var lastHeard = Date()
    private var heartbeat: Timer?
    /// The task's last state and when the core last said anything about it.
    /// "thinking" for 90 s with nothing else is a stuck task (the planner
    /// itself gives up after 45 s): the core is restarted.
    private var taskState = ""
    private var lastTaskEvent = Date()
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
        let inPipe = Pipe(), outPipe = Pipe(), errPipe = Pipe()
        p.standardInput = inPipe
        p.standardOutput = outPipe
        p.standardError = errPipe
        outPipe.fileHandleForReading.readabilityHandler = { [weak self] h in
            let chunk = h.availableData
            // End of file: stop reading, or this handler spins on empty
            // reads at full CPU.
            if chunk.isEmpty { h.readabilityHandler = nil; return }
            DispatchQueue.main.async { self?.consume(chunk) }
        }
        errPipe.fileHandleForReading.readabilityHandler = { h in
            let chunk = h.availableData
            if chunk.isEmpty { h.readabilityHandler = nil; return }
            Log.core(chunk)
        }
        p.terminationHandler = { [weak self] proc in
            let status = proc.terminationStatus, reason = proc.terminationReason == .uncaughtSignal ? "signal" : "exit"
            DispatchQueue.main.async { self?.exited("\(reason) \(status)") }
        }
        do {
            try p.run()
            process = p
            input = inPipe.fileHandleForWriting
            lastHeard = Date()
            Log.app("core started, pid \(p.processIdentifier)")
            startHeartbeat()
        } catch {
            Log.app("core could not start: \(error.localizedDescription)")
            onEvent?(["ev": "error", "text": "Could not start the Oxidive core: \(error.localizedDescription)"])
        }
    }

    private func exited(_ how: String) {
        process = nil
        input = nil
        heartbeat?.invalidate()
        guard !quitting else { return }
        Log.app("core stopped (\(how))")
        let now = Date()
        exits = exits.filter { now.timeIntervalSince($0) < 60 } + [now]
        if exits.count > 3 {
            Log.app("core stopped 3 times within a minute; not restarting")
            onGaveUp?("The Oxidive core keeps stopping. Use Copy Diagnostics in the menu and send it to the developer, then quit and reopen Oxidive.")
            return
        }
        let delay = [1.0, 2.0, 4.0][min(exits.count - 1, 2)]
        onEvent?(["ev": "error", "text": "The Oxidive core stopped. Restarting it in \(Int(delay)) s."])
        DispatchQueue.main.asyncAfter(deadline: .now() + delay) { [weak self] in
            guard let self, !self.quitting, self.process == nil else { return }
            self.start()
            self.send(["cmd": "status"])
        }
    }

    private func startHeartbeat() {
        heartbeat?.invalidate()
        var lastTick = Date()
        heartbeat = Timer.scheduledTimer(withTimeInterval: 5, repeats: true) { [weak self] _ in
            guard let self, let p = self.process else { return }
            // A tick that comes long after the one before means the Mac
            // slept (or App Nap held the timer): the core was asleep too
            // and could not answer. Start counting again rather than
            // restart it (it was restarted every 15 to 18 min all night,
            // at each dark wake).
            let gap = Date().timeIntervalSince(lastTick)
            lastTick = Date()
            if gap > 15 {
                self.lastHeard = Date()
                self.lastTaskEvent = Date()
                self.send(["cmd": "ping"])
                return
            }
            if Date().timeIntervalSince(self.lastHeard) > 20 {
                Log.app("core did not answer for 20 s; restarting it")
                p.terminate()
                return
            }
            // OXIDIVE_WATCHDOG_SECS shortens the wait, for testing.
            let limit = Double(ProcessInfo.processInfo.environment["OXIDIVE_WATCHDOG_SECS"] ?? "") ?? 90
            if self.taskState == "thinking" && Date().timeIntervalSince(self.lastTaskEvent) > limit {
                Log.app("a task was stuck on thinking for \(Int(limit)) s; restarting the core")
                self.taskState = ""
                self.onEvent?(["ev": "error", "fatal": true, "text": "Oxidive got stuck for 90 seconds and restarted. The task was stopped; you can run it again."])
                self.end(p, after: "stop")
                return
            }
            self.send(["cmd": "ping"])
        }
    }

    private func consume(_ chunk: Data) {
        lastHeard = Date()
        buffer.append(chunk)
        while let nl = buffer.firstIndex(of: 0x0A) {
            let line = buffer[buffer.startIndex..<nl]
            buffer.removeSubrange(buffer.startIndex...nl)
            if let obj = try? JSONSerialization.jsonObject(with: line) as? [String: Any] {
                if obj["ev"] as? String == "pong" { continue }
                lastTaskEvent = Date()
                if obj["ev"] as? String == "state" { taskState = obj["state"] as? String ?? "" }
                if obj["ev"] as? String == "done" { taskState = "" }
                if obj["ev"] as? String == "error", let t = obj["text"] as? String { Log.app("core error: \(t)") }
                onEvent?(obj)
            }
        }
    }

    /// Send one command. The `start` command carries the key over this pipe
    /// only; it is never logged. A write to a core that just died fails
    /// quietly (SIGPIPE is ignored at launch) and the supervisor restarts it.
    func send(_ cmd: [String: Any]) {
        guard let input, var data = try? JSONSerialization.data(withJSONObject: cmd) else { return }
        data.append(0x0A)
        do {
            try input.write(contentsOf: data)
        } catch {
            Log.app("write to core failed: \(error.localizedDescription)")
        }
    }

    func quit() {
        quitting = true
        heartbeat?.invalidate()
        if let process { end(process, after: "quit") }
    }

    /// End the core, but let it finish first what must not be left halfway:
    /// a mouse button held down stays down when its process is killed.
    func end(_ p: Process, after cmd: String, wait: TimeInterval = 0.6) {
        send(["cmd": cmd])
        let limit = Date().addingTimeInterval(wait)
        while p.isRunning && Date() < limit { usleep(10_000) }
        p.terminate()
    }
}
