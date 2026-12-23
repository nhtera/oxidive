import CoreGraphics
import CoreText
import CoreVideo
import Foundation
import Gateway
import ImageIO
import OxidiveLink

/// A drawn desktop, 640 x 400 units from the top left. Nothing here reads
/// the real screen.
final class FakeScreen {
    enum App { case files, mail, settings, login, locked }
    struct Scene: Equatable {
        var app = App.files
        var dark = false, attached = false, asking = false
        /// In units; nil hides it.
        var pointer: CGPoint? = CGPoint(x: 320, y: 200)
        var ring = false
        /// What a phone did last, never what it typed.
        var note = ""
        /// Changes by itself, for measurements.
        var tick = 0
        var vi = true
    }
    /// The Send button in the mail window.
    static let send = CGRect(x: 466, y: 48, width: 60, height: 24)

    static func area(_ r: CGRect) -> Area { Area(x: r.minX / 640, y: r.minY / 400, w: r.width / 640, h: r.height / 400) }

    private let ctx: CGContext

    /// Of 640 x 400: 2.5 is what whole pictures have, 5 what the display has.
    init(scale: CGFloat = 2.5) {
        let (w, h) = (Int(640 * scale), Int(400 * scale))
        ctx = CGContext(data: nil, width: w, height: h, bitsPerComponent: 8, bytesPerRow: 0, space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue)!
        ctx.translateBy(x: 0, y: CGFloat(h))
        ctx.scaleBy(x: scale, y: -scale)
    }

    func jpeg(_ s: Scene, _ grade: Grade = Grade()) -> Data {
        paint(s)
        let out = NSMutableData()
        let dst = CGImageDestinationCreateWithData(out, "public.jpeg" as CFString, 1, nil)!
        CGImageDestinationAddImage(dst, shrunk(ctx.makeImage()!, grade.scale), [kCGImageDestinationLossyCompressionQuality: grade.jpeg] as CFDictionary)
        CGImageDestinationFinalize(dst)
        return out as Data
    }

    /// Cut from what is on the screen now, at most 1600 wide.
    func part(_ s: Scene, _ a: Area, _ grade: Grade, most: Int) -> Data? {
        paint(s)
        let i = ctx.makeImage()!, w = Double(i.width), h = Double(i.height)
        let c = i.cropping(to: CGRect(x: a.x * w, y: a.y * h, width: a.w * w, height: a.h * h).integral)!
        let full = Double(c.width)
        return grade.fitting(min(full, 1600 * grade.scale), whole: 1600 * grade.scale * a.w, most: most) { width, jpeg in
            let out = NSMutableData()
            let dst = CGImageDestinationCreateWithData(out, "public.jpeg" as CFString, 1, nil)!
            CGImageDestinationAddImage(dst, shrunk(c, width / full), [kCGImageDestinationLossyCompressionQuality: jpeg] as CFDictionary)
            CGImageDestinationFinalize(dst)
            return out as Data
        }
    }

    func thumb(_ s: Scene) -> Data {
        paint(s)
        let out = NSMutableData()
        let dst = CGImageDestinationCreateWithData(out, "public.jpeg" as CFString, 1, nil)!
        CGImageDestinationAddImage(dst, shrunk(ctx.makeImage()!, 0.2), [kCGImageDestinationLossyCompressionQuality: 0.6] as CFDictionary)
        CGImageDestinationFinalize(dst)
        return out as Data
    }

    func pixels(_ s: Scene, _ grade: Grade) -> CVPixelBuffer? {
        paint(s)
        let i = ctx.makeImage()!, w = Int(1600 * grade.scale) / 2 * 2, h = Int(1000 * grade.scale) / 2 * 2
        var p: CVPixelBuffer?
        CVPixelBufferCreate(nil, w, h, kCVPixelFormatType_32BGRA, [kCVPixelBufferIOSurfacePropertiesKey: [:]] as CFDictionary, &p)
        guard let p, CVPixelBufferLockBaseAddress(p, []) == kCVReturnSuccess else { return nil }
        defer { CVPixelBufferUnlockBaseAddress(p, []) }
        guard let c = CGContext(data: CVPixelBufferGetBaseAddress(p), width: w, height: h, bitsPerComponent: 8, bytesPerRow: CVPixelBufferGetBytesPerRow(p), space: i.colorSpace!,
                                bitmapInfo: CGImageAlphaInfo.noneSkipFirst.rawValue | CGBitmapInfo.byteOrder32Little.rawValue) else { return nil }
        c.interpolationQuality = .high
        c.draw(i, in: CGRect(x: 0, y: 0, width: w, height: h))
        return p
    }

    private func paint(_ s: Scene) {
        let d = s.dark, ink = d ? 0xF0F3F4 : 0x1B2226, sub = d ? 0xA9B3BA : 0x56626A, side = d ? 0x1D2225 : 0xEDF0F2, line = d ? 0x3B4348 : 0xD8DEE2
        let desk = d ? 0x122B33 : 0x7FAFB8, desk2 = d ? 0x1A3A44 : 0x93BFC6, win = d ? 0x262B2F : 0xFFFFFF
        func t(_ vi: String, _ en: String) -> String { s.vi ? vi : en }
        box(0, 0, 640, 400, desk)
        dot(560, 360, 230, desk2); dot(560, 360, 130, desk)
        box(0, 0, 640, 18, d ? 0x1B2023 : 0xE9EFF0)
        text(["Finder", "Mail", t("Cài đặt hệ thống", "System Settings"), "Chrome", t("Đã khoá", "Locked")][[App.files, .mail, .settings, .login, .locked].firstIndex(of: s.app)!], 10, 14, 13, ink, bold: true)
        text(t("Màn hình thử", "Test screen"), 10, 600, 13, ink, align: 1)
        func lights(_ x: CGFloat, _ y: CGFloat) { dot(x, y, 4, 0xE5695E); dot(x + 13, y, 4, 0xE9B64B); dot(x + 26, y, 4, 0x5DBB63) }
        switch s.app {
        case .files:
            box(70, 46, 430, 270, win, 10); box(70, 46, 110, 270, side, 10); lights(85, 61)
            text(t("Báo giá", "Quotes"), 13, 196, 66, ink, bold: true)
            for (i, n) in [t("Gần đây", "Recents"), t("Tài liệu", "Documents"), t("Tải về", "Downloads")].enumerated() { text(n, 11, 86, 96 + CGFloat(i) * 22, sub) }
            box(188, 84, 304, 26, 0x1C7F76, 5)
            for (i, (n, w)) in [("Bao-gia-T12.pdf", t("Hôm nay", "Today")), ("Bao-gia-T11.pdf", "28/11"), ("Bao-gia-T10.pdf", "30/10")].enumerated() {
                let y = 101 + CGFloat(i) * 28
                text(n, 12, 200, y, i == 0 ? 0xFFFFFF : ink); text(w, 11, 482, y, i == 0 ? 0xFFFFFF : sub, align: 1)
            }
        case .mail:
            box(110, 40, 430, 300, win, 10); lights(126, 56)
            text(t("Thư mới", "New Message"), 12, 170, 60, ink, bold: true)
            let b = Self.send
            box(b.minX, b.minY, b.width, b.height, 0x1D6FD8, 6); text(t("Gửi", "Send"), 12, b.midX, 64, 0xFFFFFF, bold: true, align: 0.5)
            text(t("Đến:", "To:"), 12, 130, 98, sub); text("Lan Phạm", 12, 180, 98, ink, bold: true); box(130, 108, 390, 1, line)
            text(t("Chủ đề:", "Subject:"), 12, 130, 128, sub); text(t("Báo giá tháng 12", "December quote"), 12, 180, 128, ink, bold: true); box(130, 138, 390, 1, line)
            text(t("Chào chị Lan,", "Hi Lan,"), 12, 130, 164, ink)
            text(t("Em gửi chị báo giá mới nhất ở file đính kèm.", "Here is the latest quote, attached."), 12, 130, 184, ink)
            if s.attached { box(130, 206, 170, 40, side, 7); box(140, 214, 19, 24, 0xD9584C, 2); text("Bao-gia-T12.pdf", 12, 168, 231, ink, bold: true) }
        case .settings:
            box(90, 44, 450, 280, win, 10); box(90, 44, 130, 280, side, 10); lights(106, 60)
            text(t("Chung", "General"), 12, 108, 100, ink); box(98, 110, 114, 24, 0x1C7F76, 6); text(t("Giao diện", "Appearance"), 12, 108, 126, 0xFFFFFF, bold: true); text(t("Âm thanh", "Sound"), 12, 108, 152, ink)
            text(t("Giao diện", "Appearance"), 16, 240, 74, ink, bold: true)
            box(237, 93, 126, 84, d ? 0x7C868D : 0x1C9C90, 10); box(240, 96, 120, 78, 0xEEF0F1, 8); box(258, 112, 62, 40, 0xFFFFFF, 4); text(t("Sáng", "Light"), 12, 300, 194, ink, align: 0.5)
            box(381, 93, 126, 84, d ? 0x3DD6C6 : 0x8B959C, 10); box(384, 96, 120, 78, 0x22272B, 8); box(402, 112, 62, 40, 0x394046, 4); text(t("Tối", "Dark"), 12, 444, 194, ink, align: 0.5)
        case .locked:
            box(0, 0, 640, 400, 0x122B33); dot(320, 160, 34, 0x8B959C); dot(320, 150, 13, 0x22272B); box(300, 166, 40, 16, 0x22272B, 8)
            text("An", 15, 320, 222, 0xF0F3F4, bold: true, align: 0.5)
            box(230, 240, 180, 30, 0x3B4348, 15); text(t("Nhập mật khẩu", "Enter Password"), 12, 320, 260, 0xA9B3BA, align: 0.5)
        case .login:
            box(80, 40, 480, 300, win, 10); box(80, 40, 480, 36, side, 10); lights(96, 58)
            box(180, 48, 280, 20, win, 6); text("ngan-hang.example", 11, 320, 62, sub, align: 0.5)
            text(t("Đăng nhập", "Sign in"), 18, 320, 126, ink, bold: true, align: 0.5)
            box(220, 146, 200, 32, line, 6); box(221, 147, 198, 30, win, 5); text("an", 12, 232, 166, ink)
            box(218, 188, 204, 36, 0xF2B14C, 7); box(221, 191, 198, 30, win, 5); text(t("Mật khẩu", "Password"), 12, 232, 210, sub)
            box(220, 238, 200, 34, 0x1D6FD8, 6); text(t("Tiếp tục", "Continue"), 13, 320, 260, 0xFFFFFF, bold: true, align: 0.5)
        }
        if !s.note.isEmpty { box(20, 368, 220, 22, 0x101214, 6); text(s.note, 11, 30, 383, 0xF2F4F5) }
        if s.tick > 0 { text("\(s.tick)", 11, 620, 390, ink, align: 1); dot(320 + 200 * cos(CGFloat(s.tick) / 9), 350, 6, 0xF2F4F5) }
        if let p = s.pointer {
            if s.ring { ctx.setStrokeColor(color(s.asking ? 0xF2B14C : 0x3DD6C6)); ctx.setLineWidth(3); ctx.strokeEllipse(in: CGRect(x: p.x - 20, y: p.y - 20, width: 40, height: 40)) }
            let path = CGMutablePath()
            path.addLines(between: [(0, 0), (0, 14), (3.8, 10.8), (6.4, 16.5), (8.9, 15.3), (6.4, 9.9), (10.8, 9.5)].map { CGPoint(x: p.x + $0.0, y: p.y + $0.1) })
            path.closeSubpath()
            ctx.addPath(path); ctx.setFillColor(color(0x111111)); ctx.setStrokeColor(color(0xFFFFFF)); ctx.setLineWidth(1); ctx.drawPath(using: .fillStroke)
        }
    }

    private func shrunk(_ i: CGImage, _ by: Double) -> CGImage {
        guard by < 1, let c = CGContext(data: nil, width: Int(Double(i.width) * by), height: Int(Double(i.height) * by), bitsPerComponent: 8, bytesPerRow: 0, space: i.colorSpace!, bitmapInfo: i.bitmapInfo.rawValue) else { return i }
        c.interpolationQuality = .high
        c.draw(i, in: CGRect(x: 0, y: 0, width: c.width, height: c.height))
        return c.makeImage() ?? i
    }

    private func color(_ hex: Int) -> CGColor {
        CGColor(srgbRed: CGFloat(hex >> 16 & 255) / 255, green: CGFloat(hex >> 8 & 255) / 255, blue: CGFloat(hex & 255) / 255, alpha: 1)
    }
    private func box(_ x: CGFloat, _ y: CGFloat, _ w: CGFloat, _ h: CGFloat, _ c: Int, _ r: CGFloat = 0) {
        ctx.setFillColor(color(c))
        ctx.addPath(CGPath(roundedRect: CGRect(x: x, y: y, width: w, height: h), cornerWidth: min(r, h / 2), cornerHeight: min(r, h / 2), transform: nil))
        ctx.fillPath()
    }
    private func dot(_ x: CGFloat, _ y: CGFloat, _ r: CGFloat, _ c: Int) {
        ctx.setFillColor(color(c)); ctx.fillEllipse(in: CGRect(x: x - r, y: y - r, width: 2 * r, height: 2 * r))
    }
    private func text(_ s: String, _ size: CGFloat, _ x: CGFloat, _ y: CGFloat, _ c: Int, bold: Bool = false, align: CGFloat = 0) {
        let a = [kCTFontAttributeName: CTFontCreateUIFontForLanguage(bold ? .emphasizedSystem : .system, size, nil)!, kCTForegroundColorAttributeName: color(c)] as CFDictionary
        let l = CTLineCreateWithAttributedString(CFAttributedStringCreate(nil, s as CFString, a))
        ctx.textMatrix = CGAffineTransform(scaleX: 1, y: -1)
        ctx.textPosition = CGPoint(x: x - align * CTLineGetTypographicBounds(l, nil, nil, nil), y: y)
        CTLineDraw(l, ctx)
    }
}

/// A humming "voice", PCM16 mono 24 kHz. It never falls quite silent, so the
/// moment playback stops can be measured.
enum FakeVoice {
    static let rate = 24000.0

    static func chunk(from start: Int, samples: Int) -> Data {
        var out = Data(capacity: samples * 2)
        for i in start..<(start + samples) {
            let t = Double(i) / rate
            let syllable = 0.25 + 0.75 * pow(sin(.pi * t * 3.2), 2)
            let pitch = 2 * Double.pi * (150 * t + 3 * sin(t * 2.1))
            let v = (sin(pitch) + 0.5 * sin(2 * pitch) + 0.3 * sin(5 * pitch)) / 1.8 * syllable * 0.5
            withUnsafeBytes(of: Int16(v * 32767).littleEndian) { out.append(contentsOf: $0) }
        }
        return out
    }
}
