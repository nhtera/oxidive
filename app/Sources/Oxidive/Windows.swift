import AppKit
import SwiftUI

/// A panel that can take typing without activating Oxidive, so the app
/// being driven stays the active app.
final class BarPanel: NSPanel {
    override var canBecomeKey: Bool { true }
    override var canBecomeMain: Bool { false }

    /// Around the camera it covers a part of the menu bar.
    override func constrainFrameRect(_ frameRect: NSRect, to screen: NSScreen?) -> NSRect { frameRect }

    /// Return on a question while the text box does not have the keyboard.
    var yes: () -> Void = {}

    override func sendEvent(_ event: NSEvent) {
        let typing = firstResponder is NSTextView, asked = QuestionGuard.shared.isUp
        guard QuestionGuard.shared.lets(event, typing: typing) else { return }
        if asked, !typing, event.type == .keyDown, QuestionGuard.isReturn(event.keyCode) { yes() } else { super.sendEvent(event) }
    }

    /// Shortcuts of a button come this way, before `sendEvent`.
    override func performKeyEquivalent(with event: NSEvent) -> Bool {
        QuestionGuard.shared.lets(event, typing: firstResponder is NSTextView) ? super.performKeyEquivalent(with: event) : true
    }
}

/// The bar's buttons answer the first click, even while another app is
/// active: the panel never activates Oxidive, so without this a click only
/// focused the bar and the button did nothing.
final class FirstClickHostingView: NSHostingView<AnyView> {
    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }
}


final class BarHostingController: NSHostingController<AnyView> {
    override func loadView() {
        view = FirstClickHostingView(rootView: rootView)
    }
}

enum Windows {
    /// Oxidive's windows are kept out of screen captures, so the model never
    /// sees them. OXIDIVE_SHOW_WINDOWS=1 lets them be captured, for UI testing.
    static let sharing: NSWindow.SharingType = ProcessInfo.processInfo.environment["OXIDIVE_SHOW_WINDOWS"] == "1" ? .readOnly : .none

    static func commandBar<V: View>(_ view: V) -> BarPanel {
        let p = BarPanel(contentRect: NSRect(x: 0, y: 0, width: 580, height: 160), styleMask: [.nonactivatingPanel, .borderless, .fullSizeContentView], backing: .buffered, defer: false)
        p.isFloatingPanel = true
        p.level = .floating
        p.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary]
        p.isOpaque = false
        p.backgroundColor = .clear
        p.hasShadow = false
        p.isMovableByWindowBackground = true
        p.hidesOnDeactivate = false
        // Kept out of every frame sent to the model.
        p.sharingType = sharing
        let host = BarHostingController(rootView: AnyView(view))
        host.sizingOptions = []
        p.contentViewController = host
        return p
    }

    static func overlay<V: View>(_ view: V) -> NSWindow {
        let frame = NSScreen.main?.frame ?? .zero
        let w = NSWindow(contentRect: frame, styleMask: [.borderless], backing: .buffered, defer: false)
        w.level = NSWindow.Level(rawValue: Int(CGWindowLevelForKey(.overlayWindow)))
        w.ignoresMouseEvents = true
        w.isOpaque = false
        w.backgroundColor = .clear
        w.hasShadow = false
        w.collectionBehavior = [.canJoinAllSpaces, .stationary, .fullScreenAuxiliary, .ignoresCycle]
        w.sharingType = sharing
        // Invisible to Accessibility, so it never answers a hit test meant
        // for the app underneath.
        w.setAccessibilityElement(false)
        w.contentView = NSHostingView(rootView: view.frame(width: frame.width, height: frame.height).accessibilityHidden(true))
        return w
    }

    static func settings<V: View>(_ view: V) -> NSWindow {
        let w = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 520, height: 600), styleMask: [.titled, .closable], backing: .buffered, defer: false)
        w.title = L("Oxidive Settings")
        w.isReleasedWhenClosed = false
        w.sharingType = sharing
        w.contentView = NSHostingView(rootView: view)
        w.center()
        return w
    }

    static func onboarding<V: View>(_ view: V) -> NSWindow {
        let w = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 560, height: 560), styleMask: [.titled, .closable], backing: .buffered, defer: false)
        w.title = L("Set up Oxidive")
        w.isReleasedWhenClosed = false
        w.sharingType = sharing
        let host = NSHostingController(rootView: view)
        host.sizingOptions = [.preferredContentSize]
        w.contentViewController = host
        w.center()
        return w
    }
}
