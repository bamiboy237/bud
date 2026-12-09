import SwiftUI

@MainActor
private final class CalendarEventDraft: ObservableObject {
    @Published var isOpen = false
    @Published var title = ""
    @Published var start = Date()
    @Published var end = Date()
    @Published var saving = false
    @Published var error: String?
}

@MainActor
struct CalendarDrawerView: View {
    let store: RedesignStore

    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @StateObject private var draft = CalendarEventDraft()

    private let hourHeight: CGFloat = 56
    private var calendar: Calendar { .current }
    private var date: Date { store.selectedCalendarDate }
    private var day: CalendarDayResponse? {
        let formatter = DateFormatter()
        formatter.locale = Locale(identifier: "en_US_POSIX")
        formatter.dateFormat = "yyyy-MM-dd"
        guard store.calendarDay?.date == formatter.string(from: date) else { return nil }
        return store.calendarDay
    }

    var body: some View {
        StoneDockedInspectorShell(
            title: "Calendar", onClose: { store.closeInspector(reduceMotion: reduceMotion) }
        ) {
            VStack(alignment: .leading, spacing: 12) {
                navigation
                StoneRowDivider()
                if day == nil && store.isLoadingCalendar {
                    ProgressView().controlSize(.small).accessibilityLabel("Loading calendar")
                } else if let day {
                    if day.events.isEmpty {
                        Text("No events scheduled.")
                            .font(Paper.Typography.caption)
                            .foregroundStyle(Paper.inkMuted)
                    }
                    eventForm
                    TimelineView(.everyMinute) { timeline(now: $0.date, events: day.events) }
                }
                if let error = draft.error ?? store.lastError {
                    Text(error).font(Paper.Typography.caption).foregroundStyle(Paper.errorInk)
                }
            }
            .padding(14)
        }
        .task(id: calendar.startOfDay(for: date)) { await store.refreshCalendar(date: date) }
    }

    private var navigation: some View {
        HStack(spacing: 4) {
            Button("Now") { select(Date()) }
                .buttonStyle(StoneSecondaryButtonStyle())
            stepButton(-1, icon: "chevron.left", label: "Previous day")
            Text(dateLabel)
                .font(Paper.Typography.label)
                .lineLimit(1)
            stepButton(1, icon: "chevron.right", label: "Next day")
            Spacer(minLength: 2)
            if let day {
                Text(day.connected ? day.calendarName : "Local calendar")
                    .font(Paper.Typography.caption)
                    .foregroundStyle(Paper.inkMuted)
                    .lineLimit(1)
            }
        }
        .disabled(draft.saving)
    }

    private var dateLabel: String {
        let formatted = date.formatted(.dateTime.month(.abbreviated).day())
        return calendar.isDateInToday(date) ? "Today, \(formatted)" : formatted
    }

    private func stepButton(_ offset: Int, icon: String, label: String) -> some View {
        Button {
            if let next = calendar.date(byAdding: .day, value: offset, to: date) { select(next) }
        } label: {
            Image(systemName: icon).padding(4)
        }
        .buttonStyle(.plain)
        .accessibilityLabel(label)
    }

    private func select(_ newDate: Date) {
        guard !calendar.isDate(date, inSameDayAs: newDate) else { return }
        draft.isOpen = false
        draft.error = nil
        store.selectedCalendarDate = newDate
    }

    private var eventForm: some View {
        DisclosureGroup(isExpanded: $draft.isOpen) {
            VStack(alignment: .leading, spacing: 8) {
                TextField("Title", text: $draft.title)
                DatePicker("Start", selection: $draft.start, displayedComponents: .hourAndMinute)
                DatePicker("End", selection: $draft.end, displayedComponents: .hourAndMinute)
                Button(draft.saving ? "Adding…" : "Add event") { Task { await addEvent() } }
                    .buttonStyle(StonePrimaryButtonStyle())
                    .disabled(draft.title.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
                              || draft.end <= draft.start)
            }
            .padding(.top, 8)
            .disabled(draft.saving)
        } label: {
            Label("Add event", systemImage: "plus").font(Paper.Typography.label)
        }
        .onChange(of: draft.isOpen) { _, open in
            if open && draft.title.isEmpty {
                draft.start = hour(9)
                draft.end = hour(10)
            }
        }
    }

    private func addEvent() async {
        let title = draft.title.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !draft.saving, !title.isEmpty, draft.end > draft.start else { return }
        draft.saving = true
        draft.error = nil
        defer { draft.saving = false }
        let formatter = ISO8601DateFormatter()
        do {
            let payload: [String: String] = [
                "title": title,
                "start_iso": formatter.string(from: draft.start),
                "end_iso": formatter.string(from: draft.end),
            ]
            _ = try await Companion.shared.sendAuthenticatedData(
                "POST", "calendar/events", body: try JSONEncoder().encode(payload))
            draft.title = ""
            draft.isOpen = false
            await store.refreshCalendar(date: date)
            await store.refreshHome()
        } catch {
            draft.error = "Couldn’t add the event. Try again."
        }
    }

    private struct TimedEvent {
        let event: CalendarEventItem
        let start: Date
        let end: Date
    }

    private struct PositionedEvent {
        let event: TimedEvent
        let lane: Int
    }

    private func timeline(now: Date, events: [CalendarEventItem]) -> some View {
        let start = hour(8)
        let end = hour(20)
        let timed = events.compactMap { event -> TimedEvent? in
            guard let begins = Self.eventDate(event.startISO), let ends = Self.eventDate(event.endISO),
                  begins < ends else { return nil }
            return TimedEvent(event: event, start: begins, end: ends)
        }.sorted { $0.start < $1.start }
        let visible = timed.filter { $0.start < end && $0.end > start }
        let outside = timed.filter { $0.start >= end || $0.end <= start }
        var laneEnds: [CGFloat] = []
        let positioned = visible.map { event in
            let top = max(0, offset(event.start))
            let bottom = min(12 * hourHeight, offset(event.end))
            if let lane = laneEnds.firstIndex(where: { $0 <= top }) {
                laneEnds[lane] = max(top + 23, bottom)
                return PositionedEvent(event: event, lane: lane)
            }
            laneEnds.append(max(top + 23, bottom))
            return PositionedEvent(event: event, lane: laneEnds.count - 1)
        }
        let laneCount = max(laneEnds.count, 1)
        return VStack(alignment: .leading, spacing: 8) {
            GeometryReader { geometry in
                let laneWidth = max(1, (geometry.size.width - 54) / CGFloat(laneCount))
                ZStack(alignment: .topLeading) {
                    ForEach(8...20, id: \.self) { value in
                        HStack(spacing: 8) {
                            Text(hour(value).formatted(.dateTime.hour()))
                                .font(Paper.Typography.caption)
                                .foregroundStyle(Paper.inkMuted)
                                .frame(width: 46, alignment: .trailing)
                            Paper.hairline.frame(height: 1)
                        }
                        .offset(y: CGFloat(value - 8) * hourHeight)
                    }
                    ForEach(positioned, id: \.event.event.id) { item in
                        let event = item.event
                        let top = max(0, offset(event.start))
                        let bottom = min(12 * hourHeight, offset(event.end))
                        let height = max(22, bottom - top - 1)
                        eventLabel(event, showTime: height >= 38)
                            .frame(width: max(1, laneWidth - 2), height: height, alignment: .topLeading)
                            .clipped()
                            .offset(x: 54 + CGFloat(item.lane) * laneWidth, y: top + 7)
                    }
                    if calendar.isDateInToday(date), now >= start, now <= end {
                        nowLine(now).offset(x: 48, y: offset(now) + 1)
                    }
                }
            }
            .frame(height: 12 * hourHeight + 24)
            ForEach(outside, id: \.event.id) { event in
                eventLabel(event, showTime: true)
            }
        }
    }

    private func nowLine(_ now: Date) -> some View {
        HStack(spacing: 0) {
            Circle().frame(width: 6, height: 6)
            Rectangle().frame(height: 1)
            Text(now.formatted(date: .omitted, time: .shortened))
                .font(Paper.Typography.caption)
                .padding(.leading, 4)
                .background(Paper.canvas)
        }
        .padding(.trailing, 48)
        .foregroundStyle(Paper.nowRed)
        .allowsHitTesting(false)
    }

    private func eventLabel(_ event: TimedEvent, showTime: Bool) -> some View {
        let range = "\(event.start.formatted(date: .omitted, time: .shortened))–\(event.end.formatted(date: .omitted, time: .shortened))"
        let shape = RoundedRectangle(cornerRadius: Paper.radiusSM)
        return VStack(alignment: .leading, spacing: 1) {
            Text(event.event.title).font(Paper.Typography.label).lineLimit(1)
            if showTime {
                Text(range).font(Paper.Typography.caption).foregroundStyle(Paper.inkSecondary)
                    .lineLimit(1)
            }
        }
        .padding(.horizontal, 6)
        .padding(.vertical, 3)
        .frame(maxWidth: .infinity, maxHeight: showTime ? .infinity : nil, alignment: .topLeading)
        .background(Paper.elevated, in: shape)
        .overlay { shape.strokeBorder(Paper.hairline) }
        .help("\(event.event.title) · \(range)")
        .accessibilityLabel("\(event.event.title), \(range)")
    }

    private func hour(_ value: Int) -> Date {
        calendar.date(bySettingHour: value, minute: 0, second: 0, of: date) ?? date
    }

    private func offset(_ instant: Date) -> CGFloat {
        if instant <= hour(8) { return 0 }
        if instant >= hour(20) { return 12 * hourHeight }
        let time = calendar.dateComponents([.hour, .minute], from: instant)
        return (CGFloat((time.hour ?? 8) - 8) + CGFloat(time.minute ?? 0) / 60) * hourHeight
    }

    static func eventDate(_ value: String) -> Date? {
        let formatter = ISO8601DateFormatter()
        formatter.formatOptions.insert(.withFractionalSeconds)
        if let date = formatter.date(from: value) { return date }
        formatter.formatOptions.remove(.withFractionalSeconds)
        return formatter.date(from: value)
    }
}
