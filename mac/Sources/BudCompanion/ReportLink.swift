import Foundation

enum WorkspacePath {
    static func acceptsRelative(_ raw: String) -> Bool {
        !raw.isEmpty && !raw.hasPrefix("/") && !raw.contains("\\") && !raw.contains(":")
            && !raw.unicodeScalars.contains(where: CharacterSet.controlCharacters.contains)
    }

    static func relative(_ raw: String) -> String? {
        guard acceptsRelative(raw) else { return nil }
        var parts: [Substring] = []
        for part in raw.split(separator: "/") {
            if part == "." { continue }
            if part == ".." {
                guard !parts.isEmpty else { return nil }
                parts.removeLast()
            } else {
                parts.append(part)
            }
        }
        return parts.isEmpty ? nil : parts.joined(separator: "/")
    }

    static func fromLink(_ url: URL) -> String? {
        guard url.host() == "workspace", url.scheme == Citations.scheme else { return nil }
        guard case .workspace(let path) = Citations.target(url) else { return nil }
        return path
    }

    static func url(for path: String) -> URL? {
        guard let path = relative(path) else { return nil }
        var url = URLComponents()
        url.scheme = Citations.scheme
        url.host = "workspace"
        url.path = "/" + path
        return url.url
    }
}

enum ReportLink {
    private static let textExtensions: Set<String> = ["md", "markdown", "txt", "text", "log", "rst", "org"]

    static func localWorkspaceRoot(settings: BudSettings = .load()) -> URL? {
        guard !settings.savedRemote, let origin = URL(string: settings.url),
              origin.scheme == "http", BudConnection.safeOrigin(origin) else { return nil }
        return BudConnection.resolvedHomeURL(home: settings.home).appending(path: "workspace")
    }

    static func resolve(_ link: URL, from current: URL, localRoot: URL?) -> URL? {
        guard textExtensions.contains(link.pathExtension.lowercased()) else { return nil }
        if link.isFileURL {
            guard (link.host() ?? "").isEmpty || link.host() == "localhost",
                  let localRoot, let file = localFile(link, inside: localRoot) else { return nil }
            if WorkspacePath.fromLink(current) != nil {
                let path = file.pathComponents.dropFirst(localRoot.resolvingSymlinksInPath().pathComponents.count)
                return WorkspacePath.url(for: path.joined(separator: "/"))
            }
            return file
        }
        guard link.scheme == nil, link.host() == nil else { return nil }
        let path = link.path()
        guard !path.isEmpty, !path.hasPrefix("/") else { return nil }
        if let currentPath = WorkspacePath.fromLink(current) {
            let folder = currentPath.split(separator: "/").dropLast().joined(separator: "/")
            return WorkspacePath.url(for: [folder, path].filter { !$0.isEmpty }.joined(separator: "/"))
        }
        guard current.isFileURL, let localRoot else { return nil }
        return localFile(current.deletingLastPathComponent().appending(path: path), inside: localRoot)
    }

    private static func localFile(_ url: URL, inside root: URL) -> URL? {
        let root = root.standardizedFileURL.resolvingSymlinksInPath().pathComponents
        let file = url.standardizedFileURL.resolvingSymlinksInPath()
        guard file.pathComponents.count > root.count, file.pathComponents.starts(with: root) else { return nil }
        return file
    }
}
