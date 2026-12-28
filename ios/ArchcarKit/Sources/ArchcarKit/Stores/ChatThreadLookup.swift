import Foundation

/// What a tapped notification points at.
///
/// `daemonID` is the paired daemon that delivered it. Thread ids are per-daemon
/// SQLite rowids, so thread 42 on one daemon is an unrelated chat on another;
/// a tap is only resolved against the daemon it came from. Local notifications
/// carry it. APNs pushes do not, so for those it is nil.
///
/// `daemonSelfID` is the daemon's own stable self-id, stamped on a fresh APNs
/// push. Nil for local notifications and for pushes from an older daemon. It
/// is matched against the active session's learned self-id
/// (`DaemonSession.remoteDaemonSelfID`), never against `SavedDaemon.id` — the
/// two are separate identity spaces.
public struct NotificationTap: Sendable, Equatable {
    public let threadID: Int64
    public let daemonID: String?
    public let daemonSelfID: String?

    public init(threadID: Int64, daemonID: String?, daemonSelfID: String? = nil) {
        self.threadID = threadID
        self.daemonID = daemonID
        self.daemonSelfID = daemonSelfID
    }
}

/// Finds the workspace a chat thread belongs to, from the inventory snapshot
/// the workspace list already holds.
///
/// Notifications carry only a `thread_id`; this is what turns one into "open
/// that chat" and "the checkout chat finished" without a daemon round trip or
/// a payload change.
public enum ChatThreadLookup {
    public enum Resolution: Sendable, Equatable {
        case found(workspace: WorkspaceSummary, threadID: Int64)
        /// An Archductor's chat, which belongs to no workspace and opens on
        /// the Archductor's own page.
        case archductor(id: Int64, threadID: Int64)
        /// The snapshot has no such thread, or its workspace is gone: the chat
        /// was deleted since the notification was sent.
        case notFound(threadID: Int64)
    }

    /// The name of the workspace that owns `threadID`, or nil when the
    /// snapshot does not list it. Archived threads still count: their chat
    /// can still be opened and read.
    public static func workspaceName(
        forThread threadID: Int64,
        in chatThreads: [String: [ChatThread]]
    ) -> String? {
        // Sorted so a (malformed) thread listed under two workspaces resolves
        // the same way every time rather than by dictionary order.
        chatThreads.keys.sorted().first { name in
            chatThreads[name]?.contains { $0.id == threadID } ?? false
        }
    }

    /// The chat `threadID` names, and the workspace that owns it, from the
    /// snapshot the chat list already holds. What turns a bare thread id into
    /// "antix \u{b7} fix the parser / Done in 4m 12s" without a round trip.
    public static func chat(
        forThread threadID: Int64,
        in chatThreads: [String: [ChatThread]]
    ) -> (workspace: String, thread: ChatThread)? {
        for workspace in chatThreads.keys.sorted() {
            if let thread = chatThreads[workspace]?.first(where: { $0.id == threadID }) {
                return (workspace, thread)
            }
        }
        return nil
    }

    /// Resolves a tap against the active daemon's snapshot. A tap stamped with
    /// a different daemon is `.notFound` without looking: matching its thread
    /// number here would open an unrelated chat, which is worse than none.
    public static func resolve(
        _ tap: NotificationTap,
        activeDaemonID: String?,
        activeDaemonSelfID: String? = nil,
        workspaces: [WorkspaceSummary],
        chatThreads: [String: [ChatThread]],
        archductors: [Archductor] = []
    ) -> Resolution {
        if isFromAnotherDaemon(tap, activeDaemonID: activeDaemonID, activeDaemonSelfID: activeDaemonSelfID) {
            return .notFound(threadID: tap.threadID)
        }
        if let archductor = archductors.first(where: { $0.threadID == tap.threadID }) {
            return .archductor(id: archductor.id, threadID: tap.threadID)
        }
        return resolve(threadID: tap.threadID, workspaces: workspaces, chatThreads: chatThreads)
    }

    /// Whether `tap` is known to come from a daemon other than the active one.
    ///
    /// A push's self-id only counts when both sides have one. Unstamped (an
    /// older daemon) or not learned yet (an upgraded app that has not
    /// reconnected) routes against the active daemon, as before stamping
    /// existed: the hole stays open until the next connect learns the id,
    /// rather than every push breaking after an upgrade.
    public static func isFromAnotherDaemon(
        _ tap: NotificationTap, activeDaemonID: String?, activeDaemonSelfID: String?
    ) -> Bool {
        if let daemonID = tap.daemonID, daemonID != activeDaemonID { return true }
        if let selfID = tap.daemonSelfID, let activeSelfID = activeDaemonSelfID, selfID != activeSelfID {
            return true
        }
        return false
    }

    public static func resolve(
        threadID: Int64,
        workspaces: [WorkspaceSummary],
        chatThreads: [String: [ChatThread]]
    ) -> Resolution {
        guard
            let name = workspaceName(forThread: threadID, in: chatThreads),
            let workspace = workspaces.first(where: { $0.name == name })
        else {
            return .notFound(threadID: threadID)
        }
        return .found(workspace: workspace, threadID: threadID)
    }

    /// The chat, and the daemon if stamped, a tapped notification points at.
    public static func tap(fromUserInfo userInfo: [AnyHashable: Any]) -> NotificationTap? {
        guard let threadID = threadID(fromUserInfo: userInfo) else { return nil }
        let daemonID = (userInfo["daemon_id"] as? String).flatMap { $0.isEmpty ? nil : $0 }
        let daemonSelfID = (userInfo["daemon_self_id"] as? String).flatMap { $0.isEmpty ? nil : $0 }
        return NotificationTap(threadID: threadID, daemonID: daemonID, daemonSelfID: daemonSelfID)
    }

    /// The `thread_id` a tapped notification carries.
    ///
    /// Local notifications store it as an `Int64`; an APNs payload is decoded
    /// from JSON, so the same key arrives as an `NSNumber` (or, from a sender
    /// that quotes it, a string). Anything else means the notification is not
    /// about a chat.
    public static func threadID(fromUserInfo userInfo: [AnyHashable: Any]) -> Int64? {
        switch userInfo["thread_id"] {
        case let value as Int64:
            return value
        case let value as Int:
            return Int64(value)
        case let value as NSNumber:
            // A JSON 1.5 would otherwise truncate to thread 1.
            let int = value.int64Value
            return NSNumber(value: int) == value ? int : nil
        case let value as String:
            return Int64(value.trimmingCharacters(in: .whitespaces))
        default:
            return nil
        }
    }
}

extension WorkspacesStore {
    /// See ``ChatThreadLookup/workspaceName(forThread:in:)``.
    public func workspaceName(forThread threadID: Int64) -> String? {
        ChatThreadLookup.workspaceName(forThread: threadID, in: chatThreads)
    }

    /// The notification context for the chat `threadID` names: its workspace,
    /// title and agent, as far as the loaded snapshot knows them.
    public func notificationContext(forThread threadID: Int64?) -> NotificationContext {
        guard
            let threadID,
            let chat = ChatThreadLookup.chat(forThread: threadID, in: chatThreads)
        else {
            return NotificationContext()
        }
        return NotificationContext(workspace: chat.workspace, thread: chat.thread)
    }
}

extension ArchductorsStore {
    /// The notification context when `threadID` is an Archductor's chat, or
    /// nil when the loaded list has no such Archductor. Worded as the daemon
    /// words the push for it: "Archductor \u{b7} Release Captain".
    public func notificationContext(forThread threadID: Int64) -> NotificationContext? {
        guard let archductor = archductors.first(where: { $0.threadID == threadID }) else { return nil }
        return NotificationContext(
            workspace: "Archductor", chatTitle: archductor.name, provider: archductor.provider)
    }
}

extension NotificationContext {
    /// Names the chat an event is about, from whichever list has it.
    ///
    /// The workspace list never holds an Archductor's chat. A chat neither
    /// list knows may be an Archductor made a moment ago, or one whose list is
    /// still on its way after a connect, so that list is asked for once more
    /// before the notification settles for a bare thread number.
    @MainActor
    public static func naming(
        _ event: ArchcarEvent, workspaces: WorkspacesStore?, archductors: ArchductorsStore?
    ) async -> NotificationContext {
        guard let threadID = EventNotificationDescriptor.threadID(of: event) else {
            return NotificationContext()
        }
        if let known = archductors?.notificationContext(forThread: threadID) { return known }
        let chat = workspaces?.notificationContext(forThread: threadID) ?? NotificationContext()
        guard chat == NotificationContext(), let archductors, await archductors.loadCurrent() else { return chat }
        return archductors.notificationContext(forThread: threadID) ?? chat
    }
}
