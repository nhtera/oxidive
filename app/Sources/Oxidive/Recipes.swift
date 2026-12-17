import AppKit

/// Recipes: a task that went well, saved under a name. Running one repeats
/// its recorded steps without the model, finding each control again by name;
/// if the screen differs, Gemini Live takes over from there. Each recipe is a
/// file in ~/Library/Application Support/Oxidive/recipes named after it, so
/// Finder renames and deletes them.
enum Recipes {
    static let dir = FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent("Library/Application Support/Oxidive/recipes")

    struct Recipe {
        let name: String
        let path: String
    }

    static func all() -> [Recipe] {
        let files = ((try? FileManager.default.contentsOfDirectory(atPath: dir.path)) ?? []).filter { $0.hasSuffix(".jsonl") }.sorted()
        return files.map { Recipe(name: String($0.dropLast(6)), path: dir.appendingPathComponent($0).path) }
    }

    /// The recipe a typed task names, if any: its name, ignoring case and
    /// a trailing full stop.
    static func match(_ text: String) -> Recipe? {
        let t = norm(text)
        return all().first { norm($0.name) == t }
    }

    @discardableResult
    static func save(name: String, run: String) -> Bool {
        let clean = name.replacingOccurrences(of: "/", with: "-").replacingOccurrences(of: ":", with: "-").trimmingCharacters(in: .whitespacesAndNewlines)
        guard !clean.isEmpty else { return false }
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        let to = dir.appendingPathComponent(clean + ".jsonl")
        try? FileManager.default.removeItem(at: to)
        return (try? FileManager.default.copyItem(atPath: run, toPath: to.path)) != nil
    }

    private static func norm(_ s: String) -> String {
        var t = s.lowercased().trimmingCharacters(in: .whitespacesAndNewlines)
        while t.hasSuffix(".") { t.removeLast() }
        return t
    }
}
