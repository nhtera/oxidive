import AppKit
import SwiftUI

/// One-click install of the local pointing model: runs the bundled
/// install-pointer.sh and shows its steps. On success the command is saved
/// to the "pointerCmd" setting, which the core uses from the next task.
final class PointerInstaller: ObservableObject {
    static let shared = PointerInstaller()
    static let dir = FileManager.default.homeDirectoryForCurrentUser
        .appendingPathComponent("Library/Application Support/Oxidive/pointer")
    @Published var running = false
    @Published var step = ""
    @Published var error = ""

    var installed: Bool { !(UserDefaults.standard.string(forKey: "pointerCmd") ?? "").isEmpty }

    func install() {
        guard !running, let script = Bundle.main.url(forResource: "install-pointer", withExtension: "sh"),
              let pointer = Bundle.main.url(forResource: "pointer", withExtension: "py") else {
            error = "The installer is missing from this copy of Oxidive."
            return
        }
        running = true
        error = ""
        step = "Starting…"
        DispatchQueue.global().async {
            let p = Process()
            p.executableURL = URL(fileURLWithPath: "/bin/bash")
            p.arguments = [script.path, pointer.path]
            let out = Pipe()
            p.standardOutput = out
            p.standardError = Pipe()
            var cmd = ""
            var lastError = ""
            out.fileHandleForReading.readabilityHandler = { [weak self] h in
                let text = String(data: h.availableData, encoding: .utf8) ?? ""
                for line in text.split(separator: "\n") {
                    if line.hasPrefix("STEP ") { DispatchQueue.main.async { self?.step = String(line.dropFirst(5)) } }
                    if line.hasPrefix("CMD ") { cmd = String(line.dropFirst(4)) }
                    if line.hasPrefix("ERROR ") { lastError = String(line.dropFirst(6)) }
                }
            }
            try? p.run()
            p.waitUntilExit()
            out.fileHandleForReading.readabilityHandler = nil
            DispatchQueue.main.async {
                self.running = false
                if p.terminationStatus == 0, !cmd.isEmpty {
                    UserDefaults.standard.set(cmd, forKey: "pointerCmd")
                    self.step = "Installed. Used when a control has no name."
                } else {
                    self.step = ""
                    self.error = lastError.isEmpty ? "Install failed. Check the internet connection and try again." : lastError
                }
                self.objectWillChange.send()
            }
        }
    }

    func remove() {
        UserDefaults.standard.set("", forKey: "pointerCmd")
        try? FileManager.default.removeItem(at: Self.dir)
        step = ""
        objectWillChange.send()
    }
}

/// The Settings row: one button to install, a line of progress, one to remove.
struct PointerSetupRow: View {
    @ObservedObject var installer = PointerInstaller.shared
    @AppStorage("pointerCmd") private var pointerCmd = ""

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack {
                VStack(alignment: .leading, spacing: 2) {
                    Text(L("Local pointing model"))
                    Text(L("Finds controls that have no name (games, canvases, unlabeled icons). Runs on this Mac. About 1.7 GB of disk."))
                        .font(.caption).foregroundStyle(.secondary)
                }
                Spacer()
                if installer.running {
                    ProgressView().controlSize(.small)
                } else if pointerCmd.isEmpty {
                    Button(L("Download and turn on"), action: installer.install)
                } else {
                    Label(L("On"), systemImage: "checkmark.circle.fill").foregroundStyle(Theme.teal)
                    Button(L("Remove"), action: installer.remove)
                }
            }
            if installer.running || !installer.step.isEmpty {
                Text(installer.step).font(.caption).foregroundStyle(.secondary)
            }
            if !installer.error.isEmpty {
                Text(installer.error).font(.caption).foregroundStyle(Theme.amber)
            }
        }
    }
}
