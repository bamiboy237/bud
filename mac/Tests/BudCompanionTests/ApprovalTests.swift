import Foundation
import Testing
@testable import BudCompanion

struct ApprovalTests {
    private func approval(
        _ tool: String, id: String = "a", run: String? = "r", task: Int? = nil,
        args: [String: Any] = [:], preview: [String: Any]? = nil, grantable: Bool? = nil
    ) throws -> Approval {
        var raw: [String: Any] = ["approval_id": id, "tool": tool, "args": args]
        raw["run_id"] = run
        raw["task_id"] = task
        raw["preview"] = preview
        raw["grantable"] = grantable
        return try #require(Approval(raw, jobs: [:]))
    }

    @Test
    func emailPreviewDoesNotReplaceProposedContent() throws {
        let item = try approval("draft_reply", args: ["body": "Proposed reply"], preview: [
            "kind": "email", "subject": "Invoice",
            "messages": [
                ["sender": "billing@example.test", "body": "Original email", "body_format": "plain"],
                ["body": "<p>HTML</p>", "body_text": "HTML", "body_format": "html"],
            ],
        ])
        #expect(item.body == "Proposed reply")
        #expect(item.emailPreview?.messages.first?.body == "Original email")
        #expect(item.emailPreview?.messages.last?.body == "HTML")
        #expect(item.menuTitle == "Save draft: Invoice")
    }

    @Test @MainActor
    func batchApprovesEverySelectedIDOnce() async {
        var sent: [String] = []
        let result = await ApprovalBatch.approve(["a", "b"]) {
            sent.append($0)
            return ["applied": true]
        }
        #expect(sent == ["a", "b"])
        #expect(result.approved == ["a", "b"])
        #expect(result.failures.isEmpty)
    }

    @Test @MainActor
    func retryIncludesOnlyFailedItemsStillPendingInTheSameRequest() async throws {
        let a = try approval("archive_email", id: "a")
        let b = try approval("send_email", id: "b")
        let denied = try approval("send_email", id: "denied")
        let arrivedLater = try approval("send_email", id: "new")
        let unrelated = try approval("send_email", id: "other", run: "other-request")
        let first = await ApprovalBatch.approve([a.id, b.id, denied.id]) { id in
            ["applied": id == a.id]
        }
        let pending = [b, arrivedLater, unrelated]
        let retry = b.retryBatch(in: pending, failures: first.failures)
        #expect(retry.map(\.id) == ["b"])
        var sent: [String] = []
        let second = await ApprovalBatch.approve(retry.map(\.id)) {
            sent.append($0)
            return ["applied": true]
        }
        #expect(sent == ["b"])
        #expect(second.approved == ["b"])
        #expect(second.failures.isEmpty)
    }

    @Test @MainActor
    func cancellationPreventsAnyFurtherApproval() async {
        var sent: [String] = []
        let task = Task {
            await ApprovalBatch.approve(["a", "b"]) { id in
                sent.append(id)
                withUnsafeCurrentTask { $0?.cancel() }
                return ["applied": true]
            }
        }
        let result = await task.value
        #expect(sent == ["a"])
        #expect(result.approved == ["a"])
        #expect(result.cancelled)
        #expect(result.failures.isEmpty)
    }
}
