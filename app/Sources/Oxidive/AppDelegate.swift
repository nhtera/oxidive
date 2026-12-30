import AppKit
import Speech
import Carbon.HIToolbox
import Combine
import Gateway
import SwiftUI
import Network

final class AppDelegate: NSObject, NSApplicationDelegate, NSMenuDelegate {
    let store = Store()
    let core = Core()
    /// None in a test copy: macOS saves whether it shows under the bundle id,
    /// which the user's own Oxidive shares.
    private var statusItem: NSStatusItem?
    private var sharedItem: NSMenuItem!
    /// There only while iPhones may not see the screen.
    private var heldItem: NSMenuItem!
    private var recentItem: NSMenuItem!
    private var recipesItem: NSMenuItem!
    private var bar: BarPanel!
    private var lastOtherApp: NSRunningApplication?
    private var overlay: NSWindow!
    private var settings: NSWindow?
    private var recorderWindow: NSWindow?
    private var hotKey: HotKey?
    private var barModifier = 0
    private var barKeyTimer: Timer?
    private var offKey: HotKey?
    private var voiceModeItem: NSMenuItem!
    private var gameModeItem: NSMenuItem!
    private var escape: DoubleEscape?
    private var doubleOption: DoubleOption?
    private let voice = Voice()
    private lazy var handsFree: HandsFree = {
        let h = HandsFree(voice: voice)
        h.whole = { [weak self] in
            guard let s = self?.store else { return false }
            // Words said to a running task: "dừng" and "tiếp tục" must not
            // wait, and most recognizers write nothing down before the end.
            return s.heardWhole || (s.heardAdds && (s.heardText.isEmpty || AppDelegate.meansStop(s.heardText) || AppDelegate.meansResume(s.heardText)))
        }
        h.busy = { [weak self] in self?.store.phase.working ?? false }
        h.words = { [weak self] in self?.held != nil ? self?.heldWords ?? "" : self?.store.voice == .listening ? self?.store.heardText ?? "" : "" }
        return h
    }()
    private let speaker = Speaker()
    private let listener = MacListener()
    /// A short sentence in another language may still be an English command
    /// ("scroll down", "stop"): heard once more in English, which the core
    /// asks only when the words in the user's language are no command.
    /// `tell` sends those words, between the two.
    private func alsoInEnglish(_ words: String, then tell: () -> Void) {
        let wanted = !Prefs.voiceLanguage.hasPrefix("en") && MacListener.ready("en-US")
            && listener.lastSeconds < 4 && words.split(separator: " ").count <= 6
        if wanted { core.send(["cmd": "voice_also", "text": ""]) }
        tell()
        if wanted {
            listener.again("en-US") { [weak self] t in self?.core.send(["cmd": "voice_also", "text": t, "done": true]) }
        }
    }
    private let macVoice = MacVoice()
    private let geminiVoice = GeminiVoice()
    private let updater = Updater()
    private var updateItem: NSMenuItem!
    /// True while the Settings voice test runs: the words are shown, not run.
    private var voiceTesting = false
    private var micRetry: DispatchWorkItem?
    /// Loudest sample seen during the voice test (0...1), to tell a silent mic from a recognizer problem.
    private var testPeak: Float = 0
    /// The phase before the talk key went down, to return to.
    private var phaseBeforeTalk: Store.Phase = .idle
    private var subs = Set<AnyCancellable>()
    /// A spoken task is also heard by the Mac's own recognizer (on this Mac
    /// only), so the core can start on a finished part before the key is up.
    private var earlyListen = false
    /// Counts spoken tasks: last words that come late are not the next one's.
    private var spokenTurn = 0
    private var glide = GlideTalk()
    /// A phone's microphone is open, so this Mac's is not.
    private var phoneListening = false
    private var applyMicrophone: (() -> Void)?
    /// What is being said comes from a phone.
    private var phoneTurn: Bool { get { talk.phone } set { talk.phone = newValue } }
    private let talk = UserTalk()
    /// The words of a phone's turn that ended are still to come.
    private var phoneWords = false
    private var phoneSound = PhoneSound()
    private let network = NWPathMonitor()
    /// The corrected task comes from a phone.
    private var phoneCorrects = false

    func applicationDidFinishLaunching(_ note: Notification) {
        Prefs.register()
        // The last app other than Oxidive that was in front: where a task goes back to.
        lastOtherApp = NSWorkspace.shared.frontmostApplication.flatMap { $0.processIdentifier == getpid() ? nil : $0 }
        NSWorkspace.shared.notificationCenter.addObserver(forName: NSWorkspace.didActivateApplicationNotification, object: nil, queue: .main) { [weak self] n in
            if let a = n.userInfo?[NSWorkspace.applicationUserInfoKey] as? NSRunningApplication, a.processIdentifier != getpid() {
                self?.lastOtherApp = a
            }
        }
        installEditMenu()
        // Hands-free voice, from Settings > Voice.
        let applyHandsFree = { [weak self] in
            guard let self else { return }
            self.handsFree.setEnabled(!self.phoneListening && UserDefaults.standard.bool(forKey: "voice") && UserDefaults.standard.bool(forKey: "handsFree"))
        }
        applyMicrophone = applyHandsFree
        applyHandsFree()
        #if DEBUG
        if let path = ProcessInfo.processInfo.environment["OXIDIVE_MIC_SCRIPT"] {
            MicCapture.testAsk = { [weak self] in self?.showBar(focus: true) }
            MicCapture.testSubmit = { [weak self] t in self?.submit(t) }
            MicCapture.readTest(path)
        }
        if let path = ProcessInfo.processInfo.environment["OXIDIVE_HEAR"] { HearTest.run(path) }
        #endif
        NotificationCenter.default.addObserver(forName: VoiceMode.changed, object: nil, queue: .main) { [weak self] _ in
            // What was being said when the mode changed is not a request.
            self?.voice.cancel()
            applyHandsFree()
            self?.showVoiceMode()
        }
        NotificationCenter.default.addObserver(forName: GameChoice.changed, object: nil, queue: .main) { [weak self] _ in
            guard let self, self.store.phase.working else { return }
            self.core.send(["cmd": "say", "text": GameChoice.current.command, "hands_free": false])
        }
        scheduler = Scheduler { [weak self] task in
            guard let self, !self.store.phase.working, self.store.hold == nil else { return false }
            self.showBar(focus: false)
            self.submit(task)
            return true
        }
        if Prefs.voiceEngine == "mac" && UserDefaults.standard.bool(forKey: "voice") {
            listener.warmUp(locale: Prefs.voiceLanguage, then: Prefs.voiceLanguage.hasPrefix("en") || !MacListener.ready("en-US") ? nil : "en-US")
        }
        // OXIDIVE_DOCK=1 shows a Dock icon, so testing tools that only see
        // regular apps can reach Oxidive.
        NSApp.setActivationPolicy(ProcessInfo.processInfo.environment["OXIDIVE_DOCK"] == "1" ? .regular : .accessory)
        buildMenu()
        bar = Windows.commandBar(CommandBarView(
            store: store,
            // Whoever has the mouse on a phone cannot see this bar: what is typed
            // or pressed in it from there approves nothing.
            submit: { [weak self] in self?.submit($0, handsFree: PhoneHand.pressing) },
            stop: { [weak self] in self?.stop() },
            pauseOrResume: { [weak self] in self?.pauseOrResume() },
            answer: { [weak self] in if !$0 || !PhoneHand.pressing { self?.answerHold($0) } },
            undo: { [weak self] in self?.undo() },
            details: { [weak self] in self?.openRecorder() },
            saveRecipe: { [weak self] in self?.saveRecipe() },
            hide: { [weak self] in self?.hideBar() },
            setCompact: { [weak self] in self?.userSetCompact($0) },
            wake: { [weak self] in self?.showBar(focus: true) },
            peek: { [weak self] in self?.peek($0) },
            widen: { [weak self] in self?.widen($0) },
            relayout: { [weak self] in self?.resizeBar() },
            drawn: { [weak self] in
                self?.pieces = $0
                self?.measured += 1
                self?.sendOwnRects()
            },
            talk: { [weak self] in self?.voice.button() },
            cancelTalk: { [weak self] in self?.voice.cancel() },
            correct: { [weak self] in self?.startCorrecting() },
            corrected: { [weak self] in self?.endCorrecting($0) },
            undoHeard: { [weak self] in self?.undoHeard() }
        ))
        bar.yes = { [weak self] in if !PhoneHand.pressing { self?.answerHold(true) } }
        overlay = Windows.overlay(OverlayView(store: store))
        #if DEBUG
        // A test copy is not seen or heard: someone may be using the screen.
        if MicCapture.hidden {
            for w in [bar as NSWindow?, overlay as NSWindow?] {
                w?.alphaValue = 0
                w?.ignoresMouseEvents = true
            }
        }
        #endif
        core.onEvent = { [weak self] e in
            guard let self else { return }
            if e["ev"] as? String == "speech", let d = e["data"] as? String {
                if Prefs.replyVoice == "live" { self.speaker.play(base64: d) }
                return
            }
            if e["ev"] as? String == "hear_mac" { return self.hearMac(e) }
            if e["ev"] as? String == "make_room" { return self.makeRoom(e) }
            if ["done", "error"].contains(e["ev"] as? String ?? "") { MacSound.shared.forget() }
            if self.dropped(e) { return }
            // A try that was called off is not over for the phones: the
            // corrected one follows.
            if !(self.dropDone && e["ev"] as? String == "done") { PhoneLink.shared.take(e) }
            self.store.apply(e)
            if self.store.ignored { self.quietThisTask = true }
            self.maybeTalk(e)
            if e["ev"] as? String == "maybe_undo" {
                self.quietThisTask = true
                self.dropDone = true
                self.askUndo(e["text"] as? String ?? "")
            }
            self.afterStopped(e)
            // Words said over a page scrolling by itself that were a request
            // of their own: they start once the scroll's task is over (the
            // core lets go of it a moment after it says so).
            if let next = self.glide.event(e) {
                let handsFree = self.handsFreeTurn
                DispatchQueue.main.asyncAfter(deadline: .now() + 0.15) { [weak self] in
                    guard let self, !self.store.phase.working else { return }
                    self.submit(next, said: true, handsFree: handsFree)
                }
            }
            // A task spoken straight to Gemini Live has no transcript before
            // it starts: its own transcript is checked as it arrives, and a
            // self-command ("ẩn đi") stops the task and is done here instead.
            if e["ev"] as? String == "heard", self.liveSpoken, SelfCommand.enabled, let t = e["text"] as? String {
                self.liveHeard = t
                // The transcript comes in pieces ("ẩn" before "ẩn file này
                // đi"): only the whole of it, 0.6 s after the last piece.
                self.liveCheck?.cancel()
                let check = DispatchWorkItem { [weak self] in
                    guard let self, self.liveSpoken, let cmd = SelfCommand.classify(self.liveHeard) else { return }
                    self.liveSpoken = false
                    self.quietThisTask = true
                    self.stop()
                    self.selfCommand(cmd)
                }
                self.liveCheck = check
                DispatchQueue.main.asyncAfter(deadline: .now() + 0.6, execute: check)
            }
            if e["ev"] as? String == "done", let s = e["summary"] as? String, !s.isEmpty, !self.quietThisTask { self.lastReply = s }
            // The watchdog restarted a stuck core: carry on with the task
            // once, from the screen as it is, so a long task does not just end.
            if e["ev"] as? String == "error", e["fatal"] as? Bool == true, let task = self.lastTask, !self.resumedOnce {
                self.resumedOnce = true
                DispatchQueue.main.asyncAfter(deadline: .now() + 4) { [weak self] in
                    guard let self, !self.store.phase.working else { return }
                    self.notify(L("Oxidive got stuck and restarted; carrying on with the task."))
                    self.submit(task + "\n\n(Oxidive restarted after getting stuck. Continue from the screen as it is now; do not redo parts already done.)", resuming: true, handsFree: self.lastTaskHandsFree)
                }
            }
            // The result and any question are read aloud: by a Gemini voice
            // (natural) or the Mac's own voice (offline).
            if (Prefs.replyVoice == "mac" || Prefs.replyVoice == "gemini") && !self.quietThisTask {
                let say: (String) -> Void = Prefs.replyVoice == "gemini" ? self.geminiVoice.say : self.macVoice.say
                switch e["ev"] as? String {
                case "done" where !self.store.navigated: say(e["summary"] as? String ?? "")
                case "hold" where e["kind"] as? String == "needs_you": say(e["text"] as? String ?? "")
                default: break
                }
            }
        }
        core.onGaveUp = { [weak self] text in
            self?.store.phase = .idle
            self?.notify(text, sticky: true)
        }
        core.start()
        core.send(["cmd": "status"])
        talk.atMac = { [weak self] in self?.store.phase == .listening || self?.voice.keyDown == true }
        talk.phoneWords = { [weak self] in self?.phoneSaid == true && self?.store.voice == .recognising }
        talk.onPhone = { MacSound.shared.giveWay() }
        MacSound.shared.talking = { [talk] in talk.now }
        MacSound.shared.onSaid = { [weak self] text in self?.core.send(["cmd": "mac_said", "text": text]) }
        MacSound.shared.watch()
        startPhones()

        #if DEBUG
        let keys = !MicCapture.testing || ProcessInfo.processInfo.environment["OXIDIVE_TEST_KEYS"] == "1"
        #else
        let keys = true
        #endif
        if keys { listenForKeys() }
        voice.onStart = { [weak self] in self?.talkStarted() }
        voice.onCancel = { [weak self] in self?.talkCancelled() }
        voice.onDoubleTap = { [weak self] in
            switch VoiceMode.current {
            case .push: VoiceMode.set(.hands)
            case .hands: VoiceMode.set(.push)
            // Off stays off: only say so, and which key turns it on.
            case .off: self?.showVoiceMode()
            }
        }
        voice.onButton = { [weak self] on in self?.buttonTalk(on) }
        voice.onProblem = { [weak self] text in
            self?.store.voiceOff()
            self?.voiceProblem(text)
        }
        voice.onLost = { [weak self] lost in
            MicStatus.shared.lost = lost
            guard let self, !lost, VoiceMode.current == .hands, !self.store.phase.working else { return }
            self.notify(L("The microphone is back. Hands free is listening."))
        }
        NSWorkspace.shared.notificationCenter.addObserver(forName: NSWorkspace.willSleepNotification, object: nil, queue: .main) { _ in PhoneLink.shared.letGo(quitting: false) }
        NSWorkspace.shared.notificationCenter.addObserver(forName: NSWorkspace.didWakeNotification, object: nil, queue: .main) { [weak self] _ in
            PhoneLink.shared.woke()
            self?.core.send(["cmd": "renew"])
            // Devices need a moment after sleep.
            DispatchQueue.main.asyncAfter(deadline: .now() + 2) { self?.voice.tryNow() }
        }
        // Another network, or a VPN that came or went. The first report is only how things are.
        var first = true
        network.pathUpdateHandler = { [weak self] _ in
            if first { first = false; return }
            self?.core.send(["cmd": "renew"])
        }
        network.start(queue: .main)
        Microphones.watch()
        NotificationCenter.default.addObserver(forName: Microphones.changed, object: nil, queue: .main) { [weak self] _ in
            // Several of these come together: once they are over.
            self?.micRetry?.cancel()
            let work = DispatchWorkItem { self?.voice.tryNow() }
            self?.micRetry = work
            DispatchQueue.main.asyncAfter(deadline: .now() + 1, execute: work)
        }
        voice.onAllowed = { [weak self] in
            guard let self, !self.store.phase.working else { return }
            self.notify(L("Microphone allowed. Hold Right Option, or click the microphone, and speak."))
            self.showBar(focus: false)
        }
        voice.onChunk = { [weak self] data in
            guard Prefs.voiceEngine != "mac", self?.glide.turn != .local else { return }
            if self?.held != nil { self?.held?.append(data); return }
            self?.core.send(["cmd": "voice_audio", "data": data])
        }
        voice.onBuffer = { [weak self] buf in
            if let ch = buf.floatChannelData {
                var m: Float = 0
                for i in 0..<Int(buf.frameLength) { m = max(m, abs(ch[0][i])) }
                DispatchQueue.main.async { if let self, m > self.testPeak { self.testPeak = m } }
            }
            guard Prefs.voiceEngine == "mac" || self?.earlyListen == true || self?.glide.turn == .local else { return }
            self?.listener.append(buf)
        }
        voice.onEnd = { [weak self] in
            guard let self else { return }
            self.letThrough()
            self.store.voiceEnded()
            if self.glide.turn == .local {
                self.listener.end { [weak self] text in self?.alsoInEnglish(text) { self?.glideSaid(text) } }
                return
            }
            if self.glide.turn == .cloud, self.glide.gliding {
                self.core.send(["cmd": "talk", "on": false, "more": true])
            }
            if self.earlyListen {
                self.earlyListen = false
                let turn = self.spokenTurn
                self.listener.end { [weak self] text in
                    guard let self, self.spokenTurn == turn else { return }
                    self.store.heardSoFar(text)
                    // "Dừng" over Oxidive's own voice, which stopped already:
                    // a word or two of that voice before it is no request.
                    if self.handsFree.overOwn, self.handsFreeTurn, AppDelegate.endsInStop(text) {
                        self.quietThisTask = true
                        self.stop()
                        return
                    }
                    self.alsoInEnglish(text) { self.core.send(["cmd": "voice_final", "text": text]) }
                }
            }
            if Prefs.voiceEngine == "mac" {
                self.listener.end { text in
                    self.store.heard = text
                    self.store.heardAll(text)
                    self.store.heardDone = true
                }
            } else {
                self.core.send(["cmd": "voice_end"])
            }
        }
        store.$heard.sink { [weak self] t in
            guard let self, self.store.phase == .listening || !self.store.phase.working else { return }
            if !t.isEmpty { self.store.draft = t }
        }.store(in: &subs)
        store.$heardDone.removeDuplicates().sink { [weak self] done in
            guard let self, done else { return }
            DispatchQueue.main.async { self.talkFinished() }
        }.store(in: &subs)

        store.$phase.removeDuplicates().sink { [weak self] p in self?.phaseChanged(p) }.store(in: &subs)
        // Another amount or other names on the card make another question.
        store.$hold.combineLatest(store.$holdPay, store.$holdAbout).removeDuplicates { $0 == $1 }.sink { [weak self] h, _, _ in
            if h == nil { QuestionGuard.shared.end() } else { QuestionGuard.shared.show(at: ProcessInfo.processInfo.systemUptime) }
            // Each question stands alone until the shortcut asks for the box.
            if h != nil { self?.store.asking = false }
            #if DEBUG
            if MicCapture.hidden { return }
            #endif
            guard let self, h != nil else { return }
            self.selfHidden = false
            // The user may be typing somewhere else. Only a question that
            // waits for words takes the keyboard; the bar's own shortcut
            // brings it to the others.
            if self.store.holdKind == "needs_you" { self.bar.makeKeyAndOrderFront(nil) } else { self.bar.orderFrontRegardless() }
        }.store(in: &subs)
        Publishers.Merge4(store.$phase.map { _ in () }, store.$hold.map { _ in () }, store.$receipt.map { _ in () }, Publishers.Merge4(store.$showReceipt.map { _ in () }, store.$notice.map { _ in () }, store.$voice.map { _ in () }, store.$heardText.map { _ in () }))
            .receive(on: RunLoop.main)
            .sink { [weak self] in DispatchQueue.main.async { self?.resizeBar() } }
            .store(in: &subs)
        // When the bar may get out of the way (see planShrink).
        Publishers.MergeMany(
            store.$phase.removeDuplicates().map { _ in () }.eraseToAnyPublisher(),
            store.$hold.removeDuplicates().map { _ in () }.eraseToAnyPublisher(),
            store.$voice.removeDuplicates().map { _ in () }.eraseToAnyPublisher(),
            store.$heardText.removeDuplicates().map { _ in () }.eraseToAnyPublisher(),
            store.$correcting.removeDuplicates().map { _ in () }.eraseToAnyPublisher(),
            store.$draft.map(\.isEmpty).removeDuplicates().map { _ in () }.eraseToAnyPublisher()
        )
        .sink { [weak self] in DispatchQueue.main.async { self?.planShrink(); self?.planRest() } }
        .store(in: &subs)
        // And when it may fold to its mark (see planRest).
        Publishers.MergeMany(
            store.$showReceipt.removeDuplicates().map { _ in () }.eraseToAnyPublisher(),
            store.$notice.removeDuplicates().map { _ in () }.eraseToAnyPublisher(),
            store.$undoAsk.removeDuplicates().map { _ in () }.eraseToAnyPublisher(),
            store.$mode.removeDuplicates().map { _ in () }.eraseToAnyPublisher()
        )
        .sink { [weak self] in DispatchQueue.main.async { self?.planRest() } }
        .store(in: &subs)
        for name in [NSWindow.didResignKeyNotification, NSWindow.didBecomeKeyNotification] {
            NotificationCenter.default.addObserver(forName: name, object: bar, queue: .main) { [weak self] _ in self?.planRest() }
        }
        store.$correcting.combineLatest(store.$leftBehind, store.$undoAsk).dropFirst()
            .sink { [weak self] _ in DispatchQueue.main.async { self?.resizeBar() } }
            .store(in: &subs)
        // Speech opens the pill: its words need the room.
        store.$voice.removeDuplicates().sink { [weak self] v in
            guard let self, v == .listening, self.store.compact else { return }
            self.foldAgain = true
            self.setCompact(false)
        }.store(in: &subs)
        store.$ink.sink { [weak self] ink in
            guard let self, !ink.isEmpty, Prefs.overlay, !self.selfHidden else { return }
            self.overlay.orderFrontRegardless()
        }.store(in: &subs)
        store.$sharing.removeDuplicates().sink { [weak self] on in
            guard let self else { return }
            self.sharedItem.isHidden = !on
            let app = Prefs.privateApp
            self.sharedItem.title = app.isEmpty ? "Screen shared with the planner" : "Only \(app) shared with the planner"
        }.store(in: &subs)
        NotificationCenter.default.addObserver(forName: NSWindow.didMoveNotification, object: bar, queue: .main) { [weak self] _ in
            guard let self else { return }
            self.sendOwnRects()
            // Remember where the full bar was dragged to (not the corner pill).
            // Nor its place at the camera, which is no one's choice of spot.
            if !self.store.compact && !self.needsPlace && self.store.notch == nil {
                Prefs.save(Double(self.bar.frame.midX), "barMidX")
                Prefs.save(Double(self.bar.frame.minY), "barMinY")
            }
        }
        // The setting, or another screen with or without a camera housing.
        for name in [NotchPlace.changed, NSApplication.didChangeScreenParametersNotification] {
            NotificationCenter.default.addObserver(forName: name, object: nil, queue: .main) { [weak self] _ in
                guard let self, name == NotchPlace.changed || NotchPlace.on else { return }
                self.tuck()
                // The pill finds its own corner.
                self.needsPlace = !(self.store.compact && self.store.phase.working)
                self.resizeBar()
            }
        }
        // After sleep a window may be off the camera by the height of the menu bar.
        NSWorkspace.shared.notificationCenter.addObserver(forName: NSWorkspace.screensDidWakeNotification, object: nil, queue: .main) { [weak self] _ in
            DispatchQueue.main.asyncAfter(deadline: .now() + 1) {
                guard let self, self.store.notch != nil else { return }
                self.resizeBar()
            }
        }
        // Another desktop, or an app that fills the screen. macOS tells as the
        // move starts: asked again once it is over.
        for name in [NSWorkspace.activeSpaceDidChangeNotification, NSWorkspace.didActivateApplicationNotification] {
            NSWorkspace.shared.notificationCenter.addObserver(forName: name, object: nil, queue: .main) { [weak self] _ in
                self?.tuck()
                self?.lookBeside()
                DispatchQueue.main.asyncAfter(deadline: .now() + 0.8) {
                    self?.tuck()
                    self?.lookBeside()
                }
            }
        }
        // A question always opens the whole bar; so does the end of a task.
        // This runs just before the question comes or goes. At the camera both
        // go in one movement too: the window gets its size a frame after the
        // content does, and the bar would drop or jump for that frame.
        store.$hold.removeDuplicates().sink { [weak self] h in
            guard let self else { return }
            if h != nil && self.store.compact {
                self.setCompact(false)
            } else if (h == nil) != (self.store.hold == nil), self.store.notch != nil {
                self.reshape {}
            }
        }.store(in: &subs)
        NotificationCenter.default.addObserver(forName: NSWindow.didResizeNotification, object: bar, queue: .main) { [weak self] _ in self?.sendOwnRects() }

        // Updates from GitHub Releases: installed between tasks.
        updater.busy = { [weak self] in self?.store.phase.working ?? false }
        updater.onChange = { [weak self] in
            guard let self, let v = self.updater.available else { return }
            self.updateItem.title = "Install Oxidive \(v) and Relaunch"
        }
        updater.start()

        // First launch: show what is missing.
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.8) { [weak self] in
            guard let self else { return }
            let envKey = ProcessInfo.processInfo.environment["GEMINI_API_KEY"] != nil
            let missing = !self.store.accessibility || !self.store.screenRecording || (Keychain.read() == nil && !self.core.fake && !envKey)
            let fresh = !UserDefaults.standard.bool(forKey: "onboarded")
            self.showBar(focus: !missing && !fresh)
            if missing || fresh { self.openOnboarding() }
        }
    }

    /// oxidive://run?task=…&mode=act|guide|dry_run puts the task in the bar
    /// for the user to start with Return: a link on a web page must never
    /// run a task on its own.
    func application(_ application: NSApplication, open urls: [URL]) {
        guard let url = urls.first, url.scheme == "oxidive",
              let items = URLComponents(url: url, resolvingAgainstBaseURL: false)?.queryItems,
              let task = items.first(where: { $0.name == "task" })?.value, !task.isEmpty else { return }
        Log.app("opened by link: oxidive://\(url.host ?? "")")
        if let m = items.first(where: { $0.name == "mode" })?.value, let mode = Store.Mode(rawValue: m) {
            store.mode = mode
        }
        store.draft = task
        // A link that launches Oxidive arrives before the bar exists: the
        // draft is kept and the bar shows it once launching is done.
        guard bar != nil else { return }
        showBar(focus: true)
        notify(L("A link put this task in the bar. Press Return to run it."))
    }

    /// A menu-bar app has no menu bar, so Cmd+V, Cmd+C, Cmd+X, Cmd+A and
    /// Cmd+Z did nothing in its text fields (pasting a key in Settings).
    /// An Edit menu that is never shown gives them back.
    private func installEditMenu() {
        let main = NSMenu()
        let appItem = NSMenuItem()
        let appMenu = NSMenu()
        // The menu bar menu's own shortcut works only while that menu is open.
        let settings = appMenu.addItem(withTitle: L("Settings…"), action: #selector(menuSettings), keyEquivalent: ",")
        settings.target = self
        appMenu.addItem(withTitle: L("Quit Oxidive"), action: #selector(NSApplication.terminate(_:)), keyEquivalent: "q")
        appItem.submenu = appMenu
        main.addItem(appItem)
        let editItem = NSMenuItem()
        let edit = NSMenu(title: "Edit")
        edit.addItem(withTitle: "Undo", action: Selector(("undo:")), keyEquivalent: "z")
        let redo = edit.addItem(withTitle: "Redo", action: Selector(("redo:")), keyEquivalent: "z")
        redo.keyEquivalentModifierMask = [.command, .shift]
        edit.addItem(.separator())
        edit.addItem(withTitle: "Cut", action: #selector(NSText.cut(_:)), keyEquivalent: "x")
        edit.addItem(withTitle: "Copy", action: #selector(NSText.copy(_:)), keyEquivalent: "c")
        edit.addItem(withTitle: "Paste", action: #selector(NSText.paste(_:)), keyEquivalent: "v")
        edit.addItem(withTitle: "Select All", action: #selector(NSText.selectAll(_:)), keyEquivalent: "a")
        editItem.submenu = edit
        main.addItem(editItem)
        NSApp.mainMenu = main
    }

    func applicationWillTerminate(_ note: Notification) {
        PhoneLink.shared.letGo(quitting: true)
        core.quit()
    }

    // MARK: menu bar

    private func buildMenu() {
        #if DEBUG
        let shown = !MicCapture.testing
        #else
        let shown = true
        #endif
        if shown {
            statusItem = NSStatusBar.system.statusItem(withLength: NSStatusItem.squareLength)
            // A saved "hidden" would leave no way to the menu or Settings.
            statusItem?.isVisible = true
        }
        setIcon(.idle)
        let menu = NSMenu()
        // Most used first; maintenance at the bottom, just above Quit.
        let ask = NSMenuItem(title: L("Ask Oxidive"), action: #selector(menuAsk), keyEquivalent: " ")
        ask.keyEquivalentModifierMask = [.option]
        ask.target = self
        menu.addItem(ask)
        recentItem = NSMenuItem(title: L("Recent Tasks"), action: nil, keyEquivalent: "")
        let recentMenu = NSMenu()
        recentMenu.delegate = self
        recentItem.submenu = recentMenu
        menu.addItem(recentItem)
        recipesItem = NSMenuItem(title: L("Recipes"), action: nil, keyEquivalent: "")
        let recipesMenu = NSMenu()
        recipesMenu.delegate = self
        recipesItem.submenu = recipesMenu
        menu.addItem(recipesItem)
        sharedItem = NSMenuItem(title: L("Screen shared with the planner"), action: nil, keyEquivalent: "")
        sharedItem.isHidden = true
        menu.addItem(sharedItem)
        heldItem = NSMenuItem(title: L("Let iPhones see the screen again…"), action: #selector(menuLetPhonesSee), keyEquivalent: "")
        heldItem.target = self
        heldItem.isHidden = !PhoneLink.shared.held
        menu.addItem(heldItem)
        menu.addItem(.separator())
        voiceModeItem = NSMenuItem(title: L("Voice mode"), action: nil, keyEquivalent: "")
        gameModeItem = NSMenuItem(title: L("Game mode"), action: nil, keyEquivalent: "")
        for item in [voiceModeItem!, gameModeItem!] {
            let sub = NSMenu()
            sub.delegate = self
            item.submenu = sub
            menu.addItem(item)
        }
        menu.addItem(.separator())
        let s = NSMenuItem(title: L("Settings…"), action: #selector(menuSettings), keyEquivalent: ",")
        s.target = self
        menu.addItem(s)
        let rec = NSMenuItem(title: L("Flight Recorder"), action: #selector(menuRecorder), keyEquivalent: "r")
        rec.target = self
        menu.addItem(rec)
        menu.addItem(.separator())
        let setup = NSMenuItem(title: L("Set Up Oxidive…"), action: #selector(menuSetup), keyEquivalent: "")
        setup.target = self
        menu.addItem(setup)
        let runs = NSMenuItem(title: L("Open Runs Folder"), action: #selector(menuRuns), keyEquivalent: "")
        runs.target = self
        menu.addItem(runs)
        let diag = NSMenuItem(title: L("Copy Diagnostics"), action: #selector(menuDiagnostics), keyEquivalent: "")
        diag.target = self
        menu.addItem(diag)
        updateItem = NSMenuItem(title: L("Check for Updates…"), action: #selector(menuUpdate), keyEquivalent: "")
        updateItem.target = self
        menu.addItem(updateItem)
        menu.addItem(.separator())
        menu.addItem(NSMenuItem(title: L("Quit Oxidive"), action: #selector(NSApplication.terminate(_:)), keyEquivalent: "q"))
        statusItem?.menu = menu
    }

    private func setIcon(_ p: Store.Phase) {
        let name: String
        switch p {
        case .holding: name = "hand.raised.fill"
        case .paused: name = "pause.circle"
        case .thinking, .acting, .settling: name = "cursorarrow.motionlines"
        default: name = "cursorarrow.rays"
        }
        let img = NSImage(systemSymbolName: name, accessibilityDescription: "Oxidive, \(p.rawValue)")
        img?.isTemplate = true
        statusItem?.button?.image = img
    }

    @objc private func menuAsk() { showBar(focus: true) }
    @objc private func menuVoiceMode(_ i: NSMenuItem) {
        if let m = (i.representedObject as? String).flatMap(VoiceMode.init) { VoiceMode.set(m) }
    }
    @objc private func menuGameMode(_ i: NSMenuItem) {
        if let c = (i.representedObject as? String).flatMap(GameChoice.init) { GameChoice.set(c) }
    }
    @objc private func menuLetPhonesSee() { PhoneLink.shared.askToShow() }
    @objc private func menuSettings() { openSettings() }
    @objc private func menuUpdate() {
        if updater.available != nil { updater.installWhenIdle() } else { updater.check(manual: true) }
    }

    /// Rebuild the Recent Tasks list each time it opens.
    func menuNeedsUpdate(_ menu: NSMenu) {
        if menu == recipesItem.submenu {
            menu.removeAllItems()
            let all = Recipes.all()
            if all.isEmpty {
                let none = NSMenuItem(title: L("No recipes yet: save one from a task's result card"), action: nil, keyEquivalent: "")
                none.isEnabled = false
                menu.addItem(none)
            }
            for r in all {
                let item = NSMenuItem(title: r.name, action: #selector(menuRecipe(_:)), keyEquivalent: "")
                item.representedObject = r.name
                item.target = self
                menu.addItem(item)
            }
            menu.addItem(.separator())
            let open = NSMenuItem(title: L("Rename or Delete in Finder…"), action: #selector(menuRecipesFolder), keyEquivalent: "")
            open.target = self
            menu.addItem(open)
            return
        }
        if menu == voiceModeItem.submenu {
            menu.removeAllItems()
            for m in VoiceMode.allCases {
                let deaf = m == .hands && m == VoiceMode.current && MicStatus.shared.lost
                let item = NSMenuItem(title: L(m.title) + (deaf ? " (" + L("no sound from the microphone") + ")" : ""), action: #selector(menuVoiceMode(_:)), keyEquivalent: "")
                item.representedObject = m.rawValue
                item.state = m == VoiceMode.current ? .on : .off
                item.target = self
                menu.addItem(item)
            }
            return
        }
        if menu == gameModeItem.submenu {
            menu.removeAllItems()
            for c in GameChoice.allCases {
                let item = NSMenuItem(title: L(c.title), action: #selector(menuGameMode(_:)), keyEquivalent: "")
                item.representedObject = c.rawValue
                item.state = c == GameChoice.current ? .on : .off
                item.target = self
                menu.addItem(item)
            }
            return
        }
        guard menu == recentItem.submenu else { return }
        menu.removeAllItems()
        let recent = Prefs.recent
        if recent.isEmpty {
            menu.addItem(NSMenuItem(title: L("No tasks yet"), action: nil, keyEquivalent: ""))
        }
        let runs = AppDelegate.replayableRuns()
        for t in recent {
            let title = t.count > 70 ? String(t.prefix(70)) + "…" : t
            let item = NSMenuItem(title: title, action: #selector(menuRecent(_:)), keyEquivalent: "")
            item.representedObject = t
            item.target = self
            menu.addItem(item)
            // Hold Option: repeat the recorded steps, no model, no key.
            if let path = runs[t] {
                let alt = NSMenuItem(title: L("Replay without the model: ") + title, action: #selector(menuReplay(_:)), keyEquivalent: "")
                alt.representedObject = [t, path]
                alt.target = self
                alt.keyEquivalentModifierMask = .option
                alt.isAlternate = true
                menu.addItem(alt)
            }
        }
        if !runs.isEmpty && !recent.isEmpty {
            menu.addItem(.separator())
            let hint = NSMenuItem(title: L("Hold Option to replay a task without the model"), action: nil, keyEquivalent: "")
            hint.isEnabled = false
            menu.addItem(hint)
        }
    }

    /// Words the user is likely to say: the running apps and the names
    /// Oxidive's tasks use most, so Whisper spells them right.
    static func voiceHint() -> String {
        let apps = NSWorkspace.shared.runningApplications.filter { $0.activationPolicy == .regular }.compactMap(\.localizedName)
        let common = ["Oxidive", "System Settings", "Bluetooth", "Wi-Fi", "Displays", "Battery", "Finder", "Safari", "Chrome", "Dark Mode", "Notes", "Calendar"]
        return (common + apps).reduce(into: [String]()) { if !$0.contains($1) { $0.append($1) } }.prefix(40).joined(separator: ", ")
    }

    /// The newest finished run of each task, by task text.
    static func replayableRuns() -> [String: String] {
        let dir = FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent("Library/Application Support/Oxidive/runs")
        let files = ((try? FileManager.default.contentsOfDirectory(atPath: dir.path)) ?? []).filter { $0.hasSuffix(".jsonl") }.sorted(by: >)
        var out: [String: String] = [:]
        for f in files.prefix(200) {
            let path = dir.appendingPathComponent(f).path
            guard let text = try? String(contentsOfFile: path, encoding: .utf8) else { continue }
            let lines = text.split(separator: "\n")
            guard let first = lines.first, let head = try? JSONSerialization.jsonObject(with: Data(first.utf8)) as? [String: Any],
                  let task = head["task"] as? String, out[task] == nil else { continue }
            // Only runs that finished and did something.
            if text.contains("\"outcome\":\"done\"") && text.contains("\"ev\":\"step\"") && text.contains("\"ok\":true") {
                out[task] = path
            }
        }
        return out
    }

    @objc private func menuRecipe(_ sender: NSMenuItem) {
        guard let name = sender.representedObject as? String, !store.phase.working else { return }
        showBar(focus: false)
        submit(name)
    }

    @objc private func menuRecipesFolder() {
        try? FileManager.default.createDirectory(at: Recipes.dir, withIntermediateDirectories: true)
        NSWorkspace.shared.open(Recipes.dir)
    }

    @objc private func menuReplay(_ sender: NSMenuItem) {
        guard let v = sender.representedObject as? [String], v.count == 2, !store.phase.working else { return }
        showBar(focus: false)
        submit(v[0], replay: v[1])
    }

    @objc private func menuRecent(_ sender: NSMenuItem) {
        guard let t = sender.representedObject as? String, !store.phase.working else { return }
        showBar(focus: false)
        submit(t)
    }
    @objc private func menuRecorder() { openRecorder() }
    @objc private func menuRuns() {
        let url = FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent("Library/Application Support/Oxidive/runs")
        try? FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
        NSWorkspace.shared.open(url)
    }

    // MARK: command bar

    /// Where the bar goes: where it was last dragged to (its centre and
    /// bottom edge), if that is still on a screen; else bottom centre.
    private func placeBar() {
        if tellPlace() {
            // It has another shape there: measured again once it is laid out.
            DispatchQueue.main.async { [weak self] in self?.resizeBar() }
        }
        let size = barSize()
        if let at = atCamera() {
            bar.setFrame(NotchPlace.frame(size, screen: at.screen.frame), display: true)
            return
        }
        let d = UserDefaults.standard
        if d.object(forKey: "barMidX") != nil {
            let mid = d.double(forKey: "barMidX"), y = d.double(forKey: "barMinY")
            let r = NSRect(x: mid - size.width / 2, y: y, width: size.width, height: size.height)
            if NSScreen.screens.contains(where: { $0.visibleFrame.contains(NSPoint(x: mid, y: y + 20)) }) {
                bar.setFrame(r, display: true)
                return
            }
        }
        guard let screen = NSScreen.main else { return }
        let x = screen.visibleFrame.midX - size.width / 2
        bar.setFrame(NSRect(x: x, y: screen.visibleFrame.minY + 30, width: size.width, height: size.height), display: true)
    }

    /// The screen the bar is on, or will be on once it is shown.
    private func barScreen() -> NSScreen? {
        if bar.isVisible, let s = bar.screen { return s }
        let d = UserDefaults.standard
        if d.object(forKey: "barMidX") != nil {
            let p = NSPoint(x: d.double(forKey: "barMidX"), y: d.double(forKey: "barMinY") + 20)
            if let s = NSScreen.screens.first(where: { $0.visibleFrame.contains(p) }) { return s }
        }
        return NSScreen.main
    }

    /// The screen and the camera housing the bar hangs from. Nil in its usual
    /// place, and while the pill has to leave the camera for something the
    /// task clicks beside it.
    private func atCamera() -> (screen: NSScreen, notch: CGSize)? {
        guard NotchPlace.on, let screen = barScreen(), let notch = NotchPlace.notch(screen) else { return nil }
        if store.compact && store.phase.working, let room {
            let narrow = !store.widened && NotchPlace.tight(store.beside, NotchPlace.pillSide)
            if NotchPlace.pill(screen: screen.frame, notch: notch, narrow: narrow).intersects(room) { return nil }
        }
        return (screen, notch)
    }

    /// Tell the view where it is. True when that changed its shape.
    private func tellPlace() -> Bool {
        let notch = atCamera()?.notch
        // Over the menu bar only around the camera.
        bar.level = notch == nil ? .floating : .statusBar
        bar.isMovableByWindowBackground = notch == nil
        guard store.notch != notch else { return false }
        store.notch = notch
        besideTimer?.invalidate()
        besideTimer = nil
        if notch != nil {
            // Icons come and go without a word from macOS.
            let t = Timer(timeInterval: 5, repeats: true) { [weak self] _ in self?.lookBeside() }
            t.tolerance = 2
            RunLoop.main.add(t, forMode: .common)
            besideTimer = t
            DispatchQueue.main.async { [weak self] in self?.lookBeside() }
        }
        return true
    }

    private func barSize() -> NSSize {
        let host = bar.contentViewController as? NSHostingController<AnyView>
        let s = host?.sizeThatFits(in: NSSize(width: CommandBarView.widest + 2 * CommandBarView.margin, height: BarPin.measuring)) ?? .zero
        // It hangs from the edge: room above it would show as a gap.
        if store.notch != nil { return s }
        if store.compact && store.phase.working { return NSSize(width: s.width, height: max(s.height, 58)) }
        return NSSize(width: max(s.width, CommandBarView.widest + 2 * CommandBarView.margin), height: max(s.height, CommandBarView.height + 2 * CommandBarView.margin))
    }

    /// The small pill sits in the bottom-right corner of the bar's screen.
    private func cornerFrame() -> NSRect {
        AppDelegate.pillFrame(barSize(), in: (bar.screen ?? NSScreen.main)?.visibleFrame ?? .zero, clear: room)
    }

    /// In the bottom-left corner while the task has something to click in the
    /// other one (`clear`).
    static func pillFrame(_ size: NSSize, in vf: NSRect, clear: NSRect?) -> NSRect {
        let right = NSRect(x: vf.maxX - size.width - 10, y: vf.minY + 10, width: size.width, height: size.height)
        guard let clear, right.intersects(clear) else { return right }
        let left = NSRect(x: vf.minX + 10, y: right.minY, width: size.width, height: size.height)
        return left.intersects(clear) ? right : left
    }

    /// Grow or shrink the bar with its content (hold card, receipt), keeping
    /// its bottom edge where it is.
    private func resizeBar() {
        guard bar.isVisible else { return }
        if tellPlace() {
            DispatchQueue.main.async { [weak self] in self?.resizeBar() }
            return
        }
        if needsPlace {
            // Just opened from the pill: back to its own place, not wider
            // around the corner.
            needsPlace = false
            placeBar()
        } else if store.compact && store.phase.working && store.hold == nil {
            if let at = atCamera() {
                bar.setFrame(NotchPlace.frame(barSize(), screen: at.screen.frame), display: true)
            } else {
                bar.setFrame(cornerFrame(), display: true)
            }
        } else if store.notch != nil {
            placeBar()
        } else {
            let size = barSize()
            let f = bar.frame
            bar.setFrame(NSRect(x: f.midX - size.width / 2, y: f.minY, width: size.width, height: size.height), display: true)
        }
        sendOwnRects()
    }

    /// The text selected in the front app (not Oxidive), through
    /// Accessibility, to go with the next task. Password fields are skipped.
    private func captureSelection() {
        store.selection = nil
        guard let front = NSWorkspace.shared.frontmostApplication, front.processIdentifier != getpid() else { return }
        let app = AXUIElementCreateApplication(front.processIdentifier)
        var focused: AnyObject?
        guard AXUIElementCopyAttributeValue(app, kAXFocusedUIElementAttribute as CFString, &focused) == .success, let el = focused,
              CFGetTypeID(el) == AXUIElementGetTypeID() else { return }
        let e = el as! AXUIElement
        var sub: AnyObject?
        AXUIElementCopyAttributeValue(e, kAXSubroleAttribute as CFString, &sub)
        if (sub as? String) == (kAXSecureTextFieldSubrole as String) { return }
        var sel: AnyObject?
        guard AXUIElementCopyAttributeValue(e, kAXSelectedTextAttribute as CFString, &sel) == .success,
              let text = (sel as? String)?.trimmingCharacters(in: .whitespacesAndNewlines), !text.isEmpty else { return }
        store.selection = String(text.prefix(4000))
        store.selectionApp = front.localizedName ?? "the front app"
    }

    /// Give the keyboard back to the app in front without activating Oxidive:
    /// a non-activating panel stops being key when it is ordered out, and
    /// comes back on screen without taking the keyboard again.
    private func yieldKeyboard() {
        guard bar.isKeyWindow else { return }
        bar.orderOut(nil)
        bar.orderFrontRegardless()
        sendOwnRects()
    }

    /// Esc in the empty bar, or Option+Space: put it away.
    private func hideBar() {
        guard !store.phase.working else { return }
        store.selection = nil
        store.historyIndex = -1
        store.showReceipt = false
        store.asking = false
        tucked = false
        morph.cancel()
        bar.orderOut(nil)
        sendOwnRects()
    }

    /// Shrink the bar to the corner pill during a task, or bring it back.
    private func setCompact(_ on: Bool) {
        let on = on && store.phase.working
        guard on != store.compact else { return }
        needsPlace = !on
        widenWork?.cancel()
        reshape {
            store.compact = on
            store.widened = false
        }
    }

    // MARK: menus and icons beside the camera

    private var besideTimer: Timer?
    private var besideBusy = false
    private let besideQueue = DispatchQueue(label: "oxidive.beside", qos: .utility)

    /// How much room the menu bar leaves beside the camera now.
    private func lookBeside() {
        guard !besideBusy, bar.isVisible, store.notch != nil, let at = atCamera(), let top = NSScreen.screens.first?.frame.height else { return }
        besideBusy = true
        let f = at.screen.frame, front = NSWorkspace.shared.frontmostApplication?.processIdentifier
        let screen = CGRect(x: f.minX, y: top - f.maxY, width: f.width, height: f.height)
        besideQueue.async { [weak self] in
            let room = NotchPlace.beside(screen: screen, notch: at.notch, items: NotchPlace.items(front: front))
            DispatchQueue.main.async {
                self?.besideBusy = false
                self?.setBeside(room)
            }
        }
    }

    private func setBeside(_ room: CGFloat) {
        guard store.beside != room else { return }
        let was = store.beside
        let flips = [(store.resting, NotchPlace.restSide), (store.compact && store.phase.working && !store.widened, NotchPlace.pillSide)]
            .contains { $0.0 && NotchPlace.tight(was, $0.1) != NotchPlace.tight(room, $0.1) }
        if flips { reshape { store.beside = room } } else { store.beside = room }
    }

    private var widenWork: DispatchWorkItem?

    /// The narrow pill shows Stop while the pointer is on it.
    private func widen(_ on: Bool) {
        widenWork?.cancel()
        widenWork = nil
        guard on ? store.narrow : store.widened else { return }
        let work = DispatchWorkItem { [weak self] in
            guard let self, self.store.compact, self.store.phase.working, self.store.widened != on else { return }
            self.reshape { self.store.widened = on }
        }
        widenWork = work
        DispatchQueue.main.asyncAfter(deadline: .now() + NotchPlace.dwell, execute: work)
    }

    // MARK: from one shape to the next

    private let morph = BarMorph()
    private var shapes = 0
    /// Counts what the view reported as drawn.
    private var measured = 0

    /// Change the bar's size and place in one movement: a dark shape goes from
    /// the old one to the new one, and the bar comes up over it. With Reduce
    /// Motion on the bar only fades in.
    private func reshape(_ change: () -> Void) {
        let shown = bar.isVisible && (bar.alphaValue > 0 || morph.running)
        guard shown else {
            change()
            DispatchQueue.main.async { [weak self] in self?.resizeBar() }
            return
        }
        if !NSWorkspace.shared.accessibilityDisplayShouldReduceMotion, let screen = bar.screen, let from = drawnFrame() {
            let moving = morph.running
            morph.hold(at: from, hung: store.notch != nil, under: bar, on: screen)
            // Its window reaches the screen a frame or two after it is asked
            // for: the bar stays over it until then, or nothing is there.
            if !moving { AppDelegate.letDraw(frames: 2) }
        }
        unseen()
        // Nothing answers a question that cannot be seen: its time starts in `land`.
        if QuestionGuard.shared.isUp { QuestionGuard.shared.show(at: .infinity) }
        // And the bar is gone before it gets its new content.
        AppDelegate.letDraw(frames: 1)
        shapes += 1
        let turn = shapes, before = measured
        change()
        DispatchQueue.main.async { [weak self] in
            self?.resizeBar()
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.02) { self?.land(turn, before, tries: 4) }
        }
    }

    /// Hand what was changed so far to the window server and give it time to
    /// draw it. Waits on purpose: nothing else may change in between.
    private static func letDraw(frames: Int) {
        CATransaction.flush()
        usleep(UInt32(frames) * 17_000)
    }

    /// Out of sight before its content changes: a fade still running would
    /// bring it back, and the window server may take the new content first.
    private func unseen() {
        NSAnimationContext.runAnimationGroup { c in
            c.duration = 0
            bar.animator().alphaValue = 0
        }
        bar.alphaValue = 0
        CATransaction.flush()
    }

    /// Once the view has said where it is drawn now. The last change wins, and
    /// always brings the bar back into sight.
    private func land(_ turn: Int, _ before: Int, tries: Int) {
        guard turn == shapes else { return }
        if morph.running && measured == before && tries > 0 {
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.016) { [weak self] in self?.land(turn, before, tries: tries - 1) }
            return
        }
        if morph.running, measured != before, let to = drawnFrame() {
            morph.run(to: to, hung: store.notch != nil)
            rise(turn, over: to, after: 0.1, latest: ProcessInfo.processInfo.systemUptime + 0.32)
        } else {
            morph.cancel()
            rise(turn, over: nil, after: 0, latest: 0)
        }
    }

    /// Bring the bar back into sight over the shape. While the shape still
    /// grows, a bar half in sight is a grey rim around it: it waits until the
    /// shape has reached all of it, but never past `latest`.
    private func rise(_ turn: Int, over to: NSRect?, after wait: TimeInterval, latest: TimeInterval) {
        DispatchQueue.main.asyncAfter(deadline: .now() + wait) { [weak self] in
            guard let self, turn == self.shapes else { return }
            if let to, !self.morph.covers(to), ProcessInfo.processInfo.systemUptime < latest {
                return self.rise(turn, over: to, after: 0.008, latest: latest)
            }
            if QuestionGuard.shared.isUp { QuestionGuard.shared.show(at: ProcessInfo.processInfo.systemUptime) }
            NSAnimationContext.runAnimationGroup { c in
                c.duration = 0.15
                self.bar.animator().alphaValue = 1
            }
        }
    }

    /// All that is drawn of the bar as one rectangle, counted from the bottom.
    private func drawnFrame() -> NSRect? {
        guard !pieces.isEmpty, let height = NSScreen.screens.first?.frame.height else { return nil }
        let all = drawnBar().map { $0.insetBy(dx: 4, dy: 4) }.reduce(CGRect.null) { $0.union($1) }
        return all.isNull ? nil : NSRect(x: all.minX, y: height - all.maxY, width: all.width, height: all.height)
    }

    // MARK: at rest

    private var restWork: DispatchWorkItem?

    /// Nothing in the bar needs the user or is unread. A task that ended
    /// early keeps its card.
    static func mayRest(_ s: Store) -> Bool {
        !s.phase.working && s.phase != .listening && s.hold == nil && s.notice == nil && s.undoAsk == nil
            && (s.voice == .off || s.voice == .heard) && !s.correcting && s.draft.isEmpty && s.mode == .act
            && (!s.showReceipt || s.receipt == nil || s.receipt?.outcome == "done")
    }

    /// Six seconds, or as long as the answer takes to read.
    static func restDelay(_ s: Store) -> TimeInterval {
        guard s.showReceipt, let r = s.receipt else { return 6 }
        let words = r.summary.split(whereSeparator: \.isWhitespace).count
        return min(30, max(8, 4 + Double(words) * 0.35))
    }

    /// Fold the bar to its mark once nobody needs it, or open it when
    /// something in it does.
    private func planRest() {
        restWork?.cancel()
        restWork = nil
        guard UserDefaults.standard.bool(forKey: "autoShrink"), AppDelegate.mayRest(store) else {
            // In use now: from here on it folds as slowly as any other time.
            peeked = false
            return setResting(false)
        }
        // The open bar says how to speak: it stays until the first request.
        guard UserDefaults.standard.bool(forKey: "hasAsked") else { return }
        // While it has the keyboard the user is in it.
        guard !store.resting, !bar.isKeyWindow else { return }
        restIn(peeked ? NotchPlace.look : AppDelegate.restDelay(store))
    }

    private func restIn(_ delay: TimeInterval) {
        let work = DispatchWorkItem { [weak self] in
            guard let self, self.bar.isVisible, !self.bar.isKeyWindow, AppDelegate.mayRest(self.store) else { return }
            let mouse = NSEvent.mouseLocation, top = NSScreen.screens.first?.frame.height ?? 0
            if self.drawnBar().contains(where: { $0.contains(CGPoint(x: mouse.x, y: top - mouse.y)) }) {
                self.pointerSeen = Date()
                return self.restIn(self.peeked ? NotchPlace.look : 1.5)
            }
            // Counted from when the pointer left, not from the last look.
            if self.peeked {
                let left = NotchPlace.linger - Date().timeIntervalSince(self.pointerSeen)
                if left > 0 { return self.restIn(min(left, NotchPlace.look)) }
            }
            self.setResting(true)
        }
        restWork = work
        DispatchQueue.main.asyncAfter(deadline: .now() + delay, execute: work)
    }

    private func setResting(_ on: Bool) {
        guard on != store.resting else { return }
        if on { peeked = false }
        defer {
            if on {
                // Once the movement is over.
                DispatchQueue.main.asyncAfter(deadline: .now() + 0.6) { [weak self] in self?.tuck() }
            } else if tucked {
                tucked = false
                bar.orderFrontRegardless()
            }
        }
        reshape {
            store.resting = on
            // Text selected back then is not what the next task is about.
            if on {
                store.selection = nil
                store.asking = false
            }
        }
    }

    /// Opened by the pointer alone: folds soon after it leaves.
    private var peeked = false
    /// When the pointer was last on the bar it opened.
    private var pointerSeen = Date.distantPast
    private var peekWork: DispatchWorkItem?

    /// The pointer rests on the mark at the camera: the bar opens without
    /// taking the keyboard.
    private func peek(_ inside: Bool) {
        peekWork?.cancel()
        peekWork = nil
        guard inside, store.resting, store.notch != nil else { return }
        let work = DispatchWorkItem { [weak self] in
            // With a button down something is being dragged past.
            guard let self, self.store.resting, self.store.notch != nil, NSEvent.pressedMouseButtons == 0 else { return }
            NSHapticFeedbackManager.defaultPerformer.perform(.alignment, performanceTime: .default)
            self.peeked = true
            self.pointerSeen = Date()
            self.showBar(focus: false)
        }
        peekWork = work
        DispatchQueue.main.asyncAfter(deadline: .now() + NotchPlace.dwell, execute: work)
    }

    /// The mark at the camera is off the screen while an app fills it. The
    /// shortcut, the voice, a task or a question still bring the bar.
    private var tucked = false

    private func tuck() {
        guard tucked || (bar.isVisible && store.resting && store.notch != nil) else { return }
        let screen = NSScreen.screens.first { $0.frame.intersects(bar.frame) }
        let away = NotchPlace.on && store.resting && screen.map { NotchPlace.notch($0) != nil && NotchPlace.filled($0) } == true
        guard away != tucked else { return }
        tucked = away
        if away { bar.orderOut(nil) } else { bar.orderFrontRegardless() }
        sendOwnRects()
    }

    /// The glass pieces of the bar, as the view last measured them.
    private var pieces: [CGRect] = []

    /// Where the bar is drawn on the screen, from its top left.
    private func drawnBar() -> [CGRect] {
        guard bar.isVisible, let screen = NSScreen.screens.first else { return [] }
        return DrawnPieces.onScreen(pieces, window: bar.frame, screenHeight: screen.frame.height)
    }

    // MARK: out of the way while it works

    /// The bar opened from the pill and still has to go to its own place.
    private var needsPlace = false
    /// The user opened the bar during this task: it stays open.
    private var keptOpen = false
    /// The pill was only opened to show speech.
    private var foldAgain = false
    private var shrinkFor: String?
    private var shrinkWork: DispatchWorkItem?

    /// The user's own click or shortcut; it holds for the rest of the task.
    private func userSetCompact(_ on: Bool) {
        keptOpen = !on
        reopen?.cancel()
        reopen = nil
        store.opened = !on
        foldAgain = false
        // The click took the keyboard; the running task needs it back.
        yieldKeyboard()
        setCompact(on)
        planShrink()
    }

    /// What the task has to click and the bar may not cover, in screen
    /// coordinates. Until the task ends.
    private var room: NSRect?
    private var reopen: DispatchWorkItem?

    /// The core has something to click under the bar (`make_room`): the bar
    /// folds to its pill, the pill goes to the other corner. Not while the
    /// user needs it: the core then leaves the click.
    private func makeRoom(_ e: [String: Any]) {
        let n = { (k: String) in CGFloat((e[k] as? NSNumber)?.doubleValue ?? 0) }
        guard bar.isVisible, !bar.isKeyWindow, AppDelegate.mayShrink(store), let top = NSScreen.screens.first?.frame.height else { return }
        room = NSRect(x: n("x"), y: top - n("y") - n("h"), width: n("w"), height: n("h"))
        if store.compact {
            resizeBar()
        } else {
            setCompact(true)
        }
        // Someone who keeps the bar open gets it back once the clicks there
        // are over.
        guard keptOpen || !UserDefaults.standard.bool(forKey: "autoShrink") || reopen != nil else { return }
        reopen?.cancel()
        let work = DispatchWorkItem { [weak self] in
            self?.reopen = nil
            self?.setCompact(false)
        }
        reopen = work
        DispatchQueue.main.asyncAfter(deadline: .now() + 4, execute: work)
    }

    /// How long the bar stays once there is nothing left to do in it: two
    /// seconds, and more for a sentence that takes longer to read.
    /// At the camera a typed task leaves nothing to read: it folds at once.
    static func shrinkDelay(heard: String, note: Bool, hung: Bool = false) -> TimeInterval {
        if hung && heard.isEmpty && !note { return 0.3 }
        let words = heard.split(whereSeparator: \.isWhitespace).count
        return min(5, max(2, Double(words) * 0.2)) + (note ? 1.5 : 0)
    }

    /// Nothing in the bar needs the user: the task runs, its words are in,
    /// nobody types, corrects or answers. In Guide mode the bar is what the
    /// user follows, so it stays.
    static func mayShrink(_ s: Store) -> Bool {
        s.phase.working && s.phase != .holding && s.phase != .paused && s.hold == nil
            && (s.voice == .off || s.voice == .heard) && !s.correcting && s.draft.isEmpty && s.mode != .guide
    }

    /// Count down to the pill, or stop counting. The count starts when the
    /// heard sentence appears, not when the task does, and a task that keeps
    /// changing state does not start it again.
    private func planShrink() {
        let wanted = (UserDefaults.standard.bool(forKey: "autoShrink") || foldAgain) && !keptOpen && AppDelegate.mayShrink(store)
        let key = wanted ? store.heardText + "\n\(store.leftBehind)" : nil
        guard key != shrinkFor else { return }
        shrinkFor = key
        shrinkWork?.cancel()
        shrinkWork = nil
        if wanted { countDown(AppDelegate.shrinkDelay(heard: store.heardText, note: store.leftBehind > 0, hung: store.notch != nil)) }
    }

    private func countDown(_ delay: TimeInterval) {
        let pointer = NSEvent.mouseLocation
        let work = DispatchWorkItem { [weak self] in
            guard let self, self.shrinkFor != nil, !self.store.compact else { return }
            // Someone types into it, or moves the pointer over it.
            let at = NSEvent.mouseLocation
            let inside = self.bar.frame.insetBy(dx: CommandBarView.margin, dy: CommandBarView.margin).contains(at)
            if self.bar.isKeyWindow || (inside && at != pointer) {
                self.countDown(1.5)
                return
            }
            self.setCompact(true)
        }
        shrinkWork = work
        DispatchQueue.main.asyncAfter(deadline: .now() + delay, execute: work)
    }

    /// Only the chosen key is taken from other apps. While macOS or another
    /// app has it, the key from before goes on opening the bar.
    private func registerBarKey() {
        barKeyTimer?.invalidate()
        let modifier: Int
        switch Prefs.barShortcut {
        case "double_option":
            hotKey = nil
            KeyStatus.shared.barTaken = false
            return
        case "control_space": modifier = controlKey
        default: modifier = optionKey
        }
        let take = { [weak self] (m: Int) -> Bool in
            if self?.hotKey != nil && self?.barModifier == m { return true }
            guard !SystemKeys.taken(kVK_Space, m) else { return false }
            let k = HotKey(id: 1, keyCode: UInt32(kVK_Space), modifiers: UInt32(m)) { [weak self] in self?.toggleBar() }
            guard k.registered else { return false }
            self?.hotKey = k
            self?.barModifier = m
            return true
        }
        let ok = take(modifier)
        KeyStatus.shared.barTaken = !ok
        guard !ok else { return }
        if hotKey == nil { _ = take(optionKey) }
        // It may be freed in System Settings any moment.
        barKeyTimer = Timer.scheduledTimer(withTimeInterval: 3, repeats: true) { [weak self] t in
            if take(modifier) { t.invalidate(); KeyStatus.shared.barTaken = false } else if self == nil { t.invalidate() }
        }
    }

    /// Option+Shift+Space: voice off, and back to what it was.
    private func registerOffKey() {
        guard VoiceMode.offKey else { offKey = nil; KeyStatus.shared.offTaken = false; return }
        guard offKey == nil else { return }
        let k = SystemKeys.taken(kVK_Space, optionKey | shiftKey) ? nil : HotKey(id: 4, keyCode: UInt32(kVK_Space), modifiers: UInt32(optionKey | shiftKey)) {
            VoiceMode.set(VoiceMode.current == .off ? VoiceMode.before : .off)
        }
        offKey = k?.registered == true ? k : nil
        KeyStatus.shared.offTaken = offKey == nil
    }

    private func showVoiceMode() {
        let at = bar.isVisible ? bar.frame : nil
        MainActor.assumeIsolated { VoiceModeNotice.show(VoiceMode.current.rawValue, near: at) }
    }

    private func listenForKeys() {
        registerBarKey()
        registerOffKey()
        NotificationCenter.default.addObserver(forName: Notification.Name("voiceKeysChanged"), object: nil, queue: .main) { [weak self] _ in self?.registerOffKey() }
        NotificationCenter.default.addObserver(forName: Notification.Name("barShortcutChanged"), object: nil, queue: .main) { [weak self] _ in self?.registerBarKey() }
        doubleOption = DoubleOption { [weak self] in
            if ["both", "double_option"].contains(Prefs.barShortcut) { self?.toggleBar() }
        }
        escape = DoubleEscape(once: { [weak self] at in
            // No to a question is one Esc, wherever the keyboard is.
            guard let self, self.store.hold != nil, self.store.holdKind != "needs_you", QuestionGuard.shared.came(before: at) else { return }
            self.answerHold(false)
        }) { [weak self] in
            // A turn the button started is dropped; nothing was asked yet.
            if self?.voice.byButton == true { self?.voice.cancel() } else { self?.stop() }
        }
    }

    private func showBar(focus: Bool) {
        #if DEBUG
        if MicCapture.hidden { return }
        #endif
        // Hidden by "ẩn đi": only the talk key, the shortcut or a question
        // brings the bar back (focus = the user asked for it).
        if selfHidden && !focus { return }
        selfHidden = false
        if focus { peeked = false }
        setResting(false)
        // Under a question too: its answer can be typed.
        if focus && (!store.phase.working || store.hold != nil) { store.asking = true }
        defer { planRest() }
        if focus && !store.phase.working { captureSelection() }
        if !bar.isVisible { placeBar() }
        if focus && !store.phase.working { prewarm() }
        if focus {
            bar.makeKeyAndOrderFront(nil)
        } else {
            bar.orderFrontRegardless()
        }
        sendOwnRects()
    }

    /// Open the planner session while the user types or speaks, so the
    /// task starts about a second sooner. Gemini Live, which gets nothing
    /// but the setup, and Claude Code and Codex, which are started and get
    /// nothing at all. The session is dropped if unused for 30 s.
    private func prewarm() {
        let provider = Provider.current
        guard provider.cli || provider.id == "gemini", UserDefaults.standard.bool(forKey: "privacyAccepted") else { return }
        var ask: [String: Any] = ["cmd": "prewarm", "task": "", "model": Provider.model, "planner_url": Provider.url, "web_link": UserDefaults.standard.bool(forKey: "webLink"), "mac_sound": MacSound.on, "language": Prefs.voiceLanguage]
        if !provider.cli {
            guard let key = Keychain.read(provider.id) ?? ProcessInfo.processInfo.environment["GEMINI_API_KEY"] else { return }
            ask["key"] = key
        }
        core.send(ask)
    }

    private func toggleBar() {
        if store.hold != nil {
            // The way to a question by keyboard.
            showBar(focus: true)
        } else if store.phase.working && bar.isVisible {
            // The short bar opens first, then shrinks to the pill.
            userSetCompact(!store.compact && CommandBarView.expanded(store))
        } else if bar.isVisible && bar.isKeyWindow {
            hideBar()
        } else {
            showBar(focus: true)
        }
    }

    /// Give keyboard focus back to the app being driven: the panel never
    /// activated Oxidive, so dropping key status is enough.
    private func releaseFocus() {
        bar.orderOut(nil)
        bar.orderFrontRegardless()
    }

    /// The bar's frame in top-left screen points, for the core to refuse.
    private func sendOwnRects() {
        // Only what is drawn: clicks pass through the clear room around it.
        // A phone that wants to connect is a question too.
        let drawn = drawnBar()
        core.send(["cmd": "own_rects", "rects": (drawn + PhoneLink.shared.questionAt).map { [$0.minX, $0.minY, $0.width, $0.height] }])
        PhoneHand.Own.bar(bar, drawn)
    }

    /// The task is over and the bar changes to what came of it. One that starts
    /// again with corrected words goes on as it is: no blink in between.
    static func showsItsEnd(from was: Store.Phase, to now: Store.Phase, again: Bool) -> Bool {
        was.working && now == .done && !again
    }

    private func phaseChanged(_ p: Store.Phase) {
        if p.working && !UserDefaults.standard.bool(forKey: "hasAsked") { Prefs.save(true, "hasAsked") }
        if !p.working {
            liveSpoken = false
            keptOpen = false
            foldAgain = false
            store.opened = false
            room = nil
            reopen?.cancel()
            reopen = nil
        }
        setIcon(p)
        if p.working || !store.ink.isEmpty {
            if Prefs.overlay && !selfHidden { overlay.orderFrontRegardless() }
        } else {
            overlay.orderOut(nil)
        }
        // Drawings stay a while after the task so they can be followed.
        if p == .done && !store.ink.isEmpty {
            DispatchQueue.main.asyncAfter(deadline: .now() + 20) { [weak self] in
                guard let self, !self.store.phase.working else { return }
                self.store.ink = []
                self.overlay.orderOut(nil)
            }
        }
        if !p.working && store.compact {
            needsPlace = true
            reshape {
                store.compact = false
                store.widened = false
            }
        } else if store.notch != nil && AppDelegate.showsItsEnd(from: store.phase, to: p, again: dropDone && rerun != nil) {
            // An open bar grows to its result in the same movement. This runs
            // just before the phase changes.
            reshape {}
        }
        if p == .done {
            // The pill returns to idle; the receipt card stays until dismissed
            // or the next task, so Undo stays reachable.
            DispatchQueue.main.asyncAfter(deadline: .now() + 4) { [weak self] in
                guard let self, self.store.phase == .done else { return }
                self.store.phase = .idle
                self.store.status = "Ask Oxidive"
            }
        }
        DispatchQueue.main.async { [weak self] in self?.sendOwnRects() }
    }

    // MARK: actions

    /// `replay`: a recorded run to repeat step by step without the model.
    /// `spoken`: the task is said, not typed; its audio streams to Gemini Live.
    /// Save the last finished task as a recipe, under a name the user picks.
    private func saveRecipe() {
        let task = store.task
        guard let run = AppDelegate.replayableRuns()[task] else {
            notify(L("This run cannot be saved as a recipe."))
            return
        }
        let a = NSAlert()
        a.messageText = "Save as a recipe"
        a.informativeText = "Type this name in the bar (or pick it from the menu) to repeat these steps without the model. If the screen is different, Gemini Live takes over."
        let field = NSTextField(frame: NSRect(x: 0, y: 0, width: 300, height: 24))
        field.stringValue = task.count > 60 ? String(task.prefix(60)) : task
        a.accessoryView = field
        a.addButton(withTitle: "Save")
        a.addButton(withTitle: "Cancel")
        NSApp.activate(ignoringOtherApps: true)
        guard a.runModal() == .alertFirstButtonReturn else { return }
        notify(Recipes.save(name: field.stringValue, run: run) ? "Saved the recipe “\(field.stringValue)”." : "The recipe could not be saved.")
    }

    /// "Stop", "Stop.", "dừng lại", "thôi đi"…: a short phrase that means
    /// stop, said or typed while a task runs.
    static func meansStop(_ text: String) -> Bool {
        let plain = { (s: String) in s.folding(options: .diacriticInsensitive, locale: Locale(identifier: "vi")).replacingOccurrences(of: "đ", with: "d") }
        // Phrase by phrase, so "Don't! Stop!" still stops.
        let phrases = text.lowercased().precomposedStringWithCanonicalMapping.replacingOccurrences(of: "[’']", with: "", options: .regularExpression)
            .components(separatedBy: CharacterSet(charactersIn: ".,;:!?…\n"))
            .map { $0.components(separatedBy: CharacterSet.letters.inverted).filter { !$0.isEmpty } }
        guard (1...5).contains(phrases.joined().count) else { return false }
        let words: Set<String> = ["stop", "cancel", "halt", "abort", "enough", "dung", "ngung", "thoi", "huy"]
        // "dừng" / "ngừng" / "thôi" / "huỷ" fold to the same plain letters.
        return phrases.contains { p in
            p.indices.contains { i in
                guard words.contains(plain(p[i])) else { return false }
                // "Đừng dừng": the first word is a "don't", not a stop.
                if p[i] == "đừng", i + 1 < p.count, ["dừng", "ngừng"].contains(p[i + 1]) { return false }
                // "Dùng Safari đi" (use it) is no "dừng" when written with its
                // accent and followed by what to use. Alone, or before "lại",
                // "đi", "ngay"…, it may be a misheard "dừng": that stops.
                if p[i] == "dùng", i + 1 < p.count, !["lại", "đi", "ngay", "thôi", "luôn", "hết", "ở", "đây", "nhé", "nha", "nào", "mau", "liền", "rồi"].contains(p[i + 1]), !words.contains(plain(p[i + 1])) { return false }
                return i == 0 || !notAStop(p[i - 1], p[i])
            }
        }
    }

    /// Whether the word before a stop word makes it no order: "don't stop",
    /// "đừng dừng", "the next stop". Only what is certain: any doubt stops
    /// ("không dừng" may be "không, dừng!" written without its comma).
    private static func notAStop(_ before: String, _ word: String) -> Bool {
        if ["dont", "never", "not", "đừng"].contains(before) { return true }
        return word == "stop" && ["next", "last", "first", "final", "bus", "train", "a", "the"].contains(before)
    }

    /// The last word or two mean stop, whatever came before.
    static func endsInStop(_ text: String) -> Bool {
        // "Rừng" and the like are what a lone "dừng" is misheard as.
        let last = text.lowercased().split(separator: " ").suffix(2).map { $0.trimmingCharacters(in: .punctuationCharacters) }
        return meansStop(last.joined(separator: " ")) || ["rừng", "giừng", "zừng"].contains(last.last ?? "")
    }

    /// "Tiếp tục", "làm tiếp đi", "continue", "keep going": a whole short
    /// phrase that sends a waiting task on. "Tiếp tục viết báo cáo" asks for
    /// more than that and is added to the task as before.
    static func meansResume(_ text: String) -> Bool {
        let around: Set<String> = ["oxidive", "oi", "di", "nhe", "nha", "nao", "roi", "thoi", "giup", "toi", "minh", "em", "ban", "nua", "hay", "cu", "ok", "okay", "please", "now", "yes", "you", "can"]
        let words = SelfCommand.fold(text)
        guard !words.isEmpty, words.count <= 6 else { return false }
        return ["tiep tuc", "tiep", "lam tiep", "tiep tuc lam", "chay tiep", "tiep tuc chay", "lam viec tiep", "tiep tuc cong viec", "tiep tuc viec do", "choi tiep", "tiep tuc choi",
                "resume", "continue", "go on", "go ahead", "keep going", "carry on", "proceed", "resume the task", "continue the task", "continue working", "keep playing", "continue playing"]
            .contains(words.filter { !around.contains($0) }.joined(separator: " "))
    }

    /// What words said or typed during a task do: one of the control words,
    /// or "say" to add them to the task. `hold`: the kind of card that is up.
    static func duringTask(_ text: String, paused: Bool, hold: String?) -> String {
        // "Tiếp tục" is what the buttons of a paused task and of "do this
        // step yourself" say. It answers no card that asks for approval.
        if meansResume(text) {
            if hold == nil && paused { return "resume" }
            if hold == "needs_you" { return "go" }
        }
        if hold == nil && meansStop(text) { return "stop" }
        let word = text.lowercased().trimmingCharacters(in: .whitespacesAndNewlines.union(.punctuationCharacters))
        return ["stop", "cancel", "pause", "resume", "go"].contains(word) ? word : "say"
    }

    /// Whether the word "go" answers the card. From the open microphone it
    /// does not: whoever was overheard asking could be overheard agreeing.
    /// "Go on" after the user did a step themselves approves nothing.
    static func goCounts(handsFree: Bool, holdKind: String) -> Bool {
        !handsFree || holdKind == "needs_you"
    }

    /// The last task typed or said, for a one-time resume after a restart.
    private var lastTask: String?
    private var lastTaskHandsFree = false
    /// The last turn came from the open microphone: no key and no button
    /// says that the words were the user's.
    private var handsFreeTurn = false
    /// It came from a phone.
    private var phoneSaid = false
    /// The verb a phone was asked about, and until when an answer belongs to it.
    private var bare: (verb: String, until: Date)?
    private var scheduler: Scheduler?
    private var resumedOnce = false

    /// "Bạn muốn hoàn tác?" for 8 s, or until the next turn.
    private func askUndo(_ heard: String) {
        store.undoAsk = heard
        showBar(focus: false)
        undoGone?.cancel()
        let gone = DispatchWorkItem { [weak self] in self?.store.undoAsk = nil }
        undoGone = gone
        DispatchQueue.main.asyncAfter(deadline: .now() + 8, execute: gone)
    }
    private var undoGone: DispatchWorkItem?

    private func undoHeard() {
        store.undoAsk = nil
        guard !store.phase.working else { return }
        submit("hoàn tác")
    }

    static func meansMaybeUndo(_ text: String) -> Bool {
        text.precomposedStringWithCanonicalMapping.lowercased().trimmingCharacters(in: .whitespacesAndNewlines.union(.punctuationCharacters)) == "hoàn tất"
    }

    static func meansYes(_ text: String) -> Bool {
        ["ừ", "ừm", "ờ", "đúng", "đúng rồi", "phải", "có", "vâng", "yes", "yeah", "ok", "okay"].contains(text.precomposedStringWithCanonicalMapping.lowercased().trimmingCharacters(in: .whitespacesAndNewlines.union(.punctuationCharacters)))
    }

    private func submit(_ text: String, replay: String? = nil, spoken: Bool = false, said: Bool = false, resuming: Bool = false, handsFree: Bool = false) {
        if SelfCommand.enabled, replay == nil, store.hold == nil, let cmd = SelfCommand.classify(text) {
            store.draft = ""
            selfCommand(cmd)
            return
        }
        if store.phase.working {
            switch AppDelegate.duringTask(text, paused: store.phase == .paused, hold: store.hold == nil ? nil : store.holdKind) {
            case "stop", "cancel" where store.hold == nil: stop()
            case "pause": core.send(["cmd": "pause"])
            case "resume": core.send(["cmd": "resume"])
            case "go":
                if AppDelegate.goCounts(handsFree: handsFree, holdKind: store.holdKind) { answerHold(true) }
            case "cancel": answerHold(false)
            default: core.send(["cmd": "say", "text": text, "hands_free": handsFree])
            }
            store.draft = ""
            return
        }
        // The question is over with whatever comes next; "ừ" answers it,
        // unless it came from the open microphone.
        let undoAsked = store.undoAsk != nil
        store.undoAsk = nil
        if said && Self.meansMaybeUndo(text) { store.draft = ""; askUndo(text); return }
        var text = undoAsked && !spoken && !handsFree && Self.meansYes(text) ? "hoàn tác" : text
        if !acceptPrivacyOnce() { return }
        let provider = Provider.current
        let key = Keychain.read(provider.id)
        // Development runs may hand the core a key through the environment.
        let env = ProcessInfo.processInfo.environment
        let envKey = provider.id == "gemini" ? env["GEMINI_API_KEY"] : env["OXIDIVE_PLANNER_KEY"]
        if replay == nil && key == nil && !provider.local && !core.fake && env["OXIDIVE_STAND_IN"] == nil && envKey == nil {
            notify(L("Add your Gemini API key first (Set Up Oxidive, step 2)."))
            openSettings()
            return
        }
        // A task that names a saved recipe repeats its steps without the model.
        let recipe = replay == nil && !spoken ? Recipes.match(text) : nil
        store.draft = ""
        store.notice = nil
        if !spoken { Prefs.remember(text) }
        // "Im lặng" lasts for the task it was said in.
        quietThisTask = false
        dropDone = false
        if replay == nil, let sel = store.selection {
            text += "\n\nThe text selected in \(store.selectionApp) when I asked:\n\"\"\"\n\(sel)\n\"\"\""
        }
        store.selection = nil
        // Settings or the setup window in front would be what the model
        // sees and clicks: step back so the app the user was in is in front.
        // So does Oxidive itself when a link or a click on the bar made it
        // the active app: keys and background presses went to Oxidive.
        if NSApp.isActive {
            // An oxidive:// link activates Oxidive; deactivating alone left it
            // in front for a moment, and the task's first turn read Oxidive as
            // the front app (live race: first key 9 s after Start). The app
            // the user was in is brought back by name.
            if let other = lastOtherApp, !other.isTerminated {
                other.activate()
            }
            NSApp.deactivate()
        }
        // The bar is a non-activating panel: typing into it makes it the key
        // window without making Oxidive the active app, so the check above
        // misses it and the keyboard stays in the bar. The first keys of the
        // task then went into the bar (0.12.7 race: the page saw its first
        // key 8.5 s after Start). Hand the keyboard back to the app the user
        // was in, the bar staying on screen.
        yieldKeyboard()
        if !resuming {
            lastTask = (spoken || replay != nil) ? nil : text
            lastTaskHandsFree = handsFree
            resumedOnce = false
        }
        store.beginTask(spoken ? L("Listening…") : text, live: spoken, said: said)
        var cmd: [String: Any] = [
            "cmd": "start",
            "task": text,
            "mode": store.mode.rawValue,
            "speed": Prefs.speed,
            "strict": Prefs.strict,
            "confirm_all": Prefs.confirmAll,
            "pointer_cmd": Prefs.pointerCmd,
            "private_app": Prefs.privateApp,
            "speak": Prefs.replyVoice == "live",
            "background": Prefs.background,
            "app_notes": Prefs.appNotes,
            "excluded_apps": Prefs.excludedApps,
            "instructions": Prefs.instructions,
            "recent_tasks": UserDefaults.standard.bool(forKey: "recentTasks"),
            "language": Prefs.voiceLanguage,
            "model": Provider.model,
            "planner_url": (replay ?? recipe?.path).map { "replay:" + $0 } ?? Provider.url,
            "recipe_fallback": recipe != nil,
            "spoken": spoken,
            "hands_free": handsFree,
            "undo_asked": undoAsked && !handsFree,
            "local_words": spoken && listensEarly && MacListener.ready(Prefs.voiceLanguage),
            // 0 means no limit; Stop, double Escape and "stop" still end a run.
            "max_actions": { let m = UserDefaults.standard.object(forKey: "maxActions") as? Int ?? 0; return m == 0 ? 100_000 : m }(),
            "verify_done": UserDefaults.standard.bool(forKey: "verifyDone"),
            "check_risky": UserDefaults.standard.bool(forKey: "checkRisky"),
            "bypass": UserDefaults.standard.integer(forKey: "holdCountdown") == -1,
            // Multi-step tasks (judged by Gemini Decision 2) plan with a
            // stronger Gemini model; simple ones stay on Gemini Live.
            "route": Provider.current.id == "gemini" && UserDefaults.standard.bool(forKey: "routeHard"),
            "game": UserDefaults.standard.string(forKey: "gameChoice") == "on",
            "auto_game": (UserDefaults.standard.string(forKey: "gameChoice") ?? "auto") == "auto",
            // Off unless set by hand: defaults write dev.nhtera.oxidive logControls -bool true
            "control_log": UserDefaults.standard.bool(forKey: "logControls") ? NSHomeDirectory() + "/Library/Application Support/Oxidive/control-log" : "",
            "web_link": UserDefaults.standard.bool(forKey: "webLink"),
            "mac_sound": MacSound.on,
            "bg_web": UserDefaults.standard.bool(forKey: "bgWeb"),
            "reasoning": UserDefaults.standard.string(forKey: "reasoningEffort") ?? "",
            "mcp_servers": MCPServersEditor.current,
            "hard_model": UserDefaults.standard.string(forKey: "hardModel") ?? "gemini-3.8-flash",
        ]
        // Gemini Decision 2 runs with the Gemini key, whichever provider
        // plans: the double-checks when they are on, and at every task's
        // start one pass that tells board games and puzzles (the planner
        // thinks harder) and 2048-style tile games (the fast key lane) apart.
        if let g = Keychain.read("gemini") ?? ProcessInfo.processInfo.environment["GEMINI_API_KEY"] {
            cmd["decision_key"] = g
        }
        if let key { cmd["key"] = key }
        core.send(cmd)
        releaseFocus()
    }

    /// Before the first frame ever leaves the Mac, say what is sent and where.
    private func acceptPrivacyOnce() -> Bool {
        if UserDefaults.standard.bool(forKey: "privacyAccepted") { return true }
        let a = NSAlert()
        a.messageText = "Oxidive sends your screen to Google while a task runs"
        a.informativeText = "During a task, pictures of your screen and the names of on-screen controls go to Gemini Live to plan each step, and only then. Oxidive's own windows and apps on your excluded list are left out. Recordings of each run stay on this Mac. The menu bar shows when the screen is being shared."
        a.addButton(withTitle: "Continue")
        a.addButton(withTitle: "Cancel")
        NSApp.activate(ignoringOtherApps: true)
        let ok = a.runModal() == .alertFirstButtonReturn
        if ok { Prefs.save(true, "privacyAccepted") }
        return ok
    }

    // MARK: voice

    /// A note over the bar for 10 s (or until the next task).
    private func notify(_ text: String, sticky: Bool = false) {
        store.notice = text
        showBar(focus: false)
        guard !sticky else { return }
        DispatchQueue.main.asyncAfter(deadline: .now() + 10) { [weak self] in
            if self?.store.notice == text { self?.store.notice = nil }
        }
    }

    /// Say in the bar why voice did not start (it used to fail silently).
    private func voiceProblem(_ text: String) {
        Log.app("voice: \(text)")
        if voiceTesting {
            voiceTesting = false
            store.voiceTest = text
            return
        }
        guard !store.phase.working else { return }
        if store.phase == .listening { store.phase = .idle }
        notify(text)
        if text.hasPrefix("Microphone access is off") {
            NSWorkspace.shared.open(URL(string: "x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone")!)
        }
    }

    /// The talk key went down during a task: hold its actions until the
    /// words are in, so nothing planned before them runs meanwhile.
    private var pausedForTalk = false

    /// The sound of a quiet voice in hands-free mode, which may be a
    /// television: it stays here, and nothing shows, until its words (heard
    /// on this Mac) ask for something or it ends.
    private var held: [String]?
    private var heldWords = ""
    /// A quiet voice's words asked for nothing that is known here: when the
    /// planner finds nothing in them either, nothing is said about it.
    private var maybeNothing = false

    /// Whether the turn is held back.
    private func holdBack() -> Bool {
        guard handsFree.faint, !voice.keyDown, !voiceTesting, !glide.gliding, Prefs.voiceEngine == "live",
              Provider.current.id == "gemini", MacListener.ready(Prefs.voiceLanguage) else { return false }
        held = []
        heldWords = ""
        earlyListen = true
        listener.start(locale: Prefs.voiceLanguage) { [weak self] partial in
            guard let self, self.earlyListen else { return }
            guard self.held != nil else {
                self.store.heardSoFar(partial)
                self.core.send(["cmd": "voice_partial", "text": partial])
                return
            }
            self.heldWords = partial
            if Asks.asks(partial) || self.voice.keyDown { self.letThrough() } else if Asks.isTalk(partial) { self.voice.cancel() }
        }
        return true
    }

    /// The held turn is a turn like any other from here on.
    private func letThrough() {
        guard let sound = held else { return }
        held = nil
        let working = store.phase.working
        if working || !listensEarly {
            earlyListen = false
            listener.end { _ in }
        }
        talkStarted(heard: true)
        // A task has begun with it, or runs: `submit` cleared this.
        maybeNothing = !working && !Asks.asks(heldWords)
        sound.forEach { core.send(["cmd": "voice_audio", "data": $0]) }
        if earlyListen, !heldWords.isEmpty {
            store.heardSoFar(heldWords)
            core.send(["cmd": "voice_partial", "text": heldWords])
        }
    }

    private var nothingAsked = false

    private func maybeTalk(_ e: [String: Any]) {
        // Heard with no key held, and the planner found nothing asked of it:
        // people talking to each other. Nothing is shown or said for it.
        if handsFreeTurn {
            let entry = e["entry"] as? [String: Any]
            switch e["ev"] as? String {
            case "step": nothingAsked = entry?["action"] as? String == "done" && (entry?["args"] as? [String: Any])?["nothing_asked"] as? Bool == true
            case "done" where nothingAsked:
                nothingAsked = false
                if e["actions"] as? Int == 0 {
                    maybeNothing = false
                    quietThisTask = true
                    dropDone = true
                    return
                }
            default: break
            }
        }
        guard maybeNothing else { return }
        switch e["ev"] as? String {
        case "step":
            let action = (e["entry"] as? [String: Any])?["action"] as? String ?? ""
            if !["listen", "heard", "local_words", "done", "fast_plan", "fast_pick", "fence"].contains(action) { maybeNothing = false }
        case "hold": maybeNothing = false
        case "done":
            maybeNothing = false
            quietThisTask = true
            dropDone = true
            if Asks.count(heldWords) > 3 { handsFree.wasTalk() }
        default: break
        }
    }

    /// The planner asks what the Mac's own sound said. The words go back as
    /// data for this task, never through `say`.
    private func hearMac(_ e: [String: Any]) {
        guard let id = e["id"] as? Int else { return }
        MacSound.shared.hear(seconds: e["seconds"] as? Int ?? 60, language: e["language"] as? String ?? "") { [weak self] text, why in
            var cmd: [String: Any] = ["cmd": "mac_heard", "id": id, "text": text]
            if let why { cmd["why"] = why }
            self?.core.send(cmd)
        }
    }

    /// `heard`: the turn was held back until now.
    private func talkStarted(heard: Bool = false) {
        MacSound.shared.giveWay()
        dropPhoneTurn()
        if !heard && holdBack() { return }
        maybeNothing = false
        store.heardDone = false
        selfHidden = false
        dropHeard = false
        liveTurn = false
        handsFreeTurn = !voice.keyDown
        phoneSaid = false
        store.handsFreeTurn = handsFreeTurn
        // Someone speaks: Oxidive stops talking and listens.
        speaker.hush()
        macVoice.hush()
        geminiVoice.hush()
        if store.correcting {
            // Saying it again takes the place of correcting it by hand.
            store.correcting = false
            yieldKeyboard()
            if pausedForEdit { pausedForEdit = false; pausedForTalk = true }
        }
        // The page scrolls by itself: it stands still from here, and the
        // words steer it. Heard on this Mac when that is possible, so "dừng"
        // needs no server; else by the chosen engine.
        let overGlide = !voiceTesting && glide.begin(byKey: voice.keyDown, local: MacListener.ready(Prefs.voiceLanguage))
        if overGlide {
            core.send(["cmd": "talk", "on": true, "hands_free": !glide.byKey])
            if glide.turn == .local {
                store.voiceStarted()
                listener.start(locale: Prefs.voiceLanguage, steering: true) { [weak self] partial in
                    self?.store.heardSoFar(partial)
                    self?.core.send(["cmd": "voice_partial", "text": partial])
                }
                return
            }
        }
        if !overGlide && store.phase.working && store.phase != .paused && !voiceTesting {
            core.send(["cmd": "pause"])
            pausedForTalk = true
        }
        // Before the first spoken task: a key and the one-time privacy note.
        // Asking in the middle of a held key lost the words, so ask now and
        // listen on the next hold.
        if !store.phase.working && !voiceTesting && ["live", "gemini"].contains(Prefs.voiceEngine) {
            let env = ProcessInfo.processInfo.environment
            let hasKey = Keychain.read(Provider.current.id) != nil || env["GEMINI_API_KEY"] != nil || Provider.current.local
            if !hasKey {
                voice.release()
                voiceProblem("Add your Gemini API key first (Set Up Oxidive, step 2), then hold Right Option and speak.")
                openOnboarding()
                return
            }
            if !UserDefaults.standard.bool(forKey: "privacyAccepted") {
                voice.release()
                DispatchQueue.main.async { [weak self] in
                    guard let self, self.acceptPrivacyOnce() else { return }
                    self.notify(L("Ready. Hold Right Option, or click the microphone, and speak."))
                    self.showBar(focus: false)
                }
                return
            }
        }
        if !voiceTesting { store.voiceStarted() }
        // Fastest: say the task straight to Gemini Live. The session, screen
        // and controls are ready while you speak; no speech-to-text step.
        if Prefs.voiceEngine == "live" && !store.phase.working && !voiceTesting && Provider.current.id == "gemini" {
            liveHeard = ""
            liveSpoken = true
            liveTurn = true
            spokenTurn += 1
            submit("(spoken task)", spoken: true, handsFree: handsFreeTurn)
            // Words as they are spoken, from the Mac's recognizer, only where
            // it runs on this Mac: a finished part ("open Calculator, then")
            // can start before the key comes up.
            if listensEarly {
                earlyListen = true
                if heard { return }
                listener.start(locale: Prefs.voiceLanguage) { [weak self] partial in
                    guard let self, self.earlyListen else { return }
                    self.store.heardSoFar(partial)
                    self.core.send(["cmd": "voice_partial", "text": partial])
                }
            }
            return
        }
        if Prefs.voiceEngine == "mac" {
            listener.start(locale: Prefs.voiceLanguage) { [weak self] partial in
                // Late words of a turn that was dropped.
                if self?.store.voice == .off && self?.voiceTesting == false { return }
                self?.store.heard = partial
                self?.store.heardSoFar(partial)
            }
        }
        var cmd: [String: Any] = ["cmd": "voice_start"]
        if Prefs.voiceEngine == "mac" {
            // The Mac recognizes the speech; the core is not involved.
        } else if Prefs.voiceEngine == "local", let local = Prefs.localModel?.command(language: Prefs.voiceLanguage) {
            // Recognized on this Mac: no key, nothing sent.
            cmd["local"] = local
            cmd["language"] = String(Prefs.voiceLanguage.prefix(2))
        } else if Prefs.voiceEngine == "whisper" && !Prefs.sttCmd.isEmpty {
            // The voice stays on this Mac: no key goes with it.
            cmd["local"] = Prefs.sttCmd
            cmd["hint"] = AppDelegate.voiceHint()
            cmd["language"] = String(Prefs.voiceLanguage.prefix(2))
        } else if let key = Keychain.read() {
            cmd["key"] = key
            // Gemini transcription: the language the user speaks, as a hint.
            cmd["language"] = Prefs.voiceLanguage
        }
        helperTurn = cmd["local"] != nil
        if Prefs.voiceEngine != "mac" { core.send(cmd) }
        store.heardDone = false
        if !store.phase.working {
            phaseBeforeTalk = store.phase
            store.draft = ""
            store.phase = .listening
            store.status = "Listening"
        }
        showBar(focus: false)
    }

    /// The talk key came up and the words are in: start a task, or add the
    /// words to the running one.
    /// Settings > Test voice: listen for 5 s with the chosen engine and show
    /// what was heard, without starting a task.
    private func testVoice() {
        voiceTesting = true
        testPeak = 0
        store.voiceTest = "Listening for 5 s…"
        voice.press()
        DispatchQueue.main.asyncAfter(deadline: .now() + 5) { [weak self] in
            self?.store.voiceTest = "Transcribing…"
            self?.voice.release()
        }
    }

    private var listensEarly: Bool {
        UserDefaults.standard.bool(forKey: "actWhileSpeaking") && MacListener.onDevice(Prefs.voiceLanguage)
    }

    /// The words of a turn that began over a scrolling page. What they mean
    /// is the core's to say ("dừng chân ở Huế" is no stop), so they do not
    /// go through `submit`.
    private func glideSaid(_ text: String) {
        let cloud = glide.turn == .cloud
        // The core may have said already which command the words became.
        if !cloud && !store.heardFinal { store.heardAll(text) }
        switch glide.end(text) {
        case .tell(let t):
            if cloud && !t.isEmpty { core.send(["cmd": "say", "text": t, "hands_free": handsFreeTurn]) } else { core.send(["cmd": "talk", "on": false, "text": t]) }
        case .submit(let t): submit(t, said: true, handsFree: handsFreeTurn)
        case .nothing: break
        }
    }

    private func talkFinished() {
        // Only now may the next sentence from a phone begin.
        defer { phoneWords = false; PhoneLink.shared.turnOver() }
        let text = store.heard.trimmingCharacters(in: .whitespacesAndNewlines)
        store.heard = ""
        if phoneWords { Log.app(phoneSound.line(engine: Prefs.voiceEngine, words: text.split(whereSeparator: \.isWhitespace).count, why: store.heardWhy)) }
        if glide.turn == .cloud {
            glideSaid(text)
            return
        }
        if voiceTesting {
            voiceTesting = false
            let level = String(format: "mic peak %.2f", testPeak)
            let auth = ["not asked", "denied", "restricted", "allowed"][min(3, SFSpeechRecognizer.authorizationStatus().rawValue)]
            store.voiceTest = text.isEmpty ? "Nothing heard (\(level), speech recognition \(auth)\(listener.lastError.isEmpty ? "" : ", " + listener.lastError))" : "Heard: \(text) (\(level))"
            store.draft = ""
            if store.phase == .listening { store.phase = .idle; store.status = "Ask Oxidive" }
            return
        }
        if store.phase == .listening {
            store.phase = phaseBeforeTalk == .listening ? .idle : phaseBeforeTalk
            store.status = "Ask Oxidive"
        }
        // The words go first, then the task resumes: its next look carries
        // them, and the actions planned before them were skipped.
        defer {
            if pausedForTalk {
                pausedForTalk = false
                if store.phase.working { core.send(["cmd": "resume"]) }
            }
        }
        guard !text.isEmpty else {
            let why = store.heardWhy.map { L($0) }
            if phoneSaid { PhoneLink.shared.unheard(why) } else if let why { notify(why) }
            return
        }
        // Locked while the words were being written down.
        if phoneSaid, PhoneLink.shared.info.locked { return PhoneLink.shared.unheard(PhoneLink.shared.whyLocked) }
        if phoneSaid, !store.phase.working {
            guard let whole = wholeTask(text) else { return }
            return submit(whole, said: true, handsFree: true)
        }
        submit(text, said: true, handsFree: handsFreeTurn)
    }

    /// What a phone asks for, or nil when it was asked back first.
    private func wholeTask(_ text: String) -> String? {
        var text = text
        if let b = bare, b.until > Date() { text = BareVerb.whole(b.verb, text) }
        bare = nil
        guard Recipes.match(text) == nil, let v = BareVerb.verb(text) else { return text }
        bare = (v, Date().addingTimeInterval(60))
        PhoneLink.shared.ask(BareVerb.question(v))
        return nil
    }

    // MARK: the microphone button

    /// The last turn went straight to Gemini Live as a task of its own.
    private var liveTurn = false
    /// The last turn went to the speech helper on this Mac.
    private var helperTurn = false
    /// The words of a dropped turn are still to come and are not used.
    private var dropHeard = false
    /// The running task was called off by its own bar: it ends without a card.
    private var dropDone = false
    private var buttonTimer: Timer?
    private var buttonKeys: [HotKey] = []

    private func buttonTalk(_ on: Bool) {
        store.buttonTalk = on
        buttonTimer?.invalidate()
        buttonTimer = nil
        // While the button's turn runs the keyboard is with the app in front,
        // so its two keys are taken from everywhere, and only for that long:
        // Esc drops the turn, Command+D sends it.
        buttonKeys = !on ? [] : [
            HotKey(id: 2, keyCode: UInt32(kVK_Escape), modifiers: 0) { [weak self] in self?.voice.cancel() },
            HotKey(id: 3, keyCode: UInt32(kVK_ANSI_D), modifiers: UInt32(cmdKey)) { [weak self] in
                if self?.voice.byButton == true { self?.voice.button() }
            },
        ]
        // Speaking is about the app in front. Each click on the bar takes the
        // keyboard, so it goes back after the first and after the last.
        yieldKeyboard()
        guard on else { return }
        // No key comes up when the user walks away: half a minute without a
        // sound, or five minutes in all, closes the microphone. What was
        // said goes to the box, not to work.
        let began = Date().timeIntervalSinceReferenceDate
        buttonTimer = Timer.scheduledTimer(withTimeInterval: 1, repeats: true) { [weak self] _ in
            guard let self, self.store.voice == .listening else { return }
            let now = Date().timeIntervalSinceReferenceDate
            guard now - max(began, VoiceMeter.shared.lastSpeech) > 30 || now - began > 300 else { return }
            let words = self.store.heardText
            let added = self.store.heardAdds
            self.voice.cancel()
            if !added { self.store.draft = words }
            self.notify(L("Stopped listening after a long silence. Nothing was sent."))
        }
    }

    /// The turn was dropped: nothing it said is used, a task it started ends,
    /// and a task it paused goes on.
    private func talkCancelled() {
        if held != nil {
            // Nothing began, and nothing was sent.
            held = nil
            earlyListen = false
            listener.end { _ in }
            handsFree.wasTalk()
            return
        }
        store.voiceDropped()
        store.heard = ""
        if glide.turn != .none {
            if glide.turn == .local { listener.end { _ in } } else { dropWords() }
            _ = glide.end("")
            core.send(["cmd": "talk", "on": false, "text": ""])
            return
        }
        if earlyListen {
            earlyListen = false
            spokenTurn += 1
            listener.end { _ in }
        }
        if liveTurn {
            liveTurn = false
            liveSpoken = false
            if store.phase.working {
                stop()
                quietThisTask = true
                dropDone = true
            }
            return
        }
        dropWords()
        store.draft = ""
        if store.phase == .listening {
            store.phase = phaseBeforeTalk == .listening ? .idle : phaseBeforeTalk
            store.status = "Ask Oxidive"
        }
        if pausedForTalk {
            pausedForTalk = false
            if store.phase.working { core.send(["cmd": "resume"]) }
        }
    }

    private func dropWords() {
        if Prefs.voiceEngine == "mac" {
            listener.end { _ in }
        } else if !helperTurn {
            // The helper on this Mac recognizes nothing before the end is
            // sent, and its next turn starts clean. Gemini has the audio.
            core.send(["cmd": "voice_end", "drop": true])
            dropHeard = true
        }
    }

    /// The transcript of a dropped turn.
    private func dropped(_ e: [String: Any]) -> Bool {
        // A task's own words are not the voice lane's.
        guard dropHeard, e["ev"] as? String == "heard", e["task"] as? Bool != true else { return false }
        if e["done"] as? Bool == true { dropHeard = false; PhoneLink.shared.turnOver() }
        return true
    }

    // MARK: correcting what was heard

    private var pausedForEdit = false
    /// The corrected task, until the first try has really stopped.
    private var rerun: String?
    private var rerunGap: DispatchWorkItem?

    /// The sentence opens for typing. A running task waits meanwhile: it may
    /// be doing the wrong thing.
    private func startCorrecting() {
        guard store.canCorrect, !store.correcting else { return }
        pausedForEdit = false
        if store.phase.working && store.phase != .paused && store.phase != .holding {
            core.send(["cmd": "pause"])
            pausedForEdit = true
        }
        store.correcting = true
        bar.makeKeyAndOrderFront(nil)
    }

    /// `nil`: leave it as it was.
    private func endCorrecting(_ text: String?) {
        guard store.correcting else { return }
        store.correcting = false
        let waiting = pausedForEdit
        pausedForEdit = false
        yieldKeyboard()
        let old = store.heardText
        let new = (text ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
        let working = store.phase.working
        if new.isEmpty || (new == old && working) {
            if waiting && working { core.send(["cmd": "resume"]) }
            return
        }
        if store.heardAdds && !working {
            // Its task ended meanwhile: alone the words are no task, so they
            // wait in the box.
            store.draft = new
            return
        }
        if working && store.heardAdds {
            // Words added to a task: put right, and the task goes on.
            store.corrected(new)
            core.send(["cmd": "say", "text": "Correction: I said “\(new)”, not “\(old)”."])
            if waiting { core.send(["cmd": "resume"]) }
            return
        }
        liveSpoken = false
        liveCheck?.cancel()
        store.corrected(new)
        guard working else {
            runCorrected(new)
            return
        }
        stop()
        quietThisTask = true
        dropDone = true
        rerun = new
    }

    /// Actions of the last try that stay as they are.
    private var doneBefore: Int { store.navigated ? 0 : store.receipt?.actions ?? 0 }

    private func runCorrected(_ text: String) {
        let before = doneBefore
        store.corrected(text)
        submit(text, said: true, handsFree: phoneCorrects)
        phoneCorrects = false
        if store.phase.working { store.leftBehind = before }
    }

    /// A task that was called off is over: no card for it, and the corrected
    /// one starts, never beside it.
    private func afterStopped(_ e: [String: Any]) {
        switch e["ev"] as? String {
        case "error" where e["fatal"] as? Bool == true:
            // The core went down with it. Keep the words, start nothing.
            dropDone = false
            if let text = rerun {
                rerun = nil
                lastTask = nil
                store.draft = text
            }
        case "done" where dropDone:
            dropDone = false
            store.showReceipt = false
            guard let text = rerun else {
                store.receipt = nil
                store.phase = .idle
                store.status = "Ask Oxidive"
                return
            }
            rerun = nil
            store.phase = .thinking
            store.status = "Starting again with your words"
            let gap = DispatchWorkItem { [weak self] in
                guard let self else { return }
                self.rerunGap = nil
                self.store.phase = .idle
                self.runCorrected(text)
            }
            rerunGap = gap
            // The core lets go of a task a moment after it says it is done.
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.3, execute: gap)
        default: break
        }
    }

    // MARK: self-commands (trial, OXIDIVE_SELFCMD=1)

    private var selfHidden = false
    private var quietThisTask = false
    private var lastReply: String?
    private var liveSpoken = false
    private var liveHeard = ""
    private var liveCheck: DispatchWorkItem?

    private func selfCommand(_ cmd: SelfCommand) {
        Log.app("self-command: \(cmd.rawValue)")
        switch cmd {
        case .hide:
            selfHidden = true
            tucked = false
            store.showReceipt = false
            morph.cancel()
            bar.orderOut(nil)
            overlay.orderOut(nil)
            sendOwnRects()
        case .show:
            showBar(focus: false)
            if store.phase.working || !store.ink.isEmpty, Prefs.overlay { overlay.orderFrontRegardless() }
        case .quiet:
            quietThisTask = true
            speaker.hush()
            macVoice.hush()
            geminiVoice.hush()
        case .talk:
            quietThisTask = false
        case .repeatReply:
            quietThisTask = false
            guard let r = lastReply else { return }
            if Prefs.replyVoice == "gemini" { geminiVoice.say(r) } else { macVoice.say(r) }
        }
    }

    private func stop() {
        rerun = nil
        phoneCorrects = false
        if let gap = rerunGap {
            // Between the first try and the corrected one: nothing runs.
            gap.cancel()
            rerunGap = nil
            store.phase = .idle
            store.status = "Ask Oxidive"
            return
        }
        guard store.phase.working else { return }
        core.send(["cmd": "stop"])
        speaker.hush()
        macVoice.hush()
        geminiVoice.hush()
        store.status = "Stopping"
    }

    private func pauseOrResume() {
        let paused = store.phase == .paused
        // The click took the keyboard; a task that goes on types with it.
        if paused { yieldKeyboard() }
        core.send(["cmd": paused ? "resume" : "pause"])
    }

    private func answerHold(_ go: Bool) {
        guard store.hold != nil else { return }
        store.hold = nil
        releaseFocus()
        // Told last: at the camera the lines above take about 60 ms, and the
        // core presses an approved key at once, into whatever has the keyboard.
        core.send(["cmd": "hold", "go": go])
    }

    private func undo() {
        store.showReceipt = false
        store.beginTask("Undo the last task")
        store.status = "Undoing"
        core.send(["cmd": "undo"])
    }

    private func openRecorder() {
        if recorderWindow == nil {
            let w = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 760, height: 420), styleMask: [.titled, .closable, .resizable], backing: .buffered, defer: false)
            w.title = "Oxidive Flight Recorder"
            w.isReleasedWhenClosed = false
            w.sharingType = Windows.sharing
            w.contentView = NSHostingView(rootView: RecorderView(store: store))
            w.center()
            recorderWindow = w
        }
        NSApp.activate(ignoringOtherApps: true)
        recorderWindow?.makeKeyAndOrderFront(nil)
    }

    private var onboarding: NSWindow?
    private func openOnboarding() {
        if onboarding == nil {
            onboarding = Windows.onboarding(OnboardingView(store: store, tryTask: { [weak self] t in
                self?.core.send(["cmd": "status"])
                self?.showBar(focus: false)
                self?.submit(t)
            }, finish: { [weak self] in
                Prefs.save(true, "onboarded")
                self?.core.send(["cmd": "status"])
                self?.onboarding?.close()
            }))
        }
        core.send(["cmd": "status"])
        NSApp.activate(ignoringOtherApps: true)
        onboarding?.makeKeyAndOrderFront(nil)
    }
    @objc private func menuSetup() { openOnboarding() }

    /// Everything needed to understand a problem on another Mac, on the
    /// clipboard and in a file: versions, the Mac, permissions, devices,
    /// settings (no keys), the logs and the latest crash report.
    @objc private func menuDiagnostics() {
        let text = Diagnostics.report()
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(text, forType: .string)
        let file = Log.dir.appendingPathComponent("diagnostics.txt")
        try? text.write(to: file, atomically: true, encoding: .utf8)
        notify("Diagnostics copied (\(text.count / 1000) KB) and saved to ~/Library/Logs/Oxidive/diagnostics.txt. Paste them to the developer.")
        NSWorkspace.shared.activateFileViewerSelecting([file])
    }

    private func openSettings() {
        if settings == nil {
            settings = Windows.settings(SettingsView(store: store, recheck: { [weak self] in self?.core.send(["cmd": "status"]) }, testVoice: { [weak self] in self?.testVoice() }))
        }
        core.send(["cmd": "status"])
        NSApp.activate(ignoringOtherApps: true)
        settings?.makeKeyAndOrderFront(nil)
        // No control starts with the keyboard focus (it drew a ring around
        // the first tab).
        DispatchQueue.main.async { [weak self] in self?.settings?.makeFirstResponder(nil) }
    }
}

// MARK: the iPhone app

extension AppDelegate: PhoneDriver {
    private func startPhones() {
        PhoneLink.shared.driver = self
        PhoneLink.shared.onQuestion = { [weak self] in self?.sendOwnRects() }
        PhoneLink.shared.$held.sink { [weak self] on in self?.heldItem?.isHidden = !on }.store(in: &subs)
        PhoneHand.Own.passesThrough(overlay)
        NSEvent.addLocalMonitorForEvents(matching: PhoneHand.kinds, handler: PhoneHand.forWindows)
        for n in [NSWindow.didBecomeKeyNotification, NSWindow.didResignKeyNotification] {
            // Once the change is over.
            NotificationCenter.default.addObserver(forName: n, object: nil, queue: nil) { _ in DispatchQueue.main.async { PhoneHand.Own.window(NSApp.keyWindow != nil) } }
        }
        for (n, on) in [(NSMenu.didBeginTrackingNotification, true), (NSMenu.didEndTrackingNotification, false)] {
            NotificationCenter.default.addObserver(forName: n, object: nil, queue: nil) { _ in PhoneHand.Own.menu(on) }
        }
        store.onBegin = { text, live in PhoneLink.shared.begin(text, live: live) }
        store.$heardText.combineLatest(store.$heardFinal).sink { PhoneLink.shared.heard($0, done: $1) }.store(in: &subs)
        PhoneLink.shared.apply()
    }

    var phoneCanUndo: Bool { !store.phase.working && (store.receipt?.undoSteps ?? 0) > 0 }
    var phoneTaskRuns: Bool { store.phase.working }
    var phoneTaskPaused: Bool { store.phase == .paused }

    /// Why a task cannot start now, in words for the phone. Nothing may open
    /// on the Mac and wait there for a person who is not at it.
    private var phoneProblem: String? {
        if PhoneLink.shared.info.locked { return PhoneLink.shared.whyLocked }
        if !UserDefaults.standard.bool(forKey: "privacyAccepted") { return L("Start one task on the Mac first: it asks about sharing the screen once.") }
        let p = Provider.current
        if !p.local && !core.fake && Keychain.read(p.id) == nil { return L("Add your API key in Oxidive on the Mac first.") }
        return nil
    }

    /// Everything a phone asks for counts as said from afar (`handsFree`):
    /// sending, deleting, paying and permissions are always asked about, even
    /// where the Mac is set never to ask.
    func phoneTask(_ text: String) -> String? {
        guard !store.phase.working, rerun == nil, rerunGap == nil else { return L("Oxidive is busy with another task.") }
        if let p = phoneProblem { return p }
        // What is selected on the Mac is not what the phone's user means.
        store.selection = nil
        guard let text = wholeTask(text) else { return nil }
        submit(text, said: store.heardText == text, handsFree: true)
        return nil
    }

    func phoneSays(_ text: String) -> String? {
        guard store.phase.working else { return phoneTask(text) }
        submit(text, handsFree: true)
        return nil
    }

    func phoneCorrected(_ text: String) -> String? {
        if let p = phoneProblem { return p }
        liveSpoken = false
        liveCheck?.cancel()
        store.selection = nil
        guard store.phase.working else {
            phoneCorrects = true
            runCorrected(text)
            return nil
        }
        // As when the sentence is put right in the bar: the first try ends,
        // then the new one starts, never beside it.
        stop()
        phoneCorrects = true
        store.corrected(text)
        quietThisTask = true
        dropDone = true
        rerun = text
        return nil
    }

    func phoneStop() { stop() }
    func phoneUndo() { undo() }
    func phoneAnswer(_ go: Bool) { answerHold(go) }
    func phonePause(_ on: Bool) { core.send(["cmd": on ? "pause" : "resume"]) }
    func phoneNotice(_ text: String) { notify(text) }

    func phoneSavesRecipe() -> String? {
        let task = store.task
        // Its own name repeats a recipe that is there: nothing to write over.
        if Recipes.match(task) != nil { return nil }
        guard let run = AppDelegate.replayableRuns()[task], Recipes.save(name: Recipes.free(String(task.prefix(60))), run: run) else { return L("This run cannot be saved as a recipe.") }
        return nil
    }

    /// The core gives up on Gemini's words after about 10 s; a helper on this
    /// Mac may need longer for a long sentence.
    var phoneHearing: Double? { dropHeard ? 4 : phoneWords ? 20 : nil }

    func phoneListens(_ on: Bool) {
        guard on != phoneListening else { return }
        phoneListening = on
        applyMicrophone?()
    }

    /// What is said into the phone goes the way of the Mac's own voice lane;
    /// its words come back as a task or as words for the running one.
    func phoneVoice(_ v: VoiceInput) {
        switch v {
        case .begin:
            dropPhoneTurn()
            if store.voice == .listening { voice.cancel() }
            let engine = Prefs.voiceEngine
            var cmd: [String: Any] = ["cmd": "voice_start", "language": String(Prefs.voiceLanguage.prefix(2))]
            if engine == "mac" {
                guard MacListener.ready(Prefs.voiceLanguage) else { return PhoneLink.shared.unheard(L("Speech recognition is not ready on the Mac.")) }
            } else if engine == "local", let local = Prefs.localModel?.command(language: Prefs.voiceLanguage) {
                cmd["local"] = local
            } else if engine == "whisper", !Prefs.sttCmd.isEmpty {
                cmd["local"] = Prefs.sttCmd
                cmd["hint"] = AppDelegate.voiceHint()
            } else if let key = Keychain.read() {
                cmd["key"] = key
                cmd["language"] = Prefs.voiceLanguage
            } else {
                return PhoneLink.shared.unheard(L("Add your API key in Oxidive on the Mac first."))
            }
            (phoneTurn, phoneWords) = (true, false)
            phoneSound = PhoneSound()
            store.heardWhy = nil
            (handsFreeTurn, phoneSaid) = (true, true)
            (liveTurn, earlyListen, dropHeard) = (false, false, false)
            helperTurn = cmd["local"] != nil
            speaker.hush()
            macVoice.hush()
            geminiVoice.hush()
            if store.phase.working && store.phase != .paused && store.phase != .holding {
                core.send(["cmd": "pause"])
                pausedForTalk = true
            }
            store.heardDone = false
            store.voiceStarted()
            if engine == "mac" {
                listener.start(locale: Prefs.voiceLanguage) { [weak self] t in
                    guard let self, self.store.voice != .off else { return }
                    self.store.heard = t
                    self.store.heardSoFar(t)
                }
            } else {
                core.send(cmd)
            }
        case .sound(let pcm):
            guard phoneTurn else { return }
            phoneSound.add(pcm)
            if Prefs.voiceEngine == "mac" {
                if let b = PhoneLink.buffer(pcm) { listener.append(b) }
            } else {
                core.send(["cmd": "voice_audio", "data": pcm.base64EncodedString()])
            }
        case .end:
            // Taken over at the Mac, or never begun: the phone must not wait.
            guard phoneTurn else { return PhoneLink.shared.nothingSaid() }
            (phoneTurn, phoneWords) = (false, true)
            store.voiceEnded()
            guard Prefs.voiceEngine == "mac" else { return core.send(["cmd": "voice_end"]) }
            listener.end { [weak self] t in
                self?.store.heard = t
                self?.store.heardAll(t)
                self?.store.heardDone = true
            }
        case .drop:
            guard phoneTurn else { return }
            phoneTurn = false
            talkCancelled()
        }
    }

    /// Someone speaks at the Mac: the phone's turn is over, unused.
    private func dropPhoneTurn() {
        guard phoneTurn else { return }
        phoneTurn = false
        talkCancelled()
        PhoneLink.shared.unheard(nil)
    }
}
