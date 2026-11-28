import AppKit
import Markdown
import SwiftUI
import WebKit

struct InlineRichContext: Sendable {
    var connection: BudConnection?
    var openWidget: (@MainActor @Sendable (InlineWidget) -> Void)?
}

private struct InlineRichKey: EnvironmentKey {
    static let defaultValue = InlineRichContext()
}

private struct InlineWorkspaceDocumentKey: EnvironmentKey {
    static let defaultValue: String? = nil
}

extension EnvironmentValues {
    var inlineRichContext: InlineRichContext {
        get { self[InlineRichKey.self] }
        set { self[InlineRichKey.self] = newValue }
    }

    var inlineWorkspaceDocument: String? {
        get { self[InlineWorkspaceDocumentKey.self] }
        set { self[InlineWorkspaceDocumentKey.self] = newValue }
    }
}

enum InlineAsset: Hashable {
    case workspace(String)
    case relative(String)
    case web(URL)

    init?(_ raw: String?) {
        guard let raw, let url = URL(string: raw) else { return nil }
        if let web = SafePreviewURL(raw) {
            self = .web(web.value)
        } else if let path = WorkspacePath.fromLink(url) {
            self = .workspace(path)
        } else if url.scheme == nil, url.host() == nil, WorkspacePath.acceptsRelative(url.path()) {
            self = .relative(url.path())
        } else {
            return nil
        }
    }

    var pathExtension: String {
        switch self {
        case .workspace(let path), .relative(let path): URL(filePath: path).pathExtension.lowercased()
        case .web(let url): url.pathExtension.lowercased()
        }
    }

    func workspacePath(relativeTo document: String?) -> String? {
        switch self {
        case .workspace(let path): return path
        case .relative(let path):
            if let document, let slash = document.lastIndex(of: "/"), !path.hasPrefix("workspace/") {
                return WorkspacePath.relative(String(document[...slash]) + path)
            }
            return WorkspacePath.relative(path)
        case .web: return nil
        }
    }

    func data(connection: BudConnection?, document: String?) async throws -> Data {
        if case .web(let url) = self {
            let (data, response) = try await budSession.data(from: url)
            guard let http = response as? HTTPURLResponse, (200..<300).contains(http.statusCode),
                  data.count <= 25 * 1024 * 1024 else { throw ConnectionError.notBudServer }
            return data
        }
        guard let connection, let path = workspacePath(relativeTo: document) else {
            throw ConnectionError.notBudServer
        }
        do {
            return try await connection.workspaceFile(path)
        } catch ConnectionError.http(404, _) where path.hasPrefix("workspace/") {
            return try await connection.workspaceFile(String(path.dropFirst("workspace/".count)))
        }
    }
}

struct InlineWidget: Hashable {
    enum Kind: String { case budHTML = "bud-html", html, svg, mermaid, embed }

    let kind: Kind
    let source: String
    var asset: InlineAsset? = nil

    var defaultsToPreview: Bool { kind != .html }
    var label: String {
        switch kind {
        case .budHTML, .html: "HTML"
        case .svg: "SVG"
        case .mermaid: "Mermaid"
        case .embed: "Workspace HTML"
        }
    }

    init?(_ block: any Markup) {
        if let code = block as? CodeBlock,
           let language = code.language?.lowercased(), let kind = Kind(rawValue: language), kind != .embed {
            let source = code.code.trimmingCharacters(in: .whitespacesAndNewlines)
            guard !source.isEmpty,
                  kind != .html || source.range(of: #"^<(?:!doctype\s+html\b|!--|[a-z][a-z0-9-]*(?:\s|/?>))"#,
                                                options: [.regularExpression, .caseInsensitive]) != nil
            else { return nil }
            self.kind = kind
            self.source = code.code
            return
        }
        guard block is HTMLBlock || block is Paragraph else { return nil }
        let raw = (block as? HTMLBlock)?.rawHTML ?? block.format()
        let escape = #/^\s*<bud-embed\s+src\s*=\s*(?:"([^"<>]+)"|'([^'<>]+)')\s*/?>\s*(?:</bud-embed>\s*)?$/#
        guard let match = raw.wholeMatch(of: escape), let value = match.1 ?? match.2,
              let asset = InlineAsset(String(value)), ["html", "htm"].contains(asset.pathExtension)
        else { return nil }
        if case .web = asset { return nil }
        kind = .embed
        source = String(value)
        self.asset = asset
    }

    private init(kind: Kind, source: String, asset: InlineAsset?) {
        self.kind = kind
        self.source = source
        self.asset = asset
    }

    func relativeTo(_ document: String?) -> InlineWidget {
        guard let asset, let path = asset.workspacePath(relativeTo: document) else { return self }
        return InlineWidget(kind: kind, source: source, asset: .workspace(path))
    }

    func previewMarkup(_ code: String) -> String? {
        kind == .mermaid ? MermaidDiagram.svg(code) : code
    }
}

struct InlineImageView: View {
    let asset: InlineAsset
    let caption: String
    @Environment(\.inlineRichContext) private var context
    @Environment(\.inlineWorkspaceDocument) private var document
    @StateObject private var state = ImageState()
    @StateObject private var expanded = Flag()

    private final class ImageState: ObservableObject {
        @Published var image: NSImage?
        @Published var failed = false
    }

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: Paper.radiusMD)
        VStack(alignment: .leading, spacing: 0) {
            if let image = state.image {
                Button { expanded.on = true } label: {
                    Image(nsImage: image).resizable().scaledToFit()
                        .frame(maxWidth: 560, maxHeight: 320)
                }
                .buttonStyle(.plain)
                .accessibilityLabel(caption.isEmpty ? "Expand image" : "Expand \(caption)")
                .sheet(isPresented: $expanded.on) {
                    VStack(spacing: 0) {
                        RichInspectorHeader(title: caption.isEmpty ? "Image" : caption) { expanded.on = false }
                        Image(nsImage: image).resizable().scaledToFit().padding(16)
                    }
                    .frame(minWidth: 420, idealWidth: 760, minHeight: 300, idealHeight: 540)
                    .background(Paper.canvas)
                }
            } else if state.failed {
                if case .web(let url) = asset {
                    WebLinkCard(url: url, title: caption.isEmpty ? "Open image" : caption)
                } else {
                    Label("Image unavailable", systemImage: "photo")
                        .font(Paper.Typography.callout)
                        .foregroundStyle(Paper.inkSecondary)
                        .padding(12)
                }
            } else {
                ProgressView().controlSize(.small).padding(14).accessibilityLabel("Loading image")
            }
            if !caption.isEmpty, state.image != nil {
                Text(caption)
                    .font(Paper.Typography.caption)
                    .foregroundStyle(Paper.inkSecondary)
                    .padding(.horizontal, 10)
                    .padding(.vertical, 7)
            }
        }
        .background(Paper.recessed, in: shape)
        .clipShape(shape)
        .overlay { shape.strokeBorder(Paper.borderSubtle, lineWidth: 0.5).allowsHitTesting(false) }
        .task(id: LoadKey(asset: asset, document: document, connection: context.connection)) {
            state.image = nil
            state.failed = false
            do {
                let data = try await asset.data(connection: context.connection, document: document)
                guard !Task.isCancelled else { return }
                state.image = NSImage(data: data)
                state.failed = state.image == nil
            } catch {
                if !Task.isCancelled { state.failed = true }
            }
        }
    }
}

private struct LoadKey: Hashable {
    let asset: InlineAsset?
    let document: String?
    let base: URL?
    let scope: String?

    init(asset: InlineAsset?, document: String?, connection: BudConnection?) {
        self.asset = asset
        self.document = document
        base = connection?.base
        scope = connection?.scope
    }
}

struct InlineWidgetView: View {
    let widget: InlineWidget
    var expanded = false
    @Environment(\.inlineRichContext) private var context
    @Environment(\.inlineWorkspaceDocument) private var document
    @Environment(\.colorScheme) private var scheme
    @Environment(\.colorSchemeContrast) private var contrast
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @Bindable private var appearance = AppearanceStore.shared
    @StateObject private var state = WidgetState()

    private final class WidgetState: ObservableObject {
        @Published var preview: Bool?
        @Published var height: CGFloat = 44
        @Published var loaded: String?
        @Published var previewMarkup: String?
        @Published var failed = false
    }

    var body: some View {
        let showPreview = state.preview ?? (expanded || widget.defaultsToPreview)
        let shape = RoundedRectangle(cornerRadius: expanded ? 0 : Paper.radiusMD)
        let theme = Paper.widgetTheme(scheme: scheme, contrast: contrast, revision: appearance.revision)
        VStack(alignment: .leading, spacing: 0) {
            HStack(spacing: 6) {
                Text(widget.label)
                    .font(Paper.Typography.captionMedium)
                    .foregroundStyle(Paper.inkSecondary)
                Spacer()
                Picker("Widget view", selection: Binding(
                    get: { showPreview }, set: { state.preview = $0 }
                )) {
                    Text("Source").tag(false)
                    Text("Preview").tag(true)
                }
                .labelsHidden()
                .pickerStyle(.segmented)
                .controlSize(.small)
                .fixedSize()
                .accessibilityLabel("Widget view")
                if !expanded, let open = context.openWidget {
                    Button { open(widget.relativeTo(document)) } label: {
                        Image(systemName: "arrow.up.left.and.arrow.down.right")
                    }
                    .buttonStyle(IconButton(size: 24))
                    .help("Expand widget")
                    .accessibilityLabel("Expand widget")
                }
            }
            .padding(.horizontal, 10)
            .frame(height: 34)
            .background(Paper.recessed)
            Rectangle().fill(Paper.borderSubtle).frame(height: 0.5)
            if showPreview, let markup = state.previewMarkup {
                WidgetWebView(
                    markup: markup, theme: theme,
                    resize: { state.height = min(max($0, 44), 480) },
                    onFailure: { state.previewMarkup = nil }
                )
                .frame(minHeight: expanded ? 260 : state.height, maxHeight: expanded ? .infinity : state.height)
                .animation(reduceMotion ? nil : .easeOut(duration: 0.15), value: state.height)
            } else if showPreview, state.failed {
                Text("Could not load this workspace widget.")
                    .font(Paper.Typography.callout).foregroundStyle(Paper.inkSecondary).padding(12)
            } else if showPreview, state.loaded == nil {
                ProgressView().controlSize(.small).padding(12).accessibilityLabel("Loading widget")
            } else {
                if showPreview {
                    Text("Preview unavailable.")
                        .font(Paper.Typography.caption).foregroundStyle(Paper.inkSecondary).padding(10)
                }
                ScrollView(expanded ? [.horizontal, .vertical] : .horizontal) {
                    Text(verbatim: state.loaded ?? widget.source)
                        .font(Paper.Typography.code)
                        .foregroundStyle(Paper.inkPrimary)
                        .textSelection(.enabled)
                        .padding(12)
                }
            }
        }
        .frame(maxWidth: .infinity, maxHeight: expanded ? .infinity : nil, alignment: .topLeading)
        .background(Paper.elevated, in: shape)
        .clipShape(shape)
        .overlay { shape.strokeBorder(Paper.borderSubtle, lineWidth: 0.5).allowsHitTesting(false) }
        .task(id: LoadKey(asset: widget.asset, document: document, connection: context.connection)) {
            state.loaded = nil
            state.previewMarkup = nil
            state.failed = false
            var source = widget.source
            if let asset = widget.asset {
                do {
                    let data = try await asset.data(connection: context.connection, document: document)
                    guard data.count <= 1024 * 1024, let markup = String(data: data, encoding: .utf8) else {
                        throw ConnectionError.notBudServer
                    }
                    source = markup
                } catch {
                    if !Task.isCancelled { state.failed = true }
                    return
                }
            }
            guard !Task.isCancelled else { return }
            state.loaded = source
            if source.utf8.count <= 1024 * 1024 { state.previewMarkup = widget.previewMarkup(source) }
        }
    }
}

struct InlineWidgetInspector: View {
    let widget: InlineWidget
    let close: () -> Void

    var body: some View {
        VStack(spacing: 0) {
            RichInspectorHeader(title: widget.label, close: close)
            InlineWidgetView(widget: widget, expanded: true)
        }
        .background(Paper.canvas)
    }
}

private struct RichInspectorHeader: View {
    let title: String
    let close: () -> Void

    var body: some View {
        HStack {
            Text(title).font(Paper.Typography.label).lineLimit(1).accessibilityAddTraits(.isHeader)
            Spacer()
            Button(action: close) { Image(systemName: "xmark").font(.system(size: 11)) }
                .buttonStyle(IconButton(size: 26))
                .help("Close")
                .accessibilityLabel("Close")
        }
        .padding(.horizontal, 14)
        .frame(height: 40)
        Rectangle().fill(Paper.hairline).frame(height: 0.5)
    }
}

struct WidgetTheme: Equatable {
    let variables: [String: String]
    let dark: Bool
    let revision: Int

    var styles: String {
        variables.sorted { $0.key < $1.key }.map { "--\($0.key):\($0.value);" }.joined()
    }
}

enum WidgetSandbox {
    static let policy = "default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; "
        + "img-src data: blob:; font-src data:; connect-src 'none'; base-uri 'none'; form-action 'none'"

    static func document(markup: String, theme: WidgetTheme) -> String {
        let inner = """
            <!doctype html><meta charset="utf-8">
            <meta http-equiv="Content-Security-Policy" content="\(policy)">
            <meta name="referrer" content="no-referrer">
            <style>
              :root { \(theme.styles) color-scheme: \(theme.dark ? "dark" : "light"); }
              html, body { margin: 0; background: transparent; color: var(--foreground); }
              body { display: flow-root; padding: 12px; font: 13px -apple-system, sans-serif; }
              a { color: var(--accent); }
              img, svg { max-width: 100%; height: auto; }
            </style>
            \(markup)
            """
        return """
            <!doctype html><meta charset="utf-8">
            <meta http-equiv="Content-Security-Policy"
                  content="\(policy); frame-src about:">
            <style>html, body { margin: 0; height: 100%; } iframe { border: 0; width: 100%; height: 100%; display: block; }</style>
            <iframe sandbox="allow-scripts" referrerpolicy="no-referrer" title="Widget preview"
                    srcdoc="\(escape(inner))"></iframe>
            """
    }

    static func escape(_ source: String) -> String {
        source.replacingOccurrences(of: "&", with: "&amp;")
            .replacingOccurrences(of: "<", with: "&lt;")
            .replacingOccurrences(of: ">", with: "&gt;")
            .replacingOccurrences(of: "\"", with: "&quot;")
            .replacingOccurrences(of: "'", with: "&#39;")
    }
}

private struct WidgetWebView: NSViewRepresentable {
    let markup: String
    let theme: WidgetTheme
    let resize: (CGFloat) -> Void
    let onFailure: () -> Void

    func makeCoordinator() -> Coordinator { Coordinator(resize: resize, onFailure: onFailure) }

    func makeNSView(context: Context) -> WKWebView {
        let config = WKWebViewConfiguration()
        config.websiteDataStore = .nonPersistent()
        config.preferences.javaScriptCanOpenWindowsAutomatically = false
        let scripts = config.userContentController
        scripts.add(context.coordinator, contentWorld: Coordinator.world, name: "budHeight")
        scripts.add(context.coordinator, contentWorld: Coordinator.world, name: "budLink")
        scripts.addUserScript(WKUserScript(
            source: Self.bridge, injectionTime: .atDocumentStart, forMainFrameOnly: false,
            in: Coordinator.world))
        let view = WKWebView(frame: .zero, configuration: config)
        view.underPageBackgroundColor = .clear
        view.setValue(false, forKey: "drawsBackground")
        view.navigationDelegate = context.coordinator
        return view
    }

    func updateNSView(_ view: WKWebView, context: Context) {
        let coordinator = context.coordinator
        coordinator.resize = resize
        if coordinator.markup != markup {
            coordinator.markup = markup
            coordinator.frame = nil
            coordinator.allowsInitialPage = true
            coordinator.allowsInitialFrame = true
            coordinator.theme = theme
            view.loadHTMLString(WidgetSandbox.document(markup: markup, theme: theme), baseURL: nil)
        } else if coordinator.theme != theme {
            coordinator.theme = theme
            coordinator.applyTheme(to: view)
        }
    }

    static func dismantleNSView(_ view: WKWebView, coordinator: Coordinator) {
        view.stopLoading()
        view.navigationDelegate = nil
        view.configuration.userContentController.removeAllScriptMessageHandlers(from: Coordinator.world)
    }

    final class Coordinator: NSObject, WKNavigationDelegate, WKScriptMessageHandler {
        static let world = WKContentWorld.world(name: "BudWidget")
        var resize: (CGFloat) -> Void
        let onFailure: () -> Void
        var markup: String?
        var theme: WidgetTheme?
        var frame: WKFrameInfo?
        var allowsInitialPage = false
        var allowsInitialFrame = false

        init(resize: @escaping (CGFloat) -> Void, onFailure: @escaping () -> Void) {
            self.resize = resize
            self.onFailure = onFailure
        }

        func webViewWebContentProcessDidTerminate(_ webView: WKWebView) {
            onFailure()
        }

        func webView(_ webView: WKWebView, decidePolicyFor action: WKNavigationAction) async -> WKNavigationActionPolicy {
            let url = action.request.url?.absoluteString
            if action.navigationType == .other, action.targetFrame?.isMainFrame == true,
               url == "about:blank", allowsInitialPage {
                allowsInitialPage = false
                return .allow
            }
            if action.navigationType == .other, action.targetFrame?.isMainFrame == false,
               url == "about:srcdoc" || url == "about:blank", allowsInitialFrame {
                allowsInitialFrame = false
                return .allow
            }
            return .cancel
        }

        func userContentController(_ userContentController: WKUserContentController, didReceive message: WKScriptMessage) {
            guard !message.frameInfo.isMainFrame else { return }
            switch message.name {
            case "budHeight":
                guard let size = message.body as? Double, size.isFinite, size >= 0 else { return }
                if frame == nil, let view = message.webView {
                    frame = message.frameInfo
                    applyTheme(to: view)
                }
                resize(ceil(size))
            case "budLink":
                if let url = SafePreviewURL(message.body as? String)?.value {
                    NSWorkspace.shared.open(url)
                }
            default:
                break
            }
        }

        func applyTheme(to view: WKWebView) {
            guard let frame, let theme else { return }
            view.callAsyncJavaScript("""
                const style = document.documentElement.style;
                for (const [key, value] of Object.entries(variables)) style.setProperty('--' + key, value);
                style.colorScheme = dark ? 'dark' : 'light';
                window.dispatchEvent(new Event('themechange'));
                """, arguments: ["variables": theme.variables, "dark": theme.dark],
                in: frame, in: Self.world, completionHandler: nil)
        }
    }

    private static let bridge = """
        if (window !== window.top) {
          document.addEventListener('click', event => {
            if (!event.isTrusted || !(event.target instanceof Element)) return;
            const link = event.target.closest('a');
            if (!link) return;
            event.preventDefault();
            const href = link.getAttribute('href') || link.getAttribute('xlink:href');
            try {
              const url = new URL(href);
              if (url.protocol === 'https:' && !url.username && !url.password)
                window.webkit.messageHandlers.budLink.postMessage(url.href);
            } catch {}
          }, true);
          document.addEventListener('DOMContentLoaded', () => {
            const body = document.body;
            if (!body) return;
            const report = () => window.webkit.messageHandlers.budHeight.postMessage(
              Math.max(body.getBoundingClientRect().height, body.scrollHeight));
            new ResizeObserver(report).observe(body);
            report();
          }, { once: true });
        }
        """
}
