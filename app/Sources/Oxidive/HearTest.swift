#if DEBUG
import AVFoundation
import Foundation

/// What the Mac's recognizer makes of recorded speech, without a turn:
/// OXIDIVE_HEAR=<file> with lines "<locale> <steering 0|1> <f32 file>";
/// the words go to <file>.out as "<line number>\t<ms after the end>\t<words>".
enum HearTest {
    static func run(_ path: String) {
        let lines = ((try? String(contentsOfFile: path, encoding: .utf8)) ?? "").split(separator: "\n").map(String.init)
        FileManager.default.createFile(atPath: path + ".out", contents: nil)
        next(lines, 0, path + ".out")
    }

    private static func next(_ lines: [String], _ i: Int, _ out: String) {
        guard i < lines.count else { exit(0) }
        let p = lines[i].split(separator: " ", maxSplits: 2).map(String.init)
        guard let d = FileManager.default.contents(atPath: p[2]), let fmt = AVAudioFormat(commonFormat: .pcmFormatFloat32, sampleRate: 16000, channels: 1, interleaved: false) else { exit(1) }
        let l = MacListener()
        l.start(locale: p[0], steering: p[1] == "1") { _ in }
        let n = d.count / 4
        d.withUnsafeBytes { raw in
            var at = 0
            while at < n {
                let k = min(1600, n - at)
                if let b = AVAudioPCMBuffer(pcmFormat: fmt, frameCapacity: 1600), let ch = b.floatChannelData?[0] {
                    b.frameLength = AVAudioFrameCount(k)
                    memcpy(ch, raw.baseAddress! + at * 4, k * 4)
                    l.append(b)
                }
                at += k
            }
        }
        let t = Date()
        l.end { words in
            let line = "\(i)\t\(Int(Date().timeIntervalSince(t) * 1000))\t\(words)\(l.lastError.isEmpty ? "" : "\t" + l.lastError)\n"
            if let h = FileHandle(forWritingAtPath: out) { h.seekToEndOfFile(); h.write(Data(line.utf8)); try? h.close() }
            DispatchQueue.main.async { next(lines, i + 1, out) }
        }
    }
}
#endif
