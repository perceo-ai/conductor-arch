import Foundation

/// The workspace status indicator, with the desktop's vocabulary and order.
///
/// The vocabulary is deliberately identical across surfaces: a workspace that
/// reads "running" on the desktop must not read "blocked" on a phone. Note that
/// `blocked` comes from blocked *tasks*, as it does there — `awaitingInput` is
/// a real and urgent signal, but it is surfaced as its own chip rather than
/// forked into this scale.
public enum WorkspaceStatusKind: String, Sendable, CaseIterable {
    case archived
    case blocked
    case running
    case review
    case changes
    case idle

    /// Precedence: archived first, then a blocked task (it needs a human), then
    /// live work, then an open PR under review, then uncommitted changes, else
    /// idle. First match wins.
    public static func kind(for workspace: WorkspaceSummary) -> WorkspaceStatusKind {
        if workspace.status == "archived" { return .archived }
        if workspace.blockedTasks > 0 { return .blocked }
        if workspace.runRunning || workspace.activeSessions > 0 { return .running }
        if workspace.pullRequestNumber != nil,
           (workspace.pullRequestState ?? "").lowercased() == "open" { return .review }
        if workspace.changedFiles > 0 { return .changes }
        return .idle
    }

    /// The desktop's colour for this state, from the theme's workspace roles,
    /// so the marks match across surfaces and follow the mode.
    public func color(in palette: Palette) -> ColorComponents {
        switch self {
        case .blocked: palette.workspaceBlocked
        case .running: palette.workspaceRunning
        case .review: palette.workspaceReview
        case .changes: palette.workspaceChanges
        case .idle: palette.workspaceIdle
        case .archived: palette.workspaceArchived
        }
    }

    public var label: String {
        switch self {
        case .blocked: "Blocked"
        case .running: "Running"
        case .review: "In review"
        case .changes: "Has changes"
        case .idle: "Idle"
        case .archived: "Archived"
        }
    }
}

/// Whether anything is live in a workspace, for the row's activity indicator.
/// Ported from `workspaceRowActivity`.
public struct WorkspaceActivity: Sendable, Equatable {
    public let count: Int
    public let title: String

    public static func activity(for workspace: WorkspaceSummary) -> WorkspaceActivity? {
        let agents = workspace.activeSessions
        let run = workspace.runRunning ? 1 : 0
        guard agents + run > 0 else { return nil }

        var parts: [String] = []
        if agents > 0 { parts.append("\(agents) agent session\(agents == 1 ? "" : "s")") }
        if run > 0 { parts.append("run script") }
        return WorkspaceActivity(count: agents + run, title: "\(parts.joined(separator: " and ")) running")
    }
}
