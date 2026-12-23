import XCTest
@testable import Oxidive

// The fence around the Keychain, the microphone and the settings is built into
// debug builds only: a release build of the tests would run without it.
#if !DEBUG
#error("Run the tests as a debug build: swift test, without -c release")
#endif

final class FenceTests: XCTestCase {
    /// Tests run in the user's account: they must not get at what is in it.
    @MainActor
    func testTheKeychainAndTheMicrophoneAreOutOfReach() {
        var hit: [String] = []
        Fence.stopped = { hit.append($0) }
        defer { Fence.stopped = nil }
        XCTAssertNil(Keychain.read())
        XCTAssertFalse(Keychain.has("fence-test"))
        XCTAssertFalse(Keychain.save("x", account: "fence-test"))
        Keychain.delete("fence-test")
        MacListener.authorize()
        XCTAssertEqual(hit, ["Keychain", "Keychain", "Keychain", "Keychain", "speech recognizer"])
    }

    /// Settings written here go to the test runner's own file.
    func testTheAppsSettingsAreOutOfReach() {
        XCTAssertNotEqual(Bundle.main.bundleIdentifier, "dev.nhtera.oxidive")
    }
}
