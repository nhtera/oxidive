import AppKit
import Carbon.HIToolbox

/// A system-wide shortcut through Carbon; needs no permission.
final class HotKey {
    private static var actions: [UInt32: () -> Void] = [:]
    private static var installed = false
    private var ref: EventHotKeyRef?

    init(id: UInt32, keyCode: UInt32, modifiers: UInt32, action: @escaping () -> Void) {
        HotKey.actions[id] = action
        if !HotKey.installed {
            HotKey.installed = true
            var spec = EventTypeSpec(eventClass: OSType(kEventClassKeyboard), eventKind: UInt32(kEventHotKeyPressed))
            InstallEventHandler(GetApplicationEventTarget(), { _, event, _ in
                var hk = EventHotKeyID()
                GetEventParameter(event, EventParamName(kEventParamDirectObject), EventParamType(typeEventHotKeyID), nil, MemoryLayout<EventHotKeyID>.size, nil, &hk)
                HotKey.actions[hk.id]?()
                return noErr
            }, 1, &spec, nil, nil)
        }
        let hkID = EventHotKeyID(signature: OSType(0x4F58_4456), id: id)
        RegisterEventHotKey(keyCode, modifiers, hkID, GetApplicationEventTarget(), 0, &ref)
    }

    deinit {
        if let ref { UnregisterEventHotKey(ref) }
    }
}

/// Double Escape, anywhere. The global monitor needs Accessibility, which
/// Oxidive has to have anyway.
final class DoubleEscape {
    private var last = Date.distantPast
    private var monitors: [Any] = []

    init(action: @escaping () -> Void) {
        let handle: (NSEvent) -> Void = { [weak self] e in
            guard let self, e.keyCode == UInt16(kVK_Escape) else { return }
            let now = Date()
            if now.timeIntervalSince(self.last) < 0.45 {
                self.last = .distantPast
                action()
            } else {
                self.last = now
            }
        }
        if let g = NSEvent.addGlobalMonitorForEvents(matching: .keyDown, handler: handle) { monitors.append(g) }
        if let l = NSEvent.addLocalMonitorForEvents(matching: .keyDown, handler: { handle($0); return $0 }) { monitors.append(l) }
    }
}
