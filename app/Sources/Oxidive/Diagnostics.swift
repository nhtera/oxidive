import AVFoundation
import AppKit
import Speech

/// A plain-text report for "Copy Diagnostics". It never holds an API key
/// (only whether one is saved), screenshots or task recordings; the home
/// folder's path is shortened to ~.
enum Diagnostics {
    static func report() -> String {
        var out: [String] = []
        let info = Bundle.main.infoDictionary ?? [:]
        out.append("Oxidive \(info["CFBundleShortVersionString"] ?? "?") (\(info["CFBundleVersion"] ?? "?"))")
        out.append("macOS \(ProcessInfo.processInfo.operatingSystemVersionString)")
        out.append("Mac \(sysctl("hw.model")), \(sysctl("machdep.cpu.brand_string")), \(ProcessInfo.processInfo.physicalMemory / 1_073_741_824) GB")
        out.append("")
        out.append("Permissions: accessibility \(AXIsProcessTrusted()), screen recording \(CGPreflightScreenCaptureAccess()), microphone \(name(AVCaptureDevice.authorizationStatus(for: .audio))), speech \(SFSpeechRecognizer.authorizationStatus().rawValue)")
        let mics = Microphones.all().map(\.name).joined(separator: ", ")
        let chosen = Microphones.chosen.isEmpty ? "system default" : Microphones.chosen
        out.append("Microphones: \(mics.isEmpty ? "none" : mics); chosen: \(chosen); default input: \(AVCaptureDevice.default(for: .audio)?.localizedName ?? "none")")
        out.append("")
        out.append("Settings:")
        let d = UserDefaults.standard
        for k in ["voice", "voiceEngine", "voiceLanguage", "replyVoice", "provider", "model.claude-code", "model.codex", "routeHard", "hardModel", "barShortcut", "autoUpdate",
                  "holdCountdown", "maxActions", "background", "gameChoice", "verifyDone", "webLink", "bgWeb", "strict", "speed", "onboarded", "privacyAccepted"] {
            if let v = d.object(forKey: k) { out.append("  \(k) = \(v)") }
        }
        out.append("  gemini key saved = \(Keychain.read() != nil)")
        out.append("  pointing model on = \(!(d.string(forKey: "pointerCmd") ?? "").isEmpty)")
        out.append("")
        out.append("== doctor ==")
        out.append(doctor())
        out.append("== app.log (last 200 lines) ==")
        out.append(Log.tail("app.log", 200))
        out.append("== core.log (last 200 lines) ==")
        out.append(Log.tail("core.log", 200))
        out.append("== core-panic.log (last 80 lines) ==")
        out.append(Log.tail("core-panic.log", 80))
        out.append(contentsOf: crashReports())
        let home = NSHomeDirectory()
        return out.joined(separator: "\n").replacingOccurrences(of: home, with: "~")
    }

    /// The newest crash reports of the app and the core, cut to their head
    /// and the crashed thread.
    private static func crashReports() -> [String] {
        let dir = FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent("Library/Logs/DiagnosticReports")
        let files = ((try? FileManager.default.contentsOfDirectory(at: dir, includingPropertiesForKeys: [.contentModificationDateKey])) ?? [])
            .filter { $0.lastPathComponent.lowercased().hasPrefix("oxidive") }
            .sorted { (mod($0) ?? .distantPast) > (mod($1) ?? .distantPast) }
            .prefix(3)
        if files.isEmpty { return ["== crash reports ==", "(none)"] }
        return files.flatMap { url -> [String] in
            let text = (try? String(contentsOf: url, encoding: .utf8)) ?? ""
            return ["== crash report \(url.lastPathComponent) ==", String(text.prefix(12_000))]
        }
    }

    private static func mod(_ url: URL) -> Date? {
        (try? url.resourceValues(forKeys: [.contentModificationDateKey]))?.contentModificationDate
    }

    private static func doctor() -> String {
        let p = Process()
        p.executableURL = Bundle.main.executableURL!.deletingLastPathComponent().appendingPathComponent("oxidive-core")
        p.arguments = ["doctor"]
        var env = ProcessInfo.processInfo.environment
        if let k = Keychain.read() { env["GEMINI_API_KEY"] = k }
        p.environment = env
        let pipe = Pipe()
        p.standardOutput = pipe
        p.standardError = pipe
        guard (try? p.run()) != nil else { return "(doctor did not run)" }
        let deadline = Date().addingTimeInterval(20)
        while p.isRunning && Date() < deadline { usleep(100_000) }
        if p.isRunning { p.terminate(); return "(doctor timed out)" }
        return String(data: pipe.fileHandleForReading.readDataToEndOfFile(), encoding: .utf8) ?? ""
    }

    private static func sysctl(_ key: String) -> String {
        var size = 0
        guard sysctlbyname(key, nil, &size, nil, 0) == 0, size > 0 else { return "?" }
        var buf = [CChar](repeating: 0, count: size)
        sysctlbyname(key, &buf, &size, nil, 0)
        return String(cString: buf)
    }

    private static func name(_ s: AVAuthorizationStatus) -> String {
        switch s {
        case .authorized: return "allowed"
        case .denied: return "denied"
        case .restricted: return "restricted"
        default: return "not asked"
        }
    }
}
