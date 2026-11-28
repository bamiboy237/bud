import AppKit
import Foundation
import Observation
import os

/// What the pet shows. `needsYou` outranks everything: a waiting decision is never hidden.
enum PetStatus: String {
    case idle, working, needsYou, done, failed

    var label: String {
        switch self {
        case .idle: "Ready"
        case .working: "Working"
        case .needsYou: "Needs you"
        case .done: "Done"
        case .failed: "Something went wrong"
        }
    }
}

/// What the text you type is for: a new message, or a reply to something bud is waiting on.
enum InputPurpose: Hashable {
    case ask
    /// Instead of approving an action: what bud should change before trying again.
    case revise(String)

    var prompt: String {
        switch self {
        case .ask: "Ask bud…"
        case .revise: "What should change?"
        }
    }
}

enum SpeechDestination: Equatable {
    case ask
    case revise(String)
    case question(id: String, position: Int)
}

enum InspectorSelection {
    case attachment(AttachmentSelection)
    case routine(RoutineSelection)
    case browser(BrowserSelection)
    case browserFrame(BrowserFrameSelection)
    case report(URL)
    case widget(InlineWidget)
    case delivery(DesktopDeliverySelection)
    case source(SourcePanel, request: UUID)

    enum Target: Equatable {
        case attachment(session: String, file: String)
        case routine(session: String, routine: String?, occurrence: String?)
        case browser
        case browserFrame(String)
        case report(URL)
        case widget(InlineWidget)
        case delivery(session: String, job: String)
        case source(SourceTarget)
    }

    var target: Target {
        switch self {
        case .attachment(let selection):
            .attachment(session: selection.session, file: selection.file.id)
        case .routine(let selection):
            .routine(session: selection.session, routine: selection.routineID, occurrence: selection.occurrenceID)
        case .browser:
            .browser
        case .browserFrame(let selection):
            .browserFrame(selection.id)
        case .report(let file):
            .report(file)
        case .widget(let widget):
            .widget(widget)
        case .delivery(let selection):
            .delivery(session: selection.session, job: selection.jobID)
        case .source(let panel, _):
            .source(panel.target)
        }
    }
}

struct HeldMessage: Identifiable {
    let id: String
    let text: String
    let payload: String
    let session: String
    let base: URL
    let scope: String
    var attachments: [DraftAttachment] = []
    var supersedesMessageID: String? = nil
}

struct PendingMessage: Identifiable, Equatable {
    let id: String
    var text: String
}

private struct TurnDraft {
    let text: String
    let quote: String?
    let attachments: [DraftAttachment]
    let seq: Int
    let messageID: String?
}

private struct StopRequest {
    let runID: String?
    var acknowledged = false
    var runFinished: Bool
}

/// A short job milestone, with the saved report behind a "finished" one.
struct Notice: Identifiable, Equatable {
    let id = UUID()
    let text: String
    var report: URL? = nil
}

struct RunningTask: Identifiable, Equatable, Sendable {
    let id: Int
    let title: String
    var status: String
    var finishedAt: Date? = nil
    var sessionID: String? = nil
    var progress: String? = nil

    var move: PetMove {
        if status == "completed" || status == "done" {
            return .done
        } else if status == "failed" || status == "cancelled" {
            return .failed
        } else if status == "stalled" {
            return .needsYou
        } else if status == "paused" {
            return .idle
        } else {
            return .working
        }
    }
}

/// One thing bud did on the way to its reply, in plain words.
struct Step: Identifiable, Equatable {
    /// The tool call it came from, and its place among that call's steps.
    let id: String
    let text: String
    var done = false
}

/// How the bubble shows bud's steps while it works.
enum StepsLayout: String, CaseIterable {
    /// The status beside bud's name names the current step.
    case line
    /// Every step stays as a row; finished ones are ticked.
    case checklist
    /// The current step, with a faint count of how many so far.
    case counted

    var title: String {
        switch self {
        case .line: "Live line"
        case .checklist: "Checklist"
        case .counted: "Line and count"
        }
    }
}

/// One message in the main conversation, yours or bud's.
struct Turn: Identifiable, Equatable {
    let id = UUID()
    let fromOwner: Bool
    let text: String
    /// What bud did for this reply.
    var work: Work?
    /// The stored event this turn came from, so a source link can find it.
    var seq: Int?
    /// What the reply's `[S1]` tags cite.
    var sources: [String: Source] = [:]
    var attachments: [ChatAttachment] = []
    var routine: RoutineCard?
    var desktopJobID: String?
    var messageID: String?
}

/// A run's work, for the folded line above its reply: "Worked for 34s · 4 steps".
struct Work: Equatable {
    var steps: [Step]
    var seconds: Int?
    var provenance = TurnProvenance()

    static func recorded(_ payload: [String: Any]) -> Work? {
        let provenance = TurnProvenance(payload)
        return provenance.isEmpty ? nil : Work(steps: [], seconds: nil, provenance: provenance)
    }
}

/// Safe, structured summary of a failed run built from the server's `reason`, `kind`, and `next`.
struct RunFailure: Equatable {
    let title: String
    let nextStep: String
    let detail: String?
    let kind: String?

    init(reason: String? = nil, kind: String? = nil, next: String? = nil) {
        let cleanKind = Self.clean(kind)
        let cleanReason = Self.clean(reason)
        let cleanNext = Self.clean(next)

        self.kind = cleanKind
        let title = Self.title(for: cleanKind)
        self.title = title
        if let modelRecoveryStep = Self.modelRecoveryStep(for: cleanKind, next: cleanNext) {
            self.nextStep = modelRecoveryStep
            self.detail = nil
            return
        }
        let nextStep = cleanNext ?? Self.defaultNextStep(for: cleanKind)
        self.nextStep = nextStep
        if let cleanReason,
           cleanReason.caseInsensitiveCompare(title) != .orderedSame,
           cleanReason.caseInsensitiveCompare(nextStep) != .orderedSame {
            self.detail = cleanReason
        } else {
            self.detail = nil
        }
    }

    init(_ data: [String: Any]) {
        self.init(
            reason: data["reason"] as? String,
            kind: data["kind"] as? String,
            next: data["next"] as? String
        )
    }

    private static func clean(_ value: String?) -> String? {
        guard let value else { return nil }
        let trimmed = value
            .replacingOccurrences(of: "\r\n", with: " ")
            .replacingOccurrences(of: "\n", with: " ")
            .replacingOccurrences(of: "\r", with: " ")
            .trimmingCharacters(in: .whitespacesAndNewlines)
        return trimmed.isEmpty ? nil : trimmed
    }

    private static func title(for kind: String?) -> String {
        switch kind {
        case "auth": "Sign-in failed"
        case "permission": "Model access denied"
        case "rate_limit": "Rate limit reached"
        case "quota": "Provider credit exhausted"
        case "network": "Connection failed"
        case "timeout": "Request timed out"
        case "service": "Provider error"
        case "context_full": "Conversation too long"
        case "content_filter": "Reply blocked"
        case "budget": "Budget limit reached"
        case "model_unavailable": "Model unavailable"
        case "account": "Account connection failed"
        case "skill": "Skill error"
        case "recovery": "Run stopped"
        default: "Couldn’t finish this request"
        }
    }

    private static func modelRecoveryStep(for kind: String?, next: String?) -> String? {
        switch kind {
        case "permission":
            return "In Settings → Models, select a model your provider key can use, then resend."
        case "model_unavailable":
            return "In Settings → Models, configure the provider key or select another model, then resend."
        default:
            guard next?.contains("/model") == true else { return nil }
            return "In Settings → Models, select another model, then resend."
        }
    }

    private static func defaultNextStep(for kind: String?) -> String {
        switch kind {
        case "auth": "Sign in to the model provider again, then resend."
        case "rate_limit": "The provider is rate-limiting; resend in a minute."
        case "quota": "The provider account is out of credit; top it up or pick another model."
        case "network": "Check the internet connection, then resend."
        case "timeout": "The provider took too long; resend, or pick a faster model."
        case "service": "The provider is having trouble; resend shortly or pick another model."
        case "context_full": "The conversation is too long for this model; start a new one or pick a model with a larger context."
        case "content_filter": "The provider refused this content; rephrase the request."
        case "budget": "Wait for the next UTC day, or raise BUD_DAILY_USD and restart bud."
        case "account": "Reconnect the account, then resend."
        case "skill": "Check the skill, then resend."
        case "recovery": "bud restarted with different code or settings; resend the request."
        default: "Resend the request. If it fails again, note the time so it can be traced."
        }
    }
}

struct ReplyMore: Equatable {
    var above = false
    var below = false
}

/// What a decided card leaves behind for a moment, so a decision never vanishes unconfirmed.
struct Receipt: Equatable {
    let id = UUID()
    let text: String
    let symbol: String
}

enum Link: Equatable {
    case connecting
    case connected
    case problem(String)
}

private let log = Logger(subsystem: "bud.companion", category: "session")

/// The companion's state, driven only by bud's own events: the pet never guesses.
@MainActor @Observable
final class Companion {
    static let shared = Companion()

    var link: Link = .connecting
    /// What the pet shows: what bud is doing, unless a decision is waiting.
    private(set) var status: PetStatus = .idle {
        didSet {
            if status != oldValue {
                statusSince = .now
                reactionAtStatusStart = reaction
            }
        }
    }
    /// Whether a run is in progress. Stop and the live work views gate on this, not on
    /// `status`: a job's approval turns the pet to "needs you" while the main run still works.
    private(set) var running = false
    private(set) var stopping = false
    private(set) var stopError: String?
    @ObservationIgnored private var stopRequest: StopRequest?
    @ObservationIgnored private var runID: String?
    /// What bud is doing, from run events.
    @ObservationIgnored private var activity: PetStatus = .idle {
        didSet { showStatus() }
    }
    /// Approvals and questions still waiting on the owner, the main chat's and its jobs'.
    /// While any is open the pet shows "needs you", whatever else happens.
    @ObservationIgnored private var openApprovals: Set<String> = [] {
        didSet { showStatus() }
    }
    /// When the status last changed: each state's animation starts at its first frame.
    var statusSince = Date.now
    /// What bud has done so far in the current run, oldest first.
    private(set) var steps: [Step] = []
    /// The finished run's steps, for the summary above its reply (when that's turned on).
    private(set) var lastSteps: [Step] = []
    var stepsExpanded = false
    var stepsLayout = StepsLayout(rawValue: UserDefaults.standard.string(forKey: "stepsLayout") ?? "") ?? .line {
        didSet { UserDefaults.standard.set(stepsLayout.rawValue, forKey: "stepsLayout") }
    }
    /// Off by default: the reply is what matters, and the steps were the means to it.
    var showStepsAfter = UserDefaults.standard.bool(forKey: "showStepsAfter") {
        didSet { UserDefaults.standard.set(showStepsAfter, forKey: "showStepsAfter") }
    }
    /// Counts new things needing you, so the pet can signal each arrival once.
    private(set) var arrivals = 0
    /// The line that stands in for a card once it is decided.
    private(set) var receipt: Receipt?
    private var resolvedApprovalReceipts: Set<String> = []
    /// Which pet to show; a missing pet falls back to the paw.
    let petID = UserDefaults.standard.string(forKey: "pet") ?? "dog"
    /// The reply as received so far. The bubble shows `shown`, which follows it at a reading
    /// pace: the stream arrives in bursts, and a burst dumped at once can't be read.
    var reply = "" {
        didSet { pace() }
    }
    private(set) var shown = ""
    /// What the latest reply's `[S1]` tags cite, once its run has finished.
    private(set) var replySources: [String: Source] = [:]
    /// Structured failure details when the latest run failed (live or restored from snapshot).
    private(set) var runFailure: RunFailure?
    private var turnDraft: TurnDraft?
    private var editedTurn: TurnDraft?
    private var followUpRunID: String?
    private(set) var sendScrollRevision = 0
    private var turnExternalSteps: [String] = []
    @ObservationIgnored private var externalToolCalls: [String: [String]] = [:]
    @ObservationIgnored private var sentAttachments: [String: [DraftAttachment]] = [:]

    var canEditAndResendFailedTurn: Bool {
        runFailure != nil && turnDraft != nil && !readingAttachments && !uploadingAttachments
    }

    var failedTurnExternalSteps: [String] { runFailure == nil ? [] : turnExternalSteps }
    private(set) var replySeq: Int?
    /// The main conversation so far, finished turns only: the reply being written is `shown`.
    private(set) var turns: [Turn] = []
    /// Where a source link pointed in this conversation; the window scrolls there.
    var focus: Focus?
    private(set) var focusRequest = 0
    private(set) var routineRevision = 0
    private(set) var inspector: InspectorSelection?
    private(set) var forgottenPreferences: Set<String> = []
    private(set) var forgettingPreferences: Set<String> = []
    private(set) var chromePause: ChromePause?
    private(set) var browserPrivate = false
    private(set) var returningChrome = false
    var draftAttachments: [DraftAttachment] = [] {
        didSet { if draftAttachments.isEmpty { clearAttachmentDropSummary() } }
    }
    private(set) var attachmentDropSummary: String? = nil
    private(set) var readingAttachments = false
    private(set) var uploadingAttachments = false
    /// What you last asked, shown faded above the reply so the answer keeps its context.
    private(set) var question = ""
    /// When the current run began, for "Working for 12s"; nil when bud isn't working.
    private(set) var runStart: Date?
    /// The last finished run's work, until its reply joins `turns`.
    private(set) var lastWork: Work?
    /// A reply (or part of one) you're answering; it's quoted at the top of your message.
    var replyingTo: String?
    /// While you hold the talk key: the pet waits, listening.
    var hearing = false {
        didSet { if hearing != oldValue { hearingSince = .now } }
    }
    @ObservationIgnored private var hearingSince = Date.now
    /// While the conversation window is open, it is where bud talks: the bubble stays shut.
    var windowOpen = false
    var focusComposerNonce: Int = 0
    /// What's waiting on the owner, oldest first, with enough detail to decide in the bubble.
    private(set) var approvals: [Approval] = []
    private(set) var setups: [CapabilitySetup] = [] {
        didSet {
            showStatus()
            monitorSetups()
        }
    }
    @ObservationIgnored private var setupMonitor: Task<Void, Never>?
    private(set) var updatingSetups: Set<String> = []
    private(set) var openedSetups: Set<String> = []
    private(set) var setupProblems: [String: String] = [:]
    var needsAttention: Bool { chromePause != nil || !approvals.isEmpty || !setups.isEmpty || stalledCount > 0 }
    /// How many things wait on you: decisions, setups, and stalled jobs. The pet's badge.
    var waitingCount: Int { openApprovals.count + setups.count + stalledCount }
    private var stalledCount: Int { activeTasks.filter { $0.status == "stalled" }.count }
    /// Pure approval deck state machine (selection index, deciding set, batch lock, failures).
    private(set) var approvalDeck = ApprovalDeckMachine()
    /// Decisions sent and not yet confirmed: their buttons stay disabled, so one click is one call.
    var deciding: Set<String> { approvalDeck.deciding }
    /// True while a batch approval is running, so single decisions wait for it.
    var approvingBatch: Bool { approvalDeck.approvingBatch }
    /// Why the last decision didn't go through, shown on the card.
    var decisionProblem: String? { approvalDeck.decisionProblem }
    var approvalFailures: [String: String] { approvalDeck.failures }
    /// True while any pending item is a question rather than a permission request.
    var hasQuestion: Bool { approvals.contains(where: \.isQuestion) }
    /// What the input field's text is for.
    var inputPurpose: InputPurpose = .ask
    /// Which side of the pet the bubble opens on, set by the panel as the pet is moved.
    var anchor = Anchor()
    var bubbleOpen = false
    var bubbleHovered = false
    /// The reply text's laid-out height, so the bubble can hug it.
    var replyHeight: CGFloat = 0
    /// Whether a scrolled reply has more text above or below what's visible.
    var replyMore: ReplyMore = .init()
    var inputOpen = false
    var draft = ""
    private var dismissedSuggestions: Set<WelcomeSuggestion> = []

    var showsWelcome: Bool {
        link == .connected && !running && turns.isEmpty && reply.isEmpty
            && pendingMessages.isEmpty && lastWork == nil && runFailure == nil
    }

    var welcomeSuggestions: [WelcomeSuggestion] {
        guard showsWelcome, !needsOnboarding, draft.isEmpty, inputPurpose == .ask,
              draftAttachments.isEmpty, replyingTo == nil, question.isEmpty else { return [] }
        return WelcomeSuggestion.allCases.filter { !dismissedSuggestions.contains($0) }
    }

    func dismissSuggestion(_ suggestion: WelcomeSuggestion) {
        dismissedSuggestions.insert(suggestion)
    }

    func useSuggestion(_ suggestion: WelcomeSuggestion) {
        guard welcomeSuggestions.contains(suggestion) else { return }
        draft = suggestion.prompt
        requestComposerFocus()
    }
    @ObservationIgnored private var savedDrafts: [InputPurpose: String] = [:]
    private(set) var heldMessages: [HeldMessage] = []
    private(set) var pendingMessages: [PendingMessage] = []
    private(set) var retryingHeldMessage = false
    /// Short job milestones (started, needs you, finished). Progress notes never come here.
    var notices: [Notice] = []
    /// Active background tasks/jobs and their helper pups (capped at max 4). A stalled job
    /// turns the pet to "needs you", like an open approval.
    private(set) var activeTasks: [RunningTask] = [] {
        didSet { showStatus() }
    }
    private(set) var backgroundItems: [BackgroundItem] = []
    private(set) var finishedReports: [BackgroundReport] = []
    private(set) var reportWorkspaceRoot: URL?
    private var previousReportScope: String?
    private var previousReportBase: URL?
    private var readReportURLs: Set<String> = []
    private(set) var backgroundActions: Set<String> = []
    @ObservationIgnored private var snapshotRefresh: Task<Void, Never>?
    var visiblePups: [RunningTask] { Array(activeTasks.prefix(4)) }
    var requiresSnapshotRefresh: Bool {
        !openApprovals.isEmpty || activeTasks.contains { $0.status == "stalled" }
    }
    /// Send to first streamed text, for the latency baseline.
    var lastFirstText: Duration?

    /// Pure connection lifecycle state machine with monotonic attempt fencing and exponential backoff.
    private(set) var connectionMachine = ConnectionMachine()
    /// Server package version reported by `/runtime`.
    private(set) var serverVersion: String?
    /// True when the server started without any configured model.
    var needsOnboarding = false
    /// Brief confirmation flag for the menu bar when diagnostics are copied.
    private(set) var diagnosticsCopied = false
    @ObservationIgnored private var diagnosticsClearTask: Task<Void, Never>?

    @ObservationIgnored private var connection: BudConnection?
    @ObservationIgnored private var session = ""
    @ObservationIgnored private var follower: Task<Void, Never>?
    @ObservationIgnored private var chromeMonitor: Task<Void, Never>?
    @ObservationIgnored private var handshake: Task<Void, Never>?
    /// Bumped by each start(), so a slower earlier connection can't install itself afterwards.
    private var generation: Int { connectionMachine.attempt }
    @ObservationIgnored private var approvalPoll: Task<Void, Never>?
    @ObservationIgnored private var batchTask: Task<Void, Never>?
    /// The newest stored event handled, so an older snapshot can't undo a newer event.
    @ObservationIgnored private var seenSeq = 0
    /// A message that failed to send, kept with its id so resending it can't run it twice.
    @ObservationIgnored private(set) var unsent: HeldMessage?
    @ObservationIgnored private(set) var sendTask: Task<Void, Never>?
    @ObservationIgnored private(set) var stopTask: Task<Void, Never>?

    func connectForTesting(_ connection: BudConnection, session: String = "s1") {
        self.connection = connection
        self.session = session
    }

    func sendOnboardingRequest(
        _ method: String, _ path: String, json: [String: Any]? = nil
    ) async throws -> [String: Any] {
        guard let connection else { throw ConnectionError.unreachable }
        let request = connection.request(method, path, json: json)
        return try await connection.send(request)
    }

    func conversationHistory(offset: Int) async throws -> Data {
        guard let connection else { throw ConnectionError.unreachable }
        let response = try await connection.send(
            "GET", "sessions", queryItems: [URLQueryItem(name: "offset", value: String(offset))])
        guard let conversations = response["conversations"] else { throw ConnectionError.notBudServer }
        return try JSONSerialization.data(withJSONObject: conversations)
    }

    @ObservationIgnored private var blocks: [(id: String, text: String)] = []
    /// Model requests already streamed. A second text.reset for one means bud is replaying that
    /// step after a restart, so its partial text is dropped instead of shown twice.
    @ObservationIgnored private var seenRequests: Set<String> = []
    @ObservationIgnored private var retry: Task<Void, Never>?
    @ObservationIgnored private var sentAt: ContinuousClock.Instant?
    @ObservationIgnored private var finishGesture: Task<Void, Never>?
    @ObservationIgnored private var pacer: Task<Void, Never>?
    /// True while the pet is being dragged, so letting go doesn't count as a click.
    @ObservationIgnored var dragging = false
    /// Which way the pet walks while you carry it; nil when it isn't moving.
    private(set) var walk: (move: PetMove, since: Date)?
    @ObservationIgnored private var lastPointerX: CGFloat?
    /// A short gesture the pet plays over its status (a wave, a hop), then drops.
    @ObservationIgnored private var reaction: (move: PetMove, since: Date)?
    @ObservationIgnored private var reactionAtStatusStart: (move: PetMove, since: Date)?
    @ObservationIgnored private nonisolated(unsafe) var activationObserver: (any NSObjectProtocol)?

    init() {
        activationObserver = NotificationCenter.default.addObserver(
            forName: NSApplication.didBecomeActiveNotification,
            object: nil,
            queue: .main
        ) { [weak self] _ in
            Task { @MainActor in
                self?.refreshSetupStatus()
            }
        }
    }

    deinit {
        if let activationObserver {
            NotificationCenter.default.removeObserver(activationObserver)
        }
    }

    /// Connect (or reconnect after a settings change): handshake, primary session, snapshot, stream.
    func start() {
        startConnection(resetBackoff: true)
    }

    func switchServer() {
        sendTask?.cancel()
        OnboardingStore.shared.reset()
        turns = []
        steps = []
        lastSteps = []
        lastWork = nil
        forgottenPreferences = []
        question = ""
        reply = ""
        shown = ""
        replySources = [:]
        runFailure = nil
        clearTurnDraft()
        sentAttachments = [:]
        runID = nil
        finishStop()
        replySeq = nil
        replyingTo = nil
        focus = nil
        pendingMessages = []
        draftAttachments = []
        notices = []
        needsOnboarding = false
        activity = .idle
        MacActionWorker.shared.start()
        start()
    }

    private func connectRuntime(
        settings: BudSettings, startLocalIfNeeded: Bool
    ) async throws -> (BudConnection, [String: Any]) {
        func connect() async throws -> (BudConnection, [String: Any]) {
            let connection = try BudConnection(settings: settings)
            return (connection, try await connection.send("GET", "runtime"))
        }

        do {
            return try await connect()
        } catch let error as ConnectionError {
            guard startLocalIfNeeded, settings.localService != nil else { throw error }
            switch error {
            case .unreachable, .noToken: break
            default: throw error
            }
        }

        try Task.checkCancellation()
        try await LocalBudService.start()
        for _ in 0..<20 {
            try await Task.sleep(for: .milliseconds(250))
            do {
                return try await connect()
            } catch ConnectionError.unreachable {
                continue
            } catch ConnectionError.noToken {
                continue
            }
        }
        throw ConnectionError.localStartupFailed
    }

    private func startConnection(resetBackoff: Bool) {
        if stopping { finishStop(error: "Connection changed before bud confirmed Stop.") }
        closeInspector()
        chromeMonitor?.cancel()
        chromeMonitor = nil
        forgettingPreferences = []
        chromePause = nil
        browserPrivate = false
        returningChrome = false
        setupMonitor?.cancel()
        setupMonitor = nil
        fastPollRemaining = 0
        batchTask?.cancel()
        approvalDeck.reset()
        setups = []
        updatingSetups = []
        openedSetups = []
        setupProblems = [:]
        activeTasks = []
        backgroundItems = []
        backgroundActions = []
        snapshotRefresh?.cancel()
        followUpRunID = nil
        connection = nil
        serverVersion = nil
        let effects = connectionMachine.reduce(.start(resetBackoff: resetBackoff))
        link = connectionMachine.link
        applyConnectionEffects(effects)
    }

    private func applyConnectionEffects(_ effects: [ConnectionMachine.Effect]) {
        for effect in effects {
            switch effect {
            case .cancelPending:
                handshake?.cancel()
                follower?.cancel()
                retry?.cancel()
                approvalPoll?.cancel()
            case .beginHandshake(let mine):
                let startLocalIfNeeded = connectionMachine.backoffAttempt == 0
                handshake = Task {
                    do {
                        let (initialConnection, runtime) = try await connectRuntime(
                            settings: BudSettings.load(), startLocalIfNeeded: startLocalIfNeeded)
                        var connection = initialConnection
                        connection.scope = runtime["scope"] as? String ?? ""
                        let runtimeVersion = runtime["version"] as? String
                        let needsSetup = (runtime["needs_onboarding"] as? Bool) ?? false
                        let primary = try await connection.send("POST", "sessions/primary", json: [:])
                        guard let session = primary["session_id"] as? String else {
                            throw ConnectionError.http(0, "no session returned")
                        }
                        let snapshot: [String: Any]
                        do {
                            snapshot = try await connection.send("GET", "sessions/\(session)/conversation")
                        } catch ConnectionError.http(404, _) {
                            snapshot = try await connection.send("GET", "sessions/\(session)")
                        }
                        let nextEffects = connectionMachine.reduce(.handshakeSucceeded(attempt: mine))
                        guard !nextEffects.isEmpty else { return }
                        self.connection = connection
                        self.serverVersion = runtimeVersion
                        self.needsOnboarding = needsSetup
                        if self.session != session || previousReportScope != connection.scope
                            || previousReportBase != connection.base {
                            finishedReports = []
                            reportWorkspaceRoot = nil
                            resolvedApprovalReceipts = []
                            editedTurn = nil
                        }
                        previousReportScope = connection.scope
                        previousReportBase = connection.base
                        self.session = session
                        if let key = reportReadKey {
                            readReportURLs = Set(UserDefaults.standard.stringArray(forKey: key) ?? [])
                        }
                        seenSeq = 0
                        apply(snapshot: snapshot)
                        let startSeq = snapshot["last_seq"] as? Int ?? 0
                        for next in nextEffects {
                            if case .startStream(let attempt) = next {
                                // The companion lives as long as the app, so a strong capture is fine.
                                follower = Task {
                                    await followEvents(connection, session: session, after: startSeq) { signal in
                                        Companion.shared.receive(signal, generation: attempt)
                                    }
                                }
                            }
                        }
                    } catch ConnectionError.unreachable {
                        let nextEffects = connectionMachine.reduce(
                            .handshakeFailed(
                                attempt: mine,
                                reason: "\(ConnectionError.unreachable)",
                                retryable: true,
                                jitterUnit: Double.random(in: 0...1)
                            ))
                        guard !nextEffects.isEmpty else { return }
                        link = connectionMachine.link
                        applyConnectionEffects(nextEffects)
                    } catch {
                        let nextEffects = connectionMachine.reduce(
                            .handshakeFailed(
                                attempt: mine,
                                reason: "\(error)",
                                retryable: false,
                                jitterUnit: 0.5
                            ))
                        guard !nextEffects.isEmpty else { return }
                        link = connectionMachine.link
                        applyConnectionEffects(nextEffects)
                    }
                }
            case .scheduleRetry(let mine, let delay):
                retry = Task {
                    try? await Task.sleep(for: delay)
                    guard !Task.isCancelled else { return }
                    let nextEffects = connectionMachine.reduce(.retryTimerFired(attempt: mine))
                    guard !nextEffects.isEmpty else { return }
                    link = connectionMachine.link
                    applyConnectionEffects(nextEffects)
                }
            case .startStream:
                break
            }
        }
    }

    func apply(snapshot: [String: Any]) {
        let snapshotStatus = snapshot["status"] as? String
        let latestRun = (snapshot["recent_runs"] as? [[String: Any]])?.last
        let latestRunID = latestRun?["run_id"] as? String
        let hasActiveRun = ["queued", "running", "stopping", "awaiting_approval"].contains(snapshotStatus ?? "")
        runID = hasActiveRun ? latestRunID : nil
        let latestRunFailed = (latestRun?["status"] as? String) == "failed"
        switch snapshotStatus {
        case "running", "queued", "stopping":
            activity = .working
            // Joined mid-run: the timer counts from now, not from a start it never saw.
            if runStart == nil { runStart = .now }
            runFailure = nil
        case "failed":
            activity = .failed
            runFailure = RunFailure(latestRun ?? [:])
        case "paused" where latestRunFailed:
            activity = .failed
            runFailure = RunFailure(latestRun ?? [:])
        default:
            if snapshotStatus == nil, latestRunFailed {
                activity = .failed
                runFailure = RunFailure(latestRun ?? [:])
            } else {
                activity = .idle
                runFailure = nil
            }
        }
        setOpenApprovals(from: snapshot)
        pendingMessages = (snapshot["queued_messages"] as? [[String: Any]] ?? []).compactMap {
            guard let id = $0["message_id"] as? String, let text = $0["text"] as? String else {
                return nil
            }
            return PendingMessage(id: id, text: text)
        }
        // The main chat's turns; a job's messages live in the job, not here.
        let transcript = (snapshot["transcript"] as? [[String: Any]] ?? []).filter {
            $0["task_id"] == nil || $0["task_id"] is NSNull
        }
        turns = transcript.compactMap { turn in
            let attachments = ChatAttachment.decode(turn["attachments"])
            let routine = RoutineCard(turn["routine"])
            let owner = turn["role"] as? String == "user"
            let work = owner ? nil : Work.recorded(turn)
            guard let text = turn["text"] as? String,
                  !text.isEmpty || !attachments.isEmpty || routine != nil || work != nil
            else { return nil }
            return Turn(
                fromOwner: owner, text: text, work: work, seq: turn["seq"] as? Int,
                sources: Citations.turnSources(turn),
                attachments: attachments, routine: routine,
                desktopJobID: turn["desktop_job_id"] as? String, messageID: turn["message_id"] as? String)
        }
        question = turns.last(where: \.fromOwner)?.text ?? ""
        if let turnDraft, turns.last(where: \.fromOwner)?.seq != turnDraft.seq {
            clearTurnDraft()
        }
        if runFailure != nil, turnDraft == nil, let owner = turns.last(where: \.fromOwner),
           let seq = owner.seq, let id = owner.messageID, owner.attachments.isEmpty {
            let prompt = Self.unquoted(owner.text)
            turnDraft = TurnDraft(text: prompt.text, quote: prompt.quote, attachments: [], seq: seq, messageID: id)
        }
        if !hasActiveRun {
            if runFailure == nil { clearTurnDraft() }
            confirmRunFinished(id: latestRunID)
        }
        // Only a reply to the latest message: after a newer message, an older reply misleads.
        // It becomes the reply, not a turn: the latest reply is always `reply`, so it's drawn once.
        lastWork = nil
        if runFailure == nil, let last = turns.last, !last.fromOwner, last.routine == nil, last.desktopJobID == nil {
            replySeq = last.seq
            replySources = last.sources
            lastWork = last.work
            reply = last.text
            turns.removeLast()
        } else {
            replySeq = nil
            replySources = [:]
            reply = ""
        }
        // An old reply isn't news: it appears whole.
        showWhole()
        // Something already waiting on you is shown, not left behind the dot.
        if needsAttention { bubbleOpen = true }
        routineRevision += 1
    }

    /// Moves `shown` toward `reply`. The step grows with the backlog, so a long burst eases in
    /// over about a second instead of landing at once, and a slow stream is shown as it comes.
    private func pace() {
        if !reply.hasPrefix(shown) {
            // The reply was replaced (a new turn, a replayed step): keep only what still holds.
            shown = String(reply.commonPrefix(with: shown))
        }
        guard pacer == nil, shown.count < reply.count else { return }
        pacer = Task {
            while !Task.isCancelled {
                let backlog = reply.count - shown.count
                if backlog <= 0 { break }
                shown = String(reply.prefix(shown.count + max(3, backlog / 30)))
                try? await Task.sleep(for: .milliseconds(25))
            }
            // A cancelled pacer was already replaced; only a finished one clears its slot.
            if !Task.isCancelled { pacer = nil }
        }
    }

    private func showWhole() {
        pacer?.cancel()
        pacer = nil
        shown = reply
    }

    private func showStatus() {
        running = activity == .working
        let stalled = activeTasks.contains { $0.status == "stalled" }
        let waiting = chromePause != nil || !openApprovals.isEmpty || !setups.isEmpty || stalled
        if activity != .done || waiting {
            finishGesture?.cancel()
            finishGesture = nil
        }
        if waiting, activity == .done {
            activity = .idle
            return
        }
        status = waiting ? .needsYou : activity
    }

    /// The snapshot's pending list is the authority. Events alone can't tell: a parked
    /// approval stays open, and a job's approval is decided in the job's own session.
    private func setOpenApprovals(from snapshot: [String: Any]) {
        let at = snapshot["last_seq"] as? Int ?? 0
        guard at >= seenSeq else { return }
        seenSeq = at
        let previous = Dictionary(uniqueKeysWithValues: setups.map { ($0.id, $0) })
        setups = (snapshot["pending_setup"] as? [[String: Any]] ?? []).compactMap {
            guard var setup = CapabilitySetup($0),
                  !["connected", "cancelled", "rejected", "dismissed"].contains(setup.status) else { return nil }
            setup.url = setup.status == "failed" ? nil : setup.url ?? previous[setup.id]?.url
            return setup
        }
        openedSetups.formIntersection(setups.lazy.filter { $0.status != "failed" }.map(\.id))
        setupProblems = setupProblems.filter { key, _ in setups.contains { $0.id == key } }
        let pending = snapshot["pending_approvals"] as? [[String: Any]] ?? []
        var jobs: [Int: String] = [:]
        let rawTasks = snapshot["tasks"] as? [[String: Any]] ?? []
        for task in rawTasks {
            if let id = task["task_id"] as? Int { jobs[id] = task["title"] as? String }
        }
        if let raw = snapshot["background_items"] as? [[String: Any]] {
            backgroundItems = raw.compactMap(BackgroundItem.init)
        }
        for task in rawTasks where task["status"] as? String == "completed" {
            if let path = task["report"] as? String, let url = reportTarget(path) {
                recordReport(url, title: task["title"] as? String ?? "Report")
            }
        }
        let now = Date()
        activeTasks = rawTasks.compactMap { dict in
            guard let id = dict["task_id"] as? Int,
                  var status = dict["status"] as? String else { return nil }
            if let stalled = dict["stalled"] as? String, !stalled.isEmpty { status = "stalled" }
            if let existing = activeTasks.first(where: { $0.id == id }) {
                if !["completed", "failed", "cancelled"].contains(status) {
                    var updated = existing
                    updated.status = status
                    updated.sessionID = dict["session_id"] as? String ?? existing.sessionID
                    updated.progress = dict["progress"] as? String
                    return updated
                } else if let finishedAt = existing.finishedAt, now.timeIntervalSince(finishedAt) < 3.5 {
                    return existing
                }
                return nil
            }
            if ["completed", "failed", "cancelled"].contains(status) { return nil }
            let title = dict["title"] as? String ?? "Task \(id)"
            return RunningTask(
                id: id, title: title.isEmpty ? "Task \(id)" : title, status: status,
                sessionID: dict["session_id"] as? String, progress: dict["progress"] as? String)
        }
        approvals = pending.compactMap { Approval($0, jobs: jobs) }
        closeStaleInput()
        if !Set(approvals.map(\.id)).isSubset(of: openApprovals) { arrivals += 1 }
        openApprovals = Set(approvals.map(\.id))
        questionFlows = questionFlows.filter { openApprovals.contains($0.key) }
        approvalDeck.sync(ids: approvals.map(\.id))
        approvalPoll?.cancel()
        // Child-session activity is not streamed here. Refresh until open decisions and
        // stalled jobs no longer need the owner.
        if requiresSnapshotRefresh {
            approvalPoll = Task {
                try? await Task.sleep(for: .seconds(10))
                if !Task.isCancelled { refreshApprovals() }
            }
        }
    }

    private func refreshApprovals() {
        guard let connection else { return }
        let mine = generation
        let session = session
        snapshotRefresh?.cancel()
        snapshotRefresh = Task {
            guard let snapshot = try? await connection.send("GET", "sessions/\(session)"),
                  !Task.isCancelled, mine == generation else { return }
            setOpenApprovals(from: snapshot)
        }
    }

    func refreshBackgroundJobs() { refreshApprovals() }

    func changeBackgroundJob(_ action: BackgroundJobAction) {
        guard let connection, backgroundActions.insert(action.key).inserted else { return }
        let session = session
        let mine = generation
        Task {
            defer { if mine == generation { backgroundActions.remove(action.key) } }
            do {
                try await connection.changeBackgroundJob(action, session: session)
                guard mine == generation else { return }
                if case .cancel(let id) = action { backgroundItems.removeAll { $0.id == id } }
            } catch {
                guard mine == generation else { return }
                nudge("Could not update the background job. Try again.")
            }
            refreshApprovals()
        }
    }

    // MARK: Actions

    func requestComposerFocus() {
        if self === Self.shared { ConversationWindow.shared.show() }
        focusComposerNonce += 1
    }

    func editAndResendFailedTurn() {
        guard canEditAndResendFailedTurn, let turnDraft else { return }
        if inputPurpose != .ask { write(.ask) }
        draft = turnDraft.text
        draftAttachments = turnDraft.attachments
        clearAttachmentDropSummary()
        replyingTo = turnDraft.quote
        editedTurn = turnDraft
        runFailure = nil
        clearTurnDraft()
        activity = .idle
        inputOpen = true
        requestComposerFocus()
    }

    private func clearTurnDraft() {
        turnDraft = nil
        turnExternalSteps = []
        externalToolCalls = [:]
    }

    /// Opens a cited message or a workspace file. Returns false for other links.
    func openSource(_ url: URL) -> Bool {
        guard let target = Citations.target(url) else { return false }
        ConversationWindow.shared.show()
        guard let connection else { return true }
        let mine = generation
        let requested = SourcePanel(target: target)
        if let focus = chatFocus(for: requested) {
            closeInspector()
            highlight(focus)
            return true
        }
        let request = UUID()
        guard toggleInspector(.source(requested, request: request)) else { return true }
        Task {
            let found: [String: Any]?
            let unavailable: String
            switch target {
            case .turn(let session, let seq):
                found = try? await connection.send("GET", "sessions/\(session)/source/\(seq)")
                unavailable = "This message isn't available anymore."
            case .workspace(let path):
                found = try? await connection.send(
                    "GET", "workspace/source", queryItems: [URLQueryItem(name: "path", value: path)])
                unavailable = "This file isn't available anymore."
            }
            // Another link was followed, or the connection changed, while this one loaded.
            guard mine == generation, case .source(_, let current) = inspector,
                  current == request else { return }
            guard let panel = found.flatMap(SourcePanel.init) else {
                inspector = .source(SourcePanel(target: target, problem: unavailable), request: request)
                return
            }
            inspector = .source(panel, request: request)
        }
        return true
    }

    var canAddAttachments: Bool {
        inputPurpose == .ask && !readingAttachments && !uploadingAttachments
            && draftAttachments.count < DraftAttachment.maxCount
    }

    func addAttachments(_ urls: [URL]) {
        guard inputPurpose == .ask, !readingAttachments, !uploadingAttachments, !urls.isEmpty else { return }
        clearAttachmentDropSummary()
        guard draftAttachments.count < DraftAttachment.maxCount else {
            let skipped = urls.map { $0.lastPathComponent.isEmpty ? $0.absoluteString : $0.lastPathComponent }
            attachmentDropSummary = "Skipped \(skipped.map { "\($0) (attachment limit)" }.joined(separator: ", "))."
            nudge("You can attach up to five files per message.")
            return
        }
        readingAttachments = true
        let mine = generation
        Task {
            defer { readingAttachments = false }
            var skipped: [String] = []
            var singleOversized = false
            for url in urls {
                let name = url.lastPathComponent.isEmpty ? url.absoluteString : url.lastPathComponent
                guard draftAttachments.count < DraftAttachment.maxCount else {
                    skipped.append("\(name) (attachment limit)")
                    continue
                }
                do {
                    let file = try await Task.detached { try DraftAttachment.read(url) }.value
                    guard mine == generation else { return }
                    draftAttachments.append(file)
                } catch DraftAttachment.ReadError.unsupportedFile {
                    skipped.append("\(name) (unsupported)")
                } catch let error as CocoaError where error.code == .fileReadTooLarge {
                    skipped.append("\(name) (over 25 MiB)")
                    if urls.count == 1 { singleOversized = true }
                } catch {
                    skipped.append("\(name) (couldn’t read)")
                }
            }
            guard mine == generation, !skipped.isEmpty else { return }
            attachmentDropSummary = "Skipped \(skipped.joined(separator: ", "))."
            if singleOversized {
                nudge("Files can be up to 25 MiB.")
            }
        }
    }

    func clearAttachmentDropSummary() {
        attachmentDropSummary = nil
    }

    func removeAttachment(_ id: String) {
        draftAttachments.removeAll { $0.id == id }
    }

    func attachPastedImage(_ pngData: Data) -> Bool {
        guard inputPurpose == .ask, !pngData.isEmpty else { return false }
        guard canAddAttachments else {
            if draftAttachments.count >= DraftAttachment.maxCount {
                nudge("You can attach up to five files per message.")
            }
            return false
        }
        guard pngData.count <= DraftAttachment.limit else {
            nudge("Choose an image up to 25 MiB.")
            return false
        }
        do {
            let file = try DraftAttachment.stageScreenshot(
                pngData, existingNames: draftAttachments.map(\.reference.name))
            defer { try? FileManager.default.removeItem(at: file.deletingLastPathComponent()) }
            draftAttachments.append(try DraftAttachment.read(file))
            return true
        } catch {
            nudge("Couldn’t prepare the screenshot. Try copying it again.")
            return false
        }
    }

    func selection(for file: ChatAttachment, in sourceSession: String? = nil) -> AttachmentSelection? {
        connection.map { AttachmentSelection(file: file, session: sourceSession ?? session, connection: $0) }
    }

    func openAttachment(_ file: ChatAttachment, in sourceSession: String? = nil) {
        guard let selection = selection(for: file, in: sourceSession) else {
            nudge("Reconnect to Bud to open the attachment.")
            return
        }
        toggleInspector(.attachment(selection))
    }

    func openRoutines(_ id: String? = nil, occurrence: String? = nil) {
        guard let connection else {
            nudge("Reconnect to Bud to view routines.")
            return
        }
        if id == nil, case .routine = inspector {
            closeInspector()
            return
        }
        toggleInspector(.routine(RoutineSelection(
            connection: connection, session: session, routineID: id, occurrenceID: occurrence)))
    }

    func openBrowserView() {
        guard let connection else {
            nudge("Reconnect to Bud to view the browser.")
            return
        }
        toggleInspector(.browser(BrowserSelection(connection: connection)))
    }

    func openBrowserFrame(_ frame: TurnProvenance.BrowserFrame) {
        guard let connection else {
            nudge("Reconnect to Bud to view the frame.")
            return
        }
        toggleInspector(.browserFrame(BrowserFrameSelection(frame: frame, connection: connection)))
    }

    private func monitorChrome() {
        guard chromeMonitor == nil, let connection else { return }
        let mine = generation
        chromeMonitor = Task {
            while !Task.isCancelled, mine == generation {
                do {
                    let status = try await connection.send("GET", "browser/view")
                    guard !Task.isCancelled, mine == generation else { return }
                    if !returningChrome { applyBrowserStatus(status) }
                } catch ConnectionError.http(404, _) {
                    return
                } catch {
                    // Keep a known pause until the server confirms it ended.
                }
                let hasSavedFrame: Bool
                if case .browserFrame = inspector { hasSavedFrame = true } else { hasSavedFrame = false }
                let watching = running || browserPrivate || hasSavedFrame
                do { try await Task.sleep(for: .seconds(watching ? 1 : 5)) } catch { return }
            }
        }
    }

    private func applyBrowserStatus(_ status: [String: Any]) {
        guard let isPrivate = status["private"] as? Bool else { return }
        browserPrivate = isPrivate
        let pause = ChromePause(status)
        guard pause != chromePause else { return }
        chromePause = pause
        if pause != nil {
            bubbleOpen = true
        } else if !running, shown.isEmpty, !needsAttention, runFailure == nil, notices.isEmpty {
            bubbleOpen = false
        }
        showStatus()
    }

    func returnChromeControl() async {
        guard chromePause == .manual, let connection, !returningChrome else { return }
        let mine = generation
        returningChrome = true
        defer { if mine == generation { returningChrome = false } }
        do {
            let status = try await connection.send("POST", "browser/view/resume")
            guard mine == generation else { return }
            applyBrowserStatus(status)
        } catch {
            if mine == generation { nudge("Could not give control back to Bud. Try again.") }
        }
    }

    func forgetPreference(_ id: String) async {
        guard let connection, !forgottenPreferences.contains(id), forgettingPreferences.insert(id).inserted
        else { return }
        let mine = generation
        defer { if mine == generation { forgettingPreferences.remove(id) } }
        do {
            try await connection.forgetPreference(id)
        } catch ConnectionError.http(404, _) {
            // The preference has already been removed from this account.
        } catch {
            if mine == generation { nudge("Could not forget this preference. Try again.") }
            return
        }
        if mine == generation { forgottenPreferences.insert(id) }
    }

    var inlineRichContext: InlineRichContext {
        InlineRichContext(connection: connection, openWidget: openWidget)
    }

    func workspaceSource(_ path: String) async -> String? {
        try? await connection?.workspaceSource(path)
    }

    func openWidget(_ widget: InlineWidget) {
        if self === Self.shared { ConversationWindow.shared.show() }
        inspector = .widget(widget)
    }

    func openReport(_ file: URL) {
        if self === Self.shared { ConversationWindow.shared.show() }
        if let index = finishedReports.firstIndex(where: { $0.id == file }) {
            finishedReports[index].unread = false
            if readReportURLs.insert(file.absoluteString).inserted, let key = reportReadKey {
                UserDefaults.standard.set(readReportURLs.sorted(), forKey: key)
            }
        }
        inspector = .report(file)
    }

    private var reportReadKey: String? {
        guard let connection, self === Self.shared else { return nil }
        return "readBackgroundReports.\(connection.base.absoluteString)|\(connection.scope)|\(session)"
    }

    private func recordReport(_ file: URL, title: String) {
        guard !finishedReports.contains(where: { $0.id == file }) else { return }
        let unread = !readReportURLs.contains(file.absoluteString)
        finishedReports.insert(BackgroundReport(id: file, title: title, unread: unread), at: 0)
    }

    @discardableResult
    func toggleInspector(_ selection: InspectorSelection) -> Bool {
        inspector = inspector?.target == selection.target ? nil : selection
        return inspector != nil
    }

    func closeInspector() {
        inspector = nil
    }

    func openDesktopDelivery(_ jobID: String) {
        guard let connection else {
            nudge("Reconnect to Bud to open the browser delivery.")
            return
        }
        toggleInspector(.delivery(DesktopDeliverySelection(
            connection: connection, session: session, jobID: jobID)))
    }

    /// Where the panel's cited message sits in the chat on screen, if it's there.
    func chatFocus(for panel: SourcePanel) -> Focus? {
        guard case .turn(let sourceSession, let seq) = panel.target,
              sourceSession == session else { return nil }
        if let turn = turns.first(where: { $0.seq == seq }) { return .turn(turn.id) }
        return seq == replySeq ? .latest : nil
    }

    private func highlight(_ target: Focus) {
        focus = target
        focusRequest += 1
    }

    func receiveSetup(_ data: [String: Any], replacing: Bool = false) {
        guard var incoming = CapabilitySetup(data) else { return }
        if ["connected", "cancelled", "rejected", "dismissed"].contains(incoming.status) {
            setups.removeAll { $0.id == incoming.id }
            updatingSetups.remove(incoming.id)
            openedSetups.remove(incoming.id)
            setupProblems.removeValue(forKey: incoming.id)
            return
        }
        let index = setups.firstIndex(where: { $0.id == incoming.id })
        if let index, !replacing {
            var current = setups[index]
            current.status = incoming.status
            current.reason = incoming.reason
            incoming = current
        }
        if incoming.status == "failed" {
            incoming.url = nil
            openedSetups.remove(incoming.id)
        }
        if let index {
            setups[index] = incoming
        } else {
            setups.append(incoming)
            arrivals += 1
        }
        bubbleOpen = true
    }

    @ObservationIgnored var fastPollRemaining = 0

    func connectSetup(
        _ setup: CapabilitySetup,
        openBrowser: @escaping @MainActor (URL) -> Bool = { NSWorkspace.shared.open($0) }
    ) {
        guard let connection, !updatingSetups.contains(setup.id),
              let current = setups.first(where: { $0.id == setup.id }) else { return }
        setupProblems.removeValue(forKey: setup.id)
        func open(_ url: URL) {
            if openBrowser(url) {
                openedSetups.insert(setup.id)
                triggerFastPolling()
            } else {
                setupProblems[setup.id] = "Could not open your browser. Try again."
            }
        }
        if let url = current.url {
            open(url)
            return
        }
        updatingSetups.insert(setup.id)
        let mine = generation
        Task {
            defer { if mine == generation { updatingSetups.remove(setup.id) } }
            do {
                let result = try await connection.send(
                    "POST", "connections/\(setup.id)/connect", json: ["resume": true])
                guard mine == generation,
                      let index = setups.firstIndex(where: { $0.id == setup.id }),
                      setups[index].status != "failed" || current.status == "failed" else { return }
                guard let url = CapabilitySetup.signInURL(result["url"] as? String) else {
                    setupProblems[setup.id] = "The sign-in link is unavailable. Try again."
                    return
                }
                setups[index].url = url
                open(url)
            } catch {
                guard mine == generation, setups.contains(where: { $0.id == setup.id }) else { return }
                setupProblems[setup.id] = "\(error)"
            }
        }
    }

    func cancelSetup(_ setup: CapabilitySetup) {
        guard let connection, !updatingSetups.contains(setup.id) else { return }
        updatingSetups.insert(setup.id)
        setupProblems.removeValue(forKey: setup.id)
        let mine = generation
        let route = "sessions/\(session)/setup/\(setup.id)/cancel"
        Task {
            do {
                let result = try await connection.send("POST", route)
                guard mine == generation else { return }
                receiveSetup(result)
            } catch {
                guard mine == generation else { return }
                setupProblems[setup.id] = "\(error)"
            }
            updatingSetups.remove(setup.id)
        }
    }

    func triggerFastPolling() {
        fastPollRemaining = 3
        refreshSetupStatus()
    }

    func refreshSetupStatus() {
        setupMonitor?.cancel()
        setupMonitor = nil
        monitorSetups()
    }

    private func monitorSetups() {
        if setups.isEmpty {
            setupMonitor?.cancel()
            setupMonitor = nil
            fastPollRemaining = 0
            return
        }
        guard setupMonitor == nil, let connection else { return }
        let mine = generation
        setupMonitor = Task {
            while !Task.isCancelled, mine == generation, !setups.isEmpty {
                if link == .connected {
                    for setup in setups {
                        await refreshSetup(setup, connection: connection, generation: mine)
                    }
                }
                let delay: Duration
                if fastPollRemaining > 1 {
                    delay = .seconds(1)
                    fastPollRemaining -= 1
                } else if fastPollRemaining == 1 {
                    delay = .seconds(2)
                    fastPollRemaining = 0
                } else {
                    delay = .seconds(5)
                }
                do {
                    try await Task.sleep(for: delay)
                } catch {
                    break
                }
            }
        }
    }

    private func refreshSetup(
        _ setup: CapabilitySetup, connection: BudConnection, generation mine: Int
    ) async {
        guard !Task.isCancelled, setups.contains(where: { $0.id == setup.id }) else { return }
        do {
            let result = try await connection.send(
                "POST", "sessions/\(session)/setup/\(setup.id)/check")
            guard mine == generation, !Task.isCancelled, setups.contains(where: { $0.id == setup.id }) else { return }
            receiveSetup(result)
            setupProblems[setup.id] = result["status"] as? String == "failed"
                ? result["reason"] as? String : nil
        } catch {
            guard mine == generation, !Task.isCancelled, setups.contains(where: { $0.id == setup.id }) else { return }
            setupProblems[setup.id] = "\(error)"
        }
    }

    /// Sends what's in the field, or `spoken` words. Spoken words sent as a message leave the
    /// field as it was; spoken revisions are added to the field for you to confirm with Return.
    /// `messageID` resends a held recording under its first id, so it can't arrive twice.
    func send(spoken: String? = nil, messageID heldID: String? = nil) {
        if spoken == nil, inputPurpose == .ask, readingAttachments || uploadingAttachments { return }
        let text = (spoken ?? draft).trimmingCharacters(in: .whitespacesAndNewlines)
        let files = spoken == nil && inputPurpose == .ask ? draftAttachments : []
        guard !text.isEmpty || !files.isEmpty else { return }
        guard let connection else {
            // Never lose what was said: it waits apart from the field, ready to resend.
            if spoken != nil { holdSpeech(text, because: "bud isn't connected, so that wasn't sent.") }
            return
        }
        let retry = spoken == nil && unsent?.text == text && unsent?.attachments == files ? unsent : nil
        if inputPurpose == .ask, let retry,
           (retry.session != session || retry.base != connection.base || retry.scope != connection.scope) {
            nudge("Reconnect to the original bud session to retry this message.")
            return
        }
        if spoken != nil, inputPurpose != .ask {
            draft = draft.isEmpty ? text : draft + " " + text
            inputOpen = true
            return
        }
        switch inputPurpose {
        case .revise(let id):
            clearAttachmentDropSummary()
            respond(to: id, path: "revise", body: [
                "text": text, "message_id": UUID().uuidString.replacingOccurrences(of: "-", with: ""),
            ])
            return
        case .ask:
            break
        }
        if needsOnboarding {
            if spoken != nil { holdSpeech(text, because: "Add a model to send messages.") }
            OnboardingWindow.shared.show()
            return
        }
        if spoken == nil {
            draft = ""
            draftAttachments = []
            inputOpen = false
        }
        // A reply to something bud said carries it as a markdown quote, so bud sees what you mean.
        let message = retry?.payload ?? (replyingTo.map { Self.quote($0) + "\n\n" + text } ?? text)
        replyingTo = nil
        let messageID = heldID ?? retry?.id ?? UUID().uuidString.replacingOccurrences(of: "-", with: "")
        let edited = spoken == nil ? editedTurn : nil
        let supersedes = retry?.supersedesMessageID ?? edited?.messageID
        if spoken == nil { editedTurn = nil }
        if let edited {
            replaceSupersededTurn(id: supersedes, fallbackSeq: edited.seq)
        }
        sendScrollRevision += 1
        if running {
            if !pendingMessages.contains(where: { $0.id == messageID }) {
                pendingMessages.append(PendingMessage(id: messageID, text: message))
            }
        } else {
            // The old reply moves into the conversation now, so the bubble clears at once.
            archiveReply()
            reply = ""
            runFailure = nil
            question = text
            blocks = []
            bubbleOpen = true
        }
        // The pet starts working when bud says so (user.message), not on a hopeful send.
        sentAt = .now
        lastFirstText = nil
        let destination = session
        // A typed message waiting for its retry keeps its id; speech never clears it.
        if spoken == nil { unsent = nil }
        if !files.isEmpty {
            uploadingAttachments = true
            sentAttachments[messageID] = files
        }
        sendTask = Task {
            defer { if !files.isEmpty { uploadingAttachments = false } }
            do {
                try await connection.postMessage(
                    message, id: messageID, session: destination, attachments: files,
                    supersedesMessageID: supersedes)
            } catch {
                guard !Task.isCancelled else { return }
                sentAttachments.removeValue(forKey: messageID)
                pendingMessages.removeAll { $0.id == messageID }
                // Keep what was typed: put it back in the field so one Return resends it. The
                // request may have arrived before the error, so the resend reuses its id and
                // bud runs it at most once.
                nudge("Couldn't send: \(error)")
                if spoken != nil {
                    holdSpeech(text, id: messageID, because: "That didn't send.")
                } else if draft.isEmpty, draftAttachments.isEmpty, inputPurpose == .ask,
                          session == destination,
                          self.connection?.base == connection.base,
                          self.connection?.scope == connection.scope {
                    draft = text
                    draftAttachments = files
                    unsent = HeldMessage(
                        id: messageID, text: text, payload: message, session: destination,
                        base: connection.base, scope: connection.scope, attachments: files,
                        supersedesMessageID: supersedes)
                    inputOpen = true
                } else {
                    heldMessages.append(HeldMessage(
                        id: messageID, text: text, payload: message, session: destination,
                        base: connection.base, scope: connection.scope, attachments: files,
                        supersedesMessageID: supersedes))
                }
            }
        }
        if spoken == nil, Bundle.main.bundleURL.pathExtension == "app" {
            BudSounds.playMessageSent()
        }
    }

    func retryHeldMessage() {
        guard let connection, let held = heldMessages.first, !retryingHeldMessage else { return }
        guard held.session == session, held.base == connection.base, held.scope == connection.scope else {
            nudge("Reconnect to the original bud session to retry this message.")
            return
        }
        retryingHeldMessage = true
        replaceSupersededTurn(id: held.supersedesMessageID)
        sendScrollRevision += 1
        if !held.attachments.isEmpty { sentAttachments[held.id] = held.attachments }
        sendTask = Task {
            do {
                try await connection.postMessage(
                    held.payload, id: held.id, session: held.session, attachments: held.attachments,
                    supersedesMessageID: held.supersedesMessageID)
                heldMessages.removeAll { $0.id == held.id }
            } catch {
                sentAttachments.removeValue(forKey: held.id)
                nudge("Couldn't send: \(error)")
            }
            retryingHeldMessage = false
        }
    }

    func dropHeldMessage() {
        guard !heldMessages.isEmpty, !retryingHeldMessage else { return }
        heldMessages.removeFirst()
    }

    /// Spoken words that couldn't go out, held apart from the field, which keeps what you typed.
    private(set) var unsentSpeech: String?
    /// The id a held recording was first sent under, when it got that far.
    @ObservationIgnored private var unsentSpeechID: String?
    private var focusedQuestion: SpeechDestination?

    var speechDestination: SpeechDestination {
        if case .question(let id, let position) = focusedQuestion,
           questionFlows[id]?.answers.index == position, !deciding.contains(id) {
            return .question(id: id, position: position)
        }
        if case .revise(let id) = inputPurpose { return .revise(id) }
        return .ask
    }

    func focusQuestion(_ id: String, position: Int, focused: Bool) {
        let destination = SpeechDestination.question(id: id, position: position)
        if focused {
            focusedQuestion = destination
        } else if focusedQuestion == destination {
            focusedQuestion = nil
        }
    }

    /// Hold the words if their destination changes while the owner speaks.
    func say(_ text: String, meant destination: SpeechDestination) {
        guard destination == speechDestination else {
            holdSpeech(text, because: "Things changed while you were talking, so that wasn't sent.")
            return
        }
        deliverSpeech(text, to: destination)
    }

    func resendSpeech() {
        guard let text = unsentSpeech else { return }
        let id = unsentSpeechID
        unsentSpeech = nil
        unsentSpeechID = nil
        deliverSpeech(text, to: speechDestination, messageID: id)
    }

    private func deliverSpeech(_ text: String, to destination: SpeechDestination, messageID: String? = nil) {
        if case .question(let id, let position) = destination, let flow = questionFlows[id] {
            let existing = flow.answers.typed(at: position) ?? ""
            flow.answers.type(existing.isEmpty ? text : existing + " " + text, at: position)
        } else {
            send(spoken: text, messageID: messageID)
        }
    }

    func dropSpeech() {
        unsentSpeech = nil
        unsentSpeechID = nil
    }

    private func holdSpeech(_ text: String, id: String? = nil, because reason: String) {
        unsentSpeech = text
        unsentSpeechID = id
        nudge(reason)
    }

    /// A short line in the bubble, for things like "voice isn't set up yet". Cleared with the
    /// next message, like job notices.
    func nudge(_ text: String) {
        if !notices.contains(where: { $0.text == text }) {
            notices = Array((notices + [Notice(text: text)]).suffix(3))
        }
        bubbleOpen = true
    }

    func dismissTransientNotices(ifLatest id: Notice.ID) {
        guard notices.last(where: { $0.report == nil })?.id == id else { return }
        notices.removeAll { $0.report == nil }
    }

    func editQueuedMessage(id: String, text: String) async -> Bool {
        let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return false }
        guard let connection else {
            nudge("That message already started running.")
            return false
        }
        let original = pendingMessages.first(where: { $0.id == id })
        let mine = generation
        do {
            _ = try await connection.send(
                "PATCH", "sessions/\(session)/queue/\(id)", json: ["text": trimmed])
            guard mine == generation else { return false }
            if let original, let index = pendingMessages.firstIndex(of: original) {
                pendingMessages[index].text = trimmed
            }
            return true
        } catch {
            guard mine == generation else { return false }
            if case ConnectionError.http(409, "Message is no longer queued") = error {
                pendingMessages.removeAll { $0.id == id }
            }
            nudge("That message already started running.")
            return false
        }
    }

    func cancelQueuedMessage(id: String) async -> Bool {
        guard let connection else { return false }
        let mine = generation
        guard let result = try? await connection.send("DELETE", "sessions/\(session)/queue/\(id)"),
              mine == generation, let cancelled = result["cancelled"] as? Bool else { return false }
        pendingMessages.removeAll { $0.id == id }
        if cancelled { sentAttachments.removeValue(forKey: id) }
        return cancelled
    }

    func stop() {
        stopResponse()
    }

    func stopResponse() {
        requestStop(allWork: false)
    }

    func stopAllWork() {
        requestStop(allWork: true)
    }

    private func requestStop(allWork: Bool) {
        guard !stopping else { return }
        guard let connection else {
            stopError = "Connect to bud to stop work."
            return
        }
        if allWork { batchTask?.cancel() }
        stopping = true
        stopError = nil
        stopRequest = StopRequest(runID: runID, runFinished: !running && runID == nil)
        let mine = generation
        let endpoint = allWork ? "stop" : "stop-response"
        let path = "sessions/\(session)/\(endpoint)"
        stopTask = Task {
            do {
                let result = try await connection.send("POST", path, json: [:])
                guard mine == generation, stopRequest != nil else { return }
                guard let requested = result["stop_requested"] as? Bool else {
                    finishStop(error: "Bud did not confirm Stop.")
                    return
                }
                stopRequest?.acknowledged = true
                if !requested || stopRequest?.runFinished == true { finishStop() }
            } catch {
                guard mine == generation, stopRequest != nil else { return }
                if !allWork, case ConnectionError.http(404, _) = error {
                    finishStop(error: "This server can only stop all work.")
                } else {
                    finishStop(error: "Couldn’t stop: \(error)")
                }
            }
        }
    }

    private func confirmRunFinished(id: String?) {
        guard let request = stopRequest, request.runID == nil || request.runID == id else { return }
        stopRequest?.runFinished = true
        if request.acknowledged { finishStop() }
    }

    private func finishStop(error: String? = nil) {
        stopRequest = nil
        stopping = false
        stopError = error
    }

    // MARK: The pet's body language

    /// What the pet is doing, as facts; the sprite turns them into a frame, since only it
    /// knows how long each animation lasts.
    var pose: PetPose {
        PetPose(
            status: PetMove.of(status), statusSince: statusSince, walk: walk,
            listeningSince: hearing ? hearingSince : nil, reaction: reaction,
            reactionAtStatusStart: reactionAtStatusStart, isRunFinish: status == .done)
    }

    /// Plays `move` once over the status, unless the pet is busy being carried.
    func react(_ move: PetMove) {
        guard walk == nil else { return }
        reaction = (move, .now)
    }

    /// A wave when you point at the pet, but only when it has nothing else to show.
    func greet() {
        guard status == .idle else { return }
        if let reaction, Date.now < reaction.since + 2 { return }
        react(.wave)
    }

    /// The pet walks the way it's being carried. Direction changes need a few points of
    /// movement, so a wobbly hand doesn't make it flip back and forth.
    func carry(pointerX: CGFloat) {
        guard let last = lastPointerX else {
            lastPointerX = pointerX
            return
        }
        let dx = pointerX - last
        guard abs(dx) >= 3 else { return }
        lastPointerX = pointerX
        let move: PetMove = dx > 0 ? .walkRight : .walkLeft
        if walk?.move != move { walk = (move, .now) }
    }

    func setDown() {
        walk = nil
        lastPointerX = nil
    }

    /// Yes or no on an action. A job's approval goes through this session too: bud finds the job.
    @discardableResult
    func decide(_ id: String, approved: Bool, after delay: Duration? = nil) -> Bool {
        guard !approved || approvals.first(where: { $0.id == id })?.hasFullPreview != false else { return false }
        return respond(to: id, path: nil, body: ApprovalDecision(approved: approved).body, after: delay)
    }

    /// Yes now, and yes to this tool from now on: bud records the standing grant, then applies.
    func alwaysAllow(_ approval: Approval) {
        respond(to: approval.id, path: nil, body: ApprovalDecision.always.body)
    }

    func failedApprovals(for approval: Approval) -> [Approval] {
        approval.retryBatch(in: approvals, failures: approvalFailures)
    }

    func retryFailed(for approval: Approval) {
        approveBatch(failedApprovals(for: approval))
    }

    func selectPreviousApproval() {
        approvalDeck.selectPrevious()
    }

    func selectNextApproval() {
        approvalDeck.selectNext()
    }

    func setApprovalAnimating(_ animating: Bool) {
        approvalDeck.setAnimating(animating)
    }

    func approveBatch(_ reviewed: [Approval]) {
        let ids = ApprovalBatch.reviewedIDs(reviewed, pending: approvals)
        guard let connection, let attempt = approvalDeck.beginBatch(ids: ids) else { return }
        let route = "sessions/\(session)/approvals/"
        let mine = generation
        batchTask = Task {
            let result = await ApprovalBatch.approve(ids) { id in
                try Task.checkCancellation()
                guard mine == generation else { throw CancellationError() }
                return try await connection.send("POST", route + id, json: ["approved": true])
            }
            guard mine == generation else { return }
            completeBatch(result, ids: ids, attempt: attempt)
        }
    }

    func completeBatch(_ result: ApprovalBatch.Result, ids: [String], attempt: Int? = nil) {
        guard approvalDeck.completeBatch(
            attempt: attempt, ids: ids, approved: result.approved, failures: result.failures
        ) else { return }
        approvals.removeAll { result.approved.contains($0.id) }
        openApprovals.subtract(result.approved)
        showReceipt(text: "Approved \(result.approved.count) of \(ids.count) actions")
        refreshApprovals()
    }

    /// Opens the composer to say what should change before Bud tries an action again.
    func write(_ purpose: InputPurpose) {
        savedDrafts[inputPurpose] = draft
        inputPurpose = purpose
        draft = savedDrafts.removeValue(forKey: purpose) ?? ""
        inputOpen = true
    }

    @ObservationIgnored private var questionFlows: [String: QuestionFlow] = [:]

    func questionFlow(for approval: Approval) -> QuestionFlow {
        if let flow = questionFlows[approval.id] { return flow }
        let id = approval.id
        let flow = QuestionFlow(questions: approval.questions) { [weak self] answers in
            self?.answerQuestions(id, answers)
        }
        questionFlows[id] = flow
        return flow
    }

    private func answerQuestions(_ id: String, _ answers: [QuestionAnswer]) {
        respond(to: id, path: "answer", body: ["answers": answers])
    }

    /// A field opened to revise something that's since been settled (in another
    /// interface, say) has nothing left to reply to.
    private func closeStaleInput() {
        let target: String? = switch inputPurpose {
        case .revise(let id): id
        case .ask: nil
        }
        guard let target, !approvals.contains(where: { $0.id == target }) else { return }
        let unfinished = draft
        inputPurpose = .ask
        let previous = savedDrafts.removeValue(forKey: .ask) ?? ""
        draft = [previous, unfinished].filter { !$0.isEmpty }.joined(separator: "\n\n")
        inputOpen = !draft.isEmpty
    }

    private func showDecisionReceipt(path: String?, approved: Bool?, answer: String) {
        let receipt: Receipt
        switch (path, approved) {
        case ("answer", _):
            receipt = Receipt(text: "Answered “\(answer.prefix(60))”", symbol: "checkmark")
        case ("revise", _):
            receipt = Receipt(text: "Sent back with your changes", symbol: "arrow.uturn.backward")
        case (_, true):
            receipt = Receipt(text: "Approved", symbol: "checkmark")
        default:
            receipt = Receipt(text: "Denied. Nothing was done", symbol: "xmark")
        }
        displayReceipt(receipt)
    }

    private func showReceipt(text: String) {
        displayReceipt(Receipt(text: text, symbol: "checkmark"))
    }

    private func displayReceipt(_ receipt: Receipt) {
        self.receipt = receipt
        if receipt.symbol == "checkmark" { react(.hop) }
        Task {
            try? await Task.sleep(for: .seconds(1.8))
            if self.receipt == receipt { self.receipt = nil }
        }
    }

    @discardableResult
    private func respond(
        to id: String, path: String?, body: [String: any Sendable], after delay: Duration? = nil
    ) -> Bool {
        guard let connection, let decisionAttempt = approvalDeck.beginDecision(id: id) else { return false }
        let route = "sessions/\(session)/approvals/\(id)" + (path.map { "/\($0)" } ?? "")
        let targetsThis = inputPurpose == .revise(id)
        let typed = targetsThis ? draft : ""
        if targetsThis {
            draft = savedDrafts.removeValue(forKey: .ask) ?? ""
            inputOpen = !draft.isEmpty
            inputPurpose = .ask
        }
        let hasApproval = approvals.contains { $0.id == id }
        let answer = (body["text"] as? String)
            ?? (body["answers"] as? [QuestionAnswer]).map(QuestionAnswer.summary)
            ?? typed
        let mine = generation
        Task {
            if let delay { try? await Task.sleep(for: delay) }
            guard mine == generation else { return }
            do {
                let response = try await connection.send("POST", route, json: Self.payload(body))
                guard mine == generation else { return }
                // Answers report `answered`; approvals and revisions report `applied`.
                try ApprovalBatch.requireApplied(
                    response, key: path == "answer" ? "answered" : "applied")
                guard approvalDeck.completeDecision(
                    id: id, attempt: decisionAttempt, succeeded: true
                ) else { return }
                if hasApproval, !resolvedApprovalReceipts.contains(id) {
                    showDecisionReceipt(path: path, approved: body["approved"] as? Bool, answer: answer)
                }
                // Gone from the card at once; the snapshot confirms and brings the next one.
                approvals.removeAll { $0.id == id }
                openApprovals.remove(id)
            } catch {
                guard mine == generation else { return }
                guard approvalDeck.completeDecision(
                    id: id, attempt: decisionAttempt, succeeded: false, errorMessage: "\(error)"
                ) else { return }
                if !typed.isEmpty {
                    // Keep what was typed, so trying again is one Return.
                    savedDrafts[inputPurpose] = draft
                    inputPurpose = .revise(id)
                    draft = typed
                    inputOpen = true
                }
            }
            refreshApprovals()
        }
        return true
    }

    // MARK: Diagnostics

    func diagnosticsSnapshot(
        settings: BudSettings = BudSettings.load(),
        voice: Voice = .shared,
        bundle: Bundle = .main,
        processInfo: ProcessInfo = .processInfo
    ) -> DiagnosticsSnapshot {
        let info = bundle.infoDictionary
        let version = info?["CFBundleShortVersionString"] as? String ?? "0.1.0"
        let build = info?["CFBundleVersion"] as? String ?? "1"
        let voiceStateText: String
        var voiceError: String?
        switch voice.state {
        case .off:
            voiceStateText = "off"
        case .preparing(let fraction):
            voiceStateText = "preparing (\(Int((fraction * 100).rounded()))%)"
        case .ready:
            voiceStateText = "ready"
        case .listening:
            voiceStateText = "listening"
        case .transcribing:
            voiceStateText = "transcribing"
        case .failed(let message):
            voiceStateText = "failed"
            voiceError = "voice: \(message)"
        }

        var errors: [String] = []
        if case .problem(let detail) = link {
            errors.append("link: \(detail)")
        }
        if let decisionProblem {
            errors.append("decision: \(decisionProblem)")
        }
        for key in approvalFailures.keys.sorted() {
            if let value = approvalFailures[key] {
                errors.append("approval[\(key)]: \(value)")
            }
        }
        for key in setupProblems.keys.sorted() {
            if let value = setupProblems[key] {
                errors.append("setup[\(key)]: \(value)")
            }
        }
        if let voiceError {
            errors.append(voiceError)
        }

        return DiagnosticsSnapshot(
            appVersion: version,
            appBuild: build,
            macOSVersion: processInfo.operatingSystemVersionString,
            connectionPhase: connectionMachine.phase.label,
            connectionAttempt: connectionMachine.attempt,
            backoffAttempt: connectionMachine.backoffAttempt,
            sessionID: session,
            serverURL: connection?.base.absoluteString ?? settings.url,
            petStatus: status.rawValue,
            running: running,
            pendingApprovalsCount: approvals.count,
            pendingSetupsCount: setups.count,
            activeTasksCount: activeTasks.count,
            stalledTasksCount: stalledCount,
            decidingCount: deciding.count,
            approvingBatch: approvingBatch,
            voiceState: voiceStateText,
            voiceKey: voice.keyName,
            needsAccessibility: voice.needsAccessibility,
            recentNotices: notices.map(\.text),
            recentErrors: errors,
            serverVersion: serverVersion
        )
    }

    func formattedDiagnostics(
        settings: BudSettings = BudSettings.load(),
        voice: Voice = .shared,
        bundle: Bundle = .main,
        processInfo: ProcessInfo = .processInfo
    ) -> String {
        var secrets: [String] = []
        if let token = connection?.token { secrets.append(token) }
        if let envToken = processInfo.environment["OWNER_TOKEN"] { secrets.append(envToken) }
        return DiagnosticsFormatter.format(
            diagnosticsSnapshot(
                settings: settings, voice: voice, bundle: bundle, processInfo: processInfo),
            knownSecrets: secrets
        )
    }

    func copyDiagnostics() {
        let report = formattedDiagnostics()
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(report, forType: .string)

        diagnosticsClearTask?.cancel()
        diagnosticsCopied = true
        let notice = Notice(text: "Diagnostics copied")
        let openedBubbleHere = !windowOpen && !bubbleOpen
        if !notices.contains(where: { $0.text == notice.text }) {
            notices = Array((notices + [notice]).suffix(3))
        }
        if !windowOpen { bubbleOpen = true }
        diagnosticsClearTask = Task {
            try? await Task.sleep(for: .seconds(2.5))
            guard !Task.isCancelled else { return }
            diagnosticsCopied = false
            notices.removeAll { $0.id == notice.id }
            if openedBubbleHere, !needsAttention, shown.isEmpty, runFailure == nil, notices.isEmpty, receipt == nil {
                bubbleOpen = false
            }
        }
    }

    // MARK: Events

    private func receive(_ signal: StreamSignal, generation from: Int) {
        guard from == generation else { return }
        switch signal {
        case .connected:
            connectionMachine.reduce(.streamConnected(attempt: from))
            link = connectionMachine.link
            monitorChrome()
            refreshApprovals()
        case .lost:
            connectionMachine.reduce(
                .streamLost(
                    attempt: from,
                    reason: "Lost bud. Reconnecting…",
                    jitterUnit: Double.random(in: 0...1)
                ))
            link = connectionMachine.link
        case .fatal(401):
            chromeMonitor?.cancel()
            connectionMachine.reduce(
                .streamFatal(attempt: from, reason: "bud rejected the owner token."))
            link = connectionMachine.link
        case .fatal(409):
            chromeMonitor?.cancel()
            connectionMachine.reduce(
                .streamFatal(
                    attempt: from, reason: "bud switched accounts. Reconnect from the menu."))
            link = connectionMachine.link
        case .fatal(let code):
            chromeMonitor?.cancel()
            connectionMachine.reduce(
                .streamFatal(attempt: from, reason: "bud closed the stream (\(code))."))
            link = connectionMachine.link
        case .event(let event):
            connectionMachine.reduce(.streamEventReceived(attempt: from))
            if link != connectionMachine.link { link = connectionMachine.link }
            handle(event)
        }
    }

    func handle(_ event: BudEvent) {
        if !event.live { seenSeq = max(seenSeq, event.seq) }
        switch event.type {
        case "message.queued":
            let id = event.string("message_id")
            let text = event.string("text")
            if !id.isEmpty, !text.isEmpty {
                if let index = pendingMessages.firstIndex(where: { $0.id == id }) {
                    pendingMessages[index].text = text
                } else {
                    pendingMessages.append(PendingMessage(id: id, text: text))
                }
            }
        case "message.edited":
            let id = event.string("message_id")
            let text = event.string("text")
            if let index = pendingMessages.firstIndex(where: { $0.id == id }) {
                pendingMessages[index].text = text
            }
        case "message.cancelled", "message.dispatched":
            let id = event.string("message_id")
            pendingMessages.removeAll { $0.id == id }
            if event.type == "message.cancelled" { sentAttachments.removeValue(forKey: id) }
        case "user.message":
            // A new turn, from this app or any other interface: the old reply no longer applies.
            let messageID = event.string("message_id")
            if !messageID.isEmpty { pendingMessages.removeAll { $0.id == messageID } }
            if runFailure != nil, let failed = turnDraft,
               let replaced = event.data["supersedes_message_id"] as? String, replaced == failed.messageID {
                replaceSupersededTurn(id: replaced, fallbackSeq: failed.seq)
            }
            sendScrollRevision += 1
            followUpRunID = nil
            // The previous reply joins the conversation, and the new message follows it.
            archiveReply()
            let said = event.string("text")
            let prompt = Self.unquoted(said)
            question = prompt.text
            let files = ChatAttachment.decode(event.data["attachments"])
            let sent = sentAttachments.removeValue(forKey: messageID)
                ?? heldMessages.first(where: { $0.id == messageID })?.attachments
                ?? (unsent?.id == messageID ? unsent?.attachments : nil)
                ?? []
            let attachments = sent.filter { files.contains($0.reference) }
            if event.data["steered"] as? Bool != true { clearTurnDraft() }
            if !said.isEmpty || !files.isEmpty {
                turns.append(Turn(
                    fromOwner: true, text: said, seq: event.seq, attachments: files,
                    messageID: messageID.isEmpty ? nil : messageID))
            }
            if !prompt.text.isEmpty || !attachments.isEmpty {
                turnDraft = TurnDraft(
                    text: prompt.text, quote: prompt.quote, attachments: attachments,
                    seq: event.seq, messageID: messageID.isEmpty ? nil : messageID)
            }
            runStart = .now
            blocks = []
            seenRequests = []
            reply = ""
            runFailure = nil
            // Job milestones belong to the turn they happened in.
            notices = []
            steps = []
            lastSteps = []
            stepsExpanded = false
            activity = .working
            bubbleOpen = true
        case "run.queued":
            runID = event.data["run_id"] as? String
            let trigger = event.string("trigger")
            if trigger == "follow_up" { followUpRunID = runID }
            if ["job", "setup"].contains(trigger) { clearTurnDraft() }
        case "run.started", "run.recovered":
            runID = event.data["run_id"] as? String
            runFailure = nil
            let trigger = event.string("trigger")
            if trigger == "follow_up" {
                followUpRunID = runID
                steps = []
            } else if ["job", "setup"].contains(trigger) {
                clearTurnDraft()
                archiveReply()
                reply = ""
                showWhole()
                question = ""
                blocks = []
                seenRequests = []
                steps = []
                lastSteps = []
                stepsExpanded = false
            } else if trigger == "approval", replySeq != nil, followUpRunID == nil {
                archiveReply()
                reply = ""
                showWhole()
                lastSteps = []
                stepsExpanded = false
            }
            if runStart == nil { runStart = .now }
            activity = .working
        case "run.stop_requested":
            runID = event.data["run_id"] as? String
            activity = .working
        case "text.reset":
            let request = event.string("request")
            if !seenRequests.insert(request).inserted {
                blocks.removeAll { $0.id.hasPrefix(request + ":") }
                reply = blocks.map(\.text).joined(separator: "\n\n")
            }
        case "tool.call":
            let call = event.string("call_id")
            let tool = event.string("tool")
            let args = event.data["args"] as? [String: Any] ?? [:]
            addSteps(call: call, tool: tool, args: args)
            if let labels = Self.externalStepLabels(tool: tool, args: args) {
                externalToolCalls[call] = labels
            }
        case "action.decided":
            let call = event.string("call_id")
            switch event.string("outcome") {
            case "allowed", "auto-allow", "approved":
                // Nested Code Mode tools can have a decision without a separate tool.call event.
                if externalToolCalls[call] == nil, let labels = Self.externalStepLabels(tool: event.string("tool")) {
                    recordExternalSteps(labels)
                }
            case "denied", "asked":
                externalToolCalls.removeValue(forKey: call)
            default:
                break
            }
        case "tool.result":
            let call = event.string("call_id")
            for index in steps.indices where steps[index].id.hasPrefix(call + ":") { steps[index].done = true }
            if let labels = externalToolCalls.removeValue(forKey: call), event.string("outcome") != "retried" {
                recordExternalSteps(labels)
            }
        case "text.delta":
            appendDelta(block: event.string("block"), text: event.string("text"))
        case "capability.setup", "capability.status":
            receiveSetup(event.data, replacing: event.type == "capability.setup")
        case "run.completed":
            confirmRunFinished(id: event.data["run_id"] as? String)
            runID = nil
            runFailure = nil
            clearTurnDraft()
            if event.data["silent_completion"] as? Bool == true {
                steps = []
                runStart = nil
                if activity == .working { activity = .idle }
            } else {
                closeSteps(provenance: finish(event))
                playFinishGesture()
            }
            followUpRunID = nil
            refreshApprovals()
        case "run.waiting":
            // The run is parked on the owner; the open approvals make the pet say so.
            runFailure = nil
            closeSteps(provenance: finish(event))
            activity = .idle
            bubbleOpen = true
        case "approval.requested", "task.approval":
            // Onto the card at once, from the event itself; the snapshot then confirms it. A
            // job's approval goes on the card too, but never touches the main chat's reply.
            let jobs = (event.data["task_id"] as? Int).map { [$0: event.string("title")] } ?? [:]
            if let approval = Approval(event.data, jobs: jobs),
               !approvals.contains(where: { $0.id == approval.id })
            {
                approvals.append(approval)
                approvalDeck.append(id: approval.id)
                openApprovals.insert(approval.id)
                arrivals += 1
            }
            bubbleOpen = true
            refreshApprovals()
        case "approval.granted", "approval.denied", "approval.expired", "approval.parked", "question.answered":
            // Decided somewhere else (the terminal, another device): the card still closes
            // with a receipt. A decision made here is in `deciding`, and `respond` shows it.
            let id = event.string("approval_id")
            let expired = event.type == "approval.expired" || event.data["expired"] as? Bool == true
            if expired, resolvedApprovalReceipts.insert(id).inserted {
                displayReceipt(Receipt(text: "Expired", symbol: "clock"))
            }
            if event.type != "approval.parked", expired || !deciding.contains(id),
               approvals.contains(where: { $0.id == id }) {
                if !expired {
                    showDecisionReceipt(
                        path: event.type == "question.answered" ? "answer" : nil,
                        approved: event.type == "approval.granted", answer: event.string("text"))
                }
                approvals.removeAll { $0.id == id }
                approvalDeck.remove(id: id)
                openApprovals.remove(id)
                closeStaleInput()
            }
            refreshApprovals()
        case "run.failed":
            confirmRunFinished(id: event.data["run_id"] as? String)
            runID = nil
            followUpRunID = nil
            if replySeq != nil { archiveReply() }
            blocks = []
            seenRequests = []
            closeSteps()
            replySources = [:]
            replySeq = nil
            reply = ""
            showWhole()
            runFailure = RunFailure(event.data)
            activity = .failed
            bubbleOpen = true
            refreshApprovals()
        case "run.cancelled":
            confirmRunFinished(id: event.data["run_id"] as? String)
            runID = nil
            followUpRunID = nil
            runFailure = nil
            clearTurnDraft()
            closeSteps()
            activity = .idle
            refreshApprovals()
        case "task.created":
            if let id = event.data["task_id"] as? Int {
                let title = event.string("title")
                if !activeTasks.contains(where: { $0.id == id }) {
                    activeTasks.append(RunningTask(id: id, title: title.isEmpty ? "Task \(id)" : title, status: "running"))
                }
            }
            notice(event)
        case "task.completed":
            if let id = event.data["task_id"] as? Int,
               let index = activeTasks.firstIndex(where: { $0.id == id }) {
                activeTasks[index].status = "completed"
                activeTasks[index].finishedAt = .now
                scheduleTaskRemoval(id: id, delay: 3.5)
            }
            notice(event)
            refreshApprovals()
        case "task.failed", "task.cancelled":
            if let id = event.data["task_id"] as? Int,
               let index = activeTasks.firstIndex(where: { $0.id == id }) {
                activeTasks[index].status = event.type == "task.failed" ? "failed" : "cancelled"
                activeTasks[index].finishedAt = .now
                scheduleTaskRemoval(id: id, delay: 2.5)
            } else if let id = event.data["task_id"] as? Int {
                activeTasks.removeAll { $0.id == id }
            }
            notice(event)
            refreshApprovals()
        case "task.stalled":
            if let id = event.data["task_id"] as? Int,
               let index = activeTasks.firstIndex(where: { $0.id == id }) {
                activeTasks[index].status = "stalled"
            }
            arrivals += 1  // a stalled job needs you, like a new decision
            notice(event)
            refreshApprovals()
        case "task.paused":
            if let id = event.data["task_id"] as? Int,
               let index = activeTasks.firstIndex(where: { $0.id == id }) {
                activeTasks[index].status = "paused"
            }
            notice(event)
            refreshApprovals()
        case "routine.created", "routine.completed", "routine.failed", "routine.cancelled",
             "routine.needs_review":
            routineRevision += 1
            var data = event.data
            data["kind"] = String(event.type.dropFirst("routine.".count))
            let card = RoutineCard(data)
            let text = event.string("text")
            if card != nil || !text.isEmpty {
                if !running {
                    archiveReply()
                    reply = ""
                    showWhole()
                }
                turns.append(Turn(
                    fromOwner: false, text: text, work: Work.recorded(event.data), seq: event.seq,
                    sources: Citations.turnSources(event.data), routine: card))
            }
        case "routine.updated", "routine.paused", "routine.resumed", "routine.triggered",
             "routine.delivery_confirmed":
            routineRevision += 1
        case "background.changed":
            refreshApprovals()
        case "background.finished":
            refreshApprovals()
            let text = event.string("text")
            guard !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty,
                  event.data["silent_completion"] as? Bool != true else { break }
            let jobID = event.data["desktop_job_id"] as? String
            if running || jobID != nil {
                if !running {
                    archiveReply()
                    reply = ""
                    showWhole()
                }
                turns.append(Turn(
                    fromOwner: false, text: text, work: Work.recorded(event.data), seq: event.seq,
                    sources: Citations.turnSources(event.data), desktopJobID: jobID))
            } else {
                archiveReply()
                replySeq = event.seq
                replySources = Citations.turnSources(event.data)
                lastWork = Work.recorded(event.data)
                reply = text
                showWhole()
            }
            collectReport(event)
            bubbleOpen = true
            react(.hop)
        default:
            break
        }
    }

    private static func externalStepLabels(tool: String, args: [String: Any] = [:]) -> [String]? {
        let name = tool.lowercased()
        let external = (tool != name && tool == tool.uppercased() && tool.contains("_"))
            || ["email", "thread", "draft", "event", "calendar", "contact", "todo"].contains { name.contains($0) }
            || ["browser_", "music_", "notes_", "reminders_"].contains { name.hasPrefix($0) }
            || ["open_app", "open_in_app", "open_chrome", "mark_read",
                "add_task", "list_tasks", "complete_task"].contains(name)
        guard external else { return nil }
        let labels = Activity.steps(tool: tool, args: args)
        return labels.isEmpty ? [tool.replacingOccurrences(of: "_", with: " ").capitalized] : labels
    }

    private func recordExternalSteps(_ labels: [String]) {
        for label in labels where !turnExternalSteps.contains(label) {
            turnExternalSteps.append(label)
        }
    }

    /// A tool call's steps join the list. A step that repeats the one before (bud reading a
    /// second email) doesn't add a row: the line already says it, and the run's end ticks it.
    private func addSteps(call: String, tool: String, args: [String: Any]) {
        for (index, text) in Activity.steps(tool: tool, args: args).enumerated() {
            if steps.last?.text == text { continue }
            steps.append(Step(id: "\(call):\(index)", text: text))
        }
    }

    /// The run is over: its steps all count as done, and they move to the summary.
    private func closeSteps(provenance: TurnProvenance? = nil) {
        lastSteps = steps.map { Step(id: $0.id, text: $0.text, done: true) }
        steps = []
        if provenance != nil || replySeq == nil {
            let seconds = runStart.map { Int(Date.now.timeIntervalSince($0).rounded()) }
            let details = provenance ?? TurnProvenance()
            lastWork = seconds != nil || !lastSteps.isEmpty || !details.isEmpty
                ? Work(steps: lastSteps, seconds: seconds, provenance: details) : nil
        }
        runStart = nil
    }

    private func replaceSupersededTurn(id: String?, fallbackSeq: Int? = nil) {
        guard id != nil || fallbackSeq != nil else { return }
        turns.removeAll { turn in
            turn.fromOwner && (id.map { $0 == turn.messageID } == true
                || fallbackSeq.map { $0 == turn.seq } == true)
        }
    }

    /// The finished reply joins the conversation, carrying the work that produced it.
    private func archiveReply() {
        if !reply.isEmpty || lastWork?.provenance.isEmpty == false {
            turns.append(
                Turn(fromOwner: false, text: reply, work: lastWork, seq: replySeq, sources: replySources))
        }
        lastWork = nil
        replySources = [:]
        replySeq = nil
    }

    /// Quoted text as markdown, cut to a few hundred characters: enough to point at.
    static func quote(_ text: String) -> String {
        let cut = text.count > 400 ? String(text.prefix(400)) + "…" : text
        return cut.split(separator: "\n", omittingEmptySubsequences: false).map { "> " + $0 }.joined(separator: "\n")
    }

    /// A message split into the quote it opens with, if any, and your own words.
    static func unquoted(_ text: String) -> (quote: String?, text: String) {
        let lines = text.split(separator: "\n", omittingEmptySubsequences: false)
        let quoted = lines.prefix { $0.hasPrefix(">") }
        guard !quoted.isEmpty else { return (nil, text) }
        let quote = quoted.map { $0.dropFirst().drop { $0 == " " } }.joined(separator: "\n")
        let rest = lines.dropFirst(quoted.count).joined(separator: "\n")
        return (quote, rest.trimmingCharacters(in: .whitespacesAndNewlines))
    }

    private func appendDelta(block: String, text: String) {
        if let start = sentAt {
            lastFirstText = .now - start
            log.info("first text after \(String(describing: self.lastFirstText!), privacy: .public)")
            sentAt = nil
        }
        if let index = blocks.firstIndex(where: { $0.id == block }) {
            blocks[index].text += text
        } else {
            blocks.append((block, text))
        }
        reply = blocks.map(\.text).joined(separator: "\n\n")
        bubbleOpen = true
    }

    /// The stored run end is the authority: it replaces whatever was streamed.
    private func finish(_ event: BudEvent) -> TurnProvenance? {
        blocks = []
        seenRequests = []
        guard event.data["silent_completion"] as? Bool != true else { return nil }
        let provenance = TurnProvenance(event.data)
        let confirmed = provenance.approvalReceipts.filter { $0.status == .confirmed && $0.decision == "approved" }
        if !Set(confirmed.map(\.id)).isSubset(of: resolvedApprovalReceipts) {
            resolvedApprovalReceipts.formUnion(confirmed.map(\.id))
            showReceipt(text: "Confirmed")
        }
        let full = Self.replyText(event.data)
        guard !full.isEmpty else { return provenance.isEmpty ? nil : provenance }
        let earlierReply = replySeq.map { $0 != event.seq } ?? false
        if earlierReply || followUpRunID != nil || event.string("trigger") == "follow_up"
            || event.data["follow_up_id"] != nil {
            if !reply.isEmpty || lastWork != nil { archiveReply() }
            bubbleOpen = true
        }
        replySeq = event.seq
        replySources = Citations.turnSources(event.data)
        reply = full
        return provenance
    }

    private func notice(_ event: BudEvent) {
        // A job's own words when it sent some; otherwise what happened to it, by name.
        var text = event.string("text")
        let title = event.string("title")
        if text.isEmpty, !title.isEmpty {
            let happened = switch event.type {
            case "task.created": "Started"
            case "task.completed": "Finished"
            case "task.failed": "Couldn't finish"
            case "task.cancelled": "Stopped"
            case "task.paused": "Paused"
            default: "Job"
            }
            text = "\(happened) “\(title)”"
        }
        if event.type == "task.stalled", !title.isEmpty {
            text = "“\(title)” looks stuck. \(text)"
        }
        guard !text.isEmpty else { return }
        let report = collectReport(event)
        notices.append(Notice(text: String(text.prefix(160)), report: report))
        notices = Array(notices.suffix(3))
        bubbleOpen = true
    }

    private func reportTarget(_ reported: String, absolutePath: String = "") -> URL? {
        if reported.hasPrefix("/") {
            let absolute = URL(filePath: reported)
            guard ["reports", "background"].contains(absolute.deletingLastPathComponent().lastPathComponent)
            else { return nil }
            return reportTarget(absolute.pathComponents.suffix(2).joined(separator: "/"), absolutePath: reported)
        }
        guard let target = WorkspacePath.url(for: reported) else { return nil }
        if let path = WorkspacePath.fromLink(target), absolutePath.hasPrefix("/") {
            let absolute = URL(filePath: absolutePath)
            let parts = path.split(separator: "/").map(String.init)
            if Array(absolute.pathComponents.suffix(parts.count)) == parts {
                reportWorkspaceRoot = parts.reduce(absolute) { url, _ in url.deletingLastPathComponent() }
            }
        }
        return target
    }

    @discardableResult
    private func collectReport(_ event: BudEvent) -> URL? {
        let absolute = event.string("report_path")
        let relative = event.string("report")
        guard ["task.completed", "background.finished"].contains(event.type),
              let file = reportTarget(relative.isEmpty ? absolute : relative, absolutePath: absolute)
        else { return nil }
        let title = event.string("title")
        recordReport(file, title: title.isEmpty ? file.lastPathComponent : title)
        return file
    }

    private func playFinishGesture() {
        reaction = nil
        activity = .done
        guard status == .done else { return }
        finishGesture?.cancel()
        let reduceMotion = NSWorkspace.shared.accessibilityDisplayShouldReduceMotion
        let duration = PetSprite.named(petID)?.finishDuration(reduceMotion: reduceMotion)
            ?? .milliseconds(PetSprite.finishHoldMs)
        statusSince = .now
        let deadline = ContinuousClock.now + duration
        finishGesture = Task { [weak self] in
            try? await Task.sleep(until: deadline, clock: .continuous)
            guard !Task.isCancelled else { return }
            self?.activity = .idle
        }
    }

    private func scheduleTaskRemoval(id: Int, delay: Double) {
        guard let finishedAt = activeTasks.first(where: { $0.id == id })?.finishedAt else { return }
        Task { [weak self] in
            try? await Task.sleep(for: .milliseconds(Int(delay * 1000)))
            await MainActor.run {
                self?.activeTasks.removeAll {
                    $0.id == id && $0.finishedAt == finishedAt
                        && ["completed", "failed", "cancelled"].contains($0.status)
                }
            }
        }
    }

    /// A decision's body, with the origin bud records for it. Built outside the main actor, so
    /// the dictionary is free to hand to the connection under Swift 6 checking.
    nonisolated private static func payload(_ body: [String: any Sendable]) -> [String: Any] {
        var json: [String: Any] = body.mapValues { $0 as Any }
        if let answers = body["answers"] as? [QuestionAnswer] {
            json["answers"] = answers.map(\.json)
        }
        json["origin"] = BudConnection.origin
        return json
    }

    /// Matches projection.reply_text for the trailing segment after any mid-run steer.
    static func replyText(_ data: [String: Any]) -> String {
        let messages = data["messages"] as? [[String: Any]] ?? []
        let start = messages.lastIndex { message in
            message["kind"] as? String == "request"
                && ((message["metadata"] as? [String: Any])?["bud_steer"] as? Bool == true)
        }.map { $0 + 1 } ?? 0
        return messages[start...]
            .filter { $0["kind"] as? String == "response" }
            .flatMap { message -> [String] in
                let spiral = (message["metadata"] as? [String: Any])?["bud_spiral"] as? [String: Any]
                let notes = Set(
                    (spiral?["notes"] as? [[String: Any]] ?? []).compactMap { $0["text"] as? String })
                return (message["parts"] as? [[String: Any]] ?? [])
                    .filter { $0["part_kind"] as? String == "text" }
                    .compactMap { $0["content"] as? String }
                    .filter { !notes.contains($0) }
            }
            .joined()
    }
}
