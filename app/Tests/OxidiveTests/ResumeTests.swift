import XCTest
@testable import Oxidive

/// Words that send a paused task on, and words that must not.
final class ResumeTests: XCTestCase {
    static let on = [
        "tiếp tục", "Tiếp tục.", "tiếp tục đi", "Tiếp tục nhé!", "tiếp đi", "làm tiếp", "làm tiếp đi", "chạy tiếp đi", "ok tiếp tục", "rồi, tiếp tục đi", "thôi tiếp tục đi", "tiep tuc", "hãy tiếp tục", "Oxidive ơi, tiếp tục nhé",
        "resume", "Resume.", "continue", "Continue, please.", "go on", "keep going", "okay continue", "chơi tiếp đi", "keep playing", "carry on", "go ahead", "you can continue now",
    ]
    static let not = [
        "đừng tiếp tục", "khoan tiếp tục", "chưa tiếp tục", "tiếp tục viết báo cáo", "bấm nút Tiếp tục", "tiếp theo", "tiếp tục chờ", "ván nữa", "cuộn tiếp", "chơi lại", "again", "dừng lại", "thôi", "dùng Safari nhé", "chọn cái rẻ hơn",
        "don't continue", "do not resume", "click Continue", "continue with Safari", "go back", "stop", "wait", "my resume is on the desktop", "next",
    ]

    func testAPausedTaskGoesOn() {
        // What 0.12.26 did: the one word "resume".
        let before = Self.on.filter { $0.lowercased().trimmingCharacters(in: .whitespacesAndNewlines.union(.punctuationCharacters)) == "resume" }
        let now = Self.on.filter { AppDelegate.duringTask($0, paused: true, hold: nil) == "resume" }
        print("resume: before \(before.count)/\(Self.on.count), now \(now.count)/\(Self.on.count)")
        XCTAssertEqual(now, Self.on)
        XCTAssertEqual(Self.not.filter { AppDelegate.duringTask($0, paused: true, hold: nil) == "resume" }, [])
    }

    func testWhatElseIsSaidKeepsItsMeaning() {
        XCTAssertEqual(AppDelegate.duringTask("đừng tiếp tục", paused: true, hold: nil), "stop")
        XCTAssertEqual(AppDelegate.duringTask("chọn cái rẻ hơn", paused: true, hold: nil), "say")
        XCTAssertEqual(AppDelegate.duringTask("tiếp tục", paused: false, hold: nil), "say", "nothing waits")
        XCTAssertEqual(AppDelegate.duringTask("Pause.", paused: false, hold: nil), "pause")
        XCTAssertEqual(AppDelegate.duringTask("cancel", paused: false, hold: nil), "stop")
        XCTAssertEqual(AppDelegate.duringTask("cancel", paused: false, hold: "confirm"), "cancel")
    }

    func testItApprovesNothing() {
        for kind in ["confirm", "confirm_unchecked"] {
            for t in Self.on where !t.lowercased().hasPrefix("resume") {
                XCTAssertEqual(AppDelegate.duringTask(t, paused: true, hold: kind), "say", "\(kind) \(t)")
            }
        }
        XCTAssertEqual(AppDelegate.duringTask("tiếp tục", paused: false, hold: "needs_you"), "go", "the button there says Tiếp tục")
    }
}
