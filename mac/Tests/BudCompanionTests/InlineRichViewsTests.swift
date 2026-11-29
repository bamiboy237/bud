import Markdown
import SwiftUI
import Testing
@testable import BudCompanion

@MainActor
struct InlineRichViewsTests {
    @Test(arguments: [
        ("bud-html", "<button>Go</button>", InlineWidget.Kind.budHTML, true),
        ("html", "<!doctype html><p>Welcome</p>", .html, false),
        ("svg", "<svg></svg>", .svg, true),
        ("mermaid", "flowchart LR\nA --> B", .mermaid, true),
    ])
    func fencedWidgetsHaveTheExpectedDefaultMode(
        fixture: (language: String, source: String, kind: InlineWidget.Kind, preview: Bool)
    ) throws {
        let markdown = "```\(fixture.language)\n\(fixture.source)\n```"
        let segment = try #require(MarkdownView(markdown, rich: true).segments.first?.nativeBlock)
        let widget = try #require(InlineWidget(segment))
        #expect(widget.kind == fixture.kind)
        #expect(widget.defaultsToPreview == fixture.preview)
    }

    @Test
    func workspaceEmbedIsANativeBlockAndDoesNotAcceptRemoteHTML() throws {
        let markdown = #"Before."# + "\n\n" + #"<bud-embed src="widgets/chart.html">"# + "\n\nAfter."
        let blocks = MarkdownView(markdown, rich: true).segments.compactMap(\.nativeBlock)
        let markup = try #require(blocks.first)
        let widget = try #require(InlineWidget(markup))

        #expect(widget.kind == .embed)
        #expect(widget.asset?.workspacePath(relativeTo: "reports/weekly.md") == "reports/widgets/chart.html")
        #expect(MarkdownView(markdown, rich: false).segments.allSatisfy { $0.nativeBlock == nil })
        let remote = try #require(Document(parsing: #"<bud-embed src="https://example.com/widget.html">"#).child(at: 0))
        #expect(InlineWidget(remote) == nil)
    }

    @Test(arguments: [
        ("plot.png", "plot.png"),
        ("workspace/chart.png", "workspace/chart.png"),
        ("bud-source://workspace/plots/chart.png", "plots/chart.png"),
        ("bud-source://workspace?path=plots/chart.png", "plots/chart.png"),
    ])
    func workspaceImagesAreNativeBlocks(fixture: (destination: String, path: String)) throws {
        let markdown = "![Plot](\(fixture.destination))"
        let block = try #require(MarkdownView(markdown, rich: true).segments.first?.nativeBlock as? Paragraph)
        let card = try #require(StandaloneWebCard(block))
        guard case .image(let asset) = card.content else {
            Issue.record("Expected an image")
            return
        }
        #expect(card.title == "Plot")
        #expect(asset.workspacePath(relativeTo: nil) == fixture.path)
    }

    @Test(arguments: ["NOTE", "TIP", "IMPORTANT", "WARNING", "CAUTION"])
    func githubAlertsKeepTheBodySeparateFromTheLabel(marker: String) throws {
        let markdown = "> [!\(marker)]\n> Use the **sidebar**.\n> Then go back."
        let block = try #require(MarkdownView(markdown, rich: true).segments.first?.nativeBlock as? BlockQuote)
        let alert = try #require(MarkdownAlert(block))
        #expect(alert.kind.title == marker.capitalized)
        #expect(String(alert.firstParagraph.characters) == "Use the sidebar.\nThen go back.")
    }

    @Test(arguments: [
        "flowchart LR\nA[Begin] --> B{Ready?}\nB -->|Yes| C[Done]",
        "sequenceDiagram\nparticipant B as Bud\nB->>Owner: Ready\nOwner-->>B: Confirmed",
        "stateDiagram-v2\n[*] --> Ready\nReady --> [*]",
    ])
    func builtInMermaidRendersCommonDiagramTypes(source: String) throws {
        let svg = try #require(MermaidDiagram.svg(source))
        #expect(svg.contains("<svg"))
        #expect(svg.contains("marker-end"))
        #expect(svg.contains("Ready"))
    }

    @Test
    func unsupportedMermaidFallsBackToSource() {
        #expect(MermaidDiagram.svg("flowchart LR\nsubgraph Group\nA --> B\nend") == nil)
        #expect(MermaidDiagram.svg("gantt\ntitle Release") == nil)
    }

    @Test
    func widgetContentCannotEscapeTheSandboxFrameViaMarkup() {
        let markup = #"</iframe><script>document.body.dataset.loaded = "yes";</script>"#
        let theme = Paper.widgetTheme(scheme: .light, contrast: .standard, revision: 1)
        let dark = Paper.widgetTheme(scheme: .dark, contrast: .standard, revision: 2)
        let html = WidgetSandbox.document(markup: markup, theme: theme)
        #expect(theme.variables.count == 10)
        #expect(theme.variables["background"] != dark.variables["background"])
        #expect(html.contains("sandbox=\"allow-scripts\""))
        #expect(html.contains("img-src data: blob:"))
        #expect(html.contains("connect-src 'none'"))
        #expect(html.contains("&lt;/iframe&gt;&lt;script&gt;"))
        #expect(!html.contains(markup))
    }
}
