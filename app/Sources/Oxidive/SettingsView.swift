import AppKit
import ApplicationServices
import SwiftUI

struct SettingsView: View {
    @ObservedObject var store: Store
    var recheck: () -> Void
    var testVoice: () -> Void = {}
    @AppStorage("strict") private var strict = false
    @AppStorage("confirmAll") private var confirmAll = false
    @AppStorage("voice") private var voice = true
    @AppStorage("speak") private var speak = true
    @AppStorage("background") private var background = true
    @AppStorage("voiceEngine") private var voiceEngine = "live"
    @AppStorage("voiceLanguage") private var voiceLanguage = "vi-VN"
    @AppStorage("micUID") private var micUID = ""
    @State private var mics = Microphones.all()
    @AppStorage("replyVoice") private var replyVoice = "gemini"
    @AppStorage("geminiVoice") private var geminiVoice = "Aoede"
    @AppStorage("sttCmd") private var sttCmd = ""
    @AppStorage("appNotes") private var appNotes = ""
    @AppStorage("privateApp") private var privateApp = ""
    @AppStorage("holdCountdown") private var holdCountdown = -1
    @AppStorage("verifyDone") private var verifyDone = false
    @AppStorage("gameMode") private var gameMode = false
    @AppStorage("maxActions") private var maxActions = 0
    @AppStorage("routeHard") private var routeHard = true
    @AppStorage("autoUpdate") private var autoUpdate = true
    @AppStorage("updateChannel") private var updateChannel = "stable"
    @AppStorage("barShortcut") private var barShortcut = "both"
    @AppStorage("uiLanguage") private var uiLanguage = "system"
    @AppStorage("hardModel") private var hardModel = "gemini-3.8-flash"
    @AppStorage("pointerCmd") private var pointerCmd = ""
    @AppStorage("speed") private var speed = "balanced"
    @AppStorage("excludedApps") private var excluded = Prefs.defaultExcluded
    @AppStorage("instructions") private var instructions = ""
    @AppStorage("overlay") private var overlay = true
    @AppStorage("model") private var model = "gemini-3.8-live"
    @State private var key = ""
    @State private var keySaved = Keychain.read(UserDefaults.standard.string(forKey: "provider") ?? "gemini") != nil
    @AppStorage("provider") private var provider = "gemini"
    @AppStorage("customURL") private var customURL = ""
    @State private var providerModel = Provider.model

    var body: some View {
        Form {
            if !(AXIsProcessTrusted() && CGPreflightScreenCaptureAccess() && keySaved) {
                Section(L("Get started (about a minute)")) {
                    step(1, "Allow Accessibility and Screen Recording below, then quit and reopen Oxidive if macOS asks.", done: AXIsProcessTrusted() && CGPreflightScreenCaptureAccess())
                    HStack {
                        step(2, "Get a free Gemini API key and paste it under Planner.", done: keySaved)
                        Spacer()
                        Button(L("Get a key")) { NSWorkspace.shared.open(URL(string: "https://aistudio.google.com/apikey")!) }
                    }
                    step(3, "Press Option+Space and type a task, such as: open Bluetooth settings. Or hold Right Option and say it.", done: false)
                }
            }
            Section(L("Interface language")) {
                Picker(L("Interface language"), selection: $uiLanguage) {
                    Text(L("System")).tag("system")
                    Text("English").tag("en")
                    Text("Tiếng Việt").tag("vi")
                }
            }
            Section(L("Shortcuts")) {
                Picker(L("Open the bar with"), selection: $barShortcut) {
                    Text(L("Option+Space or double-tap Option")).tag("both")
                    Text(L("Option+Space")).tag("option_space")
                    Text(L("Double-tap Left Option")).tag("double_option")
                }
                Text(L("Hold Right Option to speak a task. Esc hides the bar; during a task the same shortcut shrinks it to a corner pill. Up and Down recall earlier tasks. Text you have selected goes with the task."))
                    .font(.caption).foregroundStyle(.secondary)
            }
            Section(L("Updates")) {
                Toggle(L("Install new versions automatically (between tasks)"), isOn: $autoUpdate)
                Picker(L("Channel"), selection: $updateChannel) {
                    Text(L("Stable")).tag("stable")
                    Text(L("Beta (earlier, less tested)")).tag("beta")
                }
                Text("Oxidive \(Updater.current). New versions come from github.com/\(Updater.repo) and are checked to be signed by the same developer and notarized before they are installed.")
                    .font(.caption).foregroundStyle(.secondary)
            }
            Section(L("Permissions")) {
                permission("Accessibility", ok: AXIsProcessTrusted(), core: store.accessibility, pane: "Privacy_Accessibility") {
                    let opts = [kAXTrustedCheckOptionPrompt.takeUnretainedValue() as String: true] as CFDictionary
                    _ = AXIsProcessTrustedWithOptions(opts)
                }
                permission("Screen Recording", ok: CGPreflightScreenCaptureAccess(), core: store.screenRecording, pane: "Privacy_ScreenCapture") {
                    _ = CGRequestScreenCaptureAccess()
                }
                Button(L("Check again"), action: recheck)
            }
            Section(L("Planner")) {
                Toggle(L("Plan multi-step tasks with a stronger model (Gemini Live stays for simple ones)"), isOn: $routeHard)
                if routeHard {
                    Picker(L("Stronger model"), selection: $hardModel) {
                        Text("Gemini 3.8 Flash").tag("gemini-3.8-flash")
                        Text(L("Claude Code (your Claude plan)")).tag("cli:claude")
                        Text(L("Codex (your ChatGPT plan)")).tag("cli:codex")
                        if !["gemini-3.8-flash", "cli:claude", "cli:codex"].contains(hardModel) {
                            Text(hardModel).tag(hardModel)
                        }
                    }
                    if hardModel.hasPrefix("cli:") {
                        CLIStatusRow(url: hardModel)
                    }
                }
                Picker(L("Provider"), selection: $provider) {
                    ForEach(Provider.all) { Text($0.title).tag($0.id) }
                }
                .onChange(of: provider) { _, p in
                    keySaved = Keychain.read(p) != nil
                    providerModel = Provider.model
                }
                if provider == "custom" {
                    TextField(L("Server address (OpenAI-compatible, ends in /v1)"), text: $customURL)
                }
                if !Provider.by(provider).local {
                    HStack {
                        SecureField(keySaved ? "Key saved in the Keychain" : "API key for \(Provider.by(provider).title)", text: $key)
                        Button(L("Save")) {
                            keySaved = Keychain.save(key.trimmingCharacters(in: .whitespacesAndNewlines), account: provider)
                            key = ""
                        }
                        .disabled(key.trimmingCharacters(in: .whitespaces).isEmpty)
                        if keySaved {
                            Button(L("Remove")) { Keychain.delete(provider); keySaved = false }
                        }
                    }
                }
                TextField(L("Model"), text: $providerModel)
                    .onSubmit { UserDefaults.standard.set(providerModel, forKey: "model.\(provider)") }
                    .onChange(of: providerModel) { _, m in UserDefaults.standard.set(m, forKey: "model.\(provider)") }
                if Provider.by(provider).cli {
                    CLIStatusRow(url: Provider.by(provider).url)
                } else if provider != "gemini" {
                    Text(Provider.by(provider).local ? "Runs on this Mac: the screen never leaves it, but each step is slower." : "Each step is one request; Gemini Live is faster.")
                        .font(.caption).foregroundStyle(.secondary)
                }
                PointerSetupRow()
            }
            Section(L("Safety")) {
                Toggle(L("Strict mode: hold every click Accessibility cannot confirm"), isOn: $strict)
                Toggle(L("Ask before every click and keystroke"), isOn: $confirmAll)
                Toggle(L("Double-check “done” against the screen with Gemini Decision 2 (about +0.7 s, Gemini key)"), isOn: $verifyDone)
                Toggle(L("Game mode: react to real-time games on the Mac itself (holds keys, presses as things arrive)"), isOn: $gameMode)
                Picker(L("When Oxidive asks before send, delete or pay"), selection: $holdCountdown) {
                    Text(L("Wait for me")).tag(0)
                    Text(L("Go ahead after 3 s unless I cancel")).tag(3)
                    Text(L("Go ahead after 5 s unless I cancel")).tag(5)
                    Text(L("Go ahead after 10 s unless I cancel")).tag(10)
                    Text(L("Never ask (bypass)")).tag(-1)
                }
                if holdCountdown == -1 {
                    Text(L("Oxidive will send, delete, pay, allow and click unchecked spots without asking. Password fields are still never touched. Stop with Esc twice."))
                        .font(.caption).foregroundStyle(.orange)
                }
                TextField(L("Excluded apps (comma separated)"), text: $excluded)
                TextField(L("Private mode: share only this app (empty shares the whole screen)"), text: $privateApp)
                if !privateApp.trimmingCharacters(in: .whitespaces).isEmpty {
                    Text("Only \(privateApp)'s windows are sent; everything else is painted over, and Oxidive will not act outside it.")
                        .font(.caption).foregroundStyle(.secondary)
                }
            }
            Section(L("Behaviour")) {
                Toggle(L("Work in the background: act through Accessibility, your pointer stays free"), isOn: $background)
                Picker(L("Stop a task after"), selection: $maxActions) {
                    Text(L("40 actions")).tag(40)
                    Text(L("80 actions")).tag(80)
                    Text(L("150 actions")).tag(150)
                    Text(L("No limit (Stop or Esc twice still work)")).tag(0)
                }
                Picker(L("Action speed"), selection: $speed) {
                    Text(L("Fast")).tag("fast")
                    Text(L("Balanced")).tag("balanced")
                    Text(L("Deliberate")).tag("deliberate")
                }
                Toggle(L("Show the watch overlay"), isOn: $overlay)
                Toggle(L("Hold Right Option to talk"), isOn: $voice)
                Picker(L("Speech to text"), selection: $voiceEngine) {
                    Text(L("Straight to Gemini Live (fastest)")).tag("live")
                    Text(L("Mac built-in")).tag("mac")
                    Text(L("Gemini")).tag("gemini")
                    Text(L("Whisper on this Mac")).tag("whisper")
                }
                Picker(L("Microphone"), selection: $micUID) {
                    Text(L("System default")).tag("")
                    ForEach(mics) { Text($0.name).tag($0.uid) }
                    if !micUID.isEmpty && !mics.contains(where: { $0.uid == micUID }) {
                        Text(L("Chosen microphone (not connected)")).tag(micUID)
                    }
                }
                .onAppear { mics = Microphones.all() }
                Picker(L("Language you speak"), selection: $voiceLanguage) {
                    Text("Tiếng Việt").tag("vi-VN")
                    Text("English").tag("en-US")
                }
                if voiceEngine == "mac" {
                    Text(MacListener.onDevice(voiceLanguage) ? "Recognized on this Mac." : "This language goes through Apple's servers. Pick Whisper to keep it on this Mac.")
                        .font(.caption).foregroundStyle(.secondary)
                }
                HStack {
                    Button(L("Test voice (speak for 5 s)"), action: testVoice)
                    Text(store.voiceTest).font(.caption).foregroundStyle(.secondary).lineLimit(2)
                }
                Picker(L("Read replies aloud"), selection: $replyVoice) {
                    Text(L("Gemini voice (natural)")).tag("gemini")
                    Text(L("Mac voice (offline)")).tag("mac")
                    Text(L("Off")).tag("off")
                }
                if replyVoice == "gemini" {
                    Picker(L("Gemini voice"), selection: $geminiVoice) {
                        ForEach(GeminiVoice.voices, id: \.self) { Text($0).tag($0) }
                    }
                }
                if voiceEngine == "whisper" {
                    TextField(L("On-device speech-to-text command"), text: $sttCmd)
                        .help(L("e.g. /path/.venv/bin/python /path/scripts/stt.py"))
                }
                TextField(L("Standing instructions"), text: $instructions, axis: .vertical).lineLimit(2...4)
                TextField(L("Notes for one app, one per line (Mail: sign emails with Best, Alex)"), text: $appNotes, axis: .vertical).lineLimit(2...6)
            }
            Section(L("Recordings")) {
                Button(L("Open the runs folder")) {
                    let url = FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent("Library/Application Support/Oxidive/runs")
                    try? FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
                    NSWorkspace.shared.open(url)
                }
            }
        }
        .formStyle(.grouped)
        .frame(width: 520, height: 600)
    }

    /// `ok` is what macOS says for the app; `core` is what the core process
    /// sees, which should follow the app.
    private func step(_ n: Int, _ text: String, done: Bool) -> some View {
        HStack(alignment: .top, spacing: 8) {
            Image(systemName: done ? "checkmark.circle.fill" : "\(n).circle")
                .foregroundStyle(done ? .green : .secondary)
            Text(text).font(.callout)
        }
    }

    private func permission(_ name: String, ok: Bool, core: Bool, pane: String, request: @escaping () -> Void) -> some View {
        HStack {
            Image(systemName: ok ? "checkmark.circle.fill" : "xmark.circle").foregroundStyle(ok ? Theme.teal : Theme.amber)
            Text(name)
            Text(ok ? (core ? "Granted" : "Granted, core not yet") : "Needed").foregroundStyle(.secondary)
            Spacer()
            if !ok {
                Button(L("Ask")) { request() }
                Button(L("Open Settings")) {
                    NSWorkspace.shared.open(URL(string: "x-apple.systempreferences:com.apple.preference.security?\(pane)")!)
                }
            }
        }
    }
}

/// Installed and signed in? Checked when shown and on request.
struct CLIStatusRow: View {
    let url: String
    @State private var ok: Bool?
    @State private var text = ""

    var body: some View {
        HStack(alignment: .firstTextBaseline) {
            Image(systemName: ok == nil ? "circle.dotted" : ok == true ? "checkmark.circle.fill" : "exclamationmark.triangle.fill")
                .foregroundStyle(ok == nil ? Color.secondary : ok == true ? Color.green : Color.orange)
            Text(ok == nil ? L("Checking…") : text).font(.caption).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
            Spacer()
            Button(L("Check again")) { run() }.controlSize(.small)
        }
        .onAppear(perform: run)
        .onChange(of: url) { _, _ in run() }
    }

    private func run() {
        ok = nil
        CLIStatus.check(url) { good, t in ok = good; text = t }
    }
}

