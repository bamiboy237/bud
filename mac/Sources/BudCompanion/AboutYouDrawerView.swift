import SwiftUI

@MainActor
private final class AboutYouDraft: ObservableObject {
    @Published var isOpen = false
    @Published var title = ""
    @Published var body = ""
    @Published var saving = false
}

@MainActor
struct AboutYouDrawerView: View {
    let store: RedesignStore

    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @StateObject private var draft = AboutYouDraft()

    var body: some View {
        StoneDockedInspectorShell(
            title: "About You", onClose: { store.closeInspector(reduceMotion: reduceMotion) }
        ) {
            VStack(alignment: .leading, spacing: 12) {
                noteForm
                if let error = store.lastError {
                    Text(error).font(Paper.Typography.caption).foregroundStyle(Paper.errorInk)
                }
                if store.memoryItems.isEmpty {
                    if store.isLoadingMemory {
                        ProgressView().controlSize(.small).accessibilityLabel("Loading notes")
                    } else if store.lastError == nil {
                        Text("No saved preferences or notes yet.")
                            .font(Paper.Typography.callout)
                            .foregroundStyle(Paper.inkMuted)
                    }
                }
                ForEach(store.memoryItems) { item in note(item) }
            }
            .padding(14)
        }
        .task { await store.refreshMemory() }
    }

    private var title: String { draft.title.trimmingCharacters(in: .whitespacesAndNewlines) }
    private var noteBody: String { draft.body.trimmingCharacters(in: .whitespacesAndNewlines) }

    private var noteForm: some View {
        DisclosureGroup(isExpanded: $draft.isOpen) {
            VStack(alignment: .leading, spacing: 8) {
                TextField("Title", text: $draft.title)
                TextField("Note", text: $draft.body, axis: .vertical).lineLimit(3...6)
                Button(draft.saving ? "Saving…" : "Save note") { Task { await addNote() } }
                    .buttonStyle(StonePrimaryButtonStyle())
                    .disabled(title.isEmpty || noteBody.isEmpty || store.isLoadingMemory)
            }
            .padding(.top, 8)
            .disabled(draft.saving)
        } label: {
            Label("Add note", systemImage: "plus").font(Paper.Typography.label)
        }
    }

    private func addNote() async {
        guard !draft.saving, !store.isLoadingMemory, !title.isEmpty, !noteBody.isEmpty else { return }
        draft.saving = true
        defer { draft.saving = false }
        await store.addMemory(title: title, body: noteBody)
        guard store.lastError == nil else { return }
        draft.title = ""
        draft.body = ""
        draft.isOpen = false
    }

    private func note(_ item: MemoryItem) -> some View {
        let active = item.status == "active"
        return StoneCard {
            VStack(alignment: .leading, spacing: 8) {
                HStack(alignment: .firstTextBaseline) {
                    Text(item.title).font(Paper.Typography.label).foregroundStyle(Paper.inkPrimary)
                    Spacer(minLength: 4)
                    if active {
                        Button("Retract") {
                            Task {
                                guard !store.isLoadingMemory, !draft.saving else { return }
                                await store.retractMemory(id: item.id)
                            }
                        }
                        .buttonStyle(.plain)
                        .foregroundStyle(Paper.denyInk)
                        .disabled(store.isLoadingMemory || draft.saving)
                        .accessibilityLabel("Retract \(item.title)")
                    }
                }
                Text(item.body)
                    .foregroundStyle(Paper.inkSecondary)
                    .textSelection(.enabled)
                HStack(spacing: 4) {
                    Text("\(item.source) · \(displayDate(item.updatedAt)) ·")
                        .foregroundStyle(Paper.inkMuted)
                    Text(item.status.capitalized)
                        .foregroundStyle(active ? Paper.approveInk : Paper.inkMuted)
                }
                DisclosureGroup("Details and changelog") {
                    VStack(alignment: .leading, spacing: 8) {
                        Text("Scope · \(item.scope)")
                        ForEach(Array(item.changelog.enumerated()), id: \.offset) { _, change in
                            VStack(alignment: .leading, spacing: 2) {
                                Text("\(change.action.capitalized) · \(displayDate(change.at))")
                                if !change.detail.isEmpty { Text(change.detail) }
                            }
                        }
                    }
                    .foregroundStyle(Paper.inkSecondary)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(.top, 6)
                }
                .foregroundStyle(Paper.inkMuted)
            }
            .font(Paper.Typography.caption)
        }
    }

    private func displayDate(_ value: String) -> String {
        CalendarDrawerView.eventDate(value)?.formatted(date: .abbreviated, time: .omitted) ?? value
    }
}
