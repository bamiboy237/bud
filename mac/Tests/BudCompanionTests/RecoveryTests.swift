import Foundation
import Testing
@testable import BudCompanion

@Suite @MainActor struct RecoveryTests {
    private func event(_ type: String, _ data: [String: Any] = [:]) throws -> BudEvent {
        let json = try JSONSerialization.data(withJSONObject: ["type": type, "data": data])
        return try #require(BudEvent(json: Substring(String(decoding: json, as: UTF8.self))))
    }

    @Test func missingTokenAndServerFailureRetry() {
        #expect(ConnectionError.noToken("Not written yet").retryable)
        #expect(ConnectionError.http(503, "Starting").retryable)
        #expect(!ConnectionError.http(401, "Rejected").retryable)
    }

    @Test func uncertainStopAndPausedSnapshotShowRecovery() throws {
        let companion = Companion()
        companion.handle(try event("queue.paused"))
        companion.handle(try event("run.cancelled", ["uncertain_tools": ["send_email"]]))
        #expect(companion.queuePaused)
        #expect(companion.uncertainTools == ["send_email"])
        #expect(companion.recoveryHint?.contains("send_email") == true)
        companion.handle(try event("queue.resumed"))
        #expect(!companion.queuePaused)

        let reconnected = Companion()
        reconnected.apply(snapshot: [
            "queue_paused": true, "status": "needs_review",
            "recent_runs": [["status": "needs_review", "reason": "Check the outcome of send_email"]],
        ])
        #expect(reconnected.queuePaused && reconnected.bubbleOpen)
        #expect(reconnected.status != .idle)
        #expect(reconnected.recoveryReason == "Check the outcome of send_email")
    }
}
