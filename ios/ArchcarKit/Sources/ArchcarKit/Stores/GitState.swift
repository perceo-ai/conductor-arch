import Foundation

/// Where a workspace's branch stands: the one glyph at the start of its
/// sidebar row. Eleven states, first match wins, in the desktop's order
/// (`crates/rune-desktop/src/domain/git_state.rs`), so a workspace cannot
/// read "Checks failing" on one surface and "Unpushed commits" on another.
public enum GitStateKind: String, Sendable, CaseIterable {
    case noChanges
    case noPullRequest
    case uncommitted
    case unpushed
    case checksRunning
    case checksFailed
    case checksUnknown
    case behindBase
    case ready
    case merged
    case closed

    public static func kind(for workspace: WorkspaceSummary) -> GitStateKind {
        let ahead = workspace.branchAhead ?? 0
        let behind = workspace.branchBehind ?? 0
        guard workspace.pullRequestNumber != nil else {
            if workspace.changedFiles > 0 { return .noPullRequest }
            if ahead > 0 { return .unpushed }
            if workspace.diffAdditions > 0 || workspace.diffDeletions > 0 { return .noPullRequest }
            return .noChanges
        }
        // An unrecognised or missing state reads as open, as the daemon assumes.
        switch workspace.pullRequestState?.lowercased() {
        case "merged": return .merged
        case "closed": return .closed
        default: break
        }
        if workspace.changedFiles > 0 { return .uncommitted }
        if ahead > 0 { return .unpushed }
        let checks = CheckVerdict(wire: workspace.pullRequestChecks)
        switch checks {
        case .failed: return .checksFailed
        case .running: return .checksRunning
        case .unknown, .passed:
            if behind > 0 { return .behindBase }
            return checks == .passed ? .ready : .checksUnknown
        }
    }

    /// What the state is called, in the desktop's words. `number` is the
    /// pull request's, for the two states that name it.
    public func title(pullRequest number: Int64? = nil) -> String {
        switch self {
        case .noChanges: "No changes"
        case .noPullRequest: "No pull request yet"
        case .uncommitted: "Uncommitted changes"
        case .unpushed: "Unpushed commits"
        case .checksRunning: "Checks running"
        case .checksFailed: "Checks failing"
        case .checksUnknown: "No checks reported"
        case .behindBase: "Behind base"
        case .ready: "Checks passed"
        case .merged: number.map { "Pull request #\($0) merged" } ?? "Pull request merged"
        case .closed: number.map { "Pull request #\($0) closed" } ?? "Pull request closed"
        }
    }

    /// The theme role the glyph is drawn in.
    public func color(in palette: Palette) -> ColorComponents {
        switch self {
        case .noChanges, .checksUnknown, .closed: palette.gitIdle
        case .noPullRequest: palette.gitNoPullRequest
        case .uncommitted, .unpushed: palette.gitLocal
        case .checksRunning: palette.gitRunning
        case .checksFailed: palette.gitFailing
        case .behindBase: palette.gitBehind
        case .ready: palette.gitReady
        case .merged: palette.gitMerged
        }
    }
}

/// The rolled-up result of a pull request's checks.
public enum CheckVerdict: Sendable, Equatable {
    case passed
    case failed
    case running
    /// No checks, only skipped ones, or a word this build does not know.
    case unknown

    public init(wire: String?) {
        switch wire?.lowercased() {
        case "success", "passed", "passing", "pass": self = .passed
        case "failing", "failed", "failure", "error": self = .failed
        case "pending", "running", "queued": self = .running
        default: self = .unknown
        }
    }
}

/// How daemon names are shown.
public enum DisplayName {
    /// A workspace's display name: `rune-foundation` reads as
    /// `Rune Foundation`. The stored name stays the identifier.
    public static func workspace(_ name: String) -> String {
        name.split(whereSeparator: { $0 == "-" || $0 == "_" })
            .map { $0.prefix(1).uppercased() + $0.dropFirst() }
            .joined(separator: " ")
    }
}

/// The one thing the pull request strip offers for a state, as the desktop's
/// action table has it. Every one of them asks the agent; none runs git.
public enum PullRequestAction: String, Sendable, CaseIterable {
    case createPullRequest
    case push
    case fixChecks
    case updateBranch
    case review
    case merge

    public var label: String {
        switch self {
        case .createPullRequest: "Create pull request"
        case .push: "Push"
        case .fixChecks: "Fix checks"
        case .updateBranch: "Update branch"
        case .review: "Review"
        case .merge: "Merge"
        }
    }

    /// The prompt the daemon writes for it. Three share one: the agent reads
    /// the pull request and works out what it needs.
    public var prompt: WorkspaceGitAction {
        switch self {
        case .createPullRequest: .createPullRequest
        case .push: .pushBranch
        case .merge: .mergePullRequest
        case .fixChecks, .updateBranch, .review: .openPullRequest
        }
    }
}

extension GitStateKind {
    /// Nil when there is nothing to do.
    public var action: PullRequestAction? {
        switch self {
        case .noChanges: nil
        case .noPullRequest: .createPullRequest
        case .uncommitted, .unpushed: .push
        case .checksFailed: .fixChecks
        case .behindBase: .updateBranch
        case .checksRunning, .checksUnknown, .merged, .closed: .review
        case .ready: .merge
        }
    }

    /// What the strip says: the sidebar's words, but a finished pull request
    /// is one word, its number being on the strip already.
    public var stripTitle: String {
        switch self {
        case .merged: "Merged"
        case .closed: "Closed"
        default: title()
        }
    }
}
