import AppKit
import SwiftUI
import Testing
@testable import BudCompanion

// MARK: - Helpers

@MainActor
private func makeEphemeralDefaults() -> (defaults: UserDefaults, name: String) {
    let name = "RedesignTests." + UUID().uuidString
    UserDefaults.standard.removePersistentDomain(forName: name)
    return (UserDefaults(suiteName: name)!, name)
}

@MainActor
private func discardEphemeralDefaults(_ suite: (defaults: UserDefaults, name: String)) {
    UserDefaults.standard.removePersistentDomain(forName: suite.name)
}

/// Saves the shared appearance settings and guarantees they are restored when
/// the test scope exits, so no global state leaks between tests.
@MainActor
private struct AppearanceGuard {
    private let theme: BudThemePreset
    private let mode: AppearanceMode
    private let font: FontChoice
    private let textureStrength: TextureStrength
    private let texturePreset: TexturePreset
    private let tint: Bool
    private let sounds: Bool
    private let pet: Bool

    init() {
        let shared = AppearanceSettings.shared
        theme = shared.theme
        mode = shared.mode
        font = shared.fontFamily
        textureStrength = shared.textureStrength
        texturePreset = shared.texturePreset
        tint = shared.tintWindowChrome
        sounds = shared.soundsEnabled
        pet = shared.showPet
    }

    func restore() {
        let shared = AppearanceSettings.shared
        shared.theme = theme
        shared.mode = mode
        shared.fontFamily = font
        shared.textureStrength = textureStrength
        shared.texturePreset = texturePreset
        shared.tintWindowChrome = tint
        shared.soundsEnabled = sounds
        shared.showPet = pet
    }
}

/// Captures every request the store makes and answers with canned JSON objects.
@MainActor
private final class MockAPI {
    struct Call {
        let method: String
        let path: String
        let json: [String: Any]?
        let query: [URLQueryItem]
    }

    private(set) var calls: [Call] = []
    var handler: ((Call) throws -> Any)?

    func send(
        _ method: String, _ path: String, _ json: [String: Any]?, _ query: [URLQueryItem]
    ) async throws -> Data {
        let call = Call(method: method, path: path, json: json, query: query)
        calls.append(call)
        let object = try handler?(call) ?? [AnyHashable: Any]() as [AnyHashable: Any]
        return (try? JSONSerialization.data(withJSONObject: object)) ?? Data("{}".utf8)
    }

    func call(_ index: Int) -> Call { calls[index] }
}

@MainActor
private func makeStore(_ mock: MockAPI) -> RedesignStore {
    let suite = makeEphemeralDefaults()
    return RedesignStore(
        requestSender: { method, path, json, query in
            try await mock.send(method, path, json, query)
        },
        appearance: AppearanceSettings(defaults: suite.defaults))
}

// MARK: - Theme & Appearance

@Suite(.serialized) struct RedesignAppearanceTests {
    @Test @MainActor func appearancePersistsAcrossInstancesAndNeverLeaksSharedState() {
        let guardrail = AppearanceGuard()
        defer { guardrail.restore() }

        let shared = AppearanceSettings.shared
        let sharedRevisionBefore = shared.revision

        let suite = makeEphemeralDefaults()
        defer { discardEphemeralDefaults(suite) }

        let settings = AppearanceSettings(defaults: suite.defaults)
        #expect(settings.theme == .stone)
        #expect(settings.mode == .system)
        #expect(settings.fontFamily == .inter)
        #expect(settings.textureStrength == .subtle)
        #expect(settings.texturePreset == .cedarSmoke)
        #expect(settings.tintWindowChrome == true)
        #expect(settings.soundsEnabled == true)
        #expect(settings.showPet == true)
        #expect(settings.preferredColorScheme == nil)

        settings.theme = .studio
        settings.mode = .dark
        settings.fontFamily = .editorial
        settings.textureStrength = .medium
        settings.texturePreset = .fogPaper
        settings.tintWindowChrome = false
        settings.soundsEnabled = false
        settings.showPet = false
        #expect(settings.preferredColorScheme == .dark)

        let reloaded = AppearanceSettings(defaults: suite.defaults)
        #expect(reloaded.theme == .studio)
        #expect(reloaded.mode == .dark)
        #expect(reloaded.fontFamily == .editorial)
        #expect(reloaded.textureStrength == .medium)
        #expect(reloaded.texturePreset == .fogPaper)
        #expect(reloaded.tintWindowChrome == false)
        #expect(reloaded.soundsEnabled == false)
        #expect(reloaded.showPet == false)

        // Every persisted change bumps the revision exactly once, and the
        // shared instance is untouched because the test used its own defaults.
        #expect(settings.revision == 8)
        #expect(shared.revision == sharedRevisionBefore)

        settings.mode = .light
        #expect(settings.preferredColorScheme == .light)
        settings.mode = .system
        #expect(settings.preferredColorScheme == nil)
    }

    @Test @MainActor func paperCanvasResolvesDistinctlyPerThemeInLightAndDark() {
        let guardrail = AppearanceGuard()
        defer { guardrail.restore() }

        func resolved(_ color: Color, dark: Bool) -> (Double, Double, Double, Double) {
            let appearance = NSAppearance(named: dark ? .darkAqua : .aqua)!
            var srgb = NSColor.clear
            appearance.performAsCurrentDrawingAppearance {
                let raw = NSColor(color)
                srgb = raw.usingColorSpace(.sRGB) ?? raw
            }
            return (srgb.redComponent, srgb.greenComponent, srgb.blueComponent, srgb.alphaComponent)
        }

        let shared = AppearanceSettings.shared
        var light: [BudThemePreset: (Double, Double, Double, Double)] = [:]
        var dark: [BudThemePreset: (Double, Double, Double, Double)] = [:]
        for theme in BudThemePreset.allCases {
            shared.theme = theme
            #expect(AppearanceSettings.activeTheme == theme)
            light[theme] = resolved(Paper.canvas, dark: false)
            dark[theme] = resolved(Paper.canvas, dark: true)
        }

        // All three themes resolve to distinct canvases in both modes.
        #expect(light[.stone]! != light[.studio]!)
        #expect(light[.stone]! != light[.paper]!)
        #expect(light[.studio]! != light[.paper]!)
        #expect(dark[.stone]! != dark[.studio]!)
        #expect(dark[.stone]! != dark[.paper]!)
        #expect(dark[.studio]! != dark[.paper]!)

        // And every theme reacts to the appearance mode switch.
        for theme in BudThemePreset.allCases {
            #expect(light[theme]! != dark[theme]!)
        }

        // Elevated surfaces follow the theme in dark mode as well.
        shared.theme = .stone
        let stoneElevated = resolved(Paper.elevated, dark: true)
        shared.theme = .studio
        let studioElevated = resolved(Paper.elevated, dark: true)
        #expect(stoneElevated != studioElevated)
    }
}

// MARK: - RedesignStore

@Suite struct RedesignStoreTests {
    @Test @MainActor func refreshHomeParsesGreetingOwnerNextEventAttentionAndSuggestions() async {
        let mock = MockAPI()
        let store = makeStore(mock)
        var wasLoadingDuringRequest = false
        mock.handler = { call in
            #expect(call.method == "GET")
            #expect(call.path == "home")
            #expect(call.json == nil)
            #expect(call.query.isEmpty)
            wasLoadingDuringRequest = store.isLoadingHome
            return [
                "owner_name": "Ada",
                "greeting": "Good morning, Ada.",
                "now_iso": "2025-06-15T09:00:00Z",
                "next_event": [
                    "id": "evt-1", "title": "Standup", "start_iso": "2025-06-15T09:30:00Z",
                    "end_iso": "2025-06-15T09:45:00Z", "calendar": "Work",
                ],
                "needs_you": [
                    [
                        "id": "att-1", "kind": "approval", "title": "Approve deploy",
                        "subtitle": "v0.1.0", "icon": "checkmark", "ref_id": "ref-1",
                    ]
                ],
                "suggested": [
                    ["id": "sug-1", "title": "Summarize inbox", "prompt": "Summarize my inbox"]
                ],
            ]
        }

        await store.refreshHome()

        #expect(wasLoadingDuringRequest == true)
        #expect(mock.calls.count == 1)
        #expect(mock.call(0).method == "GET")
        #expect(mock.call(0).path == "home")
        #expect(mock.call(0).json == nil)
        #expect(mock.call(0).query.isEmpty)
        #expect(store.home?.ownerName == "Ada")
        #expect(store.home?.greeting == "Good morning, Ada.")
        #expect(store.home?.nowISO == "2025-06-15T09:00:00Z")
        #expect(store.home?.nextEvent?.id == "evt-1")
        #expect(store.home != nil)
        #expect(store.home?.nextEvent?.title == "Standup")
        #expect(store.home?.nextEvent?.endISO == "2025-06-15T09:45:00Z")
        #expect(store.home?.needsYou.count == 1)
        #expect(store.home?.needsYou[0].kind == "approval")
        #expect(store.home?.needsYou[0].refID == "ref-1")
        #expect(store.home?.suggested.count == 1)
        #expect(store.home?.suggested[0].prompt == "Summarize my inbox")
        #expect(store.isLoadingHome == false)
        #expect(store.lastError == nil)
    }

    @Test @MainActor func memoryRefreshAddAndRetractSendExactRequests() async {
        let mock = MockAPI()
        var memoryState: [[String: Any]] = [
            [
                "id": "mem-1", "title": "Prefers oat milk", "body": "For coffee",
                "source": "chat", "updated_at": "2025-06-15T09:00:00Z", "status": "active",
                "scope": "global", "changelog": [
                    ["at": "2025-06-15T09:00:00Z", "action": "created", "detail": "initial"]
                ],
            ]
        ]
        mock.handler = { call in
            switch (call.method, call.path) {
            case ("GET", "memory"):
                return ["items": memoryState]
            case ("POST", "memory"):
                memoryState.append([
                    "id": "mem-2", "title": call.json?["title"] ?? "",
                    "body": call.json?["body"] ?? "", "source": "manual",
                    "updated_at": "2025-06-15T10:00:00Z", "status": "active",
                    "scope": call.json?["scope"] ?? "global", "changelog": [[String: Any]](),
                ])
                return ["ok": true]
            case ("DELETE", "memory/mem-1"):
                memoryState.removeAll { $0["id"] as? String == "mem-1" }
                return ["ok": true]
            default:
                Issue.record("Unexpected request: \(call.method) \(call.path)")
                return [String: Any]()
            }
        }
        let store = makeStore(mock)

        await store.refreshMemory()
        #expect(mock.calls.count == 1)
        #expect(mock.call(0).method == "GET")
        #expect(mock.call(0).path == "memory")
        #expect(store.memoryItems.count == 1)
        #expect(store.memoryItems[0].id == "mem-1")
        #expect(store.memoryItems[0].title == "Prefers oat milk")
        #expect(store.memoryItems[0].updatedAt == "2025-06-15T09:00:00Z")
        #expect(store.memoryItems[0].changelog.count == 1)

        await store.addMemory(title: "Runs on decaf", body: "Always")
        #expect(mock.calls.count == 3)
        #expect(mock.call(1).method == "POST")
        #expect(mock.call(1).path == "memory")
        #expect(mock.call(1).json?["title"] as? String == "Runs on decaf")
        #expect(mock.call(1).json?["body"] as? String == "Always")
        #expect(mock.call(1).json?["scope"] as? String == "global")
        #expect(mock.call(2).method == "GET")
        #expect(mock.call(2).path == "memory")
        #expect(store.memoryItems.map(\.id) == ["mem-1", "mem-2"])

        await store.retractMemory(id: "mem-1")
        #expect(mock.calls.count == 5)
        #expect(mock.call(3).method == "DELETE")
        #expect(mock.call(3).path == "memory/mem-1")
        #expect(mock.call(3).json == nil)
        #expect(mock.call(4).method == "GET")
        #expect(store.memoryItems.map(\.id) == ["mem-2"])
        #expect(store.lastError == nil)
        #expect(store.isLoadingMemory == false)
    }

    @Test @MainActor func calendarSendsDateQueryItemAndParsesEvents() async {
        let mock = MockAPI()
        mock.handler = { call in
            #expect(call.method == "GET")
            #expect(call.path == "calendar/events")
            #expect(call.json == nil)
            #expect(call.query.count == 1)
            #expect(call.query[0].name == "date")
            return [
                "date": call.query[0].value ?? "",
                "calendar_name": "Work",
                "connected": true,
                "events": [
                    [
                        "id": "evt-1", "title": "Design review",
                        "start_iso": "2025-06-15T10:00:00Z", "end_iso": "2025-06-15T11:00:00Z",
                        "calendar": "Work",
                    ]
                ],
                "source": "eventkit",
            ]
        }
        let store = makeStore(mock)

        var components = DateComponents()
        components.year = 2025
        components.month = 6
        components.day = 15
        components.hour = 12
        let date = Calendar.current.date(from: components)!
        let formatter = DateFormatter()
        formatter.locale = Locale(identifier: "en_US_POSIX")
        formatter.dateFormat = "yyyy-MM-dd"
        let expectedDay = formatter.string(from: date)

        await store.refreshCalendar(date: date)

        #expect(store.selectedCalendarDate == date)
        #expect(mock.call(0).query[0].value == expectedDay)
        #expect(store.calendarDay?.date == expectedDay)
        #expect(store.calendarDay?.calendarName == "Work")
        #expect(store.calendarDay?.connected == true)
        #expect(store.calendarDay?.events.count == 1)
        #expect(store.calendarDay?.events[0].title == "Design review")
        #expect(store.calendarDay?.events[0].location == nil)
        #expect(store.isLoadingCalendar == false)
        #expect(store.lastError == nil)
    }

    @Test @MainActor func intentSuggestionsParseSlotsAndClearOnEmptyQuery() async {
        let mock = MockAPI()
        mock.handler = { call in
            #expect(call.method == "GET")
            #expect(call.path == "intent/suggest")
            #expect(call.query.count == 1)
            #expect(call.query[0].name == "q")
            #expect(call.query[0].value == "remind me to")
            return [
                "query": "remind me to",
                "slots": ["what", "when"],
                "suggestions": [
                    [
                        "id": "sug-1", "kind": "reminder", "icon": "bell",
                        "label": "Remind me", "detail": "Creates a reminder",
                        "chip_text": "Reminder", "insert_text": "Remind me to ",
                    ]
                ],
            ]
        }
        let store = makeStore(mock)

        await store.fetchIntentSuggestions(query: "remind me to")
        #expect(mock.calls.count == 1)
        #expect(mock.call(0).method == "GET")
        #expect(mock.call(0).path == "intent/suggest")
        #expect(mock.call(0).query.count == 1)
        #expect(mock.call(0).query[0].name == "q")
        #expect(mock.call(0).query[0].value == "remind me to")
        #expect(store.intentSlots == ["what", "when"])
        #expect(store.intentSuggestions.count == 1)
        let suggestion = store.intentSuggestions[0]
        #expect(suggestion.id == "sug-1")
        #expect(suggestion.kind == "reminder")
        #expect(suggestion.chipText == "Reminder")
        #expect(suggestion.insertText == "Remind me to ")
        #expect(store.isLoadingIntentSuggestions == false)

        // Whitespace-only queries never hit the wire and clear prior state.
        await store.fetchIntentSuggestions(query: "   ")
        #expect(mock.calls.count == 1)
        #expect(store.intentSuggestions.isEmpty)
        #expect(store.intentSlots.isEmpty)
        #expect(store.lastError == nil)
    }

    @Test @MainActor func routinesRefreshCreatePauseResumeAndRunNowHitExactEndpoints() async {
        let mock = MockAPI()
        var routineStatus = "active"
        var pauseReason: Any = NSNull()
        var lastRunAt = "2025-06-15T09:30:00Z"
        mock.handler = { call in
            func routine(_ id: String, feed: String) -> [String: Any] {
                [
                    "routine_id": id, "feed_id": feed, "title": "Morning digest",
                    "skill": "research", "prompt": "Summarize my feeds", "cron": "30 9 * * *",
                    "timezone": "UTC", "status": routineStatus, "pause_reason": pauseReason,
                    "next_run_at": "2025-06-16T09:30:00Z", "last_run_at": lastRunAt,
                    "recent_occurrences": [
                        [
                            "occurrence_id": "occ-1", "scheduled_for": "2025-06-15T09:30:00Z",
                            "execution_status": "succeeded", "delivery_status": "delivered",
                            "report_path": "/tmp/report.md",
                        ]
                    ],
                ]
            }
            switch (call.method, call.path) {
            case ("GET", "routines"):
                return ["routines": [routine("r1", feed: "sess-1")]]
            case ("POST", "sessions/primary"):
                return ["session_id": "sess-9"]
            case ("POST", "routines"):
                return ["ok": true]
            case ("POST", "routines/r1/pause"):
                routineStatus = "paused"
                pauseReason = "manual"
                return ["ok": true]
            case ("POST", "routines/r1/resume"):
                routineStatus = "active"
                pauseReason = NSNull()
                return ["ok": true]
            case ("POST", "routines/r1/run-now"):
                lastRunAt = "2025-06-15T11:00:00Z"
                return ["ok": true]
            default:
                Issue.record("Unexpected request: \(call.method) \(call.path)")
                return [String: Any]()
            }
        }
        let store = makeStore(mock)

        await store.refreshRoutines()
        #expect(mock.calls.count == 1)
        #expect(store.routines.count == 1)
        #expect(store.routines[0].id == "r1")
        #expect(store.routines[0].feedId == "sess-1")
        #expect(store.routines[0].cron == "30 9 * * *")
        #expect(store.routines[0].status == "active")
        #expect(store.routines[0].pauseReason == nil)
        #expect(store.routines[0].recentOccurrences.count == 1)
        #expect(store.routines[0].recentOccurrences[0].executionStatus == "succeeded")
        #expect(store.routines[0].recentOccurrences[0].reportPath == "/tmp/report.md")

        await store.createRoutine(
            title: "Morning digest", prompt: "Summarize my feeds",
            scheduleKind: "daily", timeOfDay: "09:30")
        #expect(mock.calls.count == 4)
        #expect(mock.call(1).method == "POST")
        #expect(mock.call(1).path == "sessions/primary")
        #expect(mock.call(2).method == "POST")
        #expect(mock.call(2).path == "routines")
        #expect(mock.call(2).json?["feed_id"] as? String == "sess-9")
        #expect(mock.call(2).json?["title"] as? String == "Morning digest")
        #expect(mock.call(2).json?["prompt"] as? String == "Summarize my feeds")
        #expect(mock.call(2).json?["skill"] as? String == "research")
        #expect(mock.call(2).json?["cron"] as? String == "30 9 * * *")
        #expect(mock.call(2).json?["timezone"] as? String == TimeZone.current.identifier)
        #expect(mock.call(3).method == "GET")
        #expect(mock.call(3).path == "routines")
        #expect(store.routines.count == 1)

        await store.pauseRoutine(id: "r1")
        #expect(mock.calls.count == 6)
        #expect(mock.call(4).method == "POST")
        #expect(mock.call(4).path == "routines/r1/pause")
        #expect(mock.call(4).json == nil)
        #expect(store.routines[0].status == "paused")
        #expect(store.routines[0].pauseReason == "manual")

        await store.resumeRoutine(id: "r1")
        #expect(mock.call(6).method == "POST")
        #expect(mock.call(6).path == "routines/r1/resume")
        #expect(store.routines[0].status == "active")
        #expect(store.routines[0].pauseReason == nil)

        await store.runRoutineNow(id: "r1")
        #expect(mock.call(8).method == "POST")
        #expect(mock.call(8).path == "routines/r1/run-now")
        #expect(mock.calls.count == 10)
        #expect(store.routines[0].lastRunAt == "2025-06-15T11:00:00Z")
        #expect(store.lastError == nil)
        #expect(store.isLoadingRoutines == false)
    }

    @Test @MainActor func createRoutineRejectsBadTimeAndScheduleWithoutRequests() async {
        let mock = MockAPI()
        mock.handler = { _ in ["routines": [[String: Any]]()] }
        let store = makeStore(mock)

        await store.createRoutine(
            title: "T", prompt: "P", scheduleKind: "daily", timeOfDay: "25:00")
        #expect(mock.calls.isEmpty)
        #expect(store.lastError == "Enter a time in HH:mm format.")

        store.clearError()
        await store.createRoutine(
            title: "T", prompt: "P", scheduleKind: "yearly", timeOfDay: "09:30")
        #expect(mock.calls.isEmpty)
        #expect(store.lastError == "Choose a supported schedule.")

        store.clearError()
        await store.createRoutine(
            title: "T", prompt: "P", scheduleKind: "daily", timeOfDay: "nine")
        #expect(mock.calls.isEmpty)
        #expect(store.lastError == "Enter a time in HH:mm format.")
    }

    @Test @MainActor func settingsRefreshSyncAndModelSelectionWork() async {
        let guardrail = AppearanceGuard()
        defer { guardrail.restore() }

        let suite = makeEphemeralDefaults()
        defer { discardEphemeralDefaults(suite) }
        let appearance = AppearanceSettings(defaults: suite.defaults)
        appearance.theme = .stone
        appearance.soundsEnabled = true

        let mock = MockAPI()
        mock.handler = { call in
            switch (call.method, call.path) {
            case ("GET", "settings"):
                return [
                    "owner_name": "Ada", "sounds_enabled": true,
                    "default_model": "openai:gpt-5", "approval_mode": "suggest",
                    "appearance": [
                        "theme": "paper", "mode": "dark", "font_family": "editorial",
                        "texture_strength": "medium", "texture_preset": "fogPaper",
                        "tint_window_chrome": false, "show_pet": false,
                    ],
                ]
            case ("PATCH", "settings"):
                if let model = call.json?["default_model"] as? String {
                    return ["default_model": model]
                }
                return ["default_model": NSNull()]
            default:
                Issue.record("Unexpected request: \(call.method) \(call.path)")
                return [String: Any]()
            }
        }
        let store = RedesignStore(
            requestSender: { method, path, json, query in
                try await mock.send(method, path, json, query)
            },
            appearance: appearance)

        await store.refreshSettings()
        #expect(mock.calls.count == 1)
        #expect(mock.call(0).method == "GET")
        #expect(mock.call(0).path == "settings")
        #expect(store.ownerName == "Ada")
        #expect(store.approvalMode == "suggest")
        #expect(store.defaultModel == "openai:gpt-5")
        #expect(appearance.theme == .paper)
        #expect(appearance.mode == .dark)
        #expect(appearance.fontFamily == .editorial)
        #expect(appearance.textureStrength == .medium)
        #expect(appearance.texturePreset == .fogPaper)
        #expect(appearance.tintWindowChrome == false)
        #expect(appearance.showPet == false)

        store.ownerName = "Grace"
        store.approvalMode = "auto"
        appearance.soundsEnabled = false

        await store.syncSettings()
        #expect(mock.call(1).method == "PATCH")
        #expect(mock.call(1).path == "settings")
        #expect(mock.call(1).json?["owner_name"] as? String == "Grace")
        #expect(mock.call(1).json?["sounds_enabled"] as? Bool == false)
        #expect(mock.call(1).json?["approval_mode"] as? String == "auto")
        let appearancePayload = mock.call(1).json?["appearance"] as? [String: Any]
        #expect(appearancePayload?["theme"] as? String == "paper")
        #expect(appearancePayload?["mode"] as? String == "dark")
        #expect(appearancePayload?["font_family"] as? String == "editorial")
        #expect(appearancePayload?["texture_strength"] as? String == "medium")
        #expect(appearancePayload?["texture_preset"] as? String == "fogPaper")
        #expect(appearancePayload?["tint_window_chrome"] as? Bool == false)
        #expect(appearancePayload?["show_pet"] as? Bool == false)
        #expect(store.defaultModel == nil)

        await store.selectDefaultModel("openai:gpt-5")
        #expect(mock.call(2).method == "PATCH")
        #expect(mock.call(2).path == "settings")
        #expect(mock.call(2).json?["default_model"] as? String == "openai:gpt-5")
        #expect(store.defaultModel == "openai:gpt-5")

        await store.selectDefaultModel(nil)
        #expect(mock.call(3).json?["default_model"] is NSNull)
        #expect(store.defaultModel == nil)
        #expect(store.lastError == nil)
        #expect(store.isLoadingSettings == false)
    }

    @Test @MainActor func computersAndPairingRotationUpdatePairingCode() async {
        let mock = MockAPI()
        var code = "482-913"
        mock.handler = { call in
            switch (call.method, call.path) {
            case ("GET", "computers"):
                return [
                    "machines": [
                        [
                            "id": "m1", "name": "Studio", "subtitle": "This Mac",
                            "kind": "primary", "connected": true,
                        ]
                    ],
                    "pairing": ["code": code, "expires_in_seconds": 300],
                    "relay_address": "wss://relay.example",
                    "data_dir": "/Users/example/.bud",
                ]
            case ("POST", "computers/pair"):
                code = "771-204"
                return ["ok": true]
            default:
                Issue.record("Unexpected request: \(call.method) \(call.path)")
                return [String: Any]()
            }
        }
        let store = makeStore(mock)

        await store.refreshComputers()
        #expect(mock.calls.count == 1)
        #expect(mock.call(0).method == "GET")
        #expect(mock.call(0).path == "computers")
        #expect(store.computers?.machines.count == 1)
        #expect(store.computers?.machines[0].name == "Studio")
        #expect(store.computers?.machines[0].connected == true)
        #expect(store.computers?.relayAddress == "wss://relay.example")
        #expect(store.computers?.dataDir == "/Users/example/.bud")
        #expect(store.computers?.pairingCode == "482-913")
        #expect(store.computers?.pairingExpiresIn == 300)

        await store.rotatePairingCode()
        #expect(mock.calls.count == 3)
        #expect(mock.call(1).method == "POST")
        #expect(mock.call(1).path == "computers/pair")
        #expect(mock.call(1).json == nil)
        #expect(mock.call(2).method == "GET")
        #expect(mock.call(2).path == "computers")
        #expect(store.computers?.pairingCode == "771-204")
        #expect(store.isLoadingComputers == false)
        #expect(store.lastError == nil)
    }

    @Test @MainActor func inspectorTransitionsOpenAndCloseCleanly() {
        let store = makeStore(MockAPI())

        #expect(store.inspector == .none)
        store.openInspector(.calendar, reduceMotion: true)
        #expect(store.inspector == .calendar)

        store.openInspector(.activity("act-1"), reduceMotion: true)
        #expect(store.inspector == .activity("act-1"))
        #expect(store.inspector != .browser)
        #expect(store.inspector != .activity("act-2"))

        store.openInspector(.routine("r1"), reduceMotion: true)
        #expect(store.inspector == .routine("r1"))

        store.openInspector(.citation("cite-1"), reduceMotion: true)
        #expect(store.inspector == .citation("cite-1"))

        store.openInspector(.attachment("att-1"), reduceMotion: true)
        #expect(store.inspector == .attachment("att-1"))

        store.openInspector(.browser, reduceMotion: true)
        #expect(store.inspector == .browser)

        store.closeInspector(reduceMotion: true)
        #expect(store.inspector == .none)
        store.closeInspector(reduceMotion: true)
        #expect(store.inspector == .none)
    }

    @Test @MainActor func failedRequestSetsFriendlyErrorAndKeepsPreviousState() async {
        let mock = MockAPI()
        mock.handler = { call in
            if call.path == "home" || call.path == "memory" { throw MockError.network }
            return ["items": [[String: Any]]()]
        }
        let store = makeStore(mock)

        await store.refreshHome()
        #expect(store.home == nil)
        #expect(store.lastError?.contains("home") == true)
        #expect(store.isLoadingHome == false)

        await store.refreshMemory()
        #expect(store.memoryItems.isEmpty)
        #expect(store.lastError?.contains("memory") == true)
        #expect(store.isLoadingMemory == false)
        #expect(mock.calls.count == 2)
    }

    private enum MockError: Error { case network }
}
