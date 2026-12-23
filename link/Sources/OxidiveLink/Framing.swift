import Foundation

/// What travels on the wire: a 4-byte big-endian length, a kind byte, then
/// the body. Pictures and sound are sent as bytes, not base64 in JSON.
public enum Packet: Equatable, Sendable {
    /// One MacEvent or PhoneCommand.
    case json(Data)
    /// JPEG of the Mac's screen. `sentAt`: ms since 1970 on the Mac.
    case frame(seq: UInt32, sentAt: UInt64, jpeg: Data)
    /// The same as video: each picture is the change from the one before.
    case video(seq: UInt32, sentAt: UInt64, VideoFrame)
    /// JPEG of the part of the screen that `closer` asked for.
    case part(seq: UInt32, sentAt: UInt64, Area, jpeg: Data)
    /// PCM16 little-endian mono 16 kHz from the phone's microphone.
    case mic(turn: UInt32, seq: UInt32, pcm: Data)
    /// PCM16 little-endian mono 24 kHz of the Mac's reply. `utterance` lets
    /// the phone drop the rest of one it was told to silence.
    case voice(utterance: UInt32, seq: UInt32, pcm: Data)

    private var kind: UInt8 {
        switch self {
        case .json: return 1
        case .frame: return 2
        case .mic: return 3
        case .voice: return 4
        case .video: return 5
        case .part: return 6
        }
    }

    public func encoded() -> Data {
        var body = Data([kind])
        switch self {
        case .json(let d): body.append(d)
        case .frame(let seq, let at, let jpeg): body.appendBE(seq); body.appendBE(at); body.append(jpeg)
        case .video(let seq, let at, let f): body.appendBE(seq); body.appendBE(at); f.add(to: &body)
        case .part(let seq, let at, let a, let jpeg):
            body.appendBE(seq); body.appendBE(at)
            for v in [a.x, a.y, a.w, a.h] { body.appendBE(v.bitPattern) }
            body.append(jpeg)
        case .mic(let a, let b, let pcm), .voice(let a, let b, let pcm): body.appendBE(a); body.appendBE(b); body.append(pcm)
        }
        var out = Data(capacity: body.count + 4)
        out.appendBE(UInt32(body.count))
        out.append(body)
        return out
    }

    /// `body`: kind byte and what follows.
    init(body: Data) throws {
        var r = ByteReader(body)
        switch try r.int(UInt8.self) {
        case 1: self = .json(r.rest())
        case 2: self = .frame(seq: try r.int(), sentAt: try r.int(), jpeg: r.rest())
        case 3: self = .mic(turn: try r.int(), seq: try r.int(), pcm: r.rest())
        case 4: self = .voice(utterance: try r.int(), seq: try r.int(), pcm: r.rest())
        case 5: self = .video(seq: try r.int(), sentAt: try r.int(), try VideoFrame(&r))
        case 6:
            let seq: UInt32 = try r.int(), at: UInt64 = try r.int()
            let v = try (0..<4).map { _ in Double(bitPattern: try r.int()) }
            guard v.allSatisfy({ (0...1).contains($0) }), v[2] > 0, v[3] > 0 else { throw LinkError.badFrame }
            self = .part(seq: seq, sentAt: at, Area(x: v[0], y: v[1], w: v[2], h: v[3]), jpeg: r.rest())
        default: throw LinkError.badFrame
        }
    }
}

/// One H.264 picture, its parts led by 4-byte lengths.
public struct VideoFrame: Equatable, Sendable {
    /// SPS and PPS. There with a whole picture, which needs none before it.
    public var sets: [Data]
    public var data: Data
    public var key: Bool { !sets.isEmpty }
    public init(sets: [Data], data: Data) { self.sets = sets; self.data = data }

    fileprivate func add(to b: inout Data) {
        b.append(UInt8(sets.count))
        for s in sets { b.appendBE(UInt16(s.count)); b.append(s) }
        b.append(data)
    }

    fileprivate init(_ r: inout ByteReader) throws {
        let n = try r.int(UInt8.self)
        guard n <= 8 else { throw LinkError.badFrame }
        sets = try (0..<n).map { _ in try r.bytes(Int(try r.int(UInt16.self))) }
        data = r.rest()
        guard !data.isEmpty, sets.allSatisfy({ !$0.isEmpty }) else { throw LinkError.badFrame }
    }
}

/// Cuts a byte stream back into packets.
public struct PacketReader {
    /// A longer packet ends the connection. Small until the other side has
    /// proved who it is.
    public var limit: Int
    private var buf = Data()
    /// How much of `buf` has been read. It is cut off once per `add`, not per
    /// packet: many tiny packets would otherwise be copied over and over.
    private var at = 0

    public init(limit: Int) { self.limit = limit }

    public mutating func add(_ d: Data) {
        if at > 0 { buf = Data(buf.dropFirst(at)); at = 0 }
        buf.append(d)
    }

    public mutating func next() throws -> Packet? {
        guard buf.count - at >= 4 else { return nil }
        let n = Int(buf[at..<at + 4].reduce(UInt32(0)) { $0 << 8 | UInt32($1) })
        guard n >= 1, n <= limit else { throw LinkError.badFrame }
        guard buf.count - at >= 4 + n else { return nil }
        let body = Data(buf[at + 4..<at + 4 + n])
        at += 4 + n
        return try Packet(body: body)
    }
}

private struct ByteReader {
    private var d: Data
    init(_ d: Data) { self.d = d }

    mutating func int<T: FixedWidthInteger & UnsignedInteger>(_: T.Type = T.self) throws -> T {
        let n = MemoryLayout<T>.size
        guard d.count >= n else { throw LinkError.badFrame }
        let v = d.prefix(n).reduce(T(0)) { ($0 << (n > 1 ? 8 : 0)) | T($1) }
        d = d.dropFirst(n)
        return v
    }

    mutating func bytes(_ n: Int) throws -> Data {
        guard d.count >= n else { throw LinkError.badFrame }
        defer { d = d.dropFirst(n) }
        return Data(d.prefix(n))
    }

    func rest() -> Data { Data(d) }
}

extension Data {
    mutating func appendBE<T: FixedWidthInteger>(_ v: T) {
        Swift.withUnsafeBytes(of: v.bigEndian) { append(contentsOf: $0) }
    }
}
