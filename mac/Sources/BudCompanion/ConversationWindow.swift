import AppKit
import SwiftUI
import UniformTypeIdentifiers

/// The whole conversation in a normal Mac window, for long replies and earlier messages. The
/// pet's bubble is for a glance; this is for reading. While it's open, bud talks here and the
/// bubble stays shut; closing it hands back to the bubble.
///
/// A plain titled window, not a panel: it takes focus like any app window, so you can read
/// and type in it. The pin keeps it above other apps, as the pet is, for when you want both.
@MainActor @Observable
final class ConversationWindow: NSObject, NSWindowDelegate {
    static let shared = ConversationWindow()

    @ObservationIgnored private var window: NSWindow?

    var windowOpen: Bool { Companion.shared.windowOpen }

    func toggle() {
        if windowOpen { window?.close() } else { show() }
    }

    func show(section: AppSection) {
        RedesignStore.shared.activeSection = section
        present()
    }

    func show() { show(section: .chat) }

    private func present() {
        let window = self.window ?? make()
        self.window = window
        Companion.shared.windowOpen = true
        // bud has no Dock icon, so it has to bring itself forward for the window to take typing.
        NSApp.activate()
        window.makeKeyAndOrderFront(nil)
    }

    func windowWillClose(_ notification: Notification) {
        let companion = Companion.shared
        companion.windowOpen = false
        // Back to the bubble, with whatever bud last said or still needs.
        companion.bubbleOpen = companion.hasBubbleContent
    }

    private func make() -> NSWindow {
        let window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 1120, height: 780),
            styleMask: [.titled, .closable, .miniaturizable, .resizable, .fullSizeContentView],
            backing: .buffered, defer: false)
        window.title = "bud"
        // The paper runs to the top edge; the traffic lights sit in our 38pt header bar.
        window.titlebarAppearsTransparent = true
        window.titleVisibility = .hidden
        window.isReleasedWhenClosed = false
        window.backgroundColor = NSColor(Paper.canvas)
        window.minSize = NSSize(width: 420, height: 520)
        window.delegate = self
        window.contentView = NSHostingView(rootView: StoneMainWindow(companion: Companion.shared, window: self).stoneAppearance())
        if !window.setFrameUsingName("BudStoneMainWindow") { window.center() }
        window.setFrameAutosaveName("BudStoneMainWindow")
        return window
    }
}

private struct StoneMainWindow: View {
    let companion: Companion
    let window: ConversationWindow
    let store = RedesignStore.shared
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var body: some View {
        VStack(spacing: 0) {
            HStack {
                Spacer()
                Button {
                    store.openInspector(store.inspector == .calendar ? .none : .calendar,
                                        reduceMotion: reduceMotion)
                } label: {
                    Image(systemName: "calendar")
                        .foregroundStyle(store.inspector == .calendar ? Paper.accent : Paper.inkSecondary)
                }
                .buttonStyle(IconButton(size: 28))
                .accessibilityLabel("Toggle calendar")
                .help("Calendar")
            }
            .padding(.trailing, 12)
            .frame(height: 38)
            GeometryReader { geometry in
                HStack(spacing: 0) {
                    StoneRail(store: store, activityID: companion.activeTasks.first.map { String($0.id) },
                              showsBrowser: store.inspector == .browser || companion.inspector?.target == .browser)
                    section
                        .frame(maxWidth: .infinity, maxHeight: .infinity)
                        .background { DitherBackdrop().allowsHitTesting(false) }
                    if geometry.size.width >= 680, store.inspector != .none {
                        dock
                            .transition(.move(edge: .trailing).combined(with: .opacity))
                    }
                }
                .overlay(alignment: .trailing) {
                    if geometry.size.width < 680, store.inspector != .none {
                        dock
                            .transition(.move(edge: .trailing).combined(with: .opacity))
                    }
                }
                .clipped()
                .animation(reduceMotion ? nil : .easeOut(duration: 0.14), value: store.inspector != .none)
            }
        }
        .ignoresSafeArea(.container, edges: .top)
        .foregroundStyle(Paper.inkPrimary)
        .background(Paper.canvas.ignoresSafeArea())
        .onChange(of: companion.inspector?.target, initial: true) { old, new in
            if let new {
                store.openInspector(route(new), reduceMotion: reduceMotion)
            } else if let old, store.inspector == route(old) {
                closeInspector()
            }
        }
        .onChange(of: store.inspector) { _, selection in
            if let current = companion.inspector, route(current.target) == selection { return }
            switch selection {
            case .browser:
                companion.openBrowserView()
            case .routine(let id):
                companion.openRoutines(id.isEmpty ? nil : id)
            default:
                companion.closeInspector()
            }
            if (selection == .browser || isRoutine(selection)), companion.inspector == nil {
                store.closeInspector(reduceMotion: reduceMotion)
            }
        }
    }

    private func isRoutine(_ selection: DockedInspector) -> Bool {
        if case .routine = selection { return true }
        return false
    }

    @ViewBuilder private var section: some View {
        switch store.activeSection {
        case .home:
            HomeView(companion: companion, store: store, onSendPrompt: sendPromptFromHome)
        case .chat:
            ConversationView(companion: companion, window: window)
        case .routines:
            RoutinesScreen(companion: companion, store: store)
        case .settings:
            StoneSettingsScreen(companion: companion, store: store, onboarding: .shared,
                                onTogglePet: AppDelegate.shared?.togglePet,
                                petVisible: AppearanceSettings.shared.showPet)
        }
    }

    private func sendPromptFromHome(_ prompt: String, chips: [ComposerChip]) {
        store.activeSection = .chat
        companion.write(.ask)
        companion.replyingTo = nil
        let message = ([prompt] + chips.map(\.text)).filter { !$0.isEmpty }.joined(separator: "\n")
        companion.send(spoken: message)
    }

    private func route(_ target: InspectorSelection.Target) -> DockedInspector {
        switch target {
        case .attachment(_, let id): .attachment(id)
        case .browser: .browser
        case .routine(_, let id, _): .routine(id ?? "")
        case .source(let source): .citation(String(describing: source))
        case .delivery(_, let job): .activity(job)
        }
    }

    private func closeInspector() {
        store.closeInspector(reduceMotion: reduceMotion)
        companion.closeInspector()
    }

    private var dock: some View {
        inspectorContent
            .frame(width: 360)
            .frame(maxHeight: .infinity)
            .background(Paper.canvas)
            .overlay(alignment: .leading) { Paper.hairline.frame(width: 1) }
    }

    @ViewBuilder private var inspectorContent: some View {
        switch store.inspector {
        case .calendar: CalendarDrawerView(store: store)
        case .aboutYou: AboutYouDrawerView(store: store)
        default:
            if let selection = companion.inspector, route(selection.target) == store.inspector {
                switch selection {
                case .attachment(let value):
                    AttachmentInspector(selection: value, close: closeInspector).id(value.id)
                case .routine(let value):
                    RoutineInspector(selection: value, close: closeInspector).id(value.id)
                case .browser(let value):
                    BrowserInspector(selection: value, close: closeInspector).id(value.id)
                case .delivery(let value):
                    DesktopDeliveryInspector(selection: value, close: closeInspector).id(value.id)
                case .source(let panel, let request):
                    SourcePanelView(panel: panel, companion: companion).id(request)
                }
            } else if case .activity(let id) = store.inspector {
                activity(id)
            }
        }
    }

    private func activity(_ id: String) -> some View {
        StoneActivityInspector(companion: companion, taskID: id, close: closeInspector)
            .id(id)
    }
}

private struct TaskInspectorPayload: Decodable {
    struct Brief: Decodable { let goal: String }
    struct TaskInfo: Decodable {
        let title: String
        let status: String
        let result: String?
    }

    let brief: Brief
    let task: TaskInfo
}

@MainActor
private final class TaskInspectorState: ObservableObject {
    @Published var payload: TaskInspectorPayload?
    @Published var failed = false
}

private struct StoneActivityInspector: View {
    let companion: Companion
    let taskID: String
    let close: () -> Void
    @StateObject private var state = TaskInspectorState()

    private var liveTask: RunningTask? {
        companion.activeTasks.first { String($0.id) == taskID }
    }

    var body: some View {
        StoneDockedInspectorShell(title: state.payload?.task.title ?? liveTask?.title ?? "Activity",
                                  onClose: close) {
            VStack(alignment: .leading, spacing: 16) {
                if let payload = state.payload {
                    VStack(alignment: .leading, spacing: 6) {
                        Text("Bud’s brief").font(Paper.Typography.label)
                        MarkdownView(payload.brief.goal, rich: true)
                    }
                    .foregroundStyle(Paper.inkSecondary)
                    .padding(.leading, 10)
                    .overlay(alignment: .leading) { Paper.hairline.frame(width: 2) }
                    if let result = payload.task.result, !result.isEmpty {
                        Text("Sub-agent").font(Paper.Typography.label)
                        MarkdownView(result, rich: true)
                    }
                } else if state.failed {
                    Text("Couldn’t load task details.").foregroundStyle(Paper.inkSecondary)
                } else {
                    ProgressView().controlSize(.small)
                }
            }
            .textSelection(.enabled)
            .padding(16)
        } status: {
            if let status = liveTask?.status ?? state.payload?.task.status {
                StoneRowDivider()
                Label(status.capitalized, systemImage: "waveform")
                    .font(Paper.Typography.caption)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(14)
            }
        }
        .task(id: liveTask?.status) {
            let session = companion.diagnosticsSnapshot().sessionID
            guard !session.isEmpty, let id = Int(taskID) else {
                state.failed = true
                return
            }
            do {
                let data = try await companion.sendAuthenticatedData(
                    "GET", "sessions/\(session)/tasks/\(id)")
                guard !Task.isCancelled else { return }
                state.payload = try JSONDecoder().decode(TaskInspectorPayload.self, from: data)
                state.failed = false
            } catch {
                if !Task.isCancelled { state.failed = true }
            }
        }
    }
}

/// Replies in the window read at 14pt Inter with relaxed line spacing and 12.5pt IBM Plex Mono.
private let pageType = ReplyType(
    size: 14, lineSpacing: 5, blockSpacing: 14, itemSpacing: 6, compact: false)

/// The rhythm that separates speakers without labels: a wide gap before each of your
/// messages starts a new exchange, a shorter one joins bud's answer to your question.
private enum Rhythm {
    static let exchange: CGFloat = 52
    static let answer: CGFloat = 22
    /// The actions row under a reply: its spacing and height.
    static let actions: CGFloat = 8 + 24
    static let headerHeight: CGFloat = 38
}

private final class ScrollState: ObservableObject {
    @Published var visibleTurns: [UUID] = []
    @Published private(set) var machine = ScrollFollowMachine()

    var atBottom: Bool { machine.atBottom }
    var showsJumpButton: Bool { machine.showsJumpButton }

    func update(nearBottom: Bool) {
        var next = machine
        next.reduce(.nearBottomChanged(nearBottom, now: .now))
        if next != machine { machine = next }
    }

    func jumpToBottom() {
        machine.reduce(.jumpToBottom(now: .now))
    }
}

private final class ChatComposerState: ObservableObject {
    @Published var chips: [ComposerChip] = []
}

private struct ConversationView: View {
    @Bindable var companion: Companion
    let window: ConversationWindow
    @FocusState private var typing: Bool
    @StateObject private var restoreTyping = Flag()
    @StateObject private var scroll = ScrollState()
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    /// Lines longer than this are hard to read, however wide the window gets.
    private let column: CGFloat = 640

    private var cardTransition: AnyTransition {
        reduceMotion
            ? .opacity
            : .scale(scale: 0.96).combined(with: .opacity)
    }

    @StateObject private var pickingAttachments = Flag()
    @StateObject private var droppingAttachments = Flag()

    var body: some View {
        VStack(spacing: 0) {
            headerBar
            RecoveryBar(
                companion: companion,
                insets: EdgeInsets(top: 10, leading: 14, bottom: 10, trailing: 14)
            )
            Rectangle().fill(Paper.hairline).frame(height: 0.5)
            ScrollViewReader { proxy in
                ScrollView {
                    LazyVStack(alignment: .leading, spacing: 0) {
                        if !companion.turns.isEmpty || !companion.shown.isEmpty || companion.running {
                            SessionDateDivider(label: "Conversation")
                                .padding(.bottom, 20)
                        }
                        ForEach(Array(companion.turns.enumerated()), id: \.element.id) { index, turn in
                            TurnView(turn: turn, companion: companion, focused: companion.focus == .turn(turn.id))
                                .padding(.top, index == 0 ? 0 : turn.fromOwner ? Rhythm.exchange - Rhythm.actions : Rhythm.answer)
                        }
                        latest
                            .padding(.top, companion.turns.isEmpty ? 0 : Rhythm.answer)
                        Color.clear.frame(height: 1).id("end")
                    }
                    .scrollTargetLayout()
                    .frame(maxWidth: column, alignment: .leading)
                    .padding(.horizontal, 32)
                    .padding(.top, 20)
                    .padding(.bottom, 44)
                    .frame(maxWidth: .infinity)
                }
                // Opens at the latest message, and stays there as a reply streams in, unless
                // you've scrolled up to read something earlier.
                .onScrollTargetVisibilityChange(idType: UUID.self, threshold: 0.2) {
                    scroll.visibleTurns = $0
                }
                .overlay(alignment: .leading) {
                    minimap(proxy)
                }
                .defaultScrollAnchor(.bottom)
                .defaultScrollAnchor(.bottom, for: .sizeChanges)
                .onScrollGeometryChange(for: Bool.self) { geometry in
                    ScrollFollowMachine.isNearBottom(
                        contentHeight: geometry.contentSize.height,
                        containerHeight: geometry.containerSize.height,
                        visibleMaxY: geometry.visibleRect.maxY
                    )
                } action: { _, nearBottom in
                    scroll.update(nearBottom: nearBottom)
                }
                .overlay(alignment: .bottom) {
                    if scroll.showsJumpButton {
                        JumpButton {
                            scroll.jumpToBottom()
                            withAnimation(.easeOut(duration: 0.14)) {
                                proxy.scrollTo("end", anchor: .bottom)
                            }
                        }
                        .padding(.bottom, 12)
                        .frame(maxWidth: .infinity)
                        .background(alignment: .bottom) {
                            LinearGradient(
                                colors: [Paper.canvas.opacity(0), Paper.canvas.opacity(0.92)],
                                startPoint: .top,
                                endPoint: .bottom
                            )
                            .frame(height: 44)
                            .allowsHitTesting(false)
                        }
                        .transition(.opacity.combined(with: .move(edge: .bottom)))
                    }
                }
                .animation(.easeOut(duration: 0.16), value: scroll.atBottom)
                .onAppear {
                    // Replies finish laying out a moment after the first pass, which leaves the
                    // anchor short of the end; settle on the latest message once they have.
                    Task {
                        try? await Task.sleep(for: .milliseconds(120))
                        if let focus = companion.focus { scrollTo(focus, proxy) } else {
                            proxy.scrollTo("end", anchor: .bottom)
                        }
                    }
                }
                // A source link pointed into this conversation: bring that message into view,
                // marked for a moment so your eye lands on it.
                .onChange(of: companion.focusRequest) { _, request in
                    guard let focus = companion.focus else { return }
                    withAnimation(.spring(duration: 0.4, bounce: 0)) { scrollTo(focus, proxy) }
                    Task {
                        try? await Task.sleep(for: .seconds(2))
                        if companion.focusRequest == request { companion.focus = nil }
                    }
                }
            }
            stoneField
        }
        .contentShape(Rectangle())
        .dropAttachments(into: companion, isTargeted: $droppingAttachments.on)
        .accessibilityHidden(companion.citedConversation != nil)
        .allowsHitTesting(companion.citedConversation == nil)
        .overlay {
            if let panel = companion.citedConversation {
                CitedConversationView(panel: panel, companion: companion)
                    .id(panel.target)
            }
        }
        .ignoresSafeArea(.container, edges: .top)
        .foregroundStyle(Paper.inkPrimary)
        .background {
            ZStack {
                Paper.canvas
                DitherBackdrop()
            }
            .ignoresSafeArea()
        }
        .environment(\.replyType, pageType)
        .environment(\.openURL, OpenURLAction { url in
            companion.openSource(url) ? .handled : .systemAction
        })
        .onAppear { typing = true }
        .onChange(of: companion.citedConversation != nil) { _, reading in
            if reading {
                restoreTyping.on = typing
                typing = false
            } else if restoreTyping.on {
                typing = true
                restoreTyping.on = false
            }
        }
        .onChange(of: companion.inputPurpose) { _, purpose in
            if purpose != .ask, companion.citedConversation == nil { typing = true }
        }
        .onChange(of: companion.replyingTo) { _, quote in
            if quote != nil { typing = true }
        }
    }

    private func minimap(_ proxy: ScrollViewProxy) -> some View {
        ScrollView {
            VStack(spacing: 1) {
                ForEach(Array(companion.turns.filter(\.fromOwner).enumerated()), id: \.element.id) { index, turn in
                    let active = scroll.visibleTurns.contains(turn.id)
                    Button {
                        withAnimation(reduceMotion ? nil : .easeOut(duration: 0.14)) {
                            proxy.scrollTo(turn.id, anchor: .top)
                        }
                    } label: {
                        Capsule().fill(active ? Paper.accent : Paper.inkFaint)
                            .frame(width: active ? 11 : 6, height: 2)
                            .frame(width: 24, height: 12, alignment: .leading)
                            .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel("Exchange \(index + 1)")
                    .accessibilityAddTraits(active ? .isSelected : [])
                }
            }
        }
        .scrollBounceBehavior(.basedOnSize)
        .scrollIndicators(.hidden)
        .frame(width: 24, alignment: .leading)
        .padding(.leading, 6)
        .padding(.vertical, 14)
    }

    private var headerBar: some View {
        HStack(spacing: 8) {
            HStack(spacing: 7) {
                Text("bud")
                    .font(Paper.Typography.wordmark)
                    .foregroundStyle(Paper.inkPrimary)
                Circle()
                    .fill(statusDotColor)
                    .frame(width: 6, height: 6)
                    .help(statusTooltip)
                    .accessibilityLabel(statusTooltip)
            }
            .padding(.leading, 14)
            Spacer(minLength: 8)
        }
        .padding(.trailing, 10)
        .frame(height: Rhythm.headerHeight)
    }

    private var statusDotColor: Color {
        switch companion.link {
        case .connecting:
            return Paper.inkFaint
        case .problem:
            return Paper.errorInk
        case .connected:
            switch companion.status {
            case .working: return Paper.accent
            case .needsYou: return Paper.inkPrimary
            case .failed: return Paper.errorInk
            case .idle, .done: return Paper.approveInk
            }
        }
    }

    private var statusTooltip: String {
        switch companion.link {
        case .connecting: return "Connecting…"
        case .problem(let detail): return detail
        case .connected: return companion.status.label
        }
    }

    private func scrollTo(_ focus: Focus, _ proxy: ScrollViewProxy) {
        switch focus {
        case .turn(let id): proxy.scrollTo(id, anchor: .center)
        case .latest: proxy.scrollTo("latest-reply", anchor: .center)
        }
    }

    /// The reply in progress, or the last one, with what bud is doing and anything it needs.
    @ViewBuilder private var latest: some View {
        VStack(alignment: .leading, spacing: 12) {
            if companion.running, let start = companion.runStart {
                Working(since: start, steps: companion.steps)
            } else if let work = companion.lastWork, !companion.shown.isEmpty {
                WorkLine(work: work)
            }
            ForEach(companion.notices) { notice in
                VStack(alignment: .leading, spacing: 4) {
                    Label(notice.text, systemImage: "arrow.turn.down.right")
                        .font(Paper.Typography.callout)
                        .foregroundStyle(Paper.inkSecondary)
                    if let report = notice.report { OpenReport(file: report) }
                }
            }
            if companion.unsentSpeech != nil {
                UnsentSpeech(companion: companion).frame(maxWidth: 420)
            }
            if !companion.heldMessages.isEmpty {
                UnsentMessage(companion: companion).frame(maxWidth: 420)
            }
            if !companion.shown.isEmpty {
                Reply(
                    text: companion.shown, sources: companion.replySources, companion: companion,
                    finished: !companion.running)
                    .background(alignment: .leading) {
                        if companion.focus == .latest {
                            RoundedRectangle(cornerRadius: Paper.radiusMD).fill(Paper.accentFill)
                        }
                    }
                    .id("latest-reply")
            }
            ForEach(companion.pendingMessages) { item in
                TurnView(
                    turn: Turn(fromOwner: true, text: item.text),
                    companion: companion,
                    focused: false
                )
                .opacity(0.75)
            }
            if !companion.setups.isEmpty {
                SetupDeck(companion: companion)
                    .frame(maxWidth: 460, alignment: .leading)
                    .transition(cardTransition)
            }
            if !companion.approvals.isEmpty {
                // The card is the surface; a second panel around it read as a card in a card.
                ApprovalDeck(companion: companion)
                    .frame(maxWidth: 460, alignment: .leading)
                    .transition(cardTransition)
            } else if let receipt = companion.receipt {
                ReceiptLine(receipt: receipt)
                    .transition(.opacity)
            }
        }
        .animation(.spring(duration: 0.22, bounce: 0), value: companion.setups.map(\.id))
        .animation(.spring(duration: 0.22, bounce: 0), value: companion.approvals.first?.id)
    }

    @StateObject private var composer = ChatComposerState()

    private var stoneField: some View {
        VStack(spacing: 6) {
            if companion.replyingTo != nil || companion.inputPurpose != .ask {
                field
            } else {
                if companion.readingAttachments || companion.uploadingAttachments {
                    ProgressView().controlSize(.small).accessibilityLabel("Preparing attachments")
                }
                StoneComposer(
                    text: $companion.draft, chips: Binding(
                        get: {
                            composer.chips + companion.draftAttachments.map {
                                ComposerChip(id: $0.id, icon: "paperclip", text: $0.reference.name, kind: "attachment")
                            }
                        },
                        set: { chips in
                            composer.chips = chips.filter { $0.kind != "attachment" }
                            let ids = Set(chips.map(\.id))
                            companion.draftAttachments.removeAll { !ids.contains($0.id) }
                        }
                    ),
                    isRunning: companion.canStop && companion.draft.isEmpty && companion.draftAttachments.isEmpty,
                    isRecording: Voice.shared.state == .listening,
                    onAttach: companion.canAddAttachments ? { pickingAttachments.on = true } : nil,
                    onVoiceStart: Voice.shared.press, onVoiceEnd: Voice.shared.release,
                    onStop: companion.stop
                ) {
                    companion.send()
                    composer.chips.removeAll()
                }
            }
        }
        .fileImporter(isPresented: $pickingAttachments.on, allowedContentTypes: [.item],
                      allowsMultipleSelection: true) { result in
            if case .success(let urls) = result { companion.addAttachments(urls) }
        }
        .frame(maxWidth: column)
        .padding(.horizontal, 16)
        .padding(.bottom, 16)
    }

    /// One field for everything: a grounded two-row composer with generous input space on top
    /// and a quiet utility strip below.
    private var field: some View {
        let hasText = !companion.draft.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
        let canSend = hasText || (companion.inputPurpose == .ask && !companion.draftAttachments.isEmpty)
        let dropTargeted = droppingAttachments.on && companion.canAddAttachments
        let highlighted = typing || dropTargeted
        let composerShape = RoundedRectangle(cornerRadius: Paper.radiusLG, style: .continuous)

        return VStack(alignment: .leading, spacing: 0) {
            if let quote = companion.replyingTo {
                HStack(alignment: .top, spacing: 8) {
                    Image(systemName: "arrowshape.turn.up.left")
                        .font(.system(size: 10, weight: .semibold))
                        .foregroundStyle(Paper.inkSecondary)
                        .padding(.top, 2)
                    Text(quote)
                        .font(Paper.Typography.callout)
                        .foregroundStyle(Paper.inkSecondary)
                        .lineLimit(2)
                        .truncationMode(.tail)
                    Spacer(minLength: 4)
                    KeybindChip("Esc")
                    Button {
                        companion.replyingTo = nil
                    } label: {
                        Image(systemName: "xmark")
                            .font(.system(size: 9, weight: .semibold))
                            .frame(width: 16, height: 16)
                            .contentShape(Rectangle())
                    }
                    .buttonStyle(IconButton(size: 18))
                    .accessibilityLabel("Don't reply to this")
                }
                .padding(.horizontal, 14)
                .padding(.top, 10)
                .padding(.bottom, 8)
                Rectangle().fill(Paper.hairline).frame(height: 0.5)
            }

            if companion.inputPurpose == .ask, !companion.draftAttachments.isEmpty {
                DraftAttachmentChips(files: companion.draftAttachments, remove: companion.removeAttachment)
                    .padding(.horizontal, 14)
                    .padding(.top, 8)
            }

            // Top row: multi-line text input with generous breathing room.
            ZStack(alignment: .topLeading) {
                if companion.draft.isEmpty {
                    Text(companion.inputPurpose.prompt)
                        .font(Paper.Typography.body)
                        .foregroundStyle(Paper.placeholder)
                        .lineLimit(1)
                        .allowsHitTesting(false)
                }
                ChatInput(title: "", text: $companion.draft, focus: $typing, submit: { companion.send() })
                    .font(Paper.Typography.body)
                    .lineLimit(1...6)
                    .onExitCommand {
                        companion.write(.ask)
                        companion.replyingTo = nil
                    }
            }
            .padding(.horizontal, 14)
            .padding(.top, 12)
            .padding(.bottom, 6)

            // Bottom utility strip: minimal by default, with send/stop action on the right.
            HStack(alignment: .center, spacing: 8) {
                if companion.inputPurpose == .ask {
                    Button { pickingAttachments.on = true } label: {
                        Image(systemName: "paperclip")
                    }
                    .buttonStyle(IconButton(size: 26))
                    .help("Attach files")
                    .accessibilityLabel("Attach files")
                    .disabled(!companion.canAddAttachments)
                    if companion.readingAttachments || companion.uploadingAttachments {
                        ProgressView().controlSize(.small)
                            .accessibilityLabel(companion.readingAttachments ? "Reading files" : "Uploading files")
                    }
                }
                Spacer(minLength: 8)
                if companion.canStop, !canSend {
                    RoundButton(symbol: "stop.fill", label: "Stop", action: companion.stop)
                } else {
                    RoundButton(symbol: "arrow.up", label: "Send", action: { companion.send() })
                        .opacity(canSend ? 1 : 0.35)
                }
            }
            .padding(.leading, 14)
            .padding(.trailing, 8)
            .padding(.bottom, 8)
            .padding(.top, 2)
        }
        .surface(
            composerShape,
            lift: 1,
            fill: dropTargeted ? Paper.overlay : Paper.elevated,
            border: highlighted ? Paper.accent : Paper.borderSubtle,
            borderWidth: dropTargeted ? 2 : highlighted ? 1 : 0.5
        )
        .animation(.easeOut(duration: 0.15), value: typing)
        .animation(.easeOut(duration: 0.15), value: companion.replyingTo)
        .frame(maxWidth: column)
        .padding(.horizontal, 24)
        .padding(.bottom, 18)
        .padding(.top, 6)
    }
}

/// Subtle centered editorial date/session divider with 0.5pt hairline rules on either side.
private struct SessionDateDivider: View {
    let label: String

    var body: some View {
        HStack(spacing: 12) {
            Rectangle().fill(Paper.hairline).frame(height: 0.5)
            Text(label)
                .font(Paper.Typography.ledgerMeta)
                .foregroundStyle(Paper.inkMuted)
                .fixedSize()
            Rectangle().fill(Paper.hairline).frame(height: 0.5)
        }
        .frame(maxWidth: .infinity)
        .accessibilityElement(children: .combine)
    }
}

/// One message. Yours sits to the right on recessed paper with a 0.5pt hairline; bud's is plain
/// text at full width, the way a page reads, since it's what you came for.
private struct TurnView: View {
    let turn: Turn
    let companion: Companion
    /// A source link pointed here; the message is marked until the moment passes.
    var focused = false

    var body: some View {
        content
            .background(
                RoundedRectangle(cornerRadius: Paper.radiusMD, style: .continuous)
                    .fill(focused ? Paper.accentFill : .clear)
                    .padding(-8)
            )
            .animation(.easeOut(duration: 0.3), value: focused)
    }

    @ViewBuilder private var content: some View {
        if turn.fromOwner {
            let parts = Companion.unquoted(turn.text)
            let bubbleShape = RoundedRectangle(cornerRadius: Paper.radiusLG, style: .continuous)
            HStack {
                Spacer(minLength: 80)
                VStack(alignment: .leading, spacing: 6) {
                    if let quote = parts.quote {
                        HStack(spacing: 8) {
                            RoundedRectangle(cornerRadius: 1).fill(Paper.borderStrong).frame(width: 2)
                            Text(quote)
                                .font(Paper.Typography.callout)
                                .foregroundStyle(Paper.inkSecondary)
                                .lineLimit(3)
                        }
                        .fixedSize(horizontal: false, vertical: true)
                    }
                    ForEach(turn.attachments) { file in
                        SentAttachment(
                            file: file, selection: companion.selection(for: file)
                        ) { companion.openAttachment(file) }
                    }
                    if !parts.text.isEmpty {
                        Text(parts.text)
                            .font(Paper.Typography.body)
                            .lineSpacing(3.5)
                            .textSelection(.enabled)
                    }
                }
                .padding(.horizontal, 14)
                .padding(.vertical, 10)
                .background(Paper.elevated, in: bubbleShape)
                .overlay(bubbleShape.strokeBorder(Paper.borderSubtle, lineWidth: 0.5))
            }
        } else {
            VStack(alignment: .leading, spacing: 12) {
                Text("Bud").font(Paper.Typography.label).foregroundStyle(Paper.inkSecondary)
                if let work = turn.work { WorkLine(work: work) }
                if let card = turn.routine {
                    RoutineMessageCard(card: card) {
                        companion.openRoutines(card.id, occurrence: card.occurrenceID)
                    }
                }
                if let jobID = turn.desktopJobID {
                    Button {
                        companion.openDesktopDelivery(jobID)
                    } label: {
                        Label(turn.text, systemImage: "macwindow")
                            .font(Paper.Typography.callout)
                            .padding(10)
                            .background(Paper.elevated, in: RoundedRectangle(cornerRadius: Paper.radiusMD))
                    }
                    .buttonStyle(.plain)
                    .help("Open job")
                } else if !turn.text.isEmpty {
                    Reply(text: turn.text, sources: turn.sources, companion: companion, finished: true)
                }
            }
        }
    }
}

/// bud's words, with copy and reply under them when you hover: the actions are there when you
/// reach for them and out of the way when you read.
private struct Reply: View {
    let text: String
    /// What the reply's `[S1]` tags cite; they show as dates that open the cited message.
    var sources: [String: Source] = [:]
    let companion: Companion
    /// A reply still streaming has no actions yet.
    let finished: Bool
    @StateObject private var hovered = Flag()
    @StateObject private var copied = Flag()

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            MarkdownView(Citations.linked(text, sources: sources), rich: finished)
            if finished {
                HStack(spacing: 2) {
                    action(copied.on ? "checkmark" : "doc.on.doc", label: copied.on ? "Copied" : "Copy") {
                        NSPasteboard.general.clearContents()
                        NSPasteboard.general.setString(
                            Citations.plain(text, sources: sources), forType: .string)
                        copied.on = true
                        Task {
                            try? await Task.sleep(for: .seconds(1.5))
                            copied.on = false
                        }
                    }
                    action("arrowshape.turn.up.left", label: "Reply") {
                        // The words you highlighted, if any; otherwise the whole reply.
                        companion.replyingTo = Selection.copied() ?? Citations.plain(text, sources: sources)
                    }
                }
                .opacity(hovered.on ? 1 : 0)
                .animation(.easeOut(duration: 0.15), value: hovered.on)
            }
        }
        .contentShape(Rectangle())
        .onHover { hovered.on = $0 }
    }

    private func action(_ symbol: String, label: String, run: @escaping () -> Void) -> some View {
        Button(action: run) {
            Image(systemName: symbol)
                .font(.system(size: 11, weight: .medium))
                .contentTransition(.symbolEffect(.replace))
        }
        .buttonStyle(IconButton(size: 24))
        .help(label)
        .accessibilityLabel(label)
    }
}

/// The text highlighted in the window, read by asking it to copy, with the clipboard put back
/// as it was. SwiftUI doesn't expose a text view's selection, but the Copy command reaches it.
@MainActor
private enum Selection {
    static func copied() -> String? {
        let board = NSPasteboard.general
        let saved = board.pasteboardItems?.map { item in
            item.types.compactMap { type in item.data(forType: type).map { (type, $0) } }
        } ?? []
        let before = board.changeCount
        NSApp.sendAction(#selector(NSText.copy(_:)), to: nil, from: nil)
        guard board.changeCount != before else { return nil }
        let text = board.string(forType: .string)?.trimmingCharacters(in: .whitespacesAndNewlines)
        board.clearContents()
        board.writeObjects(saved.map { entries in
            let item = NSPasteboardItem()
            for (type, data) in entries { item.setData(data, forType: type) }
            return item
        })
        return text?.isEmpty == false ? text : nil
    }
}

/// While bud works: how long so far, ticking each second, and its steps being ticked off.
private struct Working: View {
    let since: Date
    let steps: [Step]

    var body: some View {
        HStack(alignment: .top, spacing: 10) {
            RoundedRectangle(cornerRadius: 1)
                .fill(Paper.accent.opacity(0.4))
                .frame(width: 2)
            VStack(alignment: .leading, spacing: 8) {
                TimelineView(.periodic(from: since, by: 1)) { context in
                    let stepSuffix = steps.isEmpty ? "" : " · \(steps.count) \(steps.count == 1 ? "step" : "steps")"
                    Text("Working for \(elapsed(Int(context.date.timeIntervalSince(since))))\(stepSuffix)")
                        .font(Paper.Typography.ledgerMeta)
                        .foregroundStyle(Paper.inkSecondary)
                        .shimmer(active: true)
                }
                if !steps.isEmpty {
                    StepList(steps: steps, live: true)
                }
            }
        }
        .fixedSize(horizontal: false, vertical: true)
        .animation(.spring(duration: 0.25, bounce: 0), value: steps.count)
    }
}

/// A finished run folded to one muted line, "Worked for 34s · 4 steps ›", that opens the steps.
private struct WorkLine: View {
    let work: Work
    @StateObject private var open = Flag()
    @StateObject private var hovered = Flag()

    var body: some View {
        HStack(alignment: .top, spacing: 10) {
            RoundedRectangle(cornerRadius: 1)
                .fill(Paper.accent.opacity(open.on ? 0.45 : 0.28))
                .frame(width: 2)
            VStack(alignment: .leading, spacing: 8) {
                if work.steps.isEmpty {
                    summary
                } else {
                    Button { open.on.toggle() } label: {
                        HStack(spacing: 5) {
                            summary
                            Image(systemName: "chevron.right")
                                .font(.system(size: 8, weight: .bold))
                                .foregroundStyle(hovered.on ? Paper.inkPrimary : Paper.inkMuted)
                                .rotationEffect(.degrees(open.on ? 90 : 0))
                        }
                        .padding(.horizontal, 5)
                        .padding(.vertical, 2)
                        .background(
                            hovered.on ? Paper.fillHover : .clear,
                            in: RoundedRectangle(cornerRadius: Paper.radiusXS, style: .continuous))
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .pointerStyle(.link)
                    .onHover { hovered.on = $0 }
                    .padding(.leading, -5)
                    .accessibilityLabel(open.on ? "Hide steps" : "Show steps")
                    if open.on {
                        StepList(steps: work.steps, live: false, limit: nil)
                            .transition(.opacity.combined(with: .move(edge: .top)))
                    }
                }
            }
        }
        .fixedSize(horizontal: false, vertical: true)
        .animation(.spring(duration: 0.25, bounce: 0), value: open.on)
    }

    private var summary: some View {
        let count = work.steps.count
        let steps = count == 0 ? "" : " · \(count) \(count == 1 ? "step" : "steps")"
        return Text("Worked for \(elapsed(work.seconds))\(steps)")
            .font(Paper.Typography.ledgerMeta)
            .foregroundStyle(hovered.on ? Paper.inkPrimary : Paper.inkSecondary)
    }
}

/// "8s", "1m 05s", "1h 02m": compact monotonic timer shape so a ticking timer doesn't jitter.
private func elapsed(_ seconds: Int) -> String {
    let seconds = max(0, seconds)
    if seconds < 60 { return "\(seconds)s" }
    let minutes = seconds / 60
    if minutes < 60 { return "\(minutes)m \(String(format: "%02d", seconds % 60))s" }
    return "\(minutes / 60)h \(String(format: "%02d", minutes % 60))m"
}

/// Back to the newest message, when you've meaningfully scrolled up to read earlier turns.
private struct JumpButton: View {
    let action: () -> Void
    @StateObject private var hovered = Flag()

    var body: some View {
        Button(action: action) {
            HStack(spacing: 5) {
                Image(systemName: "arrow.down")
                    .font(.system(size: 10, weight: .semibold))
                Text("Jump to latest")
                    .font(Paper.Typography.captionMedium)
            }
            .foregroundStyle(hovered.on ? Paper.inkPrimary : Paper.inkSecondary)
            .padding(.horizontal, 12)
            .padding(.vertical, 6)
            .surface(
                Capsule(),
                lift: 1.0,
                fill: hovered.on ? Paper.overlay : Paper.elevated,
                border: Paper.borderStrong,
                borderWidth: 0.5
            )
            .contentShape(Capsule())
        }
        .buttonStyle(.plain)
        .pointerStyle(.link)
        .onHover { hovered.on = $0 }
        .help("Jump to latest")
        .accessibilityLabel("Jump to latest")
    }
}

/// A cited message or workspace file beside the chat.
private struct SourcePanelView: View {
    let panel: SourcePanel
    let companion: Companion

    private var subtitle: String {
        if case .workspace = panel.target {
            return panel.date.isEmpty ? "Workspace file" : "Workspace file · \(panel.date)"
        }
        return companion.chatFocus(for: panel) == nil ? "Earlier conversation" : "This conversation"
    }

    private var headline: String {
        if case .workspace(let path) = panel.target { return path }
        return panel.date.isEmpty ? " " : panel.date
    }

    private var targetSeq: Int? {
        if case .turn(_, let seq) = panel.target { return seq }
        return nil
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack(alignment: .firstTextBaseline) {
                VStack(alignment: .leading, spacing: 2) {
                    Text(subtitle)
                        .font(Paper.Typography.ledgerMeta)
                        .foregroundStyle(Paper.inkSecondary)
                    Text(headline)
                        .font(Paper.Typography.h3)
                        .tracking(Paper.Typography.h3Tracking)
                }
                Spacer()
                Button(action: companion.closeInspector) {
                    Image(systemName: "xmark").font(.system(size: 10, weight: .semibold))
                }
                .buttonStyle(IconButton(size: 24))
                .help("Close")
                .accessibilityLabel("Close source")
            }
            .padding(.horizontal, 16)
            .padding(.top, 16)
            .padding(.bottom, 12)
            Rectangle().fill(Paper.borderSubtle).frame(height: 0.5)
            if let problem = panel.problem {
                Text(problem)
                    .font(Paper.Typography.callout)
                    .foregroundStyle(Paper.inkSecondary)
                    .padding(16)
                Spacer()
            } else if panel.loading {
                ProgressView().controlSize(.small).frame(maxWidth: .infinity).padding(24)
                Spacer()
            } else if let document = panel.document {
                ScrollView {
                    MarkdownView(document)
                        .textSelection(.enabled)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .padding(16)
                }
            } else {
                ScrollViewReader { proxy in
                    ScrollView {
                        VStack(alignment: .leading, spacing: 18) {
                            ForEach(panel.turns) { turn in
                                SourceTurn(turn: turn, cited: cited.contains(turn.id))
                                    .id(turn.id)
                            }
                        }
                        .padding(16)
                    }
                    .onAppear {
                        if let seq = targetSeq,
                           let anchor = panel.turns.first(where: { $0.seq == seq }) {
                            proxy.scrollTo(anchor.id, anchor: .center)
                        }
                    }
                }
            }
        }
        .foregroundStyle(Paper.inkPrimary)
        .background(Paper.canvas)
        .overlay(alignment: .leading) {
            Rectangle().fill(Paper.hairline).frame(width: 0.5).ignoresSafeArea()
        }
    }

    private var cited: Set<UUID> {
        guard let turn = panel.citedTurn else { return [] }
        return [turn.id]
    }
}

private struct SourceTurn: View {
    let turn: Turn
    let cited: Bool

    var body: some View {
        HStack(alignment: .top, spacing: 10) {
            RoundedRectangle(cornerRadius: 1)
                .fill(cited ? Paper.accent.opacity(0.6) : .clear)
                .frame(width: 2)
            VStack(alignment: .leading, spacing: 4) {
                Text(turn.fromOwner ? "You" : "bud")
                    .font(Paper.Typography.captionMedium)
                    .foregroundStyle(Paper.inkSecondary)
                MarkdownView(Citations.linked(turn.text, sources: turn.sources))
                    .textSelection(.enabled)
            }
        }
        .fixedSize(horizontal: false, vertical: true)
        .opacity(cited ? 1 : 0.7)
    }
}

/// A cited thread in the main chat area. The live conversation stays mounted underneath.
private struct CitedConversationView: View {
    let panel: SourcePanel
    let companion: Companion

    var body: some View {
        VStack(spacing: 0) {
            HStack {
                Button(action: companion.backFromCitation) {
                    Label("Back", systemImage: "chevron.left")
                }
                .buttonStyle(.plain)
                .keyboardShortcut(.escape, modifiers: [])
                Spacer()
                Text(panel.date.isEmpty ? "Cited conversation" : panel.date)
                    .font(Paper.Typography.callout)
                Spacer()
            }
            .padding(.leading, 84)
            .padding(.trailing, 20)
            .frame(height: 40)
            Divider()
            ScrollViewReader { proxy in
                ScrollView {
                    LazyVStack(alignment: .leading, spacing: 20) {
                        ForEach(panel.turns) { turn in
                            VStack(alignment: .leading, spacing: 8) {
                                SourceTurn(turn: turn, cited: turn.id == panel.citedTurn?.id)
                                if case .turn(let sourceSession, _) = panel.target {
                                    ForEach(turn.attachments) { file in
                                        SentAttachment(
                                            file: file,
                                            selection: companion.selection(for: file, in: sourceSession)
                                        ) { companion.openAttachment(file, in: sourceSession) }
                                    }
                                }
                            }
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .padding(12)
                            .background {
                                if turn.id == panel.citedTurn?.id {
                                    RoundedRectangle(cornerRadius: Paper.radiusMD)
                                        .fill(Paper.accentFill)
                                }
                            }
                            .id(turn.id)
                        }
                    }
                    .frame(maxWidth: 640)
                    .padding(32)
                    .frame(maxWidth: .infinity)
                }
                .task {
                    guard let cited = panel.citedTurn else { return }
                    await Task.yield()
                    proxy.scrollTo(cited.id, anchor: .center)
                }
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(Paper.canvas)
    }
}
