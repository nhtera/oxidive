import AppKit
import Carbon.HIToolbox

/// A system-wide shortcut through Carbon; needs no permission.
final class HotKey {
    private static var actions: [UInt32: (code: Int, run: () -> Void)] = [:]
    private static var installed = false
    private var ref: EventHotKeyRef?
    private let id: UInt32
    /// False when another app already has the key.
    private(set) var registered = false

    init(id: UInt32, keyCode: UInt32, modifiers: UInt32, action: @escaping () -> Void) {
        self.id = id
        HotKey.actions[id] = (Int(keyCode), action)
        if !HotKey.installed {
            HotKey.installed = true
            var spec = EventTypeSpec(eventClass: OSType(kEventClassKeyboard), eventKind: UInt32(kEventHotKeyPressed))
            InstallEventHandler(GetApplicationEventTarget(), { _, event, _ in
                var hk = EventHotKeyID()
                GetEventParameter(event, EventParamName(kEventParamDirectObject), EventParamType(typeEventHotKeyID), nil, MemoryLayout<EventHotKeyID>.size, nil, &hk)
                // Oxidive's shortcuts answer to this Mac's keyboard only.
                if let a = HotKey.actions[hk.id], !PhoneHand.Own.byPhone(a.code) { a.run() }
                return noErr
            }, 1, &spec, nil, nil)
        }
        let hkID = EventHotKeyID(signature: OSType(0x4F58_4456), id: id)
        registered = RegisterEventHotKey(keyCode, modifiers, hkID, GetApplicationEventTarget(), 0, &ref) == noErr && ref != nil
    }

    deinit {
        if let ref { UnregisterEventHotKey(ref) }
    }
}

/// Double Escape within a second, anywhere: the pace other Mac assistants
/// have taught people, and a hurried hand is not a precise one. The global monitor needs Accessibility, which
/// Oxidive has to have anyway.
final class DoubleEscape {
    private var last = Date.distantPast
    private var monitors: [Any] = []

    /// `once`: every single Escape pressed in another app.
    init(once: @escaping (TimeInterval) -> Void = { _ in }, action: @escaping () -> Void) {
        let handle: (NSEvent) -> Void = { [weak self] e in
            guard let self, e.keyCode == UInt16(kVK_Escape), !e.isARepeat, !PhoneHand.made(e) else { return }
            let now = Date()
            if now.timeIntervalSince(self.last) < 1 {
                self.last = .distantPast
                action()
            } else {
                self.last = now
            }
        }
        if let g = NSEvent.addGlobalMonitorForEvents(matching: .keyDown, handler: { e in
            handle(e)
            if e.keyCode == UInt16(kVK_Escape), !e.isARepeat, !PhoneHand.made(e) { once(e.timestamp) }
        }) { monitors.append(g) }
        if let l = NSEvent.addLocalMonitorForEvents(matching: .keyDown, handler: { handle($0); return $0 }) { monitors.append(l) }
    }
}

/// Double-tap Left Option (press and release twice within 0.35 s, nothing
/// else pressed in between), as in other Mac assistants. Right Option stays
/// push-to-talk.
final class DoubleOption {
    private var lastUp = Date.distantPast
    private var down = false
    private var spoiled = false
    private var lastEvent = -1.0
    private var monitors: [Any] = []

    init(action: @escaping () -> Void) {
        let flags: (NSEvent) -> Void = { [weak self] e in
            guard let self, !PhoneHand.made(e) else { return }
            // The global and local monitors can both see one event.
            guard e.timestamp != self.lastEvent else { return }
            self.lastEvent = e.timestamp
            guard e.keyCode == UInt16(kVK_Option) else { self.lastUp = .distantPast; return }
            let others = e.modifierFlags.intersection([.command, .control, .shift, .function])
            if e.modifierFlags.contains(.option) {
                self.down = true
                self.spoiled = !others.isEmpty
            } else if self.down {
                self.down = false
                let now = Date()
                if !self.spoiled && now.timeIntervalSince(self.lastUp) < 0.35 {
                    self.lastUp = .distantPast
                    action()
                } else {
                    self.lastUp = self.spoiled ? .distantPast : now
                }
            }
        }
        // Any key in between (Option+letter for a character) cancels it.
        let key: (NSEvent) -> Void = { [weak self] _ in self?.spoiled = true; self?.lastUp = .distantPast }
        if let g = NSEvent.addGlobalMonitorForEvents(matching: .flagsChanged, handler: flags) { monitors.append(g) }
        if let l = NSEvent.addLocalMonitorForEvents(matching: .flagsChanged, handler: { flags($0); return $0 }) { monitors.append(l) }
        if let g = NSEvent.addGlobalMonitorForEvents(matching: .keyDown, handler: key) { monitors.append(g) }
        if let l = NSEvent.addLocalMonitorForEvents(matching: .keyDown, handler: { key($0); return $0 }) { monitors.append(l) }
    }
}
