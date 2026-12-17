import AppKit

// A write to the core's pipe after the core died raises SIGPIPE, which ends
// the app by default. Ignored, the write just fails and the core restarts.
signal(SIGPIPE, SIG_IGN)
Log.app("Oxidive \(Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") ?? "?") starting on macOS \(ProcessInfo.processInfo.operatingSystemVersionString)")

let app = NSApplication.shared
let delegate = AppDelegate()
app.delegate = delegate
app.run()
