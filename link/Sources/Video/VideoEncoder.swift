import CoreMedia
import CoreVideo
import Foundation
import OxidiveLink
import VideoToolbox

/// One H.264 stream of one size, made by the Mac's media engine. No picture
/// waits for a later one, and a whole picture comes only when asked for: the
/// connection loses nothing in between.
final class VideoEncoder {
    enum Result { case frame(VideoFrame), dropped, failed(OSStatus) }

    let width: Int32, height: Int32
    private let session: VTCompressionSession
    var bits: Int { didSet { if bits != oldValue { set(kVTCompressionPropertyKey_AverageBitRate, bits as CFNumber) } } }

    init?(width: Int32, height: Int32, bits: Int) {
        func make(_ spec: CFDictionary?) -> VTCompressionSession? {
            var s: VTCompressionSession?
            let r = VTCompressionSessionCreate(allocator: nil, width: width, height: height, codecType: kCMVideoCodecType_H264, encoderSpecification: spec, imageBufferAttributes: nil,
                                               compressedDataAllocator: nil, outputCallback: nil, refcon: nil, compressionSessionOut: &s)
            return r == noErr ? s : nil
        }
        guard let s = make([kVTVideoEncoderSpecification_EnableLowLatencyRateControl: true] as CFDictionary) ?? make(nil) else { return nil }
        (session, self.width, self.height, self.bits) = (s, width, height, bits)
        set(kVTCompressionPropertyKey_RealTime, kCFBooleanTrue)
        set(kVTCompressionPropertyKey_AllowFrameReordering, kCFBooleanFalse)
        set(kVTCompressionPropertyKey_ProfileLevel, kVTProfileLevel_H264_High_AutoLevel)
        set(kVTCompressionPropertyKey_MaxKeyFrameInterval, 1_000_000 as CFNumber)
        set(kVTCompressionPropertyKey_ExpectedFrameRate, 24 as CFNumber)
        set(kVTCompressionPropertyKey_AverageBitRate, bits as CFNumber)
        VTCompressionSessionPrepareToEncodeFrames(s)
    }

    deinit { VTCompressionSessionInvalidate(session) }

    /// What an encoder does not know it may refuse; it still encodes.
    private func set(_ k: CFString, _ v: CFTypeRef) { VTSessionSetProperty(session, key: k, value: v) }

    /// `done` may come on any thread, in the order of the pictures.
    func encode(_ px: CVPixelBuffer, key: Bool, done: @escaping (Result) -> Void) {
        let props = key ? [kVTEncodeFrameOptionKey_ForceKeyFrame: true] as CFDictionary : nil
        let r = VTCompressionSessionEncodeFrame(session, imageBuffer: px, presentationTimeStamp: CMClockGetTime(CMClockGetHostTimeClock()), duration: .invalid, frameProperties: props, infoFlagsOut: nil) { status, flags, sample in
            guard status == noErr else { return done(.failed(status)) }
            guard !flags.contains(.frameDropped), let sample else { return done(.dropped) }
            done(Self.packed(sample).map(Result.frame) ?? .failed(kVTVideoEncoderMalfunctionErr))
        }
        if r != noErr { done(.failed(r)) }
    }

    private static func packed(_ s: CMSampleBuffer) -> VideoFrame? {
        let info = (CMSampleBufferGetSampleAttachmentsArray(s, createIfNecessary: false) as? [[CFString: Any]])?.first
        let key = info?[kCMSampleAttachmentKey_NotSync] as? Bool != true
        guard let block = CMSampleBufferGetDataBuffer(s) else { return nil }
        var data = Data(count: CMBlockBufferGetDataLength(block))
        let n = data.count
        guard n > 0, data.withUnsafeMutableBytes({ CMBlockBufferCopyDataBytes(block, atOffset: 0, dataLength: n, destination: $0.baseAddress!) }) == noErr else { return nil }
        var sets: [Data] = []
        if key {
            guard let f = CMSampleBufferGetFormatDescription(s) else { return nil }
            var count = 0
            CMVideoFormatDescriptionGetH264ParameterSetAtIndex(f, parameterSetIndex: 0, parameterSetPointerOut: nil, parameterSetSizeOut: nil, parameterSetCountOut: &count, nalUnitHeaderLengthOut: nil)
            for i in 0..<count {
                var p: UnsafePointer<UInt8>?, size = 0
                guard CMVideoFormatDescriptionGetH264ParameterSetAtIndex(f, parameterSetIndex: i, parameterSetPointerOut: &p, parameterSetSizeOut: &size, parameterSetCountOut: nil, nalUnitHeaderLengthOut: nil) == noErr, let p else { return nil }
                sets.append(Data(bytes: p, count: size))
            }
            guard !sets.isEmpty else { return nil }
        }
        return VideoFrame(sets: sets, data: data)
    }
}
