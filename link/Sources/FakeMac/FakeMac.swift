import CoreGraphics
import Foundation
import Gateway
import OxidiveLink
import Video

/// Stands in for the Mac app: scripted tasks, a drawn screen and a mouse and
/// keyboard that only write down what they were told.
public final class FakeMac: GatewayHost {
    public struct Options {
        public var vietnamese = true
        /// Seconds per step.
        public var pace = 1.0
        /// Answers the pairing question after this long; nil leaves it open.
        public var confirmAfter: Double? = 0
        public var allow = true
        /// The screen changes all the time, this often a second.
        public var moving = 0.0
        /// Before each of these steps (from 0) the mail task waits.
        public var holds = [3]
        public var name = "MacBook Pro"
        /// Video for a phone that can show it.
        public var video = false
        /// Says nothing of what it can do, as the first release.
        public var old = false
        public init() {}
    }

    struct Script {
        struct Step { var text: String; var app: FakeScreen.App; var at: CGPoint }
        var task: String, steps: [Step], saying: [String], result: String
        var ask = "", refused = "", undo = false
        var ends = Outcome.done
        /// Before the second step the user has to sign in.
        var needs: String?
    }

    public weak var gateway: Gateway?
    public let sink = FakeHand()
    public var hand: InputSink { sink }
    public var info: MacInfo { queue.sync { MacInfo(name: o.name, language: o.vietnamese ? "vi-VN" : "en-US", control: controlAllowed, locked: locked, can: o.old ? nil : Feature.allCases) } }
    public func part(_ a: Area, _ grade: Grade, most: Int, done: @escaping (Data?) -> Void) { queue.async { done(self.sharp.part(self.scene, a, grade, most: most)) } }
    public var controlAllowed = true
    /// What a phone's mouse and keyboard did, for the log; never what was typed.
    public var log: (([String: Any]) -> Void)?
    private var locked = false

    // For tests: what the host was told.
    private let lock = NSLock()
    private var _asked: [(name: String, digits: String)] = [], _voice: [VoiceInput] = [], _presence = Presence(), _commands: [PhoneCommand] = [], _control: [String] = []
    public var asked: [(name: String, digits: String)] { lock.withLock { _asked } }
    public var voiceInputs: [VoiceInput] { lock.withLock { _voice } }
    public var lastPresence: Presence { lock.withLock { _presence } }
    public var commands: [PhoneCommand] { lock.withLock { _commands } }
    public var controlLog: [String] { lock.withLock { _control } }
    public var answer: ((Bool) -> Void)?

    private let o: Options
    private let queue = DispatchQueue(label: "oxidive.fake")
    private let screen = FakeScreen()
    private lazy var sharp = FakeScreen(scale: 5)
    private var scene = FakeScreen.Scene()
    private var run = 0
    private var began = Date()
    private var script: Script?
    private var running = false, paused = false
    private var at = 0
    private var parked: (() -> Void)?
    private var steps: [RunStep] = []
    private var hold: Hold?
    private var past: [PastRun] = []
    private var recipes: [SavedRecipe] = []
    private var last: Script?
    private var words = 0, bytes = 0
    private var speaking = 0
    private var timer: DispatchSourceTimer?

    public init(_ o: Options = Options()) {
        self.o = o
        scene.vi = o.vietnamese
        sink.changed = { [weak self] n in
            guard let self else { return }
            let at = sink.pointer
            log?(["ev": "hand", "what": n, "x": (at.x * 1000).rounded() / 1000, "y": (at.y * 1000).rounded() / 1000])
            queue.async { self.moved(n) }
        }
        let now = Date()
        past = [
            PastRun(id: "r1", task: t("Bật giao diện tối cho Mac", "Turn on dark mode"), at: now.addingTimeInterval(-5400), secs: 6, outcome: .done, picture: true, steps: dark.steps.map { RunStep($0.text) }),
            PastRun(id: "r2", task: t("Mở báo giá tháng 11", "Open the November quote"), at: now.addingTimeInterval(-90000), secs: 4, outcome: .done, steps: find.steps.map { RunStep($0.text) }),
        ]
        recipes = [SavedRecipe(name: t("Gửi báo giá mới nhất", "Send the latest quote"), steps: 4, asks: true), SavedRecipe(name: t("Bật giao diện tối", "Turn on dark mode"), steps: 3, asks: false)]
    }

    public func start(_ g: Gateway) {
        gateway = g
        if o.video { g.offersVideo(true) }
        queue.async { self.draw() }
        guard o.moving > 0 else { return }
        let t = DispatchSource.makeTimerSource(queue: queue)
        t.schedule(deadline: .now(), repeating: 1 / o.moving, leeway: .milliseconds(5))
        var owed = 0.0
        t.setEventHandler { [weak self] in
            guard let self else { return }
            owed += grade.rate
            guard owed >= 1 else { return }
            owed -= 1
            scene.tick += 1
            draw()
        }
        t.resume()
        timer = t
    }

    private func t(_ vi: String, _ en: String) -> String { o.vietnamese ? vi : en }
    private func tell(_ e: MacEvent) { gateway?.tell(e) }
    private func draw() {
        guard streaming else { return gateway?.show(jpeg: screen.jpeg(scene, grade)) ?? () }
        if let px = screen.pixels(scene, grade) { source.changed(px) }
    }
    private var streaming = false
    /// For tests: whether video is being made.
    public var encodes: Bool { queue.sync { streaming } }
    private lazy var source = {
        let s = VideoSource(queue: queue)
        s.onFrame = { [weak self] in self?.gateway?.show(video: $0) }
        s.onFailure = { [weak self] in self?.gateway?.offersVideo(false) }
        return s
    }()
    public func nextPicture(key: Bool) { queue.async { self.source.next(key: key) } }
    private var grade = Grade()
    private var thumbs: [String: Data] = [:]
    private var lastResult = ""

    /// As if someone locked or unlocked it. Pictures go on on purpose: a phone
    /// must not show them.
    public func lockScreen(_ on: Bool) { queue.async { self.lock(on) } }
    private func lock(_ on: Bool) {
        guard locked != on else { return }
        locked = on
        if on { was = scene.app; scene.app = .locked } else { scene.app = was }
        gateway?.infoChanged()
        draw()
    }
    private var was = FakeScreen.App.files
    /// As if someone stopped the recording from macOS's menu. Pictures go on
    /// on purpose: no phone may get them.
    public func stopPictures() { gateway?.picturesStopped() }
    public func picturesAgain(for phones: [Phone]) { queue.async { self.draw() } }

    // MARK: scripts

    private var mail: Script {
        Script(task: t("Gửi báo giá mới nhất cho chị Lan", "Send Lan the latest quote"), steps: [
            .init(text: t("Tìm file báo giá mới nhất", "Find the latest quote"), app: .files, at: CGPoint(x: 340, y: 100)),
            .init(text: t("Soạn thư cho Lan Phạm", "Write to Lan Phạm"), app: .mail, at: CGPoint(x: 300, y: 184)),
            .init(text: t("Đính kèm Bao-gia-T12.pdf", "Attach Bao-gia-T12.pdf"), app: .mail, at: CGPoint(x: 215, y: 226)),
            .init(text: t("Gửi thư", "Send the message"), app: .mail, at: CGPoint(x: 496, y: 60)),
        ], saying: [t("Mình đang xem thư mục Báo giá, sắp theo ngày.", "I am looking at the Quotes folder, by date."), t("Bao-gia-T12.pdf là bản mới nhất. Mình soạn thư cho Lan Phạm.", "Bao-gia-T12.pdf is the newest. I am writing to Lan Phạm."), t("Mình đính kèm file rồi sẽ hỏi bạn trước khi gửi.", "I attach the file, then ask you before sending.")],
        result: t("Đã gửi báo giá tháng 12 cho Lan Phạm.", "Sent the December quote to Lan Phạm."), ask: t("Gửi thư này cho Lan Phạm?", "Send this message to Lan Phạm?"), refused: t("Chưa gửi thư. Bản nháp vẫn còn trong Mail.", "Nothing was sent. The draft is still in Mail."))
    }
    private var dark: Script {
        Script(task: t("Bật giao diện tối cho Mac", "Turn on dark mode"), steps: [
            .init(text: t("Mở Cài đặt hệ thống", "Open System Settings"), app: .settings, at: CGPoint(x: 150, y: 96)),
            .init(text: t("Chọn Giao diện", "Choose Appearance"), app: .settings, at: CGPoint(x: 160, y: 122)),
            .init(text: t("Chọn Tối", "Choose Dark"), app: .settings, at: CGPoint(x: 444, y: 136)),
        ], saying: [t("Mình mở Cài đặt hệ thống.", "I am opening System Settings.")], result: t("Mac đã chuyển sang giao diện tối.", "Your Mac is in dark mode now."), undo: true)
    }
    private var find: Script {
        Script(task: t("Mở báo giá tháng 11", "Open the November quote"), steps: [
            .init(text: t("Mở Finder", "Open Finder"), app: .files, at: CGPoint(x: 130, y: 114)),
            .init(text: t("Tìm Bao-gia-T11.pdf", "Find Bao-gia-T11.pdf"), app: .files, at: CGPoint(x: 250, y: 126)),
        ], saying: [t("Mình mở thư mục Báo giá.", "I am opening the Quotes folder.")], result: t("Đã mở Bao-gia-T11.pdf trên Mac.", "Opened Bao-gia-T11.pdf on your Mac."))
    }

    private func pick(_ text: String) -> Script {
        let s = text.lowercased()
        func has(_ w: String...) -> Bool { w.contains { s.contains($0) } }
        if has("tối", "toi", "dark") { return dark }
        if has("tháng 9", "thang 9", "september") {
            var f = find
            f.result = t("Không thấy báo giá tháng 9. Thư mục Báo giá chỉ có tháng 10, 11 và 12.", "There is no September quote. The folder has October, November and December only.")
            f.ends = .failed
            return f
        }
        if has("ngân hàng", "ngan hang", "bank") {
            var b = find
            b.steps[1] = .init(text: t("Mở trang ngân hàng", "Open the bank's page"), app: .login, at: CGPoint(x: 320, y: 206))
            b.needs = t("Trang này cần bạn đăng nhập", "This page needs you to sign in")
            b.result = t("Đã mở trang ngân hàng.", "Opened the bank's page.")
            return b
        }
        if has("nhiều tệp", "nhieu tep", "many files") {
            // As long as the real card can get: three names of 80 letters.
            var m = mail
            let names = (1...3).map { "Bao-cao-tai-chinh-hop-nhat-quy-4-nam-2026-ban-cuoi-cung-da-sua-lan-thu-\($0)-xong.pdf" }.joined(separator: ", ")
            m.ask = t("Sẽ xoá: \(names) và 97 mục nữa, trong “Hồ sơ kế toán năm 2026”\nNhấn cmd+backspace", "To be deleted: \(names) and 97 more, in “Accounts for the year 2026”\nPress cmd+backspace")
            return m
        }
        if has("tháng 11", "thang 11", "november") { return find }
        return mail
    }

    // MARK: the task, on `queue`

    private func start(_ text: String) {
        guard !running else { return tell(.notice(t("Oxidive đang làm việc khác.", "Oxidive is busy with another task."))) }
        run += 1
        (running, paused, at, steps, hold) = (true, false, 0, [], nil)
        var s = pick(text)
        s.task = text
        script = s
        last = s
        began = Date()
        tell(.task(text))
        tell(.heard(text, done: true))
        tell(.state(.thinking, text: t("Đang nghĩ", "Thinking"), at: 0))
        after(o.pace) { [self] in
            tell(.plan(s.steps.map(\.text)))
            step(0, approved: false)
            if text.lowercased().contains("khoá máy") || text.lowercased().contains("lock") { pause(true); lock(true); queue.asyncAfter(deadline: .now() + 8) { [weak self] in self?.lock(false) } }
        }
    }

    private func step(_ i: Int, approved: Bool) {
        guard let s = script else { return }
        at = i
        guard i < s.steps.count else { return finish(s.ends, s.result) }
        let st = s.steps[i]
        let ask = !s.ask.isEmpty && o.holds.contains(i)
        scene.app = st.app
        scene.pointer = st.at
        scene.ring = true
        scene.asking = ask && !approved || s.needs != nil && i == 1 && !approved
        scene.attached = i >= 2
        draw()
        if scene.asking {
            let h = s.needs.map { Hold(kind: .needsYou, text: $0) } ?? Hold(kind: .confirm, text: s.ask, area: FakeScreen.area(FakeScreen.send))
            hold = h
            tell(.state(.holding, text: h.text, at: i + 1))
            // No timer: this waits until the user answers.
            return tell(.hold(h))
        }
        tell(.state(.acting, text: st.text, at: i + 1))
        if i < s.saying.count { tell(.saying(s.saying[i])); if i == 0 { speak(8) } }
        after(o.pace * 2) { [self] in
            let r = RunStep(st.text, approved && ask ? .approved : .done)
            steps.append(r)
            tell(.step(r))
            step(i + 1, approved: false)
        }
    }

    private func finish(_ out: Outcome, _ text: String, denied: Bool = false) {
        log?(["ev": "done", "outcome": "\(out)"])
        guard running, let s = script else { return }
        if out == .stopped, at < s.steps.count {
            let r = RunStep(s.steps[at].text, denied ? .denied : .stopped)
            steps.append(r)
            tell(.step(r))
        }
        run += 1
        running = false
        paused = false
        if let h = hold { hold = nil; tell(.holdOver(id: h.id)) }
        if out == .stopped { hush() }
        let undo = s.undo && out == .done
        if undo { scene.dark = true }
        scene.ring = false; scene.asking = false
        draw()
        let secs = Date().timeIntervalSince(began)
        let id = randomToken(bytes: 6)
        thumbs[id] = screen.thumb(scene)
        past.insert(PastRun(id: id, task: s.task, at: began, secs: secs, outcome: out, denied: denied, picture: true, steps: steps), at: 0)
        // Like the real one: the result has an id of its own, not the run's.
        let r = Receipt(outcome: out, summary: text, secs: secs, undo: undo, recipe: out == .done)
        lastResult = r.id
        tell(.done(r))
        tell(.state(.idle, text: "", at: 0))
    }

    /// Later in this run; put off while it is paused.
    private func after(_ s: Double, _ f: @escaping () -> Void) {
        let mine = run
        queue.asyncAfter(deadline: .now() + s) { [weak self] in
            guard let self, run == mine else { return }
            if paused { parked = f } else { f() }
        }
    }

    private func pause(_ on: Bool) {
        guard running, paused != on, hold == nil else { return }
        paused = on
        if on { hush(); return tell(.state(.paused, text: t("Đã tạm dừng", "Paused"), at: at + 1)) }
        tell(.state(.acting, text: script?.steps[min(at, script!.steps.count - 1)].text ?? "", at: at + 1))
        if let f = parked { parked = nil; f() }
    }

    private func hush() { speaking += 1 }

    /// Sent twice as fast as it plays, like a model's reply.
    private func speak(_ secs: Double) {
        guard let g = gateway else { return }
        speaking += 1
        let mine = speaking, size = 2400, total = Int(secs * FakeVoice.rate) / size
        g.beginReply()
        func next(_ i: Int) {
            guard speaking == mine, i < total else { return }
            g.reply(FakeVoice.chunk(from: i * size, samples: size))
            queue.asyncAfter(deadline: .now() + 0.05) { next(i + 1) }
        }
        next(0)
    }

    private func moved(_ what: String) {
        // The phone draws the pointer itself; a click still shows here.
        scene.note = what
        draw()
    }

    /// For the memory test: nothing it wrote down is kept.
    public func forget() {
        lock.withLock { (_voice, _commands, _control) = ([], [], []) }
        sink.forget()
        queue.async { (self.thumbs, self.past) = ([:], Array(self.past.prefix(2))) }
    }

    // MARK: GatewayHost

    public func confirm(name: String, digits: String, answer: @escaping (Bool) -> Void) {
        lock.withLock { _asked.append((name, digits)); self.answer = answer }
        if let s = o.confirmAfter { queue.asyncAfter(deadline: .now() + s) { answer(self.o.allow) } }
    }
    public func confirmOver() { lock.withLock { answer = nil } }

    public func obey(_ c: PhoneCommand, reply: @escaping (MacEvent) -> Void) {
        lock.withLock { _commands.append(c) }
        queue.async { [self] in
            switch c {
            case .start(let text): start(text)
            case .correct(let text):
                if running { finish(.stopped, "") }
                start(text)
            case .say(let text):
                guard running else { return start(text) }
                tell(.heard(text, done: true))
            case .stop: finish(.stopped, t("Đã dừng giữa chừng.", "Stopped part way."))
            case .resume: pause(false)
            case .undo(let id):
                guard scene.dark, id == lastResult else { return reply(.notice(t("Mac đã làm việc khác sau đó, nên không hoàn tác gì cả.", "Another task has run since then, so nothing was undone."))) }
                scene.dark = false
                draw()
                tell(.done(Receipt(outcome: .done, summary: t("Đã hoàn tác.", "Undone."), secs: 1)))
            case .hold(let id, let go):
                guard hold?.id == id else { return }
                hold = nil
                if go { step(at, approved: true) } else { finish(.stopped, script?.refused.isEmpty == false ? script!.refused : t("Đã dừng giữa chừng.", "Stopped part way."), denied: true) }
            case .history: reply(.history(past.map { var r = $0; r.steps = nil; return r }))
            case .thumb(let id): reply(.thumb(id: id, id == "r1" ? screen.thumb(FakeScreen.Scene(app: .settings, dark: true, vi: o.vietnamese)) : thumbs[id]))
            case .run(let id): if let r = past.first(where: { $0.id == id }) { reply(.run(r)) }
            case .recipes: reply(.recipes(recipes))
            case .recipe(let name): if recipes.contains(where: { $0.name == name }) { start(name) }
            case .saveRecipe(let id):
                guard id == lastResult else { return reply(.notice(t("Mac đã làm việc khác sau đó, nên chưa lưu gì cả.", "Another task has run since then, so nothing was saved."))) }
                if let l = last, !recipes.contains(where: { $0.name == l.task }) { recipes.insert(SavedRecipe(name: l.task, steps: l.steps.count, asks: !l.ask.isEmpty), at: 0) }
                reply(.recipes(recipes))
            default: break
            }
        }
    }

    public func voice(_ v: VoiceInput) {
        lock.withLock { _voice.append(v) }
        queue.async { [self] in
            let all = t("Gửi báo giá mới nhất cho chị Lan", "Send Lan the latest quote").components(separatedBy: " ")
            switch v {
            case .begin: (words, bytes) = (0, 0); hush()
            case .sound(let d):
                // The fake recognizer: one more word every quarter second.
                bytes += d.count
                let n = min(bytes / 8000, all.count)
                if n > words { words = n; tell(.heard(all.prefix(n).joined(separator: " "), done: false)) }
            case .end:
                // Too little to make out.
                if words < 3 { return tell(.heard("", done: true)) }
                if running { tell(.heard(all.joined(separator: " "), done: true)) } else { start(all.joined(separator: " ")) }
            case .drop: break
            }
        }
    }

    public func presence(_ p: Presence) {
        let was = lock.withLock { let w = _presence; _presence = p; return w }
        if was.listening != p.listening { log?(["ev": "listening", "on": p.listening]) }
        if was.viewing != p.viewing { log?(["ev": "viewing", "size": p.viewing.rawValue]) }
        // As when the real screen is recorded in another size: one new picture.
        guard was.grade != p.grade || was.video != p.video || was.viewing != p.viewing else { return }
        let drawn = was.grade != p.grade || was.video != p.video
        queue.async { [self] in
            (grade, streaming) = (p.grade, p.video)
            if p.video { source.bits = p.grade.bits(p.viewing) } else { source.stop() }
            if drawn { draw() }
        }
    }

    public func control(by phone: Phone?, finished: Bool) {
        lock.withLock { _control.append(phone != nil ? "taken" : finished ? "finished" : "lost") }
        queue.async { [self] in
            if phone != nil { pause(true) } else if finished { pause(false) }
            scene.pointer = phone != nil ? nil : CGPoint(x: sink.pointer.x * 640, y: sink.pointer.y * 400)
            if phone == nil { scene.note = "" }
            draw()
        }
    }
}

/// Writes down presses instead of making them.
public final class FakeHand: InputSink {
    public enum Press: Equatable {
        case move(Double, Double, dragging: Bool), button(MouseButton, down: Bool, count: Int, Double, Double, Set<Modifier>), scroll(Double, Double)
        case modifier(Modifier, down: Bool), key(String, down: Bool, Set<Modifier>), type(String)
    }
    private let lock = NSLock()
    private var _log: [Press] = [], _at = (x: 0.5, y: 0.5)
    public var log: [Press] { lock.withLock { _log } }
    func forget() { lock.withLock { _log = [] } }
    public var pointer: (x: Double, y: Double) { lock.withLock { _at } }
    /// Told in a few words, never with what was typed.
    var changed: ((String) -> Void)?

    private func add(_ p: Press, _ words: String, at: (Double, Double)? = nil) {
        lock.withLock { _log.append(p); if let at { _at = (at.0, at.1) } }
        changed?(words)
    }
    public func move(x: Double, y: Double, dragging: Bool) { add(.move(x, y, dragging: dragging), dragging ? "drag" : "move", at: (x, y)) }
    public func button(_ b: MouseButton, down: Bool, count: Int, x: Double, y: Double, mods: Set<Modifier>) {
        add(.button(b, down: down, count: count, x, y, mods), "\(b.rawValue) \(down ? "down" : count == 2 ? "double click" : "up")", at: (x, y))
    }
    public func scroll(dx: Double, dy: Double) { add(.scroll(dx, dy), "scroll") }
    public func modifier(_ m: Modifier, down: Bool, held: Set<Modifier>) { add(.modifier(m, down: down), "\(m.rawValue) \(down ? "down" : "up")") }
    public func key(_ k: Key, down: Bool, mods: Set<Modifier>) { add(.key(k.name, down: down, mods), "key \(down ? "down" : "up")") }
    public func type(_ text: String) { add(.type(text), "typed \(text.count) characters") }
}
