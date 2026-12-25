import AppKit
import AVFoundation
import Gateway
import IOKit.ps
import IOKit.pwr_mgt
import Network
import OxidiveLink
import SwiftUI
import SystemConfiguration

/// What the phones may have Oxidive do. Main thread. Strings that come back
/// say why it was not done.
protocol PhoneDriver: AnyObject {
    var phoneCanUndo: Bool { get }
    var phoneTaskRuns: Bool { get }
    var phoneTaskPaused: Bool { get }
    /// Not a pause that ends by itself once the user lets go of the mouse.
    var phoneTaskPausedForGood: Bool { get }
    func phoneTask(_ text: String) -> String?
    func phoneSays(_ text: String) -> String?
    func phoneCorrected(_ text: String) -> String?
    func phoneStop()
    func phoneUndo()
    func phoneAnswer(_ go: Bool)
    func phonePause(_ on: Bool)
    func phoneSavesRecipe() -> String?
    func phoneListens(_ on: Bool)
    func phoneVoice(_ v: VoiceInput)
    /// Words of an earlier turn are still being written down; how long that
    /// can take at most. Nil when none are.
    var phoneHearing: Double? { get }
    func phoneNotice(_ text: String)
}

extension PhoneDriver {
    var phoneTaskPausedForGood: Bool { phoneTaskPaused }
}

/// The iPhone app's way into Oxidive. Off until it is turned on in Settings;
/// until then nothing listens and no key is made.
final class PhoneLink: ObservableObject, GatewayHost {
    static let shared = PhoneLink()

    enum Setting {
        static let on = "phoneLink", home = "phoneHome", away = "phoneTailscale", control = "phoneControl", awake = "phoneAwake"
        /// H.264 in place of JPEG. Off until measured to be better.
        static let video = "phoneVideo"
        static let thumbs = "phoneThumbs"
    }
    /// A phone that wants in, and the digits both screens show. No digits:
    /// whether phones may see the screen again after it was stopped twice.
    struct Asking: Equatable { var name: String; var digits: String? }

    weak var driver: PhoneDriver?
    /// Whether macOS lets Oxidive use the mouse and keyboard. Asks nothing.
    var trusted: () -> Bool = AXIsProcessTrusted
    /// Whether the lock screen is up, or another user has the screen.
    var screenLocked: () -> Bool = PhoneLink.lockedNow
    /// Tests turn the gateway's clock by hand.
    var clock: (() -> Double)?
    var now: (() -> Date)?
    /// The pairing question appeared, moved or went.
    var onQuestion: (() -> Void)?
    /// A small picture of what a task ended in. Tests give one of their own.
    var picture: () async -> Data? = { PhoneThumbs.wanted ? await PhoneThumbs.take() : nil }
    /// Where the runs are kept.
    var runs = PhoneRuns.dir
    private var watch: FolderWatch?
    private var began: Date?
    @Published private(set) var phones: [Phone] = []
    @Published private(set) var here: Set<String> = []
    @Published private(set) var asking: Asking?
    /// The screen was stopped twice here: it stays off until it is allowed here.
    @Published private(set) var held = false
    @Published private(set) var controlling: String?
    @Published private(set) var addresses: [Address] = []
    @Published private(set) var problem: String?
    /// A phone could not be taken off the list.
    @Published private(set) var notRemoved: String?
    /// When a phone last got as far as this Mac, let in or not.
    @Published private(set) var reached: Date?

    private let defaults: UserDefaults
    private let folder: URL
    private let pictures: PhonePictures
    private let sink: InputSink
    /// Tests give addresses of their own.
    private let hosts: () -> [String]
    private let port: UInt16
    private(set) var gateway: Gateway?
    private var story = PhoneStory()
    private lazy var turns = PhoneTurns(busy: { [weak self] in self?.driver?.phoneHearing }, out: { [weak self] v in
        guard let self else { return }
        driver?.phoneVoice(v)
        if v == .end { asksNext = true }
        if v == .drop { asksNext = false }
    })
    /// Starting, stopping and changing addresses wait for the network.
    private let work = DispatchQueue(label: "oxidive.phones")
    private var monitor: NWPathMonitor?
    private var answer: ((Bool) -> Void)?
    private var panel: QuestionPanel?
    /// The same rules as for a question card: no key within a second, no click
    /// within 0.4 s of its appearing.
    let question = QuestionGuard()
    /// From just before the Mac sleeps until it is awake: nothing is open.
    private var asleep = false
    private var keptSaid: [PhoneHand.Kept: Date] = [:]
    private var pausedForHand = false
    /// The last task came from a phone, so the reply is spoken there.
    private var fromPhone = false, asks = false
    private var assertion: IOPMAssertionID = 0
    private var timer: Timer?
    private let lock = NSLock()
    private var _info = MacInfo(name: "Mac", language: "en-US")

    init(defaults: UserDefaults = .standard, folder: URL? = nil, pictures: PhonePictures = PhoneScreen(), sink: InputSink = PhoneHand(), port: UInt16 = 47600, hosts: (() -> [String])? = nil) {
        self.defaults = defaults
        self.folder = folder ?? FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent("Library/Application Support/Oxidive/phones")
        self.pictures = pictures
        self.sink = sink
        self.port = port
        self.hosts = hosts ?? {
            (defaults.object(forKey: Setting.home) as? Bool ?? true ? Interfaces.home() : [])
                + (defaults.object(forKey: Setting.away) as? Bool ?? true ? [Interfaces.resolve("tailscale")].compactMap { $0 } : [])
        }
        let c = DistributedNotificationCenter.default()
        for (n, on) in [("com.apple.screenIsLocked", true), ("com.apple.screenIsUnlocked", false)] {
            c.addObserver(forName: .init(n), object: nil, queue: .main) { [weak self] _ in self?.refresh(locked: on) }
        }
        // Another user takes the screen, or gives it back.
        for (n, on) in [(NSWorkspace.sessionDidResignActiveNotification, true), (NSWorkspace.sessionDidBecomeActiveNotification, false)] {
            NSWorkspace.shared.notificationCenter.addObserver(forName: n, object: nil, queue: .main) { [weak self] _ in self?.refresh(locked: on ? true : nil) }
        }
        (sink as? PhoneHand)?.kept = { [weak self] why in DispatchQueue.main.async { self?.notSent(why) } }
    }

    /// Off until the user wants it: what a window shows may be private.
    private var thumbs: Bool { defaults.bool(forKey: Setting.thumbs) }
    var on: Bool { defaults.bool(forKey: Setting.on) }

    /// Brings everything in line with the settings. Main thread.
    func apply() {
        let runs = runs, keep = thumbs
        DispatchQueue.global(qos: .utility).async { [weak self] in
            // Phones drop their copies when the list says that there is none.
            if PhoneThumbs.tidy(keep: keep, in: runs) { self?.tellHistory() }
        }
        guard on else { return shut() }
        refresh()
        if gateway == nil {
            do {
                var c = Gateway.Config(hosts: [], folder: try StateFolder(folder))
                c.port = port
                if let clock { c.clock = clock }
                if let now { c.now = now }
                // Never what was typed or said: only who came and went.
                c.log = { [weak self] e in
                    switch e["ev"] as? String {
                    case "reached": DispatchQueue.main.async { self?.reached = Date() }
                    case "voice", nil: break
                    case "turn": Log.app(Self.line(e))
                    case "grade": Log.app("iPhone link: grade \(e["level"] ?? ""), seen after \(e["took_ms"] ?? "") ms, \(e["waiting"] ?? "") on the way")
                    case let ev?: Log.app("iPhone link: \(ev) \(e["reason"] ?? e["phone"] ?? "")")
                    }
                }
                let g = try Gateway(c, host: self)
                gateway = g
                held = g.held
                pictures.onPicture = { [weak g] in g?.show(jpeg: $0) }
                pictures.onVideo = { [weak g] in g?.show(video: $0) }
                pictures.onNoVideo = { [weak g] in g?.offersVideo(false) }
                pictures.onStopped = { [weak g] in g?.picturesStopped() }
                // The gateway remembers a stop, so nothing is recorded for that.
                pictures.again()
                Talking.elsewhere = { [weak self] in self?.speak($0) ?? false }
            } catch {
                problem = error is StateFolder.Unsafe ? L("The files of the iPhone link belong to another user of this Mac, so it stays off.") : String(format: L("Phones cannot connect: %@"), error.localizedDescription)
                return
            }
            let m = NWPathMonitor()
            m.pathUpdateHandler = { [weak self] _ in DispatchQueue.main.async { self?.listen() } }
            m.start(queue: work)
            monitor = m
            timer = Timer.scheduledTimer(withTimeInterval: 30, repeats: true) { [weak self] _ in self?.keepAwake(); self?.refresh(); self?.heal() }
        }
        gateway?.offersVideo(defaults.bool(forKey: Setting.video))
        watchRuns()
        listen()
        keepAwake()
        readPhones()
    }

    /// How a turn from a phone went, for the log. Never the words.
    static func line(_ e: [String: Any]) -> String {
        String(format: "iPhone turn: %.1f s of sound, average %.0f dB, peak %.0f dB, microphone %@, %@", e["secs"] as? Double ?? 0, e["average"] as? Double ?? -96, e["peak"] as? Double ?? -96, e["mic"] as? String ?? "unknown", e["how"] as? String ?? "")
    }

    private func shut() {
        monitor?.cancel()
        monitor = nil
        timer?.invalidate()
        timer = nil
        Talking.elsewhere = nil
        turns.clear()
        watch = nil
        (pictures.onPicture, pictures.onVideo, pictures.onNoVideo, pictures.onStopped) = (nil, nil, nil, nil)
        pictures.want(.none, Grade(), video: false, closer: false)
        // Now, not after whatever is still opening.
        if let g = gateway { gateway = nil; g.stop() }
        settle(false)
        driver?.phoneListens(false)
        (addresses, here, controlling, problem, notRemoved, held) = ([], [], nil, nil, nil, false)
        keepAwake()
    }

    /// The addresses to be open now.
    private func places() -> [String] { asleep ? [] : hosts() }

    /// Closes at once what is no longer wanted, phones and all, then opens
    /// the addresses this Mac has now.
    private func listen() {
        guard let g = gateway else { return }
        let want = places()
        g.keep(only: want)
        round += 1
        let mine = round
        addresses.removeAll { !want.contains($0.host) }
        work.async { [weak self] in
            // A later wish is waiting: this one must not open anything.
            guard let self, DispatchQueue.main.sync(execute: { self.round == mine }) else { return }
            var bad = want.isEmpty ? L("This Mac is not on a network that phones may use.") : nil
            do {
                try g.listen(on: want)
            } catch {
                bad = (error as? POSIXError)?.code == .EADDRINUSE ? L("Another program uses the port.") : String(format: L("Phones cannot connect: %@"), error.localizedDescription)
            }
            let now = g.addresses
            DispatchQueue.main.async {
                guard self.gateway === g, self.round == mine else { return }
                (self.addresses, self.problem) = (now, bad)
            }
        }
    }

    /// An address that could not be opened, or failed since, is tried again.
    private func heal() {
        guard let g = gateway else { return }
        let want = Set(places())
        work.async { [weak self] in
            if !want.isSubset(of: g.addresses.map(\.host)) { DispatchQueue.main.async { self?.listen() } }
        }
    }

    /// Reads again what phones are told about this Mac.
    func refresh(locked: Bool? = nil) {
        let l = locked ?? screenLocked()
        let i = MacInfo(name: SCDynamicStoreCopyComputerName(nil, nil) as String? ?? "Mac", language: Prefs.voiceLanguage, pictures: PhoneScreen.allowed,
                        control: (defaults.object(forKey: Setting.control) as? Bool ?? true) && trusted(), locked: l, can: Feature.allCases)
        let changed = lock.withLock { defer { _info = i }; return _info != i }
        guard changed else { return }
        gateway?.infoChanged()
        if !i.control { gateway?.endControl() }
    }

    static func lockedNow() -> Bool {
        let s = CGSessionCopyCurrentDictionary() as? [String: Any]
        return s?["CGSSessionScreenIsLocked"] as? Bool ?? false || !(s?["kCGSSessionOnConsoleKey"] as? Bool ?? false)
    }

    var whyLocked: String { L("This Mac is locked. Unlock it there first; Stop still works.") }

    var whyStopped: String { L("The screen was stopped on the Mac. Speaking and Stop still work. To see it again, close this app and open it again.") }
    var whyHeld: String { L("The screen was stopped twice on the Mac. It stays off until someone allows it there, in the Oxidive menu. Speaking and Stop still work.") }

    /// A press or words were kept from the Mac: the phone is told, not once
    /// per key.
    private func notSent(_ why: PhoneHand.Kept) {
        guard Date().timeIntervalSince(keptSaid[why] ?? .distantPast) > 3 else { return }
        keptSaid[why] = Date()
        gateway?.tell(.notice(Self.words(why)))
    }

    static func words(_ why: PhoneHand.Kept) -> String {
        switch why {
        case .own: L("One of Oxidive's own windows is there. It can only be used at the Mac.")
        case .dialog: L("Not sent: macOS is asking something. Only someone at the Mac can answer it.")
        case .password: L("Not sent: macOS is asking for a password. It can only be typed at the Mac.")
        }
    }

    // MARK: phones

    /// Looking makes no folder: a Mac that never turned this on has none.
    private var store: PhoneStore? { FileManager.default.fileExists(atPath: folder.path) ? (try? StateFolder(folder)).map(PhoneStore.init) : nil }
    func readPhones() { phones = store?.all ?? [] }
    func revoke(_ p: Phone) {
        do {
            if let g = gateway { try g.revoke(p.id) } else { try PhoneStore(folder: StateFolder(folder)).revoke(p.id) }
            notRemoved = nil
        } catch {
            notRemoved = String(format: L("%@ could not be taken off the list. It is cut off until Oxidive starts again. Remove it once more."), p.name)
        }
        readPhones()
    }

    func pairingLink() -> PairingLink? {
        guard let g = gateway, !addresses.isEmpty else { return nil }
        return try? g.pairingLink()
    }

    /// A code has been on the screen for a while and nothing has even tried
    /// to connect: time for some help. This goes only by what arrives.
    static func unreached(codeSince shown: Date?, reached: Date?, now: Date) -> Bool {
        guard let shown, now.timeIntervalSince(shown) >= 20 else { return false }
        return reached.map { $0 < shown } ?? true
    }

    func confirm(name: String, digits: String, answer: @escaping (Bool) -> Void) {
        DispatchQueue.main.async { [self] in
            // One question at a time: a second phone has to try again.
            guard asking == nil, !info.locked else { return answer(false) }
            self.answer = answer
            question.show(at: ProcessInfo.processInfo.systemUptime)
            asking = Asking(name: String(name.prefix(60)), digits: digits)
            ask()
        }
    }

    /// Asks here whether phones may see the screen again. From the menu and
    /// Settings; the answer has the rules of the pairing question.
    func askToShow() {
        guard held, gateway != nil, asking == nil, !info.locked, !PhoneHand.pressing else { return }
        answer = { [weak self] yes in if yes { self?.gateway?.allowPictures() } }
        question.show(at: ProcessInfo.processInfo.systemUptime)
        asking = Asking(name: "", digits: nil)
        ask()
    }

    func confirmOver() { DispatchQueue.main.async { self.settle(nil) } }

    /// The button that says yes: pressed by a hand at this Mac, that
    /// has had time to see the question.
    func approve() {
        guard !PhoneHand.pressing, question.clickCounts(at: ProcessInfo.processInfo.systemUptime, byMouse: NSApp?.currentEvent?.type == .leftMouseUp) else { return }
        settle(true)
    }

    /// Where the question is, from the top left of the screen.
    var questionAt: [CGRect] {
        guard let p = panel, p.isVisible, let s = NSScreen.screens.first else { return [] }
        return [CGRect(x: p.frame.minX, y: s.frame.height - p.frame.maxY, width: p.frame.width, height: p.frame.height)]
    }

    /// `nil`: there is nobody left to answer.
    func settle(_ yes: Bool?) {
        let a = answer
        (answer, asking) = (nil, nil)
        question.end()
        if let p = panel {
            NotificationCenter.default.removeObserver(self, name: NSWindow.didMoveNotification, object: p)
            p.orderOut(nil)
            panel = nil
            onQuestion?()
        }
        guard let yes else { return }
        a?(yes)
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.5) { [weak self] in self?.readPhones() }
    }

    private func ask() {
        // Tests answer for themselves.
        guard driver != nil, self === PhoneLink.shared else { return }
        let p = QuestionPanel(contentRect: NSRect(x: 0, y: 0, width: 380, height: 250), styleMask: [.titled, .nonactivatingPanel], backing: .buffered, defer: false)
        p.question = question
        p.title = asking?.digits == nil ? L("Screen on iPhones") : L("Connect an iPhone")
        p.level = .floating
        p.isReleasedWhenClosed = false
        p.sharingType = Windows.sharing
        p.contentView = NSHostingView(rootView: PhoneQuestion(link: self))
        p.center()
        p.orderFrontRegardless()
        panel = p
        question.show(at: ProcessInfo.processInfo.systemUptime)
        NotificationCenter.default.addObserver(self, selector: #selector(questionMoved), name: NSWindow.didMoveNotification, object: p)
        onQuestion?()
    }

    @objc private func questionMoved() { onQuestion?() }

    // MARK: from Oxidive, on the main thread

    private func tell(_ all: [MacEvent]) { for e in all { gateway?.tell(e) } }

    func begin(_ text: String, live: Bool) {
        fromPhone = asks || asksNext
        asksNext = false
        // Two at one mouse would fight over it: whoever gave the task handed it over.
        if controlling != nil { gateway?.endControl() }
        guard gateway != nil else { return }
        began = Date()
        watchRuns()
        // What Oxidive adds for the model is not the user's sentence.
        tell(story.begin(L(text.components(separatedBy: "\n\n")[0]), live: live))
        if fromPhone { gateway?.beginReply() }
    }

    func take(_ e: [String: Any]) {
        guard gateway != nil else { return }
        tell(story.take(e, display: CGDisplayBounds(CGMainDisplayID()).size))
        if e["ev"] as? String == "done", e["actions"] as? Int ?? 0 > 0, let at = began { keepPicture(at) }
        // The Mac reads nothing out, but the phone has a switch of its own.
        if e["ev"] as? String == "done", fromPhone, Prefs.replyVoice == "off", let s = e["summary"] as? String, !s.isEmpty { _ = speak(.words(s)) }
    }

    /// Recordings deleted on this Mac go from the phones at once. There is no
    /// folder before the first task.
    private func watchRuns() {
        guard gateway != nil, watch == nil else { return }
        watch = FolderWatch(runs) { [weak self] over in
            guard let self else { return }
            PhoneThumbs.tidy(keep: thumbs, in: runs)
            tellHistory()
            if over { DispatchQueue.main.async { self.watch = nil } }
        }
    }

    /// Any thread but the main one: it reads files.
    private func tellHistory() {
        let all = PhoneRuns.latest(in: runs)
        DispatchQueue.main.async { self.gateway?.tell(.history(all)) }
    }

    private func keepPicture(_ at: Date) {
        began = nil
        guard thumbs else { return }
        let take = picture, runs = runs
        Task.detached(priority: .utility) { [weak self] in
            // At once: the user may go on to something else.
            guard let d = await take() else { return }
            var id: String?
            // The core may still be writing the end of its file.
            for _ in 0..<10 {
                id = PhoneThumbs.newest(since: at, in: runs)
                if id != nil { break }
                try? await Task.sleep(for: .milliseconds(200))
            }
            // It may have been turned off meanwhile.
            guard let self, let id, thumbs, (try? PhoneThumbs.write(d, id, in: runs)) != nil else { return }
            tellHistory()
        }
    }

    func heard(_ text: String, done: Bool) {
        guard gateway != nil else { return }
        tell(story.heard(text, done: done))
    }

    /// The phone's turn came to nothing; `why` when there is something to do about it.
    func unheard(_ why: String?) {
        gateway?.tell(.heard("", done: true))
        if let why { gateway?.tell(.notice(why)) }
        asksNext = false
    }

    /// A phone's turn had no words in it. The next task is not that phone's.
    func nothingSaid() { unheard(nil) }

    /// Asks the phone back, in words and aloud.
    func ask(_ question: String) {
        asksNext = false
        gateway?.tell(.notice(question))
        if let g = gateway, g.canSpeak { g.reply(text: question) }
    }

    /// True when a phone gets the voice.
    private func speak(_ s: Talking.Said) -> Bool {
        guard fromPhone, let g = gateway, g.canSpeak else { return false }
        switch s {
        case .begin: g.beginReply()
        case .sound(let d): g.reply(d)
        case .words(let t): g.reply(text: t)
        }
        return true
    }

    // MARK: GatewayHost, on the gateway's queue

    /// Never waits for the main thread: that one waits for the gateway.
    var info: MacInfo { lock.withLock { _info } }
    var hand: InputSink { sink }

    func obey(_ c: PhoneCommand, reply: @escaping (MacEvent) -> Void) {
        let runs = runs, keep = thumbs
        switch c {
        case .history: DispatchQueue.global().async { PhoneThumbs.tidy(keep: keep, in: runs); reply(.history(PhoneRuns.latest(in: runs))) }
        case .run(let id): DispatchQueue.global().async { if let r = PhoneRuns.run(id, in: runs) { reply(.run(r)) } }
        case .thumb(let id): DispatchQueue.global().async { reply(.thumb(id: id, PhoneThumbs.read(id, in: runs))) }
        case .recipes: DispatchQueue.global().async { reply(.recipes(PhoneRuns.recipes())) }
        default: DispatchQueue.main.async { self.drive(c, reply) }
        }
    }

    private func drive(_ c: PhoneCommand, _ reply: @escaping (MacEvent) -> Void) {
        guard let d = driver, gateway != nil else { return }
        // A task that starts within this call is the phone's.
        asks = true
        defer { asks = false }
        var no: String?
        switch c {
        case .start(let t): no = d.phoneTask(t)
        case .say(let t): no = d.phoneSays(t)
        case .correct(let t):
            no = d.phoneCorrected(t)
            // It may start a moment later, once the first try has ended.
            if no == nil { asksNext = true }
        case .recipe(let n): no = Recipes.match(n) == nil ? L("That recipe is not on the Mac any more.") : d.phoneTask(n)
        case .saveRecipe(let id):
            if let r = story.receipt, r.id == id, r.recipe, !d.phoneTaskRuns { no = d.phoneSavesRecipe() } else { no = L("Another task has run since then, so nothing was saved.") }
            if no == nil { DispatchQueue.global().async { reply(.recipes(PhoneRuns.recipes())) } }
        case .stop: d.phoneStop()
        case .resume:
            if d.phoneTaskPaused {
                pausedForHand = false
                if controlling != nil { gateway?.endControl() }
                d.phonePause(false)
            }
        case .undo(let id):
            // The Mac takes back its last task, whichever that is: it has to
            // be the one that the person sees on the phone.
            if story.receipt?.id != id {
                no = L("Another task has run since then, so nothing was undone.")
            } else if d.phoneCanUndo, story.receipt?.undo == true {
                d.phoneUndo()
            } else {
                no = L("There is nothing left to undo.")
            }
        case .hold(let id, let go): if story.answer(id, go: go) != nil { d.phoneAnswer(go) }
        default: break
        }
        if let no { reply(.notice(no)) }
    }

    /// The next task to start is the phone's, however late.
    private var asksNext: Bool {
        get { nextUntil > Date() }
        set { nextUntil = newValue ? Date().addingTimeInterval(20) : .distantPast }
    }
    private var nextUntil = Date.distantPast
    /// Counts the wishes for open addresses. Main thread.
    private var round = 0

    func voice(_ v: VoiceInput) {
        DispatchQueue.main.async { [self] in
            guard gateway != nil else { return }
            turns.take(v)
        }
    }

    /// The words of a turn have been handed on, or were not wanted.
    func turnOver() { DispatchQueue.main.async { [self] in turns.free() } }

    func presence(_ p: Presence) {
        DispatchQueue.main.async { [self] in
            guard gateway != nil else { return }
            here = Set(p.phones.map(\.id))
            readPhones()
            pictures.want(p.viewing, p.grade, video: p.video, closer: p.closer)
            driver?.phoneListens(p.listening)
        }
    }

    func picturesAgain(for phones: [Phone]) {
        DispatchQueue.main.async { [self] in
            guard gateway != nil else { return }
            pictures.again()
            guard !phones.isEmpty else { return }
            driver?.phoneNotice(String(format: L("%@ can see this Mac's screen again."), phones.map(\.name).joined(separator: ", ")))
        }
    }
    func picturesHeld(_ on: Bool) {
        DispatchQueue.main.async { [self] in
            guard gateway != nil else { return }
            held = on
            if on { driver?.phoneNotice(L("iPhones do not see the screen until you allow it in the Oxidive menu.")) }
        }
    }
    func nextPicture(key: Bool) { pictures.next(key: key) }
    func part(_ a: Area, _ grade: Grade, most: Int, done: @escaping (Data?) -> Void) { pictures.part(a, grade, most: most, done: done) }

    func control(by phone: Phone?, finished: Bool) {
        DispatchQueue.main.async { [self] in
            controlling = phone?.name
            guard let d = driver else { return }
            if let phone {
                // Oxidive and a person at the same mouse would fight over it.
                if d.phoneTaskRuns && !d.phoneTaskPausedForGood { pausedForHand = true; d.phonePause(true) }
                d.phoneNotice(String(format: L("%@ is using this Mac's mouse and keyboard."), phone.name))
            } else if finished, pausedForHand {
                pausedForHand = false
                if d.phoneTaskRuns { d.phonePause(false) }
            }
            // Dropped off: the task waits until someone says so.
        }
    }

    func endControl() { gateway?.endControl() }

    /// The Mac goes to sleep or Oxidive quits: no button may stay pressed, no
    /// port open and no phone connected. Returns when that is so.
    func letGo(quitting: Bool) {
        guard !quitting else { gateway?.stop(); return }
        asleep = true
        listen()
    }

    /// Phones come back by themselves.
    func woke() {
        guard asleep else { return }
        asleep = false
        refresh()
        listen()
    }

    // MARK: helpers

    /// While plugged in, if wanted: a sleeping Mac answers no phone.
    private func keepAwake() {
        let plugged = IOPSGetProvidingPowerSourceType(nil)?.takeUnretainedValue() as String? == kIOPMACPowerKey
        let want = on && gateway != nil && plugged && (defaults.object(forKey: Setting.awake) as? Bool ?? false)
        if want, assertion == 0 {
            IOPMAssertionCreateWithName(kIOPMAssertPreventUserIdleSystemSleep as CFString, IOPMAssertionLevel(kIOPMAssertionLevelOn), "Oxidive waits for the iPhone app" as CFString, &assertion)
        } else if !want, assertion != 0 {
            IOPMAssertionRelease(assertion)
            assertion = 0
        }
    }

    /// PCM16 mono 16 kHz, as the Mac's recognizer takes it.
    static func buffer(_ pcm: Data) -> AVAudioPCMBuffer? {
        let n = pcm.count / 2
        guard n > 0, let f = AVAudioFormat(standardFormatWithSampleRate: 16000, channels: 1), let b = AVAudioPCMBuffer(pcmFormat: f, frameCapacity: AVAudioFrameCount(n)), let out = b.floatChannelData?[0] else { return nil }
        b.frameLength = AVAudioFrameCount(n)
        pcm.withUnsafeBytes { raw in for i in 0..<n { out[i] = Float(Int16(littleEndian: raw.loadUnaligned(fromByteOffset: i * 2, as: Int16.self))) / 32768 } }
        return b
    }
}

/// Asks whether a phone may connect. Keys and clicks already on their way are
/// no answer, as on the bar's question card.
final class QuestionPanel: NSPanel {
    var question: QuestionGuard?
    override func sendEvent(_ e: NSEvent) { if question?.lets(e, typing: false) ?? true { super.sendEvent(e) } }
    override func performKeyEquivalent(with e: NSEvent) -> Bool { question?.lets(e, typing: false) ?? true ? super.performKeyEquivalent(with: e) : true }
}
