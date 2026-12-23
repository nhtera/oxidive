import Foundation
import OxidiveLink

/// How much of a picture the network carries: 0 is all of it.
public struct Grade: Equatable, Comparable {
    public static let worst = 3
    public let level: Int
    public init(_ l: Int = 0) { level = min(max(l, 0), Self.worst) }
    /// Of the width that was asked for.
    public var scale: Double { [1, 0.8, 0.6, 0.45][level] }
    public var jpeg: Double { [0.6, 0.45, 0.35, 0.25][level] }
    /// Bits a second of video. A screen at rest needs next to none of it.
    public func bits(_ v: Viewing) -> Int { Int([8e6, 4e6, 1.8e6, 0.7e6][level] * (v == .live ? 1 : v == .large ? 0.7 : 0.4)) }
    /// Of the pictures a second that were asked for.
    public var rate: Double { [1, 0.8, 0.6, 0.4][level] }
    public static func < (a: Grade, b: Grade) -> Bool { a.level < b.level }
}

/// Watches how long one phone's pictures take to be seen and picks the grade:
/// down at once when they are late, up again after a calm while. Times are
/// seconds of any clock that never goes back.
struct Pace {
    static let late = 0.4, veryLate = 1.2, stuck = 1.5
    /// What was already on its way when the grade changed says nothing about the new one.
    static let settle = 0.3
    static let shortest = 4.0, longest = 60.0

    private(set) var grade = Grade()
    private var onTheWay: [(n: UInt32, at: Double)] = []
    private var changed = -Double.infinity
    /// Nothing was late since.
    private var calm = 0.0
    /// How long it has to be calm before better pictures are tried.
    private(set) var wait = Self.shortest
    private var tried: Double?

    var count: Int { onTheWay.count }
    var last: UInt32? { onTheWay.last?.n }
    /// On a weak network a second picture on the way only adds delay.
    var room: Bool { onTheWay.count < (grade.level == 0 ? 2 : 1) }

    mutating func sent(_ n: UInt32, at t: Double) { onTheWay.append((n, t)) }

    /// `n` and everything before it arrived.
    mutating func seen(_ n: UInt32, at t: Double) {
        guard let i = onTheWay.firstIndex(where: { $0.n == n }) else { return }
        let sent = onTheWay[i].at
        onTheWay.removeSubrange(...i)
        guard sent >= changed + Self.settle else { return }
        let took = t - sent
        if took > Self.late { worse(took > Self.veryLate ? 2 : 1, at: t) }
    }

    /// Now and then, for pictures that never arrive and for getting better.
    mutating func look(at t: Double) {
        if let first = onTheWay.first, t - max(first.at, changed) > Self.stuck { return worse(1, at: t) }
        if let up = tried, t - up > 10 { (tried, wait) = (nil, max(Self.shortest, wait / 2)) }
        guard grade.level > 0, t - calm >= wait, t - (onTheWay.first?.at ?? t) < Self.late else { return }
        grade = Grade(grade.level - 1)
        (changed, calm, tried) = (t, t, t)
    }

    private mutating func worse(_ by: Int, at t: Double) {
        // Better pictures were too much: longer until the next try.
        if tried != nil { (tried, wait) = (nil, min(Self.longest, wait * 2)) }
        grade = Grade(grade.level + by)
        (changed, calm) = (t, t)
    }
}
