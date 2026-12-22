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
    @Published var elapsedMs = 0
    @Published var hold: String?
    /// "confirm" (Go or Cancel) or "needs_you" (Continue or Stop).
    @Published var holdKind = "confirm"
    @Published var aim: Aim?
    @Published var sharing = false
    @Published var receipt: Receipt?
    @Published var said = ""
    @Published var accessibility = false
    @Published var screenRecording = false
    @Published var coreReady = false
    @Published var recorder: [Step] = []
    /// The plan of a multi-step task, from the stronger model.
    @Published var plan: [String] = []
    @Published var heard = ""
    /// The Settings voice test: what was heard, or where it is.
    @Published var voiceTest = ""
    @Published var ink: [Ink] = []
    @Published var heardDone = false
    @Published var showReceipt = false
    /// This task was only a move on the page (scroll, slide, jump, find):
    /// the page shows the result, so no receipt card and no spoken reply.
    private(set) var navigated = false
    /// The bar shrunk to a small pill in a corner while a task runs.
    @Published var compact = false
    /// A short note over the idle bar (why voice did not start, what to do).
    @Published var notice: String?
    /// Text selected in the front app when the bar opened, sent with the task.
    @Published var selection: String?
    @Published var selectionApp = ""
    /// Position while stepping through earlier tasks with the arrow keys.
    var historyIndex = -1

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
            status = e["text"] as? String ?? ""
            step = e["step"] as? Int ?? step
            elapsedMs = e["elapsed_ms"] as? Int ?? elapsedMs
            if phase != .holding { hold = nil }
            if phase == .paused || phase == .done { aim = nil }
        case "aim":
            let r = CGRect(x: num(e["x"]), y: num(e["y"]), width: num(e["w"]), height: num(e["h"]))
            aim = Aim(kind: e["kind"] as? String ?? "click", caption: e["caption"] as? String ?? "", rect: r)
            // Drawings explain one step; once Oxidive acts on the next one
            // they are stale and would sit over the new target.
            if mode != .guide && (aim?.kind ?? "") != "guide" { ink.removeAll() }
        case "hold":
            holdKind = e["kind"] as? String ?? "confirm"
            hold = e["text"] as? String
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
                summary: e["summary"] as? String ?? "",
                looks: e["looks"] as? Int ?? 0,
                actions: e["actions"] as? Int ?? 0,
                secs: num(e["secs"]),
                undoSteps: (e["undo"] as? [Any])?.count ?? 0,
                undoPartial: e["undo_partial"] as? Bool ?? false
            )
            showReceipt = !navigated
            phase = .done
            hold = nil
            aim = nil
            sharing = false
        case "navigated":
            navigated = true
        case "ink":
            if e["clear"] as? Bool == true { ink.removeAll() }
            let r = CGRect(x: num(e["x"]), y: num(e["y"]), width: num(e["w"]), height: num(e["h"]))
            ink.append(Ink(shape: e["shape"] as? String ?? "circle", note: e["note"] as? String ?? "", rect: r))
        case "heard":
            heard = e["text"] as? String ?? ""
            heardDone = e["done"] as? Bool ?? false
        case "error":
            status = e["text"] as? String ?? "Something went wrong"
            // The core was restarted: no task is running any more.
            if !phase.working || e["fatal"] as? Bool == true { phase = .idle }
        default:
            break
        }
    }

    func beginTask(_ text: String) {
        task = text
        said = ""
        receipt = nil
        showReceipt = false
        navigated = false
        ink = []
        recorder = []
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
        case "local_words": detail = args["words"] as? String ?? ""
        default: detail = args["why"] as? String ?? ""
        }
        let ok = (result["ok"] as? Bool) ?? true
        return Step(
            action: action,
            detail: detail,
            how: target["how"] as? String ?? "",
            ok: ok,
            result: (result["error"] as? String) ?? (ok ? "" : "failed"),
            thinkMs: Int(num(e["think_ms"])),
            findMs: num(e["find_ms"]),
            settleMs: Int(num(e["settle_ms"]))
        )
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
        default:
            let a = action.hasPrefix("mcp__") ? (action.split(separator: "_").last.map(String.init) ?? action) : action.replacingOccurrences(of: "_", with: " ")
            verb = a.prefix(1).uppercased() + a.dropFirst()
        }
        return what.isEmpty || action == "done" ? verb : "\(verb) \(what)"
    }
}

