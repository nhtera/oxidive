import SwiftUI

/// The flight recorder: one row per step of the last run, with how the
/// target was found and where the time went.
struct RecorderView: View {
    @ObservedObject var store: Store
    @State private var copied = false

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(alignment: .firstTextBaseline) {
                Text(store.task.isEmpty ? "No task yet" : store.task).font(.headline).lineLimit(2).textSelection(.enabled)
                Spacer()
                if !store.heardText.isEmpty {
                    Button(copied ? "Copied" : "Copy what was heard") {
                        NSPasteboard.general.clearContents()
                        NSPasteboard.general.setString(store.heardText, forType: .string)
                        copied = true
                        DispatchQueue.main.asyncAfter(deadline: .now() + 1.2) { copied = false }
                    }
                }
            }
            if let c = store.heardCommand, !c.isEmpty {
                Text("Taken as: \(c)").font(.subheadline).foregroundStyle(Theme.teal)
            }
            if let r = store.receipt {
                Text("\(r.outcome.capitalized): \(r.summary)").font(.subheadline).foregroundStyle(.secondary).lineLimit(3)
            }
            if !store.planners.isEmpty {
                Text(L("Model") + ": " + store.planners.map(\.full).joined(separator: " → "))
                    .font(.caption).foregroundStyle(.secondary).textSelection(.enabled)
            }
            Table(store.recorder) {
                TableColumn("") { s in
                    Image(systemName: s.ok ? "checkmark.circle" : "xmark.octagon").foregroundStyle(s.ok ? Theme.teal : Theme.amber)
                }.width(18)
                TableColumn("Action") { s in Text(s.action).font(.system(.body, design: .monospaced)) }.width(min: 70, ideal: 80)
                TableColumn("Target") { s in
                    VStack(alignment: .leading) {
                        Text(s.detail).lineLimit(2).textSelection(.enabled)
                        if !s.how.isEmpty {
                            Text(s.how).font(.caption).foregroundStyle(.secondary)
                                .help(s.action == "heard" ? "The transcript is written beside what the model understood from the sound; the two can differ." : s.how)
                        }
                        if !s.result.isEmpty { Text(s.result).font(.caption).foregroundStyle(Theme.amber).lineLimit(3) }
                    }
                }
                TableColumn("Think") { s in Text("\(s.thinkMs) ms").monospacedDigit() }.width(70)
                TableColumn("Find") { s in Text(s.findMs > 0 ? String(format: "%.0f ms", s.findMs) : "–").monospacedDigit() }.width(60)
                TableColumn("Settle") { s in Text(s.settleMs > 0 ? "\(s.settleMs) ms" : "–").monospacedDigit() }.width(70)
            }
        }
        .padding(12)
        .frame(minWidth: 640, minHeight: 360)
    }
}
