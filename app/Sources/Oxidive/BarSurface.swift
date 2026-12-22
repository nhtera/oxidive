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

    func updateNSView(_ v: NSVisualEffectView, context: Context) {}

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
        let shape = RoundedRectangle(cornerRadius: radius, style: .circular)
        let neutral = LinearGradient(colors: [.white.opacity(0.24), .white.opacity(0.07)], startPoint: .top, endPoint: .bottom)
        return background {
            ZStack {
                shape.fill(Color.black.opacity(0.35)).shadow(color: .black.opacity(0.35), radius: 9, y: 4)
                Blur(radius: radius)
                shape.fill(Color(white: 0.07).opacity(0.62))
            }
        }
        .overlay {
            shape.strokeBorder(edge.map { AnyShapeStyle($0.opacity(0.7)) } ?? AnyShapeStyle(neutral), lineWidth: edge == nil ? 0.75 : 1)
                .allowsHitTesting(false)
        }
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
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    init(look: Look) { self.look = look }

    init(phase: Store.Phase, voice: Store.VoiceState, ok: Bool) {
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
        TimelineView(.animation(minimumInterval: VoiceMeter.frame, paused: look != .listening && (look != .busy || reduceMotion))) { timeline in
            let now = timeline.date.timeIntervalSinceReferenceDate
            let level = look == .listening ? VoiceMeter.shared.drawn(at: now) : 0
            ZStack {
                Circle().fill(color.opacity(0.10 + 0.25 * level)).frame(width: 22, height: 22).scaleEffect(1 + 0.45 * level)
                    .opacity(look == .listening ? 1 : 0)
                ring(turn: look == .busy && !reduceMotion ? now.truncatingRemainder(dividingBy: 1.1) / 1.1 * 360 : 0)
                    .scaleEffect(1 + 0.14 * level)
                sign
            }
        }
        .frame(width: 24, height: 24)
        .animation(.easeOut(duration: 0.18), value: look)
        .accessibilityElement()
        .accessibilityLabel(L(name))
    }

    private func ring(turn: Double) -> some View {
        let open: Bool = look == .idle || look == .listening || look == .busy
        return Circle().trim(from: 0, to: open ? 0.80 : 1)
            .stroke(color, style: StrokeStyle(lineWidth: open ? 3 : 1.6, lineCap: .round))
            .frame(width: open ? 14 : 19, height: open ? 14 : 19)
            // The gap sits at the lower right, where the pointer is.
            .rotationEffect(.degrees(81 + turn))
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
