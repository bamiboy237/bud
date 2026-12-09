import AppKit
import Foundation
import Testing
@testable import BudCompanion

struct ReliabilityTests {

    @Test
    func connectionMachineExponentialBackoffScheduleAndReset() {
        var machine = ConnectionMachine()
        #expect(machine.phase == .disconnected)
        #expect(machine.attempt == 0)

        let startEffects = machine.reduce(.start(resetBackoff: true))
        #expect(machine.attempt == 1)
        #expect(machine.phase == .connecting)
        #expect(startEffects == [.cancelPending, .beginHandshake(attempt: 1)])

        for (idx, seconds) in [1.0, 2.0, 4.0, 8.0, 15.0, 15.0].enumerated() {
            let expectedDelay = Duration.milliseconds(Int(seconds * 1000))
            let failEffects = machine.reduce(
                .handshakeFailed(
                    attempt: machine.attempt,
                    reason: "unreachable",
                    retryable: true,
                    jitterUnit: 0.5
                ))
            #expect(machine.backoffAttempt == idx + 1)
            #expect(machine.phase == .reconnecting(reason: "unreachable", delay: expectedDelay))
            #expect(failEffects == [.scheduleRetry(attempt: machine.attempt, delay: expectedDelay)])
            _ = machine.reduce(.retryTimerFired(attempt: machine.attempt))
        }

        _ = machine.reduce(.streamConnected(attempt: machine.attempt))
        #expect(machine.phase == .connected)
        #expect(machine.backoffAttempt == 0)
    }

    @Test
    func scrollFollowMachineThresholdsAndJumpSuppressionWindow() {
        var machine = ScrollFollowMachine()
        let t0 = Date(timeIntervalSince1970: 1_000)

        machine.reduce(
            .geometryChanged(
                .init(contentHeight: 1000, containerHeight: 500, visibleMaxY: 859),
                now: t0
            ))
        #expect(!machine.atBottom)
        #expect(machine.showsJumpButton)

        let jumpAt = t0.addingTimeInterval(1)
        let effects = machine.reduce(.jumpToBottom(now: jumpAt))
        #expect(effects == [.scrollToEnd])
        #expect(machine.atBottom)
        #expect(!machine.showsJumpButton)

        machine.reduce(
            .geometryChanged(
                .init(contentHeight: 1000, containerHeight: 500, visibleMaxY: 700),
                now: jumpAt.addingTimeInterval(0.20)
            ))
        #expect(machine.atBottom)

        machine.reduce(
            .geometryChanged(
                .init(contentHeight: 1000, containerHeight: 500, visibleMaxY: 700),
                now: jumpAt.addingTimeInterval(0.35)
            ))
        #expect(!machine.atBottom)
        #expect(machine.showsJumpButton)
    }

    @Test @MainActor
    func companionCopyDiagnosticsExcludesConversationBodiesAndTokens() {
        let companion = Companion()
        let token = "owner_token_0123456789abcdefghijklmnopqrstuvwxyzABCDEF"
        let conn = BudConnection(
            base: URL(string: "http://127.0.0.1:8420")!,
            token: token,
            scope: "scope-secret"
        )
        companion.connectForTesting(conn, session: "sess-abc")
        companion.draft = "CONFIDENTIAL_DRAFT_BODY_DO_NOT_LEAK"
        companion.apply(snapshot: [
            "last_seq": 1,
            "transcript": [
                ["role": "user", "text": "PRIVATE_USER_MESSAGE_BODY"],
                ["role": "assistant", "text": "PRIVATE_ASSISTANT_REPLY_BODY"],
            ],
            "pending_approvals": [
                ["approval_id": "ap1", "tool": "send_email", "args": ["body": "SECRET_EMAIL"]],
            ],
        ])

        companion.copyDiagnostics()

        let copied = NSPasteboard.general.string(forType: .string) ?? ""
        #expect(copied.contains("Session: sess-abc"))
        #expect(copied.contains("Pending: approvals=1"))
        #expect(!copied.contains(token))
        #expect(!copied.contains("CONFIDENTIAL_DRAFT_BODY_DO_NOT_LEAK"))
        #expect(!copied.contains("PRIVATE_USER_MESSAGE_BODY"))
        #expect(!copied.contains("PRIVATE_ASSISTANT_REPLY_BODY"))
        #expect(!copied.contains("SECRET_EMAIL"))
        #expect(companion.diagnosticsCopied)
    }
}
