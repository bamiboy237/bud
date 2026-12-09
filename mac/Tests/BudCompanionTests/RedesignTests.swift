import AppKit
import SwiftUI
import Testing
@testable import BudCompanion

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

/// Saves shared appearance settings and restores them when the test exits.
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
        #expect(settings.revision == 8)
        #expect(shared.revision == sharedRevisionBefore)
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

        #expect(light[.stone]! != light[.studio]!)
        #expect(light[.stone]! != light[.paper]!)
        #expect(light[.studio]! != light[.paper]!)
        #expect(dark[.stone]! != dark[.studio]!)
        #expect(dark[.stone]! != dark[.paper]!)
        #expect(dark[.studio]! != dark[.paper]!)
        for theme in BudThemePreset.allCases {
            #expect(light[theme]! != dark[theme]!)
        }
    }
}

@Suite struct RedesignStoreTests {
    @Test @MainActor func refreshHomeParsesGreetingOwnerNextEventAttentionAndSuggestions() async {
        let mock = MockAPI()
        let store = makeStore(mock)
        mock.handler = { call in
            #expect(call.method == "GET")
            #expect(call.path == "home")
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

        #expect(mock.calls.count == 1)
        #expect(store.home?.ownerName == "Ada")
        #expect(store.home?.nextEvent?.title == "Standup")
        #expect(store.home?.needsYou.count == 1)
        #expect(store.home?.suggested[0].prompt == "Summarize my inbox")
        #expect(store.lastError == nil)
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
        #expect(store.ownerName == "Ada")
        #expect(store.defaultModel == "openai:gpt-5")
        #expect(appearance.theme == .paper)
        #expect(appearance.mode == .dark)

        store.ownerName = "Grace"
        store.approvalMode = "auto"
        appearance.soundsEnabled = false
        await store.syncSettings()
        #expect(mock.call(1).method == "PATCH")
        #expect(mock.call(1).json?["owner_name"] as? String == "Grace")

        await store.selectDefaultModel("openai:gpt-5")
        #expect(store.defaultModel == "openai:gpt-5")
        await store.selectDefaultModel(nil)
        #expect(store.defaultModel == nil)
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
                    "recent_occurrences": [[
                        "occurrence_id": "occ-1", "scheduled_for": "2025-06-15T09:30:00Z",
                        "execution_status": "succeeded", "delivery_status": "delivered",
                        "report_path": "/tmp/report.md",
                    ]],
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
        #expect(store.routines.count == 1)

        await store.createRoutine(
            title: "Morning digest", prompt: "Summarize my feeds",
            scheduleKind: "daily", timeOfDay: "09:30")
        #expect(mock.calls.count == 4)
        #expect(mock.call(2).json?["feed_id"] as? String == "sess-9")

        await store.pauseRoutine(id: "r1")
        #expect(store.routines[0].status == "paused")

        await store.resumeRoutine(id: "r1")
        #expect(store.routines[0].status == "active")

        await store.runRoutineNow(id: "r1")
        #expect(store.routines[0].lastRunAt == "2025-06-15T11:00:00Z")
        #expect(store.lastError == nil)
    }
}
