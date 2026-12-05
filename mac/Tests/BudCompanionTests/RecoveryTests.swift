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

    @Test func finderLaunchReadsExportedDataDirectoryUnderUserHome() throws {
        let home = FileManager.default.temporaryDirectory.appending(path: UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: home) }
        let installed = home.appending(path: ".bud")
        let root = URL(filePath: "/")
        #expect(BudConnection.resolvedHomeURL(home: "", currentDirectory: root, userHome: home) == installed)
        let auth = home.appending(path: "bud \"data\"/auth")
        try FileManager.default.createDirectory(at: installed, withIntermediateDirectories: true)
        try FileManager.default.createDirectory(at: auth, withIntermediateDirectories: true)
        try #"export DATA_DIR="~/bud \"data\"""#.write(to: installed.appending(path: "config.env"),
                                                   atomically: true, encoding: .utf8)
        let token = String(repeating: "a", count: 43)
        try token.write(to: auth.appending(path: "owner.token"), atomically: true, encoding: .utf8)
        #expect(try BudConnection.ownerToken(home: "", currentDirectory: root, userHome: home, environment: [:]) == token)

        let defaults = try #require(UserDefaults(suiteName: UUID().uuidString))
        #expect(BudSettings.load(environment: ["BUD_URL": ""], defaults: defaults).url == BudSettings.defaultURL)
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

    @Test func failureShowsNextStepAndCompletionResurfacesBubble() throws {
        let companion = Companion()
        companion.handle(try event("run.failed", [
            "reason": "Missing key", "kind": "model_unavailable", "next": "Add a model key",
        ]))
        companion.apply(snapshot: [
            "queue_paused": true, "status": "paused", "recent_runs": [["status": "failed"]],
        ])
        #expect(companion.recoveryReason == "Missing key")
        #expect(companion.recoveryHint == "Add a model key")
        #expect(companion.recoveryKind == "model_unavailable")
        companion.bubbleOpen = false
        companion.handle(try event("run.completed"))
        #expect(companion.bubbleOpen)
        #expect(companion.recoveryReason == nil)
    }

    @Test func exitingRevisionRestoresAskDraft() {
        let companion = Companion()
        companion.draft = "Original question"
        companion.write(.ask)
        #expect(companion.draft == "Original question")
        companion.write(.revise("approval-1"))
        companion.draft = "Revision"
        companion.write(.ask)
        #expect(companion.inputPurpose == .ask)
        #expect(companion.draft == "Original question")
    }

    @Test(.timeLimit(.minutes(1))) func routineApprovalFetchesSessionSnapshot() async throws {
        let companion = Companion()
        let (requests, continuation) = AsyncStream<URLRequest>.makeStream()
        defer { continuation.finish() }
        let base = try #require(URL(string: "http://127.0.0.1"))
        companion.connectForTesting(BudConnection(base: base, token: "test") { request in
            continuation.yield(request)
            return (Data("{}".utf8), HTTPURLResponse(
                url: base, statusCode: 200, httpVersion: nil, headerFields: nil)!)
        })
        companion.handle(try event("routine.approval"))
        var iterator = requests.makeAsyncIterator()
        let request = await iterator.next()
        #expect(request?.url?.path == "/sessions/s1")
        #expect(companion.bubbleOpen)
    }
}
