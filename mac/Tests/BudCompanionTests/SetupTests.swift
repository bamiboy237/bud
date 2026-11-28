import AppKit
import Foundation
import Testing
@testable import BudCompanion

@MainActor
struct SetupTests {
    @Test
    func failedSetupDropsItsExpiredSignInLink() throws {
        let companion = Companion()
        companion.receiveSetup([
            "capability": "github", "label": "GitHub", "kind": "url",
            "status": "waiting", "url": "https://example.test/expired",
        ], replacing: true)
        #expect(companion.setups.first?.url != nil)
        companion.receiveSetup([
            "capability": "github", "status": "failed", "reason": "Expired",
        ])
        #expect(companion.setups.first?.url == nil)
        companion.apply(snapshot: [
            "last_seq": 2,
            "pending_setup": [[
                "capability": "github", "label": "GitHub", "kind": "url",
                "status": "failed", "url": "https://example.test/expired",
            ]],
        ])
        #expect(companion.setups.first?.url == nil)
    }

    @Test
    func automaticJobReportPreservesThePreviousAssistantTurn() throws {
        let companion = Companion()
        companion.apply(snapshot: [
            "last_seq": 1,
            "transcript": [["role": "assistant", "text": "Previous answer"]],
        ])
        let start = try #require(BudEvent(json:
            #"{"seq":2,"type":"run.started","data":{"trigger":"job","run_id":"report"}}"#))
        companion.handle(start)
        #expect(companion.turns.map(\.text) == ["Previous answer"])
        #expect(companion.reply.isEmpty)
        let finish = try #require(BudEvent(json:
            #"{"seq":3,"type":"run.completed","data":{"messages":[{"kind":"response","parts":[{"part_kind":"text","content":"Job finished"}]}]}}"#))
        companion.handle(finish)
        #expect(companion.turns.map(\.text) == ["Previous answer"])
        #expect(companion.reply == "Job finished")
    }

    @Test
    func automaticSetupWakeupPreservesThePreviousAssistantTurn() throws {
        let companion = Companion()
        companion.apply(snapshot: [
            "last_seq": 1,
            "transcript": [
                ["role": "user", "text": "Check my email"],
                ["role": "assistant", "text": "Connect Gmail to continue."],
            ],
        ])
        let start = try #require(BudEvent(json:
            #"{"seq":2,"type":"run.started","data":{"trigger":"setup","run_id":"wakeup"}}"#))
        companion.handle(start)
        #expect(companion.turns.map(\.text) == ["Check my email", "Connect Gmail to continue."])
        #expect(companion.reply.isEmpty)
        let finish = try #require(BudEvent(json:
            #"{"seq":3,"type":"run.completed","data":{"messages":[{"kind":"response","parts":[{"part_kind":"text","content":"You have two new emails."}]}]}}"#))
        companion.handle(finish)
        #expect(companion.turns.map(\.text) == ["Check my email", "Connect Gmail to continue."])
        #expect(companion.reply == "You have two new emails.")
    }

    @Test
    func aReminderJoinsTheLiveTranscriptWithoutARun() throws {
        let companion = Companion()
        companion.apply(snapshot: ["last_seq": 1])
        let reminder = try #require(BudEvent(json:
            #"{"seq":2,"type":"background.finished","data":{"id":1,"kind":"reminder","title":"stretch","status":"done","text":"Reminder: stretch"}}"#))
        companion.handle(reminder)
        #expect(companion.shown == "Reminder: stretch")
        #expect(companion.finishedReports.isEmpty)
        #expect(!companion.running)
        #expect(companion.bubbleOpen)

        let command = try #require(BudEvent(json:
            #"{"seq":3,"type":"background.finished","data":{"id":2,"kind":"command","title":"Build","status":"done","text":"Finished “Build”.","report_path":"/tmp/background/2.log"}}"#))
        companion.handle(command)
        #expect(companion.turns.map(\.text) == ["Reminder: stretch"])
        #expect(companion.shown == "Finished “Build”.")
        let report = try #require(companion.finishedReports.first)
        #expect(WorkspacePath.fromLink(report.id) == "background/2.log")
    }

    @Test
    func silentFollowUpKeepsTheReplyAndVisibleFollowUpArchivesIt() throws {
        let companion = Companion()
        companion.apply(snapshot: [
            "transcript": [["role": "assistant", "text": "Previous answer", "seq": 1]],
        ])
        companion.bubbleOpen = false
        companion.handle(try #require(BudEvent(json:
            #"{"seq":2,"type":"run.started","data":{"trigger":"follow_up","run_id":"silent"}}"#)))
        companion.handle(try #require(BudEvent(json:
            #"{"seq":3,"type":"run.completed","data":{"run_id":"silent","silent_completion":true}}"#)))
        #expect(companion.reply == "Previous answer")
        #expect(companion.turns.isEmpty)
        #expect(companion.status == .idle)
        #expect(!companion.bubbleOpen)

        companion.handle(try #require(BudEvent(json:
            #"{"seq":4,"type":"run.started","data":{"trigger":"follow_up","run_id":"visible"}}"#)))
        companion.handle(try #require(BudEvent(json:
            #"{"seq":5,"type":"run.completed","data":{"run_id":"visible","messages":[{"kind":"response","parts":[{"part_kind":"text","content":"A new result"}]}]}}"#)))
        #expect(companion.turns.map(\.text) == ["Previous answer"])
        #expect(companion.reply == "A new result")
        #expect(companion.bubbleOpen)
    }

    @Test
    func reopenedTaskKeepsItsPupAfterTheOldCompletionDelay() async throws {
        let companion = Companion()
        companion.apply(snapshot: [
            "last_seq": 1,
            "tasks": [["task_id": 1, "title": "Check", "status": "running"]],
        ])
        let completed = try #require(BudEvent(json:
            #"{"seq":2,"type":"task.completed","data":{"task_id":1}}"#))
        companion.handle(completed)
        #expect(companion.activeTasks.first?.status == "completed")
        companion.apply(snapshot: [
            "last_seq": 3,
            "tasks": [["task_id": 1, "title": "Check", "status": "running"]],
        ])

        try await Task.sleep(for: .milliseconds(3700))
        #expect(companion.activeTasks.map(\.id) == [1])
        #expect(companion.activeTasks.first?.status == "running")
    }

    @Test
    func waitingSetupNeedsAttentionAndOpensTheBubble() {
        let companion = Companion()
        companion.apply(snapshot: [
            "last_seq": 1,
            "pending_setup": [[
                "capability": "github", "label": "GitHub", "kind": "url", "status": "waiting",
            ]],
            "transcript": [["role": "assistant", "text": "Connect GitHub to continue."]],
        ])
        #expect(companion.status == .needsYou)
        #expect(companion.bubbleOpen)
    }

    @Test
    func snapshotRefreshKeepsTheLiveLinkAndStatusKeepsTheCardDetails() {
        let companion = Companion()
        let raw: [String: Any] = [
            "capability": "github", "label": "GitHub", "kind": "url", "status": "waiting",
            "url": "https://example.test/sign-in",
        ]
        companion.receiveSetup(raw, replacing: true)
        companion.receiveSetup(raw, replacing: true)
        #expect(companion.setups.count == 1)
        companion.apply(snapshot: [
            "last_seq": 2,
            "pending_setup": [[
                "capability": "github", "label": "GitHub", "kind": "url", "status": "waiting",
            ]],
        ])
        #expect(companion.setups.first?.url?.absoluteString == "https://example.test/sign-in")
        companion.receiveSetup([
            "capability": "github", "status": "failed", "reason": "Try again.",
        ])
        #expect(companion.setups.first?.label == "GitHub")
        #expect(companion.setups.first?.reason == "Try again.")
        #expect(companion.setups.first?.url == nil)
        companion.receiveSetup(["capability": "github", "status": "connected"])
        #expect(companion.setups.isEmpty)
        #expect(companion.status == .idle)
    }

    @Test
    func signInLinksAreHTTPSOnlyAndRemovedWithTheirCard() {
        for url in ["http://example.test", "file:///etc/passwd", "javascript:alert(1)",
                    "https://user:password@example.test"] {
            #expect(CapabilitySetup.signInURL(url) == nil)
        }
        let companion = Companion()
        companion.receiveSetup([
            "capability": "github", "url": "https://example.test/first", "status": "waiting",
        ], replacing: true)
        companion.receiveSetup([
            "capability": "github", "status": "waiting",
        ], replacing: true)
        #expect(companion.setups.first?.url == nil)
        companion.apply(snapshot: ["last_seq": 1, "pending_setup": []])
        #expect(companion.setups.isEmpty)
    }

    @Test
    func cancellationHandlesEachAppIndependently() {
        let companion = Companion()
        for app in ["slack", "notion", "gmail"] {
            companion.receiveSetup([
                "capability": app, "label": app.capitalized, "status": "waiting",
            ], replacing: true)
        }
        companion.receiveSetup(["capability": "slack", "status": "cancelled"])
        #expect(companion.setups.map(\.id) == ["notion", "gmail"])
        #expect(companion.needsAttention)
    }

    @Test
    func windowWillClosePreservesBubbleWhenSetupNeedsAttention() {
        let companion = Companion.shared
        companion.apply(snapshot: [
            "last_seq": 1,
            "pending_setup": [[
                "capability": "github", "label": "GitHub", "kind": "url", "status": "waiting",
            ]],
            "transcript": [],
        ])
        #expect(companion.needsAttention)
        companion.windowOpen = true
        companion.bubbleOpen = false
        ConversationWindow.shared.windowWillClose(Notification(name: NSWindow.willCloseNotification))
        #expect(!companion.windowOpen)
        #expect(companion.bubbleOpen)
        companion.receiveSetup(["capability": "github", "status": "connected"])
    }

    @Test
    func inlineErrorsClearOnRetryAndRemovedOnCompletion() {
        let companion = Companion()
        companion.receiveSetup([
            "capability": "github", "label": "GitHub", "kind": "url", "status": "waiting",
        ], replacing: true)
        companion.receiveSetup([
            "capability": "github", "status": "failed", "reason": "Sign-in expired.",
        ])
        #expect(companion.setups.first?.reason == "Sign-in expired.")
        companion.connectSetup(companion.setups[0])
        #expect(companion.setupProblems["github"] == nil)

        companion.receiveSetup(["capability": "github", "status": "connected"])
        #expect(companion.setups.isEmpty)
        #expect(companion.setupProblems["github"] == nil)
    }

    @Test
    func activationNotificationTriggersImmediateSetupRefresh() {
        let companion = Companion()
        companion.receiveSetup([
            "capability": "github", "label": "GitHub", "kind": "url", "status": "waiting",
        ], replacing: true)
        #expect(companion.needsAttention)
        NotificationCenter.default.post(name: NSApplication.didBecomeActiveNotification, object: nil)
        #expect(companion.needsAttention)
    }

    @Test
    func fastPollingTriggerSetsRemainingCount() {
        let companion = Companion()
        companion.receiveSetup([
            "capability": "github", "label": "GitHub", "kind": "url", "status": "waiting",
        ], replacing: true)
        #expect(companion.fastPollRemaining == 0)
        companion.triggerFastPolling()
        #expect(companion.fastPollRemaining == 3)
    }

    @Test
    func browserHandoffStartsAfterOpeningAndClearsWithSetup() throws {
        let companion = Companion()
        companion.connectForTesting(BudConnection(base: URL(string: "https://example.test")!, token: ""))
        let raw: [String: Any] = [
            "capability": "github", "status": "waiting", "url": "https://example.test/sign-in",
        ]
        companion.receiveSetup(raw, replacing: true)
        let setup = try #require(companion.setups.first)
        let signIn = try #require(setup.url)

        companion.connectSetup(setup, openBrowser: { _ in false })
        #expect(companion.openedSetups.isEmpty)

        var opened: [URL] = []
        for _ in 0..<2 {
            companion.connectSetup(setup) { url in
                opened.append(url)
                return true
            }
            #expect(companion.openedSetups == ["github"])
        }
        #expect(opened == [signIn, signIn])

        companion.receiveSetup(["capability": "github", "status": "failed"])
        #expect(companion.openedSetups.isEmpty)

        companion.receiveSetup(raw, replacing: true)
        companion.connectSetup(setup, openBrowser: { _ in true })
        companion.apply(snapshot: ["last_seq": 1, "pending_setup": []])
        #expect(companion.openedSetups.isEmpty)
    }

    @Test
    func aStalledJobNeedsTheOwner() {
        let companion = Companion()
        companion.apply(snapshot: [
            "last_seq": 1,
            "tasks": [["task_id": 1, "title": "Index repo", "status": "running"]],
        ])
        #expect(companion.status != .needsYou)

        companion.apply(snapshot: [
            "last_seq": 2,
            "tasks": [["task_id": 1, "title": "Index repo", "status": "running", "stalled": "idle"]],
        ])
        #expect(companion.activeTasks.map(\.status) == ["stalled"])
        #expect(companion.activeTasks[0].move == .needsYou)
        #expect(companion.status == .needsYou)
        #expect(companion.requiresSnapshotRefresh)
        companion.apply(snapshot: [
            "last_seq": 3,
            "tasks": [["task_id": 1, "title": "Index repo", "status": "running"]],
        ])
        #expect(companion.status != .needsYou)
        #expect(!companion.requiresSnapshotRefresh)
    }

    @Test
    func childPupsAreCappedAtFour() {
        let companion = Companion()
        companion.apply(snapshot: [
            "last_seq": 1,
            "tasks": [
                ["task_id": 1, "title": "Index repo", "status": "running"],
                ["task_id": 2, "title": "Check CI", "status": "running"],
                ["task_id": 3, "title": "Review diff", "status": "running"],
                ["task_id": 4, "title": "Run tests", "status": "running"],
                ["task_id": 5, "title": "Extra task", "status": "running"],
            ],
        ])
        #expect(companion.activeTasks.count == 5)
        #expect(companion.visiblePups.count == 4)
        #expect(companion.visiblePups.map(\.id) == [1, 2, 3, 4])
    }
}
