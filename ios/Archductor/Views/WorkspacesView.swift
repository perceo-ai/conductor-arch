import ArchcarKit
import SwiftUI

struct WorkspacesView: View {
    @Environment(AppModel.self) private var model
    @Environment(\.palette) private var palette
    @State private var creatingIn: RepositorySummary?
    @State private var addingRepository = false

    var body: some View {
        NavigationStack {
            content
                .archductorScreen()
                .navigationTitle(model.activeDaemon?.label ?? "Archductor")
                .navigationBarTitleDisplayMode(.large)
                .toolbar {
                    if model.workspaces != nil {
                        ToolbarItem(placement: .topBarTrailing) {
                            Button {
                                addingRepository = true
                            } label: {
                                Image(systemName: "folder.badge.plus")
                            }
                            .tint(palette.textStrong)
                            .accessibilityLabel("Add repository")
                        }
                    }
                }
                .sheet(item: $creatingIn) { repository in
                    NewWorkspaceSheet(repository: repository)
                }
                .sheet(isPresented: $addingRepository) {
                    AddRepositorySheet()
                }
        }
    }

    @ViewBuilder
    private var content: some View {
        if model.activeDaemon == nil {
            EmptyStateView(
                title: "No daemon paired",
                systemImage: "antenna.radiowaves.left.and.right",
                detail: "Pair with the Archductor desktop app from the More tab.")
        } else if let error = model.connectionError {
            EmptyStateView(
                title: "Not connected",
                systemImage: "wifi.exclamationmark",
                detail: error,
                action: (
                    label: "Try again",
                    run: {
                        guard let daemon = model.activeDaemon else { return }
                        Task { await model.activate(daemon) }
                    }
                ))
        } else if let store = model.workspaces {
            WorkspaceList(store: store, creatingIn: $creatingIn)
        } else {
            VStack(spacing: 8) {
                ProgressView().tint(palette.textMuted)
                Text("Connecting…").font(Typeface.secondary).foregroundStyle(palette.textMuted)
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .background(palette.bg)
        }
    }
}

/// Repository headings with workspace cards under them.
///
/// A `List` is not used here: its cell chrome — inset grouped fills, chevrons,
/// separators — is exactly the system look the desktop does not have, and
/// overriding each piece costs more than laying the rows out directly.
struct WorkspaceList: View {
    @Environment(\.palette) private var palette
    let store: WorkspacesStore
    @Binding var creatingIn: RepositorySummary?

    var body: some View {
        ScrollView {
            LazyVStack(alignment: .leading, spacing: Metrics.sectionSpacing, pinnedViews: []) {
                if store.isStale { StaleBanner(isDisconnected: store.isDisconnected, cause: store.lastError) }

                ForEach(store.groups) { group in
                    section(
                        title: group.repository.name,
                        trailing: "\(group.repository.activeWorkspaces) active",
                        workspaces: group.workspaces,
                        newWorkspaceIn: group.repository)
                }

                if !store.orphanedWorkspaces.isEmpty {
                    // Their repository is missing from the inventory; hiding
                    // them would make a workspace disappear with no explanation.
                    section(
                        title: "Repository missing", trailing: nil,
                        workspaces: store.orphanedWorkspaces, newWorkspaceIn: nil)
                }
            }
            .padding(.horizontal, Metrics.pageInset)
            .padding(.vertical, 8)
        }
        .archductorScreen()
        .refreshable { await store.refresh() }
        .overlay {
            if store.groups.isEmpty && store.orphanedWorkspaces.isEmpty && !store.isStale {
                EmptyStateView(
                    title: "No repositories", systemImage: "folder",
                    detail: "Add one with the button in the top right.")
            }
        }
    }

    @ViewBuilder
    private func section(
        title: String, trailing: String?, workspaces: [WorkspaceSummary],
        newWorkspaceIn repository: RepositorySummary?
    ) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            SectionHeading(text: title, trailing: trailing)
            VStack(spacing: 0) {
                ForEach(workspaces) { workspace in
                    NavigationLink {
                        WorkspaceDetailView(workspace: workspace)
                    } label: {
                        WorkspaceRow(workspace: workspace)
                    }
                    .buttonStyle(RowButtonStyle())
                    .contextMenu {
                        if workspace.status == "archived" {
                            Button("Restore") { Task { await store.restore(workspace) } }
                        } else {
                            Button("Archive", role: .destructive) {
                                Task { await store.archive(workspace, removeWorktree: false) }
                            }
                        }
                    }
                    if repository != nil || workspace.id != workspaces.last?.id {
                        RowDivider(leading: WorkspaceRow.textInset)
                    }
                }
                if let repository {
                    Button {
                        creatingIn = repository
                    } label: {
                        ActionRowLabel(
                            title: "New workspace", systemImage: "plus",
                            textInset: WorkspaceRow.textInset)
                    }
                    .buttonStyle(RowButtonStyle())
                }
            }
            .rowGroup()
        }
    }
}

struct WorkspaceRow: View {
    @Environment(\.palette) private var palette
    let workspace: WorkspaceSummary

    private static let dotSize: CGFloat = 8
    private static let dotSpacing: CGFloat = 12
    /// Where the row's text starts, so dividers line up with it.
    static let textInset = Metrics.rowInset + dotSize + dotSpacing

    private var status: WorkspaceStatusKind { WorkspaceStatusKind.kind(for: workspace) }

    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: Self.dotSpacing) {
            // On the name's baseline, not centred on the row, so a two-line
            // row still reads as one status per name.
            StatusDot(status: status, size: Self.dotSize)
                .alignmentGuide(.firstTextBaseline) { $0[.bottom] + 2 }
            VStack(alignment: .leading, spacing: 4) {
                HStack(alignment: .firstTextBaseline, spacing: 8) {
                    Text(workspace.name)
                        .font(Typeface.bodyStrong)
                        .foregroundStyle(palette.textStrong)
                    Spacer(minLength: 6)
                    Text(RelativeTime.format(epochSecondsString: workspace.updatedAt))
                        .font(Typeface.micro)
                        .foregroundStyle(palette.textQuiet)
                }
                HStack(spacing: 10) {
                    Text(workspace.branch)
                        .font(Typeface.monoSmall)
                        .foregroundStyle(palette.textMuted)
                        .truncationMode(.middle)
                    Spacer(minLength: 0)
                    facts.layoutPriority(1)
                }
            }
            .lineLimit(1)
        }
        .padding(.horizontal, Metrics.rowInset)
        .padding(.vertical, Metrics.rowPadding)
        .frame(maxWidth: .infinity, alignment: .leading)
        .contentShape(Rectangle())
    }

    /// Plain text for what is merely true; a chip only for what wants a human.
    private var facts: some View {
        HStack(spacing: 8) {
            if let activity = WorkspaceActivity.activity(for: workspace) {
                Label("\(activity.count)", systemImage: "bolt.fill")
                    .labelStyle(CompactLabelStyle())
                    .foregroundStyle(palette.success)
                    .accessibilityLabel(activity.title)
            }
            if workspace.changedFiles > 0, workspace.diffAdditions + workspace.diffDeletions == 0 {
                // Untracked and binary files count no lines, and "+0 −0" reads
                // as no change.
                Text("\(workspace.changedFiles) changed").foregroundStyle(palette.textMuted)
            } else if workspace.changedFiles > 0 {
                HStack(spacing: 4) {
                    Text("+\(workspace.diffAdditions)").foregroundStyle(palette.diffAdd)
                    Text("−\(workspace.diffDeletions)").foregroundStyle(palette.diffDelete)
                }
            }
            if let number = workspace.pullRequestNumber {
                Label("#\(number)", systemImage: "arrow.triangle.pull")
                    .labelStyle(CompactLabelStyle())
                    .foregroundStyle(palette.textMuted)
            }
            if workspace.blockedTasks > 0 {
                TintChip(text: "\(workspace.blockedTasks) blocked", kind: .negative)
            }
            if workspace.awaitingInput {
                TintChip(text: "Needs you", kind: .warning)
            }
        }
        .font(Typeface.micro.monospacedDigit())
    }
}

private struct CompactLabelStyle: LabelStyle {
    func makeBody(configuration: Configuration) -> some View {
        HStack(spacing: 3) {
            configuration.icon.imageScale(.small)
            configuration.title
        }
    }
}
