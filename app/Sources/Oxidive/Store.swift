import Foundation
import SwiftUI

/// Everything the windows show, fed by events from the core.
final class Store: ObservableObject {
    enum Phase: String {
        case idle, listening, thinking, acting, settling, holding, paused, done
        var working: Bool { [.thinking, .acting, .settling, .holding, .paused].contains(self) }
    }

    enum Mode: String, CaseIterable, Identifiable {
        case act, guide, dry_run
        var id: String { rawValue }
        var title: String {
            switch self {
            case .act: return L("Act")
            case .guide: return L("Guide")
            case .dry_run: return L("Dry run")
            }
        }
        var icon: String {
            switch self {
            case .act: return "cursorarrow.click.2"
            case .guide: return "hand.point.up.left"
            case .dry_run: return "eye"
            }
        }
    }

    struct Aim: Equatable {
        var kind: String
        var caption: String
        var rect: CGRect
    }

    /// A drawing on the overlay: circle, arrow or highlight around a rect.
    struct Ink: Identifiable, Equatable {
        let id = UUID()
        var shape: String
        var note: String
        var rect: CGRect
    }

    struct Receipt {
        var outcome: String
        var summary: String
        var looks: Int
        var actions: Int
        var secs: Double
        var undoSteps: Int = 0
        var undoPartial: Bool = false
        /// The models that planned it, in order ("Claude Sonnet 5.6").
        var planners: [String] = []
    }

    /// One row of the flight recorder.
    struct Step: Identifiable {
        let id = UUID()
        var action: String
        var detail: String
        var how: String
        var ok: Bool
        var result: String
        var thinkMs: Int
        var findMs: Double
        var settleMs: Int
    }

    @Published var phase: Phase = .idle {
        didSet { keepAwake(phase.working) }
    }
    /// While a task runs, the Mac neither sleeps nor dims for being idle: a
    /// long task would otherwise stop half done. (Closing the lid still
    /// sleeps a Mac with no external display; macOS allows nothing else.)
    private var awake: NSObjectProtocol?
    private func keepAwake(_ on: Bool) {
        if on, awake == nil {
            awake = ProcessInfo.processInfo.beginActivity(options: [.idleSystemSleepDisabled, .idleDisplaySleepDisabled, .userInitiated], reason: "Oxidive is doing a task")
        } else if !on, let a = awake {
            ProcessInfo.processInfo.endActivity(a)
            awake = nil
        }
    }
    @Published var status = "Ask Oxidive"
    @Published var draft = ""
    @Published var task = ""
    @Published var mode: Mode = .act
    @Published var step = 0
    /// Nothing asks for the user: only the bar's mark is on screen.
    @Published var resting = false
    /// The bar hangs from a camera housing of this size: what belongs to it
    /// opens under it. Nil in its usual place.
    @Published var notch: CGSize?
    /// Room between the camera and the nearest menu or status icon.
    @Published var beside: CGFloat = .infinity
    /// The pointer rests on the narrow pill: it shows Stop, over the icons.
    @Published var widened = false

    /// The mark or the pill would cover a menu or an icon: it is only as wide
    /// as the camera, with a line under it.
    var narrow: Bool {
        guard notch != nil else { return false }
        if compact && phase.working { return hold == nil && !widened && NotchPlace.tight(beside, NotchPlace.pillSide) }
        return resting && NotchPlace.tight(beside, NotchPlace.restSide)
    }
    /// The user opened the bar to ask: its field shows under a result or a question too.
    @Published var asking = false
    /// The user opened the bar during this task: all its controls show.
    @Published var opened = false
    @Published var elapsedMs = 0
    @Published var hold: String?
    /// "confirm" (Go or Cancel) or "needs_you" (Continue or Stop).
    @Published var holdKind = "confirm"
    /// What the held click spends, when it is a payment.
    @Published var holdPay: Pay?
    /// What it is about: the names of what will be deleted, say.
    @Published var holdAbout = ""
    @Published var aim: Aim?
    @Published var sharing = false
    @Published var receipt: Receipt?
    @Published var said = ""
    @Published var accessibility = false
    @Published var screenRecording = false
    @Published var coreReady = false
    @Published var recorder: [Step] = []
    /// The models that planned this task, in order; more than one when a
    /// stronger model took over.
    @Published private(set) var planners: [Planner] = []
    struct Planner: Equatable {
        /// The exact id ("claude-sonnet-5-6"), and the same as people write it.
        var model: String
        var name: String
        /// "Claude Code" or "Codex"; empty for an API.
        var via: String
        /// "Claude Code · claude-sonnet-5-6"
        var full: String { via.isEmpty ? model : "\(via) · \(model)" }
    }
    /// The plan of a multi-step task, from the stronger model.
    @Published var plan: [String] = []
    /// What the microphone is doing for the user right now, whatever the
    /// engine and whatever the task is doing (`phase`).
    enum VoiceState: String {
        case off
        /// The microphone is open for a turn: talk key held, or hands-free.
        case listening
        /// The turn is over and its words are not all in yet.
        case recognising
        /// The words are in (`heardText`); stays until the next turn or task.
        case heard
        /// Nothing clear was said; back to `off` by itself after 4 s.
        case notHeard
    }
    @Published private(set) var voice: VoiceState = .off
    /// The words of the last turn, as far as they are known; kept until the
    /// next turn or task. Never a guess: empty when nothing was understood.
    @Published private(set) var heardText = ""
    /// The words the core last called a whole local command.
    private var wholeText = ""
    var heardWhole: Bool { !wholeText.isEmpty && wholeText == heardText }
    @Published private(set) var heardFinal = false
    /// The turn was opened by a sound, not by a key or the button.
    var handsFreeTurn = false
    /// That sound had no words in it.
    private(set) var ignored = false
    /// The local command the words became ("Cuộn xuống"), if they did.
    @Published private(set) var heardCommand: String?
    /// The words were said to a task that was running already, so they are
    /// not the task itself.
    @Published private(set) var heardAdds = false
    /// The microphone button started the turn: the bar shows how to send it
    /// and how to drop it.
    @Published var buttonTalk = false
    /// The heard sentence is being corrected in the bar.
    @Published var correcting = false
    /// Actions of the first try that the corrected task found done already.
    @Published var leftBehind = 0
    /// The heard sentence can still be corrected: words added to a task mean
    /// nothing once that task is over.
    var canCorrect: Bool {
        !heardText.isEmpty && voice != .listening && (!heardAdds || phase.working)
    }
    /// The running task was said, so its title is what was heard.
    private var taskSpoken = false
    private var turnCount = 0

    func voiceStarted() {
        ignored = false
        heardWhy = nil
        turnCount += 1
        heardText = ""
        heardFinal = false
        heardCommand = nil
        heardAdds = phase.working
        voice = .listening
    }

    /// The talk key came up, or the hands-free turn ended.
    func voiceEnded() {
        if voice == .listening { voice = .recognising }
    }

    /// The microphone did not open, or the turn is of no interest any more.
    func voiceOff() {
        if voice != .off { voice = .off }
    }

    /// The turn was dropped: nothing it heard counts.
    func voiceDropped() {
        turnCount += 1
        heardText = ""
        heardFinal = false
        heardCommand = nil
        voice = .off
    }

    /// The words so far, all of them.
    func heardSoFar(_ text: String) {
        guard !heardFinal, voice == .listening || voice == .recognising, !text.isEmpty, text != heardText else { return }
        heardText = text
        if taskSpoken && !heardAdds { task = text }
    }

    /// The user put the heard sentence right.
    func corrected(_ text: String) {
        turnCount += 1
        heardText = text
        heardFinal = true
        heardCommand = nil
        voice = .heard
    }

    /// All the words of the turn; empty when nothing clear was heard.
    func heardAll(_ text: String, command: String? = nil) {
        guard voice != .off else { return }
        let t = text.trimmingCharacters(in: .whitespacesAndNewlines)
        heardText = t
        heardFinal = true
        heardCommand = command
        if taskSpoken && !heardAdds { task = t.isEmpty ? L("(not heard clearly)") : t }
        // Hands-free, a sound that was no request is of no interest: nobody
        // pressed anything, so nothing is said about it.
        ignored = t.isEmpty && !heardAdds && handsFreeTurn
        voice = ignored ? .off : t.isEmpty ? .notHeard : .heard
        guard t.isEmpty else { return }
        let turn = turnCount
        DispatchQueue.main.asyncAfter(deadline: .now() + 4) { [weak self] in
            guard let self, self.turnCount == turn, self.voice == .notHeard else { return }
            self.voice = .off
        }
    }

    #if DEBUG
    /// Any state without a microphone, for previews and pictures.
    func showVoice(_ v: VoiceState, text: String = "", final: Bool = false, command: String? = nil) {
        voice = v
        heardText = text
        heardFinal = final
        heardCommand = command
    }
    #endif

    @Published var heard = ""
    /// The Settings voice test: what was heard, or where it is.
    @Published var voiceTest = ""
    @Published var ink: [Ink] = []
    @Published var heardDone = false
    /// Why the last turn has no words, when the speech service was to blame.
    var heardWhy: String?
    @Published var showReceipt = false
    /// "Hoàn tất" was heard, perhaps for "hoàn tác": the bar asks which.
    @Published var undoAsk: String?
    /// This task was only a move on the page (scroll, slide, jump, find):
    /// the page shows the result, so no receipt card and no spoken reply.
    private(set) var navigated = false
    /// The running task plays in Game mode.
    @Published var gameActive = false
    /// The bar shrunk to a small pill in a corner while a task runs.
    @Published var compact = false
    /// A short note over the idle bar (why voice did not start, what to do).
    @Published var notice: String?
    /// Text selected in the front app when the bar opened, sent with the task.
    @Published var selection: String?
    @Published var selectionApp = ""
    /// Position while stepping through earlier tasks with the arrow keys.
    var historyIndex = -1

    /// macOS's own names for controls are not words for people: "Click
    /// AXScrollArea" is "Click scroll area".
    static func plain(_ s: String) -> String {
        guard s.contains("AX") else { return s }
        var out = s
        while let r = out.range(of: "\\bAX(?:[A-Z][a-z]+)+\\b", options: .regularExpression) {
            let words = out[r].dropFirst(2).replacingOccurrences(of: "([a-z])([A-Z])", with: "$1 $2", options: .regularExpression)
            out.replaceSubrange(r, with: words.lowercased())
        }
        return out
    }

    /// Apply one event line from the core.
    func apply(_ e: [String: Any]) {
        switch e["ev"] as? String {
        case "ready":
            coreReady = true
        case "status":
            accessibility = e["accessibility"] as? Bool ?? false
            screenRecording = e["screen_recording"] as? Bool ?? false
        case "state":
            phase = Phase(rawValue: e["state"] as? String ?? "") ?? .idle
            status = Store.plain(e["text"] as? String ?? "")
            step = e["step"] as? Int ?? step
            elapsedMs = e["elapsed_ms"] as? Int ?? elapsedMs
            if phase != .holding { hold = nil }
            if phase == .paused || phase == .done { aim = nil }
            if !phase.working { gameActive = false }
        case "game_mode":
            gameActive = e["active"] as? Bool ?? false
            // Changed by a command: the same setting as the menu's.
            if e["changed"] as? Bool == true, let c = (e["choice"] as? String).flatMap(GameChoice.init) {
                Prefs.save(c.rawValue, "gameChoice")
            }
        case "aim":
            let r = CGRect(x: num(e["x"]), y: num(e["y"]), width: num(e["w"]), height: num(e["h"]))
            aim = Aim(kind: e["kind"] as? String ?? "click", caption: Store.plain(e["caption"] as? String ?? ""), rect: r)
            // Drawings explain one step; once Oxidive acts on the next one
            // they are stale and would sit over the new target.
            if mode != .guide && (aim?.kind ?? "") != "guide" { ink.removeAll() }
        case "hold":
            holdKind = e["kind"] as? String ?? "confirm"
            holdPay = Pay(e["pay"])
            holdAbout = HoldAbout.words(e)
            hold = e["text"] as? String
        case "planner":
            let p = Planner(model: e["model"] as? String ?? "", name: e["name"] as? String ?? "", via: e["via"] as? String ?? "")
            if !p.model.isEmpty && planners.last != p { planners.append(p) }
        case "plan":
            plan = (e["steps"] as? [String]) ?? []
        case "said":
            said += e["text"] as? String ?? ""
            // The transcript is always shown, whether or not the voice plays.
            if phase.working { status = String(said.suffix(90)) }
        case "refused":
            status = e["text"] as? String ?? ""
        case "sharing":
            sharing = e["on"] as? Bool ?? false
        case "step":
            if let entry = e["entry"] as? [String: Any] { recorder.append(step(entry)) }
        case "done":
            receipt = Receipt(
                outcome: e["outcome"] as? String ?? "done",
                summary: L(e["summary"] as? String ?? ""),
                looks: e["looks"] as? Int ?? 0,
                actions: e["actions"] as? Int ?? 0,
                secs: num(e["secs"]),
                undoSteps: (e["undo"] as? [Any])?.count ?? 0,
                undoPartial: e["undo_partial"] as? Bool ?? false,
                planners: planners.map { $0.name.isEmpty ? $0.model : $0.name }
            )
            // Nothing heard, nothing done: the bar says so already.
            showReceipt = !navigated && !((voice == .notHeard || ignored) && receipt?.actions == 0)
            if voice == .recognising && taskSpoken { voice = .off }
            phase = .done
            hold = nil
            asking = false
            aim = nil
            sharing = false
        case "navigated":
            navigated = true
            if voice == .heard, heardCommand == nil { heardCommand = e["what"] as? String }
        case "ink":
            if e["clear"] as? Bool == true { ink.removeAll() }
            let r = CGRect(x: num(e["x"]), y: num(e["y"]), width: num(e["w"]), height: num(e["h"]))
            ink.append(Ink(shape: e["shape"] as? String ?? "circle", note: e["note"] as? String ?? "", rect: r))
        case "whole": wholeText = e["text"] as? String ?? ""
        case "heard":
            let words = e["text"] as? String ?? "", done = e["done"] as? Bool ?? false
            // A running task's own words are only shown: `heardDone` hands a
            // turn's words on, and they would come back to the task as
            // something the user added.
            if e["task"] as? Bool != true {
                heard = words
                heardWhy = e["why"] as? String
                heardDone = done
            }
            if done { heardAll(words, command: e["command"] as? String) } else { heardSoFar(words) }
        case "error":
            status = e["text"] as? String ?? "Something went wrong"
            if voice == .recognising { voice = .off }
            // The core was restarted: no task is running any more.
            if !phase.working || e["fatal"] as? Bool == true { phase = .idle }
        default:
            break
        }
    }

    /// Tells the phones that a task starts.
    var onBegin: ((_ text: String, _ live: Bool) -> Void)?

    /// `live`: the task is being said right now. `said`: it was said, and
    /// these are its words.
    func beginTask(_ text: String, live: Bool = false, said: Bool = false) {
        onBegin?(text, live)
        task = text
        taskSpoken = live
        if !live && !said {
            turnCount += 1
            heardText = ""
            heardFinal = false
            heardCommand = nil
            voice = .off
        }
        // From here the words, if there are any, are this task.
        heardAdds = false
        correcting = false
        leftBehind = 0
        self.said = ""
        receipt = nil
        showReceipt = false
        asking = false
        navigated = false
        ink = []
        recorder = []
        planners = []
        plan = []
        step = 0
        elapsedMs = 0
        phase = .thinking
        status = "Looking at the screen"
    }

    private func step(_ e: [String: Any]) -> Step {
        let args = e["args"] as? [String: Any] ?? [:]
        let target = e["target"] as? [String: Any] ?? [:]
        let result = e["result"] as? [String: Any] ?? [:]
        let action = e["action"] as? String ?? "?"
        let detail: String
        switch action {
        case "click": detail = (target["what"] as? String) ?? (args["label"] as? String ?? "")
        case "type_text": detail = "“\(args["text"] as? String ?? "")”"
        case "key": detail = args["combo"] as? String ?? ""
        case "scroll": detail = "\(args["amount"] ?? "")"
        case "open_app": detail = args["name"] as? String ?? ""
        case "open_url": detail = args["url"] as? String ?? ""
        case "done": detail = args["summary"] as? String ?? ""
        case "navigate": detail = args["what"] as? String ?? ""
        case "first_look": detail = args["player"] as? String ?? ""
        case "local_words": detail = args["words"] as? String ?? ""
        case "listen":
            detail = [args["seconds"].map { "\($0) s" }, args["level"].map { "level \(Int((num($0) * 100).rounded()))%" }, args["language"] as? String].compactMap { $0 }.filter { !$0.isEmpty }.joined(separator: " · ")
        case "heard":
            let words = args["text"] as? String ?? ""
            detail = words.isEmpty ? "" : "“\(words)”"
        case "user_adds": detail = "“\(args["text"] as? String ?? "")”"
        default: detail = args["why"] as? String ?? ""
        }
        let ok = (result["ok"] as? Bool) ?? true
        return Step(
            action: action,
            detail: detail,
            how: target["how"] as? String ?? Store.recognizer(result),
            ok: ok,
            result: (result["error"] as? String) ?? (ok ? "" : "failed"),
            thinkMs: Int(num(e["think_ms"])),
            findMs: num(e["find_ms"]),
            settleMs: Int(num(e["settle_ms"]))
        )
    }

    /// Whose transcript it is. The planner listens to the sound itself; the
    /// text is a second output beside that, so both can differ.
    private static func recognizer(_ result: [String: Any]) -> String {
        guard let by = result["by"] as? String else { return "" }
        let who = ["planner": "Gemini's transcript", "mac": "this Mac's recognizer", "second transcript": "second transcript of the same sound"][by] ?? by
        guard let ms = result["ms_after_key_up"] as? NSNumber else { return who }
        return "\(who), \(ms.intValue) ms after you stopped"
    }

    private func num(_ v: Any?) -> Double {
        (v as? NSNumber)?.doubleValue ?? 0
    }
}

extension Store.Step {
    /// One plain line for the corner pill: "Click Wi-Fi", "Type “hi”".
    var plain: String {
        var what = detail
        // "AXStaticText "Wi-Fi"" -> "Wi-Fi"
        if what.hasPrefix("AX"), let q = what.firstIndex(of: "\""), what.hasSuffix("\"") {
            what = String(what[what.index(after: q)..<what.index(before: what.endIndex)])
        }
        let verb: String
        switch action {
        case "click": verb = L("Click")
        case "type_text": verb = L("Type")
        case "key": verb = L("Press")
        case "scroll": verb = L("Scroll")
        case "open_app", "open_url": verb = L("Open")
        case "read_text": verb = L("Read")
        case "wait": verb = L("Wait")
        case "done": verb = L("Done")
        case "navigate": verb = L("Navigate")
        case "local_words": verb = L("Heard on this Mac")
        case "first_look": verb = L("Recognized the game")
        case "user_adds": verb = L("You added")
        default:
            let a = action.hasPrefix("mcp__") ? (action.split(separator: "_").last.map(String.init) ?? action) : action.replacingOccurrences(of: "_", with: " ")
            verb = a.prefix(1).uppercased() + a.dropFirst()
        }
        return what.isEmpty || action == "done" ? verb : "\(verb) \(what)"
    }
}

