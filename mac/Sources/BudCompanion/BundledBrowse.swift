import Foundation

/// Installs OpenCode Browse in the selected Bud home.
/// A copy already there is left alone: Browse updates itself in place.
enum BundledBrowse {
    /// Returns whether the bundled executable was installed.
    @discardableResult
    static func install(
        from contents: URL? = Bundle.main.bundleURL.appendingPathComponent("Contents"),
        home: URL = FileManager.default.homeDirectoryForCurrentUser,
        environment: [String: String] = ProcessInfo.processInfo.environment,
        isDev: Bool = AppUpdater.isDevBuild()
    ) -> Bool {
        let files = FileManager.default
        guard let contents else { return false }
        let program = contents.appendingPathComponent("Helpers/browse")
        guard files.isExecutableFile(atPath: program.path) else { return false }
        let destination: URL
        if let configured = environment["BUD_HOME"] {
            guard !configured.isEmpty else { return false }
            destination = BudConnection.resolvedHomeURL(home: configured, userHome: home)
        } else {
            guard !isDev else { return false }
            destination = home.appendingPathComponent(".bud")
        }
        let bin = destination.appendingPathComponent("bin")
        let target = bin.appendingPathComponent("browse")
        guard !files.fileExists(atPath: target.path) else { return false }
        let partial = bin.appendingPathComponent(".browse-\(UUID().uuidString)")
        do {
            try files.createDirectory(
                at: bin, withIntermediateDirectories: true, attributes: [.posixPermissions: 0o700])
            try files.copyItem(at: program, to: partial)
            try files.setAttributes([.posixPermissions: 0o755], ofItemAtPath: partial.path)
            // A rename is atomic: Bud's server never sees half a program.
            try files.moveItem(at: partial, to: target)
        } catch {
            try? files.removeItem(at: partial)
            return false
        }
        let license = contents.appendingPathComponent("Resources/browse-LICENSE")
        try? files.copyItem(at: license, to: bin.appendingPathComponent("browse-LICENSE"))
        return true
    }
}
