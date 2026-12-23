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
        let clean = file(name)
        guard !clean.isEmpty else { return false }
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        let to = dir.appendingPathComponent(clean + ".jsonl")
        // Written whole: when it fails, the one before is still there.
        guard let d = FileManager.default.contents(atPath: run) else { return false }
        return (try? d.write(to: to, options: .atomic)) != nil
    }

    private static func file(_ name: String) -> String {
        name.replacingOccurrences(of: "/", with: "-").replacingOccurrences(of: ":", with: "-").trimmingCharacters(in: .whitespacesAndNewlines)
    }

    /// A name that writes over no other recipe: "x", then "x 2".
    static func free(_ name: String, among taken: [String] = all().map(\.name)) -> String {
        let used = Set(taken.map { $0.lowercased() }), base = file(name)
        guard used.contains(base.lowercased()) else { return base }
        return (2...).lazy.map { "\(base) \($0)" }.first { !used.contains($0.lowercased()) }!
    }

    private static func norm(_ s: String) -> String {
        var t = s.lowercased().trimmingCharacters(in: .whitespacesAndNewlines)
        while t.hasSuffix(".") { t.removeLast() }
        return t
    }
}
