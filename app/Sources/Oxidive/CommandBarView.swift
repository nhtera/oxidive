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
    var saveRecipe: () -> Void = {}
    var hide: () -> Void = {}
    var setCompact: (Bool) -> Void = { _ in }
    var relayout: () -> Void = {}
    @FocusState private var focused: Bool

    var body: some View {
        if store.compact && store.phase.working && store.hold == nil {
            mini
        } else {
            full
        }
    }

    @State private var pillHover = false

    /// The small pill: state, step and Stop. Click it to bring the bar back.
    /// Hovering shows the last steps under it.
    private var mini: some View {
        VStack(alignment: .trailing, spacing: 4) {
            if pillHover && !(store.recorder.isEmpty && store.plan.isEmpty) {
                VStack(alignment: .leading, spacing: 3) {
                    if !store.plan.isEmpty {
                        Text(L("Plan")).font(.system(size: 10, weight: .semibold)).foregroundStyle(Theme.dim)
                        ForEach(Array(store.plan.prefix(8).enumerated()), id: \.offset) { _, step in
                            Text(step).font(.system(size: 11)).foregroundStyle(.white.opacity(0.7)).lineLimit(1)
                        }
                        if !store.recorder.isEmpty {
                            Text(L("Done so far")).font(.system(size: 10, weight: .semibold)).foregroundStyle(Theme.dim).padding(.top, 3)
                        }
                    }
                    ForEach(store.recorder.suffix(5)) { st in
                        HStack(spacing: 6) {
                            Image(systemName: st.ok ? "checkmark" : "xmark").font(.system(size: 8, weight: .bold))
                                .foregroundStyle(st.ok ? Theme.teal : Theme.amber).frame(width: 10)
                            Text(st.plain)
                                .font(.system(size: 11)).foregroundStyle(.white.opacity(0.85)).lineLimit(1)
                        }
                    }
                }
                .padding(.horizontal, 12).padding(.vertical, 8)
                .frame(maxWidth: 300, alignment: .leading)
                .background(RoundedRectangle(cornerRadius: 12).fill(Theme.surface))
                .overlay(RoundedRectangle(cornerRadius: 12).stroke(Color.white.opacity(0.08)))
                .padding(.horizontal, 6)
            }
            miniPill
        }
        .onHover { h in
            pillHover = h
            // Once SwiftUI has laid the list out, fit the panel to it.
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.05) { relayout() }
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.2) { relayout() }
        }
        .fixedSize()
    }

    private var miniPill: some View {
        HStack(spacing: 8) {
            Button { setCompact(false) } label: {
                HStack(spacing: 8) {
                    Orb(phase: store.phase, ok: true).scaleEffect(0.75)
                    Text(store.status).font(.system(size: 12, weight: .medium)).foregroundStyle(.white).lineLimit(1)
                        .frame(maxWidth: 150, alignment: .leading)
                    Text("\(store.step)").font(.system(size: 11).monospacedDigit()).foregroundStyle(Theme.dim)
                }
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .help(L("Show the whole bar (Option+Space)"))
            .accessibilityLabel(L("Show the whole bar"))
            Button(action: stop) {
                Image(systemName: "stop.fill").font(.system(size: 9)).padding(5).background(Circle().fill(Color.red.opacity(0.85)))
            }
            .buttonStyle(.plain).foregroundStyle(.white)
            .accessibilityLabel(L("Stop"))
        }
        .padding(.horizontal, 12).padding(.vertical, 8)
        .background(Capsule().fill(Theme.surface))
        .overlay(Capsule().stroke(Theme.color(store.phase).opacity(0.8), lineWidth: 1))
        .padding(6)
        .fixedSize()
    }

    private var full: some View {
        VStack(spacing: 8) {
            if let note = store.notice, !store.phase.working {
                HStack(spacing: 8) {
                    Image(systemName: "info.circle.fill").foregroundStyle(Theme.amber)
                    Text(note).font(.system(size: 12)).foregroundStyle(.white).lineLimit(3)
                    Spacer(minLength: 0)
                    Button { store.notice = nil } label: { Image(systemName: "xmark").font(.system(size: 9, weight: .bold)) }
                        .buttonStyle(.plain).foregroundStyle(Theme.dim).accessibilityLabel(L("Dismiss note"))
                }
                .padding(.horizontal, 14).padding(.vertical, 9)
                .background(RoundedRectangle(cornerRadius: 14).fill(Theme.surface))
                .overlay(RoundedRectangle(cornerRadius: 14).stroke(Theme.amber.opacity(0.35), lineWidth: 1))
            }
            if let hold = store.hold {
                HoldCard(text: hold, needsYou: store.holdKind == "needs_you", countdown: store.holdKind == "confirm" ? max(0, UserDefaults.standard.object(forKey: "holdCountdown") as? Int ?? -1) : 0, answer: answer)
            } else if let r = store.receipt, store.showReceipt, !store.phase.working {
                ReceiptCard(receipt: r, undo: undo, details: details, saveRecipe: saveRecipe, dismiss: { store.showReceipt = false })
            }
            pill
        }
        .padding(14)
        .frame(width: 480)
        .onAppear { focused = true }
    }

    private func cycleMode() {
        let all = Store.Mode.allCases
        store.mode = all[(all.firstIndex(of: store.mode)! + 1) % all.count]
    }

    private func recall(_ step: Int) {
        let recent = Prefs.recent
        guard !recent.isEmpty else { return }
        let i = min(max(store.historyIndex + step, -1), recent.count - 1)
        store.historyIndex = i
        store.draft = i < 0 ? "" : recent[i]
    }

    private func send() {
        store.historyIndex = -1
        let t = store.draft.trimmingCharacters(in: .whitespacesAndNewlines)
        if !t.isEmpty { submit(t) }
    }

    private var pill: some View {
        HStack(spacing: 10) {
            Orb(phase: store.phase, ok: store.receipt.map { $0.outcome == "done" } ?? true)
                .scaleEffect(0.8)
                .help(L("Drag to move the bar"))
            if store.phase.working {
                VStack(alignment: .leading, spacing: 1) {
                    Text(store.status).font(.system(size: 13, weight: .medium)).foregroundStyle(.white).lineLimit(1)
                    // Words typed here reach the model with the next look;
                    // stop, pause, resume, go and cancel act at once.
                    TextField(store.task, text: $store.draft)
                        .textFieldStyle(.plain)
                        .font(.system(size: 11))
                        .foregroundStyle(.white.opacity(0.85))
                        .onSubmit(send)
                        .accessibilityLabel(L("Add to the task"))
                }
                Spacer(minLength: 4)
                Text("\(store.step) · \(String(format: "%.1f", Double(store.elapsedMs) / 1000))s")
                    .font(.system(size: 11).monospacedDigit()).foregroundStyle(Theme.dim)
                    .help("Step \(store.step)")
                iconButton(store.phase == .paused ? "play.fill" : "pause.fill", label: store.phase == .paused ? "Resume" : "Pause", action: pauseOrResume)
                iconButton("arrow.down.right.and.arrow.up.left", label: "Minimize", action: { setCompact(true) })
                    .help(L("Shrink to a small pill in the corner"))
                Button(action: stop) {
                    Image(systemName: "stop.fill").font(.system(size: 9)).foregroundStyle(.white)
                        .frame(width: 22, height: 22).background(Circle().fill(Color.red.opacity(0.85)))
                }
                .buttonStyle(.plain)
                .accessibilityLabel(L("Stop"))
            } else {
                if let sel = store.selection {
                    // The selected text goes with the task; x drops it.
                    HStack(spacing: 4) {
                        Image(systemName: "text.quote").font(.system(size: 9))
                        Text(sel.replacingOccurrences(of: "\n", with: " ")).lineLimit(1).truncationMode(.tail).frame(maxWidth: 120, alignment: .leading)
                        Button { store.selection = nil } label: { Image(systemName: "xmark").font(.system(size: 8, weight: .bold)) }
                            .buttonStyle(.plain)
                            .accessibilityLabel(L("Don't send the selected text"))
                    }
                    .font(.system(size: 11)).foregroundStyle(Theme.teal)
                    .padding(.horizontal, 7).padding(.vertical, 3)
                    .background(Capsule().fill(Theme.teal.opacity(0.14)))
                    .help("Selected in \(store.selectionApp): sent with your task")
                }
                TextField(store.selection != nil ? L("What to do with it?") : store.mode == .act ? L("Ask Oxidive…") : store.mode == .guide ? L("Guide me: what should I do?") : L("Dry run: plan without touching"), text: $store.draft)
                    .textFieldStyle(.plain)
                    .font(.system(size: 14))
                    .foregroundStyle(.white)
                    .focused($focused)
                    .onSubmit(send)
                    .onExitCommand(perform: hide)
                    // Up and Down step through earlier tasks, as in a terminal.
                    .onKeyPress(.upArrow) { recall(1); return .handled }
                    .onKeyPress(.downArrow) { recall(-1); return .handled }
                    .onKeyPress(.tab) { cycleMode(); return .handled }
                // One small mode button: click (or Tab) to change. Act is
                // just an icon; Guide and Dry run show their name in amber.
                Button(action: cycleMode) {
                    HStack(spacing: 4) {
                        Image(systemName: store.mode.icon).font(.system(size: 12))
                        if store.mode != .act { Text(store.mode.title).font(.system(size: 11, weight: .medium)) }
                    }
                    .foregroundStyle(store.mode == .act ? Theme.dim : Theme.amber)
                    .padding(.horizontal, store.mode == .act ? 0 : 8)
                    .frame(minWidth: 24, minHeight: 24)
                    .background(Capsule().fill(store.mode == .act ? Color.white.opacity(0.06) : Theme.amber.opacity(0.14)))
                    .contentShape(Capsule())
                }
                .buttonStyle(.plain)
                .help("Mode: \(store.mode.title). Click or press Tab to change: Act does it, Guide shows you how, Dry run only plans.")
                .accessibilityLabel("Mode \(store.mode.title)")
                let empty = store.draft.trimmingCharacters(in: .whitespaces).isEmpty
                Button(action: send) {
                    Image(systemName: "arrow.up").font(.system(size: 11, weight: .bold))
                        .foregroundStyle(empty ? Theme.dim : .black)
                        .frame(width: 24, height: 24)
                        .background(Circle().fill(empty ? Color.white.opacity(0.08) : Theme.teal))
                }
                .buttonStyle(.plain)
                .disabled(empty)
                .accessibilityLabel(L("Start task"))
            }
        }
        .padding(.leading, 10).padding(.trailing, 8).padding(.vertical, 7)
        .background(Capsule().fill(Theme.surface))
        .overlay(Capsule().stroke(store.phase.working ? Theme.color(store.phase).opacity(0.7) : Color.white.opacity(0.10), lineWidth: 1))
        .shadow(color: .black.opacity(0.35), radius: 12, y: 4)
    }

    private func iconButton(_ name: String, label: String, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Image(systemName: name).font(.system(size: 11)).foregroundStyle(.white.opacity(0.8))
                .frame(width: 22, height: 22).contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(label)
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
    var saveRecipe: () -> Void = {}
    var dismiss: () -> Void
    var body: some View {
        HStack(spacing: 12) {
            Image(systemName: receipt.outcome == "done" ? "checkmark.circle.fill" : "exclamationmark.circle.fill")
                .font(.system(size: 16))
                .foregroundStyle(receipt.outcome == "done" ? Theme.teal : Theme.amber)
            VStack(alignment: .leading, spacing: 2) {
                Text(receipt.summary.isEmpty ? receipt.outcome.capitalized : receipt.summary)
                    .font(.system(size: 13, weight: .medium)).foregroundStyle(.white).lineLimit(4).textSelection(.enabled)
                Text(caption).font(.system(size: 11)).foregroundStyle(Theme.dim)
            }
            Spacer()
            HStack(spacing: 2) {
                if !receipt.summary.isEmpty {
                    small("doc.on.doc", "Copy the answer") {
                        NSPasteboard.general.clearContents()
                        NSPasteboard.general.setString(receipt.summary, forType: .string)
                    }
                    .accessibilityLabel(L("Copy"))
                }
                if receipt.actions > 0 {
                    small("list.bullet.rectangle", "Details: every step of this task", action: details).accessibilityLabel(L("Details"))
                }
                if receipt.actions > 0 && receipt.outcome == "done" {
                    small("bookmark", "Save as a recipe: next time, typing its name repeats these steps without the model", action: saveRecipe).accessibilityLabel(L("Save as recipe"))
                }
                if receipt.undoSteps > 0 {
                    small("arrow.uturn.backward", receipt.undoPartial ? "Undo typing and switches" : "Undo this task", action: undo).accessibilityLabel(L("Undo"))
                }
                small("xmark", "Dismiss", action: dismiss).accessibilityLabel(L("Dismiss"))
            }
        }
        .padding(.horizontal, 14).padding(.vertical, 10)
        .background(RoundedRectangle(cornerRadius: 16).fill(Theme.surface))
        .overlay(RoundedRectangle(cornerRadius: 16).stroke(Color.white.opacity(0.08), lineWidth: 1))
        .shadow(color: .black.opacity(0.3), radius: 10, y: 3)
    }

    private func small(_ icon: String, _ help: String, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Image(systemName: icon).font(.system(size: 12)).foregroundStyle(.white.opacity(0.7))
                .frame(width: 26, height: 26).contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .help(help)
    }

    private var caption: String {
        var c = "\(receipt.looks) looks · \(receipt.actions) actions · \(String(format: "%.1f", receipt.secs)) s"
        if receipt.actions > 0 && receipt.undoSteps == 0 { c += " · nothing to undo" }
        if receipt.undoSteps > 0 && receipt.undoPartial { c += " · Undo covers typing and switches only" }
        return c
    }
}
