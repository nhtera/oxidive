import Foundation

/// Settings, kept in UserDefaults (the key is in the Keychain instead).
enum Prefs {
    // Nothing is excluded until the user chooses (password fields are refused anyway).
    static let defaultExcluded = ""

    /// Save a setting. A test copy has the installed app's name and would
    /// write into its settings, so it keeps what changes to itself.
    static func save(_ value: Any, _ key: String) {
        #if DEBUG
        if MicCapture.testing {
            let d = UserDefaults.standard
            var own = d.volatileDomain(forName: UserDefaults.argumentDomain)
            own[key] = value
            d.setVolatileDomain(own, forName: UserDefaults.argumentDomain)
            return
        }
        #endif
        UserDefaults.standard.set(value, forKey: key)
    }

    static func register() {
        UserDefaults.standard.register(defaults: [
            // No question for ordinary clicks; a short pause
            // before send, delete, pay or allow, then go unless cancelled.
            "strict": false,
            // Bypass by default (the owner's choice): never ask; password
            // fields are still never touched.
            "holdCountdown": -1,
            // No action limit: Stop, Esc twice or "stop" end a run.
            "maxActions": 0,
            "routeHard": true,
            // Gemini Decision 2 (a fast yes/no model) gives plain buttons
            // like OK or Continue a second look before they send, pay or
            // delete. Its "done" check stays off: on the 35-task regression
            // it sent back 7 of 22 "done"s that were right (a drag or a
            // held key leaves nothing on screen to judge) and caught none.
            "verifyDone": false,
            "checkRisky": true,
            // Chrome link (beta): WebMCP tools and page elements by name.
            "webLink": false,
            // Web-only tasks in a background Chrome window (needs webLink).
            "bgWeb": false,
            // Start on a finished part of a spoken task while still talking.
            "actWhileSpeaking": true,
            // Install new versions from GitHub Releases between tasks.
            "autoUpdate": true,
            "updateChannel": "stable",
            // How the bar opens: option_space, double_option or both.
            "barShortcut": "both",
            // Double-tap Right Option, and Option+Shift+Space.
            "voiceTapKey": true,
            "voiceOffKey": true,
            "hardModel": "gemini-3.8-flash",
            "confirmAll": false,
            // A few seconds into a task the bar becomes the corner pill.
            "autoShrink": true,
            // The bar around the camera, on a screen that has one there.
            NotchPlace.key: false,
            "voice": true,
            "speak": true,
            "background": true,
            "voiceLocal": false,
            // live: said straight to Gemini Live (fastest); mac: the Mac's
            // built-in recognizer; gemini: Gemini transcription; whisper:
            // on-device Whisper (needs the helper).
            "voiceEngine": "live",
            "voiceLanguage": "vi-VN",
            // mac: the Mac's built-in voice, offline; gemini: the planner's voice; off.
            "replyVoice": "gemini",
            "geminiVoice": "Aoede",
            "sttCmd": "",
            "appNotes": "",
            "privateApp": "",
            "pointerCmd": "",
            "privacyAccepted": false,
            "speed": "balanced",
            "excludedApps": defaultExcluded,
            "instructions": "",
            "recentTasks": true,
            // Hear the Mac's own sound when a task asks what was said there.
            "macSound": false,
            "overlay": true,
            "model": "gemini-3.8-live",
        ])
    }

    static var strict: Bool { UserDefaults.standard.bool(forKey: "strict") }
    static var barShortcut: String { UserDefaults.standard.string(forKey: "barShortcut") ?? "both" }
    static var pointerCmd: String { UserDefaults.standard.string(forKey: "pointerCmd") ?? "" }
    static var speak: Bool { UserDefaults.standard.bool(forKey: "speak") }
    static var background: Bool { UserDefaults.standard.bool(forKey: "background") }
    /// Private mode: share only this app's windows; empty shares the screen.
    static var privateApp: String { (UserDefaults.standard.string(forKey: "privateApp") ?? "").trimmingCharacters(in: .whitespaces) }
    static var chosenVoiceEngine: String { UserDefaults.standard.string(forKey: "voiceEngine") ?? "mac" }
    /// The engine that actually listens. Without a Gemini key, Gemini's
    /// engines fall back to this Mac: the Vietnamese model when it is
    /// downloaded and the language is Vietnamese, else Apple's recognizer.
    static var voiceEngine: String {
        let e = chosenVoiceEngine
        if e == "local" || e == "zipformer" { return localModel?.command(language: voiceLanguage) != nil ? "local" : "mac" }
        guard e == "live" || e == "gemini" else { return e }
        let hasKey = Keychain.has() || ProcessInfo.processInfo.environment["GEMINI_API_KEY"] != nil
        if hasKey { return e }
        // No key: a model on this Mac for this language, else Apple's.
        let r = LocalModel.by(LocalModel.recommended(for: voiceLanguage))
        return r?.command(language: voiceLanguage) != nil ? "local" : "mac"
    }
    /// The model on this Mac that listens when the engine is "local".
    static var localModel: LocalModel? {
        let e = chosenVoiceEngine
        if e == "zipformer" { return LocalModel.by("zipformer-vi") }
        if e != "local" { return LocalModel.by(LocalModel.recommended(for: voiceLanguage)) }
        return LocalModel.by(UserDefaults.standard.string(forKey: "localModel") ?? "") ?? LocalModel.by(LocalModel.recommended(for: voiceLanguage))
    }
    static var voiceLanguage: String { UserDefaults.standard.string(forKey: "voiceLanguage") ?? "vi-VN" }
    static var replyVoice: String {
        #if DEBUG
        if MicCapture.testing { return "off" }
        #endif
        return UserDefaults.standard.string(forKey: "replyVoice") ?? "gemini"
    }
    static var sttCmd: String { UserDefaults.standard.string(forKey: "sttCmd") ?? "" }
    /// "App: note" lines, one per app, as a map for the core.
    static var appNotes: [String: String] {
        var out: [String: String] = [:]
        for line in (UserDefaults.standard.string(forKey: "appNotes") ?? "").split(separator: "\n") {
            guard let i = line.firstIndex(of: ":") else { continue }
            let app = line[..<i].trimmingCharacters(in: .whitespaces)
            let note = line[line.index(after: i)...].trimmingCharacters(in: .whitespaces)
            if !app.isEmpty && !note.isEmpty { out[app] = [out[app], note].compactMap { $0 }.joined(separator: " ") }
        }
        return out
    }
    static var confirmAll: Bool { UserDefaults.standard.bool(forKey: "confirmAll") }
    static var speed: String { UserDefaults.standard.string(forKey: "speed") ?? "balanced" }
    static var overlay: Bool { UserDefaults.standard.bool(forKey: "overlay") }
    static var model: String { UserDefaults.standard.string(forKey: "model") ?? "gemini-3.8-live" }
    static var instructions: String { UserDefaults.standard.string(forKey: "instructions") ?? "" }
    /// The last few tasks, newest first, for the menu bar's Recent list.
    static var recent: [String] {
        get { UserDefaults.standard.stringArray(forKey: "recent") ?? [] }
        set { save(Array(newValue.prefix(8)), "recent") }
    }

    static func remember(_ task: String) {
        recent = [task] + recent.filter { $0 != task }
    }

    static var excludedApps: [String] {
        (UserDefaults.standard.string(forKey: "excludedApps") ?? "")
            .split(separator: ",").map { $0.trimmingCharacters(in: .whitespaces) }.filter { !$0.isEmpty }
    }
}
