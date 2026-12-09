import SwiftUI

@MainActor
private final class NewRoutineForm: ObservableObject {
    @Published var presenting = false
    @Published var title = ""
    @Published var prompt = ""
    @Published var scheduleKind: RoutineSchedule.Repeat = .daily
    @Published var timeOfDay = "08:00"

    var canCreate: Bool {
        !title.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
            && !prompt.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
    }

    func reset() {
        title = ""
        prompt = ""
        scheduleKind = .daily
        timeOfDay = "08:00"
    }
}

private extension RoutineItem {
    var isEnabled: Bool { status.lowercased() == "active" }
}

@MainActor
struct RoutinesScreen: View {
    let companion: Companion
    let store: RedesignStore

    @StateObject private var form = NewRoutineForm()
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    init(companion: Companion, store: RedesignStore) {
        self.companion = companion
        self.store = store
    }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 0) {
                topBar
                if store.isLoadingRoutines && store.routines.isEmpty {
                    ProgressView()
                        .controlSize(.small)
                        .padding(.top, 28)
                } else if store.routines.isEmpty {
                    emptyState
                } else {
                    routineList
                }
            }
            .frame(maxWidth: 640, alignment: .leading)
            .padding(.horizontal, 32)
            .padding(.top, 44)
            .padding(.bottom, 40)
            .frame(maxWidth: .infinity)
        }
        .background(Paper.canvas)
        .foregroundStyle(Paper.inkPrimary)
        .stoneAppearance()
        .sheet(isPresented: $form.presenting) { newRoutineSheet }
        .task { await store.refreshRoutines() }
    }

    private var topBar: some View {
        HStack {
            Text("Routines")
                .font(Fonts.sans(size: 22, weight: Fonts.OpticalWeight.semibold))
                .tracking(-0.3)
                .foregroundStyle(Paper.inkPrimary)
                .accessibilityAddTraits(.isHeader)
            Spacer()
            Button("New routine") { form.presenting = true }
                .buttonStyle(StoneSecondaryButtonStyle())
                .help("New routine")
        }
        .padding(.bottom, 24)
    }

    private var emptyState: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text("No routines yet.")
                .font(Paper.Typography.body)
                .foregroundStyle(Paper.inkMuted)
            Button("New routine") { form.presenting = true }
                .buttonStyle(StoneSecondaryButtonStyle())
        }
        .padding(.top, 8)
    }

    private var routineList: some View {
        VStack(spacing: 0) {
            ForEach(Array(store.routines.enumerated()), id: \.element.id) { index, routine in
                if index > 0 { StoneRowDivider() }
                routineRow(routine)
            }
        }
    }

    private func routineRow(_ routine: RoutineItem) -> some View {
        HStack(spacing: 10) {
            Button {
                store.openInspector(.routine(routine.id), reduceMotion: reduceMotion)
                companion.openRoutines(routine.id)
            } label: {
                VStack(alignment: .leading, spacing: 3) {
                    Text(routine.title)
                        .font(Fonts.sans(size: 14, weight: Fonts.OpticalWeight.medium))
                        .foregroundStyle(Paper.inkPrimary)
                        .lineLimit(1)
                    Text(subtitle(for: routine))
                        .font(Fonts.sans(size: 12.5, weight: Fonts.OpticalWeight.regular))
                        .foregroundStyle(Paper.inkMuted)
                        .lineLimit(1)
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.vertical, 12)
                .contentShape(Rectangle())
            }
            .buttonStyle(PaperHit(shape: RoundedRectangle(cornerRadius: Paper.radiusSM)))
            .accessibilityLabel("\(routine.title), \(subtitle(for: routine))")
            .help("Open routine")

            Button {
                Task { await store.runRoutineNow(id: routine.id) }
            } label: {
                Image(systemName: "play.fill")
                    .font(.system(size: 12, weight: .semibold))
            }
            .buttonStyle(IconButton(size: 28))
            .accessibilityLabel("Run \(routine.title) now")
            .help("Run now")

            StoneSwitch(isOn: enabledBinding(for: routine), label: "Enabled for \(routine.title)")
        }
    }

    private func enabledBinding(for routine: RoutineItem) -> Binding<Bool> {
        Binding(
            get: { routine.isEnabled },
            set: { enabled in
                Task {
                    if enabled {
                        await store.resumeRoutine(id: routine.id)
                    } else {
                        await store.pauseRoutine(id: routine.id)
                    }
                }
            }
        )
    }

    private func subtitle(for routine: RoutineItem) -> String {
        let schedule = RoutineSchedule(cron: routine.cron)
        let parts: [String]
        if schedule.frequency == .custom {
            parts = [routine.cron, routine.skill]
        } else {
            let time = schedule.time.formatted(
                Date.FormatStyle(date: .omitted, time: .shortened, timeZone: .gmt))
            parts = [schedule.frequency.rawValue, time, routine.skill]
        }
        var summary = parts.joined(separator: " · ")
        switch routine.status.lowercased() {
        case "paused": summary += " · Paused"
        case "running": summary += " · Running"
        default: break
        }
        return summary
    }

    private var newRoutineSheet: some View {
        VStack(alignment: .leading, spacing: 16) {
            Text("New routine")
                .font(Paper.Typography.h2)
                .foregroundStyle(Paper.inkPrimary)
                .accessibilityAddTraits(.isHeader)

            field("Title") {
                TextField("Morning brief", text: $form.title)
                    .textFieldStyle(.plain)
                    .font(Paper.Typography.callout)
                    .padding(8)
                    .background(Paper.elevated, in: RoundedRectangle(cornerRadius: Paper.radiusSM))
                    .overlay {
                        RoundedRectangle(cornerRadius: Paper.radiusSM).strokeBorder(Paper.hairline)
                    }
            }

            field("Instructions") {
                TextEditor(text: $form.prompt)
                    .font(Paper.Typography.callout)
                    .scrollContentBackground(.hidden)
                    .padding(6)
                    .frame(height: 110)
                    .background(Paper.elevated, in: RoundedRectangle(cornerRadius: Paper.radiusSM))
                    .overlay {
                        RoundedRectangle(cornerRadius: Paper.radiusSM).strokeBorder(Paper.hairline)
                    }
                    .accessibilityLabel("Instructions")
            }

            field("Schedule") {
                StoneSegmentedControl(
                    options: [.daily, .weekdays, .weekly, .monthly],
                    selection: $form.scheduleKind,
                    label: \.rawValue)
            }

            field("Time") {
                TextField("Time", text: $form.timeOfDay, prompt: Text("08:00"))
                    .textFieldStyle(.plain)
                    .font(Paper.Typography.code)
                    .padding(8)
                    .frame(width: 88)
                    .background(Paper.elevated, in: RoundedRectangle(cornerRadius: Paper.radiusSM))
                    .overlay {
                        RoundedRectangle(cornerRadius: Paper.radiusSM).strokeBorder(Paper.hairline)
                    }
                    .accessibilityLabel("Time of day, HH:mm")
            }

            if let error = store.lastError {
                Text(error)
                    .font(Paper.Typography.caption)
                    .foregroundStyle(Paper.errorInk)
                    .textSelection(.enabled)
            }

            HStack(spacing: 8) {
                Spacer(minLength: 0)
                Button("Cancel") { form.presenting = false }
                    .buttonStyle(StoneQuietButtonStyle())
                Button("Create") {
                    Task {
                        await store.createRoutine(
                            title: form.title,
                            prompt: form.prompt,
                            scheduleKind: form.scheduleKind.rawValue,
                            timeOfDay: form.timeOfDay)
                        if store.lastError == nil {
                            form.reset()
                            form.presenting = false
                        }
                    }
                }
                .buttonStyle(StonePrimaryButtonStyle())
                .disabled(!form.canCreate)
            }
        }
        .padding(20)
        .frame(width: 420)
        .foregroundStyle(Paper.inkPrimary)
        .surface(RoundedRectangle(cornerRadius: 16), fill: Paper.canvas, border: Paper.borderStrong)
        .stoneAppearance()
    }

    private func field<Content: View>(_ title: String, @ViewBuilder content: () -> Content) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(title)
                .font(Paper.Typography.label)
                .foregroundStyle(Paper.inkSecondary)
            content()
        }
    }
}
