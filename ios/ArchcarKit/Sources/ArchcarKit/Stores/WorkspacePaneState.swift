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
}

/// What a workspace's pane must keep when the pane itself is rebuilt: by a
/// rename, by opening another of its chats, or by leaving for another page
/// and coming back.
///
/// SwiftUI drops a view's `@State` with the view, so none of this can live
/// there.
@MainActor
@Observable
public final class WorkspacePaneState {
    public let drafts = ChatDrafts()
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
}

/// Every pane's state, for as long as the app runs.
///
/// Keyed by machine and workspace id, never by name: a rename keeps the same
/// state, and two machines' workspace ids do not collide.
@MainActor
public final class WorkspacePaneStates {
    private struct Key: Hashable {
        let daemon: String
        let workspace: Int64
    }

    private var states: [Key: WorkspacePaneState] = [:]

    public init() {}

    public func state(daemon: String, workspace: Int64) -> WorkspacePaneState {
        let key = Key(daemon: daemon, workspace: workspace)
        if let state = states[key] { return state }
        let state = WorkspacePaneState()
        states[key] = state
        return state
    }
}
