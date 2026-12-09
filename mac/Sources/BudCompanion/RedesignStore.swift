import AppKit
import SwiftUI
import os

enum AppSection: String, CaseIterable, Identifiable {
    case home, chat, routines, settings
    var id: String { rawValue }
}

enum SettingsTab: String, CaseIterable, Identifiable {
    case general, appearance, models, apps, computers
    var id: String { rawValue }
}

enum DockedInspector: Equatable {
    case none, calendar, aboutYou, activity(String), browser, routine(String)
    case citation(String), attachment(String)
}

enum BudThemePreset: String, CaseIterable, Identifiable, Codable, Sendable {
    case stone, studio, paper
    var id: String { rawValue }
}

enum AppearanceMode: String, CaseIterable, Identifiable, Codable {
    case system, light, dark
    var id: String { rawValue }
}

enum FontChoice: String, CaseIterable, Identifiable, Codable, Sendable {
    case sfPro, inter, editorial
    var id: String { rawValue }
}

enum TextureStrength: String, CaseIterable, Identifiable, Codable {
    case off, subtle, medium
    var id: String { rawValue }
}

enum TexturePreset: String, CaseIterable, Identifiable, Codable {
    case cedarSmoke, warmLinen, fogPaper, basaltWash
    var id: String { rawValue }
}

@MainActor @Observable
final class AppearanceSettings {
    static let shared = AppearanceSettings()
    private nonisolated static let palette = OSAllocatedUnfairLock(
        initialState: (theme: BudThemePreset.stone, font: FontChoice.inter))
    nonisolated static var activeTheme: BudThemePreset { palette.withLock { $0.theme } }
    nonisolated static var activeFontFamily: FontChoice { palette.withLock { $0.font } }

    private let defaults: UserDefaults
    private(set) var revision = 0
    var theme: BudThemePreset { didSet { persist(theme.rawValue, "theme") } }
    var mode: AppearanceMode { didSet { persist(mode.rawValue, "mode") } }
    var fontFamily: FontChoice { didSet { persist(fontFamily.rawValue, "fontFamily") } }
    var textureStrength: TextureStrength { didSet { persist(textureStrength.rawValue, "textureStrength") } }
    var texturePreset: TexturePreset { didSet { persist(texturePreset.rawValue, "texturePreset") } }
    var tintWindowChrome: Bool { didSet { persist(tintWindowChrome, "tintWindowChrome") } }
    var soundsEnabled: Bool { didSet { persist(soundsEnabled, "soundsEnabled") } }
    var showPet: Bool { didSet { persist(showPet, "showPet") } }

    init(defaults: UserDefaults = .standard) {
        self.defaults = defaults
        func read<T: RawRepresentable>(_ key: String, _ fallback: T) -> T where T.RawValue == String {
            guard let value = defaults.string(forKey: "stone." + key) else { return fallback }
            return T(rawValue: value) ?? fallback
        }
        theme = read("theme", .stone)
        mode = read("mode", .system)
        fontFamily = read("fontFamily", .inter)
        textureStrength = read("textureStrength", .subtle)
        texturePreset = read("texturePreset", .cedarSmoke)
        tintWindowChrome = defaults.object(forKey: "stone.tintWindowChrome") as? Bool ?? true
        soundsEnabled = defaults.object(forKey: "stone.soundsEnabled") as? Bool ?? true
        showPet = defaults.object(forKey: "stone.showPet") as? Bool ?? true
        updatePalette()
    }

    var preferredColorScheme: ColorScheme? {
        switch mode {
        case .system: nil
        case .light: .light
        case .dark: .dark
        }
    }

    private func persist(_ value: Any, _ key: String) {
        defaults.set(value, forKey: "stone." + key)
        updatePalette()
        revision += 1
    }

    private func updatePalette() {
        let values = (theme: theme, font: fontFamily)
        Self.palette.withLock { $0 = values }
    }

    fileprivate func apply(_ settings: SettingsResponse) {
        if let value = settings.appearance?.theme, value != theme { theme = value }
        if let value = settings.appearance?.mode, value != mode { mode = value }
        if let value = settings.appearance?.fontFamily, value != fontFamily { fontFamily = value }
        if let value = settings.appearance?.textureStrength, value != textureStrength { textureStrength = value }
        if let value = settings.appearance?.texturePreset, value != texturePreset { texturePreset = value }
        if let value = settings.appearance?.tintWindowChrome, value != tintWindowChrome { tintWindowChrome = value }
        if let value = settings.appearance?.showPet, value != showPet { showPet = value }
        if let value = settings.soundsEnabled, value != soundsEnabled { soundsEnabled = value }
    }

    fileprivate var payload: [String: Any] {
        [
            "theme": theme.rawValue, "mode": mode.rawValue,
            "font_family": fontFamily.rawValue, "texture_strength": textureStrength.rawValue,
            "texture_preset": texturePreset.rawValue, "tint_window_chrome": tintWindowChrome,
            "show_pet": showPet,
        ]
    }
}

struct HomeSnapshot: Codable {
    let ownerName: String
    let greeting: String
    let nowISO: String
    let nextEvent: CalendarEventItem?
    let needsYou: [HomeAttentionItem]
    let suggested: [SuggestedPrompt]

    enum CodingKeys: String, CodingKey {
        case greeting, suggested
        case ownerName = "owner_name"
        case nowISO = "now_iso"
        case nextEvent = "next_event"
        case needsYou = "needs_you"
    }
}

struct HomeAttentionItem: Codable, Identifiable {
    let id: String
    let kind: String
    let title: String
    let subtitle: String?
    let icon: String
    let refID: String

    enum CodingKeys: String, CodingKey {
        case id, kind, title, subtitle, icon
        case refID = "ref_id"
    }
}

struct SuggestedPrompt: Codable, Identifiable {
    let id: String
    let title: String
    let prompt: String
}

struct MemoryItem: Codable, Identifiable {
    let id: String
    let title: String
    let body: String
    let source: String
    let updatedAt: String
    let status: String
    let scope: String
    let changelog: [MemoryChange]

    enum CodingKeys: String, CodingKey {
        case id, title, body, source, status, scope, changelog
        case updatedAt = "updated_at"
    }
}

struct MemoryChange: Codable {
    let at: String
    let action: String
    let detail: String
}

struct CalendarDayResponse: Codable {
    let date: String
    let calendarName: String
    let connected: Bool
    let events: [CalendarEventItem]
    let source: String?

    enum CodingKeys: String, CodingKey {
        case date, connected, events, source
        case calendarName = "calendar_name"
    }
}

struct CalendarEventItem: Codable, Identifiable {
    let id: String
    let title: String
    let startISO: String
    let endISO: String
    let calendar: String
    let location: String?

    enum CodingKeys: String, CodingKey {
        case id, title, calendar, location
        case startISO = "start_iso"
        case endISO = "end_iso"
    }
}

struct IntentSuggestion: Codable, Identifiable, Equatable {
    let id: String
    let kind: String
    let icon: String
    let label: String
    let detail: String
    let chipText: String
    let insertText: String

    enum CodingKeys: String, CodingKey {
        case id, kind, icon, label, detail
        case chipText = "chip_text"
        case insertText = "insert_text"
    }
}

struct IntentSuggestResponse: Codable {
    let query: String
    let slots: [String]
    let suggestions: [IntentSuggestion]
}

struct RoutineItem: Codable, Identifiable {
    let routineId: String
    var id: String { routineId }
    let feedId: String
    let title: String
    let skill: String
    let prompt: String
    let cron: String
    let timezone: String
    let status: String
    let pauseReason: String?
    let nextRunAt: String?
    let lastRunAt: String?
    let recentOccurrences: [Occurrence]

    struct Occurrence: Codable, Identifiable {
        let occurrenceId: String
        var id: String { occurrenceId }
        let scheduledFor: String
        let executionStatus: String
        let deliveryStatus: String
        let reportPath: String?

        enum CodingKeys: String, CodingKey {
            case occurrenceId = "occurrence_id"
            case scheduledFor = "scheduled_for"
            case executionStatus = "execution_status"
            case deliveryStatus = "delivery_status"
            case reportPath = "report_path"
        }
    }

    enum CodingKeys: String, CodingKey {
        case title, skill, prompt, cron, timezone, status
        case routineId = "routine_id"
        case feedId = "feed_id"
        case pauseReason = "pause_reason"
        case nextRunAt = "next_run_at"
        case lastRunAt = "last_run_at"
        case recentOccurrences = "recent_occurrences"
    }
}

struct ConnectedAppItem: Codable, Identifiable {
    let toolkit: String
    let status: String
    var id: String { toolkit }
    var connected: Bool { status.uppercased() == "ACTIVE" }
}

struct ModelOption: Codable, Identifiable {
    let id: String
    let tier: String
    let billing: String
    let configured: Bool
}

struct ComputersSnapshot: Codable {
    let machines: [Machine]
    let pairing: Pairing?
    let relayAddress: String
    let dataDir: String

    var pairingCode: String? { pairing?.code }
    var pairingExpiresIn: Int? { pairing?.expiresInSeconds }

    struct Machine: Codable, Identifiable {
        let id: String
        let name: String
        let subtitle: String
        let kind: String
        let connected: Bool
    }

    struct Pairing: Codable {
        let code: String
        let expiresInSeconds: Int

        enum CodingKeys: String, CodingKey {
            case code
            case expiresInSeconds = "expires_in_seconds"
        }
    }

    enum CodingKeys: String, CodingKey {
        case machines, pairing
        case relayAddress = "relay_address"
        case dataDir = "data_dir"
    }
}

struct ComposerChip: Identifiable, Equatable {
    var id = UUID().uuidString
    let icon: String
    let text: String
    let kind: String
}

private struct SettingsResponse: Decodable {
    let ownerName: String?
    let soundsEnabled: Bool?
    let defaultModel: String?
    let approvalMode: String?
    let appearance: Preferences?

    struct Preferences: Decodable {
        let theme: BudThemePreset?
        let mode: AppearanceMode?
        let fontFamily: FontChoice?
        let textureStrength: TextureStrength?
        let texturePreset: TexturePreset?
        let tintWindowChrome: Bool?
        let showPet: Bool?

        enum CodingKeys: String, CodingKey {
            case theme, mode
            case fontFamily = "font_family"
            case textureStrength = "texture_strength"
            case texturePreset = "texture_preset"
            case tintWindowChrome = "tint_window_chrome"
            case showPet = "show_pet"
        }
    }

    enum CodingKeys: String, CodingKey {
        case appearance
        case ownerName = "owner_name"
        case soundsEnabled = "sounds_enabled"
        case defaultModel = "default_model"
        case approvalMode = "approval_mode"
    }
}

@MainActor @Observable
final class RedesignStore {
    typealias RequestSender = @MainActor (
        _ method: String, _ path: String, _ json: [String: Any]?, _ query: [URLQueryItem]
    ) async throws -> Data

    static let shared = RedesignStore()

    var activeSection: AppSection = .home
    var activeSettingsTab: SettingsTab = .general
    var inspector: DockedInspector = .none
    var selectedAttentionID: String?
    private(set) var home: HomeSnapshot?
    private(set) var memoryItems: [MemoryItem] = []
    private(set) var calendarDay: CalendarDayResponse?
    var selectedCalendarDate = Date()
    private(set) var intentSuggestions: [IntentSuggestion] = []
    private(set) var intentSlots: [String] = []
    private(set) var routines: [RoutineItem] = []
    private(set) var connections: [ConnectedAppItem] = []
    private(set) var models: [ModelOption] = []
    private(set) var defaultModel: String?
    private(set) var computers: ComputersSnapshot?
    var ownerName = ""
    var approvalMode = "auto"
    private(set) var lastError: String?

    func clearError() {
        lastError = nil
    }

    private enum Resource: String {
        case home
        case memory, calendar, suggestions, routines, connections, models, settings, computers
    }

    private var pending: [Resource: UUID] = [:]
    var isLoadingHome: Bool { pending[.home] != nil }
    var isLoadingMemory: Bool { pending[.memory] != nil }
    var isLoadingCalendar: Bool { pending[.calendar] != nil }
    var isLoadingIntentSuggestions: Bool { pending[.suggestions] != nil }
    var isLoadingRoutines: Bool { pending[.routines] != nil }
    var isLoadingConnections: Bool { pending[.connections] != nil }
    var isLoadingModels: Bool { pending[.models] != nil }
    var isLoadingSettings: Bool { pending[.settings] != nil }
    var isLoadingComputers: Bool { pending[.computers] != nil }

    private let send: RequestSender
    let appearance: AppearanceSettings

    init(requestSender: RequestSender? = nil, appearance: AppearanceSettings? = nil) {
        self.appearance = appearance ?? .shared
        send = requestSender ?? Self.sendAuthenticated
    }

    private static func sendAuthenticated(
        _ method: String, _ path: String, _ json: [String: Any]?, _ query: [URLQueryItem]
    ) async throws -> Data {
        let body = try json.map { try JSONSerialization.data(withJSONObject: $0) }
        return try await Companion.shared.sendAuthenticatedData(
            method, path, body: body, queryItems: query
        )
    }

    private func request<Value: Decodable>(
        _ method: String, _ path: String, json: [String: Any]? = nil,
        query: [URLQueryItem] = []
    ) async throws -> Value {
        let data = try await send(method, path, json, query)
        let decoder = JSONDecoder()
        return try decoder.decode(Value.self, from: data)
    }

    private func load<Value>(
        _ resource: Resource, action: () async throws -> Value, apply: (Value) -> Void
    ) async {
        let ticket = UUID()
        pending[resource] = ticket
        lastError = nil
        defer {
            if pending[resource] == ticket { pending.removeValue(forKey: resource) }
        }
        do {
            let value = try await action()
            guard pending[resource] == ticket, !Task.isCancelled else { return }
            apply(value)
        } catch {
            guard pending[resource] == ticket, !Task.isCancelled else { return }
            lastError = "Couldn’t update \(resource.rawValue). Try again."
        }
    }

    func refreshHome() async {
        await load(.home, action: { try await request("GET", "home") }) { home = $0 }
    }

    private struct MemoryResponse: Decodable { let items: [MemoryItem] }
    private func fetchMemory() async throws -> [MemoryItem] {
        let response: MemoryResponse = try await request("GET", "memory")
        return response.items
    }

    func refreshMemory() async {
        await load(.memory, action: fetchMemory) { memoryItems = $0 }
    }

    func addMemory(title: String, body: String) async {
        await load(.memory, action: {
            _ = try await send("POST", "memory", ["title": title, "body": body, "scope": "global"], [])
            return try await fetchMemory()
        }) { memoryItems = $0 }
    }

    func retractMemory(id: String) async {
        await load(.memory, action: {
            _ = try await send("DELETE", "memory/\(id)", nil, [])
            return try await fetchMemory()
        }) { memoryItems = $0 }
    }

    func refreshCalendar(date: Date) async {
        selectedCalendarDate = date
        let formatter = DateFormatter()
        formatter.locale = Locale(identifier: "en_US_POSIX")
        formatter.dateFormat = "yyyy-MM-dd"
        let day = formatter.string(from: date)
        await load(.calendar, action: {
            try await request("GET", "calendar/events", query: [.init(name: "date", value: day)])
        }) { calendarDay = $0 }
    }

    func fetchIntentSuggestions(query: String) async {
        intentSuggestions = []
        intentSlots = []
        guard !query.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else {
            pending.removeValue(forKey: .suggestions)
            return
        }
        await load(.suggestions, action: {
            try await request("GET", "intent/suggest", query: [.init(name: "q", value: query)])
        }) { (response: IntentSuggestResponse) in
            intentSuggestions = response.suggestions
            intentSlots = response.slots
        }
    }

    private struct RoutinesResponse: Decodable { let routines: [RoutineItem] }
    private struct PrimarySession: Decodable {
        let sessionId: String
        enum CodingKeys: String, CodingKey { case sessionId = "session_id" }
    }

    private func fetchRoutines() async throws -> [RoutineItem] {
        let response: RoutinesResponse = try await request("GET", "routines")
        return response.routines
    }

    func refreshRoutines() async {
        await load(.routines, action: fetchRoutines) { routines = $0 }
    }

    func createRoutine(title: String, prompt: String, scheduleKind: String, timeOfDay: String) async {
        let parts = timeOfDay.split(separator: ":", omittingEmptySubsequences: false)
        guard parts.count == 2, let hour = Int(parts[0]), let minute = Int(parts[1]),
              (0..<24).contains(hour), (0..<60).contains(minute) else {
            lastError = "Enter a time in HH:mm format."
            return
        }
        let today = Calendar.current.dateComponents([.day, .weekday], from: Date())
        var schedule = RoutineSchedule(cron: "\(minute) \(hour) * * *")
        switch scheduleKind.lowercased() {
        case "daily": break
        case "weekdays": schedule.select(.weekdays)
        case "weekly":
            schedule.select(.weekly)
            schedule.weekday = (today.weekday ?? 1) - 1
        case "monthly":
            schedule.select(.monthly)
            schedule.monthDay = today.day ?? 1
        default:
            lastError = "Choose a supported schedule."
            return
        }
        let cron = schedule.cron
        await load(.routines, action: {
            let session: PrimarySession = try await request("POST", "sessions/primary")
            _ = try await send("POST", "routines", [
                "feed_id": session.sessionId, "title": title, "prompt": prompt, "skill": "research",
                "cron": cron, "timezone": TimeZone.current.identifier,
            ], [])
            return try await fetchRoutines()
        }) { routines = $0 }
    }

    func pauseRoutine(id: String) async { await changeRoutine(id, "pause") }
    func resumeRoutine(id: String) async { await changeRoutine(id, "resume") }
    func runRoutineNow(id: String) async { await changeRoutine(id, "run-now") }

    private func changeRoutine(_ id: String, _ operation: String) async {
        await load(.routines, action: {
            _ = try await send("POST", "routines/\(id)/\(operation)", nil, [])
            return try await fetchRoutines()
        }) { routines = $0 }
    }

    private struct ConnectionsResponse: Decodable { let statuses: [String: String] }
    private struct ConnectResponse: Decodable { let url: URL }

    func refreshConnections() async {
        await load(.connections, action: { try await request("GET", "connections") }) {
            (response: ConnectionsResponse) in
            connections = response.statuses.keys.sorted().compactMap { toolkit in
                response.statuses[toolkit].map { ConnectedAppItem(toolkit: toolkit, status: $0) }
            }
        }
    }

    func connectApp(toolkit: String) async {
        await load(.connections, action: {
            try await request("POST", "connections/\(toolkit)/connect", json: ["resume": true])
        }) { (response: ConnectResponse) in
            guard response.url.scheme == "https", NSWorkspace.shared.open(response.url) else {
                lastError = "Couldn’t open the app sign-in link."
                return
            }
        }
    }

    func refreshModels() async {
        await load(.models, action: { try await request("GET", "models") }) { models = $0 }
    }

    func selectDefaultModel(_ model: String?) async {
        await load(.settings, action: {
            try await request("PATCH", "settings", json: ["default_model": model as Any? ?? NSNull()])
        }) { (response: SettingsResponse) in
            defaultModel = response.defaultModel
        }
    }

    func refreshSettings() async {
        let revision = appearance.revision
        await load(.settings, action: { try await request("GET", "settings") }) {
            (response: SettingsResponse) in
            ownerName = response.ownerName ?? ""
            approvalMode = response.approvalMode ?? "auto"
            defaultModel = response.defaultModel
            if appearance.revision == revision { appearance.apply(response) }
        }
    }

    func syncSettings() async {
        let revision = appearance.revision
        await load(.settings, action: {
            try await request("PATCH", "settings", json: [
                "owner_name": ownerName, "sounds_enabled": appearance.soundsEnabled,
                "approval_mode": approvalMode, "appearance": appearance.payload,
            ])
        }) { (response: SettingsResponse) in
            defaultModel = response.defaultModel
            if appearance.revision == revision { appearance.apply(response) }
        }
    }

    func refreshComputers() async {
        await load(.computers, action: { try await request("GET", "computers") }) { computers = $0 }
    }

    func rotatePairingCode() async {
        await load(.computers, action: {
            _ = try await send("POST", "computers/pair", nil, [])
            return try await request("GET", "computers")
        }) { computers = $0 }
    }

    func openInspector(_ target: DockedInspector, reduceMotion: Bool? = nil) {
        let reduceMotion = reduceMotion ?? NSWorkspace.shared.accessibilityDisplayShouldReduceMotion
        withAnimation(reduceMotion ? nil : .easeOut(duration: 0.14)) { inspector = target }
    }

    func closeInspector(reduceMotion: Bool? = nil) {
        openInspector(.none, reduceMotion: reduceMotion)
    }
}
