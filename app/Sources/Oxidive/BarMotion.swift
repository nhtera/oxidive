import AppKit
import SwiftUI

/// What moves on the bar, as Core Animation layers. SwiftUI drew the same
/// shapes anew 30 times a second, each time with its own layout pass; a layer
/// only gets a new height or opacity, and the turning ring needs nothing from
/// the app at all.

/// One clock for everything that follows the voice. It runs only while such a
/// view is in a window.
@MainActor
final class VoiceClock {
    static let shared = VoiceClock()
    private let views = NSHashTable<VoiceDrawn>.weakObjects()
    private var timer: Timer?
    private var odd = false

    func add(_ v: VoiceDrawn) {
        views.add(v)
        guard timer == nil else { return }
        let t = Timer(timeInterval: VoiceMeter.frame, repeats: true) { _ in
            MainActor.assumeIsolated { VoiceClock.shared.tick() }
        }
        t.tolerance = VoiceMeter.frame / 5
        // Also while the bar is dragged.
        RunLoop.main.add(t, forMode: .common)
        timer = t
    }

    func remove(_ v: VoiceDrawn) {
        views.remove(v)
        stopIfAlone()
    }

    private func stopIfAlone() {
        guard views.allObjects.isEmpty else { return }
        timer?.invalidate()
        timer = nil
    }

    private func tick() {
        let now = Date().timeIntervalSinceReferenceDate
        // In silence only the slow breath is left: half the pictures do.
        odd.toggle()
        if odd && now - VoiceMeter.shared.lastSound > 1 { return }
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        for v in views.allObjects where v.window?.isVisible == true { v.show(at: now) }
        CATransaction.commit()
        stopIfAlone()
    }
}

/// A view the voice clock draws. Clicks go through to the bar.
@MainActor
class VoiceDrawn: NSView {
    override init(frame: NSRect) {
        super.init(frame: frame)
        wantsLayer = true
    }

    @available(*, unavailable) required init?(coder: NSCoder) { fatalError() }

    override func hitTest(_ point: NSPoint) -> NSView? { nil }

    override func viewDidMoveToWindow() {
        super.viewDidMoveToWindow()
        if window != nil { VoiceClock.shared.add(self) } else { VoiceClock.shared.remove(self) }
        rescale()
    }

    override func viewDidChangeBackingProperties() {
        super.viewDidChangeBackingProperties()
        rescale()
    }

    override func layout() {
        super.layout()
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        arrange()
        show(at: Date().timeIntervalSinceReferenceDate)
        CATransaction.commit()
    }

    /// Curves are drawn for the screen's own pixels.
    private func rescale() {
        let scale = window?.backingScaleFactor ?? 2
        layer?.sublayers?.forEach { $0.contentsScale = scale }
    }

    /// Place the layers for the current size.
    func arrange() {}
    /// Set what changes with the voice.
    func show(at now: TimeInterval) {}
}

// MARK: the wave

/// Bars that open from the middle with the voice: the newest sound is in the
/// centre and runs outwards. In silence they breathe, so an open microphone
/// never looks like a frozen one.
struct VoiceWave: View {
    /// Odd, so there is a middle bar.
    var bars = 23
    var height: CGFloat = 22
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    static let pitch: CGFloat = 4.5
    static let barWidth: CGFloat = 2.5

    var body: some View {
        Wave(bars: bars, still: reduceMotion)
            .frame(width: CGFloat(bars - 1) * Self.pitch + Self.barWidth, height: height)
            .accessibilityHidden(true)
    }

    private struct Wave: NSViewRepresentable {
        var bars: Int
        var still: Bool

        func makeNSView(context: Context) -> WaveView { WaveView(frame: .zero) }

        func updateNSView(_ v: WaveView, context: Context) {
            v.still = still
            v.bars = bars
        }
    }
}

private final class WaveView: VoiceDrawn {
    /// Reduced motion: one level for all bars, no running wave.
    var still = false
    var bars = 0 {
        didSet {
            guard bars != oldValue else { return }
            layer?.sublayers?.forEach { $0.removeFromSuperlayer() }
            for _ in 0..<bars {
                let l = CALayer()
                l.backgroundColor = NSColor(Theme.teal).cgColor
                l.cornerRadius = VoiceWave.barWidth / 2
                layer?.addSublayer(l)
            }
            needsLayout = true
        }
    }

    override func arrange() {
        for (i, l) in (layer?.sublayers ?? []).enumerated() {
            l.position = CGPoint(x: CGFloat(i) * VoiceWave.pitch + VoiceWave.barWidth / 2, y: bounds.midY)
        }
    }

    override func show(at now: TimeInterval) {
        let middle = bars / 2
        for (i, l) in (layer?.sublayers ?? []).enumerated() {
            let away = Double(abs(i - middle))
            let reach = 1 - 0.55 * away / Double(max(middle, 1))
            let level = VoiceMeter.shared.drawn(at: now, ago: still ? 0 : away * 0.045) * reach
            let breath = still ? 0 : 0.8 * (1 + sin(now * 2.6 - away * 0.55))
            let h = min(bounds.height, VoiceWave.barWidth + breath + level * (bounds.height - VoiceWave.barWidth))
            l.bounds = CGRect(x: 0, y: 0, width: VoiceWave.barWidth, height: max(h, 0))
            l.opacity = Float(0.45 + 0.55 * min(1, level * 1.6))
        }
    }
}

// MARK: the outline

/// The bar's outline while it listens: brighter and wider with the voice.
struct VoiceEdge: View {
    var body: some View {
        // The glow needs room around the bar.
        Edge().padding(-EdgeView.room)
            .allowsHitTesting(false)
            .accessibilityHidden(true)
    }

    private struct Edge: NSViewRepresentable {
        func makeNSView(context: Context) -> EdgeView { EdgeView(frame: .zero) }
        func updateNSView(_ v: EdgeView, context: Context) {}
    }
}

private final class EdgeView: VoiceDrawn {
    static let room: CGFloat = 16
    private let glow = CALayer()
    private let line = CALayer()

    override init(frame: NSRect) {
        super.init(frame: frame)
        let teal = NSColor(Theme.teal).cgColor
        glow.shadowColor = teal
        glow.shadowOffset = .zero
        // Circular like the glass under it; the continuous curve leaves the
        // edge at the ends.
        line.cornerCurve = .circular
        line.borderColor = teal
        layer?.addSublayer(glow)
        layer?.addSublayer(line)
    }

    override func arrange() {
        let bar = bounds.insetBy(dx: Self.room, dy: Self.room)
        guard bar.width > 0, bar.height > 0 else { return }
        line.frame = bar
        line.cornerRadius = bar.height / 2
        glow.frame = bar
        // The glow of the line alone, not of the whole bar: the glass inside
        // stays dark.
        let r = bar.height / 2
        let outline = CGPath(roundedRect: CGRect(origin: .zero, size: bar.size).insetBy(dx: 0.8, dy: 0.8), cornerWidth: r - 0.8, cornerHeight: r - 0.8, transform: nil)
        glow.shadowPath = outline.copy(strokingWithWidth: 1.6, lineCap: .butt, lineJoin: .round, miterLimit: 1)
    }

    override func show(at now: TimeInterval) {
        let level = VoiceMeter.shared.drawn(at: now)
        line.borderWidth = 1 + 1.2 * level
        line.opacity = Float(0.45 + 0.5 * level)
        glow.shadowOpacity = Float((0.25 + 0.5 * level) * (0.45 + 0.5 * level))
        // A new radius blurs the glow again; steps of two points are enough.
        let radius = ((3 + 8 * level) / 2).rounded() * 2
        if glow.shadowRadius != radius { glow.shadowRadius = radius }
    }
}

// MARK: the mark

/// The mark's open ring: swelling with the voice, or turning while it works.
struct MarkRing: NSViewRepresentable {
    enum Move { case voice, turn }
    var move: Move
    var scale: CGFloat = 1

    func makeNSView(context: Context) -> NSView {
        move == .voice ? VoiceRingView(scale: scale) : TurnRingView(scale: scale)
    }

    func updateNSView(_ v: NSView, context: Context) {}

    /// The logo's ring with its gap at the lower right, 14 points across.
    fileprivate static func ring() -> CAShapeLayer {
        let l = CAShapeLayer()
        l.bounds = CGRect(x: 0, y: 0, width: 24, height: 24)
        let path = CGMutablePath()
        let start = -81 * CGFloat.pi / 180
        path.addArc(center: CGPoint(x: 12, y: 12), radius: 7, startAngle: start, endAngle: start - 0.8 * 2 * .pi, clockwise: true)
        l.path = path
        l.fillColor = nil
        l.strokeColor = NSColor(Theme.teal).cgColor
        l.lineWidth = 3
        l.lineCap = .round
        return l
    }
}

private final class VoiceRingView: VoiceDrawn {
    private let halo = CALayer()
    private let ring: CAShapeLayer
    private let scale: CGFloat

    init(scale: CGFloat) {
        self.scale = scale
        ring = MarkRing.ring()
        super.init(frame: .zero)
        halo.bounds = CGRect(x: 0, y: 0, width: 22, height: 22)
        halo.cornerRadius = 11
        halo.backgroundColor = NSColor(Theme.teal).cgColor
        layer?.addSublayer(halo)
        layer?.addSublayer(ring)
    }

    override func arrange() {
        halo.position = CGPoint(x: bounds.midX, y: bounds.midY)
        ring.position = halo.position
    }

    override func show(at now: TimeInterval) {
        let level = VoiceMeter.shared.drawn(at: now)
        halo.opacity = Float(0.10 + 0.25 * level)
        let h = scale * (1 + 0.45 * level), r = scale * (1 + 0.14 * level)
        halo.transform = CATransform3DMakeScale(h, h, 1)
        ring.transform = CATransform3DMakeScale(r, r, 1)
    }
}

/// The line under the camera while there is no room for the mark: grey at
/// rest, in the colour of the state during a task, and moving while it works.
struct NotchLine: View {
    var color: Color
    var moving: Bool
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var body: some View {
        Group {
            if moving && !reduceMotion {
                RunningLine(color: color)
            } else {
                Capsule().fill(color)
            }
        }
        .frame(width: 54, height: 2.5)
    }
}

private struct RunningLine: NSViewRepresentable {
    var color: Color
    func makeNSView(context: Context) -> RunningLineView { RunningLineView() }
    func updateNSView(_ v: RunningLineView, context: Context) { v.tint(NSColor(color)) }
}

/// Moved by the window server too.
private final class RunningLineView: NSView {
    private let run = CALayer()

    init() {
        super.init(frame: .zero)
        wantsLayer = true
        layer?.masksToBounds = true
        layer?.addSublayer(run)
    }

    @available(*, unavailable) required init?(coder: NSCoder) { fatalError() }

    override func hitTest(_ point: NSPoint) -> NSView? { nil }

    func tint(_ c: NSColor) {
        layer?.backgroundColor = c.withAlphaComponent(0.3).cgColor
        run.backgroundColor = c.cgColor
    }

    override func layout() {
        super.layout()
        layer?.cornerRadius = bounds.height / 2
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        run.cornerRadius = bounds.height / 2
        run.bounds = CGRect(x: 0, y: 0, width: bounds.width * 0.4, height: bounds.height)
        run.position = CGPoint(x: bounds.midX, y: bounds.midY)
        CATransaction.commit()
        go()
    }

    override func viewDidMoveToWindow() {
        super.viewDidMoveToWindow()
        go()
    }

    private func go() {
        run.removeAnimation(forKey: "run")
        guard window != nil, bounds.width > 0 else { return }
        let a = CABasicAnimation(keyPath: "position.x")
        a.fromValue = bounds.width * 0.2
        a.toValue = bounds.width * 0.8
        a.duration = 0.8
        a.autoreverses = true
        a.repeatCount = .infinity
        a.timingFunction = CAMediaTimingFunction(name: .easeInEaseOut)
        a.isRemovedOnCompletion = false
        run.add(a, forKey: "run")
    }
}

/// Turned by the window server: the app does nothing while it runs.
private final class TurnRingView: NSView {
    private let holder = CALayer()
    private let ring: CAShapeLayer

    init(scale: CGFloat) {
        ring = MarkRing.ring()
        super.init(frame: .zero)
        wantsLayer = true
        holder.bounds = ring.bounds
        holder.transform = CATransform3DMakeScale(scale, scale, 1)
        ring.position = CGPoint(x: 12, y: 12)
        holder.addSublayer(ring)
        layer?.addSublayer(holder)
    }

    @available(*, unavailable) required init?(coder: NSCoder) { fatalError() }

    override func hitTest(_ point: NSPoint) -> NSView? { nil }

    override func layout() {
        super.layout()
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        holder.position = CGPoint(x: bounds.midX, y: bounds.midY)
        CATransaction.commit()
    }

    override func viewDidMoveToWindow() {
        super.viewDidMoveToWindow()
        ring.contentsScale = window?.backingScaleFactor ?? 2
        guard window != nil else { ring.removeAllAnimations(); return }
        guard ring.animation(forKey: "turn") == nil else { return }
        let a = CABasicAnimation(keyPath: "transform.rotation.z")
        a.fromValue = 0
        a.toValue = -2 * Double.pi
        a.duration = 1.1
        a.repeatCount = .infinity
        a.isRemovedOnCompletion = false
        // Every picture blends the glass under it again, so not at the
        // screen's own 120 a second.
        a.preferredFrameRateRange = CAFrameRateRange(minimum: 15, maximum: 30, preferred: 30)
        ring.add(a, forKey: "turn")
    }
}
