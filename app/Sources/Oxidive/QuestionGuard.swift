import AppKit
import Carbon.HIToolbox

/// What may answer a question the bar has just put up. It can appear while
/// the user types in another app, or right under the pointer: neither the
/// next Return nor a click already on its way is an answer. Times are seconds
/// since the Mac started, as on an NSEvent.
final class QuestionGuard {
    static let shared = QuestionGuard()
    /// A key says yes only this long after the question could be seen...
    static let keysAfter: TimeInterval = 1
    /// ...and only when the typing it belongs to began after that too.
    static let pause: TimeInterval = 1
    static let clicksAfter: TimeInterval = 0.4

    private var shown: TimeInterval?
    private var burst: TimeInterval = 0
    private var lastKey: TimeInterval = 0
    private var mouseDown: TimeInterval = 0
    var isUp: Bool { shown != nil }

    func show(at t: TimeInterval) {
        shown = t
        // Whatever is typed first may have begun before the question.
        (burst, lastKey) = (t, t)
    }

    func end() { shown = nil }

    func came(before t: TimeInterval) -> Bool { shown.map { t > $0 } ?? false }

    /// A key that can say yes: whether it counts.
    func accepts(at t: TimeInterval, isRepeat: Bool) -> Bool {
        guard let shown else { return true }
        guard !isRepeat, t - shown >= Self.keysAfter else { return false }
        return t - lastKey >= Self.pause || burst - shown >= Self.keysAfter
    }

    /// Any other key: typing that goes on without a pause is one piece.
    func typed(at t: TimeInterval) {
        if t - lastKey >= Self.pause { burst = t }
        lastKey = max(lastKey, t)
    }

    func pressed(at t: TimeInterval) { mouseDown = t }

    /// A click counts from when the button went down.
    func clickCounts(at t: TimeInterval, byMouse: Bool) -> Bool {
        guard let shown else { return true }
        return (byMouse ? min(t, mouseDown) : t) - shown >= Self.clicksAfter
    }

    /// Return, Enter, and Space on a button (in a text field it is a space).
    static func canSayYes(_ code: UInt16, typing: Bool) -> Bool {
        isReturn(code) || (Int(code) == kVK_Space && !typing)
    }

    static func isReturn(_ code: UInt16) -> Bool { [kVK_Return, kVK_ANSI_KeypadEnter].contains(Int(code)) }

    /// Asked of every event for the bar before anything else sees it.
    func lets(_ e: NSEvent, typing: Bool) -> Bool {
        guard isUp else { return true }
        let now = ProcessInfo.processInfo.systemUptime
        let t = e.timestamp > 0 ? e.timestamp : now
        switch e.type {
        case .leftMouseDown: pressed(at: t)
        case .keyDown where Self.canSayYes(e.keyCode, typing: typing): return accepts(at: t, isRepeat: e.isARepeat)
        case .keyDown where Int(e.keyCode) != kVK_Escape: typed(at: t)
        default: break
        }
        return true
    }
}
