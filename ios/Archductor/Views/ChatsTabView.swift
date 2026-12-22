import ArchcarKit
import SwiftUI

/// Every chat on this daemon, sorted by what needs a human first.
///
/// The ordering is the point of the tab: "who is waiting on me" should be one
/// glance from launch, not a walk through workspaces.
struct ChatsTabView: View {
    @Environment(AppModel.self) private var model
    @State private var path = NavigationPath()
    /// Manager chats that belong to no workspace. Fetched separately from the
    /// inventory because their hidden workspace is never in it.
    @State private var archductors: [Archductor] = []
    @State private var archductorError: String?

    /// A chat opened by a tapped notification rather than a row.
    struct NotificationRoute: Hashable {
        let workspace: WorkspaceSummary
        let threadID: Int64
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
        // Same shape as the Attention tab: one load per connection of this
        // session, plus one per `archductors_changed` event.
        .task(id: model.session.map(ObjectIdentifier.init)) {
            archductors = []
            archductorError = nil
            await observeArchductors()
        }
    }

    private func observeArchductors() async {
        guard let session = model.session else { return }
        while !Task.isCancelled {
            guard let subscription = await session.connectedEvents() else { return }
            await loadArchductors()
            for await event in subscription.events {
                if case .archductorsChanged = event { await loadArchductors() }
            }
        }
    }

    private func loadArchductors() async {
        guard let session = model.session else { return }
        do {
            let response = try await session.request(ListArchductorsRequest())
            guard !Task.isCancelled, model.session === session else { return }
            guard case .archductors(let list) = response else {
                archductorError = UserFacingMessage.unexpectedResponse
                return
            }
            archductors = list
            archductorError = nil
        } catch DaemonSessionError.daemon(let message) where message.contains("unknown variant") {
            // A daemon that predates Archductors: no section, no error.
            guard !Task.isCancelled, model.session === session else { return }
            archductors = []
            archductorError = nil
        } catch {
            guard !Task.isCancelled, model.session === session else { return }
            archductorError = UserFacingMessage.describing(error)
        }
    }

    private func setPaused(_ archductor: Archductor, _ paused: Bool) async {
        guard let session = model.session else { return }
        do {
            let response = try await session.request(
                SetArchductorWatchPausedRequest(id: archductor.id, paused: paused))
            guard model.session === session else { return }
            if case .archductor(let updated) = response,
               let index = archductors.firstIndex(where: { $0.id == updated.id }) {
                archductors[index] = updated
            }
        } catch {
            guard model.session === session else { return }
            archductorError = UserFacingMessage.describing(error)
        }
    }

    @ViewBuilder
    private var archductorSection: some View {
        if !archductors.isEmpty || archductorError != nil {
            VStack(alignment: .leading, spacing: 8) {
                SectionHeading(text: "Archductors")
                if !archductors.isEmpty {
                    VStack(spacing: 0) {
                        ForEach(archductors) { archductor in
                            NavigationLink {
                                WorkspaceChatEntry(
                                    workspaceName: archductor.workspace,
                                    threadID: archductor.threadID)
                            } label: {
                                ArchductorRow(archductor: archductor)
                            }
                            .buttonStyle(RowButtonStyle())
                            .contextMenu {
                                Button {
                                    Task { await setPaused(archductor, !archductor.watchPaused) }
                                } label: {
                                    Label(
                                        archductor.watchPaused ? "Resume watching" : "Pause watching",
                                        systemImage: archductor.watchPaused ? "play" : "pause")
                                }
                            }
                            if archductor.id != archductors.last?.id { RowDivider() }
                        }
                    }
                    .rowGroup()
                }
                if let archductorError {
                    ArchductorErrorText(message: archductorError)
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
            async let managers: Void = loadArchductors()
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
        let byName = Dictionary(uniqueKeysWithValues: store.workspaces.map { ($0.name, $0) })
        let rows = store.chatThreads.flatMap { workspaceName, threads -> [Row] in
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
                    .foregroundStyle(palette.textFaint)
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
                    .foregroundStyle(palette.textFaint)
            }
            HStack(spacing: 8) {
                Text("\(archductor.provider.capitalized) · \(archductor.watchSummary)")
                    .font(Typeface.secondary)
                    .foregroundStyle(palette.textMuted)
                if archductor.watchPaused {
                    Spacer(minLength: 6)
                    TintChip(text: "Paused", kind: .warning)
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
