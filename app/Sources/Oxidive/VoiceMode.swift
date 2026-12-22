import AppKit
import Carbon.HIToolbox
import Combine

/// The voice mode: push to talk, hands free or off. One place sets it, for
/// Settings, the menu and the keys.
enum VoiceMode: String, CaseIterable {
    case push, hands, off

    static let changed = Notification.Name("handsFreeChanged")

    static var current: VoiceMode {
        let d = UserDefaults.standard
        return !d.bool(forKey: "voice") ? .off : d.bool(forKey: "handsFree") ? .hands : .push
    }

    /// What it goes back to from off.
    static var before: VoiceMode {
        UserDefaults.standard.string(forKey: "voiceModeBefore").flatMap(VoiceMode.init) == .hands ? .hands : .push
    }

    static func set(_ mode: VoiceMode) {
        let was = current
        guard mode != was else { return }
        if mode == .off { Prefs.save(was.rawValue, "voiceModeBefore") }
        Prefs.save(mode != .off, "voice")
        Prefs.save(mode == .hands, "handsFree")
        Log.app("voice mode: \(mode.rawValue)")
        NotificationCenter.default.post(name: changed, object: nil)
    }

    var title: String { self == .push ? "Push to talk" : self == .hands ? "Hands free" : "Off" }

    /// The keys that change it can be switched off, in Settings.
    static var tapKey: Bool { UserDefaults.standard.bool(forKey: "voiceTapKey") }
    static var offKey: Bool { UserDefaults.standard.bool(forKey: "voiceOffKey") }

    /// The line under the mode in the notice: what it does, or the key that
    /// leads on, as long as that key is switched on.
    static func hint(_ mode: String, tap: Bool, off: Bool) -> String {
        switch mode {
        case "hands": tap ? "Just speak. Double-tap right ⌥ to go back" : "Just speak; a short pause sends it"
        case "off": off ? "Press ⌥⇧Space to turn voice back on" : "The microphone stays closed"
        default: tap ? "Hold right ⌥ to talk, double-tap for hands free" : "Hold right ⌥ to talk"
        }
    }
}

/// What Right Option means: a hold talks, two quick taps switch hands free on
/// and off. Pure, so its timing can be tested.
struct TalkKey {
    enum Move: Equatable {
        case none
        /// Down: the microphone may open, nothing is shown yet.
        case ready
        /// Still down after a moment: a turn starts, with what was said since.
        case talk
        /// Up after a turn: it is sent.
        case send
        /// A short tap, or a key typed with Option: as if nothing was pressed.
        case drop
        /// The second tap.
        case toggle
    }
    /// A tap is shorter than this; nobody says a word in it.
    static let tap = 0.22
    /// Between the ends of the two taps, as for the bar's Left Option.
    static let gap = 0.35
    private(set) var isDown = false
    private(set) var talking = false
    private var spoiled = false
    private var downAt = 0.0
    private var lastTap = -1.0

    mutating func down(_ t: Double, alone: Bool) -> Move {
        guard !isDown else { return .none }
        (isDown, talking, spoiled, downAt) = (true, false, !alone, t)
        if spoiled { lastTap = -1 }
        return spoiled ? .none : .ready
    }

    /// Asked `tap` seconds after the key went down.
    mutating func held(_ t: Double) -> Move {
        guard isDown, !talking, !spoiled, t - downAt >= TalkKey.tap - 0.001 else { return .none }
        talking = true
        lastTap = -1
        return .talk
    }

    mutating func up(_ t: Double) -> Move {
        guard isDown else { return .none }
        let (was, bad) = (talking, spoiled)
        (isDown, talking, spoiled) = (false, false, false)
        if bad { return .none }
        if was { return .send }
        // The timer was late: it was a hold all the same.
        if t - downAt >= TalkKey.tap + 0.1 { lastTap = -1; return .drop }
        if lastTap >= 0, t - lastTap < TalkKey.gap { lastTap = -1; return .toggle }
        lastTap = t
        return .drop
    }

    /// Another key while it is down types a character or is a shortcut.
    mutating func other() -> Move {
        lastTap = -1
        guard isDown, !spoiled else { return .none }
        spoiled = true
        talking = false
        return .drop
    }

    /// The turn ended some other way (the mode changed, it was dropped).
    mutating func forget() {
        if isDown { spoiled = true }
        talking = false
        lastTap = -1
    }
}

/// Whether macOS keeps a key for itself: registering it still succeeds, and
/// the press never arrives.
enum SystemKeys {
    struct Key: Equatable { let code: Int, modifiers: Int, enabled: Bool }

    static func all() -> [Key] {
        var list: Unmanaged<CFArray>?
        guard CopySymbolicHotKeys(&list) == noErr, let keys = list?.takeRetainedValue() as? [[String: Any]] else { return [] }
        return keys.map {
            Key(code: $0[kHISymbolicHotKeyCode as String] as? Int ?? -1, modifiers: $0[kHISymbolicHotKeyModifiers as String] as? Int ?? 0, enabled: $0[kHISymbolicHotKeyEnabled as String] as? Bool ?? false)
        }
    }

    static func taken(_ code: Int, _ modifiers: Int, in keys: [Key] = all()) -> Bool {
        keys.contains { $0.enabled && $0.code == code && $0.modifiers == modifiers }
    }

    static func openSettings() {
        NSWorkspace.shared.open(URL(string: "x-apple.systempreferences:com.apple.Keyboard-Settings.extension?Shortcuts")!)
    }
}

/// Which shortcuts could not be had, for Settings to say so.
final class KeyStatus: ObservableObject {
    static let shared = KeyStatus()
    /// macOS or another app has the key chosen for the bar.
    @Published var barTaken = false
    @Published var offTaken = false
}

/// Hands-free is on and hears nothing, for the menu and Settings to say so.
final class MicStatus: ObservableObject {
    static let shared = MicStatus()
    @Published var lost = false
}

/// Game mode as chosen: by the menu, Settings, or a command ("tắt game mode").
enum GameChoice: String, CaseIterable {
    case auto, on, off

    static let changed = Notification.Name("gameChoiceChanged")
    static var current: GameChoice { UserDefaults.standard.string(forKey: "gameChoice").flatMap(GameChoice.init) ?? .auto }

    /// From the menu or Settings: a running task hears of it too.
    static func set(_ c: GameChoice) {
        guard c != current else { return }
        Prefs.save(c.rawValue, "gameChoice")
        NotificationCenter.default.post(name: changed, object: nil)
    }

    var title: String { self == .auto ? "Auto" : self == .on ? "On" : "Off" }
    /// The words the core carries out while a task runs.
    var command: String { self == .auto ? "game mode auto" : self == .on ? "turn on game mode" : "turn off game mode" }
}
