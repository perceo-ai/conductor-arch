import ArchcarKit
import SwiftUI

/// A page's title and the line under it, as the desktop heads its pages.
struct PageHeader<Trailing: View>: View {
    @Environment(\.palette) private var palette
    let title: String
    let detail: String
    @ViewBuilder let trailing: Trailing

    var body: some View {
        HStack(alignment: .center, spacing: ShellMetrics.gap) {
            VStack(alignment: .leading, spacing: ShellMetrics.hair) {
                Text(title)
                    .font(Typeface.title)
                    .foregroundStyle(palette.textStrong)
                    .accessibilityAddTraits(.isHeader)
                Text(detail)
                    .font(Typeface.secondary)
                    .foregroundStyle(palette.textMuted)
            }
            .lineLimit(1)
            Spacer(minLength: ShellMetrics.gap)
            trailing
        }
        .padding(.horizontal, ShellMetrics.gap)
        .padding(.vertical, ShellMetrics.gap)
    }
}

extension PageHeader where Trailing == EmptyView {
    init(title: String, detail: String) {
        self.init(title: title, detail: detail) { EmptyView() }
    }
}

/// What changed in a workspace, as line counts.
private struct DiffCounts: View {
    @Environment(\.palette) private var palette
    let workspace: WorkspaceSummary

    var body: some View {
        HStack(spacing: ShellMetrics.tight) {
            Text("+\(workspace.diffAdditions)").foregroundStyle(palette.diffAdd)
            Text("\u{2212}\(workspace.diffDeletions)").foregroundStyle(palette.diffDelete)
        }
        .font(Typeface.monoSmall)
    }
}

private extension WorkspaceSummary {
    var hasDiff: Bool { diffAdditions + diffDeletions > 0 }
}

// MARK: Dashboard

/// Every workspace, in a column for what it is waiting on.
///
/// The desktop lays its five columns across the window. A phone shows two or
/// three at a time and scrolls sideways through the rest.
struct DashboardPage: View {
    @Environment(ShellState.self) private var shell
    @Environment(\.palette) private var palette
    let store: WorkspacesStore

    var body: some View {
        VStack(spacing: 0) {
            PageHeader(title: "Dashboard", detail: "Every workspace, by what it is waiting on")
            BarRule()
            if store.repositories.isEmpty {
                EmptyStateView(
                    title: "No repositories yet", systemImage: AppIcon.dashboard.rawValue,
                    detail: "Add a local repository or clone one to create your first workspace and start running agents.")
            } else {
                columns
            }
        }
        .background(palette.bg)
        .refreshable { await store.refresh() }
    }

    private var columns: some View {
        let staged = Dictionary(grouping: store.workspaces) { WorkspaceStage.of($0) }
        return ScrollView(.horizontal, showsIndicators: false) {
            HStack(alignment: .top, spacing: ShellMetrics.gap) {
                ForEach(WorkspaceStage.columns, id: \.self) { stage in
                    DashboardColumn(stage: stage, workspaces: staged[stage] ?? []) { workspace in
                        shell.open(workspace: workspace)
                    }
                }
            }
            .padding(ShellMetrics.gap)
            .keepsScroll("dashboard", in: shell.scroll)
        }
    }
}

private struct DashboardColumn: View {
    @Environment(ShellState.self) private var shell
    @Environment(\.palette) private var palette
    let stage: WorkspaceStage
    let workspaces: [WorkspaceSummary]
    let open: (WorkspaceSummary) -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: ShellMetrics.tight) {
            HStack(spacing: ShellMetrics.tight) {
                Circle()
                    .fill(Color(components: stage.color(in: palette)))
                    .frame(width: ShellMetrics.dot, height: ShellMetrics.dot)
                Text(stage.title).font(Typeface.secondaryStrong).foregroundStyle(palette.textStrong)
                Text(String(workspaces.count)).font(Typeface.secondary).foregroundStyle(palette.textMuted)
            }
            .frame(height: ShellMetrics.sectionHeader)
            .accessibilityElement(children: .ignore)
            .accessibilityLabel("\(stage.title), \(workspaces.count)")
            .accessibilityAddTraits(.isHeader)

            ScrollView {
                LazyVStack(alignment: .leading, spacing: ShellMetrics.tight) {
                    if workspaces.isEmpty {
                        Text(stage.emptyText)
                            .font(Typeface.secondary)
                            .foregroundStyle(palette.textQuiet)
                            .padding(.vertical, ShellMetrics.tight)
                    }
                    ForEach(workspaces) { workspace in
                        DashboardCard(workspace: workspace) { open(workspace) }
                    }
                }
                .keepsScroll("dashboard-\(stage)", in: shell.scroll)
            }
        }
        .frame(width: ShellMetrics.sidebarWidth(compact: true), alignment: .leading)
    }
}

/// One workspace on the Dashboard: where its branch stands, its name, what
/// changed, and the desktop's badges in the desktop's order.
private struct DashboardCard: View {
    @Environment(\.palette) private var palette
    let workspace: WorkspaceSummary
    let open: () -> Void

    private var state: GitStateKind { GitStateKind.kind(for: workspace) }

    var body: some View {
        Button(action: open) {
            VStack(alignment: .leading, spacing: ShellMetrics.tight) {
                HStack(spacing: ShellMetrics.gap) {
                    Glyph(state.symbolName)
                        .font(.system(size: ShellMetrics.icon))
                        .foregroundStyle(Color(components: state.color(in: palette)))
                    Text(DisplayName.workspace(workspace.name))
                        .font(Typeface.bodyStrong)
                        .foregroundStyle(palette.textStrong)
                        .lineLimit(1)
                }
                if workspace.hasDiff {
                    DiffCounts(workspace: workspace)
                } else {
                    Text(state.title(pullRequest: workspace.pullRequestNumber))
                        .font(Typeface.secondary)
                        .foregroundStyle(palette.textMuted)
                        .lineLimit(1)
                }
                let badges = Self.badges(for: workspace)
                if !badges.isEmpty {
                    Text(badges.joined(separator: " · "))
                        .font(Typeface.micro)
                        .foregroundStyle(palette.textMuted)
                        .lineLimit(2)
                        .multilineTextAlignment(.leading)
                }
            }
            .padding(ShellMetrics.gap)
            .frame(maxWidth: .infinity, alignment: .leading)
            .panel(fill: \.raised, radius: ShellMetrics.rowRadius)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityIdentifier("dashboard-\(workspace.name)")
    }

    /// The desktop's badges, in its order: agents, the run, tasks, the pull
    /// request, files, todos.
    static func badges(for workspace: WorkspaceSummary) -> [String] {
        var badges: [String] = []
        if workspace.activeSessions > 0 {
            badges.append(workspace.activeSessions == 1 ? "1 agent" : "\(workspace.activeSessions) agents")
        }
        if workspace.runRunning { badges.append("Run live") }
        if workspace.blockedTasks > 0 {
            badges.append("\(workspace.blockedTasks) blocked")
        } else if workspace.openTasks > 0 {
            badges.append(workspace.openTasks == 1 ? "1 task" : "\(workspace.openTasks) tasks")
        }
        if let number = workspace.pullRequestNumber { badges.append("#\(number)") }
        if workspace.changedFiles > 0 {
            badges.append(workspace.changedFiles == 1 ? "1 file" : "\(workspace.changedFiles) files")
        }
        if workspace.openTodos > 0 {
            badges.append(workspace.openTodos == 1 ? "1 todo" : "\(workspace.openTodos) todos")
        }
        return badges
    }
}

// MARK: History

/// Every workspace, archived ones included, most urgent first.
struct HistoryPage: View {
    @Environment(ShellState.self) private var shell
    @Environment(\.palette) private var palette
    let store: WorkspacesStore

    var body: some View {
        let filter = shell.historyFilter
        let shown = filter.apply(to: store.workspaces)
        VStack(spacing: 0) {
            PageHeader(title: "History", detail: "Every workspace, archived ones included") {
                HStack(spacing: ShellMetrics.hair) {
                    ForEach(HistoryFilter.allCases) { item in
                        let selected = filter == item
                        Button {
                            shell.historyFilter = item
                        } label: {
                            Text(item.rawValue)
                                .font(selected ? Typeface.secondaryStrong : Typeface.secondary)
                                .foregroundStyle(selected ? palette.textStrong : palette.textMuted)
                                .padding(.horizontal, ShellMetrics.gap)
                                .frame(height: ShellMetrics.sectionHeader)
                                .background(
                                    selected ? palette.selected : .clear,
                                    in: RoundedRectangle(
                                        cornerRadius: ShellMetrics.rowRadius, style: .continuous))
                                .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                        .accessibilityAddTraits(selected ? .isSelected : [])
                    }
                }
            }
            BarRule()
            if shown.isEmpty {
                EmptyStateView(
                    title: filter.emptyTitle, systemImage: AppIcon.history.rawValue,
                    detail: filter.emptyDetail)
            } else {
                ScrollView {
                    LazyVStack(spacing: 0) {
                        ForEach(shown) { workspace in
                            HistoryRow(workspace: workspace, store: store) {
                                shell.open(workspace: workspace)
                            }
                            Rectangle().fill(palette.border).frame(height: ShellMetrics.border)
                        }
                    }
                    .rowsMove(shown.map(\.id))
                    .keepsScroll("history-\(filter.rawValue)", in: shell.scroll)
                }
                .refreshable { await store.refresh() }
            }
        }
        .background(palette.bg)
        // A refused Restore says why; the row alone would just stay archived.
        .alert(
            "Restore failed",
            isPresented: Binding(
                get: { store.restoreError != nil },
                set: { if !$0 { store.restoreError = nil } })
        ) {
            Button("OK", role: .cancel) {}
        } message: {
            Text(store.restoreError ?? "")
        }
    }
}

private struct HistoryRow: View {
    @Environment(\.palette) private var palette
    let workspace: WorkspaceSummary
    let store: WorkspacesStore
    let open: () -> Void

    var body: some View {
        let stage = WorkspaceStage.of(workspace) ?? .ready
        HStack(spacing: ShellMetrics.gap) {
            Button(action: open) {
                HStack(spacing: ShellMetrics.gap) {
                    Circle()
                        .fill(Color(components: stage.color(in: palette)))
                        .frame(width: ShellMetrics.dot, height: ShellMetrics.dot)
                    VStack(alignment: .leading, spacing: ShellMetrics.hair) {
                        Text(DisplayName.workspace(workspace.name))
                            .font(Typeface.bodyStrong)
                            .foregroundStyle(palette.textStrong)
                        Text("\(workspace.repositoryName) · \(workspace.branch) · \(stage.title)")
                            .font(Typeface.secondary)
                            .foregroundStyle(palette.textMuted)
                    }
                    .lineLimit(1)
                    Spacer(minLength: ShellMetrics.gap)
                    if workspace.hasDiff { DiffCounts(workspace: workspace) }
                    if workspace.openTodos > 0 {
                        Text(workspace.openTodos == 1 ? "1 todo" : "\(workspace.openTodos) todos")
                            .font(Typeface.micro)
                            .foregroundStyle(palette.textMuted)
                    }
                    Text(RelativeTime.format(epochSecondsString: workspace.updatedAt))
                        .font(Typeface.micro)
                        .foregroundStyle(palette.textQuiet)
                }
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityIdentifier("history-\(workspace.name)")

            if stage == .archived {
                Button("Restore") {
                    Task { _ = await store.restore(workspace) }
                }
                .font(Typeface.secondaryStrong)
                .tint(palette.accent)
                .disabled(store.isMutating)
            }
        }
        .padding(.horizontal, ShellMetrics.gap)
        .frame(minHeight: ShellMetrics.row + ShellMetrics.gap)
    }
}
