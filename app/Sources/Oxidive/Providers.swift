import Foundation

/// Who plans each step. Gemini Live keeps a live session; the others are
/// OpenAI-compatible chat APIs, cloud or on this Mac.
struct Provider: Identifiable, Hashable {
    let id: String
    let title: String
    let url: String
    let defaultModel: String
    /// No key of Oxidive's: a model on this Mac, or Claude Code / Codex
    /// signed in to the user's own plan.
    var local: Bool { url.contains("://localhost") || url.contains("://127.0.0.1") || cli }
    var cli: Bool { url.hasPrefix("cli:") }

    static let all: [Provider] = [
        Provider(id: "gemini", title: "Gemini Live (fastest)", url: "", defaultModel: "gemini-3.8-live"),
        Provider(id: "claude-code", title: "Claude Code (your Claude plan)", url: "cli:claude", defaultModel: "sonnet"),
        Provider(id: "codex", title: "Codex (your ChatGPT plan)", url: "cli:codex", defaultModel: ""),
        Provider(id: "openai", title: "OpenAI", url: "https://api.openai.com/v1", defaultModel: "gpt-5.4-mini"),
        Provider(id: "anthropic", title: "Anthropic", url: "https://api.anthropic.com/v1", defaultModel: "claude-haiku-5.5"),
        Provider(id: "openrouter", title: "OpenRouter (any model)", url: "https://openrouter.ai/api/v1", defaultModel: "anthropic/claude-haiku-5.5"),
        Provider(id: "gateway", title: "Vercel AI Gateway (any model)", url: "https://ai-gateway.vercel.sh/v1", defaultModel: "openai/gpt-5.4-nano"),
        Provider(id: "ollama", title: "Ollama on this Mac", url: "http://localhost:11434/v1", defaultModel: "qwen3-vl:4b"),
        Provider(id: "lmstudio", title: "LM Studio on this Mac", url: "http://localhost:1234/v1", defaultModel: ""),
        Provider(id: "custom", title: "Other OpenAI-compatible server", url: "", defaultModel: ""),
    ]

    static func by(_ id: String) -> Provider { all.first { $0.id == id } ?? all[0] }

    /// The chosen provider, model and address, from Settings.
    static var current: Provider { by(UserDefaults.standard.string(forKey: "provider") ?? "gemini") }
    static var model: String {
        let p = current
        let m = UserDefaults.standard.string(forKey: "model.\(p.id)") ?? ""
        return m.isEmpty ? (p.id == "gemini" ? Prefs.model : p.defaultModel) : m
    }
    static var url: String {
        let p = current
        if p.cli {
            let m = model
            return m.isEmpty ? p.url : "\(p.url):\(m)"
        }
        return p.id == "custom" ? (UserDefaults.standard.string(forKey: "customURL") ?? "") : p.url
    }
}

/// Whether Claude Code or Codex is installed and signed in on this Mac.
/// Only asks the CLI (`claude auth status`, `codex login status`): Oxidive
/// never reads their login files.
enum CLIStatus {
    static func binary(_ name: String) -> String? {
        let home = FileManager.default.homeDirectoryForCurrentUser.path
        return ["\(home)/.local/bin", "/opt/homebrew/bin", "/usr/local/bin", "\(home)/.npm-global/bin"]
            .map { "\($0)/\(name)" }
            .first { FileManager.default.isExecutableFile(atPath: $0) }
    }

    /// nil while unknown; the text to show otherwise.
    static func check(_ url: String, done: @escaping (Bool, String) -> Void) {
        let claude = url.hasPrefix("cli:claude")
        let name = claude ? "claude" : "codex"
        guard let bin = binary(name) else {
            done(false, claude ? L("Claude Code is not installed. Install it, then run `claude` in Terminal and sign in.") : L("Codex is not installed. Install it, then run `codex login` in Terminal."))
            return
        }
        DispatchQueue.global().async {
            let p = Process()
            p.executableURL = URL(fileURLWithPath: bin)
            p.arguments = claude ? ["auth", "status"] : ["login", "status"]
            p.currentDirectoryURL = FileManager.default.temporaryDirectory
            let out = Pipe()
            p.standardOutput = out
            p.standardError = out
            var text = ""
            if (try? p.run()) != nil {
                p.waitUntilExit()
                text = String(data: out.fileHandleForReading.readDataToEndOfFile(), encoding: .utf8) ?? ""
            }
            let ok = claude ? text.contains("\"loggedIn\": true") : text.lowercased().contains("logged in")
            let apiKey = claude && text.contains("\"apiKeySource\"") && !text.contains("\"apiKeySource\": \"none\"") && !text.contains("/login managed key")
            DispatchQueue.main.async {
                if !ok {
                    done(false, claude ? L("Claude Code is not signed in: run `claude` in Terminal and sign in.") : L("Codex is not signed in: run `codex login` in Terminal."))
                } else if apiKey {
                    done(false, L("Claude Code uses an API key here, not your Claude plan, so Oxidive will not use it."))
                } else {
                    done(true, claude ? L("Claude Code is signed in. Tasks use your Claude plan; each step takes a few seconds.") : L("Codex is signed in. Tasks use your ChatGPT plan; each step takes a few seconds."))
                }
            }
        }
    }
}

