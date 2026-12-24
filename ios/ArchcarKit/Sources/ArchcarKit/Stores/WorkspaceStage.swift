import Foundation

/// What a workspace is waiting on: the Dashboard's columns and History's
/// order. Ported from `crates/rune-desktop/src/domain/stage.rs`, so the two
/// surfaces sort a workspace into the same place.
public enum WorkspaceStage: String, Sendable, CaseIterable {
    case needsYou
    case ready
    case running
    case review
    case archived

    /// The Dashboard's columns, left to right.
    public static let columns: [WorkspaceStage] = [.needsYou, .ready, .running, .review, .archived]

    /// First match wins. Waiting on a person outranks everything live: it is
    /// the only state that stops making progress until someone acts. An open
    /// pull request outranks a running agent: the workspace is in review, and
    /// its badges still say an agent is at work. Nil while it is being
    /// deleted, which is shown nowhere.
    public static func of(_ workspace: WorkspaceSummary) -> WorkspaceStage? {
        switch workspace.status {
        case "deleting": return nil
        case "archived": return .archived
        default: break
        }
        if workspace.awaitingInput || workspace.blockedTasks > 0 { return .needsYou }
        if workspace.pullRequestNumber != nil,
           (workspace.pullRequestState ?? "open").lowercased() == "open" { return .review }
        if workspace.runRunning || workspace.activeSessions > 0 { return .running }
        return .ready
    }

    public var title: String {
        switch self {
        case .needsYou: "Needs you"
        case .ready: "Ready"
        case .running: "Running"
        case .review: "Review"
        case .archived: "Archived"
        }
    }

    /// What its Dashboard column says when nothing is in it.
    public var emptyText: String {
        switch self {
        case .needsYou: "No agent is waiting"
        case .ready: "No ready workspaces"
        case .running: "Nothing running"
        case .review: "Nothing in review"
        case .archived: "No archived workspaces"
        }
    }

    /// How soon a person should look, most urgent first: History's order.
    public var urgency: Int {
        switch self {
        case .needsYou: 0
        case .running: 1
        case .review: 2
        case .ready: 3
        case .archived: 4
        }
    }

    public func color(in palette: Palette) -> ColorComponents {
        switch self {
        case .needsYou: palette.workspaceBlocked
        case .running: palette.workspaceRunning
        case .review: palette.workspaceReview
        case .ready: palette.workspaceIdle
        case .archived: palette.workspaceArchived
        }
    }
}

/// History's three views of the same list.
public enum HistoryFilter: String, Sendable, CaseIterable, Identifiable {
    case all = "All"
    case active = "Active"
    case archived = "Archived"

    public var id: String { rawValue }

    /// The workspaces it shows, most urgent stage first and, within a stage,
    /// the most recently touched first.
    public func apply(to workspaces: [WorkspaceSummary]) -> [WorkspaceSummary] {
        workspaces
            .compactMap { workspace in WorkspaceStage.of(workspace).map { (workspace, $0) } }
            .filter { _, stage in
                switch self {
                case .all: true
                case .active: stage != .archived
                case .archived: stage == .archived
                }
            }
            .sorted { left, right in
                if left.1.urgency != right.1.urgency { return left.1.urgency < right.1.urgency }
                return (Double(left.0.updatedAt) ?? 0) > (Double(right.0.updatedAt) ?? 0)
            }
            .map(\.0)
    }

    public var emptyTitle: String {
        switch self {
        case .all: "No workspaces yet"
        case .active: "No active workspaces"
        case .archived: "No archived workspaces"
        }
    }

    public var emptyDetail: String {
        switch self {
        case .all: "Workspaces you create show up here and stay after you archive them."
        case .active: "Everything here is archived. Restore one to pick it back up."
        case .archived: "A workspace you archive waits here until you restore it."
        }
    }
}
