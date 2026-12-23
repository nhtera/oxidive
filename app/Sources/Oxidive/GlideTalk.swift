import Foundation

/// Speech while the page scrolls by itself ("cuộn liên tục"). The core keeps
/// the page still from the first sound and decides what the words mean
/// (`talk`); this keeps track of whose turn it is, so that the words of one
/// turn are used once: by the scroll, or as a request of their own.
struct GlideTalk {
    enum Turn { case none, local, cloud }
    /// What to do with the words when a turn is over.
    enum Next: Equatable {
        /// Give them to the scroll.
        case tell(String)
        /// The scroll is over: they are a new request.
        case submit(String)
        case nothing
    }

    private(set) var gliding = false
    private(set) var turn = Turn.none
    private(set) var byKey = false
    /// Words that ended a scroll and wait for its task to be over.
    private var next: String?

    /// An event from the core. Returns a request to start now.
    mutating func event(_ e: [String: Any]) -> String? {
        switch e["ev"] as? String {
        case "glide":
            gliding = e["on"] as? Bool ?? false
            if let n = e["next"] as? String, !n.isEmpty { next = n }
        case "done":
            gliding = false
            defer { next = nil }
            return next
        case "error" where e["fatal"] as? Bool == true:
            gliding = false
            next = nil
        default: break
        }
        return nil
    }

    /// Speech starts. False when the page is not scrolling: a turn like any
    /// other. `local`: the Mac's recognizer hears it on this Mac.
    mutating func begin(byKey: Bool, local: Bool) -> Bool {
        guard gliding else { turn = .none; return false }
        self.byKey = byKey
        turn = local ? .local : .cloud
        return true
    }

    /// The words of the turn are in. A scroll that ended meanwhile because of
    /// them ("dừng") needs nothing more; one that ended by itself leaves
    /// words said with the key held as a request. Hands-free, words near the
    /// microphone are not one.
    mutating func end(_ words: String) -> Next {
        guard turn != .none else { return .nothing }
        turn = .none
        let t = words.trimmingCharacters(in: .whitespacesAndNewlines)
        if gliding { return .tell(t) }
        if !byKey || t.isEmpty || next != nil || AppDelegate.meansStop(t) { return .nothing }
        return .submit(t)
    }
}
