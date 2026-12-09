import SwiftUI

struct StoneRail: View {
    var store: RedesignStore = .shared
    var activityID: String? = nil
    var showsBrowser = false

    var body: some View {
        let _ = AppearanceSettings.shared.revision
        VStack(spacing: 6) {
            section(.home, "house", "Home", "1", attention: !(store.home?.needsYou.isEmpty ?? true))
            section(.chat, "bubble.left", "Chat", "2")
            section(.routines, "clock.arrow.circlepath", "Routines", "3")
            Spacer(minLength: 8)
            if let activityID {
                item("waveform", "Activity", selected: store.inspector == .activity(activityID)) {
                    store.openInspector(.activity(activityID))
                }
            }
            if showsBrowser {
                item("globe", "Browser", selected: store.inspector == .browser) {
                    store.openInspector(.browser)
                }
            }
            section(.settings, "gearshape", "Settings", ",")
        }
        .padding(.vertical, 8)
        .frame(width: 52)
        .frame(maxHeight: .infinity)
        .background(Paper.recessed)
        .overlay(alignment: .trailing) { Paper.hairline.frame(width: 1) }
        .stoneAppearance()
    }

    private func section(
        _ section: AppSection, _ icon: String, _ title: String, _ key: KeyEquivalent,
        attention: Bool = false
    ) -> some View {
        item(icon, title, selected: store.activeSection == section, attention: attention) {
            store.activeSection = section
        }
        .keyboardShortcut(key, modifiers: .command)
    }

    private func item(
        _ icon: String, _ title: String, selected: Bool, attention: Bool = false,
        action: @escaping () -> Void
    ) -> some View {
        Button(action: action) {
            Image(systemName: icon)
                .font(.system(size: 16, weight: selected ? .semibold : .regular))
                .foregroundStyle(selected ? Paper.inkPrimary : Paper.inkSecondary)
                .frame(width: 36, height: 36)
                .overlay(alignment: .topTrailing) {
                    if attention {
                        Circle().fill(Paper.accent).frame(width: 5, height: 5).padding(4)
                    }
                }
        }
        .buttonStyle(PaperHit(shape: Circle(), fill: selected ? Paper.selected : .clear))
        .accessibilityLabel(title)
        .accessibilityAddTraits(selected ? .isSelected : [])
        .help(title)
    }
}

@MainActor
private final class StoneComposerInteraction: ObservableObject {
    @Published var selectedIndex = 0
    @Published var dismissed = false
    var insertedText: String?
    @Published var holdingVoice = false
}

struct StoneComposer: View {
    @Binding var text: String
    @Binding var chips: [ComposerChip]
    var store: RedesignStore = .shared
    var placeholder = "Ask Bud"
    var isRunning = false
    var isRecording = false
    var onAttach: (() -> Void)? = nil
    var onVoiceStart: (() -> Void)? = nil
    var onVoiceEnd: (() -> Void)? = nil
    var onStop: (() -> Void)? = nil
    var onSend: () -> Void

    @FocusState private var focused: Bool
    @StateObject private var interaction = StoneComposerInteraction()

    init(
        text: Binding<String>, chips: Binding<[ComposerChip]>, store: RedesignStore = .shared,
        placeholder: String = "Ask Bud", isRunning: Bool = false, isRecording: Bool = false,
        onAttach: (() -> Void)? = nil, onVoiceStart: (() -> Void)? = nil,
        onVoiceEnd: (() -> Void)? = nil, onStop: (() -> Void)? = nil,
        onSend: @escaping () -> Void
    ) {
        _text = text
        _chips = chips
        self.store = store
        self.placeholder = placeholder
        self.isRunning = isRunning
        self.isRecording = isRecording
        self.onAttach = onAttach
        self.onVoiceStart = onVoiceStart
        self.onVoiceEnd = onVoiceEnd
        self.onStop = onStop
        self.onSend = onSend
    }

    private var canSend: Bool {
        !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty || !chips.isEmpty
    }

    private var showsIntent: Bool {
        focused && !interaction.dismissed && (!store.intentSuggestions.isEmpty || !store.intentSlots.isEmpty)
    }

    var body: some View {
        let _ = AppearanceSettings.shared.revision
        HStack(spacing: 8) {
            if let onAttach {
                Button(action: onAttach) { Image(systemName: "paperclip") }
                    .buttonStyle(IconButton(size: 28))
                    .accessibilityLabel("Attach a file")
                    .help("Attach a file")
            }
            if !chips.isEmpty {
                if chips.count == 1 {
                    chipRow.frame(maxWidth: 220, alignment: .leading)
                        .fixedSize(horizontal: true, vertical: false)
                } else {
                    ScrollView(.horizontal) { chipRow }
                        .scrollIndicators(.hidden)
                        .frame(width: 220)
                        .fixedSize(horizontal: false, vertical: true)
                }
            }
            TextField(
                "", text: $text,
                prompt: Text(placeholder).foregroundStyle(Paper.placeholder)
            )
            .accessibilityLabel(placeholder)
            .textFieldStyle(.plain)
            .font(Paper.Typography.body)
            .focused($focused)
            .onSubmit(submit)
            .onKeyPress(.upArrow) { moveSelection(-1) }
            .onKeyPress(.downArrow) { moveSelection(1) }
            .onKeyPress(.escape) {
                guard showsIntent else { return .ignored }
                interaction.dismissed = true
                return .handled
            }
            if let onVoiceStart, let onVoiceEnd {
                voiceButton(start: onVoiceStart, end: onVoiceEnd)
            }
            Button(action: isRunning ? { onStop?() } : onSend) {
                Image(systemName: isRunning ? "stop.fill" : "arrow.up")
                    .font(.system(size: 13, weight: .semibold))
                    .foregroundStyle(isRunning || canSend ? Paper.ctaFg : Paper.inkMuted)
                    .frame(width: 30, height: 30)
            }
            .buttonStyle(PaperHit(shape: Circle(), fill: isRunning || canSend ? Paper.ctaBg : Paper.fillSubtle))
            .disabled(isRunning ? onStop == nil : !canSend)
            .accessibilityLabel(isRunning ? "Stop" : "Send")
            .help(isRunning ? "Stop" : "Send")
        }
        .padding(.horizontal, 9)
        .padding(.vertical, 7)
        .frame(minHeight: 50)
        .surface(RoundedRectangle(cornerRadius: 14), fill: Paper.elevated, border: Paper.borderStrong)
        .overlay(alignment: .top) {
            if showsIntent {
                GeometryReader { geometry in
                    IntentPopover(
                        suggestions: store.intentSuggestions, slots: store.intentSlots,
                        selectedIndex: interaction.selectedIndex, onSelect: insert)
                        .frame(width: geometry.size.width)
                        .fixedSize(horizontal: false, vertical: true)
                        .padding(.bottom, 6)
                        .frame(height: 0, alignment: .bottom)
                }
            }
        }
        .zIndex(showsIntent ? 1 : 0)
        .task(id: text) {
            guard !Task.isCancelled else { return }
            interaction.selectedIndex = 0
            if interaction.insertedText == text {
                interaction.insertedText = nil
                await store.fetchIntentSuggestions(query: "")
            } else {
                interaction.dismissed = false
                await store.fetchIntentSuggestions(query: text)
            }
        }
        .onDisappear { endVoice(onVoiceEnd) }
        .stoneAppearance()
    }

    private var chipRow: some View {
        HStack(spacing: 5) {
            ForEach(chips) { chip in
                InlineChip(chip: chip) { chips.removeAll { $0.id == chip.id } }
            }
        }
    }

    private func voiceButton(start: @escaping () -> Void, end: @escaping () -> Void) -> some View {
        Image(systemName: isRecording ? "waveform" : "mic")
            .font(.system(size: 14))
            .foregroundStyle(isRecording ? Paper.nowRed : Paper.inkSecondary)
            .frame(width: 28, height: 28)
            .background(isRecording ? Paper.fillPressed : Paper.fillSubtle, in: Circle())
            .contentShape(Circle())
            .gesture(DragGesture(minimumDistance: 0)
                .onChanged { _ in
                    guard !interaction.holdingVoice else { return }
                    interaction.holdingVoice = true
                    start()
                }
                .onEnded { _ in endVoice(end) })
            .accessibilityLabel(isRecording ? "Recording" : "Hold to talk")
            .accessibilityAddTraits(.isButton)
            .accessibilityAction {
                if interaction.holdingVoice {
                    endVoice(end)
                } else {
                    interaction.holdingVoice = true
                    start()
                }
            }
            .help("Hold to talk")
    }

    private func endVoice(_ end: (() -> Void)?) {
        guard interaction.holdingVoice else { return }
        interaction.holdingVoice = false
        end?()
    }

    private func moveSelection(_ offset: Int) -> KeyPress.Result {
        let count = store.intentSuggestions.count
        guard showsIntent, count > 0 else { return .ignored }
        interaction.selectedIndex = (interaction.selectedIndex + count + offset) % count
        return .handled
    }

    private func submit() {
        if showsIntent, store.intentSuggestions.indices.contains(interaction.selectedIndex) {
            insert(store.intentSuggestions[interaction.selectedIndex])
        } else if canSend, !isRunning {
            onSend()
        }
    }

    private func insert(_ suggestion: IntentSuggestion) {
        chips.append(ComposerChip(icon: suggestion.icon, text: suggestion.chipText, kind: suggestion.kind))
        if text != suggestion.insertText { interaction.insertedText = suggestion.insertText }
        text = suggestion.insertText
        interaction.dismissed = true
        focused = true
    }
}

struct InlineChip: View {
    let chip: ComposerChip
    let onRemove: () -> Void

    var body: some View {
        let _ = AppearanceSettings.shared.revision
        HStack(spacing: 5) {
            Label(chip.text, systemImage: chip.icon).lineLimit(1)
            Button(action: onRemove) {
                Image(systemName: "xmark")
                    .font(.system(size: 8, weight: .semibold))
                    .frame(width: 16, height: 16)
            }
            .buttonStyle(PaperHit(shape: Circle()))
            .accessibilityLabel("Remove \(chip.text)")
            .help("Remove \(chip.text)")
        }
        .font(Paper.Typography.captionMedium)
        .foregroundStyle(Paper.inkSecondary)
        .padding(.leading, 7)
        .padding(.trailing, 2)
        .padding(.vertical, 2)
        .background(Paper.fillSubtle, in: RoundedRectangle(cornerRadius: 6))
        .overlay { RoundedRectangle(cornerRadius: 6).strokeBorder(Paper.hairline) }
    }
}

struct IntentPopover: View {
    let suggestions: [IntentSuggestion]
    let slots: [String]
    let selectedIndex: Int
    let onSelect: (IntentSuggestion) -> Void

    var body: some View {
        let _ = AppearanceSettings.shared.revision
        VStack(alignment: .leading, spacing: 3) {
            if !slots.isEmpty {
                HStack(spacing: 5) {
                    ForEach(slots, id: \.self) { StoneBadge($0) }
                }
                .padding(.horizontal, 5)
            }
            if !suggestions.isEmpty {
                ScrollViewReader { proxy in
                    ScrollView {
                        VStack(spacing: 2) {
                            ForEach(Array(suggestions.enumerated()), id: \.element.id) { index, item in
                                suggestionButton(item, selected: index == selectedIndex)
                            }
                        }
                    }
                    .frame(height: min(CGFloat(suggestions.count) * 40, 200))
                    .onChange(of: selectedIndex) { _, index in
                        if suggestions.indices.contains(index) { proxy.scrollTo(suggestions[index].id) }
                    }
                }
            }
        }
        .padding(6)
        .surface(RoundedRectangle(cornerRadius: 12), fill: Paper.overlay)
    }

    private func suggestionButton(_ item: IntentSuggestion, selected: Bool) -> some View {
        Button { onSelect(item) } label: {
            HStack(spacing: 8) {
                Image(systemName: item.icon).frame(width: 20)
                    .foregroundStyle(Paper.accent)
                VStack(alignment: .leading, spacing: 1) {
                    Text(item.label).font(Paper.Typography.label).foregroundStyle(Paper.inkPrimary)
                    Text(item.detail).font(Paper.Typography.caption).foregroundStyle(Paper.inkSecondary)
                }
                .lineLimit(1)
                Spacer(minLength: 0)
            }
            .padding(.horizontal, 6)
            .frame(height: 38)
        }
        .buttonStyle(PaperHit(shape: RoundedRectangle(cornerRadius: 6),
                              fill: selected ? Paper.selected : .clear))
        .accessibilityAddTraits(selected ? .isSelected : [])
        .id(item.id)
    }
}

struct StoneSwitch: View {
    @Binding var isOn: Bool
    let label: String
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    init(isOn: Binding<Bool>, label: String = "Enabled") {
        _isOn = isOn
        self.label = label
    }

    var body: some View {
        let _ = AppearanceSettings.shared.revision
        Toggle(label, isOn: $isOn)
            .labelsHidden()
            .toggleStyle(StoneSwitchStyle(reduceMotion: reduceMotion))
            .stoneAppearance()
    }

    private struct StoneSwitchStyle: ToggleStyle {
        let reduceMotion: Bool

        func makeBody(configuration: Configuration) -> some View {
            Button {
                withAnimation(reduceMotion ? nil : .easeOut(duration: 0.14)) {
                    configuration.isOn.toggle()
                }
            } label: {
                Capsule()
                    .fill(configuration.isOn ? Paper.ctaBg : Paper.fillPressed)
                    .overlay(alignment: configuration.isOn ? .trailing : .leading) {
                        Circle()
                            .fill(configuration.isOn ? Paper.ctaFg : Paper.inkMuted)
                            .frame(width: 14, height: 14)
                            .padding(2)
                    }
                    .frame(width: 32, height: 18)
            }
            .buttonStyle(.plain)
            .accessibilityLabel { _ in configuration.label }
            .accessibilityValue(configuration.isOn ? "On" : "Off")
        }
    }
}

struct StoneSegmentedControl<Option: Hashable>: View {
    let options: [Option]
    @Binding var selection: Option
    var label: (Option) -> String

    var body: some View {
        let _ = AppearanceSettings.shared.revision
        HStack(spacing: 2) {
            ForEach(options, id: \.self) { option in
                Button { selection = option } label: {
                    Text(label(option))
                        .font(Paper.Typography.label)
                        .foregroundStyle(selection == option ? Paper.inkPrimary : Paper.inkSecondary)
                        .padding(.horizontal, 10)
                        .frame(height: 24)
                }
                .buttonStyle(PaperHit(shape: Capsule(), fill: selection == option ? Paper.elevated : .clear))
                .accessibilityAddTraits(selection == option ? .isSelected : [])
            }
        }
        .padding(3)
        .background(Paper.fillSubtle, in: Capsule())
        .overlay { Capsule().strokeBorder(Paper.hairline).allowsHitTesting(false) }
        .accessibilityElement(children: .contain)
        .stoneAppearance()
    }
}

struct StoneDockedInspectorShell<Content: View, Status: View>: View {
    let title: String
    var onBack: (() -> Void)?
    let onClose: () -> Void
    let content: Content
    let status: Status

    init(
        title: String, onBack: (() -> Void)? = nil, onClose: @escaping () -> Void,
        @ViewBuilder content: () -> Content, @ViewBuilder status: () -> Status
    ) {
        self.title = title
        self.onBack = onBack
        self.onClose = onClose
        self.content = content()
        self.status = status()
    }

    var body: some View {
        let _ = AppearanceSettings.shared.revision
        VStack(spacing: 0) {
            HStack(spacing: 6) {
                if let onBack {
                    Button(action: onBack) { Image(systemName: "chevron.left") }
                        .buttonStyle(IconButton())
                        .accessibilityLabel("Back")
                        .help("Back")
                }
                Text(title)
                    .font(Paper.Typography.h3)
                    .accessibilityAddTraits(.isHeader)
                Spacer()
                Button(action: onClose) { Image(systemName: "xmark") }
                    .buttonStyle(IconButton())
                    .accessibilityLabel("Close inspector")
                    .help("Close inspector")
            }
            .padding(.horizontal, 14)
            .frame(height: 48)
            StoneRowDivider()
            ScrollView {
                content.frame(maxWidth: .infinity, alignment: .leading)
            }
            .frame(maxHeight: .infinity)
            status
        }
        .frame(width: 360)
        .foregroundStyle(Paper.inkPrimary)
        .background(Paper.canvas)
        .overlay(alignment: .leading) { Paper.hairline.frame(width: 1) }
        .stoneAppearance()
    }
}

extension StoneDockedInspectorShell where Status == EmptyView {
    init(
        title: String, onBack: (() -> Void)? = nil, onClose: @escaping () -> Void,
        @ViewBuilder content: () -> Content
    ) {
        self.init(title: title, onBack: onBack, onClose: onClose, content: content) { EmptyView() }
    }
}

struct StoneCard<Content: View>: View {
    var padding: CGFloat = 14
    @ViewBuilder var content: () -> Content

    var body: some View {
        let _ = AppearanceSettings.shared.revision
        content()
            .padding(padding)
            .frame(maxWidth: .infinity, alignment: .leading)
            .foregroundStyle(Paper.inkPrimary)
            .surface(RoundedRectangle(cornerRadius: 12), lift: 0, fill: Paper.elevated)
            .stoneAppearance()
    }
}

struct StoneRowDivider: View {
    var body: some View {
        Rectangle().fill(Paper.hairline).frame(height: 1).accessibilityHidden(true)
    }
}

struct StoneBadge: View {
    let text: String
    let icon: String?
    let ink: Color
    let fill: Color

    init(_ text: String, icon: String? = nil, ink: Color = Paper.inkSecondary, fill: Color = Paper.fillSubtle) {
        self.text = text
        self.icon = icon
        self.ink = ink
        self.fill = fill
    }

    var body: some View {
        let _ = AppearanceSettings.shared.revision
        HStack(spacing: 4) {
            if let icon { Image(systemName: icon).accessibilityHidden(true) }
            Text(text)
        }
        .font(Paper.Typography.captionMedium)
        .foregroundStyle(ink)
        .padding(.horizontal, 6)
        .padding(.vertical, 3)
        .background(fill, in: Capsule())
    }
}

struct StoneButtonStyle: ButtonStyle {
    enum Kind { case primary, secondary, quiet }
    let kind: Kind

    func makeBody(configuration: Configuration) -> some View {
        Face(configuration: configuration, kind: kind)
    }

    private struct Face: View {
        let configuration: Configuration
        let kind: Kind
        @StateObject private var hover = Flag()
        @Environment(\.isEnabled) private var enabled

        var body: some View {
            let shape = RoundedRectangle(cornerRadius: Paper.radiusSM, style: .continuous)
            configuration.label
                .font(Paper.Typography.label)
                .foregroundStyle(ink)
                .padding(.horizontal, kind == .quiet ? 6 : 12)
                .frame(height: 26)
                .background {
                    switch kind {
                    case .primary: shape.fill(Paper.inkPrimary.opacity(highlighted ? 0.88 : 1))
                    case .secondary:
                        shape.fill(highlighted ? Paper.fillHover : Paper.fillSubtle)
                            .overlay(shape.strokeBorder(Paper.borderSubtle, lineWidth: 0.5))
                    case .quiet: shape.fill(highlighted ? Paper.fillHover : .clear)
                    }
                }
                .contentShape(shape)
                .modifier(PaperPress(pressed: enabled && configuration.isPressed))
                .pointerStyle(enabled ? .link : .default)
                .onHover { hover.on = $0 }
        }

        private var highlighted: Bool { enabled && hover.on }

        private var ink: AnyShapeStyle {
            switch kind {
            case .primary: AnyShapeStyle(Paper.canvas)
            case .secondary: AnyShapeStyle(Paper.inkPrimary)
            case .quiet: highlighted ? AnyShapeStyle(Paper.inkPrimary) : AnyShapeStyle(Paper.inkSecondary)
            }
        }
    }
}

struct StonePrimaryButtonStyle: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View {
        StoneButtonStyle(kind: .primary).makeBody(configuration: configuration)
    }
}

struct StoneSecondaryButtonStyle: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View {
        StoneButtonStyle(kind: .secondary).makeBody(configuration: configuration)
    }
}

struct StoneQuietButtonStyle: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View {
        StoneButtonStyle(kind: .quiet).makeBody(configuration: configuration)
    }
}
