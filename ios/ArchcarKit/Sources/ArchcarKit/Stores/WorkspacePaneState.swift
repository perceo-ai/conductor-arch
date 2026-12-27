import CoreGraphics
import Foundation

/// What is being typed in each chat's composer, one draft per chat.
///
/// Keyed by chat, so a draft stays with the tab it was typed in instead of
/// following the composer to the next one.
@MainActor
@Observable
public final class ChatDrafts {
    private var texts: [Int64?: String] = [:]

    public init() {}

    /// The draft for a chat; empty when it has none.
    public func text(for thread: Int64?) -> String { texts[thread] ?? "" }

    public func set(_ text: String, for thread: Int64?) {
        texts[thread] = text.isEmpty ? nil : text
    }

    /// Hands back the draft and clears it, for a send.
    public func take(for thread: Int64?) -> String {
        defer { texts[thread] = nil }
        return text(for: thread)
    }

    /// Every chat's draft, to keep across launches.
    var kept: [Int64: String] {
        get { Dictionary(uniqueKeysWithValues: texts.compactMap { key, text in key.map { ($0, text) } }) }
        set { for (thread, text) in newValue { texts[thread] = text } }
    }
}

/// A screen opened over a workspace's side panel.
public enum PanelRoute: Codable, Hashable, Sendable {
    case diff(path: String)
    case directory(prefix: String)
    case file(path: String)
}

/// How far each list and page was scrolled, by a name the view gives it.
///
/// Not observed: a scroll must not redraw anything.
@MainActor
public final class ScrollMemory {
    private var offsets = Recents<String, CGPoint>(limit: 60)

    public init() {}

    public subscript(name: String) -> CGPoint? {
        get { offsets[name] }
        set {
            guard let newValue, newValue != .zero else { return offsets.remove(name) }
            offsets.set(newValue, for: name)
        }
    }

    public var kept: [String: CGPoint] {
        get { Dictionary(uniqueKeysWithValues: offsets.keys.compactMap { key in offsets[key].map { (key, $0) } }) }
        set { for (name, offset) in newValue { offsets.set(offset, for: name) } }
    }
}

/// Where someone was in one chat: the message at the top of the screen, or
/// the end, and which of the agent's steps they had opened.
@MainActor
@Observable
public final class ChatPlace {
    public struct Anchor: Codable, Equatable, Sendable {
        /// The item, and how far its top is below the top of the screen.
        public let item: String
        public let offset: CGFloat
        public init(item: String, offset: CGFloat) {
            self.item = item
            self.offset = offset
        }
    }

    public var expanded: Set<String> = []
    public var queueShown = false
    /// Nil while reading the end, which is followed as it grows. Not
    /// observed: a scroll must not redraw the transcript.
    @ObservationIgnored public var anchor: Anchor?
    public var atTail: Bool { anchor == nil }

    struct Kept: Codable {
        var expanded: Set<String>
        var queueShown: Bool
        var anchor: Anchor?
    }

    /// Nil when there is nothing to remember.
    var kept: Kept? {
        guard anchor != nil || queueShown || !expanded.isEmpty else { return nil }
        return Kept(expanded: expanded, queueShown: queueShown, anchor: anchor)
    }

    init(_ kept: Kept? = nil) {
        guard let kept else { return }
        expanded = kept.expanded
        queueShown = kept.queueShown
        anchor = kept.anchor
    }
}

/// The stores behind one workspace's pane, kept while it is off screen so
/// coming back shows what was there and refreshes behind it.
@MainActor
public final class PaneStores {
    let session: DaemonSession
    public let chat: ChatStore
    public let review: ReviewStore
    public let files: FilesStore
    public let terminal: TerminalStore
    public let summary: SummaryStore
    public let scripts: ScriptsStore

    init(session: DaemonSession, workspace: WorkspaceSummary) {
        self.session = session
        let name = workspace.name, id = workspace.id
        chat = ChatStore(session: session, workspace: name, workspaceID: id)
        review = ReviewStore(session: session, workspace: name, workspaceID: id)
        files = FilesStore(session: session, workspace: name, workspaceID: id)
        // The shell is only spawned when the Terminal panel is opened; a
        // workspace should not gain a process because someone looked at it.
        terminal = TerminalStore(session: session, workspace: name)
        summary = SummaryStore(session: session, workspace: name, workspaceID: id)
        scripts = ScriptsStore(session: session, workspace: name, repository: workspace.repositoryName)
    }

    /// Renamed by the daemon, often after a chat's first message: the stores
    /// carry on under the new name, and nothing on screen is lost.
    public func rename(to name: String) {
        chat.rename(to: name)
        review.rename(to: name)
        files.rename(to: name)
        terminal.rename(to: name)
        summary.rename(to: name)
        scripts.rename(to: name)
    }
}

/// What a workspace's pane must keep when the pane itself is rebuilt: by
/// leaving for another page and coming back, or by the app starting again.
///
/// SwiftUI drops a view's `@State` with the view, so none of this can live
/// there.
@MainActor
@Observable
public final class WorkspacePaneState {
    public let drafts = ChatDrafts()
    public let scroll = ScrollMemory()
    /// Whether the side panel is showing rather than the chat.
    public var sideShown = false
    /// The side panel's section, by name.
    public var panel: String?
    /// What is open over the side panel.
    public var path: [PanelRoute] = []
    public var todoDraft = ""
    /// The summary being edited, or nil when it is not.
    public var summaryDraft: String?
    /// Not kept across launches: a command can have a password in it.
    public var commandDraft = ""
    /// Edits to files not saved yet, by path.
    private var edits = Recents<String, String>(limit: 5)
    /// The chat on show when the pane was last kept.
    public private(set) var lastChat: Int64?
    @ObservationIgnored private var places: [Int64: ChatPlace] = [:]
    @ObservationIgnored fileprivate var stores: PaneStores?
    @ObservationIgnored fileprivate var managerChat: (session: DaemonSession, thread: Int64, chat: ChatStore)?

    /// Where a transfer of this workspace is going, while it runs. The source
    /// must not take new work meanwhile: anything sent after the transcript
    /// and branch were taken is not in the target's copy.
    public private(set) var transferringTo: SavedDaemon?
    /// Why the last transfer stopped.
    public var transferError: String?
    /// Set when the source refused because an agent is still running.
    public var liveSessionTarget: SavedDaemon?

    public init() {}

    public var isTransferring: Bool { transferringTo != nil }

    /// Takes the lock. False when a transfer is already running.
    public func beginTransfer(to daemon: SavedDaemon) -> Bool {
        guard transferringTo == nil else { return false }
        transferringTo = daemon
        transferError = nil
        return true
    }

    public func endTransfer() { transferringTo = nil }

    public func place(in thread: Int64?) -> ChatPlace {
        let key = thread ?? 0
        if let place = places[key] { return place }
        let place = ChatPlace()
        places[key] = place
        return place
    }

    public func edit(of path: String) -> String? { edits[path] }

    public func setEdit(_ text: String?, of path: String) {
        if let text { edits.set(text, for: path) } else { edits.remove(path) }
    }

    /// The workspace's stores: the ones it already has, or new ones when the
    /// session behind them has been replaced.
    public func stores(session: DaemonSession, workspace: WorkspaceSummary) -> PaneStores {
        if let stores, stores.session === session { return stores }
        let made = PaneStores(session: session, workspace: workspace)
        stores = made
        return made
    }

    /// The chat store behind an Archductor, which has a chat and no workspace.
    public func managerChat(session: DaemonSession, archductor: Archductor) -> ChatStore {
        if let managerChat, managerChat.session === session, managerChat.thread == archductor.threadID {
            return managerChat.chat
        }
        let chat = ChatStore(session: session, workspace: archductor.workspace)
        managerChat = (session, archductor.threadID, chat)
        return chat
    }

    // --- Across launches ---------------------------------------------------

    struct Kept: Codable {
        var sideShown: Bool
        var panel: String?
        var path: [PanelRoute]
        var todoDraft: String
        var summaryDraft: String?
        var chat: Int64?
        var drafts: [Int64: String]
        var chats: [Int64: ChatPlace.Kept]
        var scroll: [String: CGPoint]
        var edits: [String: String]
    }

    /// The most of one unsaved file kept across launches.
    static let editLimit = 64 << 10
    /// The most chats whose place is kept per workspace, newest first.
    static let chatLimit = 20

    var kept: Kept {
        let chats = places.compactMapValues(\.kept).sorted { $0.key > $1.key }.prefix(Self.chatLimit)
        return Kept(
            sideShown: sideShown, panel: panel, path: path, todoDraft: todoDraft, summaryDraft: summaryDraft,
            chat: stores?.chat.selectedThreadID ?? lastChat, drafts: drafts.kept,
            chats: Dictionary(uniqueKeysWithValues: chats.map { ($0.key, $0.value) }), scroll: scroll.kept,
            edits: Dictionary(uniqueKeysWithValues: edits.keys.compactMap { path in
                edits[path].flatMap { $0.utf8.count <= Self.editLimit ? (path, $0) : nil }
            }))
    }

    convenience init(_ kept: Kept) {
        self.init()
        sideShown = kept.sideShown
        panel = kept.panel
        path = kept.path
        todoDraft = kept.todoDraft
        summaryDraft = kept.summaryDraft
        lastChat = kept.chat
        drafts.kept = kept.drafts
        places = kept.chats.mapValues { ChatPlace($0) }
        scroll.kept = kept.scroll
        for (path, text) in kept.edits { edits.set(text, for: path) }
    }

    fileprivate func dropStores() {
        lastChat = stores?.chat.selectedThreadID ?? lastChat
        stores = nil
        managerChat = nil
    }
}

/// Every pane's state, the panes used last.
///
/// Keyed by machine and id, never by name: a rename keeps the same state, and
/// two machines' workspace ids do not collide.
@MainActor
public final class WorkspacePaneStates {
    private struct Key: Hashable {
        let daemon: String
        let pane: String
    }

    /// One pane as written to the daemon's cache.
    public struct KeptPane: Codable {
        let pane: String
        let state: WorkspacePaneState.Kept
    }

    /// Panes whose drafts and places are remembered while the app runs.
    static let limit = 50
    /// Panes whose stores, and so transcripts, stay in memory.
    static let liveLimit = 6
    /// Panes remembered across launches.
    static let keptLimit = 20

    private var states: [Key: WorkspacePaneState] = [:]
    /// Least recently used first.
    private var order: [Key] = []

    public init() {}

    public func state(daemon: String, workspace: Int64) -> WorkspacePaneState {
        state(Key(daemon: daemon, pane: "workspace-\(workspace)"))
    }

    public func state(daemon: String, archductor: Int64) -> WorkspacePaneState {
        state(Key(daemon: daemon, pane: "archductor-\(archductor)"))
    }

    private func state(_ key: Key) -> WorkspacePaneState {
        if let state = states[key], order.last == key { return state }
        let state = states[key] ?? WorkspacePaneState()
        states[key] = state
        order.removeAll { $0 == key }
        order.append(key)
        trim()
        return state
    }

    private func trim() {
        for key in order.dropLast(Self.liveLimit) { states[key]?.dropStores() }
        // One being transferred is locked by its state, so that stays.
        for key in order.dropLast(Self.limit) where states[key]?.isTransferring != true {
            states[key] = nil
            order.removeAll { $0 == key }
        }
    }

    /// Lets go of the stores bound to a session that is over. Where the person
    /// was stays.
    public func dropStores() {
        for state in states.values { state.dropStores() }
    }

    /// Forgets a daemon's panes: its connection was removed.
    public func forget(daemon: String) {
        for key in order where key.daemon == daemon { states[key] = nil }
        order.removeAll { $0.daemon == daemon }
    }

    public func kept(daemon: String) -> [KeptPane] {
        order.filter { $0.daemon == daemon }.suffix(Self.keptLimit).compactMap { key in
            states[key].map { KeptPane(pane: key.pane, state: $0.kept) }
        }
    }

    /// Brings back panes from an earlier launch. What this launch already
    /// knows is newer.
    public func restore(_ panes: [KeptPane], daemon: String) {
        let old = panes.map { (Key(daemon: daemon, pane: $0.pane), $0.state) }.filter { states[$0.0] == nil }
        for (key, kept) in old { states[key] = WorkspacePaneState(kept) }
        order.insert(contentsOf: old.map(\.0), at: 0)
        trim()
    }
}
