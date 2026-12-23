import XCTest
@testable import Oxidive

final class SelfCommandTests: XCTestCase {
    /// Things people say to Oxidive itself, and what each one is.
    static let positives: [(String, SelfCommand)] = [
        ("ẩn đi", .hide), ("ẩn mình đi", .hide), ("Oxidive ơi, ẩn đi nhé", .hide), ("biến đi", .hide), ("tránh ra", .hide),
        ("hide yourself", .hide), ("go away", .hide), ("Hide.", .hide), ("ok hide yourself please", .hide), ("an di", .hide),
        ("hiện lên", .show), ("hiện ra đi", .show), ("show yourself", .show), ("come back", .show), ("xuất hiện đi", .show),
        ("im lặng", .quiet), ("im đi", .quiet), ("đừng nói nữa", .quiet), ("thôi nói đi", .quiet), ("be quiet", .quiet),
        ("mute", .quiet), ("shut up", .quiet), ("stop talking", .quiet), ("Im lặng nhé.", .quiet), ("tắt tiếng đi", .quiet),
        ("speak again", .talk), ("nói tiếp đi", .talk), ("bật tiếng lại", .talk), ("unmute", .talk), ("you can talk now", .talk),
        ("nói lại", .repeatReply), ("nói lại đi", .repeatReply), ("repeat that", .repeatReply), ("nhắc lại", .repeatReply), ("say that again", .repeatReply),
    ]

    /// Real tasks that share words with the commands: they go to the planner.
    static let negatives: [String] = [
        "ẩn file này đi", "tắt tiếng Spotify", "ẩn cửa sổ Finder", "im lặng chế độ không làm phiền", "ẩn thanh Dock",
        "hiện mật khẩu wifi", "hiện thanh menu", "show me the weather", "show desktop", "show hidden files",
        "hide the sidebar in Finder", "mute the video", "mute Slack notifications", "repeat the last email", "nói lại cho Lan biết",
        "tắt âm lượng", "dừng lại", "stop", "nói cho mình biết thời tiết", "mở Notes",
        "bật chế độ im lặng", "đọc lại email mới nhất", "hiện lịch hôm nay", "go away message in Slack", "quiet mode on",
    ]

    func testClassifier() {
        var tp = 0, wrongKind = 0, fn: [String] = [], fp: [String] = []
        for (text, want) in Self.positives {
            switch SelfCommand.classify(text) {
            case want?: tp += 1
            case nil: fn.append(text)
            case let got?: wrongKind += 1; fn.append("\(text) -> \(got)")
            }
        }
        for text in Self.negatives {
            if let got = SelfCommand.classify(text) { fp.append("\(text) -> \(got)") }
        }
        let precision = Double(tp) / Double(max(1, tp + fp.count + wrongKind))
        let recall = Double(tp) / Double(Self.positives.count)
        print("selfcmd: \(Self.positives.count) positives, \(Self.negatives.count) negatives; precision \(precision), recall \(recall); missed \(fn); false \(fp)")
        XCTAssertEqual(fp, [], "real tasks taken as self-commands")
        XCTAssertEqual(fn, [], "self-commands missed")
    }

    /// "Dừng" over Oxidive's own voice comes with a little of that voice.
    func testAStopAtTheEndOfItsOwnWords() {
        for t in ["Bài viết nó dừng", "Giới thiệu sản phẩm rừng", "sản phẩm dừng lại", "dừng", "the page has stop"] { XCTAssertTrue(AppDelegate.endsInStop(t), t) }
        for t in ["Bài viết nó mở Safari", "sản phẩm cuộn xuống", ""] { XCTAssertFalse(AppDelegate.endsInStop(t), t) }
    }

    /// What must stop a running task at once, however it is written down.
    func testWordsThatStop() {
        for t in ["stop", "Stop!", "STOP", "stop it now", "please stop", "Oxidive, stop", "no stop", "No, stop!", "hey stop stop", "stop right there", "stop that", "cancel", "cancel that", "abort", "enough", "that's enough",
                  "Don't! Stop!", "Don't, stop!", "Nova, please stop now!", "dừng", "Dừng lại.", "dừng ngay", "dừng lại đi", "dừng dừng", "không, dừng lại", "không dừng lại", "đừng, dừng lại", "thôi", "thôi đi", "ngừng", "huỷ", "hủy đi", "dung lai", "đừng làm nữa", "đừng tiếp tục", "dùng lại", "dùng", "dùng đi", "dùng lại đi", "dùng ngay", "dùng, dừng lại", "dừng Safari đi", "dung", "dung lai di", "dung ngay", "dung Safari di",
                  "dừng lại".decomposedStringWithCanonicalMapping] {
            XCTAssertTrue(AppDelegate.meansStop(t), t)
        }
    }

    /// Sentences with a stop word that ask for no stop.
    func testWordsThatOnlySoundLikeStop() {
        for t in ["Don't stop. Keep printing.", "don’t stop", "do not stop", "never stop", "Next stop, Central Park.", "the last stop", "find the bus stop", "đừng dừng lại", "đừng ngừng", "dùng Safari đi", "Dùng Chrome nhé.", "dùng cái này", "không dùng Safari", "hãy dùng trang kia",
                  "dùng Safari đi".decomposedStringWithCanonicalMapping, "", "keep going"] {
            XCTAssertFalse(AppDelegate.meansStop(t), t)
            XCTAssertEqual(AppDelegate.duringTask(t, paused: false, hold: nil), "say", t)
        }
    }

    /// Before: nothing is a self-command, so each goes to the planner, and
    /// while a task runs the stop words turn some into Stop instead.
    func testBeforeStopWordsMisroute() {
        let stopped = Self.positives.filter { AppDelegate.meansStop($0.0) }.map(\.0)
        print("before: \(stopped.count) of \(Self.positives.count) self-commands would stop the running task: \(stopped)")
        let negStopped = Self.negatives.filter { AppDelegate.meansStop($0) }
        print("before: negatives taken as stop: \(negStopped)")
    }

    /// Held out: written by a separate model that never saw the phrase
    /// table. Reported, not tuned against; only false positives fail.
    static let heldOutPositives: [(String, SelfCommand)] = [
        ("ẩn đi", .hide),
        ("Oxidive ẩn đi nhé", .hide),
        ("thu nhỏ thanh của bạn lại", .hide),
        ("an di em oi", .hide),
        ("biến mất đi", .hide),
        ("hide yourself", .hide),
        ("đừng hiện nữa", .hide),
        ("hide the bar please", .hide),
        ("hiện lên đi", .show),
        ("Oxidive ơi hiện ra", .show),
        ("hien len lai nao", .show),
        ("gọi bạn ra lại", .show),
        ("show yourself again", .show),
        ("bật thanh của em lên", .show),
        ("come back Oxidive", .show),
        ("ra đây nào em", .show),
        ("im đi", .quiet),
        ("đừng đọc to nữa", .quiet),
        ("khong can doc thanh tieng", .quiet),
        ("Oxidive im lặng đi", .quiet),
        ("tắt tiếng bạn đi", .quiet),
        ("be quiet", .quiet),
        ("stop talking please", .quiet),
        ("thôi đừng nói nữa nha", .quiet),
        ("đọc to lại đi", .talk),
        ("nói lại được rồi", .talk),
        ("bạn nói được rồi đó", .talk),
        ("noi lai di em", .talk),
        ("bật giọng đọc lên", .talk),
        ("you can speak again", .talk),
        ("Oxidive nói tiếp đi", .talk),
        ("start talking again", .talk),
        ("nói lại câu vừa rồi", .repeatReply),
        ("đọc lại đi", .repeatReply),
        ("noi lai cau do", .repeatReply),
        ("bạn vừa nói gì vậy", .repeatReply),
        ("Oxidive lặp lại giúp mình", .repeatReply),
        ("say that again", .repeatReply),
        ("repeat your last answer", .repeatReply),
        ("nhắc lại lần nữa đi em", .repeatReply),
    ]
    static let heldOutNegatives: [String] = [
        "ẩn thanh Dock đi",
        "ẩn file này",
        "ẩn cửa sổ Chrome",
        "hide Safari",
        "hide all windows",
        "hiện file ẩn trong Finder",
        "show hidden files",
        "hiện thanh menu",
        "show desktop",
        "hiện Dock lên",
        "tắt thông báo đi",
        "bật Do Not Disturb",
        "tắt tiếng video này",
        "mute Zoom",
        "im lặng chế độ Focus",
        "tắt tiếng máy tính",
        "giảm âm lượng xuống",
        "đọc to đoạn văn này",
        "đọc to file PDF",
        "đọc lại email này",
        "đọc lại tin nhắn Zalo",
        "nói lại với Minh",
        "lặp lại đoạn video",
        "repeat this track",
        "replay bài hát",
        "lặp lại bài này",
        "bật chế độ im lặng",
        "bật giọng đọc VoiceOver",
        "tắt VoiceOver đi",
        "dừng tác vụ này lại",
        "stop the download",
        "dừng video lại",
        "thu nhỏ cửa sổ Terminal",
        "minimize Slack",
        "hiện cửa sổ Finder",
        "show me the Downloads folder",
        "hide the sidebar",
        "ẩn thanh bookmark",
        "nói tiếng Anh dịch câu này",
        "dictate lại đoạn này",
    ]

    func testHeldOut() {
        var tp = 0, wrong: [String] = [], missed: [String] = [], fp: [String] = []
        for (text, want) in Self.heldOutPositives {
            switch SelfCommand.classify(text) {
            case want?: tp += 1
            case nil: missed.append(text)
            case let got?: wrong.append("\(text) -> \(got)")
            }
        }
        for text in Self.heldOutNegatives {
            if let got = SelfCommand.classify(text) { fp.append("\(text) -> \(got)") }
        }
        print("heldout: \(tp)/\(Self.heldOutPositives.count) right; wrong kind \(wrong); missed \(missed); false \(fp) of \(Self.heldOutNegatives.count)")
        XCTAssertEqual(fp, [], "real tasks taken as self-commands")
    }
}
