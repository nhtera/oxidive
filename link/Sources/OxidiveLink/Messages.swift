import Foundation

// The control messages. The Mac sends MacEvent, the phone sends PhoneCommand.
// A phone command is a flat object ("cmd" and its fields) read by a strict
// allow-list; a Mac event has its name as the only key.

public enum LinkVersion {
    /// Both sides say theirs in the first message. Raise it when a change
    /// would be misunderstood by the other side; a new event or an optional
    /// field does not need it.
    public static let current = 3
    /// The oldest this side still understands.
    /// 3: undo and "save as a recipe" name the result they are about.
    public static let oldest = 3
    public static func fits(_ v: Int) -> Bool { v >= oldest }
}

// MARK: Mac to phone

public enum RunState: String, Codable, Sendable {
    case idle, thinking, acting, settling, holding, paused, done
    public var working: Bool { self != .idle && self != .done }
}

public enum Outcome: String, Codable, Sendable {
    case done, stopped, needsYou = "needs_you", failed
}

/// Why the Mac turned a phone away. The phone does not retry after one.
public enum Refusal: String, Codable, Sendable {
    /// No such pairing code.
    case unknownCode = "unknown_code"
    case usedCode = "used_code"
    case expiredCode = "expired_code"
    /// The person at the Mac said no, or did not answer.
    case denied
    /// The phone was removed on the Mac, or was never paired.
    case revoked
    case badSignature = "bad_signature"
    /// Not on the allow-list, or malformed.
    case badMessage = "bad_message"
    /// One of the two apps is too old for the other.
    case version
}

public struct MacInfo: Codable, Equatable, Sendable {
    public var name: String
    /// The language the user speaks, set on the Mac (BCP 47).
    public var language: String
    /// Where this Mac can be reached now; replaces what the phone saved.
    public var addresses: [Address]
    /// The Mac can show its screen, and lets phones use mouse and keyboard.
    public var pictures, control: Bool
    public var locked: Bool
    /// What this Mac knows beyond the first release of the link; nil from an
    /// older one. A phone sends the commands of a feature only to a Mac that
    /// names it here, as others are cut off for it.
    public var can: [String]?
    /// The recording was stopped at the Mac, and this phone's person has not
    /// asked to see it again. Nil from an older Mac, and while it is not so.
    public var stopped: Bool?
    /// It was stopped twice in a short time: asking does not help, someone at
    /// the Mac has to allow it. Nil from an older Mac, and while it is not so.
    public var held: Bool?
    public func can(_ f: Feature) -> Bool { can?.contains(f.rawValue) ?? false }
    public init(name: String, language: String, addresses: [Address] = [], pictures: Bool = true, control: Bool = true, locked: Bool = false, can: [Feature]? = nil) {
        self.can = can?.map(\.rawValue)
        self.name = name; self.language = language; self.addresses = addresses; self.pictures = pictures; self.control = control; self.locked = locked
    }
}

public enum Feature: String, CaseIterable, Sendable {
    /// `closer`: a part of the screen in full detail.
    case closer
    /// `mic`: the kind of microphone, for the log.
    case mic
    /// `again`: pictures stopped at the Mac come back when the person asks.
    case again
}

/// A place on the captured display, 0...1 from its top left corner.
public struct Area: Codable, Equatable, Sendable {
    public var x, y, w, h: Double
    public init(x: Double, y: Double, w: Double, h: Double) { self.x = x; self.y = y; self.w = w; self.h = h }
}

public struct Hold: Codable, Equatable, Sendable {
    public enum Kind: String, Codable, Sendable {
        /// Go or not.
        case confirm
        /// The user does something only they can do, then goes on.
        case needsYou = "needs_you"
    }
    /// New for every card: an answer counts for this one only.
    public var id: String
    public var kind: Kind
    public var text: String
    /// What would be pressed, if it is known.
    public var area: Area?
    public init(id: String = randomToken(bytes: 6), kind: Kind, text: String, area: Area? = nil) { self.id = id; self.kind = kind; self.text = text; self.area = area }
}

public struct RunStep: Codable, Equatable, Sendable {
    public enum How: String, Codable, Sendable { case done, approved, denied, stopped, failed }
    public var text: String
    public var how: How
    public init(_ text: String, _ how: How = .done) { self.text = text; self.how = how }
}

public struct Receipt: Codable, Equatable, Sendable {
    /// New for every result: undo and "save as a recipe" count for this one only.
    public var id: String
    public var outcome: Outcome
    public var summary: String
    public var secs: Double
    /// Undo and "save as a recipe" are possible.
    public var undo, recipe: Bool
    public init(id: String = randomToken(bytes: 6), outcome: Outcome, summary: String, secs: Double, undo: Bool = false, recipe: Bool = false) {
        self.id = id; self.outcome = outcome; self.summary = summary; self.secs = secs; self.undo = undo; self.recipe = recipe
    }
}

/// An earlier task. `steps` comes only when one is asked for.
public struct PastRun: Codable, Equatable, Identifiable, Sendable {
    public var id: String
    public var task: String
    public var at: Date
    public var secs: Double
    public var outcome: Outcome
    /// It ended because the user refused a card.
    public var denied: Bool
    /// The Mac has a small picture of how it ended.
    public var picture: Bool
    public var steps: [RunStep]?
    public init(id: String, task: String, at: Date, secs: Double, outcome: Outcome, denied: Bool = false, picture: Bool = false, steps: [RunStep]? = nil) {
        self.id = id; self.task = task; self.at = at; self.secs = secs; self.outcome = outcome; self.denied = denied; self.picture = picture; self.steps = steps
    }
}

public struct SavedRecipe: Codable, Equatable, Identifiable, Sendable {
    public var name: String
    public var steps: Int
    public var asks: Bool
    public var id: String { name }
    public init(name: String, steps: Int, asks: Bool) { self.name = name; self.steps = steps; self.asks = asks }
}

public enum MacEvent: Codable, Equatable, Sendable {
    /// First message on every connection: what the phone must sign.
    case hello(version: Int, nonce: String)
    /// The code was right; the person at the Mac now compares the digits.
    case confirm
    /// This phone is now known by `phone`.
    case paired(phone: String)
    /// The phone is let in, or something about the Mac changed. After the
    /// first one the running task follows.
    case ready(MacInfo)
    case refused(Refusal)
    /// A task begins; everything about the one before is over. Empty while
    /// it is still being said.
    case task(String)
    /// `at`: the plan's step being done, from 1; 0 when that is not known.
    case state(RunState, text: String, at: Int)
    /// All the words so far. Done and empty: nothing clear was heard.
    case heard(String, done: Bool)
    case plan([String])
    /// What Oxidive says while it works, as text.
    case saying(String)
    case step(RunStep)
    /// Waits for the user, with no time limit.
    case hold(Hold)
    /// That hold is over: answered here or elsewhere, or the task stopped.
    case holdOver(id: String)
    case done(Receipt)
    /// Something to tell the user, in their language.
    case notice(String)
    /// What arrived of one spoken turn.
    case voiceGot(turn: UInt32, chunks: Int, lost: Int)
    /// To be read by the phone's own voice.
    case say(String)
    /// This phone has the mouse and keyboard, or no longer. The place is the pointer's.
    case control(Bool, x: Double, y: Double)
    case history([PastRun])
    case run(PastRun)
    /// A small JPEG of how that task ended; nil when there is none.
    case thumb(id: String, Data?)
    case recipes([SavedRecipe])
    /// The network is too slow for sharp pictures, or no longer: the Mac sends smaller ones.
    case weak(Bool)
    case pong
    /// From a newer Mac; ignored.
    case unknown(String)

    public static func read(_ d: Data) throws -> MacEvent {
        if let e = try? JSONDecoder().decode(MacEvent.self, from: d) { return e }
        guard let o = try? JSONSerialization.jsonObject(with: d) as? [String: Any], o.count == 1, let name = o.keys.first else { throw LinkError.badMessage }
        return .unknown(name)
    }

    public func json() -> Data { try! JSONEncoder().encode(self) }
}

// MARK: Phone to Mac

/// How much of the screen a phone wants to see. The Mac decides what that means.
public enum Viewing: String, Sendable, Comparable {
    /// Another page is open.
    case none
    /// The main screen.
    case small
    case large
    /// The mouse is in the person's hand: sharp, and as quick as it gets.
    case live
    private var rank: Int { [.none, .small, .large, .live].firstIndex(of: self)! }
    public static func < (a: Viewing, b: Viewing) -> Bool { a.rank < b.rank }
}

/// What sound came from. Never the name a person gave it.
public enum MicKind: String, Sendable { case phone, headphones, wired, car, other }

public enum MouseButton: String, Sendable { case left, right }

public enum Modifier: String, CaseIterable, Sendable { case command, option, control, shift }

/// A key by name, or one plain character ("c" for ⌘C).
public struct Key: Equatable, Hashable, Sendable {
    public static let named = ["escape", "tab", "left", "up", "down", "right", "delete", "return", "space", "home", "end", "pageup", "pagedown"]
    public let name: String
    public init?(_ name: String) {
        guard Self.named.contains(name) || (name.count == 1 && name.unicodeScalars.count == 1 && name.unicodeScalars.first!.isASCII && name.first! > " " && name != "\u{7F}") else { return nil }
        self.name = name
    }
}

/// Everything a phone may ask for. There is no way to send settings, a model,
/// a key or a TaskConfig: a message with any other name, or with any field
/// not listed for its name, is refused whole.
public enum PhoneCommand: Equatable, Sendable {
    /// First contact: the one-use code, a public key made on the phone, and
    /// a signature that proves the phone holds the private half.
    case pair(version: Int, code: String, name: String, key: String, sig: String)
    case auth(version: Int, phone: String, sig: String)
    case start(task: String)
    /// The heard sentence put right: the task starts again with it.
    case correct(text: String)
    case say(text: String)
    case stop
    /// Goes on after a pause.
    case resume
    /// Takes back the task with this result, if it is still the last one.
    case undo(id: String)
    case hold(id: String, go: Bool)
    /// The phone's microphone is open, so the Mac's is not.
    case listening(on: Bool)
    case voiceStart(turn: UInt32)
    /// `chunks`: how many audio chunks this turn sent.
    case voiceEnd(turn: UInt32, chunks: Int)
    /// Not sent after all; nothing it said counts.
    case voiceDrop(turn: UInt32)
    case view(Viewing)
    /// Also wants this part as sharp as the screen is, by itself and only for
    /// this phone; nil: no longer. Only with `Feature.closer`.
    case closer(Area?)
    /// The microphone of the turn that is being said. Only with `Feature.mic`.
    case mic(MicKind)
    /// Pictures that were stopped at the Mac. `now` false, said first on every
    /// connection: this phone shows that they were, and waits for its person.
    /// True: the person asks for them. Only with `Feature.again`.
    case again(now: Bool)
    /// This picture arrived. The Mac keeps two on the way and no more, so a
    /// slow network gets fewer pictures, not late ones.
    case seen(frame: UInt32)
    /// This phone can show video. Said again, it needs a whole picture to go
    /// on from. `false`: it could not after all.
    case decodes(video: Bool)
    /// Take the mouse and keyboard, or give them back.
    case control(on: Bool)
    // Only while this phone has control. Places are 0...1 of the display.
    case move(x: Double, y: Double)
    /// `count` 2 is the second click of a double click.
    case click(MouseButton, count: Int, x: Double, y: Double, mods: Set<Modifier>)
    /// The left button goes down and stays down until `drop`.
    case grab(x: Double, y: Double)
    case drop(x: Double, y: Double)
    /// How far the content moves, in heights of the display.
    case scroll(dx: Double, dy: Double)
    case key(Key, mods: Set<Modifier>)
    /// A whole sentence, entered as it is.
    case type(text: String)
    case history
    case run(id: String)
    /// The small picture of an earlier task.
    case thumb(id: String)
    case recipes
    case recipe(name: String)
    case saveRecipe(id: String)
    case ping

    public static let maxText = 4000
    /// The smallest part, of the width and of the height.
    public static let closest = 0.1

    /// Strict: throws on anything outside the allow-list.
    public init(json: Data) throws {
        guard let o = try JSONSerialization.jsonObject(with: json) as? [String: Any], let cmd = o["cmd"] as? String else { throw LinkError.badMessage }
        var left = o
        left["cmd"] = nil
        func take<T>(_ k: String, _ t: T.Type = T.self, max: Int = 256) throws -> T {
            guard let raw = left.removeValue(forKey: k) else { throw LinkError.badMessage }
            // NSNumber bridges between Bool and numbers; keep them apart.
            let isBool = CFGetTypeID(raw as CFTypeRef) == CFBooleanGetTypeID()
            guard isBool == (T.self == Bool.self), let v = raw as? T else { throw LinkError.badMessage }
            if let s = v as? String, s.isEmpty || s.count > max { throw LinkError.badMessage }
            return v
        }
        func text(_ k: String) throws -> String { try take(k, max: Self.maxText) }
        func number(_ k: String, _ r: ClosedRange<Double>) throws -> Double {
            let v: Double = try take(k)
            guard r.contains(v) else { throw LinkError.badMessage }
            return v
        }
        func place() throws -> (x: Double, y: Double) { (try number("x", 0...1), try number("y", 0...1)) }
        func one<E: RawRepresentable>(_ k: String, _: E.Type = E.self) throws -> E where E.RawValue == String {
            guard let v = E(rawValue: try take(k)) else { throw LinkError.badMessage }
            return v
        }
        func mods() throws -> Set<Modifier> {
            guard let names = left.removeValue(forKey: "mods") as? [String] else { throw LinkError.badMessage }
            let m = names.compactMap(Modifier.init)
            guard m.count == names.count, m.count <= Modifier.allCases.count else { throw LinkError.badMessage }
            return Set(m)
        }
        switch cmd {
        case "pair": self = .pair(version: try take("v"), code: try take("code"), name: try take("name", max: 64), key: try take("key"), sig: try take("sig"))
        case "auth": self = .auth(version: try take("v"), phone: try take("phone"), sig: try take("sig"))
        case "start": self = .start(task: try text("task"))
        case "correct": self = .correct(text: try text("text"))
        case "say": self = .say(text: try text("text"))
        case "stop": self = .stop
        case "resume": self = .resume
        case "undo": self = .undo(id: try take("id"))
        case "hold": self = .hold(id: try take("id"), go: try take("go"))
        case "listening": self = .listening(on: try take("on"))
        case "voice_start": self = .voiceStart(turn: try take("turn"))
        case "voice_end":
            let n: Int = try take("chunks")
            guard (0...1_000_000).contains(n) else { throw LinkError.badMessage }
            self = .voiceEnd(turn: try take("turn"), chunks: n)
        case "voice_drop": self = .voiceDrop(turn: try take("turn"))
        case "view": self = .view(try one("size"))
        case "closer":
            guard !left.isEmpty else { self = .closer(nil); break }
            let p = try place(), w = try number("w", Self.closest...1), h = try number("h", Self.closest...1)
            guard p.x + w <= 1.0001, p.y + h <= 1.0001 else { throw LinkError.badMessage }
            self = .closer(Area(x: p.x, y: p.y, w: w, h: h))
        case "mic": self = .mic(try one("kind"))
        case "again": self = .again(now: try take("now"))
        case "seen": self = .seen(frame: try take("frame"))
        case "decodes": self = .decodes(video: try take("video"))
        case "control": self = .control(on: try take("on"))
        case "move": let p = try place(); self = .move(x: p.x, y: p.y)
        case "click":
            let p = try place(), n: Int = try take("count")
            guard n == 1 || n == 2 else { throw LinkError.badMessage }
            self = .click(try one("button"), count: n, x: p.x, y: p.y, mods: try mods())
        case "grab": let p = try place(); self = .grab(x: p.x, y: p.y)
        case "drop": let p = try place(); self = .drop(x: p.x, y: p.y)
        case "scroll": self = .scroll(dx: try number("dx", -4...4), dy: try number("dy", -4...4))
        case "key":
            guard let k = Key(try take("key")) else { throw LinkError.badMessage }
            self = .key(k, mods: try mods())
        case "type": self = .type(text: try text("text"))
        case "history": self = .history
        case "run": self = .run(id: try take("id"))
        case "thumb": self = .thumb(id: try take("id"))
        case "recipes": self = .recipes
        case "recipe": self = .recipe(name: try take("name"))
        case "save_recipe": self = .saveRecipe(id: try take("id"))
        case "ping": self = .ping
        default: throw LinkError.badMessage
        }
        guard left.isEmpty else { throw LinkError.badMessage }
    }

    public func json() -> Data {
        func o(_ cmd: String, _ fields: [String: Any] = [:]) -> [String: Any] { fields.merging(["cmd": cmd]) { $1 } }
        func names(_ m: Set<Modifier>) -> [String] { m.map(\.rawValue).sorted() }
        let out: [String: Any]
        switch self {
        case .pair(let v, let code, let name, let key, let sig): out = o("pair", ["v": v, "code": code, "name": name, "key": key, "sig": sig])
        case .auth(let v, let phone, let sig): out = o("auth", ["v": v, "phone": phone, "sig": sig])
        case .start(let task): out = o("start", ["task": task])
        case .correct(let text): out = o("correct", ["text": text])
        case .say(let text): out = o("say", ["text": text])
        case .stop: out = o("stop")
        case .resume: out = o("resume")
        case .undo(let id): out = o("undo", ["id": id])
        case .hold(let id, let go): out = o("hold", ["id": id, "go": go])
        case .listening(let on): out = o("listening", ["on": on])
        case .voiceStart(let turn): out = o("voice_start", ["turn": turn])
        case .voiceEnd(let turn, let chunks): out = o("voice_end", ["turn": turn, "chunks": chunks])
        case .voiceDrop(let turn): out = o("voice_drop", ["turn": turn])
        case .view(let v): out = o("view", ["size": v.rawValue])
        case .closer(let a): out = o("closer", a.map { ["x": $0.x, "y": $0.y, "w": $0.w, "h": $0.h] } ?? [:])
        case .mic(let k): out = o("mic", ["kind": k.rawValue])
        case .again(let now): out = o("again", ["now": now])
        case .seen(let n): out = o("seen", ["frame": n])
        case .decodes(let v): out = o("decodes", ["video": v])
        case .control(let on): out = o("control", ["on": on])
        case .move(let x, let y): out = o("move", ["x": x, "y": y])
        case .click(let b, let n, let x, let y, let m): out = o("click", ["button": b.rawValue, "count": n, "x": x, "y": y, "mods": names(m)])
        case .grab(let x, let y): out = o("grab", ["x": x, "y": y])
        case .drop(let x, let y): out = o("drop", ["x": x, "y": y])
        case .scroll(let dx, let dy): out = o("scroll", ["dx": dx, "dy": dy])
        case .key(let k, let m): out = o("key", ["key": k.name, "mods": names(m)])
        case .type(let text): out = o("type", ["text": text])
        case .history: out = o("history")
        case .run(let id): out = o("run", ["id": id])
        case .thumb(let id): out = o("thumb", ["id": id])
        case .recipes: out = o("recipes")
        case .recipe(let name): out = o("recipe", ["name": name])
        case .saveRecipe(let id): out = o("save_recipe", ["id": id])
        case .ping: out = o("ping")
        }
        return try! JSONSerialization.data(withJSONObject: out)
    }

    /// Allowed before the phone has proved who it is.
    public var isIntroduction: Bool {
        switch self {
        case .pair, .auth: return true
        default: return false
        }
    }
}

public enum LinkError: Error, Equatable {
    case badMessage, badFrame, badLink, badIdentity
}
