import Foundation

/// Says when files are taken out of a folder, whoever does it. Finder is where
/// recordings are deleted, and nobody else tells.
final class FolderWatch {
    private let source: DispatchSourceFileSystemObject
    private let queue = DispatchQueue(label: "oxidive.folder", qos: .utility)
    private var names: Set<String>

    /// Nil when there is no such folder. `gone` comes on a queue of its own;
    /// `over`: the folder itself is gone, and nothing more will come.
    init?(_ dir: URL, gone: @escaping (_ over: Bool) -> Void) {
        let fd = open(dir.path, O_EVTONLY)
        guard fd >= 0 else { return nil }
        func all() -> Set<String> { Set((try? FileManager.default.contentsOfDirectory(atPath: dir.path)) ?? []) }
        names = all()
        source = DispatchSource.makeFileSystemObjectSource(fileDescriptor: fd, eventMask: [.write, .delete, .rename], queue: queue)
        source.setCancelHandler { close(fd) }
        source.setEventHandler { [weak self] in
            guard let self else { return }
            let over = !source.data.isDisjoint(with: [.delete, .rename])
            let now = over ? [] : all()
            defer { names = now }
            if over { source.cancel() }
            if over || !names.isSubset(of: now) { gone(over) }
        }
        source.resume()
    }

    deinit { source.cancel() }
}
