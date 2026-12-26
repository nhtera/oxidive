import AppKit
import SwiftUI

/// The click-through layer: a thin outline on the target with a small
/// caption, and an amber glow around the screen only while Oxidive waits for
/// an answer. The bar or the corner pill says that it is working.
struct OverlayView: View {
    @ObservedObject var store: Store
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var body: some View {
        GeometryReader { _ in
            ZStack(alignment: .topLeading) {
                // At the camera the open bar says it, and the glow would lie over it.
                if store.phase == .holding && store.notch == nil {
                    Rectangle()
                        .strokeBorder(Theme.color(store.phase).opacity(0.55), lineWidth: 3)
                        .blur(radius: 3)
                        .ignoresSafeArea()
                }
                if let aim = store.aim, store.phase.working {
                    target(aim)
                }
                ForEach(store.ink) { ink in
                    InkView(ink: ink)
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        }
        .animation(reduceMotion ? .easeInOut(duration: 0.15) : .easeOut(duration: glide), value: store.aim)
        .animation(.easeInOut(duration: 0.2), value: store.phase)
    }

    private var glide: Double {
        switch Prefs.speed {
        case "fast": return 0.12
        case "deliberate": return 0.6
        default: return 0.2
        }
    }

    @ViewBuilder
    private func target(_ aim: Store.Aim) -> some View {
        let color = store.phase == .holding ? Theme.amber : Theme.teal
        // An outline around most of the screen points at nothing.
        let hasRect = aim.rect.width > 0 && aim.rect.height > 0 && !Self.vast(aim.rect)
        if hasRect {
            // A thin, softly glowing outline; no second cursor next to the
            // real one.
            RoundedRectangle(cornerRadius: 7, style: .continuous)
                .fill(color.opacity(0.08))
                .overlay(RoundedRectangle(cornerRadius: 7, style: .continuous).stroke(color, lineWidth: 1.5))
                .shadow(color: color.opacity(0.6), radius: 6)
                .frame(width: aim.rect.width + 8, height: aim.rect.height + 8)
                .position(x: aim.rect.midX, y: aim.rect.midY)
        }
        // Without a target the caption only repeats the bar; in Guide mode it
        // is the instruction.
        if hasRect || store.mode == .guide {
            Chip(text: aim.caption, accent: color)
                .position(hasRect ? Chip.place(near: aim.rect.insetBy(dx: -4, dy: -4), text: aim.caption) : CGPoint(x: 180, y: 48))
        }
    }

    /// A page, a scroll area or a window, not a control.
    static func vast(_ r: CGRect, on screen: CGSize? = nil) -> Bool {
        let s = screen ?? NSScreen.main?.frame.size ?? CGSize(width: 1440, height: 900)
        return r.width * r.height > s.width * s.height * 0.25
    }
}

/// A small caption on frosted glass, placed beside its target without
/// covering it, inside the screen and clear of the menu bar and the bar.
struct Chip: View {
    var text: String
    var accent: Color

    var body: some View {
        HStack(spacing: 5) {
            Circle().fill(accent).frame(width: 5, height: 5)
            Text(text)
                .font(.system(size: 11, weight: .medium))
                .foregroundStyle(.white.opacity(0.92))
                .lineLimit(1)
        }
        .padding(.horizontal, 8).padding(.vertical, 3)
        .background(.ultraThinMaterial, in: Capsule())
        .environment(\.colorScheme, .dark)
        .overlay(Capsule().stroke(.white.opacity(0.12), lineWidth: 0.5))
        .shadow(color: .black.opacity(0.35), radius: 8, y: 2)
        .fixedSize()
    }

    /// Beside the target (right, else left) so it covers neither the target
    /// nor the rows around it; above or below only for wide targets. Kept on
    /// screen, under the menu bar and above the command bar.
    static func place(near r: CGRect, text: String) -> CGPoint {
        let screen = NSScreen.main?.frame.size ?? CGSize(width: 1440, height: 900)
        let w = CGFloat(text.count) * 6.2 + 28
        let gap: CGFloat = 12
        let y = min(max(r.midY, 44), screen.height - 150)
        if r.maxX + gap + w < screen.width - 8 && r.width < screen.width * 0.5 {
            return CGPoint(x: r.maxX + gap + w / 2, y: y)
        }
        if r.minX - gap - w > 8 && r.width < screen.width * 0.5 {
            return CGPoint(x: r.minX - gap - w / 2, y: y)
        }
        var below = r.maxY + gap + 12
        if below > screen.height - 150 { below = r.minY - gap - 12 }
        let x = min(max(r.midX, w / 2 + 12), screen.width - w / 2 - 12)
        return CGPoint(x: x, y: min(max(below, 44), screen.height - 150))
    }
}

/// One drawing: a circle around the control, an arrow pointing at it from
/// above and to the left, or a highlight over it, with its note on a chip.
struct InkView: View {
    var ink: Store.Ink

    var body: some View {
        let r = ink.rect
        let color = Theme.amber
        ZStack(alignment: .topLeading) {
            switch ink.shape {
            case "highlight":
                RoundedRectangle(cornerRadius: 8, style: .continuous)
                    .fill(color.opacity(0.10))
                    .overlay(RoundedRectangle(cornerRadius: 8, style: .continuous).stroke(color, lineWidth: 1.5))
                    .shadow(color: color.opacity(0.5), radius: 6)
                    .frame(width: r.width + 12, height: r.height + 12)
                    .position(x: r.midX, y: r.midY)
            case "arrow":
                // Come from the left when there is room, else from the right.
                Arrow(from: arrowStart, to: CGPoint(x: fromLeft ? r.minX + 4 : r.maxX - 4, y: r.minY + 4))
                    .stroke(color, style: StrokeStyle(lineWidth: 2.5, lineCap: .round, lineJoin: .round))
                    .shadow(color: color.opacity(0.5), radius: 4)
            default:
                Ellipse()
                    .stroke(color, lineWidth: 2.5)
                    .shadow(color: color.opacity(0.5), radius: 5)
                    .frame(width: r.width * 1.35 + 24, height: r.height * 1.6 + 24)
                    .position(x: r.midX, y: r.midY)
            }
            if !ink.note.isEmpty {
                Chip(text: ink.note, accent: color)
                    .position(ink.shape == "arrow" ? CGPoint(x: arrowStart.x, y: max(arrowStart.y - 18, 44)) : Chip.place(near: r.insetBy(dx: -8, dy: -12), text: ink.note))
            }
        }
    }

    private var fromLeft: Bool { ink.rect.minX > 220 }
    private var arrowStart: CGPoint {
        let r = ink.rect
        return fromLeft ? CGPoint(x: r.minX - 110, y: max(r.minY - 90, 40)) : CGPoint(x: r.maxX + 110, y: max(r.minY - 90, 40))
    }
}

/// A line with an open arrowhead at `to`.
struct Arrow: Shape {
    var from: CGPoint
    var to: CGPoint

    func path(in _: CGRect) -> Path {
        var p = Path()
        p.move(to: from)
        p.addLine(to: to)
        let angle = atan2(to.y - from.y, to.x - from.x)
        for side in [-1.0, 1.0] {
            let a = angle + .pi - side * .pi / 7
            p.move(to: to)
            p.addLine(to: CGPoint(x: to.x + 18 * cos(a), y: to.y + 18 * sin(a)))
        }
        return p
    }
}
