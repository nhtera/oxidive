// Draws the Oxidive app icon (a dark tile, a teal target ring and a white
// pointer) and writes assets/Oxidive.icns. Run: swift scripts/make_icon.swift
import AppKit

func render(_ size: CGFloat) -> NSBitmapImageRep {
    let rep = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: Int(size), pixelsHigh: Int(size), bitsPerSample: 8,
                               samplesPerPixel: 4, hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)!
    NSGraphicsContext.saveGraphicsState()
    NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: rep)
    let s = size
    let tile = NSBezierPath(roundedRect: NSRect(x: s * 0.1, y: s * 0.1, width: s * 0.8, height: s * 0.8), xRadius: s * 0.18, yRadius: s * 0.18)
    NSGradient(starting: NSColor(white: 0.16, alpha: 1), ending: NSColor(white: 0.06, alpha: 1))!.draw(in: tile, angle: -90)
    let teal = NSColor(red: 0.18, green: 0.80, blue: 0.74, alpha: 1)
    teal.setStroke()
    let ring = NSBezierPath(ovalIn: NSRect(x: s * 0.27, y: s * 0.33, width: s * 0.40, height: s * 0.40))
    ring.lineWidth = s * 0.045
    ring.stroke()
    teal.withAlphaComponent(0.35).setStroke()
    let glow = NSBezierPath(ovalIn: NSRect(x: s * 0.21, y: s * 0.27, width: s * 0.52, height: s * 0.52))
    glow.lineWidth = s * 0.02
    glow.stroke()
    if let arrow = NSImage(systemSymbolName: "cursorarrow", accessibilityDescription: nil)?
        .withSymbolConfiguration(.init(pointSize: s * 0.30, weight: .bold)) {
        let tinted = NSImage(size: arrow.size, flipped: false) { r in
            arrow.draw(in: r)
            NSColor.white.set()
            r.fill(using: .sourceAtop)
            return true
        }
        tinted.draw(in: NSRect(x: s * 0.47, y: s * 0.18, width: s * 0.26, height: s * 0.30 * arrow.size.height / arrow.size.width * 1.0))
    }
    NSGraphicsContext.restoreGraphicsState()
    return rep
}

let root = URL(fileURLWithPath: CommandLine.arguments.count > 1 ? CommandLine.arguments[1] : ".")
let set = root.appendingPathComponent("Oxidive.iconset")
try? FileManager.default.removeItem(at: set)
try FileManager.default.createDirectory(at: set, withIntermediateDirectories: true)
for (name, px) in [("16x16", 16), ("16x16@2x", 32), ("32x32", 32), ("32x32@2x", 64), ("128x128", 128), ("128x128@2x", 256),
                   ("256x256", 256), ("256x256@2x", 512), ("512x512", 512), ("512x512@2x", 1024)] {
    let data = render(CGFloat(px)).representation(using: .png, properties: [:])!
    try data.write(to: set.appendingPathComponent("icon_\(name).png"))
}
print(set.path)
