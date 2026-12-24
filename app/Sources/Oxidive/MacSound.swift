import AppKit
import AVFoundation
import Combine
import ScreenCaptureKit
import Speech

/// The last two minutes of the Mac's own sound: a video, a call, a page that
/// speaks. Off unless the user turns it on. Kept in memory only, written down
/// on this Mac only when a task asks (`hear_mac`), and never taken for the
/// user's words. Oxidive's own voice and the excluded apps are left out.
///
/// ScreenCaptureKit, not a Core Audio tap: it uses the Screen Recording
/// permission that Oxidive already has.
final class MacSound: NSObject, ObservableObject, SCStreamOutput, SCStreamDelegate {
    static let shared = MacSound()
    static let key = "macSound"
    /// Turned on, and allowed to run: private mode shares one app only.
    static var on: Bool { UserDefaults.standard.bool(forKey: key) && Prefs.privateApp.isEmpty }

    /// What was said in the running task's sound since it first asked.
    var onSaid: ((String) -> Void)?
    /// The user is speaking to Oxidive (main thread).
    var talking: () -> Bool = { false }
    /// Why it does not listen although it is on, in words for Settings.
    @Published private(set) var problem: String?
    @Published private(set) var listening = false

    private let queue = DispatchQueue(label: "oxidive.sound", qos: .utility)
    private let writer = SoundWriter()

    // On `queue`.
    private var ring = SoundRing()
    private var parts = SoundParts()
    private var sense: SpeechSense?
    private var resampler = Resampler()
    /// The language to write down what is said from now on; nil: nobody asked.
    private var following: String?
    /// An excluded app may be in the sound until the recording leaves it out.
    private var deaf = true

    // On the main thread.
    private var stream: SCStream?
    private var wanted = false
    private var excluded: [String] = []
    /// The processes that the recording leaves out.
    private var leftOut: Set<pid_t> = []
    private var running: NSKeyValueObservation?
    private var asleep = false
    private var turn: Task<Void, Never>?
    private var tries = 0
    private var again: DispatchWorkItem?
    private var watching = false

    /// Follow the setting from now on.
    func watch() {
        guard !watching else { return sync() }
        watching = true
        NotificationCenter.default.addObserver(forName: UserDefaults.didChangeNotification, object: nil, queue: .main) { [weak self] _ in self?.sync() }
        let ws = NSWorkspace.shared.notificationCenter
        ws.addObserver(forName: NSWorkspace.willSleepNotification, object: nil, queue: .main) { [weak self] _ in self?.asleep = true; self?.sync() }
        ws.addObserver(forName: NSWorkspace.didWakeNotification, object: nil, queue: .main) { [weak self] _ in
            DispatchQueue.main.asyncAfter(deadline: .now() + 2) { self?.asleep = false; self?.sync() }
        }
        // The list, not only the notification: macOS posts none for apps that
        // stay out of the Dock, and a name can come after the app itself.
        ws.addObserver(forName: NSWorkspace.didLaunchApplicationNotification, object: nil, queue: .main) { [weak self] _ in self?.check() }
        running = NSWorkspace.shared.observe(\.runningApplications) { [weak self] _, _ in DispatchQueue.main.async { self?.check() } }
        sync()
    }

    /// An excluded app that has just opened may be in the sound: hear nothing
    /// until the recording leaves it out.
    private func check() {
        guard wanted, !Self.stillIn(Self.excludedNow(), leftOut).isEmpty else { return }
        renew()
    }

    private static func excludedNow() -> [(name: String, pid: pid_t)] {
        NSWorkspace.shared.runningApplications.compactMap { a in
            guard let n = a.localizedName, PhoneScreen.excluded(n), !a.isTerminated, a.processIdentifier > 0, a.processIdentifier != getpid() else { return nil }
            return (n, a.processIdentifier)
        }
    }

    /// Opened by macOS itself. The sound of an app that another program
    /// started (a script, a terminal) can count as that program's, and is then
    /// heard although the app is left out.
    static func standsAlone(_ pid: pid_t) -> Bool {
        var info = proc_bsdshortinfo()
        let size = Int32(MemoryLayout<proc_bsdshortinfo>.size)
        return proc_pidinfo(pid, PROC_PIDT_SHORTBSDINFO, 0, &info, size) == size && info.pbsi_ppid == 1
    }

    /// The excluded apps that the recording does not leave out yet.
    static func stillIn(_ running: [(name: String, pid: pid_t)], _ out: Set<pid_t>) -> [(name: String, pid: pid_t)] {
        running.filter { !out.contains($0.pid) }
    }

    private func sync() {
        let want = Self.on && !asleep, apps = Prefs.excludedApps
        guard want != wanted || (want && apps != excluded) else { return }
        let changed = apps != excluded
        excluded = apps
        if want != wanted { tries = 0 }
        wanted = want
        renew()
        // What a newly excluded app said before is not kept either.
        if changed { queue.sync { ring = SoundRing(); parts = SoundParts() } }
    }

    /// Nothing is kept until the recording is as it should be.
    private func renew() {
        queue.sync { deaf = true; if !wanted { ring = SoundRing(); parts = SoundParts(); following = nil } }
        let before = turn
        turn = Task { @MainActor [weak self] in
            await before?.value
            await self?.apply()
        }
    }

    @MainActor private func apply() async {
        guard wanted else {
            listening = false
            problem = nil
            if let s = stream { stream = nil; try? await s.stopCapture() }
            return
        }
        guard Fence.open("screen") else { return }
        guard CGPreflightScreenCaptureAccess() else {
            problem = L("Allow Screen Recording for Oxidive first (under General).")
            return retry()
        }
        do {
            // Also apps without a window: they can play sound too.
            let all = try await SCShareableContent.excludingDesktopWindows(false, onScreenWindowsOnly: false)
            guard let d = all.displays.first(where: { $0.displayID == CGMainDisplayID() }) ?? all.displays.first else { return retry() }
            let hidden = Set(Self.excludedNow().map(\.pid))
            let out = all.applications.filter { $0.processID == getpid() || hidden.contains($0.processID) || PhoneScreen.excluded($0.applicationName) }
            let filter = SCContentFilter(display: d, excludingApplications: out, exceptingWindows: [])
            if let s = stream {
                try await s.updateContentFilter(filter)
            } else {
                let c = SCStreamConfiguration()
                c.capturesAudio = true
                c.excludesCurrentProcessAudio = true
                c.sampleRate = 16000
                c.channelCount = 1
                // Only the sound is taken; a picture cannot be switched off.
                c.width = 2
                c.height = 2
                c.minimumFrameInterval = CMTime(value: 10, timescale: 1)
                let s = SCStream(filter: filter, configuration: c, delegate: self)
                try s.addStreamOutput(self, type: .audio, sampleHandlerQueue: queue)
                try await s.startCapture()
                stream = s
                Log.app("hearing the Mac's own sound")
            }
            guard wanted else { return }
            leftOut = Set(out.map(\.processID).filter(Self.standsAlone))
            // macOS lists an app a moment after it opens. Until then it cannot
            // be left out, so nothing is heard at all.
            if let app = Self.stillIn(Self.excludedNow(), leftOut).first {
                problem = String(format: L("Not listening while %@ is open: it is excluded, and macOS cannot leave its sound out right now."), app.name)
                return retry(most: 5)
            }
            queue.async { self.deaf = false; self.resampler = Resampler() }
            tries = 0
            problem = nil
            listening = true
        } catch {
            stream = nil
            failed(error)
        }
    }

    @MainActor private func failed(_ error: Error) {
        Log.app("the Mac's own sound: \(error.localizedDescription)")
        problem = L("This Mac's sound cannot be heard right now. Oxidive tries again.")
        retry()
    }

    @MainActor private func retry(most: Double = 60) {
        listening = false
        tries += 1
        // One at a time: every app that opens or quits meanwhile asks too.
        again?.cancel()
        let next = DispatchWorkItem { [weak self] in
            guard let self, self.wanted, !self.listening else { return }
            self.renew()
        }
        again = next
        DispatchQueue.main.asyncAfter(deadline: .now() + min(most, pow(2, Double(tries))), execute: next)
    }

    func stream(_ s: SCStream, didStopWithError error: Error) {
        DispatchQueue.main.async { [self] in
            guard stream === s else { return }
            stream = nil
            queue.async { self.deaf = true }
            // Stopped from macOS's own menu: that is an off switch.
            if (error as NSError).domain == SCStreamErrorDomain, (error as NSError).code == SCStreamError.Code.userStopped.rawValue {
                Log.app("the Mac's own sound: stopped by the user")
                listening = false
                Prefs.save(false, Self.key)
                return sync()
            }
            MainActor.assumeIsolated { failed(error) }
        }
    }

    // MARK: the sound

    func stream(_ s: SCStream, didOutputSampleBuffer b: CMSampleBuffer, of type: SCStreamOutputType) {
        guard type == .audio, !deaf, let f = b.formatDescription?.audioStreamBasicDescription, f.mFormatFlags & kAudioFormatFlagIsFloat != 0 else { return }
        try? b.withAudioBufferList { list, _ in
            guard let first = list.first, let data = first.mData, first.mNumberChannels == 1 || f.mChannelsPerFrame == 1 else { return }
            let n = Int(first.mDataByteSize) / MemoryLayout<Float>.size
            let src = UnsafeBufferPointer(start: data.assumingMemoryBound(to: Float.self), count: n)
            hear(resampler.pcm16(src, rate: f.mSampleRate), at: ProcessInfo.processInfo.systemUptime)
        }
    }

    /// On `queue`. `at`: when the last of these samples was played.
    private func hear(_ pcm: [Int16], at t: TimeInterval) {
        guard !pcm.isEmpty else { return }
        ring.add(pcm, at: t)
        guard let language = following else { return }
        if let b = SoundWriter.buffer(pcm) { sense?.listen(b) }
        if let part = parts.add(pcm, speech: sense?.speech) { tell(part, language) }
    }

    private func tell(_ part: [Int16], _ language: String) {
        writer.write(part, language, talking) { [weak self] text, _ in
            guard let self, !text.isEmpty else { return }
            self.queue.async {
                // The task that asked may be over by now.
                guard self.following != nil else { return }
                DispatchQueue.main.async { self.onSaid?(text) }
            }
        }
    }

    /// What was said in the last `seconds`, or why there are no words. From
    /// here on, until `forget`, what is said comes to `onSaid`.
    func hear(seconds: Int, language: String, _ done: @escaping (_ text: String, _ why: String?) -> Void) {
        guard Self.on else { return done("", "it is turned off in Settings > Voice") }
        guard listening else { return done("", problem ?? "Oxidive has only just begun to listen: try again in a few seconds") }
        let code = language.isEmpty ? Prefs.voiceLanguage : language
        guard SoundWriter.way(code) != nil else {
            return done("", "this Mac has no speech model for the language \(code.prefix(2)). The user can download one in Settings > Voice > Speech to text")
        }
        queue.async { [self] in
            let sound = ring.last(Double(seconds), now: ProcessInfo.processInfo.systemUptime)
            parts = SoundParts()
            if sense == nil { sense = SpeechSense() }
            following = code
            writer.write(sound, code, talking) { text, why in DispatchQueue.main.async { done(text, why) } }
        }
    }

    /// The task is over.
    func forget() { queue.async { self.following = nil; self.parts = SoundParts(); self.sense = nil } }

    /// The user begins to speak: macOS recognizes one speech at a time, and
    /// theirs comes first.
    func giveWay() { writer.giveWay() }
}

/// The last `keep` seconds of sound, 16 kHz. A time without any sound (macOS
/// may send none) counts as silence.
struct SoundRing {
    static let rate = 16000.0
    var keep = 120.0
    private var samples: [Int16] = []
    /// When the last sample was played.
    private var end: TimeInterval = 0

    mutating func add(_ pcm: [Int16], at t: TimeInterval) {
        let most = Int(keep * Self.rate)
        let gap = t - end - Double(pcm.count) / Self.rate
        if !samples.isEmpty, gap > 0.25 { samples.append(contentsOf: [Int16](repeating: 0, count: min(most, Int(gap * Self.rate)))) }
        samples.append(contentsOf: pcm)
        end = t
        // Now and then, not at every piece: it moves all of them.
        if samples.count > most + Int(10 * Self.rate) { samples.removeFirst(samples.count - most) }
    }

    func last(_ seconds: Double, now: TimeInterval) -> [Int16] {
        let n = Int((min(seconds, keep) - max(0, now - end)) * Self.rate)
        return n > 0 ? Array(samples.suffix(n)) : []
    }
}

/// Cuts running sound into what is said between two pauses.
struct SoundParts {
    /// Quieter than this is a pause (peak of 32768).
    static let quiet: Int16 = 260
    static let pause = 0.6, longest = 15.0
    private var part: [Int16] = []
    private var still = 0.0, loud = 0.0, speech = 0.0

    /// `speech`: how sure the classifier is that somebody speaks now, or nil
    /// where there is none. Returns a part that is over; music is dropped.
    mutating func add(_ pcm: [Int16], speech s: Double?) -> [Int16]? {
        let secs = Double(pcm.count) / SoundRing.rate
        let peak = pcm.reduce(Int16(0)) { max($0, $1 == .min ? .max : abs($1)) }
        speech = max(speech, s ?? 1)
        if peak > Self.quiet { still = 0; loud += secs } else { still += secs }
        part.append(contentsOf: pcm)
        if loud == 0 {
            // Not begun: keep only a moment before it.
            if part.count > 4800 { part.removeFirst(part.count - 4800) }
            speech = 0
            return nil
        }
        guard still >= Self.pause || Double(part.count) / SoundRing.rate >= Self.longest else { return nil }
        let out = loud >= 0.2 && speech >= 0.5 ? part : nil
        self = SoundParts()
        return out
    }

    /// Long sound in pieces a speech model can take, cut where it is
    /// quietest; pieces without any sound are left out.
    static func pieces(_ all: [Int16], longest: Double = 20) -> [[Int16]] {
        let most = Int(longest * SoundRing.rate), step = 1600
        var out: [[Int16]] = [], at = 0
        while at < all.count {
            var end = min(all.count, at + most)
            if end < all.count {
                var best = Int.max
                for i in stride(from: at + most / 2, to: end - step, by: step) {
                    let loud = all[i..<(i + step)].reduce(0) { $0 + abs(Int($1)) }
                    if loud < best { best = loud; end = i + step / 2 }
                }
            }
            let piece = Array(all[at..<end])
            if piece.contains(where: { $0 > quiet || $0 < -quiet }) { out.append(piece) }
            at = end
        }
        return out
    }
}

/// What macOS's recognizer says of one sound. After a pause it starts anew, and
/// what came before is in an earlier result that is not marked as final.
struct SaidParts {
    private var parts: [String] = []
    var text: String { parts.joined(separator: " ") }

    mutating func add(_ s: String) {
        guard !s.isEmpty else { return }
        // The same part again, now with more words.
        if let last = parts.last, s.hasPrefix(last) { parts[parts.count - 1] = s } else { parts.append(s) }
    }
}

/// Writes sound down on this Mac, one after the other: with a downloaded
/// model for the language, else with macOS's own recognizer when that needs
/// no server.
final class SoundWriter {
    enum Way { case model(String), mac(String) }

    static func way(_ language: String) -> Way? {
        let code = String(language.prefix(2)).lowercased()
        let able = LocalModel.all.filter { ($0.languages.contains(code) || $0.languages.contains("*")) && $0.command(language: code) != nil }
        let best = LocalModel.recommended(for: code), chosen = Prefs.localModel?.id
        if let m = able.first(where: { $0.id == best }) ?? able.first(where: { $0.id == chosen }) ?? able.first, let c = m.command(language: code) { return .model(c) }
        let mine = Prefs.voiceLanguage
        let locale = mine.lowercased().hasPrefix(code) ? mine : ["en": "en-US", "vi": "vi-VN"][code] ?? code
        return MacListener.ready(locale) ? .mac(locale) : nil
    }

    static func buffer(_ pcm: [Int16]) -> AVAudioPCMBuffer? {
        guard let f = AVAudioFormat(commonFormat: .pcmFormatFloat32, sampleRate: 16000, channels: 1, interleaved: false),
              let b = AVAudioPCMBuffer(pcmFormat: f, frameCapacity: AVAudioFrameCount(max(1, pcm.count))), let to = b.floatChannelData?[0] else { return nil }
        for (i, s) in pcm.enumerated() { to[i] = Float(s) / 32768 }
        b.frameLength = AVAudioFrameCount(pcm.count)
        return b
    }

    private let queue = DispatchQueue(label: "oxidive.sound.words", qos: .userInitiated)
    private var helper: SpeechHelper?
    private var used = 0
    private let turns = SoundTurns()

    func write(_ sound: [Int16], _ language: String, _ talking: @escaping () -> Bool, _ done: @escaping (String, String?) -> Void) {
        queue.async { [self] in
            let pieces = SoundParts.pieces(sound)
            guard !pieces.isEmpty else { return done("", nil) }
            guard let way = Self.way(language) else { return done("", "no speech model on this Mac for this language") }
            var words: [String] = [], lost = 0
            for p in pieces {
                let text: String? = switch way {
                case .model(let cmd): model(p, cmd)
                case .mac(let locale): mac(p, locale, talking)
                }
                if let text { words.append(text) } else { lost += 1 }
            }
            let text = words.filter { !$0.isEmpty }.joined(separator: " ")
            done(text, lost == pieces.count ? "the speech model on this Mac failed" : nil)
            // The model takes memory: gone a minute after its last use.
            used += 1
            let n = used
            queue.asyncAfter(deadline: .now() + 60) { [weak self] in if self?.used == n { self?.helper = nil } }
        }
    }

    private func model(_ pcm: [Int16], _ cmd: String) -> String? {
        for _ in 0..<2 {
            if helper?.cmd != cmd { helper = SpeechHelper(cmd) }
            if let t = helper?.words(pcm) { return t }
            helper = nil
        }
        return nil
    }

    func giveWay() { turns.giveWay() }

    /// Nil when it failed, or the user went on speaking.
    private func mac(_ pcm: [Int16], _ locale: String, _ talking: @escaping () -> Bool) -> String? {
        turns.words({ DispatchQueue.main.sync(execute: talking) }) { done in
            guard let rec = SFSpeechRecognizer(locale: Locale(identifier: locale)), rec.isAvailable, let b = Self.buffer(pcm) else { return nil }
            rec.queue = OperationQueue()
            rec.queue.maxConcurrentOperationCount = 1
            let req = SFSpeechAudioBufferRecognitionRequest()
            req.requiresOnDeviceRecognition = true
            req.shouldReportPartialResults = false
            req.addsPunctuation = true
            var said = SaidParts()
            let t = rec.recognitionTask(with: req) { r, e in
                if let r {
                    said.add(r.bestTranscription.formattedString)
                    if r.isFinal { done(said.text) }
                } else if let e {
                    // 1110: no speech in it, or none after the last pause.
                    done((e as NSError).code == 1110 ? said.text : nil)
                }
            }
            req.append(b)
            req.endAudio()
            // The recognizer has to live as long as its task.
            return { withExtendedLifetime(rec) { t.cancel() } }
        }
    }
}

/// macOS recognizes one speech at a time, and the user's own comes first: the
/// Mac's sound breaks off when they begin, waits, and is then begun again.
final class SoundTurns {
    private let lock = NSLock()
    private var stop: (() -> Void)?
    private var gaveWay = false
    /// How long it waits for the user each time, in steps of so many seconds.
    var step = 0.25, steps = 40

    /// The user begins to speak.
    func giveWay() {
        lock.lock(); defer { lock.unlock() }
        guard let stop else { return }
        gaveWay = true
        stop()
    }

    /// `start` begins to recognize, tells the words once, and returns how to
    /// break it off; nil when it cannot begin. Not on the main thread.
    func words(_ talking: () -> Bool, _ start: (@escaping (String?) -> Void) -> (() -> Void)?) -> String? {
        for _ in 0..<2 {
            var left = steps
            while talking() {
                // Never into the middle of what the user says.
                if left == 0 { return nil }
                left -= 1
                Thread.sleep(forTimeInterval: step)
            }
            if let t = once(talking, start) { return t }
        }
        return nil
    }

    private func once(_ talking: () -> Bool, _ start: (@escaping (String?) -> Void) -> (() -> Void)?) -> String? {
        let over = DispatchSemaphore(value: 0), told = NSLock()
        var text: String?, first = true
        guard let end = start({ t in
            told.withLock { if first { (text, first) = (t, false) } }
            over.signal()
        }) else { return nil }
        lock.withLock { (stop, gaveWay) = (end, false) }
        // They may have begun in just this moment.
        if talking() { giveWay() }
        if over.wait(timeout: .now() + 20) == .timedOut { end() }
        let away = lock.withLock { stop = nil; return gaveWay }
        return away ? nil : told.withLock { text }
    }
}

/// Whether the user is speaking to Oxidive, at this Mac or into a phone. Main thread.
final class UserTalk {
    var atMac: () -> Bool = { false }
    /// The words of a phone's turn are still being made out.
    var phoneWords: () -> Bool = { false }
    /// A phone's turn begins.
    var onPhone: () -> Void = {}
    var phone = false { didSet { if phone, !oldValue { onPhone() } } }
    var now: Bool { atMac() || phone || phoneWords() }
}

/// The on-device speech model as a helper process (`stt/`): a file of sound
/// in, its words out. Used from one thread.
final class SpeechHelper {
    let cmd: String
    private let process = Process()
    private let to = Pipe(), from = Pipe()
    private var rest = Data()

    init?(_ cmd: String) {
        self.cmd = cmd
        process.executableURL = URL(fileURLWithPath: "/bin/sh")
        process.arguments = ["-c", "exec " + cmd]
        process.standardInput = to
        process.standardOutput = from
        process.standardError = FileHandle.nullDevice
        guard (try? process.run()) != nil else { return nil }
        guard line(within: 30)?["ready"] as? Bool == true else { process.terminate(); return nil }
    }

    deinit { if process.isRunning { process.terminate() } }

    func words(_ pcm: [Int16]) -> String? {
        let file = FileManager.default.temporaryDirectory.appendingPathComponent("oxidive-sound-\(UUID().uuidString).raw")
        defer { try? FileManager.default.removeItem(at: file) }
        let data = pcm.withUnsafeBufferPointer { Data(buffer: $0) }
        guard FileManager.default.createFile(atPath: file.path, contents: data, attributes: [.posixPermissions: 0o600]),
              var ask = try? JSONSerialization.data(withJSONObject: ["audio": file.path]) else { return nil }
        ask.append(10)
        guard process.isRunning, (try? to.fileHandleForWriting.write(contentsOf: ask)) != nil else { return nil }
        return line(within: 30)?["text"] as? String
    }

    /// The next line it says. One that says nothing for too long is ended,
    /// which ends the reading too.
    private func line(within seconds: Double) -> [String: Any]? {
        let late = DispatchWorkItem { [process] in process.terminate() }
        DispatchQueue.global().asyncAfter(deadline: .now() + seconds, execute: late)
        defer { late.cancel() }
        while true {
            if let i = rest.firstIndex(of: 10) {
                let one = rest[rest.startIndex..<i]
                rest = Data(rest[rest.index(after: i)...])
                return (try? JSONSerialization.jsonObject(with: Data(one))) as? [String: Any]
            }
            let more = from.fileHandleForReading.availableData
            if more.isEmpty { return nil }
            rest.append(more)
        }
    }
}
