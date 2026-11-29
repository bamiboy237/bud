import Foundation
import Testing
@testable import BudCompanion

struct ReportLinkTests {
    @Test
    func resolvesSiblingReportsInsideTheRemoteWorkspace() throws {
        let report = try #require(WorkspacePath.url(for: "reports/comparison.md"))
        let link = try #require(URL(string: "mastra-vs-pydantic-ai-for-bud.md"))
        let result = try #require(ReportLink.resolve(link, from: report, localRoot: nil))
        #expect(WorkspacePath.fromLink(result) == "reports/mastra-vs-pydantic-ai-for-bud.md")

        let root = URL(filePath: "/srv/bud/workspace")
        let absolute = root.appending(path: "reports/another.md")
        let fileResult = try #require(ReportLink.resolve(absolute, from: report, localRoot: root))
        #expect(WorkspacePath.fromLink(fileResult) == "reports/another.md")
    }

    @Test
    func refusesPathsThatLeaveTheWorkspaceAndKeepsWebLinksExternal() throws {
        let report = try #require(WorkspacePath.url(for: "reports/comparison.md"))
        let outside = URL(filePath: "/srv/bud/workspace-old/notes.md")
        let root = URL(filePath: "/srv/bud/workspace")
        #expect(ReportLink.resolve(outside, from: report, localRoot: root) == nil)
        for value in ["../../private.md", "https://example.com/report.md", "/etc/passwd.md", "image.png"] {
            let link = try #require(URL(string: value))
            #expect(ReportLink.resolve(link, from: report, localRoot: root) == nil)
        }
    }

    @Test
    func aLocalSymlinkCannotOpenAFileOutsideTheReportFolder() throws {
        let parent = FileManager.default.temporaryDirectory.appending(path: UUID().uuidString)
        let root = parent.appending(path: "reports")
        try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: parent) }
        let outside = parent.appending(path: "private.md")
        try "Private".write(to: outside, atomically: true, encoding: .utf8)
        let symlink = root.appending(path: "symlink.md")
        try FileManager.default.createSymbolicLink(at: symlink, withDestinationURL: outside)
        #expect(ReportLink.resolve(symlink, from: root.appending(path: "report.md"), localRoot: root) == nil)
    }
}
