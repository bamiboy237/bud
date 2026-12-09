import Foundation
import Testing
@testable import BudCompanion

struct QuestionTests {
    private static var listArgs: [String: Any] { ["questions": [
        ["header": "Which Sam", "question": "Which Sam do you mean?",
         "options": [["label": "Sam Lee", "description": "your manager"], ["label": "Sam Park"]]],
        ["header": "Day", "question": "Which day works?",
         "options": [["label": "Wed"], ["label": "Thu"]], "multi_select": true],
    ]] }

    @Test @MainActor
    func backPreservesAnswersAndFinalAdvanceSubmits() {
        var sent: [[QuestionAnswer]] = []
        let flow = QuestionFlow(questions: Question.parse(Self.listArgs)) { sent.append($0) }
        flow.answers.choose("Sam Lee")
        flow.advance()
        flow.answers.choose("Wed")
        flow.back()
        #expect(flow.answers.picked == ["Sam Lee"])
        flow.advance()
        #expect(flow.answers.picked == ["Wed"])
        #expect(sent.isEmpty)
        flow.advance()
        #expect(sent.count == 1)
        #expect(sent.first?.map(\.selected) == [["Sam Lee"], ["Wed"]])
    }

    @Test(.timeLimit(.minutes(1))) @MainActor
    func rejectedInlineAnswerKeepsTheCardAndComposerDrafts() async throws {
        let companion = Companion()
        let (requests, continuation) = AsyncStream.makeStream(of: URLRequest.self)
        companion.connectForTesting(BudConnection(
            base: URL(string: "http://127.0.0.1:8420")!, token: ""
        ) { request in
            continuation.yield(request)
            if request.httpMethod == "GET" { continuation.finish() }
            return (
                Data(#"{"detail":"Try again"}"#.utf8),
                HTTPURLResponse(url: request.url!, statusCode: 503, httpVersion: nil, headerFields: nil)!
            )
        })
        companion.apply(snapshot: [
            "last_seq": 1, "pending_approvals": [[
                "approval_id": "question", "tool": "ask_user", "args": Self.listArgs,
            ]],
        ])
        let approval = try #require(companion.approvals.first)
        companion.draft = "My next request"
        let file = DraftAttachment(reference: ChatAttachment(id: "file", name: "notes.md"), data: Data())
        companion.draftAttachments = [file]
        companion.inputOpen = true
        let flow = companion.questionFlow(for: approval)
        flow.answers.type("Sam Chen", at: 0)
        flow.advance()
        flow.answers.type("Friday", at: 1)
        flow.advance()

        var posts: [URLRequest] = []
        for await request in requests where request.httpMethod == "POST" { posts.append(request) }
        let post = try #require(posts.first)
        let body = try #require(post.httpBody)
        let payload = try #require(JSONSerialization.jsonObject(with: body) as? [String: Any])
        let answers = try #require(payload["answers"] as? [[String: Any]])
        #expect(posts.count == 1)
        #expect(post.url?.path == "/sessions/s1/approvals/question/answer")
        #expect(answers.compactMap { $0["custom"] as? String } == ["Sam Chen", "Friday"])
        #expect(companion.decisionProblem == "That didn't go through: Couldn't reach the server.")
        #expect(companion.inputPurpose == .ask)
        #expect(companion.draft == "My next request")
        #expect(companion.draftAttachments == [file])
        #expect(companion.inputOpen)
    }
}
