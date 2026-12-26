import AppKit
import SwiftUI
import XCTest
@testable import Oxidive

final class VoiceMeterTests: XCTestCase {
    func testScaleHearsQuietVoices() {
        XCTAssertEqual(VoiceMeter.scale(0), 0)
        XCTAssertEqual(VoiceMeter.scale(.nan), 0)
        XCTAssertEqual(VoiceMeter.scale(0.003), 0, "room noise is still")
        XCTAssertGreaterThan(VoiceMeter.scale(0.06), VoiceMeter.speech, "the level hands-free takes for speech")
        XCTAssertGreaterThan(VoiceMeter.scale(0.15), 0.6, "AirPods, measured peak")
        XCTAssertEqual(VoiceMeter.scale(1), 1)
    }

    func testRisesFastAndFallsSlowly() {
        let m = VoiceMeter()
        for i in 0..<4 { m.push(0, at: Double(i) * 0.05) }
        m.push(0.5, at: 0.20)
        let up = m.drawn(at: 0.28)
        XCTAssertGreaterThan(up, 0.7)
        m.push(0, at: 0.25)
        let down = m.drawn(at: 0.33)
        XCTAssertLessThan(down, up)
        XCTAssertGreaterThan(down, up * 0.5)
    }

    func testAnEarlierMomentAndAClosedMicrophone() {
        let m = VoiceMeter()
        m.push(0, at: 0)
        m.push(0.5, at: 0.05)
        m.push(0.5, at: 0.10)
        XCTAssertGreaterThan(m.drawn(at: 0.18), m.drawn(at: 0.18, ago: 0.09))
        XCTAssertLessThan(m.drawn(at: 2), 0.01)
        XCTAssertEqual(m.lastSpeech, 0.10)
    }
}

final class LangTests: XCTestCase {
    /// A key written twice in the table compiles, and then stops the app the
    /// first time a text is looked up.
    func testTheVietnameseTableLoads() {
        XCTAssertGreaterThan(Lang.vi.count, 100)
        XCTAssertEqual(Lang.vi["Listening…"], "Đang nghe…")
    }

    /// A translation with another kind of value in it prints garbage or stops
    /// the app.
    func testTranslatedFormatsTakeTheSameValues() throws {
        let spec = try NSRegularExpression(pattern: "%(?:[0-9]+\\$)?[-+0-9.]*(?:l|ll)?[@a-zA-Z%]")
        func specs(_ s: String) -> [String] {
            spec.matches(in: s, range: NSRange(s.startIndex..., in: s)).map { String(s[Range($0.range, in: s)!]) }
        }
        var formats = 0
        for (en, vi) in Lang.vi where en.contains("%d") || en.contains("%@") || en.contains("%.") || vi.contains("%d") || vi.contains("%@") || vi.contains("%.") {
            XCTAssertEqual(specs(en), specs(vi), en)
            formats += 1
        }
        XCTAssertGreaterThanOrEqual(formats, 2)
    }

    func testTheClockTurnsToMinutes() {
        XCTAssertEqual(CommandBarView.clock(4200), "4.2s")
        XCTAssertEqual(CommandBarView.clock(59_900), "59.9s")
        XCTAssertEqual(CommandBarView.clock(124_200), "2:04")
    }

    func testTheResultLineAndCountdownInBothLanguages() {
        defer { UserDefaults.standard.removeObject(forKey: "uiLanguage") }
        func line(_ undo: Int, _ partial: Bool) -> String {
            ReceiptCard(receipt: .init(outcome: "done", summary: "x", looks: 4, actions: 16, secs: 9.14, undoSteps: undo, undoPartial: partial), undo: {}, details: {}, dismiss: {}).caption
        }
        UserDefaults.standard.set("en", forKey: "uiLanguage")
        XCTAssertEqual(line(0, false), "4 looks · 16 actions · 9.1 s · nothing to undo")
        XCTAssertEqual(line(2, true), "4 looks · 16 actions · 9.1 s · Undo covers typing, switches and files only")
        XCTAssertEqual(String(format: L("Going ahead in %d s. Press Cancel to stop it."), 12), "Going ahead in 12 s. Press Cancel to stop it.")
        UserDefaults.standard.set("vi", forKey: "uiLanguage")
        XCTAssertEqual(line(0, false), "4 lần nhìn · 16 thao tác · 9.1 s · không thể hoàn tác")
        XCTAssertEqual(line(2, true), "4 lần nhìn · 16 thao tác · 9.1 s · chỉ hoàn tác chữ gõ, công tắc, file")
        XCTAssertEqual(String(format: L("Going ahead in %d s. Press Cancel to stop it."), 12), "Sẽ làm sau 12 giây. Bấm Huỷ để dừng.")
    }
}

/// Draws every state of the bar to PNG files without showing a window:
/// OXIDIVE_BAR_SHOTS=/tmp/bar swift test --filter BarShots
/// (The blur needs a real screen; here only its dark tint is seen.)
@MainActor
final class BarShots: XCTestCase {
    @MainActor
    func testDrawTheVoiceModes() throws {
        guard let dir = ProcessInfo.processInfo.environment["OXIDIVE_BAR_SHOTS"] else { throw XCTSkip("set OXIDIVE_BAR_SHOTS to a folder") }
        try FileManager.default.createDirectory(atPath: dir, withIntermediateDirectories: true)
        UserDefaults.standard.set(ProcessInfo.processInfo.environment["OXIDIVE_BAR_LANG"] ?? "system", forKey: "uiLanguage")
        defer { UserDefaults.standard.removeObject(forKey: "uiLanguage") }
        Prefs.register()
        defer { for k in ["voiceTapKey", "voiceOffKey"] { UserDefaults.standard.removeObject(forKey: k) } }
        for (i, mode) in (VoiceModeModel.modes + VoiceModeModel.modes).map(\.id).enumerated() {
            // 34 to 36: the same with both keys switched off in Settings.
            for k in ["voiceTapKey", "voiceOffKey"] { UserDefaults.standard.set(i < 3, forKey: k) }
            let host = NSHostingView(rootView: VoiceModeView(model: VoiceModeModel(mode)).background(Color(white: 0.75)))
            host.frame = NSRect(origin: .zero, size: host.fittingSize)
            let window = NSWindow(contentRect: host.frame, styleMask: [.borderless], backing: .buffered, defer: false)
            window.isReleasedWhenClosed = false
            window.contentView = host
            host.layoutSubtreeIfNeeded()
            RunLoop.main.run(until: Date().addingTimeInterval(0.1))
            let rep = try XCTUnwrap(host.bitmapImageRepForCachingDisplay(in: host.bounds))
            host.cacheDisplay(in: host.bounds, to: rep)
            try XCTUnwrap(rep.representation(using: .png, properties: [:])).write(to: URL(fileURLWithPath: "\(dir)/\(31 + i)-mode-\(mode)\(i < 3 ? "" : "-keys-off").png"))
        }
    }

    /// The line under "Open the bar with", with no Settings window (that would
    /// read the saved key).
    func testDrawTheKeyMacOSKeeps() throws {
        guard let dir = ProcessInfo.processInfo.environment["OXIDIVE_BAR_SHOTS"] else { throw XCTSkip("set OXIDIVE_BAR_SHOTS to a folder") }
        try FileManager.default.createDirectory(atPath: dir, withIntermediateDirectories: true)
        defer { UserDefaults.standard.removeObject(forKey: "uiLanguage") }
        for lang in ["en", "vi"] {
            UserDefaults.standard.set(lang, forKey: "uiLanguage")
            let view = NSHostingView(rootView: BarKeyTaken(shortcut: "control_space").frame(width: 460).padding(12).background(Color.white))
            view.frame = NSRect(origin: .zero, size: view.fittingSize)
            view.layoutSubtreeIfNeeded()
            let rep = try XCTUnwrap(view.bitmapImageRepForCachingDisplay(in: view.bounds))
            view.cacheDisplay(in: view.bounds, to: rep)
            try XCTUnwrap(rep.representation(using: .png, properties: [:])).write(to: URL(fileURLWithPath: "\(dir)/40-control-space-\(lang).png"))
        }
    }

    func testDrawEveryState() throws {
        guard let dir = ProcessInfo.processInfo.environment["OXIDIVE_BAR_SHOTS"] else { throw XCTSkip("set OXIDIVE_BAR_SHOTS to a folder") }
        try FileManager.default.createDirectory(atPath: dir, withIntermediateDirectories: true)
        UserDefaults.standard.register(defaults: ["holdCountdown": 12])
        UserDefaults.standard.set(ProcessInfo.processInfo.environment["OXIDIVE_BAR_LANG"] ?? "system", forKey: "uiLanguage")
        defer { UserDefaults.standard.removeObject(forKey: "uiLanguage") }
        let said = "mở Safari và tìm vé tàu đi Huế cuối tuần này"
        let long = "mở trang web của hãng, tìm chuyến bay từ Sài Gòn ra Hà Nội vào sáng thứ sáu tuần sau rồi chọn vé rẻ nhất có hành lý ký gửi và chỗ ngồi cạnh cửa sổ"
        let states: [(String, (Store) -> Void)] = [
            ("1-idle", { _ in }),
            ("2-typed", { $0.draft = "Open Calculator" }),
            ("3-listening", { $0.showVoice(.listening) }),
            ("4-listening-words", { $0.showVoice(.listening, text: said) }),
            ("5-recognising", { $0.showVoice(.recognising) }),
            ("6-not-heard", { $0.showVoice(.notHeard) }),
            ("7-working", { $0.beginTask(said); $0.showVoice(.heard, text: said, final: true); $0.step = 3; $0.elapsedMs = 4200 }),
            ("8-command", { $0.beginTask("cuộn xuống"); $0.showVoice(.heard, text: "kéo xuống giúp mình", final: true, command: "Cuộn xuống") }),
            ("9-talk-while-working", { $0.beginTask(said); $0.showVoice(.listening) }),
            ("10-hold", { $0.beginTask(said); $0.showVoice(.heard, text: said, final: true); $0.phase = .holding; $0.hold = "Gửi email cho An?" }),
            ("11-done", { $0.showVoice(.heard, text: said, final: true); $0.phase = .done; $0.receipt = .init(outcome: "done", summary: "Đã mở trang vé tàu đi Huế.", looks: 4, actions: 6, secs: 9.1); $0.showReceipt = true }),
            ("11b-done-model", { $0.showVoice(.heard, text: said, final: true); $0.phase = .done; $0.receipt = .init(outcome: "done", summary: "Đã mở trang vé tàu đi Huế.", looks: 4, actions: 6, secs: 9.1, undoSteps: 2, undoPartial: true, planners: ["gemini-3.8-live", "Claude Sonnet 5.6"]); $0.showReceipt = true }),
            ("12-pill", { $0.beginTask(said); $0.compact = true }),
            ("38-resting", { $0.resting = true }),
            ("39-working-opened", { $0.beginTask(said); $0.showVoice(.heard, text: said, final: true); $0.opened = true; $0.step = 3; $0.elapsedMs = 4200 }),
            ("41-pill-long-status", { $0.beginTask(said); $0.compact = true; $0.status = "Reconnecting to the planner" }),
            ("43-done-asking", { $0.showVoice(.heard, text: said, final: true); $0.phase = .done; $0.receipt = .init(outcome: "done", summary: "Đã mở trang vé tàu đi Huế.", looks: 4, actions: 6, secs: 9.1); $0.showReceipt = true; $0.asking = true }),
            ("42-answer", { $0.phase = .done; $0.receipt = .init(outcome: "done", summary: "18 độ, trời nhiều mây.", looks: 1, actions: 0, secs: 2.1); $0.showReceipt = true }),
            ("14-long-words", { $0.showVoice(.listening, text: long) }),
            ("15-long-working", { $0.beginTask(long); $0.showVoice(.heard, text: long, final: true); $0.step = 12; $0.elapsedMs = 124_200 }),
            ("16-long-command", { $0.beginTask(long); $0.showVoice(.heard, text: long, final: true, command: "Nhảy đến phần Bảng giá và các gói dịch vụ") }),
            ("17-long-done", { $0.showVoice(.heard, text: long, final: true); $0.phase = .done; $0.receipt = .init(outcome: "needs_you", summary: long, looks: 4, actions: 6, secs: 9.1, undoSteps: 2); $0.showReceipt = true }),
            ("19-hold-countdown", { $0.beginTask(long); $0.showVoice(.heard, text: long, final: true); $0.phase = .holding; $0.holdKind = "confirm"; $0.hold = "Xoá 12 tệp trong thư mục Tải về?" }),
            ("25-hold-pay", { $0.beginTask(said); $0.showVoice(.heard, text: said, final: true); $0.phase = .holding; $0.holdKind = "confirm"; $0.holdPay = Pay(amount: "199.000 ₫", total: true, method: "Ví MoMo"); $0.hold = "Click “Đặt hàng”" }),
            ("26-hold-pay-changed", { $0.beginTask(said); $0.phase = .holding; $0.holdKind = "confirm_unchecked"; $0.holdPay = Pay(amount: "249.000 ₫", total: true, method: "Ví MoMo", was: "199.000 ₫"); $0.hold = "The amount changed. Click “Đặt hàng”" }),
            ("27-hold-pay-unread", { $0.beginTask(said); $0.phase = .holding; $0.holdKind = "confirm"; $0.holdPay = Pay(); $0.hold = "Click “Mua ngay”" }),
            ("20-needs-you", { $0.beginTask(said); $0.phase = .holding; $0.holdKind = "needs_you"; $0.hold = "Đăng nhập vào trang đặt vé" }),
            ("21-undo-partial", { $0.phase = .done; $0.receipt = .init(outcome: "done", summary: "Đã điền xong mẫu.", looks: 14, actions: 26, secs: 109.1, undoSteps: 3, undoPartial: true); $0.showReceipt = true }),
            ("22-button-talk", { $0.showVoice(.listening, text: said); $0.buttonTalk = true }),
            ("23-button-talk-long", { $0.beginTask(said); $0.showVoice(.listening, text: long); $0.buttonTalk = true }),
            ("24-correcting", { $0.beginTask(said); $0.showVoice(.heard, text: said, final: true); $0.phase = .paused; $0.status = "Paused"; $0.correcting = true }),
            ("25-correcting-long-done", { $0.showVoice(.heard, text: long, final: true); $0.phase = .done; $0.receipt = .init(outcome: "done", summary: "Đã mở trang vé.", looks: 4, actions: 6, secs: 9.1); $0.showReceipt = true; $0.correcting = true }),
            ("26-corrected", { $0.beginTask(said); $0.showVoice(.heard, text: said, final: true); $0.leftBehind = 3; $0.step = 1 }),
            ("37-undo-question", { $0.undoAsk = "Hoàn tất" }),
            ("27-not-heard-working", { $0.beginTask(said); $0.showVoice(.notHeard) }),
            ("28-paused", { $0.beginTask(said); $0.showVoice(.heard, text: said, final: true); $0.phase = .paused; $0.status = "Paused"; $0.step = 12; $0.elapsedMs = 124_200 }),
            ("29-mode-guide", { $0.mode = .guide }),
            ("30-selection", { $0.selection = "Một đoạn chữ khá dài đang được chọn trong Safari"; $0.selectionApp = "Safari" }),
            ("18-no-sound", { $0.showVoice(.listening) }),
            ("13-pill-listening", { $0.beginTask(said); $0.compact = true; $0.showVoice(.listening) }),
        ]
        // The same states around a camera.
        let shown = ["1-idle", "4-listening-words", "7-working", "10-hold", "11-done", "12-pill", "38-resting", "43-done-asking", "20-needs-you", "15-long-working"]
        var all = states
        for (name, set) in states where shown.contains(name) {
            all.append(("notch-" + name, { $0.notch = CGSize(width: 185, height: 32); set($0) }))
        }
        // And with icons close to it.
        for (name, set) in states where ["12-pill", "38-resting"].contains(name) {
            all.append(("notch-narrow-" + name, { $0.notch = CGSize(width: 185, height: 32); $0.beside = 0; set($0) }))
        }
        for (name, set) in all {
            let store = Store()
            set(store)
            let now = Date().timeIntervalSinceReferenceDate
            if name != "18-no-sound" { for i in 0..<20 { VoiceMeter.shared.push([0.05, 0.3, 0.12, 0.4, 0.08][i % 5], at: now + Double(i) * 0.05 - 0.9) } }
            let host = NSHostingView(rootView: CommandBarView(store: store, submit: { _ in }, stop: {}, pauseOrResume: {}, answer: { _ in })
                .background(Color(white: 0.75)))
            host.frame = NSRect(origin: .zero, size: host.fittingSize)
            let window = NSWindow(contentRect: host.frame, styleMask: [.borderless], backing: .buffered, defer: false)
            window.isReleasedWhenClosed = false
            window.contentView = host
            host.layoutSubtreeIfNeeded()
            RunLoop.main.run(until: Date().addingTimeInterval(name == "18-no-sound" ? 2.6 : 0.1))
            let rep = try XCTUnwrap(host.bitmapImageRepForCachingDisplay(in: host.bounds))
            host.cacheDisplay(in: host.bounds, to: rep)
            try XCTUnwrap(rep.representation(using: .png, properties: [:])).write(to: URL(fileURLWithPath: "\(dir)/\(name).png"))
        }
    }

    /// The pill leaves the corner where the task has something to click, and
    /// stays off the point in every case where a corner is free.
    func testThePillLeavesTheCornerTheTaskClicksIn() {
        let vf = NSRect(x: 0, y: 70, width: 1440, height: 800), size = NSSize(width: 220, height: 58)
        let at = { (clear: NSRect?) in AppDelegate.pillFrame(size, in: vf, clear: clear) }
        XCTAssertEqual(at(nil).maxX, 1430)
        XCTAssertEqual(at(NSRect(x: 600, y: 90, width: 24, height: 24)), at(nil), "the middle is free anyway")
        let corner = NSRect(x: 1380, y: 90, width: 24, height: 24)
        XCTAssertFalse(at(corner).intersects(corner))
        XCTAssertEqual(at(corner).minX, 10)
        XCTAssertEqual(at(NSRect(x: 20, y: 90, width: 24, height: 24)), at(nil))
    }

    /// A question, typing and Guide keep the bar where it is.
    func testTheBarMakesNoRoomWhileTheUserNeedsIt() {
        let may = { (set: (Store) -> Void) in let s = Store(); s.phase = .acting; set(s); return AppDelegate.mayShrink(s) }
        XCTAssertTrue(may { _ in })
        XCTAssertFalse(may { $0.hold = "Click “Pay”" })
        XCTAssertFalse(may { $0.draft = "wait" })
        XCTAssertFalse(may { $0.mode = .guide })
    }
}
