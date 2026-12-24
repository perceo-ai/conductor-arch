import ArchcarKit
import SwiftUI

/// Every chat on this daemon, sorted by what needs a human first.
///
/// The ordering is the point of the tab: "who is waiting on me" should be one
/// glance from launch, not a walk through workspaces.
struct ChatsTabView: View {
    @Environment(AppModel.self) private var model
    @State private var path = NavigationPath()
    @State private var creatingArchductor = false
    /// The Archductor just created, opened once its sheet has gone.
    @State private var openAfterCreate: ArchductorRoute?
    @State private var archductorAction: ArchductorAction?

    /// A chat opened by a tapped notification rather than a row.
    struct NotificationRoute: Hashable {
        let workspace: WorkspaceSummary
        let threadID: Int64
    }

    /// An Archductor's chat, by id, so it follows renames and target edits.
    struct ArchductorRoute: Hashable {
        let id: Int64
    }

    var body: some View {
        NavigationStack(path: $path) {
            Group {
                if let store = model.workspaces {
                    list(store)
                } else {
                    EmptyStateView(
                        title: "Not connected", systemImage: "wifi.slash",
                        detail: "Pair a daemon from the More tab.")
                }
            }
            .archductorScreen()
            .navigationTitle("Chats")
            .navigationBarTitleDisplayMode(.large)
            .navigationDestination(for: NotificationRoute.self) { route in
                WorkspaceChatEntry(workspace: route.workspace, threadID: route.threadID)
            }
            .navigationDestination(for: ArchductorRoute.self) { route in
                ArchductorChatScreen(archductorID: route.id)
            }
            .toolbar {
                if let store = model.archductors, store.isSupported {
                    ToolbarItem(placement: .topBarTrailing) {
                        Button {
                            creatingArchductor = true
                        } label: {
                            Image(systemName: "plus")
                        }
                        .accessibilityLabel("New Archductor")
                        .accessibilityIdentifier("new-archductor")
                    }
                }
            }
            .sheet(isPresented: $creatingArchductor, onDismiss: {
                if let route = openAfterCreate {
                    openAfterCreate = nil
                    path.append(route)
                }
            }) {
                if let store = model.archductors {
                    NewArchductorSheet(store: store) { created in
                        openAfterCreate = ArchductorRoute(id: created.id)
                    }
                }
            }
            .archductorActions($archductorAction, store: model.archductors)
        }
        // `initial` covers a request published before this tab was first
        // built, which is the cold-launch-from-a-tap case.
        .onChange(of: model.chatOpenRequest, initial: true) { _, request in
            guard case .found(let workspace, let threadID) = request else { return }
            // Replace whatever was open, so the tapped chat is one Back away
            // from the list rather than stacked on an unrelated chat.
            path = NavigationPath([NotificationRoute(workspace: workspace, threadID: threadID)])
            model.clearChatOpenRequest()
        }
    }

    private var archductors: [Archductor] { model.archductors?.archductors ?? [] }

    @ViewBuilder
    private var archductorSection: some View {
        let error = model.archductors?.lastError
        if !archductors.isEmpty || error != nil {
            VStack(alignment: .leading, spacing: 8) {
                SectionHeading(text: "Archductors")
                if let store = model.archductors, !archductors.isEmpty {
                    VStack(spacing: 0) {
                        ForEach(archductors) { archductor in
                            NavigationLink(value: ArchductorRoute(id: archductor.id)) {
                                ArchductorRow(
                                    archductor: archductor,
                                    needsYou: ArchductorTargetState.needsInput(archductor) { name in
                                        model.workspaces?.workspaces.first { $0.name == name }
                                    })
                            }
                            .buttonStyle(RowButtonStyle())
                            .contextMenu {
                                ArchductorMenuItems(
                                    archductor: archductor, store: store, action: $archductorAction)
                            }
                            RowDivider()
                        }
                        Button {
                            creatingArchductor = true
                        } label: {
                            ActionRowLabel(title: "New Archductor", systemImage: "plus")
                        }
                        .buttonStyle(RowButtonStyle())
                    }
                    .rowGroup()
                }
                if let error {
                    ArchductorErrorText(message: error)
                }
            }
        }
    }

    private func list(_ store: WorkspacesStore) -> some View {
        ScrollView {
            let rows = rows(store)
            VStack(alignment: .leading, spacing: Metrics.sectionSpacing) {
                archductorSection
                VStack(alignment: .leading, spacing: 8) {
                    if !archductors.isEmpty && !rows.isEmpty {
                        SectionHeading(text: "Workspace chats")
                    }
                    LazyVStack(spacing: 0) {
                        ForEach(rows, id: \.id) { row in
                            NavigationLink {
                                WorkspaceChatEntry(workspace: row.workspace, threadID: row.thread.id)
                            } label: {
                                ChatsTabRow(row: row)
                            }
                            .buttonStyle(RowButtonStyle())
                            if row.id != rows.last?.id { RowDivider() }
                        }
                    }
                    .rowGroup()
                    .opacity(rows.isEmpty ? 0 : 1)
                }
            }
            .padding(.horizontal, Metrics.pageInset)
            .padding(.vertical, 8)
        }
        .archductorScreen()
        .refreshable {
            async let inventory: Void = store.refresh()
            async let managers: Void? = model.archductors?.refresh()
            _ = await (inventory, managers)
        }
        .overlay {
            if rows(store).isEmpty && archductors.isEmpty {
                EmptyStateView(
                    title: "No chats yet", systemImage: "bubble.left.and.bubble.right",
                    detail: "Open a workspace to start one.")
            }
        }
    }

    struct Row: Identifiable {
        let workspace: WorkspaceSummary
        let thread: ChatThread
        var needsYou: Bool
        var id: Int64 { thread.id }
    }

    private func rows(_ store: WorkspacesStore) -> [Row] {
        let byName = Dictionary(uniqueKeysWithValues: store.activeWorkspaces.map { ($0.name, $0) })
        let rows = store.activeChatThreads.flatMap { workspaceName, threads -> [Row] in
            // Archductor chats live in a hidden `@…` workspace and have their
            // own section; never let them leak in as a workspace chat.
            guard !Archductor.isHiddenWorkspace(workspaceName),
                  let workspace = byName[workspaceName] else { return [] }
            return threads
                .filter { !$0.isArchived }
                .map { Row(workspace: workspace, thread: $0, needsYou: workspace.awaitingInput) }
        }
        return rows.sorted { left, right in
            if left.needsYou != right.needsYou { return left.needsYou }
            return left.thread.updatedAt > right.thread.updatedAt
        }
    }
}

struct ChatsTabRow: View {
    @Environment(\.palette) private var palette
    let row: ChatsTabView.Row

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            HStack(alignment: .firstTextBaseline, spacing: 8) {
                Text(row.thread.title.isEmpty ? "Untitled chat" : row.thread.title)
                    .font(Typeface.bodyStrong)
                    .foregroundStyle(palette.textStrong)
                Spacer(minLength: 6)
                Text(RelativeTime.format(epochSecondsString: row.thread.updatedAt))
                    .font(Typeface.micro)
                    .foregroundStyle(palette.textQuiet)
            }
            HStack(spacing: 8) {
                Text("\(row.workspace.name) · \(row.thread.provider.capitalized)")
                    .font(Typeface.secondary)
                    .foregroundStyle(palette.textMuted)
                if row.needsYou {
                    Spacer(minLength: 6)
                    TintChip(text: "Needs you", kind: .warning)
                }
            }
        }
        .lineLimit(1)
        .padding(.horizontal, Metrics.rowInset)
        .padding(.vertical, Metrics.rowPadding)
        .frame(maxWidth: .infinity, alignment: .leading)
        .contentShape(Rectangle())
    }
}

struct ArchductorRow: View {
    @Environment(\.palette) private var palette
    let archductor: Archductor
    /// Something it watches is waiting on a person.
    var needsYou = false

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            HStack(alignment: .firstTextBaseline, spacing: 8) {
                Image(systemName: "person.badge.shield.checkmark")
                    .font(Typeface.secondary)
                    .foregroundStyle(palette.textMuted)
                Text(archductor.name.isEmpty ? "Untitled Archductor" : archductor.name)
                    .font(Typeface.bodyStrong)
                    .foregroundStyle(palette.textStrong)
                Spacer(minLength: 6)
                Text(RelativeTime.format(epochSecondsString: archductor.updatedAt))
                    .font(Typeface.micro)
                    .foregroundStyle(palette.textQuiet)
            }
            HStack(spacing: 8) {
                Text("\(ArchductorAgents.label(archductor.provider)) · \(archductor.watchSummary)")
                    .font(Typeface.secondary)
                    .foregroundStyle(palette.textMuted)
                if needsYou || archductor.watchPaused {
                    Spacer(minLength: 6)
                }
                if needsYou {
                    TintChip(text: "Needs you", kind: .warning)
                }
                if archductor.watchPaused {
                    TintChip(text: "Paused", kind: .info)
                }
            }
        }
        .lineLimit(1)
        .padding(.horizontal, Metrics.rowInset)
        .padding(.vertical, Metrics.rowPadding)
        .frame(maxWidth: .infinity, alignment: .leading)
        .contentShape(Rectangle())
    }
}

private struct ArchductorErrorText: View {
    @Environment(\.palette) private var palette
    let message: String

    var body: some View {
        Text(message)
            .font(Typeface.secondary)
            .foregroundStyle(palette.danger)
    }
}

/// Opening a chat from the cross-workspace list needs its own store, because a
/// ChatStore is scoped to one workspace. An Archductor's chat is opened the
/// same way, by its hidden workspace's name, which has no `WorkspaceSummary`.
struct WorkspaceChatEntry: View {
    @Environment(AppModel.self) private var model
    let workspaceName: String
    let threadID: Int64
    @State private var store: ChatStore?

    init(workspace: WorkspaceSummary, threadID: Int64) {
        self.init(workspaceName: workspace.name, threadID: threadID)
    }

    init(workspaceName: String, threadID: Int64) {
        self.workspaceName = workspaceName
        self.threadID = threadID
    }

    var body: some View {
        Group {
            if let store {
                ChatView(store: store)
            } else {
                ProgressView()
            }
        }
        .task {
            guard store == nil, let session = model.session else { return }
            let store = ChatStore(session: session, workspace: workspaceName)
            await store.refreshThreads()
            await store.select(threadID: threadID)
            self.store = store
        }
    }
}
