import Foundation

/// Unit tests run in the user's own account. What belongs to that account (the
/// Keychain, the microphone, the screen, macOS's permission prompts) is out of
/// their reach: a test that gets there ends with an error instead.
enum Fence {
    #if DEBUG
    static let testing = NSClassFromString("XCTestCase") != nil
    /// Set by the test of this fence, to see what it stops.
    static var stopped: ((String) -> Void)?
    #endif

    /// Whether the real thing may be used. Always true outside a test.
    @discardableResult
    static func open(_ what: String) -> Bool {
        #if DEBUG
        guard testing else { return true }
        guard let stopped else { fatalError("a test reached the real \(what)") }
        stopped(what)
        return false
        #else
        return true
        #endif
    }
}
