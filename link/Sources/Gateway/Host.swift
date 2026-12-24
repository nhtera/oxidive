import Foundation
import OxidiveLink

/// What the gateway puts phones in touch with: the Mac app, or a scripted
/// stand-in. All calls come on the gateway's queue. The gateway keeps its host.
public protocol GatewayHost: AnyObject {
    /// `addresses` is filled in by the gateway.
    var info: MacInfo { get }
    var hand: InputSink { get }
    /// Told to a phone that asks for something while `info.locked`.
    var whyLocked: String { get }
    /// Told to an older phone, which has no button for it, while its pictures
    /// are stopped: how they come back.
    var whyStopped: String { get }
    /// The same once only someone at the Mac can bring them back.
    var whyHeld: String { get }

    /// Show the digits and ask the person at the Mac. Until `answer(true)`
    /// the phone gets nothing. It may be called once, from any thread.
    func confirm(name: String, digits: String, answer: @escaping (Bool) -> Void)
    /// The phone that was asked about is gone, or two minutes passed.
    func confirmOver()

    /// The commands about tasks, history and recipes; the gateway deals with
    /// the rest. A `hold` comes only for the card that is open, and once.
    func obey(_ c: PhoneCommand, reply: @escaping (MacEvent) -> Void)
    func voice(_ v: VoiceInput)
    /// Who is connected and what they need changed.
    func presence(_ p: Presence)
    /// While `presence.video`: one more picture is wanted, by `show(video:)`,
    /// once there is something new; at once if it is to be a whole one (`key`).
    func nextPicture(key: Bool)
    /// While `presence.closer`: that part of the screen as it is now, as JPEG
    /// in full detail, under every rule that the whole picture obeys. nil
    /// when there is none, or none in `most` bytes. Any thread.
    func part(_ a: Area, _ grade: Grade, most: Int, done: @escaping (Data?) -> Void)
    /// After `picturesStopped`: they may be made again, as these phones get
    /// them back. The person at the Mac should be told.
    func picturesAgain(for phones: [Phone])
    /// From now on pictures stay off until `allowPictures`, or no longer.
    func picturesHeld(_ on: Bool)
    /// A phone took the mouse and keyboard. `nil`: nobody has them;
    /// `finished` when the person said so and did not just drop off.
    func control(by phone: Phone?, finished: Bool)
}

public extension GatewayHost {
    func nextPicture(key: Bool) {}
    func part(_ a: Area, _ grade: Grade, most: Int, done: @escaping (Data?) -> Void) { done(nil) }
    var whyLocked: String { "This Mac is locked." }
    var whyStopped: String { "The pictures were stopped on the Mac." }
    var whyHeld: String { "The pictures were stopped on the Mac and can only be allowed there." }
    func picturesAgain(for phones: [Phone]) {}
    func picturesHeld(_ on: Bool) {}
}

public enum VoiceInput: Equatable {
    case begin
    /// PCM16 mono 16 kHz.
    case sound(Data)
    case end
    /// Nothing of it counts: taken back, or the phone was cut off.
    case drop
}

public struct Presence: Equatable {
    public var phones: [Phone] = []
    /// The most any of them wants to see.
    public var viewing = Viewing.none
    /// What the weakest network among them carries.
    public var grade = Grade()
    /// It is to be video, made when asked for.
    public var video = false
    /// A phone looks at a part closely.
    public var closer = false
    /// A phone's microphone is open.
    public var listening = false
    public init() {}
}

/// Where a phone's mouse and keyboard end up. Places are 0...1 of the display.
public protocol InputSink: AnyObject {
    var pointer: (x: Double, y: Double) { get }
    func move(x: Double, y: Double, dragging: Bool)
    func button(_ b: MouseButton, down: Bool, count: Int, x: Double, y: Double, mods: Set<Modifier>)
    func scroll(dx: Double, dy: Double)
    func modifier(_ m: Modifier, down: Bool, held: Set<Modifier>)
    func key(_ k: Key, down: Bool, mods: Set<Modifier>)
    func type(_ text: String)
}

/// Turns a phone's commands into presses, and knows what is down so that it
/// can always be let go.
struct Hand {
    let sink: InputSink
    private(set) var dragging = false
    private var held: [Modifier] = []
    private var keys: [Key] = []

    init(_ s: InputSink) { sink = s }

    mutating func obey(_ c: PhoneCommand) {
        switch c {
        case .move(let x, let y): sink.move(x: x, y: y, dragging: dragging)
        case .click(let b, let n, let x, let y, let mods):
            release()
            hold(mods)
            sink.move(x: x, y: y, dragging: false)
            sink.button(b, down: true, count: n, x: x, y: y, mods: mods)
            sink.button(b, down: false, count: n, x: x, y: y, mods: mods)
            letGo()
        case .grab(let x, let y):
            release()
            sink.move(x: x, y: y, dragging: false)
            sink.button(.left, down: true, count: 1, x: x, y: y, mods: [])
            dragging = true
        case .drop(let x, let y):
            guard dragging else { return }
            sink.move(x: x, y: y, dragging: true)
            dragging = false
            sink.button(.left, down: false, count: 1, x: x, y: y, mods: [])
        case .scroll(let dx, let dy): sink.scroll(dx: dx, dy: dy)
        case .key(let k, let mods):
            hold(mods)
            keys.append(k)
            sink.key(k, down: true, mods: mods)
            keys.removeLast()
            sink.key(k, down: false, mods: mods)
            letGo()
        case .type(let text): sink.type(text)
        default: break
        }
    }

    /// Everything up again, where the pointer is.
    mutating func release() {
        if dragging {
            dragging = false
            let p = sink.pointer
            sink.button(.left, down: false, count: 1, x: p.x, y: p.y, mods: [])
        }
        while let k = keys.popLast() { sink.key(k, down: false, mods: Set(held)) }
        letGo()
    }

    private mutating func hold(_ mods: Set<Modifier>) {
        for m in Modifier.allCases where mods.contains(m) {
            held.append(m)
            sink.modifier(m, down: true, held: Set(held))
        }
    }

    private mutating func letGo() {
        while let m = held.popLast() { sink.modifier(m, down: false, held: Set(held)) }
    }
}
