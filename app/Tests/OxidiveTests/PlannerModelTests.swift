import XCTest
@testable import Oxidive

@MainActor
final class PlannerModelTests: XCTestCase {
    private let sonnet: [String: Any] = ["ev": "planner", "model": "claude-sonnet-5-6", "name": "Claude Sonnet 5.6", "via": "Claude Code"]
    private let live: [String: Any] = ["ev": "planner", "model": "gemini-3.8-live", "name": "gemini-3.8-live", "via": ""]

    func testTheResultNamesTheModelsThatPlanned() {
        UserDefaults.standard.set("en", forKey: "uiLanguage")
        defer { UserDefaults.standard.removeObject(forKey: "uiLanguage") }
        let s = Store()
        s.beginTask("x")
        s.apply(live)
        s.apply(sonnet)
        s.apply(sonnet)
        XCTAssertEqual(s.planners.map(\.full), ["gemini-3.8-live", "Claude Code · claude-sonnet-5-6"])
        s.apply(["ev": "done", "outcome": "done", "summary": "ok", "looks": 1, "actions": 0, "secs": 2.0])
        let line = ReceiptCard(receipt: s.receipt!, undo: {}, details: {}, dismiss: {}).caption
        XCTAssertEqual(line, "1 looks · 0 actions · 2.0 s · gemini-3.8-live → Claude Sonnet 5.6")
        s.beginTask("y")
        XCTAssertTrue(s.planners.isEmpty)
    }

    func testSettingsSayWhatAChoiceRuns() {
        let list = [
            ModelField.Offered(id: "sonnet", name: "Claude Sonnet 5.6", exact: "claude-sonnet-5-6", isDefault: true),
            ModelField.Offered(id: "opus", name: "Claude Opus 5.6", exact: "claude-opus-5-6", isDefault: false),
            ModelField.Offered(id: "old", name: "Old (latest)", exact: "", isDefault: false),
        ]
        XCTAssertEqual(ModelField.runs("", list), "Claude Sonnet 5.6 (claude-sonnet-5-6)")
        XCTAssertEqual(ModelField.runs("opus", list), "Claude Opus 5.6 (claude-opus-5-6)")
        XCTAssertEqual(ModelField.runs("claude-opus-5-6", list), "Claude Opus 5.6 (claude-opus-5-6)")
        XCTAssertNil(ModelField.runs("old", list))
        XCTAssertNil(ModelField.runs("typed-by-hand", list))
    }
}
