import FakeMac
import Gateway
@testable import Oxidive
import OxidiveLink
import ScriptedPhone
import SwiftUI
import XCTest

/// What must stop when it is turned off, when the Mac is locked and when it
/// sleeps. Loopback, a list instead of the mouse, files in a temporary folder.
final class PhoneAttackTests: XCTestCase {
    private final class Driver: PhoneDriver {
        var log: [String] = []
        var phoneCanUndo = false, phoneTaskRuns = false, phoneTaskPaused = false
        var phoneHearing: Double?
        func phoneTask(_ t: String) -> String? { log.append("task"); return nil }
        func phoneSays(_ t: String) -> String? { nil }
        func phoneCorrected(_ t: String) -> String? { nil }
        func phoneStop() { log.append("stop") }
        func phoneUndo() {}
        func phoneAnswer(_ go: Bool) {}
        func phonePause(_ on: Bool) {}
        func phoneSavesRecipe() -> String? { nil }
        func phoneListens(_ on: Bool) {}
        func phoneVoice(_ v: VoiceInput) { if case .sound = v { return }; log.append("voice \(v)") }
        var said: [String] = []
        func phoneNotice(_ t: String) { log.append("notice"); said.append(t) }
    }
    private final class Pictures: PhonePictures {
        var onPicture: ((Data) -> Void)?, onVideo: ((VideoFrame) -> Void)?, onNoVideo: (() -> Void)?
        var onStopped: (() -> Void)?
        var agains = 0
        func again() { agains += 1 }
        var last = Viewing.none
        /// Parts that were asked for, and what answers them; nil: at once, with nothing.
        let lock = NSLock()
        private var _parts = 0
        var parts: Int { lock.withLock { _parts } }
        var hold: ((@escaping (Data?) -> Void) -> Void)?
        func want(_ v: Viewing, _ g: Grade, video: Bool, closer: Bool) { last = v }
        func part(_ a: Area, _ grade: Grade, most: Int, done: @escaping (Data?) -> Void) { lock.withLock { _parts += 1 }; if let hold { hold(done) } else { done(nil) } }
        func next(key: Bool) {}
    }
    private var folder: URL!, suite = "", defaults: UserDefaults!, link: PhoneLink!, driver = Driver(), pictures = Pictures(), phone: ScriptedPhone!, hand: PhoneHand!
    private var hosts = ["127.0.0.1"], status = ScriptedPhone.Status.off, pressed: [CGEvent] = [], events: [MacEvent] = [], saved: PairedMac?

    override func setUp() {
        folder = FileManager.default.temporaryDirectory.appendingPathComponent("pa-\(UUID().uuidString)")
        suite = "pa-\(UUID().uuidString)"
        defaults = UserDefaults(suiteName: suite)
        let h = PhoneHand(), lock = NSLock()
        h.post = { [weak self] e in lock.withLock { self?.pressed.append(e) } }
        h.location = { .zero }
        h.windows = { [] }
        h.secure = { nil }
        hand = h
        link = PhoneLink(defaults: defaults, folder: folder, pictures: pictures, sink: h, port: 0, hosts: { [unowned self] in hosts })
        link.trusted = { true }
        link.screenLocked = { false }
        link.runs = folder.appendingPathComponent("runs")
        link.picture = { nil }
        link.driver = driver
        phone = ScriptedPhone(queue: .main)
        phone.onStatus = { [weak self] in self?.status = $0 }
        phone.onEvent = { [weak self] in self?.events.append($0) }
        phone.onPaired = { [weak self] in self?.saved = $0 }
    }
    override func tearDown() {
        phone.disconnect()
        defaults.set(false, forKey: PhoneLink.Setting.on)
        link.apply()
        run(0.1)
        defaults.removePersistentDomain(forName: suite)
        try? FileManager.default.removeItem(at: folder)
    }
    private func run(_ s: Double) { RunLoop.main.run(until: Date().addingTimeInterval(s)) }
    private func wait(_ ok: () -> Bool) -> Bool { let end = Date().addingTimeInterval(8); while !ok() { if Date() > end { return false }; run(0.01) }; return true }
    private var online: Bool { if case .online = status { true } else { false } }
    private func pair() throws {
        defaults.set(true, forKey: PhoneLink.Setting.on)
        link.apply()
        XCTAssertTrue(wait { !link.addresses.isEmpty })
        phone.pair(try XCTUnwrap(link.pairingLink()), name: "t")
        XCTAssertTrue(wait { link.asking != nil })
        link.settle(true)
        XCTAssertTrue(wait { online && link.here.count == 1 })
    }
    /// Where the Mac is now: each start takes another port here.
    private func reconnect(_ m: PairedMac?) throws {
        var m = try XCTUnwrap(m)
        m.addresses = link.addresses
        phone.connect(m)
        XCTAssertTrue(wait { online })
    }
    private func answers(_ port: UInt16) -> Bool {
        let s = socket(AF_INET, SOCK_STREAM, 0)
        defer { close(s) }
        var a = sockaddr_in()
        (a.sin_family, a.sin_port, a.sin_addr.s_addr) = (sa_family_t(AF_INET), port.bigEndian, inet_addr("127.0.0.1"))
        return withUnsafePointer(to: &a) { $0.withMemoryRebound(to: sockaddr.self, capacity: 1) { connect(s, $0, socklen_t(MemoryLayout<sockaddr_in>.size)) == 0 } }
    }

    func testBothPlacesOffClosesThePort() throws {
        try pair()
        let port = link.addresses[0].port
        hosts = []
        link.apply()
        run(1.5)
        XCTAssertTrue(link.addresses.isEmpty, "Settings say that nothing listens")
        XCTAssertFalse(answers(port), "the port is still open")
        XCTAssertFalse(online, "the phone is still connected")
        phone.send(.start(task: "x"))
        run(0.5)
        XCTAssertFalse(driver.log.contains("task"), "a task was still taken")
    }

    func testALockedMacShowsAndTakesNothing() throws {
        try pair()
        phone.send(.view(.large))
        phone.send(.control(on: true))
        XCTAssertTrue(wait { link.controlling != nil && pictures.last == .large })
        link.refresh(locked: true)
        run(0.5)
        XCTAssertEqual(pictures.last, Viewing.none, "the screen is still recorded for the phone")
        XCTAssertNil(link.controlling, "the phone still has the mouse and keyboard")
        let n = pressed.count
        phone.send(.click(.left, count: 1, x: 0.5, y: 0.5, mods: []))
        phone.send(.type(text: "x"))
        run(0.5)
        XCTAssertEqual(pressed.count, n, "pressed and typed on a locked Mac")
        // No new task and no yes, and the phone is told why. Stop works.
        phone.send(.control(on: true))
        for c in [PhoneCommand.start(task: "x"), .say(text: "x"), .correct(text: "x"), .recipe(name: "x"), .resume, .undo(id: "x")] { phone.send(c) }
        phone.send(.stop)
        XCTAssertTrue(wait { driver.log.contains("stop") })
        XCTAssertFalse(driver.log.contains("task"))
        XCTAssertNil(link.controlling)
        XCTAssertTrue(wait { events.contains(.notice(link.whyLocked)) })
        // It goes on by itself, the mouse only when asked for again.
        link.refresh(locked: false)
        XCTAssertTrue(wait { pictures.last == .large })
        XCTAssertNil(link.controlling)
        phone.send(.control(on: true))
        XCTAssertTrue(wait { link.controlling != nil })
        phone.send(.start(task: "x"))
        XCTAssertTrue(wait { driver.log.contains("task") })
    }

    func testNobodyPairsWithALockedMac() throws {
        defaults.set(true, forKey: PhoneLink.Setting.on)
        link.apply()
        XCTAssertTrue(wait { !link.addresses.isEmpty })
        link.refresh(locked: true)
        phone.pair(try XCTUnwrap(link.pairingLink()), name: "t")
        XCTAssertTrue(wait { status == .refused(.denied) })
        XCTAssertNil(link.asking)
    }

    /// The question about a new phone has the rules of a question card.
    func testAPressAlreadyOnItsWayLetsNoPhoneIn() throws {
        defaults.set(true, forKey: PhoneLink.Setting.on)
        link.apply()
        XCTAssertTrue(wait { !link.addresses.isEmpty })
        phone.pair(try XCTUnwrap(link.pairingLink()), name: "t")
        XCTAssertTrue(wait { link.asking != nil })
        let t = ProcessInfo.processInfo.systemUptime
        link.approve()
        XCTAssertNotNil(link.asking, "at once is too soon")
        XCTAssertFalse(link.question.accepts(at: t + 0.5, isRepeat: false))
        XCTAssertTrue(link.question.accepts(at: t + 2, isRepeat: false))
        run(0.5)
        link.approve()
        XCTAssertNil(link.asking)
        XCTAssertTrue(wait { online })
    }

    func testAPhoneThatCannotBeRemovedIsCutOffAndItIsSaid() throws {
        try pair()
        try FileManager.default.setAttributes([.posixPermissions: 0o500], ofItemAtPath: folder.path)
        link.revoke(try XCTUnwrap(link.phones.first))
        XCTAssertTrue(wait { status == .refused(.revoked) })
        XCTAssertEqual(link.phones.count, 1)
        XCTAssertNotNil(link.notRemoved)
        try FileManager.default.setAttributes([.posixPermissions: 0o700], ofItemAtPath: folder.path)
        link.revoke(try XCTUnwrap(link.phones.first))
        XCTAssertTrue(link.phones.isEmpty)
        XCTAssertNil(link.notRemoved)
    }

    // MARK: a part in full detail, and pictures stopped at the Mac

    private static let jpeg = Data(repeating: 7, count: 5000)

    /// Each part costs the Mac up to five pictures of a sharp recording.
    func testPlacesAskedForInAFloodAreNotAllMade() throws {
        try pair()
        phone.send(.view(.large))
        XCTAssertTrue(wait { pictures.last == .large })
        pictures.onPicture?(Self.jpeg)
        run(0.2)
        let n = pictures.parts, began = Date()
        var i = 0
        while Date().timeIntervalSince(began) < 2 {
            for _ in 0..<20 { i += 1; phone.send(.closer(Area(x: Double(i % 50) / 100, y: 0, w: 0.3, h: 0.3))) }
            run(0.02)
        }
        run(0.3)
        print("MEASURE flood of \(i) places in 2 s: \(pictures.parts - n) parts made")
        XCTAssertLessThanOrEqual(pictures.parts - n, 12, "about four a second")
        XCTAssertTrue(online)
    }

    /// A part that was being made when the phone was removed, the Mac locked
    /// or the pictures stopped goes nowhere.
    func testAPartOnItsWayGoesNowhereOnceThePhoneMaySeeNothing() throws {
        for what in ["sent", "removed", "locked", "stopped", "off"] {
            tearDown()
            setUp()
            (events, driver, status) = ([], Driver(), .off)
            link.driver = driver
            var late: ((Data?) -> Void)?, got = 0
            pictures = Pictures()
            let h = hand!
            link = PhoneLink(defaults: defaults, folder: folder, pictures: pictures, sink: h, port: 0, hosts: { [unowned self] in hosts })
            link.trusted = { true }
            link.screenLocked = { false }
            link.runs = folder.appendingPathComponent("runs")
            link.picture = { nil }
            link.driver = driver
            phone.onPart = { _, _, _, _ in got += 1 }
            let lock = NSLock()
            pictures.hold = { d in lock.withLock { late = d } }
            try pair()
            phone.send(.view(.large))
            phone.send(.closer(Area(x: 0, y: 0, w: 0.3, h: 0.3)))
            XCTAssertTrue(wait { pictures.last == .large })
            pictures.onPicture?(Self.jpeg)
            XCTAssertTrue(wait { lock.withLock { late != nil } }, what)
            switch what {
            case "removed": link.revoke(try XCTUnwrap(link.phones.first)); XCTAssertTrue(wait { !online })
            case "locked": link.refresh(locked: true); run(0.3)
            case "stopped": pictures.onStopped?(); run(0.3)
            case "off": defaults.set(false, forKey: PhoneLink.Setting.on); link.apply(); run(0.3)
            default: break
            }
            lock.withLock { late }?(Data(repeating: 1, count: 100))
            run(0.5)
            XCTAssertEqual(got, what == "sent" ? 1 : 0, what)
        }
    }

    private var info: MacInfo? { events.compactMap { if case .ready(let i) = $0 { i } else { nil } }.last }
    private func looks() throws {
        try pair()
        phone.send(.again(now: false))
        phone.send(.view(.small))
        XCTAssertTrue(wait { pictures.last == .small })
    }
    private func stop() {
        pictures.onStopped?()
        XCTAssertTrue(wait { pictures.last == Viewing.none && info?.stopped == true })
    }
    private func seeAgain(_ name: String = "t") -> String { String(format: L("%@ can see this Mac's screen again."), name) }

    /// Whoever sits at the Mac stopped the pictures: when a phone gets them
    /// back, it is said here, each time and with its name.
    func testTheMacSaysThatAPhoneSeesTheScreenAgain() throws {
        var now = Date()
        link.now = { now }
        try looks()
        for n in 1...2 {
            stop()
            XCTAssertNil(info?.held)
            phone.send(.again(now: true))
            XCTAssertTrue(wait { pictures.last == .small && driver.said.filter { $0 == self.seeAgain() }.count == n }, "\(driver.said)")
            // Asking for what it has says nothing more.
            phone.send(.again(now: true))
            run(0.2)
            XCTAssertEqual(driver.said.count, n)
            now += 301
        }
        XCTAssertFalse(link.held, "more than five minutes apart")
    }

    /// Stopped twice within five minutes: no phone gets them until someone at
    /// the Mac says so, whatever it sends, also after Oxidive began anew.
    func testASecondStopHoldsUntilItIsAllowedAtTheMac() throws {
        var now = Date()
        link.now = { now }
        try looks()
        stop()
        phone.send(.again(now: true))
        XCTAssertTrue(wait { pictures.last == .small })
        now += 299
        stop()
        XCTAssertTrue(wait { link.held && info?.held == true })
        func refused(_ what: String) {
            for c in [PhoneCommand.again(now: true), .view(.large), .closer(Area(x: 0, y: 0, w: 0.3, h: 0.3)), .control(on: true), .again(now: true)] { phone.send(c) }
            run(0.4)
            XCTAssertEqual(pictures.last, Viewing.none, what)
            XCTAssertNil(link.controlling, what)
        }
        refused("asked")
        XCTAssertTrue(events.contains(.notice(link.whyHeld)), "the phone is told why")
        // An hour later, and after a restart.
        now += 3600
        refused("later")
        let again = PhoneLink(defaults: defaults, folder: folder, pictures: pictures, sink: hand, port: 0, hosts: { [unowned self] in hosts })
        let mac = saved
        phone.disconnect()
        link.letGo(quitting: true)
        (again.trusted, again.screenLocked, again.runs, again.picture, again.driver, again.now) = ({ true }, { false }, link.runs, { nil }, driver, { now })
        link = again
        link.apply()
        XCTAssertTrue(wait { !link.addresses.isEmpty })
        XCTAssertTrue(link.held)
        try reconnect(mac)
        phone.send(.again(now: false))
        refused("after a restart")
        // The question has the rules of a question card.
        let said = driver.said.count
        link.refresh(locked: true)
        link.askToShow()
        XCTAssertNil(link.asking, "not on a locked Mac")
        link.refresh(locked: false)
        link.askToShow()
        XCTAssertNotNil(link.asking)
        XCTAssertNil(link.asking?.digits)
        link.approve()
        XCTAssertNotNil(link.asking, "at once is too soon")
        link.settle(false)
        refused("said no")
        link.askToShow()
        run(0.5)
        link.approve()
        XCTAssertNil(link.asking)
        XCTAssertTrue(wait { pictures.last == .large && !link.held })
        XCTAssertTrue(wait { info?.held == nil && info?.stopped == nil })
        XCTAssertEqual(driver.said.count, said + 1)
        XCTAssertEqual(driver.said.last, seeAgain())
        // It counts from the beginning: one stop is one stop.
        stop()
        phone.send(.again(now: true))
        XCTAssertTrue(wait { pictures.last == .large })
    }

    /// One stop is kept over a restart too, and the phone may ask.
    func testAStopIsKeptOverARestart() throws {
        try looks()
        stop()
        let mac = saved
        phone.disconnect()
        defaults.set(false, forKey: PhoneLink.Setting.on)
        link.apply()
        defaults.set(true, forKey: PhoneLink.Setting.on)
        link.apply()
        XCTAssertTrue(wait { !link.addresses.isEmpty })
        XCTAssertFalse(link.held)
        events = []
        try reconnect(mac)
        phone.send(.again(now: false))
        phone.send(.view(.small))
        run(0.4)
        XCTAssertEqual(pictures.last, Viewing.none)
        XCTAssertEqual(info?.stopped, true)
        phone.send(.again(now: true))
        XCTAssertTrue(wait { pictures.last == .small })
    }

    /// Nobody is at a locked Mac to see that a phone looks again.
    func testALockedMacDoesNotBringThePicturesBack() throws {
        try looks()
        stop()
        link.refresh(locked: true)
        XCTAssertTrue(wait { info?.locked == true })
        events = []
        phone.send(.again(now: true))
        XCTAssertTrue(wait { events.contains(.notice(link.whyLocked)) && info?.stopped == true })
        link.refresh(locked: false)
        run(0.4)
        XCTAssertEqual(pictures.last, Viewing.none, "it came back by itself after unlocking")
        XCTAssertFalse(driver.said.contains(seeAgain()))
        phone.send(.again(now: true))
        XCTAssertTrue(wait { pictures.last == .small })
    }

    /// Turned off while someone speaks into the phone: the turn has to end at
    /// the Mac too, or it takes the user to be speaking for ever.
    func testTurningOffInMidSentenceEndsTheTurn() throws {
        try pair()
        phone.send(.voiceStart(turn: 1))
        XCTAssertTrue(wait { driver.log.contains("voice begin") })
        defaults.set(false, forKey: PhoneLink.Setting.on)
        link.apply()
        run(0.5)
        XCTAssertEqual(driver.log.last, "voice drop")
    }

    /// Bar, cards, Settings and menus answer to the hand at the Mac only.
    func testNothingReachesOxidiveItself() throws {
        let h = PhoneHand(), all = CGRect(x: 0, y: 0, width: 1000, height: 500)
        var out: [CGEvent] = [], told: [PhoneHand.Kept] = []
        h.post = { out.append($0) }
        h.display = { all }
        h.location = { CGPoint(x: 500, y: 200) }
        h.secure = { nil }
        h.kept = { told.append($0) }
        let mine = PhoneHand.Window(owner: "Oxidive", rect: CGRect(x: 400, y: 100, width: 200, height: 200), own: true), page = PhoneHand.Window(owner: "Safari", rect: all)
        func click(_ x: Double) { h.button(.left, down: true, count: 1, x: x, y: 0.4, mods: []); h.button(.left, down: false, count: 1, x: x, y: 0.4, mods: []) }
        h.windows = { [mine, page] }
        click(0.5)
        h.scroll(dx: 0, dy: 0.1)
        XCTAssertEqual(out.count, 0)
        XCTAssertEqual(told, [.own, .own])
        click(0.1)
        XCTAssertEqual(out.count, 2, "beside it")
        h.windows = { [page, mine] }
        click(0.5)
        XCTAssertEqual(out.count, 4, "another window covers it")
        // The keyboard is in one of its windows, or a menu is open.
        for set in [PhoneHand.Own.window, PhoneHand.Own.menu] {
            set(true)
            h.type("a")
            h.key(try XCTUnwrap(Key("return")), down: true, mods: [])
            XCTAssertEqual(out.count, 4)
            set(false)
        }
        // A password that macOS asks for; web pages and the Terminal are fine.
        h.secure = { "com.apple.systempreferences" }
        told = []
        h.type("a")
        XCTAssertEqual(out.count, 4)
        XCTAssertEqual(told, [.password])
        h.windows = { [PhoneHand.Window(owner: "SecurityAgent", rect: mine.rect), page] }
        h.type("a")
        click(0.5)
        XCTAssertEqual(out.count, 4)
        XCTAssertEqual(told, [.password, .dialog, .dialog])
        h.windows = { [page, mine] }
        h.secure = { "com.apple.Safari" }
        h.type("a")
        XCTAssertEqual(out.count, 6)
        // What still gets as far as Oxidive's windows ends there.
        XCTAssertNil(PhoneHand.forWindows(try XCTUnwrap(NSEvent(cgEvent: out[0]))))
        let real = try XCTUnwrap(CGEvent(keyboardEventSource: nil, virtualKey: 36, keyDown: true))
        XCTAssertNotNil(PhoneHand.forWindows(try XCTUnwrap(NSEvent(cgEvent: real))))
        // Shortcuts as well.
        h.windows = { [] }
        XCTAssertFalse(PhoneHand.Own.byPhone(49))
        h.key(try XCTUnwrap(Key("space")), down: true, mods: [.option])
        XCTAssertTrue(PhoneHand.Own.byPhone(49))
    }

    /// These cover the screen while a task runs; the phone clicks what is under them.
    func testClicksPassThroughTheOverlay() {
        let w = Windows.overlay(EmptyView()), full = CGRect(x: 0, y: 0, width: 100, height: 100)
        XCTAssertGreaterThan(w.windowNumber, 0)
        XCTAssertEqual(PhoneHand.Own.rects(w.windowNumber, full), [full])
        PhoneHand.Own.passesThrough(w)
        XCTAssertEqual(PhoneHand.Own.rects(w.windowNumber, full), [])
        let n = w.windowNumber
        w.setFrame(NSRect(x: 0, y: 0, width: 300, height: 200), display: false)
        w.orderOut(nil)
        XCTAssertEqual(w.windowNumber, n)
        // Of the bar only what is drawn.
        let bar = Windows.overlay(EmptyView()), pill = CGRect(x: 10, y: 10, width: 5, height: 5)
        PhoneHand.Own.bar(bar, [pill])
        XCTAssertEqual(PhoneHand.Own.rects(bar.windowNumber, full), [pill])
    }

    /// Words that go nowhere are not "sent": the phone is told why, once.
    func testThePhoneHearsThatItsWordsWereKeptBack() throws {
        try pair()
        phone.send(.control(on: true))
        XCTAssertTrue(wait { link.controlling != nil })
        let n = pressed.count
        for (why, set) in [(PhoneHand.Kept.dialog, { self.hand.windows = { [PhoneHand.Window(owner: "SecurityAgent", rect: CGRect(x: 0, y: 0, width: 10, height: 10))] } }),
                           (.password, { self.hand.windows = { [] }; self.hand.secure = { "com.apple.SecurityAgent" } })] as [(PhoneHand.Kept, () -> Void)] {
            set()
            for _ in 0..<3 { phone.send(.type(text: "abc")) }
            XCTAssertTrue(wait { events.contains(.notice(PhoneLink.words(why))) }, "\(why)")
            run(0.3)
            XCTAssertEqual(events.filter { $0 == .notice(PhoneLink.words(why)) }.count, 1)
        }
        XCTAssertEqual(pressed.count, n)
        hand.secure = { nil }
        phone.send(.type(text: "a"))
        XCTAssertTrue(wait { pressed.count > n })
    }

    func testTheLockScreenGetsNothing() {
        let h = PhoneHand()
        var n = 0
        h.post = { _ in n += 1 }
        h.windows = { [PhoneHand.Window(owner: "loginwindow", rect: CGRect(x: 0, y: 0, width: 9000, height: 9000))] }
        h.type("a")
        h.button(.left, down: true, count: 1, x: 0.5, y: 0.5, mods: [])
        XCTAssertEqual(n, 0)
    }

    func testTestsWriteNothingIntoTheRealLog() {
        XCTAssertFalse(Log.dir.path.contains("Library/Logs"), Log.dir.path)
    }

    func testAnExcludedAppIsNotInThePicture() throws {
        // For this run only: nothing is saved.
        let app = "Secret App"
        UserDefaults.standard.register(defaults: ["excludedApps": "1Password, \(app)"])
        defer { UserDefaults.standard.register(defaults: ["excludedApps": ""]) }
        XCTAssertTrue(PhoneScreen.excluded(app.uppercased()))
        XCTAssertFalse(PhoneScreen.excluded("") || PhoneScreen.excluded("Some Other App"))
        XCTAssertTrue(PhoneScreen.shows([("Finder", 1), (app, 2)], without: []))
        XCTAssertFalse(PhoneScreen.shows([("Finder", 1), (app, 2)], without: [2]))
        XCTAssertTrue(PhoneScreen.shows([(app, 2), (app, 3)], without: [2]), "a second copy")
    }

    func testSleepClosesThePort() throws {
        try pair()
        let port = link.addresses[0].port
        link.letGo(quitting: false)
        run(0.5)
        XCTAssertFalse(answers(port), "the port is still open")
        XCTAssertFalse(online, "the phone is still connected")
        // Whatever changes on the network, it stays shut until the Mac wakes.
        link.apply()
        run(1)
        XCTAssertFalse(answers(port) || online)
        link.woke()
        XCTAssertTrue(wait { !link.addresses.isEmpty })
    }
}
