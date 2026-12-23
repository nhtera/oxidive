import AppKit
import CoreImage
import Gateway
import OxidiveLink
import ScreenCaptureKit
import Video

/// Pictures of the main display for the phones: only while one looks, and
/// only when something changed.
protocol PhonePictures: AnyObject {
    var onPicture: ((Data) -> Void)? { get set }
    var onVideo: ((VideoFrame) -> Void)? { get set }
    /// This Mac cannot make video.
    var onNoVideo: (() -> Void)? { get set }
    /// `grade`: what the network of whoever looks can carry. With `video`
    /// pictures come only when asked for by `next`. Main thread.
    func want(_ v: Viewing, _ grade: Grade, video: Bool)
    /// Any thread.
    func next(key: Bool)
}

final class PhoneScreen: NSObject, PhonePictures, SCStreamOutput, SCStreamDelegate {
    var onPicture: ((Data) -> Void)?
    var onVideo: ((VideoFrame) -> Void)?
    var onNoVideo: (() -> Void)?
    private let queue = DispatchQueue(label: "oxidive.phone.screen", qos: .userInitiated)
    private let context = CIContext(options: [.cacheIntermediates: false])
    private var stream: SCStream?
    private var wanted = (viewing: Viewing.none, grade: Grade(), video: false)
    /// On `queue`.
    private var jpeg = Grade().jpeg
    private var streaming = false
    /// The screen as it is now: it may not change for a long time.
    private var now: CVPixelBuffer?
    /// The excluded apps that the recording leaves out. Pictures wait until
    /// these are all that have windows on the screen.
    private var without: Set<pid_t> = [], asked = false
    private lazy var source: VideoSource = {
        let s = VideoSource(queue: queue)
        s.onFrame = { [weak self] in self?.onVideo?($0) }
        s.onFailure = { [weak self] in Log.app("phone pictures: no video on this Mac"); self?.onNoVideo?() }
        return s
    }()
    private var turn: Task<Void, Never>?

    /// Asks macOS nothing: without the permission there are no pictures.
    static var allowed: Bool { CGPreflightScreenCaptureAccess() }

    func next(key: Bool) { queue.async { self.source.next(key: key) } }

    func want(_ v: Viewing, _ grade: Grade, video: Bool) {
        guard (v, grade, video) != wanted else { return }
        wanted = (v, grade, video)
        queue.async { [self] in
            jpeg = grade.jpeg
            if video { source.bits = grade.bits(v) }
            // Nobody looks: nothing is encoded, and no picture is kept.
            if v == .none { now = nil }
            guard video != streaming else { return }
            streaming = video
            if !video { source.stop() }
            if let now { give(now) }
        }
        // One change after the other; the last wish wins.
        let before = turn
        turn = Task { @MainActor [weak self] in
            await before?.value
            guard let self, self.wanted == (v, grade, video) else { return }
            await self.apply(v, grade)
        }
    }

    /// How wide at most, and how many a second.
    static func most(_ v: Viewing, _ grade: Grade) -> (width: Int, fps: Int32) {
        let (width, fps): (Double, Double) = switch v {
        case .none, .small: (1000, 6)
        case .large: (1600, 10)
        case .live: (1920, 24)
        }
        // Even sizes; and slower than two a second is no longer watching.
        return (Int(width * grade.scale / 2) * 2, Int32(max(2, (fps * grade.rate).rounded())))
    }

    private static func settings(_ v: Viewing, _ grade: Grade, _ d: SCDisplay, _ scale: CGFloat) -> SCStreamConfiguration {
        let (width, fps) = most(v, grade)
        let c = SCStreamConfiguration()
        c.width = min(width, Int(CGFloat(d.width) * scale))
        c.height = max(2, c.width * d.height / max(1, d.width) / 2 * 2)
        c.minimumFrameInterval = CMTime(value: 1, timescale: fps)
        c.pixelFormat = kCVPixelFormatType_32BGRA
        // One is kept, and the encoder may hold another.
        c.queueDepth = 5
        // A phone with the mouse draws the pointer itself, ahead of the network.
        c.showsCursor = v != .live
        c.capturesAudio = false
        return c
    }

    @MainActor private func apply(_ v: Viewing, _ grade: Grade) async {
        guard v != .none, Self.allowed else {
            if let s = stream { stream = nil; try? await s.stopCapture() }
            return
        }
        do {
            let all = try await SCShareableContent.excludingDesktopWindows(false, onScreenWindowsOnly: true)
            guard let d = all.displays.first(where: { $0.displayID == CGMainDisplayID() }) else { return }
            let c = Self.settings(v, grade, d, NSScreen.main?.backingScaleFactor ?? 2)
            // Oxidive's own windows stay out, as in the pictures the planner
            // gets, and so do the apps that the user excluded.
            let out = all.applications.filter { $0.processID == getpid() || Self.excluded($0.applicationName) }
            let filter = SCContentFilter(display: d, excludingApplications: out, exceptingWindows: []), pids = Set(out.map(\.processID))
            if let s = stream {
                try await s.updateContentFilter(filter)
                queue.async { (self.without, self.asked) = (pids, false) }
                return try await s.updateConfiguration(c)
            }
            queue.async { (self.without, self.asked) = (pids, false) }
            let s = SCStream(filter: filter, configuration: c, delegate: self)
            try s.addStreamOutput(self, type: .screen, sampleHandlerQueue: queue)
            try await s.startCapture()
            stream = s
        } catch {
            Log.app("phone pictures: \(error.localizedDescription)")
            stream = nil
        }
    }

    func stream(_ s: SCStream, didStopWithError error: Error) {
        Log.app("phone pictures stopped: \(error.localizedDescription)")
        // The display was changed or slept: start again if still wanted.
        DispatchQueue.main.asyncAfter(deadline: .now() + 2) { [weak self] in
            guard let self, self.stream === s else { return }
            self.stream = nil
            let (v, grade, video) = self.wanted
            self.wanted.viewing = .none
            self.want(v, grade, video: video)
        }
    }

    func stream(_ s: SCStream, didOutputSampleBuffer b: CMSampleBuffer, of type: SCStreamOutputType) {
        // Anything but `complete` means that nothing changed.
        guard type == .screen, let px = b.imageBuffer,
              let info = (CMSampleBufferGetSampleAttachmentsArray(b, createIfNecessary: false) as? [[SCStreamFrameInfo: Any]])?.first,
              (info[.status] as? Int).flatMap(SCFrameStatus.init) == .complete else { return }
        guard !Self.shows(Self.owners(), without: without) else { return leaveOut() }
        now = px
        give(px)
    }

    static func excluded(_ app: String) -> Bool {
        let a = app.trimmingCharacters(in: .whitespaces).lowercased()
        return !a.isEmpty && Prefs.excludedApps.contains { $0.trimmingCharacters(in: .whitespaces).lowercased() == a }
    }

    private static func owners() -> [(name: String, pid: pid_t)] {
        let all = CGWindowListCopyWindowInfo([.optionOnScreenOnly, .excludeDesktopElements], kCGNullWindowID) as? [[CFString: Any]] ?? []
        return all.compactMap { w in (w[kCGWindowOwnerPID] as? pid_t).map { (w[kCGWindowOwnerName] as? String ?? "", $0) } }
    }

    /// An excluded app has a window on the screen that is still recorded.
    static func shows(_ all: [(name: String, pid: pid_t)], without: Set<pid_t>) -> Bool {
        all.contains { !without.contains($0.pid) && $0.pid != getpid() && excluded($0.name) }
    }

    /// An excluded app was opened, or one excluded, since the recording
    /// began. This picture is dropped; the next ones come without it.
    private func leaveOut() {
        now = nil
        guard !asked else { return }
        asked = true
        DispatchQueue.main.async { [weak self] in
            guard let self else { return }
            let (v, grade, _) = wanted, before = turn
            turn = Task { @MainActor [weak self] in
                await before?.value
                await self?.apply(v, grade)
                // Not ready yet: the next picture asks again.
                self?.queue.asyncAfter(deadline: .now() + 0.5) { self?.asked = false }
            }
        }
    }

    private func give(_ px: CVPixelBuffer) {
        if streaming { return source.changed(px) }
        autoreleasepool {
            let quality = CIImageRepresentationOption(rawValue: kCGImageDestinationLossyCompressionQuality as String)
            if let d = context.jpegRepresentation(of: CIImage(cvPixelBuffer: px), colorSpace: CGColorSpace(name: CGColorSpace.sRGB)!, options: [quality: jpeg]) { onPicture?(d) }
        }
    }
}
