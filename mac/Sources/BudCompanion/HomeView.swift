import SwiftUI

@MainActor
private final class HomeDraft: ObservableObject {
    @Published var text = ""
    @Published var chips: [ComposerChip] = []
}

@MainActor
struct HomeView: View {
    let companion: Companion
    let store: RedesignStore
    let onSendPrompt: (String, [ComposerChip]) -> Void

    @StateObject private var draft = HomeDraft()
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    private struct Attention: Identifiable {
        let id: String
        let title: String
        let icon: String
        var approval: Approval?
        var setup: CapabilitySetup?
        var subtitle: String?
    }

    private var liveItems: [Attention] {
        companion.approvals.map {
            Attention(id: "approval:\($0.id)", title: $0.action, icon: $0.symbol, approval: $0)
        } + companion.setups.map {
            Attention(id: "setup:\($0.id)", title: $0.label, icon: "link", setup: $0)
        }
    }

    private var attention: [Attention] {
        let live = liveItems
        var matched = Set<String>()
        let snapshot = (store.home?.needsYou ?? []).compactMap { item -> Attention? in
            if let entry = live.first(where: {
                ($0.approval?.id == item.refID && item.kind != "setup")
                    || ($0.setup?.id == item.refID && item.kind == "setup")
            }) {
                guard matched.insert(entry.id).inserted else { return nil }
                return Attention(
                    id: entry.id, title: item.title, icon: item.icon,
                    approval: entry.approval, setup: entry.setup, subtitle: item.subtitle)
            }
            return Attention(id: item.id, title: item.title, icon: item.icon, subtitle: item.subtitle)
        }
        return snapshot + live.filter { !matched.contains($0.id) }
    }

    var body: some View {
        VStack(spacing: 0) {
            ScrollViewReader { scroll in
                ScrollView {
                    VStack(alignment: .leading, spacing: 28) {
                        TimelineView(.everyMinute) { header(at: $0.date) }
                        if attention.isEmpty {
                            suggestions.padding(.leading, 41).padding(.top, 12)
                        } else {
                            attentionPanel(scroll: scroll)
                        }
                    }
                    .frame(maxWidth: 760, alignment: .leading)
                    .padding(.horizontal, 24)
                    .padding(.vertical, 32)
                    .frame(maxWidth: .infinity)
                }
            }
            composer
            .frame(maxWidth: 760)
            .padding(.horizontal, 24)
            .padding(.bottom, 18)
        }
        .background(Paper.canvas)
        .foregroundStyle(Paper.inkPrimary)
        .stoneAppearance()
        .task(id: liveItems.map(\.id)) { await store.refreshHome() }
    }

    @ViewBuilder
    private var composer: some View {
        if case .revise(let id) = companion.inputPurpose {
            @Bindable var companion = companion
            HStack(spacing: 8) {
                TextField("What should change?", text: $companion.draft)
                    .onSubmit { companion.send() }
                    .disabled(companion.link != .connected || companion.deciding.contains(id))
                Button("Cancel") { companion.write(.ask) }
                    .buttonStyle(StoneQuietButtonStyle())
                Button("Send revision") { companion.send() }
                    .buttonStyle(StonePrimaryButtonStyle())
                    .disabled(companion.link != .connected || companion.deciding.contains(id)
                              || companion.draft.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
            }
        } else {
            StoneComposer(text: $draft.text, chips: $draft.chips, store: store) {
                let prompt = draft.text.trimmingCharacters(in: .whitespacesAndNewlines)
                let chips = draft.chips
                draft.text = ""
                draft.chips = []
                send(prompt, chips: chips)
            }
        }
    }

    private func header(at now: Date) -> some View {
        VStack(alignment: .leading, spacing: 13) {
            HStack(spacing: 9) {
                Image(systemName: "leaf")
                    .frame(width: 32, height: 32)
                    .background(Paper.elevated, in: RoundedRectangle(cornerRadius: Paper.radiusMD))
                    .overlay {
                        RoundedRectangle(cornerRadius: Paper.radiusMD)
                            .strokeBorder(Paper.hairline)
                    }
                    .accessibilityHidden(true)
                HStack(spacing: 4) {
                    Text("Bud").font(Paper.Typography.label).foregroundStyle(Paper.inkPrimary)
                    Text(now.formatted(date: .omitted, time: .shortened))
                    Text("· \(now.formatted(.dateTime.weekday(.wide).month(.wide).day()))")
                    if let event = store.home?.nextEvent,
                       let start = CalendarDrawerView.eventDate(event.startISO), start >= now {
                        Button {
                            store.selectedCalendarDate = start
                            store.openInspector(.calendar, reduceMotion: reduceMotion)
                        } label: {
                            Text("· Next: \(event.title) at \(start.formatted(date: .omitted, time: .shortened))")
                                .lineLimit(1)
                        }
                        .buttonStyle(.plain)
                        .help("Open Calendar")
                    }
                }
                .font(Paper.Typography.caption)
                .foregroundStyle(Paper.inkMuted)
            }
            Text(store.home?.greeting ?? greeting(at: now))
                .font(Fonts.greetingSerif(size: 31))
                .accessibilityAddTraits(.isHeader)
                .padding(.leading, 41)
        }
    }

    private func greeting(at date: Date) -> String {
        switch Calendar.current.component(.hour, from: date) {
        case 0..<12: "Good morning."
        case 12..<18: "Good afternoon."
        default: "Good evening."
        }
    }

    private func attentionPanel(scroll: ScrollViewProxy) -> some View {
        let items = attention
        return HStack(alignment: .top, spacing: 16) {
            VStack(alignment: .leading, spacing: 5) {
                Text("Needs you")
                    .font(Paper.Typography.label)
                    .accessibilityAddTraits(.isHeader)
                    .padding(.bottom, 4)
                ForEach(items) { item in
                    Button {
                        store.selectedAttentionID = item.id
                        withAnimation(reduceMotion ? nil : .easeOut(duration: 0.14)) {
                            scroll.scrollTo(item.id, anchor: .top)
                        }
                    } label: {
                        Label(item.title, systemImage: item.icon)
                            .lineLimit(2)
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .padding(8)
                            .background(
                                store.selectedAttentionID == item.id ? Paper.selected : .clear,
                                in: RoundedRectangle(cornerRadius: Paper.radiusSM))
                    }
                    .buttonStyle(.plain)
                }
            }
            .frame(idealWidth: 210, maxWidth: 210)
            .layoutPriority(-1)

            VStack(alignment: .leading, spacing: 10) {
                ForEach(items) { item in
                    attentionCard(item)
                        .overlay {
                            if store.selectedAttentionID == item.id {
                                RoundedRectangle(cornerRadius: Paper.radiusLG)
                                    .strokeBorder(Paper.borderFocus)
                                    .allowsHitTesting(false)
                            }
                        }
                        .id(item.id)
                }
                suggestions.padding(.top, 12)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .environment(\.replyType, ReplyType(compact: false))
        }
    }

    @ViewBuilder
    private func attentionCard(_ item: Attention) -> some View {
        if let approval = item.approval {
            ApprovalCard(companion: companion, approval: approval) { approved in
                _ = companion.decide(approval.id, approved: approved)
            }
        } else if let setup = item.setup {
            SetupCard(companion: companion, setup: setup)
        } else {
            StoneCard {
                VStack(alignment: .leading, spacing: 5) {
                    Text(item.title).font(Paper.Typography.label)
                    if let subtitle = item.subtitle {
                        Text(subtitle).foregroundStyle(Paper.inkSecondary)
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
            }
        }
    }

    private var suggestions: some View {
        let prompts = store.home?.suggested ?? []
        return VStack(alignment: .leading, spacing: 8) {
            Text("Suggested")
                .font(Paper.Typography.label)
                .accessibilityAddTraits(.isHeader)
            ForEach(prompts.isEmpty ? Self.starters : prompts) { item in
                Button(item.title) { send(item.prompt, chips: []) }
                    .buttonStyle(StoneSecondaryButtonStyle())
                    .disabled(companion.inputPurpose != .ask)
            }
        }
    }

    private static let starters = [
        SuggestedPrompt(
            id: "read-project-file", title: "Read a project file",
            prompt: "Summarize the key files in my workspace."),
        SuggestedPrompt(
            id: "set-timer", title: "Set a timer",
            prompt: "Remind me in 15 minutes to check back in.")
    ]

    private func send(_ prompt: String, chips: [ComposerChip]) {
        store.activeSection = .chat
        onSendPrompt(prompt, chips)
    }
}
