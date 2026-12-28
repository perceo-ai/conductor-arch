import Foundation

/// Which chats an Archductor looks after, so the phone stays quiet about them.
///
/// The person hears about such a chat from its Archductor. The daemon's pushes
/// and the desktop app follow the same rule (`looked_after` in
/// `crates/core/src/archductors.rs`).
public enum WatchedChats {
    /// The Archductors set to watch chat `threadID` of `workspace`, running or
    /// not. An Archductor's own chat is watched by nobody.
    static func watchers(
        in archductors: [Archductor], workspace: String?, threadID: Int64
    ) -> [Archductor] {
        guard !archductors.contains(where: { $0.threadID == threadID }) else { return [] }
        return archductors.filter { archductor in
            !archductor.watchPaused && archductor.targets.contains { target in
                switch target {
                case .workspace(let name): name == workspace
                case .chat(_, let thread, _): thread == threadID
                case .unknown: false
                }
            }
        }
    }

    /// Whether one of those watchers is running. One that is not may never
    /// pass a question on, so under it the chat speaks for itself.
    public static func lookedAfter(
        by archductors: [Archductor], workspace: String?, threadID: Int64
    ) -> Bool {
        watchers(in: archductors, workspace: workspace, threadID: threadID)
            .contains { $0.running == true }
    }

    /// Whether the chat `event` is about is looked after right now.
    ///
    /// Nothing announces that an Archductor stopped, so the loaded list may
    /// still call it running. The daemon is asked again before a notification
    /// is held back; when it cannot say, the notification is shown.
    @MainActor
    public static func isLookedAfter(
        _ event: ArchcarEvent, workspaces: WorkspacesStore?, archductors: ArchductorsStore?
    ) async -> Bool {
        guard let archductors, let threadID = EventNotificationDescriptor.threadID(of: event) else {
            return false
        }
        let workspace = workspaces?.workspaceName(forThread: threadID)
        // Just after a connect the list may not be here yet, and says nothing.
        let mayBeWatched = !archductors.hasLoaded
            || !watchers(in: archductors.archductors, workspace: workspace, threadID: threadID).isEmpty
        guard mayBeWatched, await archductors.loadCurrent() else { return false }
        return lookedAfter(by: archductors.archductors, workspace: workspace, threadID: threadID)
    }
}
