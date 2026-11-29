import SwiftUI

struct BackgroundItem: Identifiable, Equatable {
    enum Kind: String { case reminder, followUp = "follow_up", command }
    enum Status: String { case waiting, running }

    let id: Int
    let kind: Kind
    let title: String
    let status: Status
    let due: Date?

    init?(_ raw: [String: Any]) {
        guard let id = raw["id"] as? Int,
              let kind = (raw["kind"] as? String).flatMap(Kind.init(rawValue:)),
              let status = (raw["status"] as? String).flatMap(Status.init(rawValue:)),
              let title = raw["title"] as? String else { return nil }
        self.id = id
        self.kind = kind
        self.title = title
        self.status = status
        due = (raw["due"] as? String).flatMap(parseBudTimestamp)
    }

    func status(at now: Date) -> String {
        if status == .running { return "Running" }
        guard let due else { return "Waiting" }
        let seconds = due.timeIntervalSince(now)
        if seconds <= 0 { return "Due" }
        if seconds < 60 { return "in \(Int(seconds.rounded(.up)))s" }
        let minutes = Int((seconds / 60).rounded(.up))
        if minutes < 60 { return "in \(minutes)m" }
        if minutes < 1440 { return "in \(minutes / 60)h \(minutes % 60)m" }
        return "in \(minutes / 1440)d"
    }
}

struct BackgroundReport: Identifiable, Equatable {
    let id: URL
    let title: String
    var unread = true
}

enum BackgroundJobAction {
    case pause(RunningTask), stop(RunningTask), cancel(Int)

    var key: String {
        switch self {
        case .pause(let task), .stop(let task): "job:\(task.id)"
        case .cancel(let id): "item:\(id)"
        }
    }
}

struct BackgroundJobs {
    let tasks: [RunningTask]
    let items: [BackgroundItem]
    let reports: [BackgroundReport]

    var active: [RunningTask] {
        tasks.filter { $0.finishedAt == nil && !["completed", "done", "failed", "cancelled"].contains($0.status) }
    }

    private var runningTitles: [String] {
        active.filter { ["running", "stalled", "stopping"].contains($0.status) }.map(\.title)
            + items.filter { $0.status == .running }.map(\.title)
    }

    var isRunning: Bool { !runningTitles.isEmpty }

    func summary(at now: Date) -> String? {
        let running = runningTitles
        if running.count == 1 { return "1 running · \(running[0])" }
        if running.count > 1 { return "\(running.count) running in background" }
        if active.count + items.count > 1 { return "\(active.count + items.count) in background" }
        if let item = items.first { return "\(item.title) · \(item.status(at: now))" }
        if let task = active.first { return "\(task.title) · \(task.statusLabel)" }
        let unread = reports.filter(\.unread).count
        return unread == 0 ? nil : unread == 1 ? "1 report ready" : "\(unread) reports ready"
    }
}

extension RunningTask {
    var statusLabel: String {
        switch status {
        case "awaiting_approval": "Needs approval"
        case "stalled": "Needs attention"
        default: status.replacingOccurrences(of: "_", with: " ").capitalized
        }
    }
}

struct BackgroundJobsPill: View {
    let companion: Companion
    @StateObject private var open = Flag()

    private var jobs: BackgroundJobs {
        BackgroundJobs(tasks: companion.activeTasks, items: companion.backgroundItems, reports: companion.finishedReports)
    }

    var body: some View {
        let visible = jobs.summary(at: .now) != nil
        Group {
            if visible {
                TimelineView(.periodic(from: .now, by: 1)) { timeline in
                    Button { open.on = true } label: {
                        HStack(spacing: 7) {
                            Circle()
                                .fill(jobs.isRunning ? Paper.approveInk : Paper.inkSecondary)
                                .frame(width: 5, height: 5)
                                .accessibilityHidden(true)
                            Text(jobs.summary(at: timeline.date) ?? "")
                                .lineLimit(1)
                            Image(systemName: "chevron.right")
                                .font(.system(size: 8, weight: .semibold))
                                .accessibilityHidden(true)
                        }
                        .font(Paper.Typography.captionMedium)
                        .foregroundStyle(Paper.inkSecondary)
                        .padding(.horizontal, 10)
                        .padding(.vertical, 6)
                    }
                    .buttonStyle(PaperHit(shape: Capsule(), fill: Paper.recessed))
                    .overlay { Capsule().strokeBorder(Paper.borderSubtle, lineWidth: 0.5).allowsHitTesting(false) }
                    .popover(isPresented: $open.on, arrowEdge: .top) {
                        popover
                            .onAppear { companion.refreshBackgroundJobs() }
                    }
                }
            }
        }
        .onChange(of: visible) { _, visible in
            if !visible { open.on = false }
        }
    }

    private var popover: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text("Background jobs")
                .font(Paper.Typography.label)
                .accessibilityAddTraits(.isHeader)
            ScrollView {
                TimelineView(.periodic(from: .now, by: 1)) { timeline in
                    LazyVStack(spacing: 2) {
                        ForEach(jobs.active) { task in
                            BackgroundJobRow(title: task.title, status: task.progress ?? task.statusLabel) {
                                if task.status != "paused" {
                                    control("pause", label: "Pause queue", action: .pause(task))
                                }
                                control("stop", label: "Stop job", action: .stop(task))
                            }
                        }
                        ForEach(jobs.items) { item in
                            BackgroundJobRow(title: item.title, status: item.status(at: timeline.date)) {
                                control("xmark", label: "Cancel \(item.title)", action: .cancel(item.id))
                            }
                        }
                        ForEach(jobs.reports) { report in
                            BackgroundJobRow(title: report.title, status: report.unread ? "Report ready" : "Report") {
                                Button("Open") {
                                    open.on = false
                                    companion.openReport(report.id)
                                }
                                .buttonStyle(CardButton(kind: .secondary))
                            }
                        }
                    }
                }
            }
            .frame(maxHeight: 280)
        }
        .padding(14)
        .frame(width: 320)
        .fixedSize(horizontal: false, vertical: true)
        .background(.regularMaterial)
    }

    private func control(_ symbol: String, label: String, action: BackgroundJobAction) -> some View {
        Button { companion.changeBackgroundJob(action) } label: {
            Image(systemName: symbol).font(.system(size: 10, weight: .medium))
        }
        .buttonStyle(IconButton(size: 25))
        .disabled(companion.backgroundActions.contains(action.key))
        .help(label)
        .accessibilityLabel(label)
    }
}

private struct BackgroundJobRow<Controls: View>: View {
    let title: String
    let status: String
    @ViewBuilder var controls: () -> Controls
    @StateObject private var hovered = Flag()

    var body: some View {
        HStack(spacing: 8) {
            VStack(alignment: .leading, spacing: 3) {
                Text(title)
                    .font(Paper.Typography.callout)
                    .foregroundStyle(Paper.inkPrimary)
                    .lineLimit(2)
                Text(status)
                    .font(Paper.Typography.caption)
                    .foregroundStyle(Paper.inkSecondary)
                    .lineLimit(2)
            }
            Spacer(minLength: 4)
            HStack(spacing: 3, content: controls)
        }
        .padding(7)
        .background(hovered.on ? Paper.fillHover : .clear, in: RoundedRectangle(cornerRadius: Paper.radiusSM))
        .onHover { hovered.on = $0 }
    }
}
