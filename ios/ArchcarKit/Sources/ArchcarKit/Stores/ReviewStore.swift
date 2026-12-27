import Foundation

/// The review surface for one workspace: what changed, whether it passes, and
/// where its pull request stands.
///
/// Like every other store here, it owns no truth — each refresh is a request,
/// and events only say what to refetch.
@MainActor
@Observable
public final class ReviewStore {
    /// The changed files per scope, each kept while the other is on show.
    private var filesByScope: [WorkspaceChangeScope: [DiffFileSummary]] = [:]
    public var files: [DiffFileSummary] { filesByScope[scope] ?? [] }
    /// Whether `files` has been read: a tree with no changes is not one whose
    /// changes are still on their way.
    public var changesLoaded: Bool { filesByScope[scope] != nil }
    /// Why the last changes fetch failed, if it did.
    ///
    /// Tracked separately from `lastError` because an empty `files` is
    /// ambiguous: a clean worktree and a daemon that refused to answer look
    /// identical, and telling someone "no changes" about a tree full of them is
    /// worse than telling them nothing.
    public private(set) var changesError: String?
    public private(set) var scope: WorkspaceChangeScope = .all
    public private(set) var checks: ChecksSummary?
    public private(set) var runs: WorkflowRunSummary?
    /// Why the last checks fetch failed, if either of its two requests did.
    ///
    /// Tracked separately from `lastError` for the stale banner: every
    /// request that succeeds clears `lastError`, so the runs request after a
    /// failed summary request would wipe the cause before the panel shows it.
    public private(set) var checksError: String?
    public private(set) var todos: [Todo] = []
    public private(set) var todosLoaded = false
    /// Why the last todos fetch failed, if it did. Separate from `lastError`
    /// for the same reason as `checksError`: an event refetches changes and
    /// checks but not todos, and their success would wipe the todos cause.
    public private(set) var todosError: String?
    public private(set) var readiness: String?
    public private(set) var lastError: String?
    public private(set) var isBusy = false
    /// Whether each panel may be showing out-of-date data: the event stream
    /// has dropped, or a fetch failed. Each is cleared only by a refetch of
    /// that panel that succeeded while the stream is connected; see
    /// `StaleClearing`.
    public private(set) var changesStale = false
    public private(set) var checksStale = false
    public private(set) var todosStale = false
    /// Whether any panel is out of date.
    public var isStale: Bool { changesStale || checksStale || todosStale }
    /// Bumped by every `markStale(disconnected:)`, so a clear decided before an `await`
    /// can tell a mark landed since; see `StaleClearing`.
    @ObservationIgnored private(set) var staleRevision = 0
    /// Whether the latest stale mark came from the stream being down,
    /// rather than one request failing on a live connection: it decides
    /// whether the banner says "not connected" or shows the error.
    public private(set) var isDisconnected = false
    /// Output from the last git/gh action, worth showing verbatim: when `gh`
    /// refuses, the reason is on the other machine and the text is all the
    /// phone has.
    public private(set) var actionOutput: String?

    private let session: DaemonSession
    /// The workspace's name, which is how the daemon is asked about it.
    /// Follows a rename; see `rename(to:)`.
    public private(set) var workspace: String

    /// The daemon renamed the workspace, say after its first message. The
    /// store carries on under the new name, so nothing on screen is lost.
    public func rename(to name: String) { workspace = name }

    /// A diff ready to draw.
    public struct FileDiff: Equatable, Sendable {
        public let lines: [DiffLine]
        /// The longest line, in characters.
        public let columns: Int
        public let truncated: Bool

        init(_ text: String) {
            let parsed = DiffParser.parse(text)
            lines = parsed.lines
            columns = CodeColumns.widest(in: parsed.lines.lazy.map(\.text))
            truncated = parsed.truncated
        }
    }
    private struct DiffKey: Hashable {
        let scope: WorkspaceChangeScope
        let path: String
    }
    /// The diffs looked at last.
    private var diffs = Recents<DiffKey, FileDiff>(limit: 10)
    /// The workspace's id, under which its answers are kept for next time.
    private let workspaceID: Int64?

    public init(session: DaemonSession, workspace: String, workspaceID: Int64? = nil) {
        self.session = session
        self.workspace = workspace
        self.workspaceID = workspaceID
    }

    private func key(_ make: (Int64) -> CacheKey) -> CacheKey? { workspaceID.map(make) }

    private func kept(_ make: (Int64) -> CacheKey) async -> ArchcarResponse? {
        guard let key = key(make) else { return nil }
        return await session.cached(key)
    }

    private static func name(_ scope: WorkspaceChangeScope) -> String { String(describing: scope) }

    /// Shows what was kept from last time in every panel not read yet.
    public func prime() async {
        let scope = scope
        if filesByScope[scope] == nil,
           case .workspaceChanges(_, let files)? = await kept({ .changes(workspace: $0, scope: Self.name(scope)) }),
           filesByScope[scope] == nil {
            filesByScope[scope] = files.sorted { $0.path < $1.path }
        }
        if checks == nil, case .checksSummary(_, let summary)? = await kept({ .checks(workspace: $0) }), checks == nil {
            checks = summary
        }
        if runs == nil, case .workflowRuns(_, let summary)? = await kept({ .runs(workspace: $0) }), runs == nil {
            runs = summary
        }
        if !todosLoaded, case .todos(_, let todos)? = await kept({ .todos(workspace: $0) }), !todosLoaded {
            self.todos = todos
            todosLoaded = true
        }
    }

    public var openTodos: [Todo] { todos.filter(\.isOpen) }

    public func setScope(_ scope: WorkspaceChangeScope) async {
        self.scope = scope
        await refreshChanges()
    }

    /// Refetches every panel, and clears the stale mark only if all of them
    /// came back: a later fetch succeeding says nothing about an earlier one
    /// that failed and left its panel showing old data.
    public func refreshAll() async {
        // A mark landing while any fetch below is in flight must win.
        let revision = staleRevision
        // Together: each is a round trip, and none needs another's answer.
        async let gotChanges = fetchChanges()
        async let gotChecks = fetchChecks()
        async let gotTodos = fetchTodos()
        let got = await [gotChanges, gotChecks, gotTodos]
        await clearStale(
            afterRefetchSucceeded: got.allSatisfy { $0 }, clearing: .all, unchangedSince: revision)
    }

    public func refreshChanges() async {
        await clearStale(afterRefetchSucceeded: await fetchChanges(), clearing: .changes)
    }

    public func refreshChecks() async {
        await clearStale(afterRefetchSucceeded: await fetchChecks(), clearing: .checks)
    }

    public func refreshTodos() async {
        await clearStale(afterRefetchSucceeded: await fetchTodos(), clearing: .todos)
    }

    // The fetches below report whether they got an answer and leave the
    // stale mark to their caller, which knows how much was refetched.

    private func fetchChanges() async -> Bool {
        let scope = scope
        guard case .workspaceChanges(_, let files)? = await request(
            GetWorkspaceChangesRequest(workspace: workspace, scope: scope),
            keep: key { .changes(workspace: $0, scope: Self.name(scope)) })
        else {
            changesError = lastError ?? "The daemon did not answer."
            ArchcarLog.store.error(
                "workspace changes failed workspace=\(self.workspace, privacy: .public) error=\(self.changesError ?? "", privacy: .public)")
            return false
        }
        changesError = nil
        let sorted = files.sorted { $0.path < $1.path }
        if filesByScope[scope] != sorted { filesByScope[scope] = sorted }
        return true
    }

    private func fetchChecks() async -> Bool {
        // The cause is read right after the leg that failed: the next
        // request's success clears `lastError`.
        var failure: String?
        if case .checksSummary(_, let summary)? = await request(
            GetChecksSummaryRequest(workspace: workspace), keep: key { .checks(workspace: $0) }) {
            checks = summary
        } else {
            failure = lastError ?? "The daemon did not answer."
        }
        if case .workflowRuns(_, let summary)? = await request(
            ListWorkflowRunsRequest(workspace: workspace), keep: key { .runs(workspace: $0) }) {
            runs = summary
        } else {
            failure = failure ?? lastError ?? "The daemon did not answer."
        }
        checksError = failure
        return failure == nil
    }

    private func fetchTodos() async -> Bool {
        guard case .todos(_, let todos)? = await request(
            ListTodosRequest(workspace: workspace), keep: key { .todos(workspace: $0) })
        else {
            todosError = lastError ?? "The daemon did not answer."
            return false
        }
        todosError = nil
        self.todos = todos
        todosLoaded = true
        return true
    }

    /// The panels a refetch covered, and so the only ones it may clear.
    private struct StalePanels: OptionSet {
        let rawValue: Int
        static let changes = StalePanels(rawValue: 1 << 0)
        static let checks = StalePanels(rawValue: 1 << 1)
        static let todos = StalePanels(rawValue: 1 << 2)
        static let all: StalePanels = [.changes, .checks, .todos]
    }

    /// A batch passes the revision it read before its first fetch.
    private func clearStale(
        afterRefetchSucceeded succeeded: Bool, clearing panels: StalePanels, unchangedSince: Int? = nil
    ) async {
        guard await StaleClearing.mayClear(
            afterRefetchSucceeded: succeeded, on: session, store: self, unchangedSince: unchangedSince)
        else { return }
        if panels.contains(.changes) { changesStale = false }
        if panels.contains(.checks) { checksStale = false }
        if panels.contains(.todos) { todosStale = false }
    }

    public func addTodo(_ text: String) async {
        let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return }
        _ = await request(AddTodoRequest(workspace: workspace, text: trimmed))
        await refreshTodos()
    }

    /// The diff of a file as last read, if it has been.
    public func diff(of path: String) -> FileDiff? { diffs[DiffKey(scope: scope, path: path)] }

    /// Reads a file's diff again, showing the one kept from an earlier launch
    /// meanwhile if this one has not read it yet. False when it could not be.
    @discardableResult
    public func loadDiff(of path: String) async -> Bool {
        let scope = scope
        let place = DiffKey(scope: scope, path: path)
        diffs.use(place)
        let keep = key { .diff(workspace: $0, scope: Self.name(scope), path: path) }
        if diffs[place] == nil, let keep, case .workspaceDiff(_, let text)? = await session.cached(keep) {
            diffs.set(await Self.parse(text), for: place)
        }
        guard case .workspaceDiff(_, let text)? = await request(
            GetWorkspaceDiffRequest(workspace: workspace, path: path, scope: scope), keep: keep)
        else { return false }
        let diff = await Self.parse(text)
        if diffs[place] != diff { diffs.set(diff, for: place) }
        return true
    }

    /// Off the main actor: a long diff takes long enough to drop frames.
    private nonisolated static func parse(_ text: String) async -> FileDiff { FileDiff(text) }

    public func refreshReadiness() async {
        guard case .pullRequestReadiness(_, let text)? = await request(
            GetPullRequestReadinessRequest(workspace: workspace)) else { return }
        readiness = text
    }

    /// The daemon drafts a title and body from the workspace's own evidence —
    /// nobody wants to write a PR description on a phone.
    public func pullRequestDraft() async -> (title: String, body: String)? {
        guard case .pullRequestDraft(let title, let body)? = await request(
            GetPullRequestDraftRequest(workspace: workspace)) else { return nil }
        return (title, body)
    }

    public func push(force: Bool = false) async {
        await runAction(PushBranchRequest(workspace: workspace, force: force))
    }

    public func createPullRequest(title: String?, body: String?, draft: Bool) async {
        await runAction(
            CreatePullRequestRequest(workspace: workspace, title: title, body: body, draft: draft))
    }

    public func mergePullRequest(method: String?) async {
        await runAction(MergePullRequestRequest(workspace: workspace, method: method))
    }

    public func commit(message: String) async {
        await runAction(CommitWorkspaceChangesRequest(workspace: workspace, message: message))
        await refreshChanges()
    }

    /// Which events mean this panel is out of date. Chat churn is excluded on
    /// purpose: an agent writing a file emits a stream of them, and refetching
    /// a diff per token would spend the whole link on it.
    public nonisolated static func invalidates(_ event: ArchcarEvent, workspace: String) -> Bool {
        switch event {
        case .turnCompleted, .sessionExited:
            return true
        case .inventoryChanged(_, let changed, _):
            return changed == nil || changed == workspace
        case .taskUpdated(let changed, _, _), .summaryUpdated(let changed, _, _, _):
            return changed == workspace
        default:
            return false
        }
    }

    /// Keeps the panels live. A dropped stream is waited out and, once the
    /// session has reconnected, everything is refetched before listening
    /// again, since whatever changed in between was missed.
    public func observe() async {
        var missedEvents = false
        while !Task.isCancelled {
            if await session.connectionState != .connected { markStale(disconnected: true) }
            guard let subscription = await session.connectedEvents() else { return }
            if missedEvents || subscription.waited { await refreshAll() }
            for await event in subscription.events where Self.invalidates(event, workspace: workspace) {
                let revision = staleRevision
                let gotChanges = await fetchChanges()
                let gotChecks = await fetchChecks()
                // Todos are not refetched here, so their mark stays.
                await clearStale(
                    afterRefetchSucceeded: gotChanges && gotChecks, clearing: [.changes, .checks],
                    unchangedSince: revision)
            }
            guard !Task.isCancelled else { return }
            markStale(disconnected: true)
            missedEvents = true
        }
    }

    private func runAction<Body: ArchcarRequestBody>(_ body: Body) async {
        isBusy = true
        defer { isBusy = false }
        switch await request(body) {
        case .pullRequestCreated(_, let output):
            actionOutput = output
        case .ack:
            actionOutput = "Done."
        case .some(let other):
            // The dump is for whoever reads the log, not for the screen.
            ArchcarLog.store.error(
                "unexpected action response=\(String(describing: other), privacy: .private)")
            actionOutput = UserFacingMessage.unexpectedResponse
        case .none:
            break
        }
        await refreshChecks()
    }

    /// Marks the store stale on failure, but never clears it: a one-shot
    /// request succeeding is not a refetch of the panels. Clearing is the
    /// `refresh…` methods' job.
    private func request<Body: ArchcarRequestBody>(_ body: Body, keep: CacheKey? = nil) async -> ArchcarResponse? {
        do {
            let response = try await session.request(body, keep: keep)
            lastError = nil
            return response
        } catch {
            let connected = await session.connectionState == .connected
            markStale(disconnected: !connected)
            lastError = UserFacingMessage.describing(error)
            return nil
        }
    }

    /// Marks every panel: a failed request does not say which panel it was
    /// for, and a dropped stream leaves them all missing updates.
    private func markStale(disconnected: Bool) {
        changesStale = true
        checksStale = true
        todosStale = true
        isDisconnected = disconnected
        staleRevision += 1
    }
}

extension ReviewStore: StaleRevisioned {}
