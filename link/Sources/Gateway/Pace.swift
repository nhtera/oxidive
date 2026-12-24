import Foundation
import OxidiveLink

/// How much of a picture the network carries: 0 is all of it. Text has to
/// stay readable, so the first step only takes pictures away; they get
/// smaller after that, and never small.
public struct Grade: Equatable, Comparable {
    public static let worst = 3
    public let level: Int
    public init(_ l: Int = 0) { level = min(max(l, 0), Self.worst) }
    /// Of the width that was asked for.
    public var scale: Double { [1, 1, 0.85, 0.75][level] }
    public var jpeg: Double { [0.6, 0.6, 0.5, 0.4][level] }
    /// Bits a second of video. A screen at rest needs next to none of it.
    public func bits(_ v: Viewing) -> Int { Int([8e6, 4e6, 1.8e6, 0.7e6][level] * (v == .live ? 1 : v == .large ? 0.7 : 0.4)) }
    /// Of the pictures a second that were asked for.
    public var rate: Double { [1, 0.5, 0.4, 0.3][level] }
    /// Less sharp than on a good network.
    public var soft: Bool { level >= 2 }
    /// A part of `width` pixels in no more than `most` bytes: less exact first,
    /// then smaller. nil when it would show little more than the whole picture,
    /// which has `whole` pixels for the same place.
    public func fitting(_ width: Double, whole: Double, most: Int, make: (_ width: Double, _ jpeg: Double) -> Data?) -> Data? {
        for (size, exact) in [(1, jpeg), (1, 0.4), (0.8, 0.4), (0.65, 0.35), (0.5, 0.35)] where width * size > whole * 1.15 {
            guard let d = make((width * size).rounded(.down), min(jpeg, exact)) else { return nil }
            if d.count <= most { return d }
        }
        return nil
    }
    public static func < (a: Grade, b: Grade) -> Bool { a.level < b.level }
}

/// Watches how long one phone's pictures take to be seen and picks the grade:
/// down when one after the other is late, up again after a calm while. Wi-Fi
/// makes a phone that saves power wait 0.1 to 0.3 s, and now and then stands
/// still for a second: neither is a weak network. Times are seconds of any
/// clock that never goes back.
struct Pace {
    static let late = 0.6, veryLate = 1.5, stuck = 3.0
    /// So many late ones in a row, each sent after the one before was seen:
    /// a single pause holds up everything that is on the way.
    static let inARow = 3
    /// What was already on its way when the grade changed says nothing about the new one.
    static let settle = 0.3
    static let shortest = 4.0, longest = 20.0
    /// The first pictures after joining are late for other reasons.
    static let start = 5.0
    /// The word for it on the phone stays for this long at least.
    static let steady = 30.0

    private(set) var grade = Grade()
    private var onTheWay: [(n: UInt32, at: Double)] = []
    private var changed = -Double.infinity
    private var lastTook = 0.0
    /// Known at once, long before the grade says so: no place for extras.
    var slow: Bool { grade.level > 0 || lastTook > 0.25 }
    private var lates: [Double] = [], lateAt = -Double.infinity
    /// The grade has not got worse since. While the last pictures were late it
    /// is not calm either: on a network that needs 1.5 to 3 s for each, three
    /// late ones take longer than the shortest wait, and it went back to full
    /// pictures in between.
    private var worseAt = 0.0
    private var calm: Double { lates.isEmpty ? worseAt : max(worseAt, lateAt) }
    /// How long it has to be calm before better pictures are tried.
    private(set) var wait = Self.shortest
    private var tried: Double?

    var count: Int { onTheWay.count }
    var last: UInt32? { onTheWay.last?.n }
    /// On a weak network a second picture on the way only adds delay.
    var room: Bool { onTheWay.count < (grade.level == 0 ? 2 : 1) }

    /// What the last change was decided by, for the log: ms, and pictures on the way.
    private(set) var why = (took: 0, waiting: 0)

    private var began: Double?
    private var told = (soft: false, at: -Double.infinity)

    /// What the phone is to be told about sharpness, when that is news.
    mutating func news(at t: Double) -> Bool? {
        guard grade.soft != told.soft, t - told.at >= Self.steady else { return nil }
        told = (grade.soft, t)
        return grade.soft
    }

    mutating func sent(_ n: UInt32, at t: Double) {
        if began == nil { began = t }
        onTheWay.append((n, t))
    }

    /// `n` and everything before it arrived.
    mutating func seen(_ n: UInt32, at t: Double) {
        guard let i = onTheWay.firstIndex(where: { $0.n == n }) else { return }
        let it = onTheWay[i], took = t - it.at
        lastTook = took
        why = (Int(took * 1000), onTheWay.count)
        onTheWay.removeSubrange(...i)
        guard it.at >= changed + Self.settle, it.at >= (began ?? t) + Self.start else { return }
        guard took > Self.late else { return lates = [] }
        guard it.at >= lateAt else { return }
        lates.append(took)
        lateAt = t
        if lates.count >= Self.inARow { worse(lates.allSatisfy { $0 > Self.veryLate } ? 2 : 1, at: t) }
    }

    /// Now and then, for pictures that never arrive and for getting better.
    mutating func look(at t: Double) {
        if let first = onTheWay.first, t - max(first.at, changed, (began ?? t) + Self.start - Self.stuck) > Self.stuck {
            why = (Int((t - first.at) * 1000), count)
            return worse(1, at: t)
        }
        if let up = tried, t - up > 10 { (tried, wait) = (nil, max(Self.shortest, wait / 2)) }
        guard grade.level > 0, t - calm >= wait, t - (onTheWay.first?.at ?? t) < Self.late else { return }
        grade = Grade(grade.level - 1)
        (changed, worseAt, tried, lates) = (t, t, t, [])
    }

    private mutating func worse(_ by: Int, at t: Double) {
        // Better pictures were too much: longer until the next try.
        if tried != nil { (tried, wait) = (nil, min(Self.longest, wait * 2)) }
        grade = Grade(grade.level + by)
        (changed, worseAt, lates) = (t, t, [])
    }
}
