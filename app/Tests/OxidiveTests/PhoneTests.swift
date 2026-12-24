import AppKit
import Gateway
import OxidiveLink
import ScreenCaptureKit
import ScriptedPhone
import SwiftUI
import XCTest
@testable import Oxidive

final class PhoneStoryTests: XCTestCase {
    func testRepliesOneAfterAnotherDoNotRunTogether() {
        var s = PhoneStory()
        for (more, all) in [("Mở Text", "Mở Text"), ("Edit.", "Mở TextEdit."), ("Đang gõ v1.", "Mở TextEdit. Đang gõ v1."), ("5 xong", "Mở TextEdit. Đang gõ v1.5 xong")] {
            XCTAssertEqual(s.take(["ev": "said", "text": more], display: .zero), [.saying(all)])
        }
    }

    private let screen = CGSize(width: 1000, height: 500)

    func testATaskAsThePhoneSeesIt() {
        var s = PhoneStory()
        XCTAssertEqual(s.begin("Send it", live: false), [.task("Send it")])
        XCTAssertEqual(s.take(["ev": "plan", "steps": ["a", "b"]], display: screen), [.plan(["a", "b"])])
        XCTAssertEqual(s.take(["ev": "state", "state": "acting", "text": "x"], display: screen), [.state(.acting, text: "x", at: 0)])
        let e = s.take(["ev": "hold", "kind": "confirm_unchecked", "text": "Send?", "x": 100, "y": 50, "w": 200, "h": 100], display: screen)
        guard case .hold(let h)? = e.first else { return XCTFail("\(e)") }
        XCTAssertEqual(h.kind, .confirm)
        XCTAssertEqual(h.area, Area(x: 0.1, y: 0.1, w: 0.2, h: 0.2))
        // The state that comes with the card does not end it.
        XCTAssertEqual(s.take(["ev": "state", "state": "holding", "text": "Send?"], display: screen), [.state(.holding, text: "Send?", at: 0)])
        XCTAssertNil(s.answer("another", go: true))
        XCTAssertEqual(s.answer(h.id, go: true)?.id, h.id)
        XCTAssertNil(s.answer(h.id, go: true), "one answer")
        let step: [String: Any] = ["ev": "step", "entry": ["action": "click", "target": ["what": "AXButton \"Send\""], "result": ["ok": true]]]
        guard case .step(let a)? = s.take(step, display: screen).first, case .step(let b)? = s.take(step, display: screen).first else { return XCTFail() }
        XCTAssertEqual([a.how, b.how], [.approved, .done])
        XCTAssertTrue(a.text.hasSuffix("Send") && !a.text.contains("AX"), a.text)
        guard case .done(let r)? = s.take(["ev": "done", "outcome": "done", "summary": "Sent.", "actions": 2, "secs": 3.5, "undo": [["a": 1]]], display: screen).first else { return XCTFail() }
        XCTAssertEqual(r, Receipt(id: r.id, outcome: .done, summary: "Sent.", secs: 3.5, undo: true, recipe: true))
    }

    func testEachCardHasItsOwnId() {
        var s = PhoneStory()
        let e: [String: Any] = ["ev": "hold", "kind": "confirm", "text": "Delete?", "x": -1, "y": -1, "w": 0, "h": 0]
        guard case .hold(let a)? = s.take(e, display: screen).first else { return XCTFail() }
        XCTAssertNil(a.area)
        // Answered at the Mac: the card goes, and its late answer finds nothing.
        XCTAssertEqual(s.take(["ev": "state", "state": "acting"], display: screen).first, .holdOver(id: a.id))
        guard case .hold(let b)? = s.take(e, display: screen).first else { return XCTFail() }
        XCTAssertNotEqual(a.id, b.id)
        XCTAssertNil(s.answer(a.id, go: true))
        XCTAssertNotNil(s.answer(b.id, go: false))
        guard case .step(let r)? = s.take(["ev": "step", "entry": ["action": "click", "args": ["label": "Delete"], "result": ["ok": false]]], display: screen).first else { return XCTFail() }
        XCTAssertEqual(r.how, .denied)
    }

    func testHeardWordsStayWithTheirTask() {
        var s = PhoneStory()
        XCTAssertEqual(s.heard("", done: false), [])
        XCTAssertEqual(s.heard("open", done: false), [.heard("open", done: false)])
        XCTAssertEqual(s.heard("open Mail", done: true), [.heard("open Mail", done: true)])
        XCTAssertEqual(s.begin("open Mail", live: false), [.task("open Mail"), .heard("open Mail", done: true)])
        XCTAssertEqual(s.heard("", done: true), [.heard("", done: true)])
        XCTAssertEqual(s.take(["ev": "done", "outcome": "done", "actions": 0], display: screen), [.state(.idle, text: "", at: 0)], "nothing heard, nothing done")
    }

    func testTypedTextIsCountedNotShown() {
        let w = PhoneRuns.words(["action": "type_text", "args": ["text": "hunter2"]]) ?? ""
        XCTAssertTrue(w.contains("7") && !w.contains("hunter2"), w)
        XCTAssertNil(PhoneRuns.words(["action": "read_text"]))
    }

    func testHistoryFromRunFiles() throws {
        let d = FileManager.default.temporaryDirectory.appendingPathComponent("runs-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: d, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: d) }
        func put(_ n: String, _ l: [String]) throws { try l.joined(separator: "\n").write(to: d.appendingPathComponent(n + ".jsonl"), atomically: true, encoding: .utf8) }
        try put("100", [#"{"ev":"task","at":100,"task":"Open Mail\n\nThe text selected in Notes when I asked: secret"}"#, #"{"ev":"step","entry":{"action":"open_app","args":{"name":"Mail"},"result":{"ok":true}}}"#, #"{"ev":"done","outcome":"done","summary":"ok","secs":2}"#])
        try put("200", [#"{"ev":"task","at":200,"task":"(spoken task)"}"#, #"{"ev":"heard","text":"Delete it"}"#, #"{"ev":"hold","kind":"confirm"}"#, #"{"ev":"step","entry":{"action":"click","args":{"label":"Delete"},"result":{"ok":false}}}"#, #"{"ev":"done","outcome":"stopped","secs":1}"#])
        try put("300", [#"{"ev":"task","at":300,"task":"still going"}"#])
        try put("400", ["not json"])
        let all = PhoneRuns.latest(in: d)
        XCTAssertEqual(all.map(\.task), ["Delete it", "Open Mail"])
        XCTAssertEqual(all.map(\.denied), [true, false])
        XCTAssertTrue(all.allSatisfy { $0.steps == nil })
        XCTAssertEqual(PhoneRuns.run("100", in: d)?.steps?.count, 1)
        XCTAssertNil(PhoneRuns.run("../100", in: d))
        XCTAssertNil(PhoneRuns.run("", in: d))
    }
}

final class PhoneThumbsTests: XCTestCase {
    private var d: URL!
    override func setUpWithError() throws {
        d = FileManager.default.temporaryDirectory.appendingPathComponent("runs-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: d, withIntermediateDirectories: true)
    }
    override func tearDown() { try? FileManager.default.removeItem(at: d) }

    private func put(_ id: Int, done: Bool = true) throws {
        try (#"{"ev":"task","at":\#(id),"task":"Open Mail"}"# + (done ? "\n" + #"{"ev":"done","outcome":"done","secs":2}"# : "")).write(to: d.appendingPathComponent("\(id).jsonl"), atomically: true, encoding: .utf8)
    }

    func testAPictureGoesWithItsRun() throws {
        for id in [100, 200] { try put(id); try PhoneThumbs.write(Data([1]), "\(id)", in: d) }
        XCTAssertEqual(PhoneRuns.latest(in: d).map(\.picture), [true, true])
        XCTAssertEqual(PhoneThumbs.read("100", in: d), Data([1]))
        let mode = try FileManager.default.attributesOfItem(atPath: PhoneThumbs.folder(in: d).appendingPathComponent("100.jpg").path)[.posixPermissions] as? Int
        XCTAssertEqual(mode, 0o600)
        try FileManager.default.removeItem(at: d.appendingPathComponent("100.jsonl"))
        XCTAssertNil(PhoneThumbs.read("100", in: d), "at once, not only after tidying up")
        PhoneThumbs.prune(in: d)
        XCTAssertFalse(PhoneThumbs.has("100", in: d))
        XCTAssertTrue(PhoneThumbs.has("200", in: d))
        PhoneThumbs.clear(in: d)
        XCTAssertFalse(PhoneThumbs.has("200", in: d))
        XCTAssertNil(PhoneThumbs.read("../200", in: d))
    }

    func testOnlyAsManyAsTheListIsLong() throws {
        for id in 1000..<1000 + PhoneThumbs.most + 5 { try put(id); try PhoneThumbs.write(Data([1]), "\(id)", in: d) }
        XCTAssertFalse(PhoneThumbs.has("1004", in: d))
        XCTAssertTrue(PhoneThumbs.has("1005", in: d))
    }

    func testBelongsToTheRunThatJustEnded() throws {
        try put(1000)
        XCTAssertNil(PhoneThumbs.newest(since: Date(timeIntervalSince1970: 2000), in: d), "an earlier run")
        try put(2001, done: false)
        XCTAssertNil(PhoneThumbs.newest(since: Date(timeIntervalSince1970: 2000), in: d), "not ended yet")
        try put(2001)
        XCTAssertEqual(PhoneThumbs.newest(since: Date(timeIntervalSince1970: 2000.7), in: d), "2001")
    }

    private struct Fake: PhoneThumbs.Node {
        var role: String?, subrole = "", children: [Fake]? = []
    }

    func testNoPictureWhenInDoubt() {
        func ok(_ all: [Fake], page: Bool = false, limit: Int = 100) -> Bool { PhoneThumbs.clean(Fake(role: "AXWindow", children: all), needsPage: page, limit: limit) }
        XCTAssertTrue(ok([Fake(role: "AXButton")]))
        XCTAssertFalse(ok([Fake(role: "AXGroup", children: [Fake(role: "AXTextField", subrole: "AXSecureTextField")])]))
        XCTAssertFalse(ok([Fake(role: "AXSecureTextField")]))
        XCTAssertFalse(ok([Fake(role: nil)]), "no answer")
        XCTAssertFalse(ok([Fake(role: "AXGroup", children: nil)]), "no answer")
        XCTAssertFalse(ok(Array(repeating: Fake(role: "AXButton"), count: 100)), "too much to look through")
        XCTAssertFalse(ok([Fake(role: "AXGroup")], page: true), "a browser that does not tell")
        XCTAssertFalse(ok([Fake(role: "AXWebArea")], page: true), "or not yet")
        XCTAssertTrue(ok([Fake(role: "AXWebArea", children: [Fake(role: "AXLink")])], page: true))
        XCTAssertTrue(PhoneThumbs.secret("com.apple.systempreferences") && PhoneThumbs.secret("com.1password.1password") && !PhoneThumbs.secret("com.apple.TextEdit"))
    }

    func testBrowsersHaveToTellWhatIsOnThePage() {
        XCTAssertTrue(PhoneThumbs.drawsPages(URL(fileURLWithPath: "/Applications/Safari.app")))
        XCTAssertFalse(PhoneThumbs.drawsPages(URL(fileURLWithPath: "/System/Applications/TextEdit.app")))
        XCTAssertTrue(PhoneThumbs.drawsPages(nil), "in doubt, yes")
    }

    func testDialogsAnywhereOnTheScreen() {
        XCTAssertTrue(PhoneHand.dialogOpen([.init(owner: "Notes", rect: .zero), .init(owner: "SecurityAgent", rect: .zero)]))
        XCTAssertFalse(PhoneHand.dialogOpen([.init(owner: "Notes", rect: .zero)]))
    }
}

final class PhoneHandTests: XCTestCase {
    /// Nothing is pressed: the events end in a list.
    private func hand(_ d: CGRect = CGRect(x: 0, y: 0, width: 1000, height: 500)) -> (PhoneHand, () -> [CGEvent]) {
        let h = PhoneHand()
        var all: [CGEvent] = []
        h.post = { all.append($0) }
        h.display = { d }
        h.windows = { [] }
        return (h, { all })
    }

    func testPlacesAndDoubleClick() {
        let (h, all) = hand(CGRect(x: -100, y: 50, width: 1000, height: 500))
        h.move(x: 0.5, y: 0.5, dragging: false)
        h.move(x: 1, y: 1, dragging: true)
        h.button(.left, down: true, count: 2, x: 0, y: 0, mods: [.command])
        h.button(.right, down: false, count: 1, x: 0, y: 0, mods: [])
        let e = all()
        XCTAssertEqual(e.map(\.type), [.mouseMoved, .leftMouseDragged, .leftMouseDown, .rightMouseUp])
        XCTAssertEqual(e[0].location, CGPoint(x: 400, y: 300))
        XCTAssertEqual(e[1].location, CGPoint(x: 899, y: 549), "still on the display")
        XCTAssertEqual(e[2].getIntegerValueField(.mouseEventClickState), 2)
        XCTAssertTrue(e[2].flags.contains(.maskCommand))
        XCTAssertFalse(e[3].flags.contains(.maskCommand))
        XCTAssertTrue(e.allSatisfy { $0.getIntegerValueField(.eventSourceUserData) == PhoneHand.mark })
    }

    /// A permission or password dialog is answered at the Mac only.
    func testNothingReachesASystemDialog() throws {
        let (h, all) = hand()
        let dialog = PhoneHand.Window(owner: "UserNotificationCenter", rect: CGRect(x: 400, y: 100, width: 200, height: 200))
        let page = PhoneHand.Window(owner: "Safari", rect: CGRect(x: 0, y: 0, width: 1000, height: 500))
        h.windows = { [dialog, page] }
        let enter = try XCTUnwrap(Key("return"))
        func click(_ x: Double) { h.button(.left, down: true, count: 1, x: x, y: 0.4, mods: []); h.button(.left, down: false, count: 1, x: x, y: 0.4, mods: []) }
        click(0.5)
        h.button(.right, down: true, count: 1, x: 0.5, y: 0.4, mods: [])
        h.button(.right, down: false, count: 1, x: 0.5, y: 0.4, mods: [])
        h.modifier(.command, down: true, held: [.command])
        h.key(enter, down: true, mods: [])
        h.type("mot hai ba bon nam sau bay")
        XCTAssertEqual(all().count, 0)
        // Beside it a click does no harm.
        click(0.1)
        XCTAssertEqual(all().map(\.type), [.leftMouseDown, .leftMouseUp])
        // It closes: what lets go of a press that was never sent stays here too.
        h.windows = { [page] }
        h.key(enter, down: false, mods: [])
        h.modifier(.command, down: false, held: [])
        XCTAssertEqual(all().count, 2)
        h.key(enter, down: true, mods: [])
        // It opens while a key is down: the key is still let go.
        h.windows = { [dialog, page] }
        h.key(enter, down: false, mods: [])
        XCTAssertEqual(all().suffix(2).map(\.type), [.keyDown, .keyUp])
        // System Settings and ordinary apps are for the person to use.
        h.windows = { [PhoneHand.Window(owner: "System Settings", rect: page.rect)] }
        h.type("a")
        XCTAssertEqual(all().count, 6)
    }

    func testVietnameseIsTypedWholeAndInOrder() {
        let (h, all) = hand()
        let text = "Chào chị Lan, em gửi báo giá tháng 12 ạ 👩‍👩‍👧 nhé"
        h.type(text)
        let e = all()
        XCTAssertTrue(e.allSatisfy { $0.flags.isEmpty })
        var out = ""
        for d in e where d.type == .keyDown {
            var n = 0
            var u = [UniChar](repeating: 0, count: 64)
            d.keyboardGetUnicodeString(maxStringLength: 64, actualStringLength: &n, unicodeString: &u)
            XCTAssertLessThanOrEqual(n, 20)
            out += String(utf16CodeUnits: u, count: n)
        }
        XCTAssertEqual(out, text.precomposedStringWithCanonicalMapping)
        XCTAssertEqual(e.filter { $0.type == .keyUp }.count, e.count / 2)
    }

    func testKeysAndModifiers() throws {
        let (h, all) = hand()
        let c = try XCTUnwrap(Key("c"))
        h.modifier(.command, down: true, held: [.command])
        h.key(c, down: true, mods: [.command])
        h.key(c, down: false, mods: [.command])
        h.modifier(.command, down: false, held: [])
        let e = all()
        XCTAssertEqual(e.map { $0.getIntegerValueField(.keyboardEventKeycode) }, [55, 8, 8, 55])
        XCTAssertEqual(e.map { $0.flags.contains(.maskCommand) }, [true, true, true, false])
        for (n, code) in [("home", 115), ("end", 119), ("pageup", 116), ("pagedown", 121)] {
            let k = try XCTUnwrap(Key(n))
            h.key(k, down: true, mods: [])
            h.key(k, down: false, mods: [])
            XCTAssertEqual(all().suffix(2).map { $0.getIntegerValueField(.keyboardEventKeycode) }, [Int64(code), Int64(code)], n)
            XCTAssertTrue(all().last!.flags.contains(.maskSecondaryFn))
        }
        h.scroll(dx: 0, dy: -0.1)
        XCTAssertEqual(all().last?.getIntegerValueField(.scrollWheelEventPointDeltaAxis1), -50)
    }
}

/// The Mac side as a whole, over real connections on this Mac's own loopback,
/// with a stand-in for Oxidive, its screen and its mouse.
final class PhoneLinkTests: XCTestCase {
    private final class Driver: PhoneDriver {
        var log: [String] = [], runs = false, paused = false, can = false
        var start: ((String) -> Void)?
        var phoneCanUndo: Bool { can }
        var phoneTaskRuns: Bool { runs }
        var phoneTaskPaused: Bool { paused }
        func phoneTask(_ t: String) -> String? { log.append("task \(t)"); if runs { return "busy" }; runs = true; start?(t); return nil }
        func phoneSays(_ t: String) -> String? { log.append("say \(t)"); return nil }
        func phoneCorrected(_ t: String) -> String? { log.append("correct \(t)"); return nil }
        func phoneStop() { log.append("stop"); runs = false }
        func phoneUndo() { log.append("undo") }
        func phoneAnswer(_ go: Bool) { log.append("answer \(go)") }
        func phonePause(_ on: Bool) { log.append(on ? "pause" : "resume"); paused = on }
        func phoneSavesRecipe() -> String? { log.append("save"); return nil }
        var hearing: Double?
        var phoneHearing: Double? { hearing }
        func phoneListens(_ on: Bool) { log.append("listens \(on)") }
        func phoneVoice(_ v: VoiceInput) { if case .sound = v { return }; log.append("voice \(v)") }
        func phoneNotice(_ t: String) {}
    }
    private final class Pictures: PhonePictures {
        var onPicture: ((Data) -> Void)?
        var wants: [Viewing] = [], grades: [Int] = []
        var onVideo: ((VideoFrame) -> Void)?, onNoVideo: (() -> Void)?
        var onStopped: (() -> Void)?, agains = 0
        func again() { agains += 1 }
        var videos: [Bool] = []
        private let lock = NSLock()
        private var _asks: [Bool] = []
        var asks: [Bool] { lock.withLock { _asks } }
        func want(_ v: Viewing, _ grade: Grade, video: Bool, closer: Bool) { wants.append(v); grades.append(grade.level); videos.append(video); closers.append(closer) }
        var closers: [Bool] = []
        func part(_ a: Area, _ grade: Grade, most: Int, done: @escaping (Data?) -> Void) { done(Data("part".utf8)) }
        func next(key: Bool) { lock.withLock { _asks.append(key) } }
    }

    private var folder: URL!, defaults: UserDefaults!, suite = "", link: PhoneLink!, driver: Driver!, pictures: Pictures!, client: ScriptedPhone!, pressed: [CGEvent] = []
    private var events: [MacEvent] = [], status: ScriptedPhone.Status = .off, said = 0, mac: PairedMac?

    override func setUp() {
        folder = FileManager.default.temporaryDirectory.appendingPathComponent("phones-\(UUID().uuidString)")
        suite = "phones-\(UUID().uuidString)"
        defaults = UserDefaults(suiteName: suite)
        (driver, pictures) = (Driver(), Pictures())
        let h = PhoneHand()
        let lock = NSLock()
        h.post = { [weak self] e in lock.withLock { self?.pressed.append(e) } }
        h.location = { CGPoint(x: 10, y: 10) }
        h.windows = { [] }
        h.secure = { nil }
        link = PhoneLink(defaults: defaults, folder: folder, pictures: pictures, sink: h, port: 0, hosts: { ["127.0.0.1"] })
        link.trusted = { true }
        link.screenLocked = { false }
        link.runs = folder.appendingPathComponent("runs")
        link.picture = { nil }
        link.driver = driver
        client = ScriptedPhone(queue: .main)
        client.onEvent = { [weak self] in self?.events.append($0) }
        client.onStatus = { [weak self] in self?.status = $0 }
        client.onPaired = { [weak self] in self?.mac = $0 }
        client.onVoice = { [weak self] _, _, d in self?.said += d.count }
        (events, pressed, said, status) = ([], [], 0, .off)
    }

    override func tearDown() {
        client.disconnect()
        defaults.set(false, forKey: PhoneLink.Setting.on)
        link.apply()
        RunLoop.main.run(until: Date().addingTimeInterval(0.1))
        defaults.removePersistentDomain(forName: suite)
        try? FileManager.default.removeItem(at: folder)
    }

    private func wait(_ what: String, _ ok: () -> Bool, line: UInt = #line) {
        let end = Date().addingTimeInterval(8)
        while !ok() {
            if Date() > end { return XCTFail("Timed out: \(what). \(status) \(events.suffix(8)) \(driver.log)", line: line) }
            RunLoop.main.run(until: Date().addingTimeInterval(0.01))
        }
    }

    private var online: Bool { if case .online = status { true } else { false } }

    private func turnOn() {
        defaults.set(true, forKey: PhoneLink.Setting.on)
        link.apply()
        wait("addresses") { !link.addresses.isEmpty }
    }

    private func pair() throws {
        turnOn()
        client.pair(try XCTUnwrap(link.pairingLink()), name: "Test iPhone")
        wait("question") { link.asking != nil }
        link.settle(true)
        wait("online") { online && link.here.count == 1 }
    }

    func testOffUntilTurnedOn() {
        link.apply()
        XCTAssertNil(link.gateway)
        XCTAssertNil(link.pairingLink())
        XCTAssertFalse(FileManager.default.fileExists(atPath: folder.path), "no key, no files")
        XCTAssertTrue(link.addresses.isEmpty, "listens nowhere")
        // A new user and one who updates have never set it.
        XCTAssertFalse(PhoneLink(defaults: UserDefaults(suiteName: suite + "-new")!).on)
    }

    /// Someone who updates and never opens Settings > iPhone: whatever
    /// happens on this Mac, nothing listens and nothing is written.
    func testAnUpdateOpensNothing() throws {
        for (k, v) in ["voiceMode": "push", "hasAsked": true, "privacyAccepted": true, "excludedApps": "1Password"] as [String: Any] { defaults.set(v, forKey: k) }
        link = PhoneLink(defaults: defaults, folder: folder, pictures: pictures, sink: PhoneHand())
        link.trusted = { true }
        link.screenLocked = { false }
        link.runs = folder.appendingPathComponent("runs")
        link.driver = driver
        link.apply()
        for l in [true, false, nil] { link.refresh(locked: l) }
        link.letGo(quitting: false)
        link.woke()
        link.apply()
        RunLoop.main.run(until: Date().addingTimeInterval(1))
        XCTAssertNil(link.gateway)
        XCTAssertFalse(FileManager.default.fileExists(atPath: folder.path), "\(FileManager.default.subpaths(atPath: folder.path) ?? [])")
        XCTAssertFalse(pictures.wants.contains { $0 != Viewing.none })
        let p = Process(), out = Pipe()
        p.executableURL = URL(fileURLWithPath: "/usr/sbin/lsof")
        p.arguments = ["-nP", "-a", "-p", "\(getpid())", "-iTCP", "-sTCP:LISTEN"]
        p.standardOutput = out
        try p.run()
        let open = String(decoding: out.fileHandleForReading.readDataToEndOfFile(), as: UTF8.self)
        XCTAssertEqual(open, "", "ports open")
        link.letGo(quitting: true)
    }

    /// Whether anything on this Mac takes a connection there.
    private func answers(_ port: UInt16) -> Bool {
        let s = socket(AF_INET, SOCK_STREAM, 0)
        defer { close(s) }
        var a = sockaddr_in()
        (a.sin_family, a.sin_port, a.sin_addr.s_addr) = (sa_family_t(AF_INET), port.bigEndian, inet_addr("127.0.0.1"))
        return withUnsafePointer(to: &a) { $0.withMemoryRebound(to: sockaddr.self, capacity: 1) { connect(s, $0, socklen_t(MemoryLayout<sockaddr_in>.size)) == 0 } }
    }

    func testThePortIsOpenOnlyWhileItIsOn() throws {
        try pair()
        let port = try XCTUnwrap(link.addresses.first).port
        XCTAssertTrue(answers(port))
        let t = Date()
        defaults.set(false, forKey: PhoneLink.Setting.on)
        link.apply()
        wait("the port to close") { !answers(port) }
        wait("the phone to be dropped") { !online }
        XCTAssertLessThan(Date().timeIntervalSince(t), 1)
        XCTAssertTrue(link.addresses.isEmpty && link.here.isEmpty)
        // It stays shut, whatever the phone tries.
        RunLoop.main.run(until: Date().addingTimeInterval(1))
        XCTAssertFalse(answers(port) || online)
    }

    /// Nothing is announced on the network and no permission is asked for.
    func testNothingIsAnnounced() throws {
        let root = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
        for dir in ["app/Sources", "link/Sources"] {
            let all = try XCTUnwrap(FileManager.default.enumerator(at: root.appendingPathComponent(dir), includingPropertiesForKeys: nil))
            for case let f as URL in all where f.pathExtension == "swift" {
                let text = try String(contentsOf: f, encoding: .utf8)
                for w in ["NetService", "NWBrowser", ".service = ", "bonjour"] { XCTAssertFalse(text.contains(w), "\(w) in \(f.lastPathComponent)") }
            }
        }
    }

    /// Stopped from macOS's menu: off until the phone's person asks.
    func testAStopAtTheMacKeepsTheRecordingOffUntilAskedFor() throws {
        try pair()
        func stopped() -> Bool? { events.compactMap { if case .ready(let i) = $0 { i.stopped ?? false } else { nil } }.last }
        client.send(.again(now: false))
        client.send(.view(.small))
        wait("wanted") { pictures.wants.last == .small }
        let n = pictures.agains
        pictures.onStopped?()
        wait("off") { pictures.wants.last == Viewing.none && stopped() == true }
        client.send(.view(.large))
        client.send(.start(task: "Open Mail"))
        client.send(.stop)
        wait("a task and Stop") { driver.log.contains("stop") }
        XCTAssertEqual(pictures.wants.last, Viewing.none)
        XCTAssertEqual(pictures.agains, n)
        client.send(.again(now: true))
        wait("on") { pictures.wants.last == .large && stopped() == false }
        XCTAssertEqual(pictures.agains, n + 1)
    }

    /// Only the person's own stop counts as one; a recording that failed, or
    /// a display that slept or changed, begins again by itself.
    func testOnlyAPersonsStopKeepsTheRecordingOff() {
        let s = PhoneScreen()
        var told = 0
        s.onStopped = { told += 1 }
        func error(_ c: SCStreamError.Code) -> Error { NSError(domain: SCStreamErrorDomain, code: c.rawValue) }
        for e in [error(.failedToStart), error(.internalError), error(.noDisplayList), NSError(domain: "other", code: SCStreamError.Code.userStopped.rawValue)] { s.ended(e) }
        XCTAssertFalse(s.off)
        XCTAssertEqual(told, 0)
        s.ended(error(.userStopped))
        s.ended(error(.userStopped))
        XCTAssertTrue(s.off)
        XCTAssertEqual(told, 1)
        s.again()
        XCTAssertFalse(s.off)
    }

    func testPairingNeedsAYesAtTheMac() throws {
        turnOn()
        client.pair(try XCTUnwrap(link.pairingLink()), name: "Test iPhone")
        wait("question") { link.asking != nil }
        wait("digits") { if case .confirm(let d) = status { d == link.asking?.digits } else { false } }
        XCTAssertTrue(link.phones.isEmpty)
        link.settle(false)
        wait("refused") { status == .refused(.denied) }
        XCTAssertTrue(link.phones.isEmpty)
        XCTAssertNil(link.asking)
    }

    /// Somebody at the Mac did something else in between.
    func testUndoAndSavingAreAboutTheResultOnThePhone() throws {
        try pair()
        driver.can = true
        func done(_ task: String) -> String {
            link.begin(task, live: false)
            let n = events.count
            link.take(["ev": "done", "outcome": "done", "summary": task, "actions": 1, "secs": 1, "undo": [["a": 1]]])
            var id = ""
            wait("result") { events.dropFirst(n).contains { if case .done(let r) = $0, r.summary == task { id = r.id; return true } else { return false } } }
            return id
        }
        func notices() -> Int { events.filter { if case .notice = $0 { true } else { false } }.count }
        let first = done("First"), second = done("Second")
        XCTAssertNotEqual(first, second)
        client.send(.undo(id: first))
        client.send(.saveRecipe(id: first))
        wait("both refused") { notices() == 2 }
        XCTAssertFalse(driver.log.contains("undo") || driver.log.contains("save"))
        client.send(.saveRecipe(id: second))
        client.send(.undo(id: second))
        wait("undone") { driver.log.contains("undo") && driver.log.contains("save") }
        // A task that has only begun counts as well.
        link.begin("Third", live: false)
        client.send(.undo(id: second))
        wait("refused") { notices() == 3 }
        XCTAssertEqual(driver.log.filter { $0 == "undo" }.count, 1)
    }

    func testTheNextSentenceWaitsForTheWordsOfTheFirst() {
        var busy: Double?, out: [VoiceInput] = []
        let a = Data([1, 0]), b = Data([2, 0])
        let t = PhoneTurns(busy: { busy }, out: { v in out.append(v); if v == .end { busy = 9 } })
        for v in [VoiceInput.begin, .sound(a), .end] { t.take(v) }
        XCTAssertEqual(out, [.begin, .sound(a), .end])
        for v in [VoiceInput.begin, .sound(b), .end, .begin, .sound(a)] { t.take(v) }
        XCTAssertEqual(out.count, 3, "the words of the first are not there yet")
        // The third is taken back before it was used.
        t.take(.drop)
        busy = nil
        t.free()
        XCTAssertEqual(out, [.begin, .sound(a), .end, .begin, .sound(b), .end])
        // A dropped one is over at once when it was let in, and goes on live.
        busy = nil
        t.free()
        for v in [VoiceInput.begin, .sound(a), .drop] { t.take(v) }
        XCTAssertEqual(Array(out.suffix(3)), [.begin, .sound(a), .drop])
    }

    func testWordsThatNeverComeDoNotHoldUpTheNextSentence() {
        var out: [VoiceInput] = []
        let t = PhoneTurns(busy: { 0.2 }, out: { out.append($0) })
        t.take(.begin)
        t.take(.end)
        XCTAssertTrue(out.isEmpty)
        wait("anyway") { out == [.begin, .end] }
    }

    /// Every text of the iPhone section, the pairing question and what phones
    /// are told has a Vietnamese one.
    func testEverythingAboutPhonesIsThereInVietnamese() throws {
        let app = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent().appendingPathComponent("Sources/Oxidive")
        let call = try NSRegularExpression(pattern: #"\bL\("((?:[^"\\]|\\.)*)""#)
        var n = 0
        for f in try FileManager.default.contentsOfDirectory(atPath: app.path) where f.hasPrefix("Phone") || f == "BareVerb.swift" {
            let s = try String(contentsOf: app.appendingPathComponent(f), encoding: .utf8)
            for m in call.matches(in: s, range: NSRange(s.startIndex..., in: s)) {
                let t = String(s[Range(m.range(at: 1), in: s)!])
                n += 1
                if t != "iPhone" { XCTAssertNotNil(Lang.vi[t], "\(f): \(t)") }
            }
        }
        XCTAssertGreaterThan(n, 40)
        for t in PhoneSettings.causes { XCTAssertNotNil(Lang.vi[t], t) }
    }

    func testATaskWithACard() throws {
        try pair()
        driver.start = { self.link.begin($0 + "\n\nfor the model only", live: false) }
        client.send(.start(task: "Send the quote"))
        wait("task") { events.contains(.task("Send the quote")) }
        link.take(["ev": "hold", "kind": "confirm_unchecked", "text": "Send?", "x": -1, "y": -1, "w": 0, "h": 0])
        var id = ""
        wait("card") { events.contains { if case .hold(let h) = $0 { id = h.id; return true } else { return false } } }
        client.send(.hold(id: "wrong", go: true))
        client.send(.hold(id: id, go: true))
        client.send(.hold(id: id, go: true))
        client.send(.say(text: "ok"))
        wait("answers") { driver.log.contains("say ok") }
        XCTAssertEqual(driver.log.filter { $0.hasPrefix("answer") }, ["answer true"])
        // It was the phone's task: the voice goes there, and the Mac is silent.
        XCTAssertEqual(Talking.elsewhere?(.sound(Data(count: 480))), true)
        wait("voice") { said == 480 }
        // The next one is started at the Mac.
        link.begin("Something else", live: false)
        XCTAssertEqual(Talking.elsewhere?(.sound(Data(count: 480))), false)
    }

    func testControlPausesAndLetsGo() throws {
        try pair()
        driver.runs = true
        client.send(.control(on: true))
        wait("pause") { driver.log.contains("pause") && link.controlling == "Test iPhone" }
        client.send(.grab(x: 0.5, y: 0.5))
        wait("press") { pressed.contains { $0.type == .leftMouseDown } }
        client.disconnect()
        wait("release") { pressed.last?.type == .leftMouseUp && link.controlling == nil }
        XCTAssertFalse(driver.log.contains("resume"), "a lost connection starts nothing")
        // Turned off in Settings: no phone gets it.
        XCTAssertTrue(link.info.control)
        defaults.set(false, forKey: PhoneLink.Setting.control)
        link.refresh()
        XCTAssertFalse(link.info.control)
    }

    func testATaskTakesTheMouseBack() throws {
        try pair()
        client.send(.control(on: true))
        wait("control") { link.controlling == "Test iPhone" }
        driver.start = { self.link.begin($0, live: false) }
        client.send(.start(task: "Open Mail"))
        wait("the phone being told") { events.contains(.control(false, x: 0, y: 0)) && link.controlling == nil }
    }

    func testSleepAndQuittingLetGoAtOnce() throws {
        for quitting in [false, true] {
            if !quitting { try pair() }
            client.send(.control(on: true))
            wait("control") { link.controlling != nil }
            client.send(.grab(x: 0.5, y: 0.5))
            wait("press") { pressed.last?.type == .leftMouseDown }
            link.letGo(quitting: quitting)
            XCTAssertEqual(pressed.last?.type, .leftMouseUp, "when it returns")
            wait("nobody") { link.controlling == nil }
            guard !quitting else { return }
            link.woke()
            wait("the port") { !link.addresses.isEmpty }
            // Another port each time here; outside of tests it stays the same.
            var m = try XCTUnwrap(mac)
            m.addresses = link.addresses
            client.connect(m)
            wait("back") { online && link.here.count == 1 }
        }
    }

    func testAskingBackAndTheNextTask() throws {
        try pair()
        driver.start = { self.link.begin($0, live: false) }
        client.send(.start(task: "x"))
        wait("task") { events.contains(.task("x")) }
        // A voice turn, then a question back: what starts next at the Mac is the Mac's.
        client.send(.voiceStart(turn: 1))
        for i in 0..<20 { client.sendMic(turn: 1, seq: UInt32(i), pcm: Data(count: 1600)) }
        client.send(.voiceEnd(turn: 1, chunks: 20))
        wait("voice end") { driver.log.contains("voice end") }
        RunLoop.main.run(until: Date().addingTimeInterval(0.05))
        link.ask("Mở gì?")
        wait("the question") { events.contains(.notice("Mở gì?")) && events.contains(.say("Mở gì?")) }
        link.begin("At the Mac", live: false)
        XCTAssertEqual(Talking.elsewhere?(.sound(Data(count: 480))), false)
    }

    func testListeningPicturesAndRevoking() throws {
        try pair()
        client.send(.listening(on: true))
        client.send(.view(.small))
        wait("presence") { driver.log.contains("listens true") && pictures.wants.last == .small }
        client.send(.voiceStart(turn: 1))
        wait("voice") { driver.log.contains("voice begin") }
        link.revoke(try XCTUnwrap(link.phones.first))
        wait("revoked") { status == .refused(.revoked) }
        wait("microphone back") { driver.log.last == "listens false" || driver.log.contains("voice drop") && driver.log.contains("listens false") }
        wait("pictures off") { pictures.wants.last == Viewing.none }
        XCTAssertTrue(link.phones.isEmpty)
    }

    func testAPictureOfTheEndIsSentOnlyWhenAskedFor() throws {
        try pair()
        let runs = link.runs, id = "\(Int(Date().timeIntervalSince1970))"
        try FileManager.default.createDirectory(at: runs, withIntermediateDirectories: true)
        link.picture = { Data([7, 7]) }
        defaults.set(true, forKey: PhoneLink.Setting.thumbs)
        link.begin("Open Mail", live: false)
        try (#"{"ev":"task","at":1,"task":"Open Mail"}"# + "\n" + #"{"ev":"done","outcome":"done","secs":2}"#).write(to: runs.appendingPathComponent(id + ".jsonl"), atomically: true, encoding: .utf8)
        link.take(["ev": "done", "outcome": "done", "summary": "ok", "actions": 1, "secs": 1])
        wait("the new list") { events.contains { if case .history(let h) = $0 { h.first?.id == id && h.first?.picture == true } else { false } } }
        XCTAssertFalse(events.contains { if case .thumb = $0 { true } else { false } })
        client.send(.thumb(id: id))
        wait("the picture") { events.contains(.thumb(id: id, Data([7, 7]))) }
        defaults.set(false, forKey: PhoneLink.Setting.thumbs)
        link.apply()
        wait("deleted") { !PhoneThumbs.has(id, in: runs) }
        wait("the phone knows without asking") { if case .history(let h)? = events.last(where: { if case .history = $0 { true } else { false } }) { h.first?.id == id && h.first?.picture == false } else { false } }
        client.send(.thumb(id: id))
        wait("none") { events.contains(.thumb(id: id, nil)) }
    }

    func testARecordingDeletedInFinderGoesFromThePhoneAtOnce() throws {
        let runs = link.runs
        try FileManager.default.createDirectory(at: runs, withIntermediateDirectories: true)
        for id in ["100", "200"] {
            try (#"{"ev":"task","at":1,"task":"Open Mail"}"# + "\n" + #"{"ev":"done","outcome":"done","secs":2}"#).write(to: runs.appendingPathComponent(id + ".jsonl"), atomically: true, encoding: .utf8)
            try PhoneThumbs.write(Data([7]), id, in: runs)
        }
        defaults.set(true, forKey: PhoneLink.Setting.thumbs)
        try pair()
        link.apply()
        let trash = folder.appendingPathComponent("trash")
        try FileManager.default.moveItem(at: runs.appendingPathComponent("200.jsonl"), to: trash)
        wait("the shorter list") { if case .history(let h)? = events.last(where: { if case .history = $0 { true } else { false } }) { h.map(\.id) == ["100"] && h[0].picture } else { false } }
        XCTAssertFalse(PhoneThumbs.has("200", in: runs))
    }

    func testNoPicturesUntilTheUserWantsThem() throws {
        try pair()
        var taken = false
        link.picture = { taken = true; return Data([7]) }
        link.begin("Open Mail", live: false)
        link.take(["ev": "done", "outcome": "done", "summary": "ok", "actions": 1, "secs": 1])
        wait("the end") { events.contains { if case .done = $0 { true } else { false } } }
        RunLoop.main.run(until: Date().addingTimeInterval(0.3))
        XCTAssertFalse(taken)
    }

    func testVideoOnlyWithTheSettingAndJPEGWhenItFails() throws {
        try pair()
        var frames = 0, jpegs = 0
        client.onVideo = { _, _, _ in frames += 1 }
        client.onFrame = { _, _, _ in jpegs += 1 }
        client.send(.decodes(video: true))
        client.send(.view(.live))
        wait("looking") { pictures.wants.last == .live }
        XCTAssertFalse(pictures.videos.contains(true), "off until it is turned on")
        defaults.set(true, forKey: PhoneLink.Setting.video)
        link.apply()
        wait("video") { pictures.videos.last == true && pictures.asks == [true] }
        pictures.onVideo?(VideoFrame(sets: [Data([1]), Data([2])], data: Data([3])))
        wait("a frame") { frames == 1 }
        pictures.onNoVideo?()
        wait("JPEG again") { pictures.videos.last == false }
        pictures.onPicture?(Data([1]))
        wait("a JPEG") { jpegs == 1 }
        XCTAssertEqual(pictures.wants.last, .live)
    }

    func testAWeakNetworkAsksForSmallerPictures() throws {
        // The gateway's clock is turned by hand and the phone never says that
        // a picture arrived: how busy this Mac is does not matter.
        let lock = NSLock()
        var now = 100.0, shown = 0
        link.clock = { lock.withLock { now } }
        client.says = false
        client.onFrame = { _, _, _ in shown += 1 }
        try pair()
        client.send(.view(.live))
        wait("full size") { pictures.wants.last == .live && pictures.grades.last == 0 }
        try XCTUnwrap(link.gateway).show(jpeg: Data(count: 30_000))
        wait("a picture on its way") { shown == 1 }
        // Not in the first 5 s, and then after 3 s for each step.
        lock.withLock { now += 5.1 }
        wait("fewer pictures") { pictures.grades.last == 1 }
        XCTAssertFalse(events.contains(.weak(true)), "they are as sharp as before")
        lock.withLock { now += 3.1 }
        wait("smaller ones") { pictures.grades.last == 2 }
        wait("the phone knows") { events.contains(.weak(true)) }
        XCTAssertEqual(pictures.wants.last, .live)
        XCTAssertEqual(PhoneScreen.most(.live, Grade(0)).width, 1920)
        XCTAssertEqual(PhoneScreen.most(.live, Grade(0)).fps, 24)
        for v in [Viewing.small, .large, .live] {
            let all = (0...3).map { PhoneScreen.most(v, Grade($0)) }
            let widths = all.map { $0.width }
            // The first step takes pictures away, not sharpness.
            XCTAssertEqual(widths[0], widths[1])
            XCTAssertLessThan(all[1].fps, all[0].fps)
            XCTAssertEqual(Array(widths[1...]), Set(widths).sorted(by: >), "smaller each time")
            XCTAssertTrue(all.allSatisfy { $0.width % 2 == 0 && $0.fps >= 2 })
        }
    }

    /// Drawn here, never recorded: 3456 x 2160 with a line of small text.
    private func screen(_ words: String) throws -> CVPixelBuffer {
        var p: CVPixelBuffer?
        CVPixelBufferCreate(nil, 3456, 2160, kCVPixelFormatType_32BGRA, [kCVPixelBufferIOSurfacePropertiesKey: [:]] as CFDictionary, &p)
        let b = try XCTUnwrap(p)
        CVPixelBufferLockBaseAddress(b, [])
        defer { CVPixelBufferUnlockBaseAddress(b, []) }
        let c = try XCTUnwrap(CGContext(data: CVPixelBufferGetBaseAddress(b), width: 3456, height: 2160, bitsPerComponent: 8, bytesPerRow: CVPixelBufferGetBytesPerRow(b), space: CGColorSpace(name: CGColorSpace.sRGB)!,
                                        bitmapInfo: CGImageAlphaInfo.noneSkipFirst.rawValue | CGBitmapInfo.byteOrder32Little.rawValue))
        c.setFillColor(.white)
        c.fill(CGRect(x: 0, y: 0, width: 3456, height: 2160))
        // The top left quarter is red.
        c.setFillColor(CGColor(srgbRed: 1, green: 0, blue: 0, alpha: 1))
        c.fill(CGRect(x: 0, y: 1080, width: 1728, height: 1080))
        NSGraphicsContext.current = NSGraphicsContext(cgContext: c, flipped: false)
        for y in stride(from: 20, to: 1060, by: 34) { (words as NSString).draw(at: NSPoint(x: 1760, y: CGFloat(y)), withAttributes: [.font: NSFont.systemFont(ofSize: 26)]) }
        NSGraphicsContext.current = nil
        return b
    }

    func testAPartIsCutFromThePictureThatWentOut() throws {
        let s = PhoneScreen(), px = try screen("Báo giá tháng 12 cho chị Lan, 14.500.000 đồng, giao thứ sáu")
        s.windows = { [("Finder", 1)] }
        var whole: Data?
        let lock = NSLock()
        s.onPicture = { d in lock.withLock { whole = d } }
        func part(_ a: Area, _ g: Grade = Grade(), most: Int = .max) -> Data? {
            let e = expectation(description: "part")
            var out: Data?
            s.part(a, g, most: most) { out = $0; e.fulfill() }
            wait(for: [e], timeout: 5)
            return out
        }
        XCTAssertNil(part(Area(x: 0, y: 0, w: 0.5, h: 0.5)), "nothing was recorded yet")
        s.queue.sync { s.arrived(px) }
        let all = try XCTUnwrap(NSBitmapImageRep(data: try XCTUnwrap(lock.withLock { whole })))
        XCTAssertEqual(all.pixelsWide, 1600)
        XCTAssertEqual(all.pixelsHigh, 1000)
        // The right place, counted from the top left.
        let red = try XCTUnwrap(NSBitmapImageRep(data: try XCTUnwrap(part(Area(x: 0.1, y: 0.1, w: 0.2, h: 0.2)))))
        XCTAssertEqual(red.pixelsWide, 692, accuracy: 2)
        let c = try XCTUnwrap(red.colorAt(x: 300, y: 200)?.usingColorSpace(.sRGB))
        XCTAssertGreaterThan(c.redComponent, 0.9)
        // The same red as in the whole picture.
        XCTAssertEqual(c.greenComponent, try XCTUnwrap(all.colorAt(x: 300, y: 200)?.usingColorSpace(.sRGB)).greenComponent, accuracy: 0.02)
        let began = Date(), text = Area(x: 0.5, y: 0.5, w: 0.4, h: 0.4)
        let d = try XCTUnwrap(part(text)), took = Date().timeIntervalSince(began)
        XCTAssertEqual(try XCTUnwrap(NSBitmapImageRep(data: d)).pixelsWide, 1384, accuracy: 2)
        print("MEASURE 3456 px screen: whole 1600 px \(whole?.count ?? 0) bytes; part of 2.5x \(d.count) bytes in \(Int(took * 1000)) ms; of 5x \(part(Area(x: 0.6, y: 0.6, w: 0.2, h: 0.2))?.count ?? 0) bytes; weak \(part(text, Grade(3))?.count ?? 0) bytes")
        // Dense text: it still has to fit, and to be sharper than the whole is there.
        let room = try XCTUnwrap(lock.withLock { whole }).count, fits = try XCTUnwrap(part(text, most: room))
        XCTAssertLessThanOrEqual(fits.count, room)
        let width = try XCTUnwrap(NSBitmapImageRep(data: fits)).pixelsWide
        XCTAssertGreaterThan(Double(width), 1600 * 0.4 * 1.15)
        print("MEASURE the same part in at most \(room) bytes: \(fits.count) bytes, \(width) px")
        XCTAssertNil(part(text, most: 1000), "nothing rather than something worse")
        if let to = ProcessInfo.processInfo.environment["PHONE_SHOTS"] { try fits.write(to: URL(fileURLWithPath: to + "/fits.jpg")); try d.write(to: URL(fileURLWithPath: to + "/part.jpg")); try XCTUnwrap(whole).write(to: URL(fileURLWithPath: to + "/whole.jpg")) }
    }

    /// An app that the user leaves out: neither its picture nor a part of it,
    /// nor a part of the one before it was there.
    func testNoPartWhileAnExcludedAppIsOnTheScreen() throws {
        UserDefaults.standard.register(defaults: ["excludedApps": "1Password"])
        defer { UserDefaults.standard.register(defaults: ["excludedApps": ""]) }
        let s = PhoneScreen(), px = try screen("x")
        var there = false, pictures = 0
        s.windows = { there ? [("Finder", 1), ("1Password", 2)] : [("Finder", 1)] }
        s.onPicture = { _ in pictures += 1 }
        func part() -> Data? {
            let e = expectation(description: "part")
            var out: Data?
            s.part(Area(x: 0, y: 0, w: 0.5, h: 0.5), Grade(), most: .max) { out = $0; e.fulfill() }
            wait(for: [e], timeout: 5)
            return out
        }
        s.queue.sync { s.arrived(px) }
        XCTAssertNotNil(part())
        there = true
        XCTAssertNil(part(), "opened since the picture was taken")
        there = false
        XCTAssertNil(part(), "the picture from then is gone")
        there = true
        s.queue.sync { s.arrived(px) }
        XCTAssertEqual(pictures, 1)
        XCTAssertNil(part())
        there = false
        s.queue.sync { s.arrived(px) }
        XCTAssertNotNil(part())
    }

    func testCloserIsPassedOnAndGoesWithJPEGs() throws {
        defaults.set(true, forKey: PhoneLink.Setting.video)
        try pair()
        XCTAssertTrue(events.contains { if case .ready(let i) = $0 { i.can(.closer) && i.can(.mic) } else { false } })
        client.send(.decodes(video: true))
        client.send(.view(.large))
        wait("video") { pictures.videos.last == true }
        client.send(.closer(Area(x: 0, y: 0, w: 0.4, h: 0.4)))
        wait("sharper, no video") { pictures.closers.last == true && pictures.videos.last == false }
        client.send(.closer(nil))
        wait("as before") { pictures.closers.last == false && pictures.videos.last == true }
        XCTAssertEqual(PhoneLink.line(["ev": "turn", "secs": 3.2, "average": -31.4, "peak": -12.0, "mic": "phone", "how": "sent"]), "iPhone turn: 3.2 s of sound, average -31 dB, peak -12 dB, microphone phone, sent")
    }

    func testHelpsOnlyWhenNothingArrives() throws {
        let t = Date()
        func unreached(_ reached: Double?, after s: Double) -> Bool { PhoneLink.unreached(codeSince: t, reached: reached.map(t.addingTimeInterval), now: t.addingTimeInterval(s)) }
        XCTAssertFalse(PhoneLink.unreached(codeSince: nil, reached: nil, now: t))
        XCTAssertFalse(unreached(nil, after: 19))
        XCTAssertTrue(unreached(nil, after: 21))
        XCTAssertTrue(unreached(-60, after: 21), "that was before this code")
        XCTAssertFalse(unreached(5, after: 21))
        // Any knock counts, also one that is not let in.
        turnOn()
        XCTAssertNil(link.reached)
        var l = try XCTUnwrap(link.pairingLink())
        l.code = "wrong"
        client.pair(l, name: "Test iPhone")
        wait("a knock") { link.reached != nil }
        XCTAssertTrue(link.phones.isEmpty)
        // Every line is there in Vietnamese, and none blames this Mac's own permission.
        XCTAssertTrue(PhoneSettings.causes.allSatisfy { Lang.vi[$0] != nil })
        XCTAssertEqual(PhoneSettings.causes.filter { $0.contains("Local Network") }.count, 1)
        XCTAssertTrue(PhoneSettings.causes[0].hasPrefix("On the iPhone"))
    }

    /// The countdown may answer only a card that a hands-free task never shows.
    func testNoCountdownOnCardsOfTasksFromAPhone() {
        defaults.set(12, forKey: "holdCountdown")
        XCTAssertEqual(HoldCard.seconds("confirm", defaults), 12)
        for k in ["confirm_unchecked", "needs_you", "permission"] { XCTAssertEqual(HoldCard.seconds(k, defaults), 0, k) }
        defaults.set(-1, forKey: "holdCountdown")
        XCTAssertEqual(HoldCard.seconds("confirm", defaults), 0)
    }

    func testTurningOffClosesEverything() throws {
        try pair()
        defaults.set(false, forKey: PhoneLink.Setting.on)
        link.apply()
        wait("dropped") { !online }
        XCTAssertNil(link.gateway)
        XCTAssertNil(Talking.elsewhere)
        XCTAssertEqual(link.phones.count, 1, "the phone stays paired")
    }

    func testTheCodeCanBeScanned() throws {
        turnOn()
        let url = try XCTUnwrap(link.pairingLink()).url.absoluteString
        let img = try XCTUnwrap(PhoneSettings.qr(url)?.cgImage(forProposedRect: nil, context: nil, hints: nil))
        let n = img.width * 6
        let g = try XCTUnwrap(CGContext(data: nil, width: n, height: n, bitsPerComponent: 8, bytesPerRow: 0, space: CGColorSpaceCreateDeviceGray(), bitmapInfo: 0))
        g.interpolationQuality = .none
        g.draw(img, in: CGRect(x: 0, y: 0, width: n, height: n))
        let found = CIDetector(ofType: CIDetectorTypeQRCode, context: nil)?.features(in: CIImage(cgImage: g.makeImage()!)).compactMap { ($0 as? CIQRCodeFeature)?.messageString }
        XCTAssertEqual(found, [url])
    }

    /// Pictures of the Settings page and the question, drawn off screen:
    /// PHONE_SHOTS=folder.
    func testPictures() throws {
        guard let to = ProcessInfo.processInfo.environment["PHONE_SHOTS"] else { throw XCTSkip("no folder for pictures") }
        func draw<V: View>(_ v: V, _ size: NSSize, _ name: String) throws {
            let h = NSHostingView(rootView: v.defaultAppStorage(defaults).environment(\.colorScheme, .light))
            // Never ordered in: nothing appears on the display.
            let w = NSWindow(contentRect: NSRect(origin: .zero, size: size), styleMask: [.titled], backing: .buffered, defer: false)
            w.isReleasedWhenClosed = false
            w.appearance = NSAppearance(named: .aqua)
            w.contentView = h
            h.layoutSubtreeIfNeeded()
            RunLoop.main.run(until: Date().addingTimeInterval(0.5))
            let r = try XCTUnwrap(h.bitmapImageRepForCachingDisplay(in: h.bounds))
            h.cacheDisplay(in: h.bounds, to: r)
            try XCTUnwrap(r.representation(using: .png, properties: [:])).write(to: URL(fileURLWithPath: to).appendingPathComponent(name))
        }
        try pair()
        let code = (link: try XCTUnwrap(link.pairingLink()), until: Date().addingTimeInterval(120))
        try draw(Form { PhoneSettings(link: link, code: code) }.formStyle(.grouped).background(Color(nsColor: .windowBackgroundColor)), NSSize(width: 520, height: 900), "mac-settings.png")
        try draw(Form { Section { PhoneSettings.help } }.formStyle(.grouped).background(Color(nsColor: .windowBackgroundColor)), NSSize(width: 520, height: 220), "mac-help.png")
        link.confirm(name: "iPhone của An", digits: "482 916") { _ in }
        wait("question") { link.asking != nil }
        try draw(PhoneQuestion(link: link).background(Color(nsColor: .windowBackgroundColor)), NSSize(width: 380, height: 260), "mac-question.png")
    }
}
