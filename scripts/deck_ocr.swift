// The texts macOS reads in each picture, top to bottom, as a JSON list of
// lists. For memory_trial.py --ocr.
//   swiftc -O scripts/deck_ocr.swift -o deck_ocr && ./deck_ocr a.png b.png
import Foundation
import Vision

var out: [[String]] = []
for p in CommandLine.arguments.dropFirst() {
    let r = VNRecognizeTextRequest()
    r.recognitionLevel = .accurate
    r.usesLanguageCorrection = false
    try VNImageRequestHandler(url: URL(fileURLWithPath: p)).perform([r])
    let seen = (r.results ?? []).sorted { $0.boundingBox.maxY > $1.boundingBox.maxY }
    out.append(seen.compactMap { $0.topCandidates(1).first?.string })
}
print(String(data: try JSONSerialization.data(withJSONObject: out), encoding: .utf8)!)
