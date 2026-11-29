import Foundation
import Testing
@testable import BudCompanion

@MainActor
struct BackgroundJobsTests {
    @Test
    func summaryIsPresentForWorkOrUnreadReports() throws {
        let now = try #require(parseBudTimestamp("2026-11-28T12:00:00Z"))
        let waiting = try #require(BackgroundItem([
            "id": 1, "kind": "follow_up", "title": "Check Hacker News", "status": "waiting",
            "due": "2026-11-28T12:02:00Z",
        ]))
        let running = try #require(BackgroundItem([
            "id": 2, "kind": "command", "title": "Build", "status": "running",
        ]))
        let task = RunningTask(id: 1, title: "Hacker News", status: "running")
        let reportURL = try #require(WorkspacePath.url(for: "reports/news.md"))
        let report = BackgroundReport(id: reportURL, title: "News")

        #expect(BackgroundJobs(tasks: [], items: [], reports: []).summary(at: now) == nil)
        #expect(BackgroundJobs(tasks: [task], items: [], reports: []).summary(at: now) == "1 running · Hacker News")
        #expect(BackgroundJobs(tasks: [task], items: [running], reports: []).summary(at: now) == "2 running in background")
        #expect(BackgroundJobs(tasks: [], items: [waiting], reports: []).summary(at: now) == "Check Hacker News · in 2m")
        #expect(waiting.status(at: now.addingTimeInterval(80)) == "in 40s")
        #expect(waiting.status(at: now.addingTimeInterval(120)) == "Due")
        #expect(running.status(at: now) == "Running")
        #expect(BackgroundJobs(tasks: [], items: [], reports: [report]).summary(at: now) == "1 report ready")
        let read = BackgroundReport(id: reportURL, title: "News", unread: false)
        #expect(BackgroundJobs(tasks: [], items: [], reports: [read]).summary(at: now) == nil)
    }

    @Test
    func changedEventLoadsTheSnapshotAndCancelUsesTheSessionRoute() async throws {
        let (requests, driver) = AsyncStream<URLRequest>.makeStream()
        let companion = Companion()
        companion.connectForTesting(BudConnection(base: URL(string: "http://127.0.0.1:1")!, token: "test") { request in
            driver.yield(request)
            let payload = request.httpMethod == "POST" ? #"{"ok":true}"#
                : #"{"background_items":[{"id":7,"kind":"reminder","title":"Stretch","status":"waiting"}]}"#
            return (Data(payload.utf8), HTTPURLResponse(url: request.url!, statusCode: 200, httpVersion: nil, headerFields: nil)!)
        })
        var iterator = requests.makeAsyncIterator()
        companion.handle(try #require(BudEvent(json: #"{"seq":1,"type":"background.changed","data":{}}"#)))
        let refresh = await iterator.next()
        #expect(refresh?.url?.path() == "/sessions/s1")
        companion.changeBackgroundJob(.cancel(7))
        let cancel = await iterator.next()
        #expect(cancel?.httpMethod == "POST")
        #expect(cancel?.url?.path() == "/sessions/s1/background/7/cancel")
        driver.finish()
    }
}
