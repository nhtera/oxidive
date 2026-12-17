import Foundation

/// Tasks that run by themselves, from Settings > Scheduled tasks, one per
/// line: "08:30 task" runs every day at that time, "every 45m task" (or
/// "every 2h task") runs that often. A task due while another runs waits
/// for it to finish.
enum Schedule {
    struct Entry: Equatable {
        enum When: Equatable { case daily(hour: Int, minute: Int), every(seconds: TimeInterval) }
        let when: When
        let task: String
        /// The line as written: the key its last run is remembered by.
        let line: String
    }

    static func parse(_ text: String) -> [Entry] {
        text.split(whereSeparator: \.isNewline).compactMap { raw in
            let line = raw.trimmingCharacters(in: .whitespaces)
            guard !line.isEmpty, !line.hasPrefix("#") else { return nil }
            let parts = line.split(separator: " ", maxSplits: 1).map(String.init)
            if parts.count == 2, parts[0].contains(":") {
                let hm = parts[0].split(separator: ":").compactMap { Int($0) }
                guard hm.count == 2, (0..<24).contains(hm[0]), (0..<60).contains(hm[1]) else { return nil }
                return Entry(when: .daily(hour: hm[0], minute: hm[1]), task: parts[1], line: line)
            }
            let words = line.split(separator: " ", maxSplits: 2).map(String.init)
            if words.count == 3, words[0].lowercased() == "every", let n = Double(words[1].dropLast()), n > 0 {
                let unit = words[1].last.map { String($0).lowercased() } ?? ""
                let secs = unit == "h" ? n * 3600 : unit == "m" ? n * 60 : 0
                guard secs >= 60 else { return nil }
                return Entry(when: .every(seconds: secs), task: words[2], line: line)
            }
            return nil
        }
    }

    /// Whether `e` should run at `now`, given when it last ran (nil: never).
    /// A daily task runs once its time has passed today and it has not run
    /// since; one missed while the Mac slept runs when it wakes, the same day.
    static func due(_ e: Entry, now: Date, last: Date?, calendar: Calendar = .current) -> Bool {
        switch e.when {
        case .every(let secs):
            guard let last else { return true }
            return now.timeIntervalSince(last) >= secs
        case .daily(let h, let m):
            guard let today = calendar.date(bySettingHour: h, minute: m, second: 0, of: now), now >= today else { return false }
            guard let last else { return true }
            return last < today
        }
    }
}

/// Runs due scheduled tasks: checks twice a minute, one task at a time.
final class Scheduler {
    private var timer: Timer?
    private let run: (String) -> Bool

    /// `run` starts a task and says whether it could (false while busy).
    init(run: @escaping (String) -> Bool) {
        self.run = run
        timer = Timer.scheduledTimer(withTimeInterval: 30, repeats: true) { [weak self] _ in self?.tick() }
    }

    static var lastRuns: [String: Date] {
        get { (UserDefaults.standard.dictionary(forKey: "scheduleLastRuns") as? [String: Date]) ?? [:] }
        set { UserDefaults.standard.set(newValue, forKey: "scheduleLastRuns") }
    }

    /// New lines start counting from now: a daily time already past today
    /// waits for tomorrow, and "every" waits one interval.
    static func saved(_ text: String) {
        var last = lastRuns
        let entries = Schedule.parse(text)
        for e in entries where last[e.line] == nil {
            last[e.line] = Date()
        }
        last = last.filter { k, _ in entries.contains { $0.line == k } }
        lastRuns = last
    }

    private func tick() {
        let entries = Schedule.parse(UserDefaults.standard.string(forKey: "scheduleText") ?? "")
        var last = Scheduler.lastRuns
        for e in entries where Schedule.due(e, now: Date(), last: last[e.line]) {
            if run(e.task) {
                last[e.line] = Date()
                Scheduler.lastRuns = last
                Log.app("scheduled task started: \(e.line)")
            }
            return
        }
    }
}
