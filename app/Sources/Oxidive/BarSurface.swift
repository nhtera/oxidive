import AppKit
import SwiftUI

/// The blur of what is behind the bar. An AppKit view, because a SwiftUI
/// material in a clear panel blurs only the panel itself. The mask image
/// rounds the blur; a layer mask does not cut a behind-window blur cleanly.
private struct Blur: NSViewRepresentable {
    var radius: CGFloat

    func makeNSView(context: Context) -> NSVisualEffectView {
        let v = NSVisualEffectView()
        v.material = .hudWindow
        v.blendingMode = .behindWindow
        // The panel is never the active app's window; without this the blur
        // goes flat grey.
        v.state = .active
        v.appearance = NSAppearance(named: .darkAqua)
        v.maskImage = Self.mask(radius)
        return v
    }

    func updateNSView(_ v: NSVisualEffectView, context: Context) {
        if v.maskImage?.capInsets.left != radius { v.maskImage = Self.mask(radius) }
    }

    private static func mask(_ r: CGFloat) -> NSImage {
        let side = r * 2 + 1
        let image = NSImage(size: NSSize(width: side, height: side), flipped: false) { rect in
            NSColor.black.setFill()
            NSBezierPath(roundedRect: rect, xRadius: r, yRadius: r).fill()
            return true
        }
        image.capInsets = NSEdgeInsets(top: r, left: r, bottom: r, right: r)
        image.resizingMode = .stretch
        return image
    }
}

extension View {
    /// Dark glass with a light top edge and a soft shadow. `edge` replaces the
    /// neutral outline where a state has a colour. The tint keeps white text
    /// readable over a white page.
    func barGlass(radius: CGFloat, edge: Color? = nil) -> some View {
        modifier(BarGlass(radius: radius, edge: edge))
    }

    /// The black body that hangs from the camera housing.
    func hangs(radius: CGFloat) -> some View {
        background { HangShape(radius: radius).fill(.black).shadow(color: .black.opacity(0.35), radius: 8, y: 3) }
            .background(GeometryReader { g in Color.clear.preference(key: DrawnPieces.self, value: [g.frame(in: .global)]) })
    }
}

private struct InHangingBar: EnvironmentKey { static let defaultValue = false }

extension EnvironmentValues {
    /// Inside the black body: pieces are plain there, not glass of their own,
    /// whose blur would show the desktop through the black.
    var inHangingBar: Bool {
        get { self[InHangingBar.self] }
        set { self[InHangingBar.self] = newValue }
    }
}

private struct BarGlass: ViewModifier {
    var radius: CGFloat
    var edge: Color?
    @Environment(\.inHangingBar) private var hanging

    func body(content: Content) -> some View {
        let shape = RoundedRectangle(cornerRadius: radius, style: .circular)
        let neutral = LinearGradient(colors: [.white.opacity(0.24), .white.opacity(0.07)], startPoint: .top, endPoint: .bottom)
        content.background {
            if hanging {
                shape.fill(Color.white.opacity(0.09))
            } else {
                ZStack {
                    shape.fill(Color.black.opacity(0.35)).shadow(color: .black.opacity(0.35), radius: 9, y: 4)
                    Blur(radius: radius)
                    shape.fill(Color(white: 0.07).opacity(0.62))
                }
            }
        }
        .overlay {
            if !hanging || edge != nil {
                shape.strokeBorder(edge.map { AnyShapeStyle($0.opacity(0.7)) } ?? AnyShapeStyle(neutral), lineWidth: edge == nil ? 0.75 : 1)
                    .allowsHitTesting(false)
            }
        }
        .background(GeometryReader { g in Color.clear.preference(key: DrawnPieces.self, value: [g.frame(in: .global)]) })
    }
}

/// Flat at the edge of the screen, into which it curves on both sides, and
/// round below.
struct HangShape: Shape {
    var radius: CGFloat
    static let ear: CGFloat = 7

    func path(in r: CGRect) -> Path {
        let e = Self.ear, c = min(radius, r.height / 2)
        var p = Path()
        p.move(to: CGPoint(x: r.minX - e, y: r.minY))
        p.addQuadCurve(to: CGPoint(x: r.minX, y: r.minY + e), control: CGPoint(x: r.minX, y: r.minY))
        p.addLine(to: CGPoint(x: r.minX, y: r.maxY - c))
        p.addArc(tangent1End: CGPoint(x: r.minX, y: r.maxY), tangent2End: CGPoint(x: r.minX + c, y: r.maxY), radius: c)
        p.addLine(to: CGPoint(x: r.maxX - c, y: r.maxY))
        p.addArc(tangent1End: CGPoint(x: r.maxX, y: r.maxY), tangent2End: CGPoint(x: r.maxX, y: r.maxY - c), radius: c)
        p.addLine(to: CGPoint(x: r.maxX, y: r.minY + e))
        p.addQuadCurve(to: CGPoint(x: r.maxX + e, y: r.minY), control: CGPoint(x: r.maxX, y: r.minY))
        p.closeSubpath()
        return p
    }
}

/// Keeps the hanging bar at the upper edge of its window. The content changes
/// a moment before the window takes its new size; in the middle of the old one
/// it would hang below the edge of the screen for that moment.
struct BarPin: Layout {
    var hung: Bool
    /// The height the window is measured with: it gets the content's own.
    static let measuring: CGFloat = 2000

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        guard let bar = subviews.first else { return .zero }
        let size = bar.sizeThatFits(offer(proposal))
        guard hung, let height = proposal.height, height > 0, height < Self.measuring else { return size }
        return CGSize(width: size.width, height: height)
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        subviews.first?.place(at: CGPoint(x: bounds.midX, y: hung ? bounds.minY : bounds.midY), anchor: hung ? .top : .center, proposal: offer(proposal))
    }

    private func offer(_ p: ProposedViewSize) -> ProposedViewSize {
        hung ? ProposedViewSize(width: p.width, height: Self.measuring) : p
    }
}

/// Every piece of glass as it is drawn, in its window, from the top left. The
/// room between and beside them belongs to the apps below.
struct DrawnPieces: PreferenceKey {
    static let defaultValue: [CGRect] = []
    static func reduce(value: inout [CGRect], nextValue: () -> [CGRect]) { value += nextValue() }

    /// The pieces on the screen, counted from its top left as the core does,
    /// each with a little room around it. Not measured yet: the whole window.
    static func onScreen(_ pieces: [CGRect], window: NSRect, screenHeight: CGFloat) -> [CGRect] {
        guard window.width > 0, window.height > 0 else { return [] }
        let whole = CGRect(x: window.minX, y: screenHeight - window.maxY, width: window.width, height: window.height)
        let drawn = pieces.filter { !$0.isEmpty }.map { $0.offsetBy(dx: whole.minX, dy: whole.minY).insetBy(dx: -4, dy: -4) }
        return drawn.isEmpty ? [whole] : drawn
    }
}

/// A round icon button that answers the pointer.
struct BarButton: View {
    var icon: String
    var label: String
    var size: CGFloat = 26
    var glyph: CGFloat = 11
    var tint: Color = .white.opacity(0.8)
    /// Always filled with this colour, not only under the pointer.
    var fill: Color?
    var action: () -> Void
    @State private var hover = false

    var body: some View {
        Button(action: action) {
            Image(systemName: icon).font(.system(size: glyph, weight: .semibold)).foregroundStyle(tint)
                .frame(width: size, height: size)
                .background(Circle().fill(fill ?? .white.opacity(hover ? 0.14 : 0)))
                .brightness(fill != nil && hover ? 0.08 : 0)
                .contentShape(Circle())
        }
        .buttonStyle(.plain)
        .onHover { hover = $0 }
        .animation(.easeOut(duration: 0.12), value: hover)
        .help(label)
        .accessibilityLabel(label)
    }
}

/// Oxidive's own mark as the state light: the logo's open ring and pointer.
/// Shape changes with the state as well as colour: the ring swells with the
/// voice, turns while working, and holds a sign when it waits or has ended.
struct BarMark: View {
    enum Look: Equatable { case idle, listening, busy, holding, paused, unheard, done, trouble }
    var look: Look
    var scale: CGFloat = 1
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    init(look: Look) { self.look = look }

    init(phase: Store.Phase, voice: Store.VoiceState, ok: Bool, scale: CGFloat = 1) {
        self.scale = scale
        switch (voice, phase) {
        case (_, .holding): look = .holding
        case (.listening, _): look = .listening
        case (.recognising, _): look = .busy
        case (.notHeard, _): look = .unheard
        case (_, .listening): look = .listening
        case (_, .paused): look = .paused
        case (_, .done): look = ok ? .done : .trouble
        case (_, .idle): look = .idle
        default: look = .busy
        }
    }

    var body: some View {
        ZStack {
            switch look {
            case .listening: MarkRing(move: .voice, scale: scale).transition(.opacity)
            case .busy where !reduceMotion: MarkRing(move: .turn, scale: scale).transition(.opacity)
            default: ring.scaleEffect(scale).transition(.opacity)
            }
            sign.scaleEffect(scale)
        }
        .frame(width: 24, height: 24)
        .animation(.easeOut(duration: 0.18), value: look)
        .accessibilityElement()
        .accessibilityLabel(L(name))
    }

    private var ring: some View {
        let open: Bool = look == .idle || look == .listening || look == .busy
        return Circle().trim(from: 0, to: open ? 0.80 : 1)
            .stroke(color, style: StrokeStyle(lineWidth: open ? 3 : 1.6, lineCap: .round))
            .frame(width: open ? 14 : 19, height: open ? 14 : 19)
            // The gap sits at the lower right, where the pointer is.
            .rotationEffect(.degrees(81))
    }

    @ViewBuilder private var sign: some View {
        switch look {
        case .idle, .listening:
            Image(systemName: "cursorarrow").font(.system(size: 9, weight: .black)).foregroundStyle(Theme.amber).offset(x: 6, y: 6)
        case .busy: EmptyView()
        case .holding: symbol("hand.raised.fill")
        case .paused: symbol("pause.fill")
        case .unheard: symbol("questionmark")
        case .done: symbol("checkmark")
        case .trouble: symbol("exclamationmark")
        }
    }

    private func symbol(_ name: String) -> some View {
        Image(systemName: name).font(.system(size: 9, weight: .bold)).foregroundStyle(color)
            .transition(.scale(scale: 0.4).combined(with: .opacity))
    }

    private var color: Color {
        switch look {
        case .idle: return Color(white: 0.78)
        case .listening, .busy, .done: return Theme.teal
        case .holding, .unheard, .trouble: return Theme.amber
        case .paused: return Color(white: 0.6)
        }
    }

    private var name: String {
        switch look {
        case .idle: return "Ready"
        case .listening: return "Listening"
        case .busy: return "Working"
        case .holding: return "Waiting for you"
        case .paused: return "Paused"
        case .unheard: return "Not heard"
        case .done: return "Done"
        case .trouble: return "Ended early"
        }
    }
}
