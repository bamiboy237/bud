import AppKit
import Observation
import SwiftUI

@main
struct BudCompanionApp: App {
    @NSApplicationDelegateAdaptor(AppDelegate.self) private var delegate

    var body: some Scene {
        MenuBarExtra {
            MenuContent(delegate: delegate)
        } label: {
            // The pet itself, so bud is one character everywhere; the paw when none is installed.
            if let icon = PetSprite.named(Companion.shared.petID)?.icon(height: 18) {
                Image(nsImage: icon)
            } else {
                Image(systemName: "pawprint")
            }
        }
        Settings {
            StoneSettingsScreen(companion: .shared, store: .shared, onboarding: .shared,
                                onTogglePet: delegate.togglePet, petVisible: delegate.petVisible)
                .stoneAppearance()
        }
        .commands {
            CommandGroup(replacing: .appSettings) {
                Button("Settings…") { ConversationWindow.shared.show(section: .settings) }
                    .keyboardShortcut(",")
            }
        }
    }
}

private struct MenuContent: View {
    let delegate: AppDelegate
    @Bindable var companion = Companion.shared
    @Bindable var updater = AppUpdater.shared

    var body: some View {
        Text(status)
        if companion.needsOnboarding {
            Button("Set Up…") { OnboardingWindow.shared.show() }
        }
        Divider()
        Button("Open Bud") { ConversationWindow.shared.show(section: .home) }
        Button("Home") { ConversationWindow.shared.show(section: .home) }
        Button("Chat") { ConversationWindow.shared.show(section: .chat) }
        Button("Routines") { ConversationWindow.shared.show(section: .routines) }
        Button("Ask…") { delegate.ask() }
            .keyboardShortcut("k")
        Button(delegate.petVisible ? "Hide pet" : "Show pet") { delegate.togglePet() }
        if companion.canStop { Button("Stop", action: companion.stop) }
        Divider()
        Picker("Steps", selection: $companion.stepsLayout) {
            ForEach(StepsLayout.allCases, id: \.self) { Text($0.title).tag($0) }
        }
        Toggle("Show steps after replies", isOn: $companion.showStepsAfter)
        Divider()
        voice
        Divider()
        Button("Reconnect") { companion.start() }
        Button(companion.diagnosticsCopied ? "Diagnostics copied" : "Copy Diagnostics") {
            companion.copyDiagnostics()
        }
        if !AppUpdater.isDevBuild() {
            updates
        }
        Button("Settings…") { ConversationWindow.shared.show(section: .settings) }
            .keyboardShortcut(",")
        Divider()
        Button("Quit") { NSApp.terminate(nil) }.keyboardShortcut("q")
    }

    @ViewBuilder private var updates: some View {
        switch updater.state {
        case .idle:
            Button("Check for Updates…") { Task { await updater.checkForUpdates() } }
        case .checking:
            Text("Checking for updates…")
        case .upToDate(let current):
            Button("Up to date (v\(current)). Check again") {
                Task { await updater.checkForUpdates() }
            }
        case .available(let version, _):
            Button("Update to v\(version) and Restart") { updater.installUpdate() }
        case .updating(let version):
            Text("Updating to v\(version)…")
        case .error(let message):
            Text(message)
            Button("Check for Updates…") { Task { await updater.checkForUpdates() } }
        }
    }

    /// Hold-to-talk: set it up, watch it download, then a reminder of the key.
    @ViewBuilder private var voice: some View {
        let voice = Voice.shared
        switch voice.state {
        case .off:
            Button("Set up voice…", action: voice.setUp)
        case .preparing(let fraction):
            Text("Setting up voice… \(Int(fraction * 100))%")
        case .failed(let message):
            Text(message)
            Button("Try Again", action: voice.setUp)
        case .ready, .listening, .transcribing:
            if voice.needsAccessibility {
                // ⌥ Space belongs to another app, and right ⌥ can't be seen without this.
                Button("Allow Right Option Key…", action: voice.allowRightOption)
            } else {
                Text("Hold \(voice.keyName) to talk")
            }
        }
    }

    private var status: String {
        let background = companion.hasBackgroundWork && companion.status != .working ? " · Working" : ""
        let devTag = AppUpdater.isDevBuild() ? " [dev]" : ""
        let label = companion.status.label + devTag + background
        switch companion.link {
        case .connecting: return AppUpdater.isDevBuild() ? "Connecting [dev]…" : "Connecting…"
        case .problem(let detail): return detail
        case .connected:
            if let first = companion.lastFirstText {
                return "\(label). First text in \(first.formatted(.units(allowed: [.seconds], fractionalPart: .show(length: 1))))."
            } else {
                return label
            }
        }
    }
}

@MainActor @Observable
final class AppDelegate: NSObject, NSApplicationDelegate {
    private var panel: PetPanel?
    static weak var shared: AppDelegate?
    var petVisible: Bool { AppearanceSettings.shared.showPet }

    func applicationDidFinishLaunching(_ notification: Notification) {
        Self.shared = self
        Fonts.register()
        let companion = Companion.shared
        let panel = PetPanel(root: PetView(companion: companion) { [weak self] in self?.focusPanel() }) {
            companion.anchor = $0
        }
        self.panel = panel
        applyPetVisibility()
        observePetVisibility()
        BundledBrowse.install(isDev: AppUpdater.isDevBuild())
        companion.start()
        Voice.shared.start { [weak self] in self?.ask() }
    }

    func applicationDidBecomeActive(_ notification: Notification) {
        Companion.shared.refreshSetupStatus()
        Voice.shared.refreshAccessibility()
    }

    func ask() {
        if Companion.shared.windowOpen || !petVisible {
            ConversationWindow.shared.show(section: .chat)
            return
        }
        Companion.shared.write(.ask)
        focusPanel()
    }

    func togglePet() {
        AppearanceSettings.shared.showPet.toggle()
        applyPetVisibility()
    }

    private func observePetVisibility() {
        withObservationTracking {
            _ = petVisible
        } onChange: { [weak self] in
            Task { @MainActor in
                self?.applyPetVisibility()
                self?.observePetVisibility()
            }
        }
    }

    private func applyPetVisibility() {
        if petVisible { panel?.orderFrontRegardless() } else { panel?.orderOut(nil) }
    }

    /// Key without activating: typing goes to the field, the app underneath stays frontmost.
    private func focusPanel() {
        panel?.makeKey()
    }
}
