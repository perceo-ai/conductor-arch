import Foundation

/// The Summary panel for one workspace: the handoff note, what the chat on
/// show is keeping track of, the work tracked on the branch, and the agent
/// sessions treading on each other.
///
/// It owns no truth: every refresh is a request, and events only say when to
/// ask again.
@MainActor
@Observable
public final class SummaryStore {
    public private(set) var summary: SavedSummary?
    public private(set) var tasks: [TrackedTask] = []
    public private(set) var overlaps: [SessionOverlap] = []
    /// What the briefing keeps for the chat on show. Nil when it keeps nothing.
    public private(set) var currentChat: String?
    /// The chat the briefing was last asked about.
    public private(set) var threadID: Int64?
    /// Why the briefing for `threadID` could not be read.
    public private(set) var briefingError: String?
    /// What is under way, in the desktop's words: "Refreshing…".
    public private(set) var busy: String?
    /// How the last action went.
    public private(set) var notice: String?
    public private(set) var loadError: String?
    public private(set) var isLoaded = false

    private let session: DaemonSession
    /// The workspace's name, which is how the daemon is asked about it.
    /// Follows a rename; see `rename(to:)`.
    public private(set) var workspace: String

    /// The daemon renamed the workspace, say after its first message. The
    /// store carries on under the new name, so nothing on screen is lost.
    public func rename(to name: String) { workspace = name }

    /// The workspace's id, under which its answers are kept for next time.
    private let workspaceID: Int64?

    public init(session: DaemonSession, workspace: String, workspaceID: Int64? = nil) {
        self.session = session
        self.workspace = workspace
        self.workspaceID = workspaceID
    }

    /// Shows what was kept from last time until current answers arrive.
    public func prime() async {
        guard !isLoaded, let workspaceID else { return }
        let summaries = await session.cached(.summaries(workspace: workspaceID))
        let tasks = await session.cached(.tasks(workspace: workspaceID))
        guard !isLoaded, case .summaries(_, let all)? = summaries else { return }
        summary = all.first { $0.scopeType == "workspace" }
        if case .tasks(_, let kept)? = tasks { self.tasks = kept }
        isLoaded = true
    }

    public var openTasks: [TrackedTask] { tasks.filter(\.isOpen) }

    /// Refetches everything, for the chat given.
    public func refresh(threadID: Int64?) async {
        // Another chat's text is never this chat's, even for a moment.
        if threadID != self.threadID {
            currentChat = nil
            briefingError = nil
        }
        self.threadID = threadID
        var failure: String?
        do {
            if case .summaries(_, let all) = try await session.request(
                ListSummariesRequest(workspace: workspace),
                keep: workspaceID.map { .summaries(workspace: $0) }) {
                summary = all.first { $0.scopeType == "workspace" }
            }
        } catch { failure = UserFacingMessage.describing(error) }
        if case .tasks(_, let tasks)? = try? await session.request(
            ListTasksRequest(workspace: workspace), keep: workspaceID.map { .tasks(workspace: $0) }) {
            self.tasks = tasks
        }
        if case .sessionOverlaps(_, let overlaps)? = try? await session.request(
            ListSessionOverlapsRequest(workspace: workspace)) {
            self.overlaps = overlaps
        }
        if let threadID {
            do {
                guard case .contextBriefing(let briefing) = try await session.request(
                    GetContextBriefingRequest(workspace: workspace, threadID: threadID))
                else { throw DaemonSessionError.daemon(UserFacingMessage.unexpectedResponse) }
                // A refresh for another chat may have started meanwhile.
                if self.threadID == threadID {
                    currentChat = briefing.currentChat
                    briefingError = nil
                }
            } catch {
                if self.threadID == threadID {
                    currentChat = nil
                    briefingError = "This chat's notes could not be read: \(UserFacingMessage.describing(error))"
                }
            }
        } else {
            currentChat = nil
            briefingError = nil
        }
        loadError = failure
        isLoaded = true
    }

    /// Has the daemon rebuild the summary from what happened since.
    public func refreshSummary() async {
        busy = "Refreshing…"
        defer { busy = nil }
        do {
            guard case .summaryRefreshed(_, let result) = try await session.request(
                RefreshSummaryRequest(workspace: workspace))
            else { throw DaemonSessionError.daemon(UserFacingMessage.unexpectedResponse) }
            summary = result.summary
            notice = result.changed ? "The summary was refreshed." : "Already up to date."
        } catch {
            notice = "The summary was not refreshed. \(UserFacingMessage.describing(error))"
        }
    }

    /// Asks an agent for a draft. Nil when none could be written; the notice
    /// says why.
    public func draft() async -> String? {
        busy = "Drafting…"
        defer { busy = nil }
        do {
            guard case .summaryDraft(_, let body) = try await session.request(
                DraftSummaryRequest(workspace: workspace))
            else { throw DaemonSessionError.daemon(UserFacingMessage.unexpectedResponse) }
            notice = "A draft is ready. Read it over, then save."
            return body
        } catch {
            notice = "A draft could not be written. \(UserFacingMessage.describing(error))"
            return nil
        }
    }

    /// Saves the text as the workspace's summary. False when it was not saved.
    public func save(_ text: String) async -> Bool {
        let body = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !body.isEmpty else {
            notice = "Write something before saving."
            return false
        }
        busy = "Saving…"
        defer { busy = nil }
        do {
            guard case .summarySaved(let saved) = try await session.request(
                SaveSummaryRequest(workspace: workspace, bodyMarkdown: body))
            else { throw DaemonSessionError.daemon(UserFacingMessage.unexpectedResponse) }
            summary = saved
            notice = "Saved."
            return true
        } catch {
            notice = "The summary was not saved. \(UserFacingMessage.describing(error))"
            return false
        }
    }

    public nonisolated static func invalidates(_ event: ArchcarEvent, workspace: String) -> Bool {
        switch event {
        case .summaryUpdated(let changed, _, _, _), .taskUpdated(let changed, _, _):
            return changed == workspace
        case .workspaceRenamed(let old, let new):
            return old == workspace || new == workspace
        default:
            return false
        }
    }

    /// Keeps the panel current while it is open.
    public func observe() async {
        while !Task.isCancelled {
            guard let subscription = await session.connectedEvents() else { return }
            if subscription.waited { await refresh(threadID: threadID) }
            for await event in subscription.events where Self.invalidates(event, workspace: workspace) {
                await refresh(threadID: threadID)
            }
        }
    }
}
