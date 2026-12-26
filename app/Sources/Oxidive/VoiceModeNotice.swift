import AppKit
import SwiftUI

/// A short sight of the three voice modes, the chosen one marked, when the
/// mode changes by shortcut, and the key that changes it back. It takes no
/// keyboard and no clicks, and goes two seconds after the last change.
@MainActor
enum VoiceModeNotice {
    private static let model = VoiceModeModel()
    private static var panel: NSPanel?
    private static var leaving: DispatchWorkItem?
    private static var presses = 0

    /// `mode`: "push", "hands" or "off", as in Settings. `bar`: the bar's
    /// frame while it is on screen; without it the notice comes where the bar
    /// would.
    static func show(_ mode: String, near bar: NSRect? = nil) {
        #if DEBUG
        if MicCapture.hidden { return }
        #endif
        let p = panel ?? make()
        panel = p
        let fresh = !p.isVisible
        model.set(mode, moving: !fresh)
        // Measured each time: the app's language may have changed.
        let size = p.contentView?.fittingSize ?? .zero
        p.setFrame(place(size, bar), display: true)
        leaving?.cancel()
        presses += 1
        let press = presses
        if fresh { p.alphaValue = 0 }
        p.orderFrontRegardless()
        fade(p, to: 1, in: 0.12)
        say(mode)
        let work = DispatchWorkItem {
            MainActor.assumeIsolated {
                fade(p, to: 0, in: 0.25) {
                    // Pressed again while it was going: it stays.
                    if press == presses { p.orderOut(nil) }
                }
            }
        }
        leaving = work
        DispatchQueue.main.asyncAfter(deadline: .now() + 2, execute: work)
    }

    private static func fade(_ p: NSPanel, to alpha: CGFloat, in time: TimeInterval, then: (() -> Void)? = nil) {
        NSAnimationContext.runAnimationGroup({ c in
            c.duration = time
            p.animator().alphaValue = alpha
        }, completionHandler: then)
    }

    private static func make() -> NSPanel {
        let p = NSPanel(contentRect: .zero, styleMask: [.nonactivatingPanel, .borderless], backing: .buffered, defer: false)
        p.isFloatingPanel = true
        p.level = .floating
        p.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .ignoresCycle]
        p.isOpaque = false
        p.backgroundColor = .clear
        p.hasShadow = false
        p.hidesOnDeactivate = false
        p.isReleasedWhenClosed = false
        p.ignoresMouseEvents = true
        PhoneHand.Own.passesThrough(p)
        p.sharingType = Windows.sharing
        p.contentView = NSHostingView(rootView: VoiceModeView(model: model))
        return p
    }

    /// Over the bar, or under it where there is no room above.
    private static func place(_ size: NSSize, _ bar: NSRect?) -> NSRect {
        let room = CommandBarView.margin
        let d = UserDefaults.standard
        var middle: CGFloat, low: CGFloat, high: CGFloat
        let screen: NSScreen?
        if let bar {
            (middle, low, high) = (bar.midX, bar.minY, bar.maxY)
            screen = NSScreen.screens.first { $0.frame.contains(NSPoint(x: bar.midX, y: bar.midY)) }
        } else {
            let main = NSScreen.main
            let vf = main?.visibleFrame ?? .zero
            (middle, low) = (vf.midX, vf.minY + 30)
            var at = main
            if NotchPlace.on, NotchPlace.notch(main) != nil {
                low = vf.maxY - size.height + room - 6
            } else if d.object(forKey: "barMidX") != nil {
                let saved = NSPoint(x: d.double(forKey: "barMidX"), y: d.double(forKey: "barMinY"))
                if let s = NSScreen.screens.first(where: { $0.visibleFrame.contains(NSPoint(x: saved.x, y: saved.y + 20)) }) {
                    (middle, low, at) = (saved.x, saved.y, s)
                }
            }
            // The bar is not there: its own place, not above it.
            high = low + 2 * room - 8
            screen = at
        }
        let vf = screen?.visibleFrame ?? .zero
        // Both have clear room around them; the gap between what is drawn is 8.
        var y = high - 2 * room + 8
        if y + size.height - room > vf.maxY { y = low - size.height + 2 * room - 8 }
        let x = min(max(middle - size.width / 2, vf.minX - room + 8), vf.maxX - size.width + room - 8)
        return NSRect(x: x, y: y, width: size.width, height: size.height)
    }

    private static func say(_ mode: String) {
        guard let title = VoiceModeModel.modes.first(where: { $0.id == mode })?.title else { return }
        NSAccessibility.post(element: NSApp as Any, notification: .announcementRequested, userInfo: [
            .announcement: L("Voice") + ": " + L(title),
            .priority: NSAccessibilityPriorityLevel.high.rawValue,
        ])
    }
}

@MainActor
final class VoiceModeModel: ObservableObject {
    static let modes: [(id: String, icon: String, title: String)] = [
        ("push", "mic.fill", "Push to talk"),
        ("hands", "waveform", "Hands free"),
        ("off", "mic.slash.fill", "Off"),
    ]
    @Published private(set) var mode = "push"

    init(_ mode: String = "push") { self.mode = mode }

    func set(_ new: String, moving: Bool) {
        let still = !moving || NSWorkspace.shared.accessibilityDisplayShouldReduceMotion
        withAnimation(still ? nil : .easeOut(duration: 0.14)) { mode = new }
    }
}

struct VoiceModeView: View {
    @ObservedObject var model: VoiceModeModel
    @Namespace private var mark

    var body: some View {
        VStack(spacing: 5) {
            HStack(spacing: 2) {
                ForEach(VoiceModeModel.modes, id: \.id) { m in
                    let chosen = m.id == model.mode
                    HStack(spacing: 5) {
                        Image(systemName: m.icon).font(.system(size: 11, weight: .semibold)).frame(width: 14)
                        Text(L(m.title)).font(.system(size: 12, weight: .medium)).lineLimit(1).fixedSize()
                    }
                    .foregroundStyle(chosen ? Color.black : .white.opacity(0.7))
                    .padding(.horizontal, 11)
                    .frame(height: 26)
                    .background {
                        if chosen { Capsule().fill(Theme.teal).matchedGeometryEffect(id: "chosen", in: mark) }
                    }
                }
            }
            // One line for all three, so the notice does not change its size.
            ZStack {
                ForEach(VoiceModeModel.modes, id: \.id) { m in
                    Text(L(VoiceMode.hint(m.id, tap: VoiceMode.tapKey, off: VoiceMode.offKey))).font(.system(size: 11)).foregroundStyle(.white.opacity(0.7))
                        .lineLimit(1).fixedSize().opacity(m.id == model.mode ? 1 : 0)
                }
            }
        }
        .padding(.horizontal, 6).padding(.top, 6).padding(.bottom, 8)
        .barGlass(radius: 19)
        .padding(CommandBarView.margin)
        .fixedSize()
        .environment(\.colorScheme, .dark)
    }
}
