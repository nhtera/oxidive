import CoreVideo
import Foundation
import OxidiveLink

/// Turns a changing screen into video, only as fast as the phone takes it.
/// Pictures that come too fast are left out before they are encoded, never
/// after: each one builds on the one before. Everything on `queue`.
public final class VideoSource {
    public var onFrame: ((VideoFrame) -> Void)?
    /// This Mac cannot do it; JPEG has to go on.
    public var onFailure: (() -> Void)?

    /// Bits a second that the network carries.
    public var bits = 8_000_000 { didSet { encoder?.bits = bits } }
    /// The newest picture, encoded or not.
    public private(set) var last: CVPixelBuffer?

    private let queue: DispatchQueue
    private var encoder: VideoEncoder?
    private var asked = false, key = false, fresh = false, failures = 0
    /// After the screen comes to rest the same picture is encoded a few times
    /// more: small text is soft right after a change.
    private var polish = 0
    private var later: DispatchWorkItem?
    static let repeats = 3, pause = 0.12

    public init(queue: DispatchQueue) { self.queue = queue }

    /// The screen looks like this now.
    public func changed(_ px: CVPixelBuffer) {
        (last, fresh, polish) = (px, true, Self.repeats)
        go()
    }

    /// The phone has room for one more. `key`: it has nothing to build on.
    public func next(key k: Bool) {
        asked = true
        key = key || k
        go()
    }

    /// Nobody looks. What was asked for stays asked for.
    public func stop() {
        later?.cancel()
        (later, encoder, last, fresh, polish) = (nil, nil, nil, false, 0)
    }

    private func go() {
        guard asked, let px = last else { return }
        if fresh || key {
            later?.cancel()
            later = nil
            encode(px)
        } else if polish > 0, later == nil {
            after(Self.pause)
        }
    }

    private func after(_ secs: Double) {
        let w = DispatchWorkItem { [weak self] in
            guard let self else { return }
            later = nil
            guard asked, let px = last else { return }
            polish = max(0, polish - 1)
            encode(px)
        }
        later = w
        queue.asyncAfter(deadline: .now() + secs, execute: w)
    }

    private func encode(_ px: CVPixelBuffer) {
        let (w, h) = (Int32(CVPixelBufferGetWidth(px)), Int32(CVPixelBufferGetHeight(px)))
        // Another size is another stream, and starts with a whole picture.
        if encoder?.width != w || encoder?.height != h { encoder = VideoEncoder(width: w, height: h, bits: bits) }
        guard let encoder else { return failed() }
        let whole = key
        (asked, key, fresh) = (false, false, false)
        encoder.encode(px, key: whole) { [weak self, weak encoder] r in
            self?.queue.async {
                // Of a stream that is over.
                guard let self, let encoder, encoder === self.encoder else { return }
                switch r {
                case .frame(let f):
                    self.failures = 0
                    self.onFrame?(f)
                case .dropped:
                    // Still asked for. What is on the screen has to arrive in the end.
                    (self.asked, self.key) = (true, self.key || whole)
                    if self.later == nil { self.after(0.04) }
                case .failed:
                    self.encoder = nil
                    (self.asked, self.key) = (true, true)
                    self.failed()
                }
            }
        }
    }

    private func failed() {
        failures += 1
        guard failures < 3 else { return onFailure?() ?? () }
        if later == nil { after(0.1) }
    }
}
