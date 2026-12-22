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
    @State private var keySaved = Keychain.read() != nil || ProcessInfo.processInfo.environment["GEMINI_API_KEY"] != nil || Provider.current.cli
    @State private var checkingPlan = false
    @State private var keyNote = ""
    @State private var keyBad = false
    @State private var checkingKey = false
    @State private var replacing = false
    @State private var checking = false
    @State private var checks: [(ok: Bool?, text: String)] = []
    private let tick = Timer.publish(every: 1, on: .main, in: .common).autoconnect()

    private var permsDone: Bool { ax && screen }
    private var checksDone: Bool { !checks.isEmpty && checks.allSatisfy { $0.ok != false } }
    private var doneCount: Int { [permsDone, keySaved, checksDone].filter { $0 }.count }

    var body: some View {
        VStack(alignment: .leading, spacing: 16) {
            header
            card(1, L("Let Oxidive see and use the screen"), L("Turned on in System Settings, checked as you go."), state: permsDone ? .done : .needed) {
                row("hand.point.up.left", L("Accessibility"), L("Find buttons by name and click them"), ok: ax) {
                    guard Fence.open("permission prompt") else { return }
                    let o = [kAXTrustedCheckOptionPrompt.takeUnretainedValue() as String: true] as CFDictionary
                    if !AXIsProcessTrustedWithOptions(o) { open("Privacy_Accessibility") }
                }
                row("rectangle.dashed.badge.record", L("Screen Recording"), L("Look at the screen"), ok: screen) {
                    guard Fence.open("permission prompt") else { return }
                    if !CGRequestScreenCaptureAccess() { open("Privacy_ScreenCapture") }
                }
                if !screen {
                    HStack(spacing: 6) {
                        Image(systemName: "info.circle")
                        Text(L("Switched it on already? macOS applies it after Oxidive reopens."))
                        Spacer()
                        Button(L("Reopen Oxidive")) { Self.relaunch() }.controlSize(.small)
                    }
                    .font(.caption).foregroundStyle(.secondary)
                }
                row("mic", L("Microphone and Speech"), L("Optional, for giving tasks by voice"), ok: mic == .authorized && speech == .authorized, optional: true) {
                    if mic == .denied || speech == .denied { open("Privacy_Microphone"); return }
                    guard Fence.open("permission prompt") else { return }
                    AVCaptureDevice.requestAccess(for: .audio) { _ in }
                    SFSpeechRecognizer.requestAuthorization { _ in }
                }
            }
            card(2, L("Add a Gemini API key"), L("Free from Google AI Studio. Kept in your Keychain."), state: keySaved ? .done : .needed) {
                if keySaved && !replacing {
                    HStack {
                        Image(systemName: "key.fill").foregroundStyle(Theme.teal)
                        Text(keyNote.isEmpty ? (Provider.current.cli ? Provider.current.title : L("A key is saved.")) : keyNote).font(.callout)
                        Spacer()
                        Button(L("Replace")) { replacing = true; keyNote = "" }.buttonStyle(.link).font(.callout).tint(Theme.teal)
                    }
                } else {
                    HStack(spacing: 8) {
                        SecureField(L("Paste your key"), text: $key)
                            .textFieldStyle(.plain)
                            .padding(.horizontal, 10).frame(height: 30)
                            .background(RoundedRectangle(cornerRadius: 7).fill(Color.white.opacity(0.06)))
                            .overlay(RoundedRectangle(cornerRadius: 7).stroke(keyBad ? Theme.amber.opacity(0.8) : Color.white.opacity(0.12)))
                            .onSubmit(checkKey)
                        Button(checkingKey ? L("Checking…") : L("Check and save"), action: checkKey)
                            .buttonStyle(.borderedProminent).tint(Theme.teal)
                            .disabled(key.trimmingCharacters(in: .whitespaces).isEmpty || checkingKey)
                    }
                    HStack(spacing: 4) {
                        if keyNote.isEmpty {
                            Text(L("No key yet?")).foregroundStyle(.secondary)
                            Button(L("Get one free at Google AI Studio ↗")) { NSWorkspace.shared.open(URL(string: "https://aistudio.google.com/apikey")!) }.buttonStyle(.link)
                        } else {
                            Image(systemName: "exclamationmark.triangle.fill")
                            Text(keyNote)
                        }
                    }
                    .font(.caption).foregroundStyle(keyNote.isEmpty ? .secondary : Theme.amber)
                    HStack(spacing: 4) {
                        Text(L("Or plan with a subscription you are signed in to:")).foregroundStyle(.secondary)
                        Button("Claude Code") { usePlan("claude-code") }.buttonStyle(.link)
                        Text("·").foregroundStyle(.secondary)
                        Button("Codex") { usePlan("codex") }.buttonStyle(.link)
                        if checkingPlan { ProgressView().controlSize(.mini) }
                    }
                    .font(.caption)
                }
            }
            card(3, L("Check and try it"), L("A real round trip to the planner, then a first task."), state: checksDone ? .done : .todo) {
                HStack(spacing: 8) {
                    Button(action: runChecks) {
                        HStack(spacing: 6) {
                            if checking { ProgressView().controlSize(.small) }
                            Text(checking ? L("Checking…") : checks.isEmpty ? L("Run checks") : L("Run again"))
                        }
                    }
                    .disabled(checking)
                    Button(L("Try: open Calculator")) { tryTask("Open Calculator") }
                        .buttonStyle(.borderedProminent).tint(Theme.teal)
                        .disabled(!(permsDone && keySaved))
                }
                if !checks.isEmpty {
                    VStack(spacing: 0) {
                        ForEach(Array(checks.enumerated()), id: \.offset) { i, c in
                            let (name, detail) = Self.split(c.text)
                            HStack {
                                Image(systemName: c.ok == true ? "checkmark.circle.fill" : c.ok == false ? "exclamationmark.circle.fill" : "minus.circle")
                                    .foregroundStyle(c.ok == true ? Theme.teal : c.ok == false ? Theme.amber : .secondary)
                                Text(name).foregroundStyle(c.ok == nil ? .secondary : .primary)
                                Spacer()
                                Text(detail).font(.caption.monospacedDigit()).foregroundStyle(.secondary)
                            }
                            .font(.callout).padding(.vertical, 6).padding(.horizontal, 10)
                            if i < checks.count - 1 { Divider().opacity(0.4) }
                        }
                    }
                    .background(RoundedRectangle(cornerRadius: 8).fill(Color.black.opacity(0.18)))
                }
            }
            footer
        }
        .padding(24)
        .frame(width: 600)
        .preferredColorScheme(.dark)
        .onReceive(tick) { _ in
            ax = AXIsProcessTrusted()
            screen = CGPreflightScreenCaptureAccess()
            mic = AVCaptureDevice.authorizationStatus(for: .audio)
            speech = SFSpeechRecognizer.authorizationStatus()
        }
    }

    private var header: some View {
        HStack(spacing: 14) {
            Image(nsImage: NSApp.applicationIconImage).resizable().frame(width: 52, height: 52)
            VStack(alignment: .leading, spacing: 3) {
                Text(L("Welcome to Oxidive")).font(.title2.weight(.semibold))
                Text(L("Tell your Mac what to do, and watch it happen. Setup takes about a minute."))
                    .font(.callout).foregroundStyle(.secondary)
            }
            Spacer()
            VStack(alignment: .trailing, spacing: 5) {
                Text("\(doneCount) of 3").font(.caption.monospacedDigit()).foregroundStyle(.secondary)
                HStack(spacing: 3) {
                    ForEach(0..<3) { i in
                        Capsule().fill(i < doneCount ? Theme.teal : Color.white.opacity(0.14)).frame(width: 16, height: 4)
                    }
                }
            }
        }
        .padding(.bottom, 4)
    }

    private var footer: some View {
        HStack(spacing: 6) {
            key("⌥"); key("Space"); Text(L("opens the bar")).foregroundStyle(.secondary)
            Text("·").foregroundStyle(.tertiary)
            Text(L("hold")).foregroundStyle(.secondary); key("Right ⌥"); Text(L("to speak")).foregroundStyle(.secondary)
            Spacer()
            if permsDone && keySaved {
                Button(L("Start using Oxidive"), action: finish)
                    .buttonStyle(.borderedProminent).tint(Theme.teal).keyboardShortcut(.defaultAction)
            } else {
                Button(L("Finish later"), action: finish)
            }
        }
        .font(.caption)
        .padding(.top, 2)
    }

    private func key(_ k: String) -> some View {
        Text(k).font(.caption.weight(.medium))
            .padding(.horizontal, 5).padding(.vertical, 1)
            .background(RoundedRectangle(cornerRadius: 4).fill(Color.white.opacity(0.10)))
            .overlay(RoundedRectangle(cornerRadius: 4).stroke(Color.white.opacity(0.15)))
    }

    private enum StepState { case done, needed, todo }

    private func card<C: View>(_ n: Int, _ title: String, _ subtitle: String, state: StepState, @ViewBuilder content: () -> C) -> some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack(alignment: .top, spacing: 10) {
                ZStack {
                    Circle().fill(state == .done ? Theme.teal : Color.white.opacity(0.10)).frame(width: 24, height: 24)
                    if state == .done {
                        Image(systemName: "checkmark").font(.caption.weight(.bold)).foregroundStyle(.black)
                    } else {
                        Text("\(n)").font(.caption.weight(.semibold))
                    }
                }
                VStack(alignment: .leading, spacing: 2) {
                    Text(title).font(.headline)
                    Text(subtitle).font(.caption).foregroundStyle(.secondary)
                }
                Spacer()
                Text(state == .done ? L("Done") : state == .needed ? L("Needed") : L("To do"))
                    .font(.caption2.weight(.semibold))
                    .padding(.horizontal, 7).padding(.vertical, 2)
                    .foregroundStyle(state == .done ? Theme.teal : state == .needed ? Theme.amber : .secondary)
                    .background(Capsule().fill((state == .done ? Theme.teal : state == .needed ? Theme.amber : .white).opacity(0.12)))
            }
            VStack(alignment: .leading, spacing: 10, content: content).padding(.leading, 34)
        }
        .padding(14)
        .background(RoundedRectangle(cornerRadius: 12).fill(Color.white.opacity(0.045)))
        .overlay(RoundedRectangle(cornerRadius: 12).stroke(state == .done ? Theme.teal.opacity(0.35) : Color.white.opacity(0.08)))
    }

    private func row(_ icon: String, _ name: String, _ detail: String, ok: Bool, optional: Bool = false, allow: @escaping () -> Void) -> some View {
        HStack(spacing: 10) {
            Image(systemName: icon).frame(width: 20).foregroundStyle(.secondary)
            VStack(alignment: .leading, spacing: 1) {
                Text(name).font(.callout)
                Text(detail).font(.caption).foregroundStyle(.secondary)
            }
            Spacer()
            if ok {
                Label(L("Allowed"), systemImage: "checkmark.circle.fill").font(.caption).foregroundStyle(Theme.teal)
            } else {
                Button(optional ? L("Allow (optional)") : L("Allow"), action: allow).controlSize(.small)
            }
        }
    }

    /// "planner gemini-3.8-live answers (450 ms)" -> ("Planner gemini-3.8-live answers", "450 ms")
    static func split(_ t: String) -> (String, String) {
        guard t.hasSuffix(")"), let i = t.lastIndex(of: "(") else { return (t, "") }
        return (String(t[..<i]).trimmingCharacters(in: .whitespaces), String(t[t.index(after: i)..<t.index(before: t.endIndex)]))
    }

    private func open(_ pane: String) {
        NSWorkspace.shared.open(URL(string: "x-apple.systempreferences:com.apple.preference.security?\(pane)")!)
    }

    /// Ask Google whether the key works before keeping it.
    /// Plan with Claude Code or Codex, if it is installed and signed in.
    private func usePlan(_ id: String) {
        checkingPlan = true
        CLIStatus.check(Provider.by(id).url) { ok, text in
            checkingPlan = false
            keyNote = text
            if ok {
                UserDefaults.standard.set(id, forKey: "provider")
                keySaved = true
                replacing = false
            }
        }
    }

    private func checkKey() {
        let k = key.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !k.isEmpty else { return }
        keyNote = ""
        keyBad = false
        checkingKey = true
        var req = URLRequest(url: URL(string: "https://generativelanguage.googleapis.com/v1beta/models?pageSize=1")!, timeoutInterval: 15)
        req.setValue(k, forHTTPHeaderField: "x-goog-api-key")
        URLSession.shared.dataTask(with: req) { _, resp, err in
            let code = (resp as? HTTPURLResponse)?.statusCode ?? 0
            DispatchQueue.main.async {
                checkingKey = false
                keyBad = code != 200
                if code == 200 {
                    replacing = false
                    keySaved = Keychain.save(k, account: "gemini")
                    keyNote = keySaved ? L("The key works. It is saved in your Keychain.") : "The key works, but the Keychain refused it."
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
                if l.contains("GEMINI_API_KEY") && Provider.current.cli {
                    return (true, Provider.current.title)
                }
                if l.contains("GEMINI_API_KEY") {
                    return l.hasPrefix("ok") ? (true, "Gemini key") : (false, L("No Gemini key yet: add one in step 2"))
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
