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
    @AppStorage("checkRisky") private var checkRisky = true
    @AppStorage("actWhileSpeaking") private var actWhileSpeaking = true
    @AppStorage("gameChoice") private var gameChoice = "auto"
    @AppStorage("webLink") private var webLink = false
    @AppStorage("bgWeb") private var bgWeb = false
    @AppStorage("maxActions") private var maxActions = 0
    @AppStorage("routeHard") private var routeHard = true
    @AppStorage("autoUpdate") private var autoUpdate = true
    @AppStorage("updateChannel") private var updateChannel = "stable"
    @AppStorage("barShortcut") private var barShortcut = "both"
    @AppStorage("voiceTapKey") private var voiceTapKey = true
    @AppStorage("voiceOffKey") private var voiceOffKey = true
    @ObservedObject private var keys = KeyStatus.shared
    @AppStorage("uiLanguage") private var uiLanguage = "system"
    @AppStorage("hardModel") private var hardModel = "gemini-3.8-flash"
    @AppStorage("pointerCmd") private var pointerCmd = ""
    @AppStorage("speed") private var speed = "balanced"
    @AppStorage("excludedApps") private var excluded = Prefs.defaultExcluded
    @AppStorage("instructions") private var instructions = ""
    @AppStorage("recentTasks") private var recentTasks = true
    @AppStorage("macSound") private var macSound = false
    @ObservedObject private var sound = MacSound.shared
    @AppStorage("overlay") private var overlay = true
    @AppStorage("autoShrink") private var autoShrink = true
    @AppStorage(NotchPlace.key) private var barAtNotch = false
    @State private var notchOffered = NotchPlace.offered
    @AppStorage("model") private var model = "gemini-3.8-live"
    @State private var key = ""
    @State private var keySaved = Keychain.read(UserDefaults.standard.string(forKey: "provider") ?? "gemini") != nil
    @AppStorage("provider") private var provider = "gemini"
    @AppStorage("customURL") private var customURL = ""
    @State private var providerModel = Provider.model

    @State private var tab = "general"

    private static let tabs: [(id: String, title: String, icon: String)] = [
        ("general", "General", "gearshape"),
        ("planner", "Planner", "brain"),
        ("voice", "Voice", "waveform"),
        ("actions", "Actions & Safety", "hand.raised"),
        ("automation", "Automation", "clock.arrow.circlepath"),
        ("iphone", "iPhone", "iphone"),
    ]

    var body: some View {
        VStack(spacing: 0) {
            // Toolbar-style tabs, as in macOS's own Settings windows.
            HStack(spacing: 4) {
                ForEach(SettingsView.tabs, id: \.id) { t in
                    Button { tab = t.id } label: {
                        VStack(spacing: 3) {
                            Image(systemName: t.icon).font(.system(size: 17)).frame(height: 20)
                            Text(L(t.title)).font(.system(size: 11)).lineLimit(1)
                        }
                        .frame(minWidth: 74).padding(.vertical, 6).padding(.horizontal, 4)
                        .background(RoundedRectangle(cornerRadius: 7).fill(tab == t.id ? Color.primary.opacity(0.1) : .clear))
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .focusable(false)
                    .focusEffectDisabled()
                    .foregroundStyle(tab == t.id ? Color.accentColor : Color.secondary)
                    .accessibilityLabel(L(t.title))
                }
            }
            .padding(.vertical, 8)
            .frame(maxWidth: .infinity)
            Divider()
            Form {
                switch tab {
                case "iphone": PhoneSettings()
                case "planner":
                Section(L("Planner")) {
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
                    ModelField(
                        title: L("Model"),
                        listURL: provider == "custom" ? customURL : Provider.by(provider).url,
                        keyAccount: provider,
                        filter: provider == "gemini" ? .geminiLive : .all,
                        model: $providerModel
                    )
                    .onChange(of: providerModel) { _, m in UserDefaults.standard.set(m, forKey: "model.\(provider)") }
                    if provider != "gemini" && !Provider.by(provider).cli {
                        Picker(L("Reasoning effort"), selection: Binding(
                            get: { UserDefaults.standard.string(forKey: "reasoningEffort") ?? "" },
                            set: { UserDefaults.standard.set($0, forKey: "reasoningEffort"); providerModel = providerModel }
                        )) {
                            Text(L("Default")).tag("")
                            Text(L("None (fastest)")).tag("none")
                            Text(L("Low")).tag("low")
                            Text(L("Medium")).tag("medium")
                            Text(L("High")).tag("high")
                        }
                    }
                    if Provider.by(provider).cli {
                        CLIStatusRow(url: Provider.by(provider).url)
                    } else if provider != "gemini" {
                        Text(Provider.by(provider).local ? "Runs on this Mac: the screen never leaves it, but each step is slower." : "Each step is one request; Gemini Live is faster.")
                            .font(.caption).foregroundStyle(.secondary)
                    }
                }
                Section(L("Multi-step tasks")) {
                    Toggle(L("Plan multi-step tasks with a stronger model (Gemini Live stays for simple ones)"), isOn: $routeHard)
                    if routeHard {
                        Picker(L("Stronger model"), selection: Binding(
                            get: { hardModel.hasPrefix("cli:claude") ? "cli:claude" : hardModel.hasPrefix("cli:codex") ? "cli:codex" : "gemini" },
                            set: { kind in hardModel = kind == "gemini" ? "gemini-3.8-flash" : kind }
                        )) {
                            Text("Gemini").tag("gemini")
                            Text(L("Claude Code (your Claude plan)")).tag("cli:claude")
                            Text(L("Codex (your ChatGPT plan)")).tag("cli:codex")
                        }
                        ModelField(
                            title: L("Model for multi-step tasks"),
                            listURL: hardModel.hasPrefix("cli:claude") ? "cli:claude" : hardModel.hasPrefix("cli:codex") ? "cli:codex" : "",
                            keyAccount: "gemini",
                            filter: hardModel.hasPrefix("cli:") ? .all : .geminiText,
                            model: Binding(
                                get: {
                                    for k in ["cli:claude", "cli:codex"] where hardModel.hasPrefix(k) {
                                        return hardModel.count > k.count + 1 ? String(hardModel.dropFirst(k.count + 1)) : ""
                                    }
                                    return hardModel
                                },
                                set: { m in
                                    for k in ["cli:claude", "cli:codex"] where hardModel.hasPrefix(k) {
                                        hardModel = m.isEmpty ? k : "\(k):\(m)"
                                        return
                                    }
                                    hardModel = m.isEmpty ? "gemini-3.8-flash" : m
                                }
                            )
                        )
                        if hardModel.hasPrefix("cli:") {
                            CLIStatusRow(url: hardModel)
                        }
                    }
                    PointerSetupRow()
                }
                case "voice":
                Section(L("Voice")) {
                    VoiceModePicker(voice: $voice)
                    Picker(L("Language you speak"), selection: $voiceLanguage) {
                        Text("Tiếng Việt").tag("vi-VN")
                        Text("English").tag("en-US")
                    }
                    Picker(L("Microphone"), selection: $micUID) {
                        Text(L("System default")).tag("")
                        ForEach(mics) { Text($0.name).tag($0.uid) }
                        if !micUID.isEmpty && !mics.contains(where: { $0.uid == micUID }) {
                            Text(L("Chosen microphone (not connected)")).tag(micUID)
                        }
                    }
                    .onAppear { mics = Microphones.all() }
                    HStack {
                        Button(L("Test voice (speak for 5 s)"), action: testVoice)
                        Text(store.voiceTest).font(.caption).foregroundStyle(.secondary).lineLimit(2)
                    }
                    Toggle(L("Start while I'm still talking (a finished part such as “open Calculator, then…”; needs speech recognition on this Mac)"), isOn: $actWhileSpeaking)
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
                }
                Section(L("This Mac's own sound")) {
                    Toggle(L("Let Oxidive hear what this Mac plays (videos, calls, pages that speak)"), isOn: $macSound)
                    Text(L("So you can ask “what did they just say in this video?”. The last two minutes are kept in memory only and turned into text on this Mac, only when a request needs it. That text then goes to the planner; it is never taken as your command. Excluded apps are left out, and private mode turns this off. macOS shows its recording sign while this is on."))
                        .font(.caption).foregroundStyle(.secondary)
                    if macSound {
                        if !privateApp.trimmingCharacters(in: .whitespaces).isEmpty {
                            Text(L("Off for now: private mode is on.")).font(.caption).foregroundStyle(.orange)
                        } else if let p = sound.problem {
                            Text(p).font(.caption).foregroundStyle(.orange)
                        }
                        if SoundWriter.way(voiceLanguage) == nil {
                            Text(L("Needs a speech model on this Mac for your language: download one below.")).font(.caption).foregroundStyle(.orange)
                        }
                    }
                }
                Section(L("Speech to text")) {
                    SpeechModelPicker(engine: $voiceEngine, language: voiceLanguage)
                    if voiceEngine == "mac" {
                        Text(MacListener.onDevice(voiceLanguage) ? "Recognized on this Mac." : "This language goes through Apple's servers. Pick Whisper to keep it on this Mac.")
                            .font(.caption).foregroundStyle(.secondary)
                    }
                    if voiceEngine == "whisper" || !sttCmd.isEmpty {
                        TextField(L("On-device speech-to-text command"), text: $sttCmd)
                            .help(L("e.g. /path/.venv/bin/python /path/scripts/stt.py"))
                    }
                }
                case "actions":
                Section(L("How it works")) {
                    Picker(L("Action speed"), selection: $speed) {
                        Text(L("Fast")).tag("fast")
                        Text(L("Balanced")).tag("balanced")
                        Text(L("Deliberate")).tag("deliberate")
                    }
                    Picker(L("Stop a task after"), selection: $maxActions) {
                        Text(L("40 actions")).tag(40)
                        Text(L("80 actions")).tag(80)
                        Text(L("150 actions")).tag(150)
                        Text(L("No limit (Stop or Esc twice still work)")).tag(0)
                    }
                    TextField(L("Standing instructions"), text: $instructions, axis: .vertical).lineLimit(2...4)
                    TextField(L("Notes for one app, one per line (Mail: sign emails with Best, Alex)"), text: $appNotes, axis: .vertical).lineLimit(2...6)
                    Toggle(L("Remember the last 5 requests for 30 minutes"), isOn: $recentTasks)
                    Text(L("So you can say “now send it to Lan too”. They go to the planner with your next request. Kept in memory only, never in private mode, and gone when Oxidive quits."))
                        .font(.caption).foregroundStyle(.secondary)
                    Toggle(L("Work in the background: act through Accessibility, your pointer stays free"), isOn: $background)
                    Toggle(L("Show the watch overlay"), isOn: $overlay)
                    Toggle(L("Keep the bar small when it isn't needed"), isOn: $autoShrink)
                        .onReceive(NotificationCenter.default.publisher(for: NSApplication.didChangeScreenParametersNotification)) { _ in notchOffered = NotchPlace.offered }
                    if notchOffered {
                        Toggle(L("Show the bar at the notch"), isOn: $barAtNotch)
                            .onChange(of: barAtNotch) { _, _ in NotificationCenter.default.post(name: NotchPlace.changed, object: nil) }
                        Text(L("It sits around the camera and opens downwards. Where menus or icons are close, it is only as wide as the camera. On a screen without a notch the bar keeps its usual place."))
                            .font(.caption).foregroundStyle(.secondary)
                    }
                    Picker(L("Game mode: react to real-time games on the Mac itself (holds keys, presses as things arrive)"), selection: Binding(get: { gameChoice }, set: { GameChoice(rawValue: $0).map(GameChoice.set) })) {
                        Text(L("Auto: when a task plays a real-time game")).tag("auto")
                        Text(L("On for every request to play")).tag("on")
                        Text(L("Off")).tag("off")
                    }
                }
                Section(L("Safety")) {
                    Picker(L("When Oxidive asks before send, delete or pay"), selection: $holdCountdown) {
                        Text(L("Wait for me")).tag(0)
                        Text(L("Go ahead after 3 s unless I cancel")).tag(3)
                        Text(L("Go ahead after 5 s unless I cancel")).tag(5)
                        Text(L("Go ahead after 10 s unless I cancel")).tag(10)
                        Text(L("Never ask (bypass)")).tag(-1)
                    }
                    if holdCountdown == -1 {
                        Text(L("Oxidive will send, delete, pay, allow and click unchecked spots without asking. Password fields are still never touched. Stop with Esc twice. Hands-free requests always ask: click Go to allow one."))
                            .font(.caption).foregroundStyle(.orange)
                    }
                    Toggle(L("Second look at plain buttons (OK, Continue, Confirm): ask first if the text around them means send, pay or delete (about +0.3 s, Gemini key)"), isOn: $checkRisky)
                    TextField(L("Excluded apps (comma separated)"), text: $excluded)
                    TextField(L("Private mode: share only this app (empty shares the whole screen)"), text: $privateApp)
                    if !privateApp.trimmingCharacters(in: .whitespaces).isEmpty {
                        Text("Only \(privateApp)'s windows are sent; everything else is painted over, and Oxidive will not act outside it.")
                            .font(.caption).foregroundStyle(.secondary)
                    }
                    Toggle(L("Strict mode: hold every click Accessibility cannot confirm"), isOn: $strict)
                    Toggle(L("Ask before every click and keystroke"), isOn: $confirmAll)
                    Toggle(L("Double-check “done” against the screen with Gemini Decision 2 (about +0.7 s, Gemini key)"), isOn: $verifyDone)
                }
                case "automation":
                Section(L("Scheduled tasks")) {
                    ScheduleEditor()
                }
                Section(L("MCP servers")) {
                    MCPServersEditor()
                }
                Section(L("Chrome link (beta)")) {
                    Toggle(L("In Chrome, use the web page's own tools (WebMCP) and click and fill pages by name"), isOn: $webLink)
                    Text(L("Turn it on in Chrome too: open chrome://inspect/#remote-debugging and allow remote debugging. Chrome asks you to allow the connection the first time a task uses it, and again after Chrome restarts."))
                        .font(.caption).foregroundStyle(.secondary)
                    Toggle(L("Run web tasks in a background Chrome window"), isOn: $bgWeb)
                        .disabled(!webLink)
                    Text(L("A task that only needs web pages runs in a Chrome window of its own behind your work, so you keep the mouse and keyboard. Other tasks run as usual, and so does every web task until Chrome has allowed the link."))
                        .font(.caption).foregroundStyle(.secondary)
                }
                Section(L("Recordings")) {
                    Button(L("Open the runs folder")) {
                        let url = FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent("Library/Application Support/Oxidive/runs")
                        try? FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
                        NSWorkspace.shared.open(url)
                    }
                }
                default:
                if !(AXIsProcessTrusted() && CGPreflightScreenCaptureAccess() && keySaved) {
                    Section(L("Get started (about a minute)")) {
                        step(1, "Allow Accessibility and Screen Recording below, then quit and reopen Oxidive if macOS asks.", done: AXIsProcessTrusted() && CGPreflightScreenCaptureAccess())
                        HStack {
                            step(2, "Get a free Gemini API key and paste it under Planner, or pick Claude Code or Codex there.", done: keySaved || Provider.by(provider).cli)
                            Spacer()
                            Button(L("Get a key")) { NSWorkspace.shared.open(URL(string: "https://aistudio.google.com/apikey")!) }
                        }
                        step(3, "Press Option+Space and type a task, such as: open Bluetooth settings. Or hold Right Option and say it.", done: false)
                    }
                }
                Section(L("Shortcuts")) {
                    Picker(L("Open the bar with"), selection: $barShortcut) {
                        Text(L("Option+Space or double-tap Option")).tag("both")
                        Text(L("Option+Space")).tag("option_space")
                        Text(L("Double-tap Left Option")).tag("double_option")
                        Text("Control+Space").tag("control_space")
                    }
                    .onChange(of: barShortcut) { _, _ in NotificationCenter.default.post(name: Notification.Name("barShortcutChanged"), object: nil) }
                    if keys.barTaken {
                        BarKeyTaken(shortcut: barShortcut)
                    }
                    Toggle(L("Double-tap Right Option switches hands free on and off"), isOn: $voiceTapKey)
                    Toggle(L("Option+Shift+Space turns voice off, and on again"), isOn: $voiceOffKey)
                        .onChange(of: voiceOffKey) { _, _ in NotificationCenter.default.post(name: Notification.Name("voiceKeysChanged"), object: nil) }
                    if keys.offTaken {
                        Text(L("Another app or macOS already uses Option+Shift+Space.")).font(.caption).foregroundStyle(.orange)
                    }
                    Text(L("Hold Right Option to speak a task, or press Command+D in the bar and again to send; Esc drops it. Esc twice stops a running task, Return continues a paused one. Esc hides the bar; during a task the same shortcut shrinks it to a corner pill. Up and Down recall earlier tasks. Text you have selected goes with the task."))
                        .font(.caption).foregroundStyle(.secondary)
                }
                Section(L("Interface language")) {
                    Picker(L("Interface language"), selection: $uiLanguage) {
                        Text(L("System")).tag("system")
                        Text("English").tag("en")
                        Text("Tiếng Việt").tag("vi")
                    }
                }
                Section(L("Permissions")) {
                    permission("Accessibility", ok: AXIsProcessTrusted(), core: store.accessibility, pane: "Privacy_Accessibility") {
                        guard Fence.open("permission prompt") else { return }
                        let opts = [kAXTrustedCheckOptionPrompt.takeUnretainedValue() as String: true] as CFDictionary
                        _ = AXIsProcessTrustedWithOptions(opts)
                    }
                    permission("Screen Recording", ok: CGPreflightScreenCaptureAccess(), core: store.screenRecording, pane: "Privacy_ScreenCapture") {
                        if Fence.open("permission prompt") { _ = CGRequestScreenCaptureAccess() }
                    }
                    Button(L("Check again"), action: recheck)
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
                }
            }
            .formStyle(.grouped)
        }
        .frame(width: 560, height: 560)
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

/// A model name with a list to pick from: the models the provider offers
/// (asked from the CLI or the API's /models), or any name typed in.
struct ModelField: View {
    enum Filter { case all, geminiLive, geminiText }
    struct Offered {
        var id: String
        var name: String
        /// The exact model `id` stands for today; empty when not known.
        var exact: String
        var isDefault: Bool
    }
    let title: String
    let listURL: String
    let keyAccount: String
    let filter: Filter
    @Binding var model: String
    @State private var models: [Offered] = []
    @State private var loading = false
    @State private var problem = ""

    /// "Claude Sonnet 5.6 (claude-sonnet-5-6)": what the choice runs today,
    /// for Claude Code and Codex, whose choice can be an alias or empty.
    static func runs(_ model: String, _ models: [Offered]) -> String? {
        let m = model.trimmingCharacters(in: .whitespaces)
        guard let o = models.first(where: { m.isEmpty ? $0.isDefault : $0.id == m || $0.exact == m }), !o.exact.isEmpty else { return nil }
        return o.name == o.exact ? o.exact : "\(o.name) (\(o.exact))"
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            field
            if listURL.hasPrefix("cli:"), let r = Self.runs(model, models) {
                Text(L("Runs now: ") + r).font(.caption).foregroundStyle(.secondary).textSelection(.enabled)
            }
        }
    }

    private var field: some View {
        HStack {
            TextField(title, text: $model, prompt: Text(models.first(where: { $0.isDefault }).map { "\($0.name) (\(L("default")))" } ?? L("Default")))
            Menu {
                if models.isEmpty {
                    Text(loading ? L("Loading models…") : problem.isEmpty ? L("No list from this provider: type a model name") : problem)
                }
                ForEach(models, id: \.id) { m in
                    Button {
                        model = m.id
                    } label: {
                        if m.id == model { Label(m.name, systemImage: "checkmark") } else { Text(m.name) }
                    }
                }
                Divider()
                Button(L("Refresh list")) { load() }
            } label: {
                if loading { ProgressView().controlSize(.small) } else { Image(systemName: "list.bullet") }
            }
            .menuStyle(.borderlessButton)
            .fixedSize()
            .help(L("Choose from the models this provider offers"))
        }
        .onAppear(perform: load)
        .onChange(of: listURL) { _, _ in load() }
    }

    private func load() {
        let url = listURL
        if url.isEmpty && filter == .all { models = []; return }
        loading = true
        problem = ""
        let account = keyAccount
        let f = filter
        DispatchQueue.global().async {
            let p = Process()
            p.executableURL = Bundle.main.executableURL!.deletingLastPathComponent().appendingPathComponent("oxidive-core")
            p.arguments = ["models", "--planner-url", url]
            var env = ProcessInfo.processInfo.environment
            if let k = Keychain.read(url.isEmpty ? "gemini" : account) { env[url.isEmpty ? "GEMINI_API_KEY" : "OXIDIVE_PLANNER_KEY"] = k }
            p.environment = env
            let out = Pipe()
            p.standardOutput = out
            p.standardError = Pipe()
            var list: [Offered] = []
            if (try? p.run()) != nil {
                let data = out.fileHandleForReading.readDataToEndOfFile()
                p.waitUntilExit()
                if let arr = try? JSONSerialization.jsonObject(with: data) as? [[String: Any]] {
                    list = arr.compactMap { d in
                        guard let id = d["id"] as? String else { return nil }
                        return Offered(id: id, name: (d["name"] as? String) ?? id, exact: (d["exact"] as? String) ?? "", isDefault: (d["default"] as? Bool) ?? false)
                    }
                }
            }
            let bad = ["tts", "image", "embedding", "aqa", "imagen", "veo", "learnlm", "gemma", "robotics", "computer-use"]
            switch f {
            case .geminiLive: list = list.filter { $0.id.contains("live") || $0.id.contains("native-audio") }
            case .geminiText: list = list.filter { $0.id.hasPrefix("gemini") && !$0.id.contains("live") && !$0.id.contains("audio") && !bad.contains(where: $0.id.contains) }
            case .all: break
            }
            list.sort { a, b in a.isDefault != b.isDefault ? a.isDefault : (f == .all ? false : a.id > b.id) }
            DispatchQueue.main.async {
                // Another provider was picked while this list loaded.
                guard url == listURL else { return }
                models = list
                loading = false
                if list.isEmpty { problem = L("Could not get the list (key or connection): type a model name") }
            }
        }
    }
}

/// The user's MCP servers, as the usual `mcpServers` JSON. Their tools are
/// offered to the planner next to Oxidive's own.
struct MCPServersEditor: View {
    @AppStorage("mcpServers") private var text = ""
    @State private var draft = ""

    private var status: (ok: Bool, text: String) {
        let t = draft.trimmingCharacters(in: .whitespacesAndNewlines)
        if t.isEmpty { return (true, L("None yet. Local (stdio) servers only; Oxidive asks before any tool that is not marked read-only.")) }
        guard let obj = try? JSONSerialization.jsonObject(with: Data(t.utf8)) as? [String: Any] else { return (false, L("Not valid JSON")) }
        let servers = (obj["mcpServers"] as? [String: Any]) ?? obj
        let names = servers.keys.sorted()
        if names.isEmpty { return (false, L("No servers in it")) }
        let missing = names.filter { ((servers[$0] as? [String: Any])?["command"] as? String ?? "").isEmpty }
        if !missing.isEmpty { return (false, L("Needs a command (only local servers work): ") + missing.joined(separator: ", ")) }
        return (true, L("Servers: ") + names.joined(separator: ", "))
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            TextEditor(text: $draft)
                .font(.system(.caption, design: .monospaced))
                .frame(minHeight: 90)
                .overlay(alignment: .topLeading) {
                    if draft.isEmpty {
                        Text(#"{"mcpServers": {"files": {"command": "npx", "args": ["-y", "@modelcontextprotocol/server-filesystem", "~/Documents"]}}}"#)
                            .font(.system(.caption, design: .monospaced)).foregroundStyle(.tertiary).padding(.top, 1).padding(.leading, 5).allowsHitTesting(false)
                    }
                }
            HStack {
                Image(systemName: status.ok ? "checkmark.circle" : "exclamationmark.triangle.fill").foregroundStyle(status.ok ? Color.secondary : Color.orange)
                Text(status.text).font(.caption).foregroundStyle(.secondary)
                Spacer()
                Button(L("Save")) { text = draft }.disabled(!status.ok || draft == text)
            }
        }
        .onAppear { draft = text }
    }

    /// What the core gets: the parsed JSON, or nothing.
    static var current: Any {
        let t = (UserDefaults.standard.string(forKey: "mcpServers") ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
        return t.isEmpty ? NSNull() : ((try? JSONSerialization.jsonObject(with: Data(t.utf8))) ?? NSNull())
    }
}

/// Download the Vietnamese on-device speech model (about 57 MB).
/// Settings > Voice > Speech to text: Gemini Live in the cloud, Apple's
/// recognizer, or a model on this Mac, each with its size and what it is
/// good at; a model downloads when picked.
struct SpeechModelPicker: View {
    @Binding var engine: String
    let language: String
    @AppStorage("localModel") private var localModel = ""
    @State private var busy = ""
    @State private var problem = ""
    @State private var tick = 0

    private var current: String {
        if engine == "zipformer" { return "zipformer-vi" }
        if engine == "local" { return localModel.isEmpty ? LocalModel.recommended(for: language) : localModel }
        return engine
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            row(id: "live", title: L("Gemini Live (cloud)"), size: "", detail: L("Fastest, no download. Your voice goes with your request to Google."), ready: true) { engine = "live" }
            Divider()
            row(id: "mac", title: L("Mac built-in"), size: "", detail: MacListener.onDevice(language) ? L("Recognized on this Mac.") : L("For this language your voice goes to Apple's servers."), ready: true) { engine = "mac" }
            ForEach(LocalModel.all) { m in
                Divider()
                let ready = m.ready
                row(id: m.id, title: m.name, size: "\(m.sizeMB) MB", detail: m.note, ready: ready, recommended: m.id == LocalModel.recommended(for: language), model: m) {
                    if ready {
                        localModel = m.id
                        engine = "local"
                    } else {
                        busy = m.id
                        problem = ""
                        m.download { p in
                            busy = ""
                            problem = p ?? ""
                            tick += 1
                            if p == nil {
                                localModel = m.id
                                engine = "local"
                            }
                        }
                    }
                }
            }
            if !problem.isEmpty {
                Text(problem).font(.caption).foregroundStyle(.orange).padding(.top, 4)
            }
            Text(L("Models on this Mac keep your voice here and need no key. Nothing downloads until you pick one."))
                .font(.caption).foregroundStyle(.secondary).padding(.top, 6)
        }
        .id(tick)
    }

    private func row(id: String, title: String, size: String, detail: String, ready: Bool, recommended: Bool = false, model: LocalModel? = nil, pick: @escaping () -> Void) -> some View {
        HStack(alignment: .center, spacing: 10) {
            Image(systemName: current == id ? "checkmark.circle.fill" : "waveform")
                .foregroundStyle(current == id ? Color.accentColor : Color.secondary).frame(width: 18)
            VStack(alignment: .leading, spacing: 2) {
                HStack(spacing: 6) {
                    Text(title)
                    if !size.isEmpty { Text(size).font(.caption).foregroundStyle(.secondary) }
                    if recommended { Text(L("Recommended")).font(.caption2).padding(.horizontal, 5).padding(.vertical, 1).background(Capsule().fill(Color.accentColor.opacity(0.2))) }
                }
                Text(detail).font(.caption).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
            }
            Spacer(minLength: 8)
            if busy == id {
                ProgressView().controlSize(.small)
            } else if current == id {
                Text(L("In use")).font(.caption).foregroundStyle(.green)
            } else {
                Button(ready ? L("Use") : L("Download")) { pick() }.disabled(!busy.isEmpty)
            }
            if let model, ready, current != id {
                Button { model.remove(); tick += 1 } label: { Image(systemName: "trash") }
                    .buttonStyle(.borderless).help(L("Remove this model from the Mac"))
            }
        }
        .padding(.vertical, 6)
    }
}

/// Settings > Scheduled tasks: one per line, "08:30 task" or "every 45m task".
struct ScheduleEditor: View {
    @AppStorage("scheduleText") private var text = ""
    @State private var draft = ""

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            TextEditor(text: $draft)
                .font(.system(.caption, design: .monospaced))
                .frame(minHeight: 60)
                .overlay(alignment: .topLeading) {
                    if draft.isEmpty {
                        Text("08:30 Open Calendar and tell me today's first meeting\nevery 2h Check Mail for messages from my bank")
                            .font(.system(.caption, design: .monospaced)).foregroundStyle(.tertiary).padding(.top, 1).padding(.leading, 5).allowsHitTesting(false)
                    }
                }
            let n = Schedule.parse(draft).count
            HStack {
                Text(n == 0 ? L("One per line: a time (08:30) runs it every day, \"every 45m\" or \"every 2h\" runs it that often. A task due while another runs waits for it.") : String(format: L("%d scheduled; they run while Oxidive is open and the Mac is awake."), n))
                    .font(.caption).foregroundStyle(.secondary)
                Spacer()
                Button(L("Save")) { text = draft; Scheduler.saved(draft) }.disabled(draft == text)
            }
        }
        .onAppear { draft = text }
    }
}

/// Settings > Voice > Mode: push to talk, hands free, or off, each with a
/// line on what it does, the chosen one ticked.
struct VoiceModePicker: View {
    @Binding var voice: Bool
    @AppStorage("handsFree") private var handsFree = false

    @ObservedObject private var mic = MicStatus.shared

    private var mode: String { !voice ? "off" : handsFree ? "hands" : "push" }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            Text(L("Mode")).font(.headline).padding(.bottom, 6)
            row("push", L("Push to talk"), L("Hold Right Option to speak, let go to send. Or click the microphone on the bar, and click again to send."))
            Divider().padding(.leading, 28)
            row("hands", L("Hands free"), L("Just speak; a short pause sends it. Best in quiet places: in a noisy room, other voices can be taken for a request."))
            if mode == "hands", mic.lost {
                Text(L("Hands free hears nothing now: the microphone gives no sound. Oxidive keeps trying."))
                    .font(.caption).foregroundStyle(.orange).padding(.leading, 28).padding(.bottom, 7)
            }
            Divider().padding(.leading, 28)
            row("off", L("Off"), L("No voice input. Type in the bar instead."))
        }
    }

    private func row(_ id: String, _ title: String, _ detail: String) -> some View {
        Button {
            VoiceMode(rawValue: id).map(VoiceMode.set)
        } label: {
            HStack(alignment: .top, spacing: 10) {
                Image(systemName: "checkmark").font(.system(size: 12, weight: .semibold))
                    .foregroundStyle(Color.accentColor).opacity(mode == id ? 1 : 0).frame(width: 18).padding(.top, 2)
                VStack(alignment: .leading, spacing: 2) {
                    Text(title)
                    Text(detail).font(.caption).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
                }
                Spacer(minLength: 0)
            }
            .padding(.vertical, 7)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .focusEffectDisabled()
        .accessibilityAddTraits(mode == id ? .isSelected : [])
    }
}

/// The key chosen for the bar does not arrive: who has it, and where to free it.
struct BarKeyTaken: View {
    let shortcut: String

    var body: some View {
        HStack {
            Text(L(shortcut == "control_space" ? "macOS uses Control+Space to switch the input language, so it cannot open the bar yet. The key from before still works. To free it, turn it off under Keyboard Shortcuts > Input Sources." : "Another app or macOS already uses this key, so it cannot open the bar yet. The key from before still works."))
                .font(.caption).foregroundStyle(.orange)
            Spacer()
            Button(L("Open Keyboard Shortcuts…")) { SystemKeys.openSettings() }
        }
    }
}
