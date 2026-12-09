import AppKit
import SwiftUI

/// The redesigned Settings screen: a centered editorial column with an underlined tab bar
/// (General, Appearance, Models, Apps, Computers) over live `RedesignStore`, `OnboardingStore`,
/// `AppearanceSettings`, and `BudSettings` data. View-local state lives in
/// `StoneSettingsModel`, an `ObservableObject` owned with `@StateObject`.
struct StoneSettingsScreen: View {
    let companion: Companion
    let store: RedesignStore
    let onboarding: OnboardingStore
    let onTogglePet: (() -> Void)?
    let petVisible: Bool

    private let appearance = AppearanceSettings.shared
    @StateObject private var model = StoneSettingsModel()
    @Namespace private var tabNamespace
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    init(
        companion: Companion,
        store: RedesignStore,
        onboarding: OnboardingStore,
        onTogglePet: (() -> Void)? = nil,
        petVisible: Bool = true
    ) {
        self.companion = companion
        self.store = store
        self.onboarding = onboarding
        self.onTogglePet = onTogglePet
        self.petVisible = petVisible
    }

    // MARK: Layout

    var body: some View {
        let _ = AppearanceSettings.shared.revision
        ScrollView {
            VStack(alignment: .leading, spacing: 0) {
                header
                tabBar
                    .padding(.top, 20)
                tabContent
                    .padding(.top, 24)
                    .animation(reduceMotion ? nil : .easeOut(duration: 0.14), value: store.activeSettingsTab)
            }
            .padding(.horizontal, 32)
            .padding(.top, 44)
            .padding(.bottom, 48)
            .frame(maxWidth: 640, alignment: .leading)
            .frame(maxWidth: .infinity)
        }
        .background(Paper.canvas)
        .stoneAppearance()
        .sheet(isPresented: $model.showsServerSheet) {
            StoneSettingsServerSheet(model: model, companion: companion)
        }
        .task {
            await store.refreshSettings()
            await store.refreshModels()
            await store.refreshConnections()
            await store.refreshComputers()
            await onboarding.refresh()
        }
    }

    private var header: some View {
        Text("Settings")
            .font(Fonts.sans(size: 22, weight: Fonts.OpticalWeight.semibold))
            .tracking(Paper.Typography.h1Tracking)
            .foregroundStyle(Paper.inkPrimary)
            .accessibilityAddTraits(.isHeader)
    }

    private var tabBar: some View {
        VStack(spacing: 0) {
            HStack(spacing: 26) {
                ForEach(SettingsTab.allCases) { tab in
                    tabButton(tab)
                }
                Spacer(minLength: 12)
            }
            StoneRowDivider()
        }
    }

    private func tabButton(_ tab: SettingsTab) -> some View {
        let active = store.activeSettingsTab == tab
        return Button {
            withAnimation(reduceMotion ? nil : .easeOut(duration: 0.14)) {
                store.activeSettingsTab = tab
            }
        } label: {
            VStack(spacing: 7) {
                Text(Self.tabTitle(tab))
                    .font(Paper.Typography.label)
                    .foregroundStyle(active ? Paper.inkPrimary : Paper.inkSecondary)
                ZStack {
                    Color.clear.frame(height: 2)
                    if active {
                        Rectangle()
                            .fill(Paper.inkPrimary)
                            .frame(height: 2)
                            .matchedGeometryEffect(id: "stone-settings-tab-underline", in: tabNamespace)
                    }
                }
            }
            .padding(.horizontal, 1)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .pointerStyle(.link)
        .accessibilityLabel(Self.tabTitle(tab))
        .accessibilityAddTraits(active ? [.isSelected] : [])
    }

    private static func tabTitle(_ tab: SettingsTab) -> String {
        switch tab {
        case .general: "General"
        case .appearance: "Appearance"
        case .models: "Models"
        case .apps: "Apps"
        case .computers: "Computers"
        }
    }

    @ViewBuilder
    private var tabContent: some View {
        switch store.activeSettingsTab {
        case .general: generalTab
        case .appearance: appearanceTab
        case .models: modelsTab
        case .apps: appsTab
        case .computers: computersTab
        }
    }

    // MARK: Shared pieces

    private func section<Content: View>(
        _ title: String, @ViewBuilder content: () -> Content
    ) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            sectionTitle(title)
            card(content)
        }
    }

    private func sectionTitle(_ title: String) -> some View {
        Text(title)
            .font(Paper.Typography.captionMedium)
            .foregroundStyle(Paper.inkMuted)
            .accessibilityAddTraits(.isHeader)
    }

    private func card<Content: View>(@ViewBuilder _ content: () -> Content) -> some View {
        VStack(spacing: 0) {
            StoneRowDivider()
            content()
            StoneRowDivider()
        }
    }

    private func settingsRow<Control: View>(
        _ title: String, subtitle: String? = nil, @ViewBuilder control: () -> Control
    ) -> some View {
        HStack(alignment: .center, spacing: 12) {
            VStack(alignment: .leading, spacing: 2) {
                Text(title)
                    .font(Paper.Typography.label)
                    .foregroundStyle(Paper.inkPrimary)
                if let subtitle {
                    Text(subtitle)
                        .font(Paper.Typography.caption)
                        .foregroundStyle(Paper.inkSecondary)
                        .fixedSize(horizontal: false, vertical: true)
                }
            }
            Spacer(minLength: 12)
            control()
        }
        .padding(.horizontal, 2)
        .padding(.vertical, 11)
        .frame(minHeight: 46)
    }

    private func valueText(_ text: String) -> some View {
        Text(text)
            .font(Paper.Typography.callout)
            .foregroundStyle(Paper.inkSecondary)
            .lineLimit(1)
            .truncationMode(.middle)
    }

    private func emptyRow(_ text: String) -> some View {
        Text(text)
            .font(Paper.Typography.callout)
            .foregroundStyle(Paper.inkMuted)
            .padding(.horizontal, 2)
            .padding(.vertical, 12)
            .frame(maxWidth: .infinity, alignment: .leading)
    }

    @ViewBuilder
    private var onboardingBanner: some View {
        if let error = onboarding.error, !error.isEmpty {
            StatusStrip(text: error, isError: true) { onboarding.clearBanner() }
        } else if let feedback = onboarding.feedback, !feedback.isEmpty {
            StatusStrip(text: feedback, isError: false) { onboarding.clearBanner() }
        }
    }

    // MARK: Bindings

    private func synced<T>(_ keyPath: ReferenceWritableKeyPath<AppearanceSettings, T>) -> Binding<T> {
        Binding(
            get: { appearance[keyPath: keyPath] },
            set: { value in
                appearance[keyPath: keyPath] = value
                Task { await store.syncSettings() }
            })
    }

    private var approvalModeBinding: Binding<String> {
        Binding(
            get: { store.approvalMode.lowercased() },
            set: { mode in
                store.approvalMode = mode.lowercased()
                Task { await store.syncSettings() }
            })
    }

    private var petBinding: Binding<Bool> {
        Binding(
            get: { petVisible },
            set: { _ in onTogglePet?() })
    }

    // MARK: General

    private var generalTab: some View {
        VStack(alignment: .leading, spacing: 22) {
            section("Server") {
                settingsRow("Bud runs on") {
                    valueText(runsOnLabel)
                }
                StoneRowDivider()
                settingsRow(
                    "Server connection",
                    subtitle: "Connect this Mac app to a self-hosted or remote Bud server"
                ) {
                    Button("Connect to a server…") {
                        model.presentServerSheet(settings: BudSettings.load())
                    }
                    .buttonStyle(StoneSecondaryButtonStyle())
                    .accessibilityLabel("Connect to a server")
                    .help("Edit the server URL and data folder")
                }
                StoneRowDivider()
                settingsRow("Approval default") {
                    StoneSegmentedControl(options: ["auto", "strict"], selection: approvalModeBinding) { mode in
                        mode == "strict" ? "Strict" : "Auto"
                    }
                }
            }

            section("Audio & companion") {
                settingsRow("Sounds", subtitle: "Subtle chimes for sending messages and voice dictation") {
                    StoneSwitch(isOn: synced(\.soundsEnabled), label: "Sounds")
                }
                StoneRowDivider()
                settingsRow("Desktop pet", subtitle: "Floating companion on your desktop") {
                    StoneSwitch(isOn: petBinding, label: "Desktop pet")
                }
            }

            section("Memory") {
                settingsRow("About You", subtitle: "Cited facts, people notes, and retractions") {
                    Button("Open About You") {
                        store.openInspector(.aboutYou, reduceMotion: reduceMotion)
                    }
                    .buttonStyle(.link)
                    .foregroundStyle(Paper.accent)
                    .pointerStyle(.link)
                    .font(Paper.Typography.callout)
                    .accessibilityLabel("Open About You")
                }
            }
        }
    }

    private var runsOnLabel: String {
        let settings = BudSettings.load()
        guard let host = URL(string: settings.url)?.host(), !host.isEmpty else {
            return settings.url.isEmpty ? "This Mac" : settings.url
        }
        if ["127.0.0.1", "localhost", "::1"].contains(host) { return "This Mac" }
        return host
    }

    // MARK: Appearance

    private var appearanceTab: some View {
        VStack(alignment: .leading, spacing: 22) {
            section("Display") {
                settingsRow("Theme") {
                    StoneSegmentedControl(
                        options: BudThemePreset.allCases, selection: synced(\.theme), label: Self.themeTitle)
                }
                StoneRowDivider()
                settingsRow("Mode") {
                    StoneSegmentedControl(
                        options: AppearanceMode.allCases, selection: synced(\.mode), label: Self.modeTitle)
                }
                StoneRowDivider()
                settingsRow("Font") {
                    StoneSegmentedControl(
                        options: FontChoice.allCases, selection: synced(\.fontFamily), label: Self.fontTitle)
                }
            }

            section("Surface texture") {
                settingsRow("Strength") {
                    StoneSegmentedControl(
                        options: TextureStrength.allCases, selection: synced(\.textureStrength),
                        label: Self.strengthTitle)
                }
                StoneRowDivider()
                settingsRow("Tint window chrome") {
                    StoneSwitch(isOn: synced(\.tintWindowChrome), label: "Tint window chrome")
                }
                StoneRowDivider()
                presetGrid
            }
        }
    }

    private static func themeTitle(_ theme: BudThemePreset) -> String {
        switch theme {
        case .stone: "Stone"
        case .studio: "Studio"
        case .paper: "Paper"
        }
    }

    private static func modeTitle(_ mode: AppearanceMode) -> String {
        switch mode {
        case .system: "System"
        case .light: "Light"
        case .dark: "Dark"
        }
    }

    private static func fontTitle(_ font: FontChoice) -> String {
        switch font {
        case .sfPro: "SF Pro"
        case .inter: "Inter"
        case .editorial: "Editorial"
        }
    }

    private static func strengthTitle(_ strength: TextureStrength) -> String {
        switch strength {
        case .off: "Off"
        case .subtle: "Subtle"
        case .medium: "Medium"
        }
    }

    private static let texturePresets: [StoneSettingsPresetCard] = [
        .init(preset: .cedarSmoke, number: "01", title: "Cedar Smoke"),
        .init(preset: .warmLinen, number: "02", title: "Warm Linen"),
        .init(preset: .fogPaper, number: "03", title: "Fog Paper"),
        .init(preset: .basaltWash, number: "04", title: "Basalt Wash"),
    ]

    private var presetGrid: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text("Preset")
                .font(Paper.Typography.label)
                .foregroundStyle(Paper.inkPrimary)
            HStack(spacing: 8) {
                ForEach(Self.texturePresets) { item in
                    presetCard(item)
                }
            }
            .animation(reduceMotion ? nil : .easeOut(duration: 0.14), value: appearance.texturePreset)
        }
        .padding(.horizontal, 2)
        .padding(.vertical, 11)
    }

    private func presetCard(_ item: StoneSettingsPresetCard) -> some View {
        let selected = appearance.texturePreset == item.preset
        let shape = RoundedRectangle(cornerRadius: Paper.radiusMD, style: .continuous)
        return Button {
            appearance.texturePreset = item.preset
            Task { await store.syncSettings() }
        } label: {
            VStack(alignment: .leading, spacing: 7) {
                Text(item.number)
                    .font(Paper.Typography.ledgerMeta)
                    .foregroundStyle(Paper.inkMuted)
                Text(item.title)
                    .font(Paper.Typography.captionMedium)
                    .foregroundStyle(Paper.inkPrimary)
                    .lineLimit(1)
                    .minimumScaleFactor(0.7)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.horizontal, 10)
            .padding(.vertical, 11)
            .background(Paper.canvas, in: shape)
            .overlay(
                shape.strokeBorder(
                    selected ? Paper.inkPrimary : Paper.borderSubtle,
                    lineWidth: selected ? 1.5 : 0.5)
            )
        }
        .buttonStyle(PaperHit(shape: shape, fill: .clear))
        .accessibilityLabel(item.title)
        .accessibilityAddTraits(selected ? [.isSelected] : [])
    }

    // MARK: Models

    private var modelsTab: some View {
        VStack(alignment: .leading, spacing: 22) {
            onboardingBanner
            section("Default") {
                settingsRow("Default model", subtitle: store.defaultModel ?? "Automatic") {
                    defaultModelMenu
                }
            }

            section("Account") {
                chatGPTRow
            }

            section("API keys") {
                keyRows(
                    onboarding.status.modelKeys,
                    loadingText: "Loading providers…",
                    emptyText: "No providers available.")
            }
        }
    }

    private var defaultModelMenu: some View {
        Menu {
            Button {
                Task { await store.selectDefaultModel(nil) }
            } label: {
                if store.defaultModel == nil {
                    Label("Automatic", systemImage: "checkmark")
                } else {
                    Text("Automatic")
                }
            }
            ForEach(store.models) { option in
                Button {
                    Task { await store.selectDefaultModel(option.id) }
                } label: {
                    if option.id == store.defaultModel {
                        Label(option.id, systemImage: "checkmark")
                    } else {
                        Text(option.id)
                    }
                }
            }
        } label: {
            HStack(spacing: 6) {
                Text(store.defaultModel ?? "Automatic")
                    .lineLimit(1)
                    .truncationMode(.middle)
                Image(systemName: "chevron.up.chevron.down")
                    .font(.system(size: 9, weight: .semibold))
                    .foregroundStyle(Paper.inkMuted)
            }
            .font(Paper.Typography.callout)
            .foregroundStyle(Paper.inkPrimary)
            .padding(.leading, 10)
            .padding(.trailing, 9)
            .frame(height: 28)
        }
        .buttonStyle(
            PaperHit(shape: RoundedRectangle(cornerRadius: Paper.radiusSM, style: .continuous), fill: Paper.fillSubtle))
        .accessibilityLabel("Default model")
        .help("Choose the model bud uses by default")
    }

    private var chatGPTRow: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 8) {
                Text("ChatGPT")
                    .font(Paper.Typography.label)
                    .foregroundStyle(Paper.inkPrimary)
                chatGPTBadge
                Spacer(minLength: 12)
                if onboarding.busyChatGPT {
                    ProgressView()
                        .controlSize(.small)
                }
            }
            chatGPTDetail
            chatGPTActions
        }
        .padding(.horizontal, 2)
        .padding(.vertical, 11)
    }

    private var chatGPTBadge: some View {
        let chatgpt = onboarding.status.chatgpt
        let text = chatgpt.connected
            ? "Connected"
            : (chatgpt.status == "waiting" ? "Signing in…" : "Not connected")
        return StoneBadge(
            text,
            ink: chatgpt.connected ? Paper.approveInk : Paper.inkSecondary,
            fill: chatgpt.connected ? Paper.approveFill : Paper.fillSubtle)
    }

    @ViewBuilder
    private var chatGPTDetail: some View {
        let chatgpt = onboarding.status.chatgpt
        if let error = chatgpt.error, !error.isEmpty {
            Text(error)
                .font(Paper.Typography.caption)
                .foregroundStyle(Paper.errorInk)
                .fixedSize(horizontal: false, vertical: true)
        } else if let model = chatgpt.selectedModel, !model.isEmpty {
            let prefix = "openai-chatgpt:"
            let name = model.hasPrefix(prefix) ? String(model.dropFirst(prefix.count)) : model
            Text(name)
                .font(Paper.Typography.caption)
                .foregroundStyle(Paper.inkSecondary)
        }
    }

    private var chatGPTActions: some View {
        let chatgpt = onboarding.status.chatgpt
        return HStack(spacing: 8) {
            if chatgpt.status == "waiting" {
                Button("Open sign-in page") {
                    onboarding.openPendingChatGPTURL()
                }
                .buttonStyle(StoneSecondaryButtonStyle())
                .disabled(chatgpt.url == nil)
                Button("Cancel") {
                    Task { await onboarding.cancelChatGPTLogin() }
                }
                .buttonStyle(StoneQuietButtonStyle())
                .disabled(onboarding.busyChatGPT)
            } else if chatgpt.connected {
                Button("Sign out") {
                    Task { await onboarding.logoutChatGPT() }
                }
                .buttonStyle(StoneSecondaryButtonStyle())
                .disabled(onboarding.busyChatGPT)
            } else {
                Button("Sign in") {
                    Task { await onboarding.startChatGPTLogin() }
                }
                .buttonStyle(StonePrimaryButtonStyle())
                .disabled(onboarding.busyChatGPT)
            }
        }
    }

    @ViewBuilder
    private func keyRows(_ keys: [ManagedKeyStatus], loadingText: String, emptyText: String) -> some View {
        if keys.isEmpty {
            emptyRow(onboarding.loading ? loadingText : emptyText)
        } else {
            ForEach(Array(keys.enumerated()), id: \.element.id) { index, key in
                if index > 0 { StoneRowDivider() }
                StoneSettingsKeyRow(key: key, onboarding: onboarding, model: model)
            }
        }
    }

    // MARK: Apps

    private var appsTab: some View {
        VStack(alignment: .leading, spacing: 22) {
            onboardingBanner
            VStack(alignment: .leading, spacing: 8) {
                HStack(spacing: 8) {
                    sectionTitle("Connected accounts")
                    Spacer(minLength: 12)
                    Button {
                        Task { await store.refreshConnections() }
                    } label: {
                        Image(systemName: "arrow.clockwise")
                            .font(.system(size: 11, weight: .medium))
                            .foregroundStyle(Paper.inkSecondary)
                    }
                    .buttonStyle(IconButton(size: 22))
                    .disabled(store.isLoadingConnections)
                    .accessibilityLabel("Refresh accounts")
                    .help("Refresh accounts")
                }
                accountSearchField
                card {
                    connectionRows
                }
            }

            section("Provider API keys") {
                keyRows(
                    onboarding.status.integrationKeys,
                    loadingText: "Loading integrations…",
                    emptyText: "None available.")
            }
        }
    }

    private var accountSearchField: some View {
        HStack(spacing: 7) {
            Image(systemName: "magnifyingglass")
                .font(.system(size: 11))
                .foregroundStyle(Paper.placeholder)
                .accessibilityHidden(true)
            TextField("Search accounts", text: $model.accountSearch)
                .textFieldStyle(.plain)
                .font(Paper.Typography.callout)
                .foregroundStyle(Paper.inkPrimary)
                .accessibilityLabel("Search accounts")
            if !model.accountSearch.isEmpty {
                Button {
                    model.accountSearch = ""
                } label: {
                    Image(systemName: "xmark.circle.fill")
                        .font(.system(size: 11))
                        .foregroundStyle(Paper.inkMuted)
                }
                .buttonStyle(PaperHit(shape: Circle(), fill: .clear))
                .accessibilityLabel("Clear search")
            }
        }
        .padding(.horizontal, 10)
        .padding(.vertical, 7)
        .background(Paper.canvas, in: RoundedRectangle(cornerRadius: Paper.radiusSM, style: .continuous))
        .overlay(
            RoundedRectangle(cornerRadius: Paper.radiusSM, style: .continuous)
                .strokeBorder(Paper.borderSubtle, lineWidth: 0.5))
    }

    private var filteredConnections: [ConnectedAppItem] {
        let query = model.accountSearch.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !query.isEmpty else { return store.connections }
        return store.connections.filter { $0.toolkit.localizedCaseInsensitiveContains(query) }
    }

    @ViewBuilder
    private var connectionRows: some View {
        if store.connections.isEmpty {
            emptyRow(store.isLoadingConnections ? "Loading accounts…" : "No connected accounts yet.")
        } else if filteredConnections.isEmpty {
            emptyRow("No accounts match “\(model.accountSearch.trimmingCharacters(in: .whitespacesAndNewlines))”.")
        } else {
            ForEach(Array(filteredConnections.enumerated()), id: \.element.id) { index, item in
                if index > 0 { StoneRowDivider() }
                StoneSettingsConnectionRow(item: item) {
                    Task { await store.connectApp(toolkit: item.toolkit) }
                }
            }
        }
    }

    // MARK: Computers

    private var computersTab: some View {
        VStack(alignment: .leading, spacing: 22) {
            section("Connected machines") {
                machineRows
            }

            section("Pair a browser") {
                pairingCard
            }

            section("Advanced") {
                advancedRow("Server address", value: serverAddress, copyID: "server-address")
                StoneRowDivider()
                advancedRow("Data folder", value: dataFolderPath, copyID: "data-folder")
            }
        }
    }

    @ViewBuilder
    private var machineRows: some View {
        if let machines = store.computers?.machines, !machines.isEmpty {
            ForEach(Array(machines.enumerated()), id: \.element.id) { index, machine in
                if index > 0 { StoneRowDivider() }
                StoneSettingsMachineRow(machine: machine)
            }
        } else {
            emptyRow(store.isLoadingComputers ? "Loading machines…" : "No machines connected yet.")
        }
    }

    private var pairingCard: some View {
        VStack(alignment: .leading, spacing: 14) {
            HStack(alignment: .firstTextBaseline, spacing: 10) {
                VStack(alignment: .leading, spacing: 3) {
                    Text("Pairing code")
                        .font(Paper.Typography.label)
                        .foregroundStyle(Paper.inkPrimary)
                    Text("Enter this code in the browser extension to pair it.")
                        .font(Paper.Typography.caption)
                        .foregroundStyle(Paper.inkSecondary)
                        .fixedSize(horizontal: false, vertical: true)
                }
                Spacer(minLength: 12)
                if let code = store.computers?.pairingCode {
                    Button(model.copiedField == "pairing" ? "Copied" : "Copy") {
                        copyToPasteboard(code, id: "pairing")
                    }
                    .buttonStyle(StoneSecondaryButtonStyle())
                    .accessibilityLabel("Copy pairing code")
                }
            }

            pairingCodeDisplay

            HStack(spacing: 8) {
                Button("Get a new code") {
                    Task { await store.rotatePairingCode() }
                }
                .buttonStyle(StoneSecondaryButtonStyle())
                .disabled(store.isLoadingComputers)
                if store.isLoadingComputers {
                    ProgressView()
                        .controlSize(.small)
                }
                Spacer(minLength: 0)
            }
        }
        .padding(.horizontal, 2)
        .padding(.vertical, 12)
    }

    @ViewBuilder
    private var pairingCodeDisplay: some View {
        if let code = store.computers?.pairingCode {
            Text(code)
                .font(Fonts.mono(size: 24, bold: true, tabularDigits: true))
                .foregroundStyle(Paper.inkPrimary)
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.horizontal, 12)
                .padding(.vertical, 10)
                .background(Paper.recessed, in: RoundedRectangle(cornerRadius: Paper.radiusSM, style: .continuous))
                .overlay(
                    RoundedRectangle(cornerRadius: Paper.radiusSM, style: .continuous)
                        .strokeBorder(Paper.borderSubtle, lineWidth: 0.5))
                .accessibilityLabel("Pairing code")
        } else if store.isLoadingComputers {
            HStack(spacing: 8) {
                ProgressView()
                    .controlSize(.small)
                Text("Loading pairing code…")
                    .font(Paper.Typography.callout)
                    .foregroundStyle(Paper.inkMuted)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        } else {
            Text("No pairing code available.")
                .font(Paper.Typography.callout)
                .foregroundStyle(Paper.inkMuted)
                .frame(maxWidth: .infinity, alignment: .leading)
        }
    }

    private var serverAddress: String {
        BudSettings.load().url
    }

    private var dataFolderPath: String {
        let settings = BudSettings.load()
        return settings.home.isEmpty
            ? BudConnection.resolvedHomeURL(home: settings.home).path
            : settings.home
    }

    private func advancedRow(_ title: String, value: String, copyID: String) -> some View {
        HStack(spacing: 10) {
            Text(title)
                .font(Paper.Typography.label)
                .foregroundStyle(Paper.inkPrimary)
            Spacer(minLength: 12)
            Text(value)
                .font(Paper.Typography.callout)
                .foregroundStyle(Paper.inkSecondary)
                .lineLimit(1)
                .truncationMode(.middle)
            copyIconButton(value, id: copyID, label: "Copy \(title)")
        }
        .padding(.horizontal, 2)
        .padding(.vertical, 11)
    }

    private func copyIconButton(_ value: String, id: String, label: String) -> some View {
        let copied = model.copiedField == id
        return Button {
            copyToPasteboard(value, id: id)
        } label: {
            Image(systemName: copied ? "checkmark" : "doc.on.doc")
                .font(.system(size: 11, weight: .medium))
        }
        .buttonStyle(IconButton(size: 22))
        .accessibilityLabel(copied ? "Copied" : label)
        .help(label)
    }

    private func copyToPasteboard(_ value: String, id: String) {
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(value, forType: .string)
        model.markCopied(id)
    }
}

/// View-local Settings state: the server-connection sheet and its drafts, the account search,
/// the expanded API-key row, and transient copy feedback.
@MainActor
private final class StoneSettingsModel: ObservableObject {
    @Published var showsServerSheet = false
    @Published var serverURL = ""
    @Published var serverHome = ""
    @Published var accountSearch = ""
    @Published var expandedKey: String?
    @Published var copiedField: String?

    private var clearCopiedTask: Task<Void, Never>?

    func presentServerSheet(settings: BudSettings) {
        serverURL = settings.url
        serverHome = settings.home
        showsServerSheet = true
    }

    func markCopied(_ id: String) {
        copiedField = id
        clearCopiedTask?.cancel()
        clearCopiedTask = Task { [weak self] in
            try? await Task.sleep(for: .seconds(1.6))
            guard let self, !Task.isCancelled, self.copiedField == id else { return }
            self.copiedField = nil
        }
    }
}

/// One of the four texture presets shown as a card.
private struct StoneSettingsPresetCard: Identifiable {
    let preset: TexturePreset
    let number: String
    let title: String
    var id: TexturePreset { preset }
}

/// The sheet behind "Connect to a server…": edits the server URL and data folder, saves them to
/// `BudSettings`, and reconnects through `companion.start()`.
private struct StoneSettingsServerSheet: View {
    @ObservedObject var model: StoneSettingsModel
    let companion: Companion
    @Environment(\.dismiss) private var dismiss
    @FocusState private var urlFocused: Bool
    @FocusState private var folderFocused: Bool

    private var canSave: Bool {
        !model.serverURL.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
    }

    var body: some View {
        let _ = AppearanceSettings.shared.revision
        VStack(alignment: .leading, spacing: 16) {
            VStack(alignment: .leading, spacing: 4) {
                Text("Server connection")
                    .font(Paper.Typography.h2)
                    .tracking(Paper.Typography.h2Tracking)
                    .foregroundStyle(Paper.inkPrimary)
                Text("Connect this Mac app to a self-hosted or remote Bud server.")
                    .font(Paper.Typography.callout)
                    .foregroundStyle(Paper.inkSecondary)
                    .fixedSize(horizontal: false, vertical: true)
            }

            VStack(spacing: 0) {
                VStack(alignment: .leading, spacing: 6) {
                    Text("Server URL")
                        .font(Paper.Typography.label)
                        .foregroundStyle(Paper.inkPrimary)
                    PaperFieldBox(focused: urlFocused) {
                        TextField(BudSettings.defaultURL, text: $model.serverURL)
                            .focused($urlFocused)
                            .onSubmit { save() }
                    }
                }
                .padding(14)

                StoneRowDivider()

                VStack(alignment: .leading, spacing: 6) {
                    Text("Data folder")
                        .font(Paper.Typography.label)
                        .foregroundStyle(Paper.inkPrimary)
                    PaperFieldBox(focused: folderFocused) {
                        TextField("/path/to/bud", text: $model.serverHome)
                            .focused($folderFocused)
                            .onSubmit { save() }
                    }
                }
                .padding(14)
            }
            .surface(
                RoundedRectangle(cornerRadius: Paper.radiusLG, style: .continuous),
                lift: 1, fill: Paper.elevated, border: Paper.borderStrong, borderWidth: 0.5)

            HStack(spacing: 10) {
                Button("Cancel") { dismiss() }
                    .buttonStyle(StoneQuietButtonStyle())
                Spacer(minLength: 8)
                Button("Save and reconnect") { save() }
                    .buttonStyle(StonePrimaryButtonStyle())
                    .disabled(!canSave)
            }
        }
        .padding(20)
        .frame(width: 440)
        .background(Paper.canvas)
        .stoneAppearance()
    }

    private func save() {
        guard canSave else { return }
        var settings = BudSettings.load()
        settings.url = model.serverURL.trimmingCharacters(in: .whitespacesAndNewlines)
        settings.home = model.serverHome.trimmingCharacters(in: .whitespacesAndNewlines)
        settings.save()
        dismiss()
        companion.start()
    }
}

/// One managed API key: a configured indicator, a "+" (unset) or "..." (configured) button that
/// expands an inline SecureField with Save and Remove, wired to `OnboardingStore`.
private struct StoneSettingsKeyRow: View {
    let key: ManagedKeyStatus
    let onboarding: OnboardingStore
    @ObservedObject var model: StoneSettingsModel
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @FocusState private var focused: Bool

    private var expanded: Bool { model.expandedKey == key.envName }
    private var busy: Bool { onboarding.savingKey == key.envName }
    private var hasDraft: Bool {
        !(onboarding.keyDrafts[key.envName] ?? "").trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
    }

    private var draftBinding: Binding<String> {
        Binding(
            get: { onboarding.keyDrafts[key.envName] ?? "" },
            set: { onboarding.keyDrafts[key.envName] = $0 })
    }

    var body: some View {
        let _ = AppearanceSettings.shared.revision
        VStack(alignment: .leading, spacing: 12) {
            HStack(spacing: 10) {
                Circle()
                    .fill(key.configured ? Paper.approveInk : Paper.inkFaint)
                    .frame(width: 6, height: 6)
                    .accessibilityHidden(true)
                VStack(alignment: .leading, spacing: 2) {
                    Text(key.label)
                        .font(Paper.Typography.label)
                        .foregroundStyle(Paper.inkPrimary)
                    if !key.description.isEmpty {
                        Text(key.description)
                            .font(Paper.Typography.caption)
                            .foregroundStyle(Paper.inkSecondary)
                            .fixedSize(horizontal: false, vertical: true)
                    }
                }
                Spacer(minLength: 12)
                Button {
                    withAnimation(reduceMotion ? nil : .easeOut(duration: 0.14)) {
                        model.expandedKey = expanded ? nil : key.envName
                    }
                } label: {
                    Image(systemName: key.configured ? "ellipsis" : "plus")
                        .font(.system(size: 11, weight: .semibold))
                        .foregroundStyle(Paper.inkSecondary)
                        .frame(width: 26, height: 26)
                }
                .buttonStyle(PaperHit(shape: Circle(), fill: Paper.fillSubtle))
                .accessibilityLabel(expanded ? "Hide \(key.label) key" : "Manage \(key.label) key")
            }

            if expanded {
                HStack(spacing: 8) {
                    PaperFieldBox(focused: focused) {
                        SecureField(key.configured ? "Paste new key" : "API key", text: draftBinding)
                            .focused($focused)
                            .onSubmit { save() }
                    }
                    if busy {
                        ProgressView()
                            .controlSize(.small)
                    }
                    Button("Save") { save() }
                        .buttonStyle(StoneButtonStyle(kind: hasDraft ? .primary : .secondary))
                        .disabled(!hasDraft || busy)
                    if key.configured {
                        Button("Remove") {
                            Task { await onboarding.removeKey(key.envName) }
                        }
                        .buttonStyle(StoneQuietButtonStyle())
                        .disabled(busy)
                    }
                }
                .transition(
                    reduceMotion
                        ? .opacity
                        : .opacity.combined(with: .scale(scale: 0.985, anchor: .top)))
            }
        }
        .padding(.horizontal, 2)
        .padding(.vertical, 11)
    }

    private func save() {
        guard hasDraft, !busy else { return }
        Task { await onboarding.saveKey(key.envName) }
    }
}

/// One connected account from `RedesignStore.connections`, with a "+" / "..." button that calls
/// `RedesignStore.connectApp(toolkit:)`.
private struct StoneSettingsConnectionRow: View {
    let item: ConnectedAppItem
    let onConnect: () -> Void

    private var displayName: String {
        item.toolkit.replacingOccurrences(of: "-", with: " ").capitalized
    }

    private var statusText: String {
        if item.connected { return "Connected" }
        let status = item.status.trimmingCharacters(in: .whitespacesAndNewlines)
        return status.isEmpty ? "Not connected" : status.capitalized
    }

    var body: some View {
        let _ = AppearanceSettings.shared.revision
        HStack(spacing: 10) {
            Image(systemName: "app.dashed")
                .font(.system(size: 12, weight: .medium))
                .foregroundStyle(Paper.inkSecondary)
                .frame(width: 26, height: 26)
                .background(Paper.fillSubtle, in: Circle())
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 2) {
                Text(displayName)
                    .font(Paper.Typography.label)
                    .foregroundStyle(Paper.inkPrimary)
                Text(statusText)
                    .font(Paper.Typography.caption)
                    .foregroundStyle(item.connected ? Paper.inkSecondary : Paper.inkMuted)
            }
            Spacer(minLength: 12)
            Circle()
                .fill(item.connected ? Paper.approveInk : Paper.inkFaint)
                .frame(width: 6, height: 6)
                .accessibilityHidden(true)
            Button(action: onConnect) {
                Image(systemName: item.connected ? "ellipsis" : "plus")
                    .font(.system(size: 11, weight: .semibold))
                    .foregroundStyle(Paper.inkSecondary)
                    .frame(width: 26, height: 26)
            }
            .buttonStyle(PaperHit(shape: Circle(), fill: Paper.fillSubtle))
            .accessibilityLabel(item.connected ? "Reconnect \(displayName)" : "Connect \(displayName)")
            .help(item.connected ? "Reconnect \(displayName)" : "Connect \(displayName)")
        }
        .padding(.horizontal, 2)
        .padding(.vertical, 10)
    }
}

/// One machine from `RedesignStore.computers`, with a live connected indicator.
private struct StoneSettingsMachineRow: View {
    let machine: ComputersSnapshot.Machine

    private static func symbol(for kind: String) -> String {
        let lower = kind.lowercased()
        if lower.contains("browser") || lower.contains("web") { return "globe" }
        if lower.contains("iphone") || lower.contains("phone") { return "iphone" }
        if lower.contains("ipad") || lower.contains("tablet") { return "ipad" }
        if lower.contains("mac") { return "laptopcomputer" }
        return "desktopcomputer"
    }

    var body: some View {
        let _ = AppearanceSettings.shared.revision
        HStack(spacing: 10) {
            Image(systemName: Self.symbol(for: machine.kind))
                .font(.system(size: 12, weight: .medium))
                .foregroundStyle(Paper.inkSecondary)
                .frame(width: 26, height: 26)
                .background(Paper.fillSubtle, in: Circle())
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 2) {
                Text(machine.name)
                    .font(Paper.Typography.label)
                    .foregroundStyle(Paper.inkPrimary)
                if !machine.subtitle.isEmpty {
                    Text(machine.subtitle)
                        .font(Paper.Typography.caption)
                        .foregroundStyle(Paper.inkSecondary)
                }
            }
            Spacer(minLength: 12)
            Circle()
                .fill(machine.connected ? Paper.approveInk : Paper.inkFaint)
                .frame(width: 6, height: 6)
                .accessibilityHidden(true)
            Text(machine.connected ? "Connected" : "Offline")
                .font(Paper.Typography.caption)
                .foregroundStyle(Paper.inkSecondary)
        }
        .padding(.horizontal, 2)
        .padding(.vertical, 10)
    }
}
