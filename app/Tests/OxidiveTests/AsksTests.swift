import XCTest
@testable import Oxidive

/// Words of a quiet voice: requests go to the planner, talk stays here.
final class AsksTests: XCTestCase {
    static let requests = [
        "cuộn xuống", "Cuộn xuống cuối trang", "tìm chữ bảo hành", "mở ghi chú và viết danh sách mua sắm gồm trứng, sữa và bánh mì", "bạn mở giúp tôi trang báo điện tử hôm nay với nhé",
        "hoàn tác", "dừng lại", "gửi thư này đi", "ngày mai trời có mưa hay không vậy bạn, xem giúp tôi", "Oxidive ơi cho tôi hỏi hôm nay là ngày bao nhiêu âm lịch vậy",
        "scroll down", "open notes and write a shopping list with eggs, milk and bread", "could you please reply to the last email from the bank and say thanks",
    ]
    static let news = [
        "Xin chào quý vị. Chiều nay hội đồng thành phố đã thông qua kế hoạch sửa cây cầu cũ.", "Về thể thao, đội chủ nhà thắng ba bàn trong trận đấu tối qua trên sân nhà.",
        "Theo dự báo, miền Bắc nhiều mây, vùng ven biển có mưa rải rác vào sáng mai.", "Bộ Y tế cho biết số ca mắc cúm giảm trong tuần qua ở nhiều tỉnh thành.",
        "Good evening. The city council voted on Tuesday to rebuild the old bridge.", "In sport, the home team won by three goals in front of a full stadium.",
        "She told me yesterday that her brother would arrive with the children on Sunday.", "Tomorrow will be cloudy in the north, with some rain near the coast.",
    ]

    func testRequestsAreNeverTakenForTalk() { XCTAssertEqual(Self.requests.filter(Asks.isTalk), []) }

    func testNewsIsTalk() { XCTAssertEqual(Self.news.filter { !Asks.isTalk($0) }, []) }

    func testFewWordsAreNotJudged() { XCTAssertFalse(Asks.isTalk("chứ bảo hành")); XCTAssertFalse(Asks.asks("chứ bảo hành")) }

    /// 50 ms steps: `level` for `seconds`, all of it speech.
    private func play(_ s: inout SpeechTurns, _ t: inout Double, _ level: Float, _ seconds: Double) -> Int {
        var begins = 0
        for _ in 0..<Int(seconds * 20) {
            if s.hear(level, at: t, speech: level > 0.01 ? 0.9 : 0.1, open: s.inTurn) == .begin { begins += 1 }
            t += 0.05
        }
        return begins
    }

    func testATelevisionIsRememberedAndANearVoiceIsNot() {
        var s = SpeechTurns(), t = 100.0
        _ = play(&s, &t, 0.002, 2)
        XCTAssertEqual(play(&s, &t, 0.07, 9), 1)
        XCTAssertTrue(s.faintTurn)
        s.wasTalk(at: t)
        XCTAssertEqual(play(&s, &t, 0.002, 2), 0)
        XCTAssertEqual(play(&s, &t, 0.07, 30), 0, "the television goes on")
        XCTAssertEqual(play(&s, &t, 0.4, 1), 1, "somebody near speaks over it")
        XCTAssertFalse(s.faintTurn)
        var q = SpeechTurns(), u = 100.0
        _ = play(&q, &u, 0.07, 3)
        q.wasTalk(at: u)
        _ = play(&q, &u, 0.002, 65)
        XCTAssertEqual(play(&q, &u, 0.07, 1) + play(&q, &u, 0.002, 1), 1, "a minute of quiet later it is heard again")
    }
}
