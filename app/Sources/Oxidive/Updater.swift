import AppKit
import Foundation

/// Keeps Oxidive up to date from GitHub Releases (nhtera/oxidive).
///
/// Checks a minute after launch and every 6 hours. A newer release is
/// downloaded, its SHA-256 checked against the published one, its signature
/// checked to come from the same developer team as this app and to be
/// notarised, and then it replaces this copy of Oxidive and relaunches,
/// but never while a task runs. Settings can turn installing off; the menu
/// then offers the update instead.
final class Updater {
    static let repo = "nhtera/oxidive"
    /// A newer version is ready to install (shown in the menu).
    private(set) var available: String?
    var onChange: (() -> Void)?
    /// True while a task runs: installing waits.
    var busy: () -> Bool = { false }
    private var timer: Timer?
    /// No cache: an old answer about releases (or an old file) must never
    /// hide a new version.
    private let session: URLSession = {
        let c = URLSessionConfiguration.ephemeral
        c.requestCachePolicy = .reloadIgnoringLocalAndRemoteCacheData
        c.urlCache = nil
        return URLSession(configuration: c)
    }()
    private var staged: URL?

    static var beta: Bool { UserDefaults.standard.string(forKey: "updateChannel") == "beta" }

    static var current: String { Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "0" }

    func start() {
        // A dev build run beside the installed app (a bench, a recorded race)
        // must stay the build it is: an update would replace it mid-run.
        if ProcessInfo.processInfo.environment["OXIDIVE_NO_UPDATE"] == "1" { return }
        DispatchQueue.main.asyncAfter(deadline: .now() + 60) { [weak self] in self?.check() }
        timer = Timer.scheduledTimer(withTimeInterval: 6 * 3600, repeats: true) { [weak self] _ in self?.check() }
    }

    /// Ask GitHub for the newest release (betas included).
    func check(manual: Bool = false) {
        guard let url = URL(string: "https://api.github.com/repos/\(Updater.repo)/releases?per_page=20") else { return }
        var req = URLRequest(url: url, cachePolicy: .reloadIgnoringLocalAndRemoteCacheData, timeoutInterval: 20)
        req.setValue("application/vnd.github+json", forHTTPHeaderField: "Accept")
        session.dataTask(with: req) { [weak self] data, _, _ in
            guard let self, let data,
                  let list = try? JSONSerialization.jsonObject(with: data) as? [[String: Any]],
                  // Stable takes full releases only; Beta also takes the
                  // pre-releases.
                  let rel = list.first(where: { ($0["draft"] as? Bool) != true && (Updater.beta || ($0["prerelease"] as? Bool) != true) }),
                  let tag = rel["tag_name"] as? String else { return }
            let version = tag.hasPrefix("v") ? String(tag.dropFirst()) : tag
            guard Updater.newer(version, than: Updater.current) else {
                if manual { DispatchQueue.main.async { self.alert("Oxidive \(Updater.current) is the latest version.") } }
                return
            }
            let assets = rel["assets"] as? [[String: Any]] ?? []
            let url = { (suffix: String) in assets.first { ($0["name"] as? String)?.hasSuffix(suffix) == true }?["browser_download_url"] as? String }
            guard let zip = url(".zip").flatMap(URL.init(string:)), let sum = url(".zip.sha256").flatMap(URL.init(string:)) else { return }
            self.download(version: version, zip: zip, sum: sum, manual: manual)
        }.resume()
    }

    /// Compare dotted versions numerically: 0.10.0 is newer than 0.9.1.
    static func newer(_ a: String, than b: String) -> Bool {
        let x = a.split(separator: ".").map { Int($0) ?? 0 }, y = b.split(separator: ".").map { Int($0) ?? 0 }
        for i in 0..<max(x.count, y.count) {
            let (p, q) = (i < x.count ? x[i] : 0, i < y.count ? y[i] : 0)
            if p != q { return p > q }
        }
        return false
    }

    private func download(version: String, zip: URL, sum: URL, manual: Bool) {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("oxidive-update-\(version)")
        try? FileManager.default.removeItem(at: dir)
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        let group = DispatchGroup()
        var zipFile: URL?, expected: String?
        group.enter()
        session.downloadTask(with: zip) { tmp, _, _ in
            if let tmp {
                let to = dir.appendingPathComponent("Oxidive.zip")
                try? FileManager.default.moveItem(at: tmp, to: to)
                zipFile = to
            }
            group.leave()
        }.resume()
        group.enter()
        session.dataTask(with: sum) { data, _, _ in
            expected = data.flatMap { String(data: $0, encoding: .utf8) }?.split(whereSeparator: { $0 == " " || $0 == "\n" }).first.map { String($0).lowercased() }
            group.leave()
        }.resume()
        group.notify(queue: .global()) { [weak self] in
            guard let self, let zipFile, let expected, !expected.isEmpty,
                  Updater.sha256(zipFile) == expected,
                  Updater.run("/usr/bin/ditto", ["-x", "-k", zipFile.path, dir.path]) == 0 else { return }
            let app = dir.appendingPathComponent("Oxidive.app")
            guard Updater.trusted(app) else { return }
            DispatchQueue.main.async {
                self.staged = app
                self.available = version
                self.onChange?()
                if manual || UserDefaults.standard.bool(forKey: "autoUpdate") { self.installWhenIdle() }
            }
        }
    }

    /// The new app must be signed by the same team as this one and pass
    /// Gatekeeper (Developer ID, notarised).
    static func trusted(_ app: URL) -> Bool {
        guard run("/usr/bin/codesign", ["--verify", "--deep", "--strict", app.path]) == 0,
              run("/usr/sbin/spctl", ["--assess", "--type", "execute", app.path]) == 0 else { return false }
        let mine = teamID(Bundle.main.bundleURL), theirs = teamID(app)
        return mine != nil && mine == theirs
    }

    private static func teamID(_ app: URL) -> String? {
        let p = Process()
        p.executableURL = URL(fileURLWithPath: "/usr/bin/codesign")
        p.arguments = ["-dv", app.path]
        let err = Pipe()
        p.standardError = err
        p.standardOutput = Pipe()
        try? p.run()
        p.waitUntilExit()
        let text = String(data: err.fileHandleForReading.readDataToEndOfFile(), encoding: .utf8) ?? ""
        let id = text.split(separator: "\n").first { $0.hasPrefix("TeamIdentifier=") }.map { String($0.dropFirst("TeamIdentifier=".count)) }
        return id == "not set" ? nil : id
    }

    /// Install as soon as no task runs (checked every 30 s).
    func installWhenIdle() {
        guard let staged else { return }
        if busy() {
            DispatchQueue.main.asyncAfter(deadline: .now() + 30) { [weak self] in self?.installWhenIdle() }
            return
        }
        let target = Bundle.main.bundleURL
        // Replace the bundle in place (a running app may be replaced on
        // macOS), then relaunch the new copy once this one has quit.
        let script = """
        sleep 1
        /usr/bin/ditto "\(staged.path)" "\(target.path).new" && rm -rf "\(target.path)" && mv "\(target.path).new" "\(target.path)" && open "\(target.path)"
        """
        let p = Process()
        p.executableURL = URL(fileURLWithPath: "/bin/sh")
        p.arguments = ["-c", script]
        try? p.run()
        NSApp.terminate(nil)
    }

    static func sha256(_ file: URL) -> String? {
        let p = Process()
        p.executableURL = URL(fileURLWithPath: "/usr/bin/shasum")
        p.arguments = ["-a", "256", file.path]
        let out = Pipe()
        p.standardOutput = out
        try? p.run()
        p.waitUntilExit()
        return String(data: out.fileHandleForReading.readDataToEndOfFile(), encoding: .utf8)?.split(separator: " ").first.map { String($0).lowercased() }
    }

    @discardableResult
    static func run(_ tool: String, _ args: [String]) -> Int32 {
        let p = Process()
        p.executableURL = URL(fileURLWithPath: tool)
        p.arguments = args
        p.standardOutput = Pipe()
        p.standardError = Pipe()
        guard (try? p.run()) != nil else { return -1 }
        p.waitUntilExit()
        return p.terminationStatus
    }

    private func alert(_ text: String) {
        let a = NSAlert()
        a.messageText = text
        a.runModal()
    }
}
