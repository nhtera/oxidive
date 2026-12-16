import Foundation

/// Who plans each step. Gemini Live keeps a live session; the others are
/// OpenAI-compatible chat APIs, cloud or on this Mac.
struct Provider: Identifiable, Hashable {
    let id: String
    let title: String
    let url: String
    let defaultModel: String
    var local: Bool { url.contains("://localhost") || url.contains("://127.0.0.1") }

    static let all: [Provider] = [
        Provider(id: "gemini", title: "Gemini Live (fastest)", url: "", defaultModel: "gemini-3.8-live"),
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
        return p.id == "custom" ? (UserDefaults.standard.string(forKey: "customURL") ?? "") : p.url
    }
}
