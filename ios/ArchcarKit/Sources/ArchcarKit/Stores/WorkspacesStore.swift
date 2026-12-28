import Foundation

/// The workspace list, kept live off the daemon's event stream.
///
/// Events carry identifiers, not state, so this refetches the inventory rather
/// than patching rows — the same contract the desktop follows, which is what
/// keeps the two surfaces from disagreeing about what is stale.
@MainActor
@Observable
public final class WorkspacesStore {
    public private(set) var workspaces: [WorkspaceSummary] = []
    public private(set) var repositories: [RepositorySummary] = []
    /// Chats per workspace, straight off the inventory snapshot, so the Chats
    /// tab costs no extra round trips.
    public private(set) var chatThreads: [String: [ChatThread]] = [:]
    /// True when the last refresh failed or the event stream dropped. The rows
    /// stay on screen — last-known state beats a spinner — but the UI marks
    /// them and disables mutations. Cleared only by a refresh that succeeds
    /// while the stream is connected; see `StaleClearing`.
    public private(set) var isStale = false
    /// Bumped by every `markStale(disconnected:)`, so a clear decided before an `await`
    /// can tell a mark landed since; see `StaleClearing`.
    @ObservationIgnored private(set) var staleRevision = 0
    /// Whether the latest stale mark came from the stream being down,
    /// rather than one request failing on a live connection: it decides
    /// whether the banner says "not connected" or shows the error.
    public private(set) var isDisconnected = false
    public private(set) var lastError: String?
    /// A create/archive/restore is in flight; the UI disables its controls so
    /// a slow worktree operation cannot be fired twice.
    public private(set) var isMutating = false
    /// Why the last Restore was refused, until whoever shows it clears it.
    /// Not `lastError`, which the next request to succeed clears, often
    /// before anyone has read it.
    public var restoreError: String?
    /// How many inventory snapshots this store has asked the daemon for. The
    /// number is the whole point of the coalescing below, so it is observable
    /// rather than inferred from a log.
    public private(set) var refreshCount = 0
    /// Called after every refresh that succeeded — the first load, a
    /// foreground refetch, the refetch after a reconnect, a coalesced one —
    /// so work waiting on a loaded list (a tapped notification) can retry.
    @ObservationIgnored public var onRefreshed: (@MainActor () -> Void)?

    /// How long the store waits for the event stream to go quiet before
    /// refetching. Long enough to swallow one turn's worth of events, short
    /// enough that the list still reads as live.
    public static let refreshQuietWindow = Duration.milliseconds(250)

    private var isCoalescing = false
    private var refreshAgain = false
    private var coalescedRefresh: Task<Void, Never>?

    private let session: DaemonSession

    public init(session: DaemonSession) {
        self.session = session
    }

    /// Which events mean the workspace list may have changed. Chat-level churn
    /// is excluded: refetching the whole inventory on every streamed message
    /// would put a full round-trip behind each token of an agent's reply.
    public nonisolated static func invalidates(_ event: ArchcarEvent) -> Bool {
        switch event {
        case .inventoryChanged, .workspaceRenamed, .taskUpdated, .summaryUpdated,
             .sessionSpawnQueued, .sessionStarted, .sessionReady, .sessionExited,
             .sessionError, .turnCompleted, .backgroundTaskUpdated,
             .providerInteractionRequested, .providerInteractionResolved:
            return true
        case .sessionScreenUpdated, .sessionMessagesUpdated, .chatQueueUpdated,
             .chatPlanUpdated, .chatStopChanged, .chatThreadRenamed, .sessionCapabilitiesChanged,
             .archductorsChanged, .decisionAsked, .unknown:
            return false
        }
    }

    /// Workspaces grouped by repository, which is how a phone reads them: the
    /// repository is the heading, the workspaces are the rows.
    public struct RepositoryGroup: Identifiable, Sendable {
        public let repository: RepositorySummary
        public let workspaces: [WorkspaceSummary]
        public var id: Int64 { repository.id }
    }

    /// The workspaces a list should show. The inventory snapshot carries
    /// archived ones too, and `workspaces` keeps them so a notification for
    /// an archived workspace's chat still resolves; but archive means "hide
    /// from the list", the same rule the desktop sidebar applies.
    public var activeWorkspaces: [WorkspaceSummary] {
        workspaces.filter { $0.status != "archived" }
    }

    /// Chats keyed by workspace, limited to workspaces that are not archived.
    public var activeChatThreads: [String: [ChatThread]] {
        let active = Set(activeWorkspaces.map(\.name))
        return chatThreads.filter { active.contains($0.key) }
    }

    public var groups: [RepositoryGroup] {
        let active = activeWorkspaces
        return repositories
            .sorted { $0.name < $1.name }
            .map { repository in
                RepositoryGroup(
                    repository: repository,
                    workspaces: active.filter { $0.repositoryName == repository.name })
            }
    }

    /// Workspaces whose repository is gone from the inventory. They would
    /// otherwise vanish from a grouped list without explanation.
    public var orphanedWorkspaces: [WorkspaceSummary] {
        let known = Set(repositories.map(\.name))
        return activeWorkspaces.filter { !known.contains($0.repositoryName) }
    }

    // --- Lifecycle ---------------------------------------------------------

    public enum CreateRequest: Sendable, Equatable {
        case branch(name: String, branch: String, baseRef: String?)
        case issue(number: Int)
        case pullRequest(number: Int)
        case linear(id: String)
    }

    /// Creates a workspace and returns its name, which the daemon assigns for
    /// a blank name and the issue forms.
    @discardableResult
    public func createWorkspace(in repository: String, _ request: CreateRequest) async -> String? {
        isMutating = true
        defer { isMutating = false }
        let response: ArchcarResponse?
        switch request {
        case .branch(let name, let branch, let baseRef):
            response = await send(
                CreateWorkspaceRequest(
                    repository: repository, name: name, branch: branch, baseRef: baseRef))
        case .issue(let number):
            response = await send(
                CreateWorkspaceFromIssueRequest(repository: repository, issueNumber: number))
        case .pullRequest(let number):
            response = await send(
                CreateWorkspaceFromPullRequestRequest(repository: repository, prNumber: number))
        case .linear(let id):
            response = await send(
                CreateWorkspaceFromLinearRequest(repository: repository, issueID: id))
        }
        guard case .workspaceCreated(let name)? = response else { return nil }
        await refresh()
        return name
    }

    /// A workspace that was made, and whether its agent got the first message.
    public struct StartedWorkspace: Sendable {
        /// Nil when the list could not be read back after the create.
        public let workspace: WorkspaceSummary?
        /// The chat opened for the first message.
        public let threadID: Int64?
        public let firstMessageLost: Bool
    }

    /// Creates a workspace, then opens a chat in it, starts its agent and
    /// queues the first message: the desktop's steps, in its order.
    ///
    /// Nil only when there is no workspace. A first message that fails after
    /// that is reported on the result, since trying again would make a second
    /// workspace.
    public func startWorkspace(
        in repository: String, _ request: CreateRequest, firstMessage: FirstMessage?
    ) async -> StartedWorkspace? {
        guard let name = await createWorkspace(in: repository, request) else { return nil }
        let workspace = workspaces.first { $0.name == name }
        guard let firstMessage else {
            return StartedWorkspace(workspace: workspace, threadID: nil, firstMessageLost: false)
        }
        let kind = SessionKind(rawValue: firstMessage.agent.agent)
        guard case .chatThreadCreated(let thread)? = await send(
            CreateChatThreadRequest(
                workspace: name, provider: firstMessage.agent.agent, title: ChatStore.newChatTitle))
        else { return StartedWorkspace(workspace: workspace, threadID: nil, firstMessageLost: true) }
        let started = await send(
            EnsureChatThreadSessionRequest(
                workspace: name, threadID: thread.id, kind: kind,
                harness: SessionHarnessOptions(model: firstMessage.agent.model))) != nil
        let sent: Bool
        if started {
            sent = await send(
                QueueChatInputRequest(
                    threadID: thread.id, input: firstMessage.text, sessionKind: kind)) != nil
        } else {
            sent = false
        }
        return StartedWorkspace(workspace: workspace, threadID: thread.id, firstMessageLost: !sent)
    }

    /// The branches a workspace can start from. Empty when they cannot be
    /// read: the base can always be typed, so that is not worth an error.
    public func branches(of repository: String) async -> [String] {
        guard case .repositoryBranches(let branches)? = try? await session.request(
            ListRepositoryBranchesRequest(repository: repository)) else { return [] }
        return branches
    }

    @discardableResult
    public func archive(_ workspace: WorkspaceSummary, removeWorktree: Bool) async -> Bool {
        await mutate(
            ArchiveWorkspaceRequest(workspace: workspace.name, removeWorktree: removeWorktree),
            failure: "Could not archive \(workspace.name).")
    }

    @discardableResult
    public func restore(_ workspace: WorkspaceSummary) async -> Bool {
        restoreError = nil
        let restored = await mutate(
            RestoreWorkspaceRequest(workspace: workspace.name),
            failure: "Could not restore \(workspace.name).")
        if !restored { restoreError = lastError ?? "Could not restore \(workspace.name)." }
        return restored
    }

    @discardableResult
    public func rename(_ workspace: WorkspaceSummary, to name: String) async -> Bool {
        let trimmed = name.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty, trimmed != workspace.name else { return false }
        return await mutate(
            RenameWorkspaceRequest(workspace: workspace.name, name: trimmed),
            failure: "Could not rename \(workspace.name).")
    }

    /// Runs a lifecycle request and only refreshes when the daemon confirmed it.
    ///
    /// Refreshing regardless would hide the failure twice over: the row would
    /// come back unchanged with no explanation, and the successful refresh
    /// would clear the error the failed request had just set.
    private func mutate<Body: ArchcarRequestBody>(_ body: Body, failure: String) async -> Bool {
        isMutating = true
        defer { isMutating = false }
        let response = await send(body)
        switch response {
        case .workspaceUpdated, .workspaceRemoved, .workspaceCreated, .ack:
            await refresh()
            return true
        case .none:
            // `send` already recorded why.
            return false
        case .some(let other):
            ArchcarLog.store.error(
                "workspace lifecycle got an unexpected response=\(String(describing: other), privacy: .private)")
            lastError = "\(failure) \(UserFacingMessage.unexpectedResponse)"
            return false
        }
    }

    public func addRepository(path: String, name: String?) async -> Bool {
        isMutating = true
        defer { isMutating = false }
        guard case .repositoryAdded? = await send(
            AddRepositoryRequest(path: path, name: name)) else { return false }
        await refresh()
        return true
    }

    public func cloneRepository(url: String, dest: String, name: String?) async -> Bool {
        isMutating = true
        defer { isMutating = false }
        guard case .repositoryAdded? = await send(
            CloneRepositoryRequest(url: url, dest: dest, name: name)) else { return false }
        await refresh()
        return true
    }

    private func send<Body: ArchcarRequestBody>(_ body: Body) async -> ArchcarResponse? {
        do {
            let response = try await session.request(body)
            lastError = nil
            return response
        } catch {
            lastError = UserFacingMessage.describing(error)
            return nil
        }
    }

    /// Shows the list kept from last time until a current one arrives. True
    /// when there was one.
    public func prime() async -> Bool {
        guard case .inventorySnapshot(let repositories, let workspaces, let chatThreads)? =
            await session.cached(.inventory) else { return false }
        self.repositories = repositories
        self.workspaces = workspaces.sorted { $0.updatedAt > $1.updatedAt }
        self.chatThreads = chatThreads
        return true
    }

    public func refresh() async {
        refreshCount += 1
        do {
            let response = try await session.request(GetInventorySnapshotRequest(), keep: .inventory)
            guard case .inventorySnapshot(let repositories, let workspaces, let chatThreads) = response
            else {
                ArchcarLog.store.error(
                    "inventory refresh got an unexpected response=\(String(describing: response), privacy: .private)")
                lastError = UserFacingMessage.unexpectedResponse
                let connected = await session.connectionState == .connected
                markStale(disconnected: !connected)
                return
            }
            self.repositories = repositories
            self.workspaces = workspaces.sorted { $0.updatedAt > $1.updatedAt }
            self.chatThreads = chatThreads
            // A lifecycle action calls this too, on its own connection, so
            // success alone does not mean the stream is back.
            if await StaleClearing.mayClear(afterRefetchSucceeded: true, on: session, store: self) { isStale = false }
            lastError = nil
            onRefreshed?()
        } catch {
            lastError = UserFacingMessage.describing(error)
            let connected = await session.connectionState == .connected
            markStale(disconnected: !connected)
            ArchcarLog.store.error(
                "inventory refresh failed error=\(String(describing: error), privacy: .public)")
        }
    }

    /// Runs for the lifetime of the session, refreshing on every event that
    /// touches the list.
    ///
    /// The refetch is coalesced rather than run per event. One agent turn emits
    /// a spawn, a start, a ready, interactions, and a completion, and every one
    /// of them invalidates the list; on a phone each refetch is a fresh TCP
    /// connection plus a whole inventory snapshot over a VPN, so answering each
    /// event separately turns a busy daemon into a permanent backlog.
    ///
    /// While the stream is down — dropped, or not up yet when this started —
    /// the list is marked stale, because events that would change it cannot
    /// arrive. Once the session has reconnected this resubscribes and
    /// refetches, since whatever happened in between was missed.
    public func observe() async {
        var missedEvents = false
        while !Task.isCancelled {
            if await session.connectionState != .connected { markStale(disconnected: true) }
            // Subscribe before refetching, so an event that lands during the
            // refetch is not lost between the two.
            guard let subscription = await session.connectedEvents() else { return }
            if missedEvents || subscription.waited { await refresh() }
            for await event in subscription.events where Self.invalidates(event) {
                refreshSoon()
            }
            coalescedRefresh?.cancel()
            guard !Task.isCancelled else { return }
            markStale(disconnected: true)
            missedEvents = true
        }
    }

    /// Asks for a refresh without waiting for one. Bursts collapse into a
    /// single round trip; events that land mid-refetch earn exactly one more.
    public func refreshSoon() {
        guard !isCoalescing else {
            refreshAgain = true
            return
        }
        isCoalescing = true
        coalescedRefresh = Task { [weak self] in
            await self?.drainCoalescedRefreshes()
        }
    }

    private func drainCoalescedRefreshes() async {
        defer {
            isCoalescing = false
            coalescedRefresh = nil
        }
        repeat {
            // Let the rest of the burst land before paying for a round trip.
            try? await Task.sleep(for: Self.refreshQuietWindow)
            guard !Task.isCancelled else { return }
            refreshAgain = false
            await refresh()
        } while refreshAgain && !Task.isCancelled
    }

    private func markStale(disconnected: Bool) {
        isStale = true
        isDisconnected = disconnected
        staleRevision += 1
    }
}

extension WorkspacesStore: StaleRevisioned {}
