import AppKit
import Carbon.HIToolbox
import ScreenCaptureKit

/// A small picture of the window a task ended in, for the history on the
/// phone. It stays in a folder inside the runs folder, goes when its run
/// goes, and leaves this Mac only when a phone asks for it. When there is any
/// doubt about what the window shows, there is no picture.
enum PhoneThumbs {
    /// As many as the phone's list is long.
    static let most = 60
    /// The longer side in pixels: enough to know it again, too small to read.
    static let side = 320

    static func folder(in runs: URL = PhoneRuns.dir) -> URL { runs.appendingPathComponent("thumbs") }
    private static func file(_ id: String, _ runs: URL) -> URL { folder(in: runs).appendingPathComponent(id + ".jpg") }

    static func has(_ id: String, in runs: URL = PhoneRuns.dir) -> Bool { PhoneRuns.named(id) && FileManager.default.fileExists(atPath: file(id, runs).path) }

    /// Nil also when the run itself is gone.
    static func read(_ id: String, in runs: URL = PhoneRuns.dir) -> Data? {
        guard PhoneRuns.named(id), FileManager.default.fileExists(atPath: runs.appendingPathComponent(id + ".jsonl").path) else { return nil }
        return try? Data(contentsOf: file(id, runs))
    }

    static func write(_ d: Data, _ id: String, in runs: URL = PhoneRuns.dir) throws {
        guard PhoneRuns.named(id) else { return }
        try FileManager.default.createDirectory(at: folder(in: runs), withIntermediateDirectories: true, attributes: [.posixPermissions: 0o700])
        guard FileManager.default.createFile(atPath: file(id, runs).path, contents: d, attributes: [.posixPermissions: 0o600]) else { throw CocoaError(.fileWriteUnknown) }
        prune(in: runs)
    }

    /// With the setting off none stays. True when something went.
    @discardableResult static func tidy(keep: Bool, in runs: URL = PhoneRuns.dir) -> Bool { keep ? prune(in: runs) : clear(in: runs) }

    /// Pictures of runs that are gone, and the oldest beyond `most`.
    @discardableResult static func prune(in runs: URL = PhoneRuns.dir) -> Bool {
        var went = false
        let fm = FileManager.default, dir = folder(in: runs)
        let all = ((try? fm.contentsOfDirectory(atPath: dir.path)) ?? []).filter { $0.hasSuffix(".jpg") }.sorted(by: >)
        for (i, f) in all.enumerated() where i >= most || !fm.fileExists(atPath: runs.appendingPathComponent(f.dropLast(4) + ".jsonl").path) {
            if (try? fm.removeItem(at: dir.appendingPathComponent(f))) != nil { went = true }
        }
        return went
    }

    @discardableResult static func clear(in runs: URL = PhoneRuns.dir) -> Bool { (try? FileManager.default.removeItem(at: folder(in: runs))) != nil }

    /// The run that began at `began` and has ended. The core names its files
    /// by the second they were begun in.
    static func newest(since began: Date, in runs: URL = PhoneRuns.dir) -> String? {
        let ids = ((try? FileManager.default.contentsOfDirectory(atPath: runs.path)) ?? []).filter { $0.hasSuffix(".jsonl") }.map { String($0.dropLast(6)) }
        guard let id = ids.max(by: { (Int($0) ?? 0) < (Int($1) ?? 0) }), let at = Int(id), Double(at) >= began.timeIntervalSince1970 - 2, PhoneRuns.run(id, in: runs) != nil else { return nil }
        return id
    }

    // MARK: taking one

    /// Not for tasks that worked behind the window in front: it would show
    /// something else of the user's. Nor in private mode.
    static var wanted: Bool {
        let d = UserDefaults.standard
        return !Prefs.background && !(d.bool(forKey: "webLink") && d.bool(forKey: "bgWeb")) && Prefs.privateApp.isEmpty
    }

    /// What the last task ended in, or nil. Not on the main thread.
    static func take() async -> Data? {
        guard let w = front(), clean(w) else { return nil }
        guard let content = try? await SCShareableContent.excludingDesktopWindows(false, onScreenWindowsOnly: true), let target = content.windows.first(where: { $0.windowID == w.id }) else { return nil }
        let c = SCStreamConfiguration(), scale = min(1, Double(side) / max(target.frame.width, target.frame.height))
        c.width = max(2, Int(target.frame.width * scale))
        c.height = max(2, Int(target.frame.height * scale))
        c.showsCursor = false
        guard let img = try? await SCScreenshotManager.captureImage(contentFilter: SCContentFilter(desktopIndependentWindow: target), configuration: c) else { return nil }
        // A sign-in page may have come up in between.
        guard front()?.id == w.id, clean(w) else { return nil }
        return NSBitmapImageRep(cgImage: img).representation(using: .jpeg, properties: [.compressionFactor: 0.6])
    }

    struct Front { var id: CGWindowID, pid: pid_t, frame: CGRect, owner: String }

    /// The window in front that is not Oxidive's own.
    private static func front() -> Front? {
        guard CGPreflightScreenCaptureAccess(), let all = CGWindowListCopyWindowInfo([.optionOnScreenOnly, .excludeDesktopElements], kCGNullWindowID) as? [[CFString: Any]] else { return nil }
        for w in all where w[kCGWindowLayer] as? Int == 0 {
            guard let pid = w[kCGWindowOwnerPID] as? pid_t, pid != getpid(), let id = w[kCGWindowNumber] as? CGWindowID, let b = w[kCGWindowBounds] as? NSDictionary, let r = CGRect(dictionaryRepresentation: b),
                  r.width >= 200, r.height >= 120 else { continue }
            return Front(id: id, pid: pid, frame: r, owner: w[kCGWindowOwnerName] as? String ?? "")
        }
        return nil
    }

    /// Nothing secret in it, as far as can be told; otherwise false.
    private static func clean(_ w: Front) -> Bool {
        // A password field has the keyboard, somewhere.
        guard AXIsProcessTrusted(), !IsSecureEventInputEnabled(), !PhoneHand.dialogOpen(PhoneHand.onScreen()) else { return false }
        let app = NSRunningApplication(processIdentifier: w.pid)
        // What the planner may not see is not kept either.
        let kept = Prefs.excludedApps.map { $0.trimmingCharacters(in: .whitespaces).lowercased() }
        guard !secret(app?.bundleIdentifier ?? ""), !kept.contains(w.owner.lowercased()) else { return false }
        let el = AXUIElementCreateApplication(w.pid)
        AXUIElementSetMessagingTimeout(el, 0.25)
        guard let windows = value(el, kAXWindowsAttribute) as? [AXUIElement], let win = windows.first(where: { frame($0).map { near($0, w.frame) } ?? false }) else { return false }
        return clean(AXNode(el: win), needsPage: drawsPages(app?.bundleURL))
    }

    /// System Settings holds the permissions; the others hold passwords.
    static func secret(_ bundle: String) -> Bool {
        ["com.apple.systempreferences", "com.apple.Passwords", "com.apple.keychainaccess"].contains(bundle) || ["1password", "bitwarden", "lastpass", "keepass", "dashlane", "enpass"].contains { bundle.lowercased().contains($0) }
    }

    /// Browsers and apps made of web pages tell what is on the page only when
    /// asked to; until then a password field in it cannot be seen.
    static func drawsPages(_ app: URL?) -> Bool {
        guard let app else { return true }
        let names = (try? FileManager.default.contentsOfDirectory(atPath: app.appendingPathComponent("Contents/Frameworks").path)) ?? []
        return names.contains { $0.hasSuffix(" Framework.framework") } || ["com.apple.Safari", "org.mozilla", "company.thebrowser"].contains { (Bundle(url: app)?.bundleIdentifier ?? "").hasPrefix($0) }
    }

    protocol Node { var role: String? { get }; var subrole: String { get }; var children: [Self]? { get } }

    /// Every element looked at, none a password field, within `limit` of them
    /// and `secs`. Whatever cannot be read counts as a no.
    static func clean<N: Node>(_ root: N, needsPage: Bool, limit: Int = 6000, secs: Double = 1.5) -> Bool {
        let end = ProcessInfo.processInfo.systemUptime + secs
        var left = [root], seen = 0, page = false
        while let n = left.popLast() {
            seen += 1
            guard seen <= limit, ProcessInfo.processInfo.systemUptime < end, let role = n.role, let more = n.children else { return false }
            if role == kAXSecureTextFieldSubrole as String || n.subrole == kAXSecureTextFieldSubrole as String { return false }
            if role == "AXWebArea" { page = page || !more.isEmpty }
            left += more
        }
        return page || !needsPage
    }

    private struct AXNode: Node {
        let el: AXUIElement
        var role: String? { value(el, kAXRoleAttribute) as? String }
        var subrole: String { value(el, kAXSubroleAttribute) as? String ?? "" }
        var children: [AXNode]? {
            var v: CFTypeRef?
            switch AXUIElementCopyAttributeValue(el, kAXChildrenAttribute as CFString, &v) {
            case .success: return (v as? [AXUIElement])?.map(AXNode.init)
            // It has none, which is not the same as no answer.
            case .noValue, .attributeUnsupported: return []
            default: return nil
            }
        }
    }

    private static func value(_ el: AXUIElement, _ name: String) -> Any? {
        var v: CFTypeRef?
        return AXUIElementCopyAttributeValue(el, name as CFString, &v) == .success ? v : nil
    }

    private static func frame(_ el: AXUIElement) -> CGRect? {
        guard let p = value(el, kAXPositionAttribute), let s = value(el, kAXSizeAttribute) else { return nil }
        var at = CGPoint.zero, size = CGSize.zero
        guard AXValueGetValue(p as! AXValue, .cgPoint, &at), AXValueGetValue(s as! AXValue, .cgSize, &size) else { return nil }
        return CGRect(origin: at, size: size)
    }

    private static func near(_ a: CGRect, _ b: CGRect) -> Bool { abs(a.minX - b.minX) < 3 && abs(a.minY - b.minY) < 3 && abs(a.width - b.width) < 3 && abs(a.height - b.height) < 3 }
}
