import AVFoundation
import AppKit
import Speech
import SwiftUI

/// First-run setup: permissions, an API key that is checked before it is
/// saved, a check of the whole setup, and a first task to try. Each row
/// updates by itself while the window is open (macOS gives no callback when
/// a permission changes in System Settings).
struct OnboardingView: View {
    @ObservedObject var store: Store
    let tryTask: (String) -> Void
    let finish: () -> Void

    @State private var ax = AXIsProcessTrusted()
    @State private var screen = CGPreflightScreenCaptureAccess()
    @State private var mic = AVCaptureDevice.authorizationStatus(for: .audio)
    @State private var speech = SFSpeechRecognizer.authorizationStatus()
    @State private var key = ""
    @State private var keySaved = Keychain.read() != nil || ProcessInfo.processInfo.environment["GEMINI_API_KEY"] != nil
    @State private var keyNote = ""
    @State private var checking = false
    @State private var checks: [(ok: Bool?, text: String)] = []
    private let tick = Timer.publish(every: 1, on: .main, in: .common).autoconnect()

    var body: some View {
        VStack(alignment: .leading, spacing: 18) {
            VStack(alignment: .leading, spacing: 4) {
                Text("Welcome to Oxidive").font(.title2.bold())
                Text("Three short steps, about a minute. Everything updates as you go.").foregroundStyle(.secondary)
            }

            section(1, "Let Oxidive see and use the screen", done: ax && screen) {
                row("Accessibility", detail: "to find buttons by name and click them", ok: ax) {
                    let o = [kAXTrustedCheckOptionPrompt.takeUnretainedValue() as String: true] as CFDictionary
                    if !AXIsProcessTrustedWithOptions(o) { open("Privacy_Accessibility") }
                }
                row("Screen Recording", detail: "to look at the screen", ok: screen) {
                    if !CGRequestScreenCaptureAccess() { open("Privacy_ScreenCapture") }
                }
                if !screen {
                    HStack {
                        Text("Already switched on? macOS applies it after a restart of the app.").font(.caption).foregroundStyle(.secondary)
                        Button("Reopen Oxidive") { Self.relaunch() }.controlSize(.small)
                    }
                }
                row("Microphone and Speech (optional)", detail: "to give tasks by voice", ok: mic == .authorized && speech == .authorized) {
                    if mic == .denied || speech == .denied { open("Privacy_Microphone"); return }
                    AVCaptureDevice.requestAccess(for: .audio) { _ in }
                    SFSpeechRecognizer.requestAuthorization { _ in }
                }
            }

            section(2, "Add a Gemini API key (free)", done: keySaved) {
                if keySaved {
                    Label(keyNote.isEmpty ? "A key is saved in your Keychain." : keyNote, systemImage: "checkmark.seal").foregroundStyle(Theme.teal)
                } else {
                    HStack {
                        SecureField("Paste the key", text: $key).textFieldStyle(.roundedBorder)
                        Button("Check and save") { checkKey() }.disabled(key.trimmingCharacters(in: .whitespaces).isEmpty)
                    }
                    HStack {
                        Button("Get a key") { NSWorkspace.shared.open(URL(string: "https://aistudio.google.com/apikey")!) }.controlSize(.small)
                        Text(keyNote.isEmpty ? "Opens Google AI Studio. Create a key, copy it, paste it here." : keyNote)
                            .font(.caption).foregroundStyle(keyNote.isEmpty ? .secondary : Theme.amber)
                    }
                }
            }

            section(3, "Check everything and try a task", done: !checks.isEmpty && checks.allSatisfy { $0.ok != false }) {
                HStack {
                    Button(checking ? "Checking…" : "Run checks") { runChecks() }.disabled(checking)
                    Button("Try: open Calculator") { tryTask("Open Calculator") }.disabled(!(ax && screen && keySaved))
                }
                ForEach(Array(checks.enumerated()), id: \.offset) { _, c in
                    Label(c.text, systemImage: c.ok == true ? "checkmark.circle.fill" : c.ok == false ? "xmark.circle" : "minus.circle")
                        .foregroundStyle(c.ok == true ? Theme.teal : c.ok == false ? Theme.amber : .secondary)
                        .font(.callout)
                }
            }

            HStack {
                Text("Later: Option+Space opens the bar; hold Right Option to speak.").font(.caption).foregroundStyle(.secondary)
                Spacer()
                Button(ax && screen && keySaved ? "Done" : "Finish later") { finish() }.keyboardShortcut(.defaultAction)
            }
        }
        .padding(24)
        .frame(width: 560)
        .onReceive(tick) { _ in
            ax = AXIsProcessTrusted()
            screen = CGPreflightScreenCaptureAccess()
            mic = AVCaptureDevice.authorizationStatus(for: .audio)
            speech = SFSpeechRecognizer.authorizationStatus()
        }
    }

    private func section<C: View>(_ n: Int, _ title: String, done: Bool, @ViewBuilder content: () -> C) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            Label(title, systemImage: done ? "checkmark.circle.fill" : "\(n).circle")
                .font(.headline).foregroundStyle(done ? Theme.teal : .primary)
            VStack(alignment: .leading, spacing: 8, content: content).padding(.leading, 26)
        }
    }

    private func row(_ name: String, detail: String, ok: Bool, allow: @escaping () -> Void) -> some View {
        HStack {
            Image(systemName: ok ? "checkmark.circle.fill" : "circle").foregroundStyle(ok ? Theme.teal : .secondary)
            VStack(alignment: .leading, spacing: 1) {
                Text(name)
                Text(detail).font(.caption).foregroundStyle(.secondary)
            }
            Spacer()
            if !ok { Button("Allow", action: allow) }
        }
    }

    private func open(_ pane: String) {
        NSWorkspace.shared.open(URL(string: "x-apple.systempreferences:com.apple.preference.security?\(pane)")!)
    }

    /// Ask Google whether the key works before keeping it.
    private func checkKey() {
        let k = key.trimmingCharacters(in: .whitespacesAndNewlines)
        keyNote = "Checking…"
        var req = URLRequest(url: URL(string: "https://generativelanguage.googleapis.com/v1beta/models?pageSize=1")!, timeoutInterval: 15)
        req.setValue(k, forHTTPHeaderField: "x-goog-api-key")
        URLSession.shared.dataTask(with: req) { _, resp, err in
            let code = (resp as? HTTPURLResponse)?.statusCode ?? 0
            DispatchQueue.main.async {
                if code == 200 {
                    keySaved = Keychain.save(k, account: "gemini")
                    keyNote = keySaved ? "The key works and is saved in your Keychain." : "The key works, but the Keychain refused it."
                    key = ""
                } else if err != nil {
                    keyNote = "No connection to Google. Check the internet and try again."
                } else {
                    keyNote = "Google did not accept this key (\(code)). Copy it again from AI Studio."
                }
            }
        }.resume()
    }

    /// Run `oxidive-core doctor`: permissions as the core sees them, the
    /// key, and a real round trip to the planner and the voice model.
    private func runChecks() {
        checking = true
        checks = []
        DispatchQueue.global().async {
            let p = Process()
            p.executableURL = Bundle.main.executableURL!.deletingLastPathComponent().appendingPathComponent("oxidive-core")
            p.arguments = ["doctor"]
            var env = ProcessInfo.processInfo.environment
            if let k = Keychain.read() { env["GEMINI_API_KEY"] = k }
            p.environment = env
            let out = Pipe()
            p.standardOutput = out
            p.standardError = out
            try? p.run()
            p.waitUntilExit()
            let text = String(data: out.fileHandleForReading.readDataToEndOfFile(), encoding: .utf8) ?? ""
            let rows: [(ok: Bool?, text: String)] = text.split(separator: "\n").compactMap { line in
                let l = String(line)
                guard l.count > 5 else { return nil }
                var body = String(l.dropFirst(5))
                body = body.prefix(1).uppercased() + body.dropFirst()
                body = body.replacingOccurrences(of: " (optional; see docs/DEVELOPMENT.md)", with: " (optional)")
                if l.contains("GEMINI_API_KEY") {
                    return l.hasPrefix("ok") ? (true, "Gemini key") : (false, "No Gemini key yet: add one in step 2")
                }
                if l.hasPrefix("ok") { return (true, body) }
                if l.hasPrefix("--") { return (nil, body) }
                return (false, body)
            }
            DispatchQueue.main.async {
                checks = rows.isEmpty ? [(false, "The checks did not run.")] : rows
                checking = false
            }
        }
    }

    static func relaunch() {
        let path = Bundle.main.bundleURL.path
        let p = Process()
        p.executableURL = URL(fileURLWithPath: "/bin/sh")
        p.arguments = ["-c", "sleep 1; open \"\(path)\""]
        try? p.run()
        NSApp.terminate(nil)
    }
}
