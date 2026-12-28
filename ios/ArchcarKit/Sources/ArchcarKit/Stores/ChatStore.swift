import Foundation

/// One workspace's chats, kept live off the daemon's event stream.
///
/// The daemon owns everything: the projection, the queue, the plan, and the
/// pending asks. This holds no conversation state of its own — an event says
/// what changed, and the matching projection is refetched. That is what lets a
/// phone and a desktop watch the same chat without disagreeing about it.
@MainActor
@Observable
public final class ChatStore {
    /// What a single event invalidates.
    public enum RefreshKind: Sendable, Equatable {
        case threads
        case timeline
        case queue
        case plan
        case interactions
        case status
    }

    /// Whether the chat list has been read: what tells a workspace with no
    /// chats from one whose chats could not be read.
    public enum ThreadListState: Sendable, Equatable {
        case loading
        case loaded
        case failed(String)
    }

    public private(set) var threads: [ChatThread] = []
    public private(set) var threadList: ThreadListState = .loading
    public private(set) var selectedThreadID: Int64?
    public private(set) var items: [ProjectionItem] = []
    /// Whether `items` is this chat's transcript, current or from last time:
    /// what tells an empty chat from one not read yet.
    public private(set) var timelineLoaded = false
    /// Whether the chat has rows older than the first of `items`.
    public var hasEarlier: Bool { earlierRows > 0 }
    /// How many top-level rows, shown or not, come before `items`, and how
    /// many the whole chat has. New ones go at the end, so only the second
    /// grows.
    private var earlierRows = 0
    @ObservationIgnored private var totalRows = 0
    /// How many of a chat's newest rows are asked for: a few screens. The
    /// whole of a long chat is most of a second on a phone's link, and was
    /// asked for again with every message.
    static let window = 100
    /// How many more "Show earlier messages" brings.
    static let windowStep = 200
    public private(set) var queued: [QueuedChatInput] = []
    /// Every chat on the machine that is stopped, the one on show or not.
    public private(set) var stops: [ChatStop] = []
    /// An answer to the card about a stop is on its way.
    public private(set) var isAnsweringStop = false
    /// Counts the reads of `stops`, so an older reply never replaces a newer.
    @ObservationIgnored private var stopReads = 0
    @ObservationIgnored private var newestStopRead = 0
    public private(set) var pendingInteractions: [ProviderInteraction] = []
    public private(set) var planMode = false
    public private(set) var planMarkdown: String?
    public private(set) var sessionStatus: SessionStatus?
    // One mark per panel, so a refetch lifts only what it brought up to
    // date: a thread-list refresh says nothing about a timeline that failed.
    private var threadsStale = false
    private var timelineStale = false
    private var queueStale = false
    private var planStale = false
    private var interactionsStale = false
    private var statusStale = false
    /// Whether any panel is out of date.
    public var isStale: Bool {
        threadsStale || timelineStale || queueStale || planStale || interactionsStale || statusStale
    }
    /// Bumped by every `markStale(disconnected:)`, so a clear decided before an `await`
    /// can tell a mark landed since; see `StaleClearing`.
    @ObservationIgnored private(set) var staleRevision = 0
    /// Whether the latest stale mark came from the stream being down,
    /// rather than one request failing on a live connection: it decides
    /// whether the banner says "not connected" or shows the error.
    public private(set) var isDisconnected = false
    public private(set) var composerError: String?
    public private(set) var isSending = false
    /// What each chat's tab should say; see `mark(for:)`.
    public private(set) var tabMarks = ChatTabMarks()
    /// The session behind each chat, learned from events and the session's
    /// cache, for asking how a chat that is not on show is doing.
    @ObservationIgnored private var threadSessions: [Int64: Int64] = [:]

    private let session: DaemonSession
    /// The workspace's name, which is how the daemon is asked about it.
    /// Follows a rename; see `rename(to:)`.
    public private(set) var workspace: String

    /// The daemon renamed the workspace, say after its first message. The
    /// store carries on under the new name, so nothing on screen is lost.
    public func rename(to name: String) { workspace = name }
    /// The live session behind the selected thread, learned from
    /// `ensure_chat_thread_session`, a session event, or what the session
    /// already knew when the chat was opened.
    private var sessionID: Int64?

    /// The workspace's id, under which its chats are kept for next time. Nil
    /// for an Archductor's chat, which is in no workspace.
    private let workspaceID: Int64?

    /// What a chat that is not on show was showing, so going back to it shows
    /// that at once. The chats looked at last only: transcripts are large.
    private struct Kept {
        let items: [ProjectionItem]
        let earlierRows: Int
        let totalRows: Int
        let queued: [QueuedChatInput]
        let pendingInteractions: [ProviderInteraction]
        let planMode: Bool
        let planMarkdown: String?
    }
    static let keptChats = 8
    @ObservationIgnored private var timelineRefresh: Task<Void, Never>?
    @ObservationIgnored private var timelineOvertaken = false
    @ObservationIgnored private var kept = Recents<Int64, Kept>(limit: ChatStore.keptChats)

    public init(session: DaemonSession, workspace: String, workspaceID: Int64? = nil) {
        self.session = session
        self.workspace = workspace
        self.workspaceID = workspaceID
    }

    public var selectedThread: ChatThread? {
        threads.first { $0.id == selectedThreadID }
    }

    /// An agent has stopped and is waiting on a human.
    public var isBlocked: Bool { !pendingInteractions.isEmpty }

    /// The messages the person has waiting, without the one that stands for an
    /// accepted offer to continue.
    public var waiting: [QueuedChatInput] { queued.filter { !$0.isContinue } }

    /// What to say about the chat on show when it stopped.
    public func stopCard(now: Date = .now) -> ChatStopCard? {
        guard let selectedThreadID else { return nil }
        return ChatStopCard(thread: selectedThreadID, among: stops, queued: waiting.count, now: now)
    }

    /// Whether a turn is in flight, which decides between a send button and a
    /// stop button.
    public var isTurnRunning: Bool { sessionStatus?.runtimeState.isBusy ?? false }

    // --- Loading -----------------------------------------------------------

    public func refreshThreads() async {
        await clearStale(afterRefetchSucceeded: await fetchThreads(), clearing: .threads)
        await seedTabMarks()
    }

    /// Reads the chats and, if none is on show yet, opens `opening`, else the
    /// one last on show, else the newest. What a pane does first, and what its
    /// Try again does after that first read failed.
    ///
    /// What was kept from last time shows while the read is out.
    public func loadThreads(opening: Int64? = nil, last: Int64? = nil) async {
        if threads.isEmpty, let workspaceID,
           case .chatThreads(_, let kept)? = await session.cached(.chatThreads(workspace: workspaceID)),
           threads.isEmpty {
            adopt(kept)
            if selectedThreadID == nil, let first = opening ?? openChat(last) ?? threads.first?.id {
                await show(threadID: first)
            }
        }
        // The chat on show is read without waiting for the list.
        let early = selectedThreadID
        async let reading: Void = select(early)
        await clearStale(afterRefetchSucceeded: await fetchThreads(), clearing: .threads)
        // It may have been closed since; one asked for by name is opened
        // either way.
        let shown = selectedThreadID.flatMap { $0 == opening ? $0 : openChat($0) }
        if let chat = shown ?? opening ?? openChat(last) ?? threads.first?.id, chat != early {
            await select(threadID: chat)
        }
        await reading
        // The tabs matter less than the chat on show.
        await seedTabMarks()
    }

    private func select(_ thread: Int64?) async {
        if let thread { await select(threadID: thread) }
    }

    private func openChat(_ thread: Int64?) -> Int64? {
        threads.contains { $0.id == thread } ? thread : nil
    }

    /// Brings one chat to the front, whatever is on show: one just created may
    /// not be in the list yet.
    public func open(threadID: Int64) async {
        guard selectedThreadID != nil else { return await loadThreads(opening: threadID) }
        await select(threadID: threadID)
        await refreshThreads()
    }

    /// Brings a store that has been off screen up to date, or loads it if it
    /// never was. Nothing on show goes away meanwhile.
    public func resume(last: Int64? = nil) async {
        if selectedThreadID == nil || threadList == .loading {
            await loadThreads(last: last)
        } else {
            await refreshAll()
        }
    }

    // --- Tab marks ---------------------------------------------------------

    /// The mark for a chat's tab, by the desktop's rule. The chat on show
    /// reads its own live status; the others are read when something
    /// happens to them.
    public func mark(for thread: ChatThread) -> ChatTabMark {
        guard thread.id == selectedThreadID else {
            return tabMarks.mark(for: thread.id, showing: false)
        }
        return isTurnRunning && !isBlocked ? .working : .none
    }

    /// A first reading for every chat that has none, and who is waiting on
    /// an answer. Chats that have gone are dropped.
    ///
    /// `rereading` reads every chat again, not only the new ones: after a
    /// reconnect or a full refresh, what each tab says may have changed
    /// while nobody was listening.
    private func seedTabMarks(rereading: Bool = false) async {
        await refreshStops()
        let open = Set(threads.map(\.id))
        for known in threadSessions.keys where !open.contains(known) {
            threadSessions[known] = nil
            tabMarks.forget(thread: known)
        }
        for thread in threads where thread.sessionKind != .shell && (rereading || !tabMarks.hasReading(for: thread.id)) {
            if threadSessions[thread.id] == nil {
                threadSessions[thread.id] = await session.cachedSessionID(forThread: thread.id)
            }
            await probe(thread: thread.id)
        }
        // Not through `request`: a failure here is not the composer's error.
        if case .providerInteractions(let pending)? = try? await session.request(
            ListProviderInteractionsRequest(pendingOnly: true)) {
            let waiting = Set(pending.filter(\.isPending).map(\.threadID))
            for thread in open { tabMarks.setNeedsInput(waiting.contains(thread), thread: thread) }
        }
    }

    /// Reads which chats are stopped. Not through `request`: a daemon too old
    /// to know the question must not leave the chat marked out of date.
    public func refreshStops() async {
        stopReads += 1
        let read = stopReads
        guard case .chatStops(let stops)? = try? await session.request(ListChatStopsRequest()),
              read > newestStopRead else { return }
        newestStopRead = read
        self.stops = stops
        tabMarks.setStops(stops)
    }

    /// Asks the daemon how a chat's agent is doing and records it. A chat
    /// with no session is idle.
    private func probe(thread: Int64) async {
        let showing = thread == selectedThreadID
        guard let sessionID = threadSessions[thread] else {
            tabMarks.note(thread: thread, busy: false, showing: showing)
            return
        }
        let status: SessionStatus
        do {
            guard case .sessionStatus(let read) = try await session.request(
                GetSessionStatusRequest(sessionID: sessionID)) else { return }
            status = read
        } catch DaemonSessionError.daemon(_) {
            // The daemon no longer knows the session, say because it exited
            // while the link was down: nothing is working there now.
            if threadSessions[thread] == sessionID { threadSessions[thread] = nil }
            tabMarks.note(thread: thread, busy: false, showing: thread == selectedThreadID)
            return
        } catch {
            return
        }
        // Blocked on a question is not working, whatever the runtime says.
        let busy = status.runtimeState.isBusy && status.pendingInteractions == 0
        tabMarks.note(thread: thread, busy: busy, showing: thread == selectedThreadID)
    }

    /// What an event says about the tabs, for every chat and not only the
    /// one on show.
    private func noteForTabMarks(_ event: ArchcarEvent) async {
        switch event {
        case .sessionStarted(let sessionID, let threadID, _, let kind, _):
            guard kind != .shell, threads.contains(where: { $0.id == threadID }) else { return }
            threadSessions[threadID] = sessionID
            await probe(thread: threadID)
        case .sessionReady(let sessionID, let threadID):
            guard threads.contains(where: { $0.id == threadID }) else { return }
            threadSessions[threadID] = sessionID
            await probe(thread: threadID)
        case .turnCompleted(let sessionID, let threadID, _, _):
            guard threads.contains(where: { $0.id == threadID }) else { return }
            threadSessions[threadID] = sessionID
            // A turn just ran, whether or not it was seen running.
            tabMarks.note(thread: threadID, busy: true, showing: threadID == selectedThreadID)
            await probe(thread: threadID)
        case .chatQueueUpdated(let threadID), .sessionMessagesUpdated(let threadID):
            guard threadID != selectedThreadID, threadSessions[threadID] != nil else { return }
            await probe(thread: threadID)
        case .sessionExited(let sessionID, _):
            guard let threadID = threadSessions.first(where: { $0.value == sessionID })?.key else { return }
            threadSessions[threadID] = nil
            tabMarks.note(thread: threadID, busy: false, showing: threadID == selectedThreadID)
        case .providerInteractionRequested(let interaction):
            tabMarks.setNeedsInput(true, thread: interaction.threadID)
        case .providerInteractionResolved(let interaction):
            tabMarks.setNeedsInput(false, thread: interaction.threadID)
        default:
            break
        }
    }

    private func fetchThreads() async -> Bool {
        let response = await request(
            ListChatThreadsRequest(workspace: workspace), keep: workspaceID.map { .chatThreads(workspace: $0) })
        guard case .chatThreads(_, let threads)? = response else {
            threadList = .failed(
                response.map { _ in UserFacingMessage.unexpectedResponse }
                    ?? composerError ?? "The chats could not be read.")
            return false
        }
        adopt(threads)
        return true
    }

    private func adopt(_ threads: [ChatThread]) {
        threadList = .loaded
        // Open chats first, newest first: an archived chat is history, and on a
        // phone the list is short enough that burying it is the whole design.
        self.threads = threads
            .filter { !$0.isArchived }
            .sorted { $0.updatedAt > $1.updatedAt }
    }

    /// Refetches every panel on screen and clears the stale mark only if all
    /// of them came back: what a pull-to-refresh asks for, any time, rather
    /// than only after a reconnect as `resync()` does.
    public func refreshAll() async {
        // A mark landing while any fetch below is in flight must win.
        let revision = staleRevision
        // Each runs regardless of the others, so no `&&` short-circuit.
        let gotThreads = await fetchThreads()
        let gotPanels = await fetchPanels()
        await clearStale(
            afterRefetchSucceeded: gotThreads && gotPanels, clearing: .all, unchangedSince: revision)
        await seedTabMarks(rereading: true)
    }

    /// Puts a chat on show with whatever is known of it: what it showed when
    /// it was left, else the transcript kept from an earlier launch.
    private func show(threadID: Int64) async {
        tabMarks.show(thread: threadID)
        guard threadID != selectedThreadID else { return }
        if let leaving = selectedThreadID, timelineLoaded {
            kept.set(
                Kept(
                    items: items, earlierRows: earlierRows, totalRows: totalRows, queued: queued, pendingInteractions: pendingInteractions,
                    planMode: planMode, planMarkdown: planMarkdown),
                for: leaving)
        }
        selectedThreadID = threadID
        let known = kept[threadID]
        items = known?.items ?? []
        earlierRows = known?.earlierRows ?? 0
        totalRows = known?.totalRows ?? 0
        timelineLoaded = known != nil
        queued = known?.queued ?? []
        pendingInteractions = known?.pendingInteractions ?? []
        sessionStatus = nil
        // Off until this chat's plan is known: the previous chat's mode would
        // otherwise show here, and the Plan toggle would send its inverse.
        planMode = known?.planMode ?? false
        planMarkdown = known?.planMarkdown
        guard known == nil else { return }
        let earlier = await session.cached(.earlierProjection(thread: threadID))
        let newest = await session.cached(.projection(thread: threadID))
        guard selectedThreadID == threadID, !timelineLoaded else { return }
        for case .chatProjection(_, let items, let total)? in [earlier, newest] { adopt(items, of: total) }
    }

    /// Puts the chat's newest rows on show, after the older ones that are
    /// there already.
    private func adopt(_ projection: [ProjectionItem], of total: Int) {
        let next = Self.shownRows(of: projection)
        var older = items[..<0]
        if let first = next.first, let join = items.firstIndex(where: { $0.id == first.id }) { older = items[..<join] }
        if older.isEmpty { earlierRows = Self.rows(before: projection, of: total) }
        totalRows = total
        // An unchanged transcript is not redrawn.
        if older + next != items[...] { items = older + next }
        timelineLoaded = true
    }

    /// Adds the rows before the first one shown.
    public func showEarlier() async {
        guard let threadID = selectedThreadID, hasEarlier else { return }
        let limit = totalRows - earlierRows + Self.windowStep
        guard case .chatProjection(_, let projection, let total)? = await request(
            GetChatProjectionRequest(threadID: threadID, limit: limit), keep: .earlierProjection(thread: threadID)),
            selectedThreadID == threadID
        else { return }
        let read = Self.shownRows(of: projection)
        // Only what comes before: the rows on show may be newer than these.
        if let first = items.first {
            guard let join = read.firstIndex(where: { $0.id == first.id }) else { return }
            items = read[..<join] + items
        } else {
            items = read
        }
        earlierRows = Self.rows(before: projection, of: total)
    }

    /// The same allowlist the desktop applies: only known text and activity
    /// classes render, and assistant prose only once it is finalized.
    private static func shownRows(of projection: [ProjectionItem]) -> [ProjectionItem] {
        projection.filter(ChatFormat.isDisplayable).sorted { $0.sequence < $1.sequence }
    }

    private static func rows(before projection: [ProjectionItem], of total: Int) -> Int {
        max(0, total - projection.count { $0.parentID == nil })
    }

    public func select(threadID: Int64) async {
        await show(threadID: threadID)
        guard selectedThreadID == threadID else { return }
        // An agent started before this store existed announced itself on the
        // event stream before anything here was listening. The session kept
        // that, so a chat opened mid-turn still gets Stop, Model and Effort.
        let known = await session.cachedSessionID(forThread: threadID)
        guard selectedThreadID == threadID else { return }
        sessionID = known
        // Plan and status too, even with no session or plan traffic: a failed
        // request marks every panel, and these need a way back besides a
        // reconnect. Together, so none waits for another's round trip.
        async let timeline: Void = refreshTimeline()
        async let status: Void = refreshStatus()
        async let plan: Void = refreshPlan()
        async let queue: Void = refreshQueue()
        async let interactions: Void = refreshInteractions()
        _ = await (timeline, status, plan, queue, interactions)
    }

    public func refreshTimeline() async {
        await clearStale(afterRefetchSucceeded: await fetchTimeline(), clearing: .timeline)
    }

    /// How long a burst of messages is left to settle before the next refetch.
    static let timelineQuietWindow = Duration.milliseconds(120)

    /// Asks for the transcript without waiting for it: at once when nothing
    /// is out, and once more after a reply that something overtook. A reply
    /// streams in as many events, and a refetch for each fell further behind
    /// with every one.
    private func refreshTimelineSoon() {
        guard timelineRefresh == nil else {
            timelineOvertaken = true
            return
        }
        timelineRefresh = Task { [weak self] in
            repeat {
                self?.timelineOvertaken = false
                await self?.refreshTimeline()
                try? await Task.sleep(for: Self.timelineQuietWindow)
            } while self?.timelineOvertaken == true
            self?.timelineRefresh = nil
        }
    }

    public func refreshQueue() async {
        // With no thread there is no queue to check, and skipping it must not
        // clear anything: `removeQueued` and `moveQueued` route here.
        guard selectedThreadID != nil else { return }
        await clearStale(afterRefetchSucceeded: await fetchQueue(), clearing: .queue)
    }

    public func refreshInteractions() async {
        await clearStale(afterRefetchSucceeded: await fetchInteractions(), clearing: .interactions)
    }

    public func refreshPlan() async {
        await clearStale(afterRefetchSucceeded: await fetchPlan(), clearing: .plan)
    }

    public func refreshStatus() async {
        // With no session the status panel is empty, and that is current: it
        // clears only the status mark, so a session exiting cannot lift a
        // mark another panel's failed refetch left.
        await clearStale(afterRefetchSucceeded: await fetchStatus(), clearing: .status)
    }

    // Each fetch reports whether it brought its panel up to date. Nothing to
    // fetch — no thread selected, no session yet — counts as up to date, which
    // is what `resync()` needs: a skipped panel must not fail the whole
    // resync, and it may clear only because every other fetch it ran also
    // succeeded. `refreshQueue()` still returns before clearing with no
    // thread: `removeQueued` and `moveQueued` route there, and they refetched
    // nothing.
    //
    // Each also checks, once its reply is in, that the chat it asked about is
    // still the one on show. A tab tapped while a read was out would
    // otherwise get the previous chat's transcript, queue, questions, plan or
    // status. A reply for the chat left brought nothing up to date, so it
    // reports false and clears no mark.

    /// Every panel of the chat on show, together. Each runs regardless of the
    /// others.
    private func fetchPanels() async -> Bool {
        async let status = fetchStatus()
        async let plan = fetchPlan()
        async let queue = fetchQueue()
        async let interactions = fetchInteractions()
        async let timeline = fetchTimeline()
        return await [status, plan, queue, interactions, timeline].allSatisfy { $0 }
    }

    private func fetchTimeline() async -> Bool {
        guard let threadID = selectedThreadID else { return true }
        guard case .chatProjection(_, let items, let total)? = await request(
            GetChatProjectionRequest(threadID: threadID, limit: Self.window), keep: .projection(thread: threadID))
        else { return false }
        guard selectedThreadID == threadID else { return false }
        adopt(items, of: total)
        return true
    }

    private func fetchQueue() async -> Bool {
        guard let threadID = selectedThreadID else { return true }
        guard case .queuedChatInputs(_, let inputs)? = await request(
            ListQueuedChatInputsRequest(threadID: threadID)) else { return false }
        guard selectedThreadID == threadID else { return false }
        queued = inputs
        return true
    }

    private func fetchInteractions() async -> Bool {
        guard let threadID = selectedThreadID else { return true }
        guard case .providerInteractions(let interactions)? = await request(
            ListProviderInteractionsRequest(threadID: threadID, pendingOnly: true)) else { return false }
        guard selectedThreadID == threadID else { return false }
        pendingInteractions = interactions.filter(\.isPending)
        return true
    }

    private func fetchPlan() async -> Bool {
        guard let threadID = selectedThreadID else { return true }
        guard case .chatPlan(_, let planMode, _, let markdown)? = await request(
            GetChatPlanRequest(threadID: threadID)) else { return false }
        guard selectedThreadID == threadID else { return false }
        self.planMode = planMode
        planMarkdown = markdown
        return true
    }

    private func fetchStatus() async -> Bool {
        guard let sessionID else { return true }
        let threadID = selectedThreadID
        guard case .sessionStatus(let status)? = await request(
            GetSessionStatusRequest(sessionID: sessionID)) else { return false }
        guard self.sessionID == sessionID, selectedThreadID == threadID else { return false }
        sessionStatus = status
        return true
    }

    // --- Acting ------------------------------------------------------------

    /// Queues a turn, starting the thread's session first when it has none.
    ///
    /// The order matters: an input queued against a thread with no live session
    /// sits there with nothing to drain it.
    /// False when the turn could not be queued.
    @discardableResult
    public func send(_ text: String) async -> Bool {
        await queue(text)
    }

    /// Asks the agent in the chat on show to do a git action, in the prompt
    /// the daemon writes for it. False when it could not be asked.
    ///
    /// The chat shows the daemon's short marker rather than the prompt, which
    /// is saved against the chat for anyone who wants to read it.
    @discardableResult
    public func ask(_ action: WorkspaceGitAction) async -> Bool {
        guard let thread = selectedThread, thread.sessionKind != .shell else { return false }
        guard case .workspaceGitActionPrompt(let prompt, let visibleInput)? = await request(
            GetWorkspaceGitActionPromptRequest(
                workspace: workspace, action: action, threadID: thread.id))
        else { return false }
        // The prompt was written for `thread`, and saved against it. Another
        // tab may be on show by now; the action still goes where it was asked.
        return await queue(prompt, visibleInput: visibleInput, to: thread)
    }

    /// The first open chat with an agent behind it: where a git action goes
    /// when the chat on show is a terminal. A terminal is not a chat.
    public var firstAgentThread: ChatThread? {
        threads.first { $0.sessionKind != .shell }
    }

    /// Queues into `target`, or the chat on show when none is named.
    @discardableResult
    private func queue(_ text: String, visibleInput: String? = nil, to target: ChatThread? = nil) async -> Bool {
        let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty, let thread = target ?? selectedThread else { return false }
        isSending = true
        defer { isSending = false }

        // `sessionID` is the chat on show's. A chat that is no longer on show
        // has its own, if the store or the session has heard of one.
        var known = thread.id == selectedThreadID ? sessionID : threadSessions[thread.id]
        if known == nil, thread.id != selectedThreadID {
            known = await session.cachedSessionID(forThread: thread.id)
        }
        if known == nil {
            // The daemon answers either way depending on whether it could spawn
            // immediately: `session_spawned` carries the id, `session_spawn_queued`
            // does not and the id arrives later on the event stream. Treating the
            // queued answer as a failure would drop the turn on the floor, which
            // is exactly what it did before a real agent was pointed at this.
            switch await request(
                EnsureChatThreadSessionRequest(
                    workspace: workspace, threadID: thread.id, kind: thread.sessionKind)) {
            case .sessionSpawned(let sessionID, _, _, _):
                threadSessions[thread.id] = sessionID
                // Only the chat on show's session backs Stop, Model and Effort.
                if thread.id == selectedThreadID { self.sessionID = sessionID }
            case .sessionSpawnQueued:
                break
            case .none:
                composerError = composerError ?? "Could not start a \(thread.provider) session."
                return false
            case .some(let other):
                ArchcarLog.store.error(
                    "session start got an unexpected response=\(String(describing: other), privacy: .private)")
                composerError = "Could not start a \(thread.provider) session. \(UserFacingMessage.unexpectedResponse)"
                return false
            }
        }

        guard await request(
            QueueChatInputRequest(
                threadID: thread.id, input: trimmed, visibleInput: visibleInput,
                sessionKind: thread.sessionKind)) != nil
        else { return false }
        composerError = nil
        await refreshQueue()
        return true
    }

    public func interrupt() async {
        guard let sessionID else { return }
        _ = await request(InterruptTurnRequest(sessionID: sessionID))
    }

    /// Does what the card about a stop offered. `card` names the stop it was
    /// read from, so an answer never counts for a newer one.
    public func answer(_ card: ChatStopCard, with action: ChatStopCard.Action) async {
        guard let threadID = selectedThreadID, !isAnsweringStop else { return }
        isAnsweringStop = true
        defer { isAnsweringStop = false }
        let answered: ArchcarResponse? = switch action {
        case .resumeAll:
            await request(ResumeInterruptedChatsRequest())
        case .proceed, .takeBack:
            await request(
                ContinueChatRequest(threadID: threadID, stopID: card.stopID, cancel: action == .takeBack))
        }
        // A refusal marks everything on screen as old, and the chat may have
        // gone on or stopped anew: all of it is read again.
        if answered != nil { composerError = nil } else { await refreshAll() }
        await refreshStops()
    }

    public func removeQueued(_ input: QueuedChatInput) async {
        _ = await request(RemoveQueuedChatInputRequest(queueID: input.id))
        await refreshQueue()
    }

    public func moveQueued(_ input: QueuedChatInput, up: Bool) async {
        _ = await request(MoveQueuedChatInputRequest(queueID: input.id, up: up))
        await refreshQueue()
    }

    /// Switches the model on the live session. Both providers accept it
    /// mid-session, so this takes effect on the turn after it.
    public func setModel(_ model: String) async {
        guard let sessionID else {
            composerError = "Start the chat before switching model."
            return
        }
        _ = await request(SetSessionModelRequest(sessionID: sessionID, model: model))
        await refreshThreads()
    }

    public func setEffort(_ effort: String) async {
        guard let sessionID else {
            composerError = "Start the chat before switching effort."
            return
        }
        _ = await request(SetSessionEffortRequest(sessionID: sessionID, effort: effort))
        await refreshThreads()
    }

    /// True once a session is backing this chat, which is what the model and
    /// effort controls need.
    public var hasLiveSession: Bool { sessionID != nil }

    public func setPlanMode(_ enabled: Bool) async {
        guard let threadID = selectedThreadID else { return }
        // Only what the daemon took, and only for the chat it was asked about.
        guard await request(SetChatPlanModeRequest(threadID: threadID, planMode: enabled)) != nil,
              selectedThreadID == threadID else { return }
        planMode = enabled
    }

    /// Whether the daemon took an answer to a blocked agent.
    public enum ResolveOutcome: Sendable, Equatable {
        case success
        case failure(String)
    }

    /// A sentence for a failed resolve. The daemon and transport errors carry
    /// their own (`LocalizedError`), and a cancelled request gets
    /// `UserFacingMessage`'s; none of them claim the answer was
    /// or was not applied: the daemon applies it before replying, so a dropped
    /// link can lose the reply to an answer that already went through.
    nonisolated static func resolveFailureMessage(for error: any Error) -> String {
        switch error {
        case is DaemonSessionError, is ArchcarTransportError, is CancellationError:
            UserFacingMessage.describing(error)
        default: "Couldn't reach the daemon."
        }
    }

    /// Answers a blocked agent. This is the reason the app exists on a phone.
    ///
    /// A failure leaves the interaction pending: on a flaky link the caller
    /// has to say so rather than let the user believe the agent is unblocked.
    @discardableResult
    public func resolve(
        _ interaction: ProviderInteraction, with resolution: InteractionResolution
    ) async -> ResolveOutcome {
        // Not the shared `request` helper: the sheet needs the sentence back
        // as the outcome, not only in `composerError`.
        do {
            _ = try await session.request(
                ResolveProviderInteractionRequest(interactionID: interaction.id, resolution: resolution))
        } catch {
            let connected = await session.connectionState == .connected
            markStale(disconnected: !connected)
            let message = Self.resolveFailureMessage(for: error)
            composerError = message
            return .failure(message)
        }
        composerError = nil
        await refreshInteractions()
        return .success
    }

    /// What a chat is called until its agent names it, as on the desktop.
    public nonisolated static let newChatTitle = "New chat"

    /// Opens a chat and starts its agent on the chosen model, so the agent is
    /// there before the first message. Nil when the chat was not made, with
    /// the reason in `composerError`; an agent that did not start leaves its
    /// reason there too, and the next message tries again.
    public func startChat(with choice: AgentChoice, title: String) async -> ChatThread? {
        composerError = nil
        guard case .chatThreadCreated(let thread)? = await request(
            CreateChatThreadRequest(workspace: workspace, provider: choice.agent, title: title))
        else {
            composerError = composerError ?? "Could not start the chat."
            return nil
        }
        let response = await request(
            EnsureChatThreadSessionRequest(
                workspace: workspace, threadID: thread.id, kind: thread.sessionKind,
                harness: SessionHarnessOptions(model: choice.model)))
        if case .sessionSpawned(let sessionID, _, _, _)? = response {
            threadSessions[thread.id] = sessionID
        }
        let failure = response == nil ? composerError : nil
        await refreshThreads()
        await select(threadID: thread.id)
        if let failure { composerError = failure }
        return thread
    }

    // --- Events ------------------------------------------------------------

    /// What an event invalidates for the thread on screen. Events for other
    /// threads are dropped: on a phone only one conversation is visible, and
    /// refetching the rest would spend the link on nothing.
    public nonisolated static func refreshKind(for event: ArchcarEvent, thread: Int64?) -> RefreshKind? {
        switch event {
        case .sessionMessagesUpdated(let threadID):
            return threadID == thread ? .timeline : nil
        case .turnCompleted(_, let threadID, _, _):
            return threadID == thread ? .timeline : nil
        case .chatQueueUpdated(let threadID):
            return threadID == thread ? .queue : nil
        case .chatPlanUpdated(let threadID, _, _):
            return threadID == thread ? .plan : nil
        case .providerInteractionRequested(let interaction),
             .providerInteractionResolved(let interaction):
            return interaction.threadID == thread ? .interactions : nil
        case .sessionReady(_, let threadID), .sessionCapabilitiesChanged(_, let threadID, _):
            return threadID == thread ? .status : nil
        case .sessionStarted(_, let threadID, _, _, _):
            return threadID == thread ? .status : nil
        case .sessionExited, .sessionError:
            return .status
        case .chatThreadRenamed, .inventoryChanged:
            return .threads
        case .sessionSpawnQueued, .sessionScreenUpdated, .summaryUpdated, .taskUpdated,
             .workspaceRenamed, .backgroundTaskUpdated, .archductorsChanged,
             .chatStopChanged, .decisionAsked, .unknown:
            return nil
        }
    }

    /// Runs for as long as the chat is on screen.
    ///
    /// While the stream is down — dropped, or not up yet when the chat opened
    /// — the chat is marked stale, without waiting for a request to fail.
    /// Once the session has reconnected this resubscribes and refetches
    /// everything on screen, because whatever happened in between was missed.
    public func observe() async {
        var missedEvents = false
        while !Task.isCancelled {
            if await session.connectionState != .connected { markStale(disconnected: true) }
            // Subscribe before refetching, so an event that lands during the
            // refetch is not lost between the two.
            guard let subscription = await session.connectedEvents() else { return }
            if missedEvents || subscription.waited { await resync() }
            for await event in subscription.events {
                // A session event also teaches the store which session backs
                // this thread, which is what `interrupt` needs.
                if case .sessionStarted(let sessionID, let threadID, _, _, _) = event,
                   threadID == selectedThreadID {
                    self.sessionID = sessionID
                }
                if case .sessionExited(let sessionID, _) = event, sessionID == self.sessionID {
                    self.sessionID = nil
                    sessionStatus = nil
                }
                await noteForTabMarks(event)
                // Of any chat: its tab says so, and "Resume all" counts it.
                if case .chatStopChanged = event { await refreshStops() }
                guard let kind = Self.refreshKind(for: event, thread: selectedThreadID) else { continue }
                switch kind {
                case .threads: await refreshThreads()
                case .timeline: refreshTimelineSoon()
                case .queue: await refreshQueue()
                case .plan: await refreshPlan()
                case .interactions: await refreshInteractions()
                case .status: await refreshStatus()
                }
            }
            guard !Task.isCancelled else { return }
            markStale(disconnected: true)
            missedEvents = true
        }
    }

    /// Refetches everything on screen after a reconnect, and clears the stale
    /// mark only if every sub-fetch succeeded while the connection is still
    /// up: a later one succeeding says nothing about an earlier one that
    /// failed.
    private func resync() async {
        await resyncPanels()
        // After the panels: the tabs matter less than the chat on show. A
        // question answered or an agent stopped while the link was down must
        // not leave its tab saying otherwise.
        await seedTabMarks(rereading: true)
    }

    private func resyncPanels() async {
        // A mark landing while any fetch below is in flight must win.
        let revision = staleRevision
        // Each runs regardless of the others, so no `&&` short-circuit.
        let gotThreads = await fetchThreads()
        guard let threadID = selectedThreadID else {
            await clearStale(afterRefetchSucceeded: gotThreads, clearing: .threads, unchangedSince: revision)
            return
        }
        // The reconnect's replay may have named a session this store has not
        // seen, for instance one started while the link was down.
        let known = await session.cachedSessionID(forThread: threadID)
        guard selectedThreadID == threadID else { return }
        if let known {
            sessionID = known
        } else if let current = sessionID {
            // The replay has not named it — it may not have landed yet, or
            // the session exited while the link was down and its
            // `session_exited` was missed. Ask, rather than keep Stop, Model
            // and Effort pointed at a session that is gone.
            await reconcileSession(current)
        }
        let gotPanels = await fetchPanels()
        await clearStale(
            afterRefetchSucceeded: gotThreads && gotPanels, clearing: .all, unchangedSince: revision)
    }

    /// Forgets `sessionID` if the daemon says it is no longer running.
    ///
    /// Only an answer counts: "unknown session" or a non-running status
    /// clears it, while a dropped link keeps it, since that says nothing
    /// about the session.
    private func reconcileSession(_ sessionID: Int64) async {
        let isGone: Bool
        do {
            let response = try await session.request(GetSessionStatusRequest(sessionID: sessionID))
            if case .sessionStatus(let status) = response {
                // The same test the daemon's subscribe replay applies.
                isGone = status.status != "running"
            } else {
                isGone = false
            }
        } catch DaemonSessionError.daemon(_) {
            isGone = true
        } catch {
            isGone = false
        }
        guard isGone, self.sessionID == sessionID else { return }
        self.sessionID = nil
        sessionStatus = nil
    }

    /// Marks the chat stale when a request fails, but never clears the mark:
    /// an action succeeding says nothing about whether what is on screen is
    /// current. Only a refetch clears it, through `clearStale`.
    private func request<Body: ArchcarRequestBody>(_ body: Body, keep: CacheKey? = nil) async -> ArchcarResponse? {
        do {
            return try await session.request(body, keep: keep)
        } catch {
            let connected = await session.connectionState == .connected
            markStale(disconnected: !connected)
            composerError = UserFacingMessage.describing(error)
            return nil
        }
    }

    private struct StalePanels: OptionSet {
        let rawValue: Int
        static let threads = StalePanels(rawValue: 1 << 0)
        static let timeline = StalePanels(rawValue: 1 << 1)
        static let queue = StalePanels(rawValue: 1 << 2)
        static let plan = StalePanels(rawValue: 1 << 3)
        static let interactions = StalePanels(rawValue: 1 << 4)
        static let status = StalePanels(rawValue: 1 << 5)
        static let all: StalePanels = [.threads, .timeline, .queue, .plan, .interactions, .status]
    }

    /// Lifts the marks on `panels` only, the ones the refetch covered. A
    /// batch passes the revision it read before its first fetch.
    private func clearStale(
        afterRefetchSucceeded succeeded: Bool, clearing panels: StalePanels, unchangedSince: Int? = nil
    ) async {
        guard await StaleClearing.mayClear(
            afterRefetchSucceeded: succeeded, on: session, store: self, unchangedSince: unchangedSince)
        else { return }
        if panels.contains(.threads) { threadsStale = false }
        if panels.contains(.timeline) { timelineStale = false }
        if panels.contains(.queue) { queueStale = false }
        if panels.contains(.plan) { planStale = false }
        if panels.contains(.interactions) { interactionsStale = false }
        if panels.contains(.status) { statusStale = false }
    }

    /// A failed request or a dropped stream says nothing about which panel
    /// missed what, so every panel is marked.
    private func markStale(disconnected: Bool) {
        threadsStale = true
        timelineStale = true
        queueStale = true
        planStale = true
        interactionsStale = true
        statusStale = true
        isDisconnected = disconnected
        staleRevision += 1
    }
}

extension ChatStore: StaleRevisioned {}
