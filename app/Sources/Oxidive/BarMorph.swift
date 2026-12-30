import AppKit
import QuartzCore

/// Never takes the keyboard: when the bar goes out to give it back, macOS
/// looks for another panel of ours that can have it, and an approved key would
/// land there.
final class ShapePanel: NSPanel {
    override var canBecomeKey: Bool { false }
    override var canBecomeMain: Bool { false }

    /// The shape moves over the menu bar too.
    override func constrainFrameRect(_ frameRect: NSRect, to screen: NSScreen?) -> NSRect { frameRect }
}

/// The dark shape that carries the bar from one size and place to the next.
/// The bar's own window cannot be resized for every picture without laying
/// out its content each time, so it stands at its new place at once, unseen,
/// while this shape moves there, and then comes up over it.
final class BarMorph {
    /// Until the shape has arrived and the bar has come up over it.
    static let time: TimeInterval = 0.52

    private var panel: NSPanel?
    private let shape = CALayer()
    private var turn = 0
    private(set) var running = false

    /// A hanging bar goes on above the edge of the screen: its upper corners
    /// are never seen.
    static func outline(_ r: NSRect, hung: Bool) -> (rect: NSRect, radius: CGFloat) {
        guard hung else { return (r, r.height <= 40 ? r.height / 2 : 16) }
        return (NSRect(x: r.minX, y: r.minY, width: r.width, height: r.height + 24), r.height <= 40 ? 11 : 16)
    }

    /// Where the shape is seen now, on the screen, while it moves.
    var at: NSRect? {
        guard running, let panel else { return nil }
        let l = shape.presentation() ?? shape
        return l.frame.offsetBy(dx: panel.frame.minX, dy: panel.frame.minY)
    }

    /// Put the shape where the bar is drawn, under the bar. While one is still
    /// moving it stays where it is.
    func hold(at r: NSRect, hung: Bool, under bar: NSWindow, on screen: NSScreen) {
        turn += 1
        let p = panel ?? make()
        panel = p
        if !running {
            p.setFrame(screen.frame, display: false)
            let o = Self.outline(r, hung: hung)
            still {
                shape.removeAllAnimations()
                shape.frame = o.rect.offsetBy(dx: -screen.frame.minX, dy: -screen.frame.minY)
                shape.cornerRadius = o.radius
                shape.backgroundColor = Self.colour(hung)
                shape.isHidden = false
            }
        }
        running = true
        p.level = bar.level
        p.order(.below, relativeTo: bar.windowNumber)
    }

    /// The shape reaches all of the bar: one that comes up now has no rim
    /// around it.
    func covers(_ bar: NSRect) -> Bool {
        at.map { Self.covers($0, bar) } ?? true
    }

    /// Less than a point is not seen.
    static func covers(_ shape: NSRect, _ bar: NSRect) -> Bool {
        shape.insetBy(dx: -0.75, dy: -0.75).contains(bar)
    }

    /// Move on to where the bar is drawn now, then go. Growing on the spot is
    /// quicker than going somewhere else: the bar waits for it.
    func run(to r: NSRect, hung: Bool) {
        guard running, let panel else { return }
        let grows = at.map { $0.intersects(r) && !Self.covers($0, r) } ?? false
        let o = Self.outline(r, hung: hung)
        let rect = o.rect.offsetBy(dx: -panel.frame.minX, dy: -panel.frame.minY)
        let now = shape.presentation() ?? shape
        let from = (position: now.position, bounds: now.bounds, radius: now.cornerRadius)
        // In one step: the new place without its movement would be drawn for a
        // frame, far from where the shape is.
        still {
            shape.frame = rect
            shape.cornerRadius = o.radius
            shape.backgroundColor = Self.colour(hung)
            spring("position", from: NSValue(point: from.position), time: grows ? 0.26 : 0.34)
            spring("bounds", from: NSValue(rect: from.bounds), time: grows ? 0.26 : 0.34)
            spring("cornerRadius", from: from.radius, time: grows ? 0.26 : 0.34)
        }
        turn += 1
        let mine = turn
        DispatchQueue.main.asyncAfter(deadline: .now() + Self.time) { [weak self] in
            guard let self, self.turn == mine else { return }
            self.cancel()
        }
    }

    func cancel() {
        turn += 1
        running = false
        // Emptied first, and gone once that is drawn: a window comes back with
        // the last picture it had, for a frame, at the shape's old place.
        still { shape.isHidden = true }
        let mine = turn
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.1) { [weak self] in
            guard let self, self.turn == mine else { return }
            self.panel?.orderOut(nil)
        }
    }

    private func spring(_ key: String, from: Any, time: TimeInterval) {
        let a = CASpringAnimation(perceptualDuration: time, bounce: 0.12)
        a.keyPath = key
        a.fromValue = from
        a.duration = a.settlingDuration
        // A picture drawn before the movement has begun shows its start, not
        // the end place the layer already has.
        a.fillMode = .backwards
        shape.add(a, forKey: key)
    }

    private func still(_ change: () -> Void) {
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        change()
        CATransaction.commit()
    }

    /// Black, to be one with the camera, or the tint of the bar's glass.
    private static func colour(_ hung: Bool) -> CGColor {
        hung ? CGColor(gray: 0, alpha: 1) : CGColor(gray: 0.09, alpha: 0.9)
    }

    func make() -> NSPanel {
        let p = ShapePanel(contentRect: .zero, styleMask: [.nonactivatingPanel, .borderless], backing: .buffered, defer: false)
        p.isFloatingPanel = true
        p.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .ignoresCycle]
        p.isOpaque = false
        p.backgroundColor = .clear
        p.hasShadow = false
        p.hidesOnDeactivate = false
        p.isReleasedWhenClosed = false
        // Never in the way of a click, and never in a picture for the model.
        p.ignoresMouseEvents = true
        PhoneHand.Own.passesThrough(p)
        p.sharingType = Windows.sharing
        let v = NSView()
        v.wantsLayer = true
        p.contentView = v
        v.layer?.addSublayer(shape)
        return p
    }
}
