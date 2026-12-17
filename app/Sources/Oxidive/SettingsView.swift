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
                Section("Get started (about a minute)") {
                    step(1, "Allow Accessibility and Screen Recording below, then quit and reopen Oxidive if macOS asks.", done: AXIsProcessTrusted() && CGPreflightScreenCaptureAccess())
                    HStack {
                        step(2, "Get a free Gemini API key and paste it under Planner.", done: keySaved)
                        Spacer()
                        Button("Get a key") { NSWorkspace.shared.open(URL(string: "https://aistudio.google.com/apikey")!) }
                    }
                    step(3, "Press Option+Space and type a task, such as: open Bluetooth settings. Or hold Right Option and say it.", done: false)
                }
            }
            Section("Shortcuts") {
                Picker("Open the bar with", selection: $barShortcut) {
                    Text("Option+Space or double-tap Option").tag("both")
                    Text("Option+Space").tag("option_space")
                    Text("Double-tap Left Option").tag("double_option")
                }
                Text("Hold Right Option to speak a task. Esc hides the bar; during a task the same shortcut shrinks it to a corner pill. Up and Down recall earlier tasks. Text you have selected goes with the task.")
                    .font(.caption).foregroundStyle(.secondary)
            }
            Section("Updates") {
                Toggle("Install new versions automatically (between tasks)", isOn: $autoUpdate)
                Picker("Channel", selection: $updateChannel) {
                    Text("Stable").tag("stable")
                    Text("Beta (earlier, less tested)").tag("beta")
                }
                Text("Oxidive \(Updater.current). New versions come from github.com/\(Updater.repo) and are checked to be signed by the same developer and notarized before they are installed.")
                    .font(.caption).foregroundStyle(.secondary)
            }
            Section("Permissions") {
                permission("Accessibility", ok: AXIsProcessTrusted(), core: store.accessibility, pane: "Privacy_Accessibility") {
                    let opts = [kAXTrustedCheckOptionPrompt.takeUnretainedValue() as String: true] as CFDictionary
                    _ = AXIsProcessTrustedWithOptions(opts)
                }
                permission("Screen Recording", ok: CGPreflightScreenCaptureAccess(), core: store.screenRecording, pane: "Privacy_ScreenCapture") {
                    _ = CGRequestScreenCaptureAccess()
                }
                Button("Check again", action: recheck)
            }
            Section("Planner") {
                Toggle("Plan multi-step tasks with a stronger model (Gemini Live stays for simple ones)", isOn: $routeHard)
                if routeHard {
                    TextField("Stronger model", text: $hardModel)
                }
                Picker("Provider", selection: $provider) {
                    ForEach(Provider.all) { Text($0.title).tag($0.id) }
                }
                .onChange(of: provider) { _, p in
                    keySaved = Keychain.read(p) != nil
                    providerModel = Provider.model
                }
                if provider == "custom" {
                    TextField("Server address (OpenAI-compatible, ends in /v1)", text: $customURL)
                }
                if !Provider.by(provider).local {
                    HStack {
                        SecureField(keySaved ? "Key saved in the Keychain" : "API key for \(Provider.by(provider).title)", text: $key)
                        Button("Save") {
                            keySaved = Keychain.save(key.trimmingCharacters(in: .whitespacesAndNewlines), account: provider)
                            key = ""
                        }
                        .disabled(key.trimmingCharacters(in: .whitespaces).isEmpty)
                        if keySaved {
                            Button("Remove") { Keychain.delete(provider); keySaved = false }
                        }
                    }
                }
                TextField("Model", text: $providerModel)
                    .onSubmit { UserDefaults.standard.set(providerModel, forKey: "model.\(provider)") }
                    .onChange(of: providerModel) { _, m in UserDefaults.standard.set(m, forKey: "model.\(provider)") }
                if provider != "gemini" {
                    Text(Provider.by(provider).local ? "Runs on this Mac: the screen never leaves it, but each step is slower." : "Each step is one request; Gemini Live is faster.")
                        .font(.caption).foregroundStyle(.secondary)
                }
                PointerSetupRow()
            }
            Section("Safety") {
                Toggle("Strict mode: hold every click Accessibility cannot confirm", isOn: $strict)
                Toggle("Ask before every click and keystroke", isOn: $confirmAll)
                Toggle("Double-check “done” against the screen with Gemini Decision 2 (about +0.7 s, Gemini key)", isOn: $verifyDone)
                Toggle("Game mode: react to real-time games on the Mac itself (holds keys, presses as things arrive)", isOn: $gameMode)
                Picker("When Oxidive asks before send, delete or pay", selection: $holdCountdown) {
                    Text("Wait for me").tag(0)
                    Text("Go ahead after 3 s unless I cancel").tag(3)
                    Text("Go ahead after 5 s unless I cancel").tag(5)
                    Text("Go ahead after 10 s unless I cancel").tag(10)
                    Text("Never ask (bypass)").tag(-1)
                }
                if holdCountdown == -1 {
                    Text("Oxidive will send, delete, pay, allow and click unchecked spots without asking. Password fields are still never touched. Stop with Esc twice.")
                        .font(.caption).foregroundStyle(.orange)
                }
                TextField("Excluded apps (comma separated)", text: $excluded)
                TextField("Private mode: share only this app (empty shares the whole screen)", text: $privateApp)
                if !privateApp.trimmingCharacters(in: .whitespaces).isEmpty {
                    Text("Only \(privateApp)'s windows are sent; everything else is painted over, and Oxidive will not act outside it.")
                        .font(.caption).foregroundStyle(.secondary)
                }
            }
            Section("Behaviour") {
                Toggle("Work in the background: act through Accessibility, your pointer stays free", isOn: $background)
                Picker("Stop a task after", selection: $maxActions) {
                    Text("40 actions").tag(40)
                    Text("80 actions").tag(80)
                    Text("150 actions").tag(150)
                    Text("No limit (Stop or Esc twice still work)").tag(0)
                }
                Picker("Action speed", selection: $speed) {
                    Text("Fast").tag("fast")
                    Text("Balanced").tag("balanced")
                    Text("Deliberate").tag("deliberate")
                }
                Toggle("Show the watch overlay", isOn: $overlay)
                Toggle("Hold Right Option to talk", isOn: $voice)
                Picker("Speech to text", selection: $voiceEngine) {
                    Text("Straight to Gemini Live (fastest)").tag("live")
                    Text("Mac built-in").tag("mac")
                    Text("Gemini").tag("gemini")
                    Text("Whisper on this Mac").tag("whisper")
                }
                Picker("Microphone", selection: $micUID) {
                    Text("System default").tag("")
                    ForEach(mics) { Text($0.name).tag($0.uid) }
                    if !micUID.isEmpty && !mics.contains(where: { $0.uid == micUID }) {
                        Text("Chosen microphone (not connected)").tag(micUID)
                    }
                }
                .onAppear { mics = Microphones.all() }
                Picker("Language you speak", selection: $voiceLanguage) {
                    Text("Tiếng Việt").tag("vi-VN")
                    Text("English").tag("en-US")
                }
                if voiceEngine == "mac" {
                    Text(MacListener.onDevice(voiceLanguage) ? "Recognized on this Mac." : "This language goes through Apple's servers. Pick Whisper to keep it on this Mac.")
                        .font(.caption).foregroundStyle(.secondary)
                }
                HStack {
                    Button("Test voice (speak for 5 s)", action: testVoice)
                    Text(store.voiceTest).font(.caption).foregroundStyle(.secondary).lineLimit(2)
                }
                Picker("Read replies aloud", selection: $replyVoice) {
                    Text("Gemini voice (natural)").tag("gemini")
                    Text("Mac voice (offline)").tag("mac")
                    Text("Off").tag("off")
                }
                if replyVoice == "gemini" {
                    Picker("Gemini voice", selection: $geminiVoice) {
                        ForEach(GeminiVoice.voices, id: \.self) { Text($0).tag($0) }
                    }
                }
                if voiceEngine == "whisper" {
                    TextField("On-device speech-to-text command", text: $sttCmd)
                        .help("e.g. /path/.venv/bin/python /path/scripts/stt.py")
                }
                TextField("Standing instructions", text: $instructions, axis: .vertical).lineLimit(2...4)
                TextField("Notes for one app, one per line (Mail: sign emails with Best, Alex)", text: $appNotes, axis: .vertical).lineLimit(2...6)
            }
            Section("Recordings") {
                Button("Open the runs folder") {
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
                Button("Ask") { request() }
                Button("Open Settings") {
                    NSWorkspace.shared.open(URL(string: "x-apple.systempreferences:com.apple.preference.security?\(pane)")!)
                }
            }
        }
    }
}
