import AppKit
import Carbon.HIToolbox
import CoreGraphics
import Gateway
import OxidiveLink

/// Makes a phone's mouse and keyboard real. What is typed goes from here to
/// the app in front and nowhere else: no log, no history, no prompt.
final class PhoneHand: InputSink {
    /// Tests put a list here; nothing is pressed then.
    var post: (CGEvent) -> Void = { $0.post(tap: .cghidEventTap) }
    /// Marks every event a phone made, so that Oxidive's own shortcuts
    /// (Escape twice, Option twice) answer to this Mac's keyboard only.
    static let mark: Int64 = 0x6F78_6970
    static func made(_ e: NSEvent) -> Bool { e.cgEvent?.getIntegerValueField(.eventSourceUserData) == mark }
    /// What happens now happens because of a phone's mouse or keyboard.
    static var pressing: Bool { NSApp?.currentEvent.map(made) ?? false }
    var display: () -> CGRect = { CGDisplayBounds(CGMainDisplayID()) }
    var location: () -> CGPoint = { CGEvent(source: nil)?.location ?? .zero }
    /// Who has windows on the screen, front to back. Tests put a list here.
    var windows: () -> [Window] = PhoneHand.onScreen
    /// The app that has a password field in use, by bundle id.
    var secure: () -> String? = PhoneHand.passwordField
    /// Why a press or words did not go to the Mac.
    enum Kept: CaseIterable { case own, dialog, password }
    /// Told each time, so that the phone does not believe they were sent.
    var kept: ((Kept) -> Void)?
    /// Presses that were not sent, so what lets go of them is not either.
    private var refused: Set<String> = []

    struct Window {
        var owner: String, rect: CGRect
        /// Oxidive's own: its bar, cards, Settings and menus.
        var own = false
    }

    /// What the gateway's queue has to know about Oxidive's windows. Kept by
    /// the main thread.
    enum Own {
        private static let lock = NSLock()
        private static var through: Set<Int> = [], bar: (id: Int, drawn: [CGRect])?, window = false, menus = 0
        private static var pressed: [Int: TimeInterval] = [:]
        /// Clicks pass through this window.
        static func passesThrough(_ w: NSWindow) { lock.withLock { _ = through.insert(w.windowNumber) } }
        /// Of the bar only what is drawn takes clicks.
        static func bar(_ w: NSWindow, _ drawn: [CGRect]) { lock.withLock { bar = (w.windowNumber, drawn) } }
        /// One of its windows, or a menu, takes the keyboard or no longer.
        static func window(_ on: Bool) { lock.withLock { window = on } }
        static func menu(_ on: Bool) { lock.withLock { menus = max(0, menus + (on ? 1 : -1)) } }
        static var hasKeys: Bool { lock.withLock { window || menus > 0 } }
        static func rects(_ id: Int, _ full: CGRect) -> [CGRect] {
            lock.withLock { through.contains(id) ? [] : bar?.id == id ? bar!.drawn : [full] }
        }
        static func press(_ code: Int) { lock.withLock { pressed[code] = ProcessInfo.processInfo.systemUptime } }
        /// A phone pressed this key a moment ago: a shortcut that comes now is its doing.
        static func byPhone(_ code: Int) -> Bool { lock.withLock { pressed[code].map { ProcessInfo.processInfo.systemUptime - $0 < 0.5 } ?? false } }
    }

    /// Events of a phone that got as far as Oxidive are dropped here, before
    /// any window, button or menu sees them.
    static let kinds: NSEvent.EventTypeMask = [
        .leftMouseDown, .leftMouseUp, .leftMouseDragged, .rightMouseDown, .rightMouseUp, .rightMouseDragged, .otherMouseDown, .otherMouseUp, .otherMouseDragged,
        .mouseMoved, .scrollWheel, .keyDown, .keyUp, .flagsChanged,
    ]
    static func forWindows(_ e: NSEvent) -> NSEvent? { made(e) ? nil : e }

    /// Those that are nothing but a permission or password dialog. The same
    /// names as in the core (safety.rs): only someone at the Mac answers them.
    private static let dialogs: Set<String> = [
        "UserNotificationCenter", "CoreServicesUIAgent", "SecurityAgent", "universalAccessAuthWarn", "tccd", "coreautha", "coreauthd", "authorizationhost", "LocalAuthenticationRemoteService", "AuthenticationServicesAgent",
        // The lock screen, should the news that the Mac is locked be late.
        "loginwindow", "ScreenSaverEngine",
    ]

    /// The last look before a press leaves: a key goes nowhere while a system
    /// dialog is on the screen, which may take it at any moment; a click not
    /// to one, or to what lies under it at that point. Nothing goes to
    /// Oxidive itself: its questions and settings are for whoever is at the Mac.
    private func allowed(at p: CGPoint? = nil) -> Bool {
        guard let why = stops(at: p) else { return true }
        kept?(why)
        return false
    }

    private func stops(at p: CGPoint?) -> Kept? {
        let all = windows()
        if all.contains(where: { Self.dialogs.contains($0.owner) && (p.map($0.rect.contains) ?? true) }) { return .dialog }
        if let p { return all.first(where: { $0.rect.contains(p) })?.own == true ? .own : nil }
        if Own.hasKeys { return .own }
        return secure().map(Self.guardsSystem) ?? false ? .password : nil
    }

    /// A password that macOS itself asks for, as in System Settings. The user
    /// may sign in to web pages and use the Terminal from the phone.
    static func guardsSystem(_ bundle: String) -> Bool {
        bundle.hasPrefix("com.apple.") && !["com.apple.Safari", "com.apple.SafariTechnologyPreview", "com.apple.Terminal"].contains(bundle)
    }

    static func passwordField() -> String? {
        guard IsSecureEventInputEnabled() else { return nil }
        let pid = (CGSessionCopyCurrentDictionary() as? [String: Any])?["kCGSSessionSecureInputPID"] as? pid_t
        return (pid.flatMap(NSRunningApplication.init(processIdentifier:)) ?? NSWorkspace.shared.frontmostApplication)?.bundleIdentifier
    }

    static func dialogOpen(_ all: [Window]) -> Bool { all.contains { dialogs.contains($0.owner) } }

    static func onScreen() -> [Window] {
        let all = CGWindowListCopyWindowInfo([.optionOnScreenOnly, .excludeDesktopElements], kCGNullWindowID) as? [[CFString: Any]] ?? []
        return all.flatMap { w -> [Window] in
            guard let owner = w[kCGWindowOwnerName] as? String, let b = w[kCGWindowBounds] as? NSDictionary, let r = CGRect(dictionaryRepresentation: b) else { return [] }
            guard w[kCGWindowOwnerPID] as? pid_t == getpid() else { return [Window(owner: owner, rect: r)] }
            return Own.rects(w[kCGWindowNumber] as? Int ?? 0, r).map { Window(owner: owner, rect: $0, own: true) }
        }
    }

    /// Whether this half of a press may go: the half that lets go follows
    /// the one before it.
    private func lets(_ what: String, down: Bool, at p: CGPoint? = nil) -> Bool {
        if !down { return refused.remove(what) == nil }
        if allowed(at: p) { refused.remove(what); return true }
        refused.insert(what)
        return false
    }

    private let source = CGEventSource(stateID: .combinedSessionState)

    private static let codes: [String: Int] = [
        "escape": kVK_Escape, "tab": kVK_Tab, "left": kVK_LeftArrow, "right": kVK_RightArrow, "up": kVK_UpArrow, "down": kVK_DownArrow,
        "delete": kVK_Delete, "return": kVK_Return, "space": kVK_Space,
        "home": kVK_Home, "end": kVK_End, "pageup": kVK_PageUp, "pagedown": kVK_PageDown,
        "a": kVK_ANSI_A, "b": kVK_ANSI_B, "c": kVK_ANSI_C, "d": kVK_ANSI_D, "e": kVK_ANSI_E, "f": kVK_ANSI_F, "g": kVK_ANSI_G, "h": kVK_ANSI_H, "i": kVK_ANSI_I,
        "j": kVK_ANSI_J, "k": kVK_ANSI_K, "l": kVK_ANSI_L, "m": kVK_ANSI_M, "n": kVK_ANSI_N, "o": kVK_ANSI_O, "p": kVK_ANSI_P, "q": kVK_ANSI_Q, "r": kVK_ANSI_R,
        "s": kVK_ANSI_S, "t": kVK_ANSI_T, "u": kVK_ANSI_U, "v": kVK_ANSI_V, "w": kVK_ANSI_W, "x": kVK_ANSI_X, "y": kVK_ANSI_Y, "z": kVK_ANSI_Z,
        "0": kVK_ANSI_0, "1": kVK_ANSI_1, "2": kVK_ANSI_2, "3": kVK_ANSI_3, "4": kVK_ANSI_4, "5": kVK_ANSI_5, "6": kVK_ANSI_6, "7": kVK_ANSI_7, "8": kVK_ANSI_8, "9": kVK_ANSI_9,
        "-": kVK_ANSI_Minus, "=": kVK_ANSI_Equal, "[": kVK_ANSI_LeftBracket, "]": kVK_ANSI_RightBracket, ";": kVK_ANSI_Semicolon, "'": kVK_ANSI_Quote,
        ",": kVK_ANSI_Comma, ".": kVK_ANSI_Period, "/": kVK_ANSI_Slash, "\\": kVK_ANSI_Backslash, "`": kVK_ANSI_Grave,
    ]
    private static let modifiers: [Modifier: (code: Int, flag: CGEventFlags)] = [
        .command: (kVK_Command, .maskCommand), .option: (kVK_Option, .maskAlternate), .control: (kVK_Control, .maskControl), .shift: (kVK_Shift, .maskShift),
    ]

    private func send(_ e: CGEvent) {
        e.setIntegerValueField(.eventSourceUserData, value: Self.mark)
        post(e)
    }

    private func flags(_ m: Set<Modifier>) -> CGEventFlags { m.reduce(into: []) { $0.insert(Self.modifiers[$1]!.flag) } }

    private func place(_ x: Double, _ y: Double) -> CGPoint {
        let d = display()
        // The last point is still on the display.
        return CGPoint(x: d.minX + min(x * d.width, d.width - 1), y: d.minY + min(y * d.height, d.height - 1))
    }

    var pointer: (x: Double, y: Double) {
        let d = display(), p = location()
        guard d.width > 0, d.height > 0 else { return (0.5, 0.5) }
        return (min(1, max(0, (p.x - d.minX) / d.width)), min(1, max(0, (p.y - d.minY) / d.height)))
    }

    func move(x: Double, y: Double, dragging: Bool) {
        mouse(dragging && !refused.contains("left") ? .leftMouseDragged : .mouseMoved, place(x, y), .left)
    }

    func button(_ b: MouseButton, down: Bool, count: Int, x: Double, y: Double, mods: Set<Modifier>) {
        let type: CGEventType = b == .left ? (down ? .leftMouseDown : .leftMouseUp) : (down ? .rightMouseDown : .rightMouseUp)
        guard lets(b == .left ? "left" : "right", down: down, at: place(x, y)) else { return }
        mouse(type, place(x, y), b == .left ? .left : .right, count: count, flags: flags(mods))
    }

    private func mouse(_ t: CGEventType, _ p: CGPoint, _ b: CGMouseButton, count: Int = 0, flags: CGEventFlags = []) {
        guard let e = CGEvent(mouseEventSource: source, mouseType: t, mouseCursorPosition: p, mouseButton: b) else { return }
        if count > 0 { e.setIntegerValueField(.mouseEventClickState, value: Int64(count)) }
        e.flags = flags
        send(e)
    }

    func scroll(dx: Double, dy: Double) {
        let d = display()
        guard allowed(at: location()), let e = CGEvent(scrollWheelEvent2Source: source, units: .pixel, wheelCount: 2, wheel1: Int32((dy * d.height).rounded()), wheel2: Int32((dx * d.height).rounded()), wheel3: 0) else { return }
        e.flags = []
        send(e)
    }

    func modifier(_ m: Modifier, down: Bool, held: Set<Modifier>) {
        guard lets("modifier \(m)", down: down) else { return }
        press(Self.modifiers[m]!.code, down, flags(held))
    }

    func key(_ k: Key, down: Bool, mods: Set<Modifier>) {
        if let code = Self.codes[k.name.lowercased()] {
            guard lets("key " + k.name.lowercased(), down: down) else { return }
            // On a real keyboard these four come with fn.
            let fn = [kVK_Home, kVK_End, kVK_PageUp, kVK_PageDown].contains(code) ? CGEventFlags.maskSecondaryFn : []
            press(code, down, flags(mods).union(fn))
        } else if down {
            type(k.name)
        }
    }

    private func press(_ code: Int, _ down: Bool, _ flags: CGEventFlags) {
        guard let e = CGEvent(keyboardEventSource: source, virtualKey: CGKeyCode(code), keyDown: down) else { return }
        e.flags = flags
        if down { Own.press(code) }
        send(e)
    }

    /// As text, not as keys, so the Mac's own input method does not make
    /// other words of it.
    func type(_ text: String) {
        for part in Self.parts(text) {
            guard allowed() else { return }
            for down in [true, false] {
                guard let e = CGEvent(keyboardEventSource: source, virtualKey: 0, keyDown: down) else { return }
                e.flags = []
                part.withUnsafeBufferPointer { e.keyboardSetUnicodeString(stringLength: $0.count, unicodeString: $0.baseAddress) }
                send(e)
            }
        }
    }

    /// An event carries 20 units at most; a letter and its marks stay together.
    static func parts(_ text: String) -> [[UniChar]] {
        var out: [[UniChar]] = [], now: [UniChar] = []
        for c in text.precomposedStringWithCanonicalMapping.components(separatedBy: .newlines).joined(separator: " ") {
            let u = Array(String(c).utf16)
            if now.count + u.count > 20, !now.isEmpty { out.append(now); now = [] }
            now += u
        }
        if !now.isEmpty { out.append(now) }
        return out
    }
}
