import AppKit
import SwiftUI

/// The floating bar. It is as wide as what it has to say: only the mark while
/// nobody needs it, a short bar to ask or to follow a task, and the wide one
/// with every control when the user types, answers or opens it. While the user speaks, the whole bar turns to the voice. What was
/// heard, the hold card and the receipt sit above it.
struct CommandBarView: View {
    /// Clear room around the bar for its shadow and the voice glow.
    static let margin: CGFloat = 24
    static let height: CGFloat = 38
    static let widest: CGFloat = 460
    static let short: CGFloat = 320

    /// How wide the bar is drawn. Fixed steps, so it stands still while words
    /// arrive. The panel keeps the widest size, so nothing jumps.
    static func width(_ s: Store) -> CGFloat {
        let w = atCamera(s, asked(s))
        // One block with the heard sentence under it.
        return s.notch != nil && showsHeard(s) && s.heardText.count + (s.heardCommand?.count ?? 0) > 28 ? max(w, 320) : w
    }

    /// Under the camera the bar lies over the app's own title and tabs, where
    /// the usual place has only the page: every step is smaller there.
    static func atCamera(_ s: Store, _ w: CGFloat) -> CGFloat {
        guard s.notch != nil else { return w }
        return w > 360 ? 380 : w > short ? 300 : min(w, 264)
    }

    private static func asked(_ s: Store) -> CGFloat {
        if s.resting { return height }
        if s.notch != nil && showsNotice(s) { return widest }
        if hearing(s) { return s.heard.isEmpty && s.heardText.isEmpty ? (s.buttonTalk ? 360 : short) : widest }
        // One block with the result over it.
        if showsReceipt(s) { return cardStep(s) }
        if s.voice == .notHeard { return short }
        if s.phase.working { return expanded(s) ? widest : short }
        return asksWide(s) ? widest : hung(s)
    }

    /// The hint of the empty box, or a short result with its buttons, is cut in
    /// the shortest step under the camera.
    private static func hung(_ s: Store) -> CGFloat { s.notch == nil ? short : 360 }

    /// The result card, and the bar under it: short while both its lines are.
    static func cardWidth(_ s: Store) -> CGFloat { atCamera(s, cardStep(s)) }

    private static func cardStep(_ s: Store) -> CGFloat {
        // The heard sentence open for typing has the whole width.
        if s.correcting || asksWide(s) { return widest }
        return (s.receipt?.summary.count ?? 0) <= 24 && s.heardText.count <= 26 ? hung(s) : widest
    }

    /// The request needs the room: a long draft, or something beside it.
    private static func asksWide(_ s: Store) -> Bool {
        s.selection != nil || s.mode != .act || s.draft.count > 22
    }

    static func showsReceipt(_ s: Store) -> Bool {
        s.showReceipt && s.receipt != nil && !s.phase.working && s.hold == nil
    }

    /// A question with Go and Cancel on its card needs no bar under it, unless
    /// there is speech to show or words are half typed: taking their field
    /// away would leave Return to press Go. A result stands alone too. The
    /// shortcut brings the bar under either.
    static func showsBar(_ s: Store) -> Bool {
        if showsReceipt(s) {
            return s.asking || s.correcting || hearing(s) || s.voice == .notHeard || asksWide(s) || !s.draft.isEmpty
        }
        return s.hold == nil || s.holdKind == "needs_you" || s.asking || hearing(s) || s.voice == .notHeard || !s.draft.isEmpty
    }

    /// Everything that can be done to a running task, not only Stop.
    static func expanded(_ s: Store) -> Bool {
        s.opened || s.hold != nil || s.phase == .paused || s.correcting || !s.draft.isEmpty || s.mode == .guide
    }

    static func hearing(_ s: Store) -> Bool {
        s.voice == .listening || (s.voice == .recognising && s.step == 0) || s.phase == .listening
    }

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
    /// Open the bar to ask: the resting mark, or the button on a result.
    var wake: () -> Void = {}
    /// The pointer came to the mark at the camera, or left it.
    var peek: (Bool) -> Void = { _ in }
    /// The pointer came to the narrow pill at the camera, or left it.
    var widen: (Bool) -> Void = { _ in }
    var relayout: () -> Void = {}
    /// Where its pieces are now: the core must not click there.
    var drawn: ([CGRect]) -> Void = { _ in }
    /// The microphone button: start talking, or send what was said.
    var talk: () -> Void = {}
    var cancelTalk: () -> Void = {}
    /// Open the heard sentence for typing, and what came of it (nil: nothing).
    var correct: () -> Void = {}
    var corrected: (String?) -> Void = { _ in }
    var undoHeard: () -> Void = {}
    @FocusState private var focused: Bool
    @AppStorage("voice") private var voiceOn = true
    @AppStorage("handsFree") private var handsFree = false
    @AppStorage("gameChoice") private var gameChoice = "auto"
    /// The microphone is open but nothing has come from it for a while.
    @State private var noSound = false

    /// The words now, or on their way: the bar shows the voice, not a field.
    /// Once a task has acted, late words must not hide what it does.
    private var hearing: Bool { Self.hearing(store) }

    var body: some View {
        BarPin(hung: store.notch != nil) {
            if store.compact && store.phase.working && store.hold == nil {
                mini
            } else if store.resting {
                rest
            } else {
                full
            }
        }
        // The glass is dark whatever the Mac's appearance: placeholders and
        // buttons must be the light ones.
        .environment(\.colorScheme, .dark)
        .onPreferenceChange(DrawnPieces.self) { drawn($0) }
    }

    /// The mark at the camera answers the pointer at once, before it opens.
    @State private var swollen = false

    /// The bar at rest: its mark, in the bar's own place.
    private var rest: some View {
        Group {
            if let notch = store.notch {
                Button(action: wake) {
                    if store.narrow {
                        line(notch, Color(white: 0.6), moving: false)
                    } else {
                        BarMark(phase: .idle, voice: .off, ok: true)
                            .padding(.trailing, 6)
                            .frame(width: notch.width + 2 * NotchPlace.restSide, height: notch.height, alignment: .trailing)
                            .contentShape(Rectangle())
                    }
                }
                .buttonStyle(.plain)
                .padding(.bottom, swollen ? 4 : 0)
                .hangs(radius: 11)
                // It grows into its own margin: the panel keeps its size.
                .padding(.bottom, (swollen ? -4 : 0) - (store.narrow ? NotchPlace.lip : 0))
                .animation(NSWorkspace.shared.accessibilityDisplayShouldReduceMotion ? nil : .spring(duration: 0.2, bounce: 0.2), value: swollen)
                .onHover { swollen = $0; peek($0) }
                .onDisappear { swollen = false }
            } else {
                Button(action: wake) {
                    BarMark(phase: .idle, voice: .off, ok: true)
                        .frame(width: Self.height, height: Self.height)
                        .contentShape(Circle())
                }
                .buttonStyle(.plain)
                .barGlass(radius: Self.height / 2)
            }
        }
        .help(L("Ask Oxidive") + (voiceOn ? "\n" + L(VoiceMode.hint(handsFree ? "hands" : "push", tap: VoiceMode.tapKey, off: VoiceMode.offKey)) : ""))
        .accessibilityLabel(L("Ask Oxidive"))
        .frame(width: Self.widest)
        .padding(edges, Self.margin)
    }

    /// The shape with no room beside the camera.
    private func line(_ notch: CGSize, _ color: Color, moving: Bool) -> some View {
        NotchLine(color: color, moving: moving)
            .padding(.bottom, 2)
            .frame(width: notch.width, height: notch.height + NotchPlace.lip, alignment: .bottom)
            .contentShape(Rectangle())
    }

    /// Clear room on all sides, but not between the hanging bar and the edge.
    private var edges: Edge.Set { store.notch == nil ? .all : [.horizontal, .bottom] }

    @State private var pillHover = false

    /// The small pill: state, step and Stop. Click it to bring the bar back.
    /// Hovering shows the last steps under it.
    private var mini: some View {
        VStack(alignment: store.notch == nil ? .trailing : .center, spacing: 4) {
            if store.notch == nil { pillSteps }
            if let notch = store.notch {
                if store.narrow { narrowPill(notch) } else { hangingPill(notch) }
            } else {
                miniPill
            }
            if store.notch != nil { pillSteps }
        }
        .onHover { h in
            widen(h)
            // First the pill itself: the steps come once it is wide.
            pillHover = h && !store.narrow
            // Once SwiftUI has laid the list out, fit the panel to it.
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.05) { relayout() }
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.2) { relayout() }
        }
        .onChange(of: store.widened) { _, wide in
            guard wide else { return }
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.5) {
                guard store.widened else { return }
                pillHover = true
                DispatchQueue.main.asyncAfter(deadline: .now() + 0.05) { relayout() }
            }
        }
        .fixedSize()
    }

    /// The last steps, while the pointer is on the pill.
    @ViewBuilder private var pillSteps: some View {
        if pillHover && !(store.recorder.isEmpty && store.plan.isEmpty && store.heardText.isEmpty) {
            VStack(alignment: .leading, spacing: 3) {
                if !store.heardText.isEmpty && !hearing {
                    Text("“\(store.heardText)”").font(.system(size: 11, weight: .medium)).foregroundStyle(.white.opacity(0.9)).lineLimit(3)
                        .fixedSize(horizontal: false, vertical: true)
                        .padding(.bottom, store.plan.isEmpty && store.recorder.isEmpty ? 0 : 3)
                        .accessibilityLabel(L("Heard") + ": " + store.heardText)
                }
                if !store.plan.isEmpty {
                    Text(L("Plan")).font(.system(size: 10, weight: .semibold)).foregroundStyle(Theme.dim)
                    ForEach(Array(store.plan.prefix(8).enumerated()), id: \.offset) { _, step in
                        Text(step).font(.system(size: 11)).foregroundStyle(.white.opacity(0.7)).lineLimit(1)
                    }
                    if !store.recorder.isEmpty {
                        Text(L("Done so far")).font(.system(size: 10, weight: .semibold)).foregroundStyle(Theme.dim).padding(.top, 3)
                    }
                }
                // Its sentence is above; the pill lists what was done.
                ForEach(store.recorder.filter { !["listen", "heard", "local_words"].contains($0.action) }.suffix(5)) { st in
                    HStack(spacing: 6) {
                        Image(systemName: st.ok ? "checkmark" : "xmark").font(.system(size: 8, weight: .bold))
                            .foregroundStyle(st.ok ? Theme.teal : Theme.amber).frame(width: 10)
                        Text(st.plain)
                            .font(.system(size: 11)).foregroundStyle(.white.opacity(0.85)).lineLimit(1)
                    }
                }
            }
            .padding(.horizontal, 12).padding(.vertical, 8)
            // The panel is measured with no width proposed: without an
            // ideal one a sentence that wraps came out a line too short
            // and pushed the pill out of the panel.
            .frame(idealWidth: 300, maxWidth: 300, alignment: .leading)
            .barGlass(radius: 12)
            .contentShape(Rectangle())
            .onTapGesture { setCompact(false) }
            .padding(.horizontal, 12)
            .padding(.bottom, store.notch == nil ? 0 : 12)
        }
    }

    /// The pill where icons are close to the camera. The pointer on it brings
    /// Stop; a click opens the bar, which has Stop too.
    private func narrowPill(_ notch: CGSize) -> some View {
        Button { setCompact(false) } label: {
            line(notch, store.voice == .notHeard ? Theme.amber : Theme.color(store.phase), moving: store.phase != .paused)
        }
        .buttonStyle(.plain)
        .help(L(store.voice == .notHeard ? "Didn't catch that" : store.status) + "\n" + L("Show the whole bar (Option+Space)"))
        .accessibilityLabel(L("Show the whole bar"))
        .accessibilityAction(named: Text(L("Stop")), stop)
        .hangs(radius: 11)
        .padding(.horizontal, 12).padding(.bottom, 12)
    }

    /// The pill round the camera: the mark on its left, Stop on its right,
    /// nothing under it. The steps come under the pointer.
    private func hangingPill(_ notch: CGSize) -> some View {
        HStack(spacing: 8) {
            Button { setCompact(false) } label: {
                HStack(spacing: 8) {
                    BarMark(phase: store.phase, voice: store.voice, ok: true, scale: 0.85)
                    Spacer(minLength: 0)
                }
                .frame(maxHeight: .infinity)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .help(L(store.voice == .notHeard ? "Didn't catch that" : store.status) + "\n" + L("Show the whole bar (Option+Space)"))
            .accessibilityLabel(L("Show the whole bar"))
            stopButton(size: 20)
        }
        .padding(.horizontal, 10)
        .frame(width: notch.width + 2 * NotchPlace.pillSide, height: notch.height)
        .hangs(radius: 11)
        .padding(.horizontal, 12).padding(.bottom, 12)
    }

    private var miniPill: some View {
        HStack(spacing: 8) {
            Button { setCompact(false) } label: {
                HStack(spacing: 8) {
                    BarMark(phase: store.phase, voice: store.voice, ok: true, scale: 0.85)
                    if hearing {
                        VoiceWave(bars: 15, height: 16)
                    } else {
                        Text(L(store.voice == .notHeard ? "Didn't catch that" : store.status))
                            .font(.system(size: 12, weight: .medium)).foregroundStyle(.white).lineLimit(1)
                            .frame(maxWidth: 210, alignment: .leading)
                        if store.gameActive { gameMark }
                        if store.step > 0 { Text("\(store.step)").font(.system(size: 11).monospacedDigit()).foregroundStyle(Theme.dim) }
                    }
                }
                .frame(maxHeight: .infinity)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .help(L("Show the whole bar (Option+Space)"))
            .accessibilityLabel(L("Show the whole bar"))
            stopButton(size: 20)
        }
        .padding(.leading, 8).padding(.trailing, 7)
        .frame(height: 34)
        .barGlass(radius: 17, edge: Theme.color(store.phase))
        .overlay { if hearing { VoiceEdge() } }
        .padding(12)
        .fixedSize()
    }

    private var full: some View {
        Group {
            if let notch = store.notch {
                VStack(spacing: 2) { downwards }
                    .environment(\.inHangingBar, true)
                    .padding(.top, notch.height).padding([.horizontal, .bottom], 4)
                    .frame(minWidth: notch.width + 2 * NotchPlace.restSide)
                    .hangs(radius: 16)
                    // The widest pieces keep the black on both sides of them.
                    .frame(width: Self.atCamera(store, Self.widest) + 16)
            } else {
                VStack(spacing: 8) {
                    noticePiece
                    cardPiece
                    saidPiece
                    if Self.showsBar(store) { pill }
                }
                .frame(width: Self.widest)
            }
        }
        .padding(edges, Self.margin)
        .onAppear { focused = true }
        // The bar under a card comes and goes with the words in it.
        .onChange(of: Self.showsBar(store)) { _, _ in DispatchQueue.main.async { relayout() } }
        .task(id: store.voice) {
            // Two seconds of an open microphone without a sound is a wrong or
            // muted input far more often than a pause: say so while the key
            // is still down.
            noSound = false
            guard store.voice == .listening else { return }
            let opened = Date().timeIntervalSinceReferenceDate
            while !Task.isCancelled {
                try? await Task.sleep(for: .milliseconds(250))
                let quiet = VoiceMeter.shared.lastSpeech < opened && Date().timeIntervalSinceReferenceDate - opened > 2
                if quiet != noSound { noSound = quiet }
            }
        }
    }

    /// Under the camera the bar stands still and the rest opens under it.
    @ViewBuilder private var downwards: some View {
        if Self.showsBar(store) { pill }
        saidPiece
        cardPiece
        noticePiece
    }

    @ViewBuilder private var noticePiece: some View {
        if let note = store.notice, Self.showsNotice(store) {
            HStack(spacing: 8) {
                Image(systemName: "info.circle.fill").foregroundStyle(Theme.amber)
                Text(note).font(.system(size: 12)).foregroundStyle(.white).lineLimit(3)
                Spacer(minLength: 0)
                Button { store.notice = nil } label: { Image(systemName: "xmark").font(.system(size: 9, weight: .bold)) }
                    .buttonStyle(.plain).foregroundStyle(Theme.dim).accessibilityLabel(L("Dismiss note"))
            }
            .padding(.horizontal, 14).padding(.vertical, 9)
            .frame(width: store.notch == nil ? nil : Self.width(store))
            .barGlass(radius: 14, edge: Theme.amber.opacity(0.5))
        }
    }

    @ViewBuilder private var cardPiece: some View {
        if let hold = store.hold {
            HoldCard(width: store.notch == nil ? nil : Self.atCamera(store, Self.widest), text: L(hold), about: store.holdAbout, request: store.heardText.isEmpty ? store.task : store.heardText, needsYou: store.holdKind == "needs_you", pay: store.holdPay, countdown: HoldCard.seconds(store.holdKind), answer: answer)
        } else if let r = store.receipt, Self.showsReceipt(store) {
            ReceiptCard(receipt: r, heard: store.correcting ? "" : store.heardText, undo: undo, details: details, saveRecipe: saveRecipe, correct: store.canCorrect && !store.correcting ? correct : nil, width: Self.cardWidth(store), ask: Self.showsBar(store) ? nil : wake, dismiss: { store.showReceipt = false })
        }
    }

    @ViewBuilder private var saidPiece: some View {
        if store.correcting {
            HeardEditor(heard: store.heardText, adds: store.heardAdds && store.phase.working, relayout: relayout, finish: corrected)
                .frame(width: store.notch == nil ? nil : Self.width(store))
        } else if let words = store.undoAsk {
            UndoLine(text: words, width: Self.width(store), undo: undoHeard)
        } else if Self.showsHeard(store) {
            HeardLine(text: store.heardText, command: store.heardCommand, leftBehind: store.leftBehind, width: Self.width(store), correct: store.canCorrect ? correct : nil)
        }
    }

    /// What was heard stays over the bar while the task runs. The receipt
    /// carries it afterwards.
    private static func showsHeard(_ s: Store) -> Bool {
        guard !s.heardText.isEmpty, !hearing(s), s.hold == nil else { return false }
        return s.phase.working || (s.phase == .done && !(s.showReceipt && s.receipt != nil))
    }

    private static func showsNotice(_ s: Store) -> Bool { s.notice != nil && !s.phase.working }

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
        if !t.isEmpty {
            submit(t)
        } else if store.hold != nil {
            // Return in the empty box says yes; QuestionGuard has let it by.
            answer(true)
        } else if store.phase == .paused {
            // Return in the empty box goes on with a paused task.
            pauseOrResume()
        }
    }

    private var pill: some View {
        HStack(spacing: 10) {
            // The card over it already says how the task ended.
            BarMark(phase: Self.showsReceipt(store) ? .idle : store.phase, voice: store.voice, ok: store.receipt.map { $0.outcome == "done" } ?? true)
                .help(L("Drag to move the bar"))
            if hearing {
                hearingRow.transition(.opacity)
            } else if store.voice == .notHeard {
                notHeardRow.transition(.opacity)
            } else if store.phase.working {
                workingRow.transition(.opacity)
            } else {
                askRow.transition(.opacity)
            }
        }
        .padding(.leading, 11).padding(.trailing, 9)
        .frame(width: Self.width(store), height: store.notch == nil ? Self.height : 32)
        .barGlass(radius: Self.height / 2, edge: edge)
        // Under the camera it would touch the camera; the mark and the wave say it.
        .overlay { if hearing && store.voice != .recognising && store.notch == nil { VoiceEdge().transition(.opacity) } }
        .animation(.easeOut(duration: 0.16), value: store.voice)
        .animation(.easeOut(duration: 0.16), value: store.phase)
        .animation(.easeOut(duration: 0.16), value: Self.width(store))
    }

    private var edge: Color? {
        if store.voice == .notHeard { return Theme.amber }
        return store.phase.working ? Theme.color(store.phase) : nil
    }

    /// While the key is down (or a hands-free turn runs) and until the words
    /// are in: the words so far, and bars that move with the voice.
    @ViewBuilder private var hearingRow: some View {
        let words = store.heardText.isEmpty ? store.heard : store.heardText
        if store.voice == .recognising {
            Text(words.isEmpty ? L("Working out what you said…") : words)
                .font(.system(size: 14)).foregroundStyle(.white.opacity(0.75)).lineLimit(1).truncationMode(.head)
            Spacer(minLength: 8)
        } else {
            Text(!words.isEmpty ? words : noSound ? L("No sound from the microphone") : L("Listening…"))
                .font(.system(size: 14, weight: .medium))
                .foregroundStyle(noSound && words.isEmpty ? Theme.amber : .white)
                // The newest words are the ones to check.
                .lineLimit(1).truncationMode(.head)
                .contentTransition(.opacity)
            Spacer(minLength: 8)
            // The words need the room more than the wave does.
            if !(noSound && words.isEmpty) {
                VoiceWave(bars: words.isEmpty ? 21 : store.buttonTalk ? 9 : 15, height: 22)
            }
        }
        if store.buttonTalk && store.voice != .recognising {
            // No key to let go of: the same button place sends it, and the
            // cross drops it.
            HStack(spacing: 6) {
                BarButton(icon: "xmark", label: L("Cancel, send nothing") + " (Esc)", action: cancelTalk)
                BarButton(icon: "arrow.up", label: L("Send what you said") + " (⌘D)", tint: .black, fill: Theme.teal, action: talk)
            }
        } else if store.phase.working {
            stopButton(size: 26)
        }
    }

    /// Without voice there is nothing to press. Hands-free listens by itself,
    /// and the button takes a request that has long pauses in it.
    private var showsMic: Bool { voiceOn }

    private func micButton(fill: Color?) -> some View {
        BarButton(icon: "mic.fill", label: L("Talk: click, speak, click again to send") + " (⌘D)", glyph: 12, tint: .white.opacity(0.9), fill: fill, action: talk)
            .keyboardShortcut("d", modifiers: .command)
    }

    @ViewBuilder private var notHeardRow: some View {
        Text(L("Didn't catch that")).font(.system(size: 13, weight: .medium)).foregroundStyle(.white).lineLimit(1)
            .help(handsFree ? L("Please say it again.") : L("Click the microphone or hold Right Option to say it again."))
        Spacer(minLength: 4)
        if showsMic { micButton(fill: .white.opacity(0.14)) }
        if store.phase.working { stopButton(size: 26) }
    }

    @ViewBuilder private var workingRow: some View {
        if Self.expanded(store) { controlRow } else { statusRow }
    }

    /// What it is doing, how long, and Stop. Click it for the rest.
    @ViewBuilder private var statusRow: some View {
        Button { setCompact(false) } label: {
            HStack(spacing: 8) {
                Text(L(store.status)).font(.system(size: 13, weight: .medium)).foregroundStyle(.white).lineLimit(1)
                    .contentTransition(.opacity)
                    .animation(.easeOut(duration: 0.15), value: store.status)
                Spacer(minLength: 0)
                if store.gameActive { gameMark }
                Text(Self.clock(store.elapsedMs))
                    .font(.system(size: 11).monospacedDigit()).foregroundStyle(.white.opacity(0.6))
            }
            .frame(maxHeight: .infinity)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .help(L("Show the whole bar (Option+Space)"))
        .accessibilityHint(L("Show the whole bar"))
        stopButton(size: 26)
    }

    /// Only for a question that waits for words, or when the shortcut asked
    /// for the box: it takes the keyboard with it, and the user may be typing
    /// somewhere else.
    private func takeAnswer() {
        if store.hold != nil && (store.holdKind == "needs_you" || store.asking) { focused = true }
    }

    @ViewBuilder private var controlRow: some View {
        VStack(alignment: .leading, spacing: 0) {
            Text(L(store.status)).font(.system(size: 12, weight: .medium)).foregroundStyle(.white).lineLimit(1)
                .contentTransition(.opacity)
                .animation(.easeOut(duration: 0.15), value: store.status)
            // Words typed here reach the model with the next look;
            // stop, pause, resume, go and cancel act at once.
            TextField("", text: $store.draft, prompt: hint(store.heardText.isEmpty && store.hold == nil && store.notch == nil ? store.task : L("Add to the task")))
                .textFieldStyle(.plain)
                .font(.system(size: 11))
                .foregroundStyle(.white.opacity(0.85))
                .onSubmit(send)
                .focused($focused)
                .onChange(of: store.hold) { _, h in if h != nil { takeAnswer() } }
                .onChange(of: store.asking) { _, on in if on { takeAnswer() } }
                // The short bar has no box: a question brings a new one.
                .onAppear { takeAnswer() }
                .accessibilityLabel(L("Add to the task"))
        }
        Spacer(minLength: 4)
        if store.gameActive { gameMark }
        Text("\(store.step) · \(Self.clock(store.elapsedMs))")
            .font(.system(size: 11).monospacedDigit()).foregroundStyle(.white.opacity(0.6))
            .help("Step \(store.step)")
        HStack(spacing: 2) {
            if showsMic && !store.correcting { micButton(fill: nil) }
            // A question is up: there is nothing to pause, and the bar stays.
            if store.hold == nil {
                BarButton(icon: store.phase == .paused ? "play.fill" : "pause.fill", label: L(store.phase == .paused ? "Resume" : "Pause"), action: pauseOrResume)
                BarButton(icon: "arrow.down.right.and.arrow.up.left", label: L(store.notch == nil ? "Shrink to a small pill in the corner" : "Shrink to a small pill"), action: { setCompact(true) })
            }
        }
        stopButton(size: 26)
    }

    @ViewBuilder private var askRow: some View {
        let empty = store.draft.trimmingCharacters(in: .whitespaces).isEmpty
        if let sel = store.selection {
            // The selected text goes with the task; x drops it.
            HStack(spacing: 4) {
                Image(systemName: "text.quote").font(.system(size: 9))
                Text(sel.replacingOccurrences(of: "\n", with: " ")).lineLimit(1).truncationMode(.tail).frame(maxWidth: 150, alignment: .leading)
                Button { store.selection = nil } label: { Image(systemName: "xmark").font(.system(size: 8, weight: .bold)) }
                    .buttonStyle(.plain)
                    .accessibilityLabel(L("Don't send the selected text"))
            }
            .font(.system(size: 11)).foregroundStyle(Theme.teal)
            .padding(.horizontal, 7).padding(.vertical, 3)
            .background(Capsule().fill(Theme.teal.opacity(0.14)))
            .help("Selected in \(store.selectionApp): sent with your task")
        }
        TextField("", text: $store.draft)
            .textFieldStyle(.plain)
            .font(.system(size: store.notch == nil ? 14 : 13))
            .foregroundStyle(.white)
            .focused($focused)
            .onAppear { if store.asking { focused = true } }
            .onSubmit(send)
            .onExitCommand(perform: hide)
            // Up and Down step through earlier tasks, as in a terminal.
            .onKeyPress(.upArrow) { recall(1); return .handled }
            .onKeyPress(.downArrow) { recall(-1); return .handled }
            .onKeyPress(.tab) { cycleMode(); return .handled }
            .accessibilityLabel(askHint)
            // Drawn here, not as the field's own prompt: with the keyboard in
            // the field, AppKit draws the prompt in its dark grey.
            .background(alignment: .leading) {
                if store.draft.isEmpty {
                    Text(askHint).font(.system(size: store.notch == nil ? 14 : 13)).foregroundStyle(.white.opacity(0.6)).lineLimit(1)
                        .allowsHitTesting(false).accessibilityHidden(true)
                }
            }
        // Always on, not only for the next game: worth seeing.
        if gameChoice == "on" { gameMark }
        // One small mode button: click (or Tab) to change. Act is
        // just an icon; Guide and Dry run show their name in amber.
        Button(action: cycleMode) {
            HStack(spacing: 4) {
                Image(systemName: store.mode.icon).font(.system(size: 12))
                if store.mode != .act { Text(store.mode.title).font(.system(size: 11, weight: .medium)) }
            }
            .foregroundStyle(store.mode == .act ? Color.white.opacity(0.6) : Theme.amber)
            .padding(.horizontal, store.mode == .act ? 0 : 9)
            .frame(minWidth: 26, minHeight: 26)
            .background(Capsule().fill(store.mode == .act ? Color.clear : Theme.amber.opacity(0.16)))
            .contentShape(Capsule())
        }
        .buttonStyle(.plain)
        .help("Mode: \(store.mode.title). Click or press Tab to change: Act does it, Guide shows you how, Dry run only plans.")
        .accessibilityLabel("Mode \(store.mode.title)")
        // Send appears with the first letter: an empty bar has nothing to send.
        if !empty {
            BarButton(icon: "arrow.up", label: L("Start task"), tint: .black, fill: Theme.teal, action: send)
                .transition(.scale(scale: 0.5).combined(with: .opacity))
        } else if showsMic {
            micButton(fill: .white.opacity(0.14))
        }
    }

    /// Game mode is on.
    private var gameMark: some View {
        Image(systemName: "gamecontroller.fill").font(.system(size: 11)).foregroundStyle(Theme.teal)
            .help(L("Game mode is on")).accessibilityLabel(L("Game mode is on"))
    }

    private var askHint: String {
        if store.selection != nil { return L("What to do with it?") }
        switch store.mode {
        // One line says both ways to ask.
        case .act: return L(!voiceOn ? "Ask Oxidive…" : handsFree ? "Just speak, or type" : "Type, or hold right ⌥ to talk")
        case .guide: return L("Guide me: what should I do?")
        case .dry_run: return L("Dry run: plan without touching")
        }
    }

    /// "4.2s", and "2:04" from a minute on.
    static func clock(_ ms: Int) -> String {
        ms < 60_000 ? String(format: "%.1fs", Double(ms) / 1000) : String(format: "%d:%02d", ms / 60_000, ms / 1000 % 60)
    }

    private func hint(_ text: String) -> Text {
        Text(text).foregroundStyle(.white.opacity(0.6))
    }

    private func stopButton(size: CGFloat) -> some View {
        BarButton(icon: "stop.fill", label: L("Stop"), size: size, glyph: size * 0.36, tint: .white, fill: Color(red: 0.86, green: 0.24, blue: 0.22), action: stop)
    }
}

/// What Oxidive heard, over the bar: a wrong word shows at once, before the
/// task has gone far. Click it to put it right.
struct HeardLine: View {
    var text: String
    /// What the words became, when a local command took them.
    var command: String?
    /// Actions of the first try, when this is the corrected sentence.
    var leftBehind = 0
    /// The bar's width: never narrower than the bar under it.
    var width: CGFloat = 0
    /// Nil when there is nothing left to correct.
    var correct: (() -> Void)?
    @State private var hover = false
    @Environment(\.inHangingBar) private var hanging

    var body: some View {
        Button { correct?() } label: {
            VStack(alignment: .leading, spacing: 3) {
                // The command beside the words, or under them when both are long.
                ViewThatFits(in: .horizontal) {
                    HStack(spacing: 6) { words; became; pencil }
                    VStack(alignment: .leading, spacing: 3) {
                        HStack(spacing: 6) { words; pencil }
                        HStack(spacing: 6) { became }
                    }
                }
                if leftBehind > 0 {
                    Text(String(format: L("Done before the correction and kept: %d"), leftBehind))
                        .font(.system(size: 11)).foregroundStyle(Theme.amber)
                }
            }
            .font(.system(size: 12))
            .padding(.horizontal, 12).padding(.vertical, 5)
            // Under the camera it wraps: the row over it is just as wide.
            .frame(width: hanging ? width : nil, alignment: .leading)
            .frame(minWidth: width, alignment: .leading)
            .barGlass(radius: 13)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .onHover { hover = $0 }
        .contextMenu {
            Button(L("Copy what was heard")) {
                NSPasteboard.general.clearContents()
                NSPasteboard.general.setString(text, forType: .string)
            }
        }
        .help(correct == nil ? "" : L("Heard wrong? Click to correct it"))
        .accessibilityLabel(L("Heard") + ": " + text)
        .accessibilityHint(correct == nil ? "" : L("Heard wrong? Click to correct it"))
        .transition(.opacity)
    }

    @ViewBuilder private var words: some View {
        Image(systemName: "waveform").font(.system(size: 10, weight: .semibold)).foregroundStyle(Theme.teal)
        Text("“\(text)”").foregroundStyle(.white.opacity(0.9)).lineLimit(3).multilineTextAlignment(.leading)
    }

    @ViewBuilder private var pencil: some View {
        if correct != nil {
            Image(systemName: "pencil").font(.system(size: 11, weight: .semibold)).foregroundStyle(.white.opacity(hover ? 0.95 : 0.5))
        }
    }

    @ViewBuilder private var became: some View {
        if let command, !command.isEmpty {
            Image(systemName: "arrow.right").font(.system(size: 9, weight: .semibold)).foregroundStyle(.white.opacity(0.5))
            Text(command).foregroundStyle(Theme.teal).lineLimit(1)
        }
    }
}

/// "Hoàn tất" was heard: was it "hoàn tác"? One click undoes, waiting does
/// nothing. Looks like the heard sentence.
struct UndoLine: View {
    var text: String
    /// The bar's width: never narrower than the bar under it.
    var width: CGFloat = 0
    var undo: () -> Void
    @State private var hover = false

    var body: some View {
        Button(action: undo) {
            HStack(spacing: 6) {
                Image(systemName: "waveform").font(.system(size: 10, weight: .semibold)).foregroundStyle(Theme.teal)
                Text("“\(text)”").foregroundStyle(.white.opacity(0.9)).lineLimit(1)
                Image(systemName: "arrow.uturn.backward").font(.system(size: 11, weight: .semibold)).foregroundStyle(.white.opacity(hover ? 0.95 : 0.6))
                Text(L("Did you mean undo?")).foregroundStyle(Theme.teal)
            }
            .font(.system(size: 12))
            .padding(.horizontal, 12).padding(.vertical, 6)
            .frame(minWidth: width, alignment: .leading)
            .barGlass(radius: 13)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .onHover { hover = $0 }
        .transition(.opacity)
    }
}

/// The heard sentence, open for typing. Return runs it, Esc leaves it.
struct HeardEditor: View {
    var heard: String
    /// The words were added to a running task: only they are sent again.
    var adds = false
    var relayout: () -> Void = {}
    var finish: (String?) -> Void
    @State private var text: String
    @FocusState private var focused: Bool
    @Environment(\.inHangingBar) private var hanging

    init(heard: String, adds: Bool = false, relayout: @escaping () -> Void = {}, finish: @escaping (String?) -> Void) {
        self.heard = heard
        self.adds = adds
        self.relayout = relayout
        self.finish = finish
        _text = State(initialValue: heard)
    }

    private var empty: Bool { text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty }

    var body: some View {
        VStack(alignment: .leading, spacing: 5) {
            HStack(alignment: .center, spacing: 8) {
                Image(systemName: "pencil").font(.system(size: 12, weight: .semibold)).foregroundStyle(Theme.teal)
                TextField("", text: $text, axis: .vertical)
                    .textFieldStyle(.plain).font(.system(size: hanging ? 13 : 14)).foregroundStyle(.white)
                    .lineLimit(1...4)
                    .focused($focused)
                    .onSubmit { if !empty { finish(text) } }
                    .onExitCommand { finish(nil) }
                    .accessibilityLabel(L("Correct what was heard"))
                BarButton(icon: "xmark", label: L("Leave it as it was"), action: { finish(nil) })
                BarButton(icon: adds ? "arrow.up" : "arrow.clockwise", label: L(adds ? "Send the correction" : "Run again"), tint: .black, fill: Theme.teal.opacity(empty ? 0.4 : 1), action: { finish(text) })
                    .disabled(empty)
            }
            Text(L(adds ? "Return sends the correction · Esc leaves it as it was" : "Return runs it again · Esc leaves it as it was"))
                .font(.system(size: 11)).foregroundStyle(.white.opacity(0.6)).padding(.leading, 20)
        }
        .padding(.leading, 13).padding(.trailing, 9).padding(.vertical, 9)
        .barGlass(radius: 16, edge: Theme.teal.opacity(0.7))
        // The panel becomes the key window with the same click.
        .onAppear {
            DispatchQueue.main.async {
                focused = true
                // A new field selects everything, and the first letter typed
                // would wipe the sentence. The caret goes to its end.
                DispatchQueue.main.async {
                    guard let field = NSApp.windows.first(where: \.isKeyWindow)?.firstResponder as? NSTextView else { return }
                    field.setSelectedRange(NSRange(location: (field.string as NSString).length, length: 0))
                }
            }
        }
        // A sentence that wraps needs a taller panel.
        .onChange(of: text) { _, _ in DispatchQueue.main.async { relayout() } }
    }
}

/// The buttons of a question. The system's own prominent style turns grey in
/// a window that is not the active one, and after a spoken request the bar
/// never is.
struct GoButton: ButtonStyle {
    let fill: Color

    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .padding(.horizontal, 8).padding(.vertical, 2)
            .background(fill.opacity(configuration.isPressed ? 0.7 : 1), in: RoundedRectangle(cornerRadius: 5))
    }
}

/// What a held click spends, as the core read it from the page.
struct Pay: Equatable {
    var amount = ""
    /// The page (or the button) calls the amount the total.
    var total = false
    var method = ""
    /// The amount said yes to before it changed.
    var was = ""

    init(amount: String = "", total: Bool = false, method: String = "", was: String = "") {
        (self.amount, self.total, self.method, self.was) = (amount, total, method, was)
    }
    init?(_ any: Any?) {
        guard let e = any as? [String: Any] else { return nil }
        self.init(amount: e["amount"] as? String ?? "", total: e["total"] as? Bool ?? false, method: e["method"] as? String ?? "", was: e["was"] as? String ?? "")
    }

    /// "Total: $51.25 (was $41.25) · Visa ending in 4242". No amount read:
    /// say so, never guess.
    var line: String {
        var s = amount.isEmpty ? L("Could not read the amount. Check the page before you go on.") : (total ? L("Total") : L("Price shown")) + ": " + amount
        if !was.isEmpty { s += " (" + L("was") + " " + was + ")" }
        if !method.isEmpty { s += " · " + method }
        return s
    }
}

/// Waits on the user: a confirmation (Go or Cancel), or a hand-over for
/// something only they can do, such as a sign-in (Continue or Stop).
struct HoldCard: View {
    /// Nil: as wide as there is room.
    var width: CGFloat?
    var text: String
    /// The names of what it would change.
    var about = ""
    /// What the user asked for, in view while they decide.
    var request = ""
    var needsYou = false
    /// The amount and what pays, for a click that spends money.
    var pay: Pay?
    /// Seconds before a confirm card goes ahead by itself; 0 waits forever.
    /// Never applies to "needs you" cards.
    var countdown = 0
    var answer: (Bool) -> Void
    /// Only a "confirm" card may go ahead by itself. Hands-free tasks, and so
    /// all from a phone, ask with "confirm_unchecked".
    static func seconds(_ kind: String, _ d: UserDefaults = .standard) -> Int { kind == "confirm" ? max(0, d.object(forKey: "holdCountdown") as? Int ?? -1) : 0 }
    @State private var left = 0
    @State private var timer: Timer?
    /// Under the camera the box is over the card.
    @Environment(\.inHangingBar) private var hanging
    var body: some View {
        HStack(spacing: 12) {
            Image(systemName: needsYou ? "person.fill.questionmark" : "hand.raised.fill").foregroundStyle(Theme.amber)
            VStack(alignment: .leading, spacing: 2) {
                Text(needsYou ? L("Needs you:") + " " + text : text).font(.system(size: 14, weight: .semibold)).foregroundStyle(.white)
                    .lineLimit(2).truncationMode(.tail)
                if let pay {
                    Text(pay.line).font(.system(size: 13, weight: .semibold)).foregroundStyle(Theme.amber)
                        .fixedSize(horizontal: false, vertical: true)
                }
                if !about.isEmpty {
                    Text(about).font(.system(size: 13, weight: .medium)).foregroundStyle(.white).lineLimit(4).truncationMode(.middle)
                        .fixedSize(horizontal: false, vertical: true)
                }
                if !request.isEmpty {
                    Text("“\(request)”").font(.system(size: 12)).foregroundStyle(.white.opacity(0.85)).lineLimit(hanging ? 1 : 2)
                        .accessibilityLabel(L("You asked") + ": " + request)
                }
                // That it waits is said by the buttons; a clock that runs is not.
                if !hanging || needsYou || left > 0 { Text(needsYou ? L(hanging ? "Answer in the box above, or do it yourself on screen, then press Continue." : "Answer in the box below, or do it yourself on screen, then press Continue.")
                              : left > 0 ? String(format: L("Going ahead in %d s. Press Cancel to stop it."), left)
                              : L("Oxidive waits for you. It never goes ahead on its own."))
                    .font(.system(size: 11)).foregroundStyle(.white.opacity(0.6)) }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            HStack(spacing: 8) {
                Button { answer(false) } label: {
                    Text(needsYou ? L("Stop") : L("Cancel")).foregroundStyle(.white)
                }
                .buttonStyle(GoButton(fill: .white.opacity(0.16)))
                .keyboardShortcut(.cancelAction)
                // No default button: Return belongs to the box, where words may
                // be waiting that say something else.
                Button {
                    if QuestionGuard.shared.clickCounts(at: ProcessInfo.processInfo.systemUptime, byMouse: NSApp.currentEvent?.type == .leftMouseUp) { answer(true) }
                } label: {
                    Text(needsYou ? L("Continue") : left > 0 ? L("Go now") : L("Go")).foregroundStyle(.black)
                }
                .buttonStyle(GoButton(fill: needsYou ? Theme.teal : Theme.amber))
            }
            .fixedSize()
        }
        .padding(.horizontal, hanging ? 12 : 14).padding(.vertical, hanging ? 8 : 14)
        .frame(width: width)
        .barGlass(radius: 16, edge: Theme.amber)
        .onAppear { startCountdown() }
        .onChange(of: text) { _, _ in startCountdown() }
        .onChange(of: pay) { _, _ in startCountdown() }
        .onChange(of: about) { _, _ in startCountdown() }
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

/// The result, and Undo where the run can be reversed. The figures are under
/// the pointer and what is seldom needed is in a menu. It folds away with the
/// bar and comes back with it, until the next task or until dismissed.
struct ReceiptCard: View {
    var receipt: Store.Receipt
    /// The spoken request this answers, as it was heard.
    var heard = ""
    var undo: () -> Void
    var details: () -> Void
    var saveRecipe: () -> Void = {}
    /// Correct the heard sentence and run it again.
    var correct: (() -> Void)?
    /// As wide as the bar under it.
    var width = CommandBarView.widest
    /// Bring the bar back under the result. Nil while it is there.
    var ask: (() -> Void)?
    var dismiss: () -> Void
    @Environment(\.inHangingBar) private var hanging
    var body: some View {
        HStack(spacing: 10) {
            Image(systemName: receipt.outcome == "done" ? "checkmark.circle.fill" : "exclamationmark.circle.fill")
                .font(.system(size: 15))
                .foregroundStyle(receipt.outcome == "done" ? Theme.teal : Theme.amber)
                .help(caption)
                .accessibilityLabel(caption)
            VStack(alignment: .leading, spacing: 2) {
                Text(receipt.summary.isEmpty ? receipt.outcome.capitalized : receipt.summary)
                    .font(.system(size: 13, weight: .medium)).foregroundStyle(.white).lineLimit(4).textSelection(.enabled)
                if !heard.isEmpty {
                    Button { correct?() } label: {
                        HStack(spacing: 5) {
                            Text("“\(heard)”").foregroundStyle(.white.opacity(0.75)).lineLimit(hanging ? 1 : 2).multilineTextAlignment(.leading)
                            if correct != nil { Image(systemName: "pencil").fontWeight(.semibold).foregroundStyle(.white.opacity(0.6)) }
                        }
                        .font(.system(size: 11)).contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .help(correct == nil ? "" : L("Heard wrong? Click to correct it"))
                    .accessibilityLabel(L("Heard") + ": " + heard)
                    .accessibilityHint(correct == nil ? "" : L("Heard wrong? Click to correct it"))
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            HStack(spacing: 0) {
                if receipt.undoSteps > 0 {
                    small("arrow.uturn.backward", receipt.undoPartial ? "Undo typing, switches and files" : "Undo this task", action: undo).accessibilityLabel(L("Undo"))
                }
                if !receipt.summary.isEmpty || receipt.actions > 0 { more }
                if let ask { small("plus.bubble", "Ask something else", action: ask) }
                small("xmark", "Dismiss", action: dismiss).accessibilityLabel(L("Dismiss"))
            }
        }
        .padding(.leading, 13).padding(.trailing, 7).padding(.vertical, 6)
        .frame(width: width)
        .barGlass(radius: 16)
    }

    private var more: some View {
        Menu {
            if !receipt.summary.isEmpty {
                Button(L("Copy the answer")) {
                    NSPasteboard.general.clearContents()
                    NSPasteboard.general.setString(receipt.summary, forType: .string)
                }
            }
            if receipt.actions > 0 { Button(L("Details"), action: details) }
            if receipt.actions > 0 && receipt.outcome == "done" { Button(L("Save as recipe"), action: saveRecipe) }
        } label: {
            Image(systemName: "ellipsis").font(.system(size: 12, weight: .semibold)).foregroundStyle(.white.opacity(0.7))
                .frame(width: 26, height: 26).contentShape(Circle())
        }
        .menuStyle(.button).buttonStyle(.plain).menuIndicator(.hidden).fixedSize()
        .help(L("More"))
        .accessibilityLabel(L("More"))
    }

    private func small(_ icon: String, _ help: String, action: @escaping () -> Void) -> some View {
        BarButton(icon: icon, label: L(help), glyph: 12, tint: .white.opacity(0.7), action: action)
    }

    var caption: String {
        var c = String(format: L("%d looks · %d actions · %.1f s"), receipt.looks, receipt.actions, receipt.secs)
        if !receipt.planners.isEmpty { c += " · " + receipt.planners.joined(separator: " → ") }
        if receipt.actions > 0 && receipt.undoSteps == 0 { c += " · " + L("nothing to undo") }
        if receipt.undoSteps > 0 && receipt.undoPartial { c += " · " + L("Undo covers typing, switches and files only") }
        return c
    }
}
