@testable import OxidiveLink
import XCTest

final class MessageTests: XCTestCase {
    func testEveryEventSurvivesTheTrip() throws {
        let run = PastRun(id: "r", task: "Mở Mail", at: Date(timeIntervalSince1970: 1_797_000_000), secs: 4, outcome: .stopped, denied: true, steps: [RunStep("Gửi", .denied)])
        let all: [MacEvent] = [
            .hello(version: 2, nonce: "n"), .confirm, .paired(phone: "p"), .ready(MacInfo(name: "Mac của Ánh", language: "vi-VN", addresses: [.init(host: "10.0.0.2", port: 1)], locked: true)), .refused(.denied),
            .task("Mở Mail"), .state(.holding, text: "Chờ", at: 3), .heard("mở", done: false), .plan(["a", "b"]), .saying("x"), .step(RunStep("a", .approved)),
            .hold(Hold(id: "h1", kind: .confirm, text: "Gửi?", area: Area(x: 0, y: 0.5, w: 0.1, h: 0.2))), .holdOver(id: "h1"), .done(Receipt(outcome: .needsYou, summary: "s", secs: 1.5, undo: true)),
            .notice("e"), .voiceGot(turn: 7, chunks: 9, lost: 1), .say("x"), .control(true, x: 0.5, y: 0.25), .history([run]), .run(run), .thumb(id: "r", Data([0xFF, 0xD8])), .thumb(id: "r", nil), .recipes([SavedRecipe(name: "a", steps: 2, asks: true)]), .pong,
        ]
        for e in all { XCTAssertEqual(try MacEvent.read(e.json()), e) }
    }

    func testAnEventFromANewerMacIsPassedOver() throws {
        XCTAssertEqual(try MacEvent.read(Data(#"{"weather":{"_0":"sunny"}}"#.utf8)), .unknown("weather"))
        XCTAssertEqual(try MacEvent.read(Data(#"{"state":{"_0":"dreaming","text":"","at":0}}"#.utf8)), .unknown("state"))
        XCTAssertThrowsError(try MacEvent.read(Data("[]".utf8)))
    }

    /// A Mac from before says nothing of what it can do, and a phone from
    /// before does not mind that this one does.
    func testWhatAMacCanDoIsOptionalBothWays() throws {
        struct Old: Decodable { var name: String, language: String, addresses: [Address], pictures: Bool, control: Bool, locked: Bool }
        let new = MacInfo(name: "Mac", language: "vi-VN", can: Feature.allCases), d = try JSONEncoder().encode(new)
        XCTAssertEqual(try JSONDecoder().decode(Old.self, from: d).name, "Mac")
        XCTAssertTrue(new.can(.closer) && new.can(.mic) && new.can(.again))
        XCTAssertFalse(String(decoding: d, as: UTF8.self).contains("stopped") || String(decoding: d, as: UTF8.self).contains("held"), "said only while it is so")
        let old = try JSONDecoder().decode(MacInfo.self, from: Data(#"{"name":"Mac","language":"vi-VN","addresses":[],"pictures":true,"control":true,"locked":false}"#.utf8))
        XCTAssertFalse(old.can(.closer) || old.can(.mic))
        XCTAssertFalse(String(decoding: try JSONEncoder().encode(old), as: UTF8.self).contains("can\""))
        // One that a later Mac adds is passed over.
        let later = try JSONDecoder().decode(MacInfo.self, from: Data(#"{"name":"Mac","language":"vi-VN","addresses":[],"pictures":true,"control":true,"locked":false,"can":["closer","dance"]}"#.utf8))
        XCTAssertTrue(later.can(.closer))
        XCTAssertFalse(later.can(.mic))
        XCTAssertEqual(LinkVersion.current, 3, "nobody is turned away for it")
    }

    func testEveryCommandSurvivesTheTrip() throws {
        let all: [PhoneCommand] = [
            .pair(version: 2, code: "c", name: "iPhone", key: "k", sig: "s"), .auth(version: 2, phone: "p", sig: "s"), .start(task: "Mở Mail"), .correct(text: "Mở Lịch"), .say(text: "nhanh lên"), .stop, .resume, .undo(id: "d1"),
            .hold(id: "h", go: true), .hold(id: "h", go: false), .listening(on: true), .decodes(video: true), .voiceStart(turn: 4_000_000_000), .voiceEnd(turn: 1, chunks: 6000), .voiceDrop(turn: 1),
            .view(.none), .view(.live), .closer(Area(x: 0.25, y: 0.5, w: 0.4, h: 0.5)), .closer(nil), .mic(.headphones), .again(now: false), .again(now: true), .seen(frame: 9), .control(on: true), .move(x: 0, y: 1), .click(.right, count: 1, x: 0.25, y: 0.5, mods: [.shift, .command]), .click(.left, count: 2, x: 0.25, y: 0.5, mods: []),
            .grab(x: 0.1, y: 0.2), .drop(x: 0.1, y: 0.2), .scroll(dx: -0.5, dy: 1), .key(Key("c")!, mods: [.command]), .key(Key("escape")!, mods: []), .key(Key("home")!, mods: [.shift]), .key(Key("pagedown")!, mods: []), .type(text: "Chào chị Lan"),
            .history, .run(id: "r"), .thumb(id: "r"), .recipes, .recipe(name: "a"), .saveRecipe(id: "d1"), .ping,
        ]
        for c in all { XCTAssertEqual(try PhoneCommand(json: c.json()), c) }
    }

    func testOnlyTheAllowListGetsThrough() {
        for bad in [
            #"{"cmd":"start","task":"x","key":"SECRET"}"#, #"{"cmd":"start","task":"x","bypass":true}"#, #"{"cmd":"start","task":"x","hands_free":false}"#, #"{"cmd":"start","task":"x","mcp_servers":{}}"#,
            #"{"cmd":"start","task":"x","planner_url":"http://evil"}"#, #"{"cmd":"start"}"#, #"{"cmd":"start","task":""}"#, #"{"cmd":"start","task":5}"#,
            #"{"cmd":"prewarm","task":"x"}"#, #"{"cmd":"settings"}"#, #"{"cmd":"quit"}"#, #"{"cmd":"own_rects","rects":[]}"#, #"{"cmd":"voice_start","turn":1,"key":"k"}"#,
            #"{"cmd":"hold","go":true}"#, #"{"cmd":"hold","id":"h","go":1}"#, #"{"cmd":"voice_start","turn":true}"#, #"{"cmd":"voice_start","turn":-1}"#,
            #"{"cmd":"stop","now":true}"#, #"{"task":"x"}"#, "[]", "hello", "",
            #"{"cmd":"move","x":1.1,"y":0}"#, #"{"cmd":"move","x":-0.1,"y":0}"#, #"{"cmd":"move","x":0}"#, #"{"cmd":"scroll","dx":0,"dy":99}"#,
            #"{"cmd":"click","button":"middle","count":1,"x":0,"y":0,"mods":[]}"#, #"{"cmd":"click","button":"left","count":3,"x":0,"y":0,"mods":[]}"#, #"{"cmd":"click","button":"left","count":1,"x":0,"y":0,"mods":["fn"]}"#,
            #"{"cmd":"key","key":"power","mods":[]}"#, #"{"cmd":"key","key":"","mods":[]}"#, #"{"cmd":"key","key":"é","mods":[]}"#, #"{"cmd":"view","size":"huge"}"#,
            #"{"cmd":"closer","x":0,"y":0,"w":0.05,"h":0.5}"#, #"{"cmd":"closer","x":0.8,"y":0,"w":0.5,"h":0.5}"#, #"{"cmd":"closer","x":0,"y":0,"w":0.5}"#, #"{"cmd":"closer","x":0,"y":0,"w":0.5,"h":0.5,"app":"Mail"}"#,
            #"{"cmd":"mic","kind":"Tim's AirPods"}"#, #"{"cmd":"mic"}"#, #"{"cmd":"again"}"#, #"{"cmd":"again","now":1}"#,
        ] { XCTAssertThrowsError(try PhoneCommand(json: Data(bad.utf8)), bad) }
        XCTAssertThrowsError(try PhoneCommand(json: PhoneCommand.start(task: String(repeating: "x", count: 4001)).json()))
        XCTAssertNoThrow(try PhoneCommand(json: PhoneCommand.start(task: String(repeating: "x", count: 4000)).json()))
    }
}

final class FramingTests: XCTestCase {
    private let packets: [Packet] = [
        .json(Data("{}".utf8)), .frame(seq: 0xDEADBEEF, sentAt: 1_797_641_086_543, jpeg: Data([1, 2, 3])),
        .mic(turn: 1, seq: 2, pcm: Data(count: 1600)), .voice(utterance: 3, seq: 4, pcm: Data()),
        .video(seq: 7, sentAt: 8, VideoFrame(sets: [Data([1, 2]), Data([3])], data: Data([4, 5, 6]))), .video(seq: 8, sentAt: 9, VideoFrame(sets: [], data: Data([7]))),
        .part(seq: 9, sentAt: 10, Area(x: 0.1, y: 0.2, w: 0.4, h: 0.4), jpeg: Data([8, 9])),
    ]

    func testPacketsSurviveAnyCut() throws {
        let stream = packets.map { $0.encoded() }.reduce(Data(), +)
        for size in [1, 3, 7, 1000, stream.count] {
            var r = PacketReader(limit: 1 << 20), got: [Packet] = [], i = 0
            while i < stream.count {
                r.add(stream[i..<min(i + size, stream.count)])
                i += size
                while let p = try r.next() { got.append(p) }
            }
            XCTAssertEqual(got, packets, "cut in \(size)")
        }
    }

    func testBadPacketsAreRefused() {
        func read(_ bytes: [UInt8], limit: Int = 100) throws -> Packet? { var r = PacketReader(limit: limit); r.add(Data(bytes)); return try r.next() }
        XCTAssertThrowsError(try read([0, 0, 0, 0]))
        // Refused by its length alone, before the body is kept.
        XCTAssertThrowsError(try read([0, 0, 0, 101]))
        XCTAssertThrowsError(try read([0xFF, 0xFF, 0xFF, 0xFF]))
        XCTAssertThrowsError(try read([0, 0, 0, 1, 9]))
        let head = [5] + [UInt8](repeating: 0, count: 12)
        XCTAssertNotNil(try read([0, 0, 0, 15] + head + [0, 1]))
        XCTAssertThrowsError(try read([0, 0, 0, 14] + head + [0]), "video without a picture")
        XCTAssertThrowsError(try read([0, 0, 0, 17] + head + [1, 0xFF, 0xFF, 1]), "a part longer than the packet")
        XCTAssertThrowsError(try read([0, 0, 0, 15] + head + [9, 1]), "too many parts")
        XCTAssertThrowsError(try read([0, 0, 0, 3, 3, 0, 0]))
        XCTAssertNil(try read([0, 0]))
    }
}

final class PairingTests: XCTestCase {
    private let link = PairingLink(mac: "Mac của Ánh & co", addresses: [.init(host: "192.168.1.5", port: 47600), .init(host: "100.80.1.2", port: 47600)], fingerprint: Data(0..<32), code: "ab-_9")

    func testLinkSurvivesTheTripAndKeepsSecretsInTheFragment() throws {
        XCTAssertEqual(try PairingLink(link.url.absoluteString), link)
        XCTAssertEqual(try PairingLink("  \(link.url.absoluteString)\n"), link)
        XCTAssertNil(link.url.query)
        XCTAssertEqual(link.url.absoluteString.components(separatedBy: "#")[0], "oxidive://pair")
    }

    func testBadLinksAreRefused() {
        let good = link.url.absoluteString
        for bad in [
            "", "https://pair#v=1", good.replacingOccurrences(of: "oxidive:", with: "https:"), good.replacingOccurrences(of: "#", with: "?"), good.replacingOccurrences(of: "v=1", with: "v=2"),
            good.replacingOccurrences(of: "&c=ab-_9", with: ""), good + "&c=other", good.replacingOccurrences(of: "&f=", with: "&f=AA"), good.replacingOccurrences(of: ":47600", with: ""),
        ] { XCTAssertThrowsError(try PairingLink(bad), bad) }
    }

    func testDigitsBelongToOnePairing() {
        let fp = Data(0..<32), a = pairingDigits(nonce: "n", fingerprint: fp, phoneKey: "k")
        XCTAssertNotNil(a.range(of: #"^\d{3} \d{3}$"#, options: .regularExpression))
        XCTAssertEqual(a, pairingDigits(nonce: "n", fingerprint: fp, phoneKey: "k"))
        XCTAssertNotEqual(a, pairingDigits(nonce: "m", fingerprint: fp, phoneKey: "k"))
        XCTAssertNotEqual(a, pairingDigits(nonce: "n", fingerprint: fp, phoneKey: "l"))
    }

    func testSignatureFitsOneConnectionOneMacOnePhone() {
        let k = PhoneKey(), fp = Data(0..<32)
        let sig = k.sign(nonce: "n1", fingerprint: fp, subject: "p1")
        func ok(_ nonce: String = "n1", _ f: Data? = nil, _ s: String = "p1", key: Data? = nil) -> Bool {
            PhoneKey.check(sig: sig, publicKey: key ?? k.publicKey, nonce: nonce, fingerprint: f ?? fp, subject: s)
        }
        XCTAssertTrue(ok())
        XCTAssertFalse(ok("n2"))
        XCTAssertFalse(ok("n1", Data(1..<33)))
        XCTAssertFalse(ok("n1", nil, "p2"))
        XCTAssertFalse(ok(key: PhoneKey().publicKey))
        XCTAssertFalse(PhoneKey.check(sig: "junk", publicKey: k.publicKey, nonce: "n1", fingerprint: fp, subject: "p1"))
    }

    /// What a hostile phone may put into the place it wants to see closely.
    func testNoCloserPlaceOutsideTheScreen() {
        let bad = ["\"x\":-0.1,\"y\":0,\"w\":0.5,\"h\":0.5", "\"x\":0,\"y\":0,\"w\":1e308,\"h\":0.5", "\"x\":0,\"y\":0,\"w\":1e-300,\"h\":1e-300", "\"x\":0,\"y\":0,\"w\":0,\"h\":0",
                   "\"x\":0,\"y\":0,\"w\":-0.5,\"h\":-0.5", "\"x\":0.9,\"y\":0,\"w\":0.5,\"h\":0.5", "\"x\":0,\"y\":0.6,\"w\":0.5,\"h\":0.5", "\"x\":NaN,\"y\":0,\"w\":0.5,\"h\":0.5",
                   "\"x\":1e999,\"y\":0,\"w\":0.5,\"h\":0.5", "\"x\":\"0\",\"y\":0,\"w\":0.5,\"h\":0.5", "\"x\":true,\"y\":0,\"w\":0.5,\"h\":0.5", "\"x\":null,\"y\":0,\"w\":0.5,\"h\":0.5",
                   "\"x\":0,\"y\":0,\"w\":0.5", "\"x\":0,\"y\":0,\"w\":0.5,\"h\":0.5,\"z\":1", "\"x\":0,\"y\":0,\"w\":0.0999,\"h\":0.5"]
        for b in bad { XCTAssertThrowsError(try PhoneCommand(json: Data("{\"cmd\":\"closer\",\(b)}".utf8)), b) }
        XCTAssertNoThrow(try PhoneCommand(json: Data("{\"cmd\":\"closer\",\"x\":0.9,\"y\":0.9,\"w\":0.1,\"h\":0.1}".utf8)))
    }
}
