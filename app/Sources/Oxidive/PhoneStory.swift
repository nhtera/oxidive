import CoreGraphics
import Foundation
import OxidiveLink

/// Turns what the core reports about a task into what the phones are told.
/// Main thread.
struct PhoneStory {
    /// The card that is open, under an id of its own: the core has none.
    private(set) var hold: Hold?
    /// The result of the last task, until another one begins.
    private(set) var receipt: Receipt?
    private var approved = false, denied = false
    private var said = "", heard = "", heardDone = false
    private var navigated = false

    /// `live`: it is being said right now, so its words are still to come.
    mutating func begin(_ task: String, live: Bool) -> [MacEvent] {
        let kept = live ? "" : heard
        self = PhoneStory()
        heard = kept
        var out: [MacEvent] = [.task(live ? "" : task)]
        if !kept.isEmpty { out.append(.heard(kept, done: true)); heardDone = true }
        return out
    }

    /// `display`: the captured display in points from the top left.
    mutating func take(_ e: [String: Any], display: CGSize) -> [MacEvent] {
        switch e["ev"] as? String {
        case "state":
            let s = RunState(rawValue: e["state"] as? String ?? "") ?? .idle
            var out: [MacEvent] = []
            // Answered at the Mac, or the task went another way.
            if s != .holding, let h = hold { hold = nil; out.append(.holdOver(id: h.id)) }
            // The core counts actions, not steps of the plan: 0 is "not known".
            out.append(.state(s == .done ? .idle : s, text: L(e["text"] as? String ?? ""), at: 0))
            return out
        case "plan": return [.plan(e["steps"] as? [String] ?? [])]
        case "hold":
            var out: [MacEvent] = hold.map { [.holdOver(id: $0.id)] } ?? []
            // The names come first where they are known: a phone shows little at once.
            let named = !(((e["about"] as? [String: Any])?["items"] as? [Any])?.isEmpty ?? true)
            let act = L(e["text"] as? String ?? ""), about = HoldAbout.words(e)
            let pay = Pay(e["pay"])?.line ?? ""
            let words = (named ? [about, act] : [act, pay, about]).filter { !$0.isEmpty }.joined(separator: "\n")
            let h = Hold(kind: e["kind"] as? String == "needs_you" ? .needsYou : .confirm, text: words, area: Self.area(e, display))
            hold = h
            out.append(.hold(h))
            return out
        case "said":
            let more = e["text"] as? String ?? ""
            // A new reply starts right after the last one's full stop.
            if let a = said.last, let b = more.first, ".!?…".contains(a), b.isUppercase { said += " " }
            said += more
            let t = Self.lastWords(said)
            return t.isEmpty ? [] : [.saying(t)]
        case "navigated": navigated = true; return []
        case "step":
            guard let entry = e["entry"] as? [String: Any], let text = PhoneRuns.words(entry) else { return [] }
            defer { (approved, denied) = (false, false) }
            let ok = (entry["result"] as? [String: Any])?["ok"] as? Bool ?? true
            return [.step(RunStep(text, ok ? (approved ? .approved : .done) : denied ? .denied : .failed))]
        case "done":
            var out: [MacEvent] = []
            if let h = hold { hold = nil; out.append(.holdOver(id: h.id)) }
            let o = Outcome(rawValue: e["outcome"] as? String ?? "") ?? .done
            receipt = nil
            let undo = (e["undo"] as? [Any])?.count ?? 0, acted = e["actions"] as? Int ?? 0
            // Nothing clear was said and nothing was done: the phone says so already.
            if !(heardDone && heard.isEmpty && acted == 0) {
                let r = Receipt(outcome: o, summary: L(e["summary"] as? String ?? ""), secs: (e["secs"] as? NSNumber)?.doubleValue ?? 0, undo: undo > 0, recipe: o == .done && acted > 0 && !navigated)
                receipt = r
                out.append(.done(r))
            }
            out.append(.state(.idle, text: "", at: 0))
            return out
        case "error": return [.notice(L(e["text"] as? String ?? ""))]
        default: return []
        }
    }

    /// The words of a turn, as far as they are known.
    mutating func heard(_ text: String, done: Bool) -> [MacEvent] {
        guard text != heard || done != heardDone else { return [] }
        (heard, heardDone) = (text, done)
        return text.isEmpty && !done ? [] : [.heard(text, done: done)]
    }

    /// Nil when that card is not open any more.
    mutating func answer(_ id: String, go: Bool) -> Hold? {
        guard let h = hold, h.id == id else { return nil }
        hold = nil
        (approved, denied) = (go && h.kind == .confirm, !go && h.kind == .confirm)
        return h
    }

    static func area(_ e: [String: Any], _ d: CGSize) -> Area? {
        func n(_ k: String) -> Double { (e[k] as? NSNumber)?.doubleValue ?? 0 }
        let r = CGRect(x: n("x"), y: n("y"), width: n("w"), height: n("h"))
        // -1 stands for "no one place".
        guard d.width > 0, d.height > 0, r.minX >= 0, r.width > 0, r.height > 0, r.maxX <= d.width + 1, r.maxY <= d.height + 1 else { return nil }
        return Area(x: r.minX / d.width, y: r.minY / d.height, w: r.width / d.width, h: r.height / d.height)
    }

    /// The last sentence or two of a long talk.
    static func lastWords(_ s: String) -> String {
        let t = s.trimmingCharacters(in: .whitespacesAndNewlines)
        guard t.count > 180 else { return t }
        let tail = t.suffix(180)
        guard let cut = tail.range(of: ". ") else { return "…" + tail }
        return String(tail[cut.upperBound...])
    }
}

/// Earlier tasks and recipes, read from the files Oxidive keeps on this Mac.
/// Any thread.
enum PhoneRuns {
    static let dir = FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent("Library/Application Support/Oxidive/runs")

    private static func lines(_ f: URL) -> [[String: Any]] {
        guard let text = try? String(contentsOf: f, encoding: .utf8) else { return [] }
        return text.split(separator: "\n").compactMap { try? JSONSerialization.jsonObject(with: Data($0.utf8)) as? [String: Any] }
    }

    /// Newest first.
    static func latest(_ n: Int = 60, in dir: URL = dir) -> [PastRun] {
        let files = ((try? FileManager.default.contentsOfDirectory(atPath: dir.path)) ?? []).filter { $0.hasSuffix(".jsonl") }.sorted(by: >)
        var out: [PastRun] = []
        // Not all of them are tasks that ran.
        for f in files.prefix(n * 3) where out.count < n {
            if var r = run(String(f.dropLast(6)), in: dir) { r.steps = nil; out.append(r) }
        }
        return out
    }

    static func named(_ id: String) -> Bool { !id.isEmpty && id.allSatisfy { $0.isLetter || $0.isNumber || $0 == "-" || $0 == "_" } }

    /// `id` is the file's name: a phone can name a run, never a path.
    static func run(_ id: String, in dir: URL = dir) -> PastRun? {
        guard named(id) else { return nil }
        let all = lines(dir.appendingPathComponent(id + ".jsonl"))
        guard let head = all.first, head["ev"] as? String == "task", let done = all.last(where: { $0["ev"] as? String == "done" }) else { return nil }
        // Said to Gemini straight away: the words came afterwards.
        let heard = all.last { $0["ev"] as? String == "heard" && !(($0["text"] as? String) ?? "").isEmpty }?["text"] as? String
        var task = head["task"] as? String ?? ""
        if task.isEmpty || task == "(spoken task)" { task = heard ?? "" }
        // What was selected or added for the model is not the user's sentence.
        task = task.components(separatedBy: "\n\n")[0].trimmingCharacters(in: .whitespacesAndNewlines)
        guard !task.isEmpty else { return nil }
        let at = (head["at"] as? NSNumber)?.doubleValue ?? 0
        var steps: [RunStep] = [], asked = false
        for e in all {
            if e["ev"] as? String == "hold" { asked = e["kind"] as? String != "needs_you"; continue }
            guard e["ev"] as? String == "step", let entry = e["entry"] as? [String: Any], let text = words(entry) else { continue }
            let ok = (entry["result"] as? [String: Any])?["ok"] as? Bool ?? true
            steps.append(RunStep(text, asked ? (ok ? .approved : .denied) : ok ? .done : .failed))
            asked = false
        }
        let outcome = Outcome(rawValue: done["outcome"] as? String ?? "") ?? .done
        return PastRun(id: id, task: String(task.prefix(300)), at: Date(timeIntervalSince1970: at > 1e11 ? at / 1000 : at), secs: (done["secs"] as? NSNumber)?.doubleValue ?? 0,
                       outcome: outcome, denied: steps.last?.how == .denied, picture: PhoneThumbs.has(id, in: dir), steps: steps)
    }

    static func recipes() -> [SavedRecipe] {
        Recipes.all().map { r in
            let all = lines(URL(fileURLWithPath: r.path))
            return SavedRecipe(name: r.name, steps: all.filter { $0["ev"] as? String == "step" && words($0["entry"] as? [String: Any] ?? [:]) != nil }.count, asks: all.contains { $0["ev"] as? String == "hold" })
        }
    }

    /// What Oxidive did, in a line; nil for what it only looked at or thought.
    static func words(_ entry: [String: Any]) -> String? {
        let args = entry["args"] as? [String: Any] ?? [:]
        func s(_ k: String) -> String { args[k] as? String ?? "" }
        func line(_ verb: String, _ what: String) -> String { what.isEmpty ? L(verb) : "\(L(verb)) \(what)" }
        switch entry["action"] as? String {
        case "click":
            var what = (entry["target"] as? [String: Any])?["what"] as? String ?? s("label")
            // AXButton "Send" -> Send
            if what.hasPrefix("AX"), let q = what.firstIndex(of: "\""), what.hasSuffix("\""), q < what.index(before: what.endIndex) { what = String(what[what.index(after: q)..<what.index(before: what.endIndex)]) }
            return line("Click", what)
        // How much, not what: it may be private, and it is on the Mac to read.
        case "type_text": return line("Type", String(format: L("%d characters"), s("text").count))
        case "key": return line("Press", s("combo"))
        case "scroll": return L("Scroll")
        case "drag": return L("Drag")
        case "open_app": return line("Open", s("name"))
        case "open_url": return line("Open", URL(string: s("url"))?.host ?? s("url"))
        case "menu": return line("Choose", (args["path"] as? [String])?.joined(separator: " › ") ?? s("path"))
        case "navigate": return line("Navigate", s("what"))
        default: return nil
        }
    }
}
