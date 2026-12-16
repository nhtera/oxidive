import AppKit
import SwiftUI

/// The floating pill: orb, task or status, mode, step count and time,
/// pause and stop. The hold card and the receipt sit above it.
struct CommandBarView: View {
    @ObservedObject var store: Store
    var submit: (String) -> Void
    var stop: () -> Void
    var pauseOrResume: () -> Void
    var answer: (Bool) -> Void
    var undo: () -> Void = {}
    var details: () -> Void = {}
    @FocusState private var focused: Bool

    var body: some View {
        VStack(spacing: 8) {
            if let hold = store.hold {
                HoldCard(text: hold, needsYou: store.holdKind == "needs_you", countdown: store.holdKind == "confirm" ? max(0, UserDefaults.standard.object(forKey: "holdCountdown") as? Int ?? -1) : 0, answer: answer)
            } else if let r = store.receipt, store.showReceipt, !store.phase.working {
                ReceiptCard(receipt: r, undo: undo, details: details, dismiss: { store.showReceipt = false })
            }
            pill
        }
        .padding(10)
        .frame(width: 560)
        .onAppear { focused = true }
    }

    private func send() {
        let t = store.draft.trimmingCharacters(in: .whitespacesAndNewlines)
        if !t.isEmpty { submit(t) }
    }

    private var pill: some View {
        HStack(spacing: 12) {
            Orb(phase: store.phase, ok: store.receipt.map { $0.outcome == "done" } ?? true)
            if store.phase.working {
                VStack(alignment: .leading, spacing: 2) {
                    Text(store.status).font(.system(size: 14, weight: .medium)).foregroundStyle(.white).lineLimit(1)
                    // Words typed here reach the model with the next look;
                    // stop, pause, resume, go and cancel act at once.
                    TextField(store.task, text: $store.draft)
                        .textFieldStyle(.plain)
                        .font(.system(size: 11))
                        .foregroundStyle(.white)
                        .onSubmit(send)
                        .accessibilityLabel("Add to the task")
                }
                Spacer(minLength: 4)
                Text("Step \(store.step) · \(String(format: "%.1f", Double(store.elapsedMs) / 1000)) s")
                    .font(.system(size: 11).monospacedDigit()).foregroundStyle(Theme.dim)
                Button(action: pauseOrResume) {
                    Image(systemName: store.phase == .paused ? "play.fill" : "pause.fill")
                }
                .buttonStyle(.plain).foregroundStyle(.white)
                .accessibilityLabel(store.phase == .paused ? "Resume" : "Pause")
                Button(action: stop) {
                    Image(systemName: "stop.fill").padding(6).background(Circle().fill(Color.red.opacity(0.85)))
                }
                .buttonStyle(.plain).foregroundStyle(.white)
                .accessibilityLabel("Stop")
            } else {
                TextField("Ask Oxidive, e.g. open Bluetooth settings", text: $store.draft)
                    .textFieldStyle(.plain)
                    .font(.system(size: 15))
                    .foregroundStyle(.white)
                    .focused($focused)
                    .onSubmit(send)
                Button(action: send) {
                    Image(systemName: "arrow.up.circle.fill").font(.system(size: 20))
                }
                .buttonStyle(.plain)
                .foregroundStyle(store.draft.trimmingCharacters(in: .whitespaces).isEmpty ? Theme.dim : Theme.teal)
                .accessibilityLabel("Start task")
                Picker("", selection: $store.mode) {
                    ForEach(Store.Mode.allCases) { Text($0.title).tag($0) }
                }
                .pickerStyle(.segmented).labelsHidden().frame(width: 190)
                .accessibilityLabel("Mode")
            }
        }
        .padding(.horizontal, 16).padding(.vertical, 12)
        .background(Capsule().fill(Theme.surface))
        .overlay(Capsule().stroke(Theme.color(store.phase).opacity(store.phase.working ? 0.8 : 0.2), lineWidth: 1))
    }
}

/// Shape and colour both change with the state, so colour is never the
/// only signal.
struct Orb: View {
    var phase: Store.Phase
    /// False when the last run ended stopped, failed or needing the user.
    var ok = true
    var body: some View {
        ZStack {
            switch phase {
            case .holding: RoundedRectangle(cornerRadius: 4).fill(Theme.amber)
            case .paused: Image(systemName: "pause.fill").foregroundStyle(Theme.dim)
            case .done:
                Image(systemName: ok ? "checkmark" : "exclamationmark")
                    .foregroundStyle(ok ? Theme.teal : Theme.amber).font(.system(size: 14, weight: .bold))
            case .idle: Circle().fill(Theme.dim.opacity(0.6))
            case .listening: Image(systemName: "waveform").foregroundStyle(Theme.teal).symbolEffect(.variableColor.iterative)
            default: Circle().fill(Theme.teal)
            }
        }
        .frame(width: 18, height: 18)
        .accessibilityLabel(phase.rawValue)
    }
}

/// Waits on the user: a confirmation (Go or Cancel), or a hand-over for
/// something only they can do, such as a sign-in (Continue or Stop).
struct HoldCard: View {
    var text: String
    var needsYou = false
    /// Seconds before a confirm card goes ahead by itself; 0 waits forever.
    /// Never applies to "needs you" cards.
    var countdown = 0
    var answer: (Bool) -> Void
    @State private var left = 0
    @State private var timer: Timer?
    var body: some View {
        HStack(spacing: 12) {
            Image(systemName: needsYou ? "person.fill.questionmark" : "hand.raised.fill").foregroundStyle(Theme.amber)
            VStack(alignment: .leading, spacing: 2) {
                Text(needsYou ? "Needs you: \(text)" : text).font(.system(size: 14, weight: .semibold)).foregroundStyle(.white)
                    .lineLimit(2).truncationMode(.tail)
                Text(needsYou ? "Answer in the box below, or do it yourself on screen, then press Continue."
                              : left > 0 ? "Going ahead in \(left) s. Press Cancel to stop it."
                              : "Oxidive waits for you. It never goes ahead on its own.")
                    .font(.system(size: 11)).foregroundStyle(Theme.dim)
            }
            Spacer()
            Button(needsYou ? "Stop" : "Cancel") { answer(false) }.keyboardShortcut(.cancelAction)
            Button(needsYou ? "Continue" : left > 0 ? "Go now" : "Go") { answer(true) }.keyboardShortcut(.defaultAction)
        }
        .padding(14)
        .background(RoundedRectangle(cornerRadius: 14).fill(Theme.surface))
        .overlay(RoundedRectangle(cornerRadius: 14).stroke(Theme.amber, lineWidth: 1.5))
        .onAppear { startCountdown() }
        .onChange(of: text) { _, _ in startCountdown() }
        .onDisappear { timer?.invalidate() }
    }

    private func startCountdown() {
        timer?.invalidate()
        left = needsYou ? 0 : countdown
        guard left > 0 else { return }
        timer = Timer.scheduledTimer(withTimeInterval: 1, repeats: true) { t in
            left -= 1
            if left <= 0 {
                t.invalidate()
                answer(true)
            }
        }
    }
}

/// One line of result, the looks, actions and time, and Undo where the run
/// can be reversed. It stays until the next task or until dismissed.
struct ReceiptCard: View {
    var receipt: Store.Receipt
    var undo: () -> Void
    var details: () -> Void
    var dismiss: () -> Void
    var body: some View {
        HStack(spacing: 12) {
            Image(systemName: receipt.outcome == "done" ? "checkmark.circle.fill" : "exclamationmark.circle.fill")
                .foregroundStyle(receipt.outcome == "done" ? Theme.teal : Theme.amber)
            VStack(alignment: .leading, spacing: 2) {
                Text(receipt.summary.isEmpty ? receipt.outcome.capitalized : receipt.summary)
                    .font(.system(size: 13, weight: .medium)).foregroundStyle(.white).lineLimit(4).textSelection(.enabled)
                Text(caption).font(.system(size: 11)).foregroundStyle(Theme.dim)
            }
            Spacer()
            if !receipt.summary.isEmpty {
                Button {
                    NSPasteboard.general.clearContents()
                    NSPasteboard.general.setString(receipt.summary, forType: .string)
                } label: { Image(systemName: "doc.on.doc") }
                .buttonStyle(.plain).foregroundStyle(Theme.dim).help("Copy the answer").accessibilityLabel("Copy")
            }
            if receipt.actions > 0 {
                Button("Details", action: details)
            }
            if receipt.undoSteps > 0 {
                Button("Undo", action: undo).help(receipt.undoPartial ? "Reverses typing and switches only" : "Reverses this task's changes")
            }
            Button(action: dismiss) { Image(systemName: "xmark") }.buttonStyle(.plain).foregroundStyle(Theme.dim).accessibilityLabel("Dismiss")
        }
        .padding(12)
        .background(RoundedRectangle(cornerRadius: 14).fill(Theme.surface))
    }

    private var caption: String {
        var c = "\(receipt.looks) looks · \(receipt.actions) actions · \(String(format: "%.1f", receipt.secs)) s"
        if receipt.actions > 0 && receipt.undoSteps == 0 { c += " · nothing to undo" }
        if receipt.undoSteps > 0 && receipt.undoPartial { c += " · Undo covers typing and switches only" }
        return c
    }
}
