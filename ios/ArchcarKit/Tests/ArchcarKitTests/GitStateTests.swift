import Foundation
import Testing

@testable import ArchcarKit

private func workspace(
    name: String = "w", branch: String = "b", changedFiles: Int = 0, additions: Int = 0,
    ahead: Int? = nil, behind: Int? = nil, pr: Int64? = nil, prState: String? = nil,
    checks: String? = nil
) throws -> WorkspaceSummary {
    var optional = ""
    if let pr { optional += "\"pull_request_number\":\(pr)," }
    if let prState { optional += "\"pull_request_state\":\"\(prState)\"," }
    if let checks { optional += "\"pull_request_checks\":\"\(checks)\"," }
    if let ahead { optional += "\"branch_ahead\":\(ahead)," }
    if let behind { optional += "\"branch_behind\":\(behind)," }
    let json = """
    {"id":1,"name":"\(name)","repository_name":"r","path":"/p","branch":"\(branch)",
    "base_ref":"main","status":"active","open_todos":0,"active_sessions":0,
    "run_running":false,"changed_files":\(changedFiles),"diff_additions":\(additions),
    "diff_deletions":0,\(optional)"updated_at":"1000"}
    """
    return try JSONDecoder().decode(WorkspaceSummary.self, from: Data(json.utf8))
}

// The cases below are the desktop's own (`domain/git_state.rs`), so the two
// surfaces are held to one table.

@Test func withoutAPullRequestTheStateFollowsLocalWork() throws {
    #expect(GitStateKind.kind(for: try workspace()) == .noChanges)
    #expect(GitStateKind.kind(for: try workspace(changedFiles: 2)) == .noPullRequest)
    #expect(GitStateKind.kind(for: try workspace(ahead: 1)) == .unpushed)
    #expect(GitStateKind.kind(for: try workspace(additions: 4)) == .noPullRequest)
}

@Test func localWorkOutranksChecksAndFailureOutranksBehind() throws {
    let dirty = try workspace(changedFiles: 1, pr: 7, prState: "open", checks: "failing")
    #expect(GitStateKind.kind(for: dirty) == .uncommitted)
    let unpushed = try workspace(ahead: 2, pr: 7, prState: "open", checks: "failing")
    #expect(GitStateKind.kind(for: unpushed) == .unpushed)
    let failing = try workspace(behind: 3, pr: 7, prState: "open", checks: "failing")
    #expect(GitStateKind.kind(for: failing) == .checksFailed)
}

@Test func anOpenPullRequestReadsItsChecks() throws {
    func kind(_ checks: String?, behind: Int? = nil) throws -> GitStateKind {
        GitStateKind.kind(for: try workspace(behind: behind, pr: 7, prState: "open", checks: checks))
    }
    #expect(try kind("pending") == .checksRunning)
    #expect(try kind("pending", behind: 2) == .checksRunning)
    #expect(try kind("passing") == .ready)
    #expect(try kind("passing", behind: 2) == .behindBase)
    #expect(try kind(nil) == .checksUnknown)
    #expect(try kind("skipped") == .checksUnknown)
    #expect(try kind(nil, behind: 1) == .behindBase)
}

@Test func aFinishedPullRequestOutranksLocalWork() throws {
    let merged = try workspace(changedFiles: 3, pr: 4, prState: "MERGED")
    #expect(GitStateKind.kind(for: merged) == .merged)
    #expect(GitStateKind.merged.title(pullRequest: 4) == "Pull request #4 merged")
    let closed = try workspace(pr: 4, prState: "closed", checks: "failing")
    #expect(GitStateKind.kind(for: closed) == .closed)
    // A state the daemon did not name is an open pull request.
    #expect(GitStateKind.kind(for: try workspace(pr: 4, checks: "passing")) == .ready)
}

@Test func checkVerdictsReadEverySpellingTheDaemonHasUsed() {
    #expect(CheckVerdict(wire: "Failure") == .failed)
    #expect(CheckVerdict(wire: "success") == .passed)
    #expect(CheckVerdict(wire: "queued") == .running)
    #expect(CheckVerdict(wire: "skipped") == .unknown)
    #expect(CheckVerdict(wire: nil) == .unknown)
}

@Test func everyGitStateHasAColourInBothModes() {
    for palette in [Theme.dark, Theme.light] {
        #expect(GitStateKind.uncommitted.color(in: palette) == palette.accentFill)
        #expect(GitStateKind.checksFailed.color(in: palette) == palette.gitFailing)
        #expect(GitStateKind.closed.color(in: palette) == palette.textLabel)
    }
}

@Test func workspaceNamesAreShownAsTitles() {
    #expect(DisplayName.workspace("rune-foundation") == "Rune Foundation")
    #expect(DisplayName.workspace("fix_login--flow") == "Fix Login Flow")
    #expect(DisplayName.workspace("helix") == "Helix")
    #expect(DisplayName.workspace("") == "")
}

@Test func theFilterFindsAWorkspaceByTitleNameOrBranch() throws {
    let found = try workspace(name: "payments-retry", branch: "work/retry-queue")
    #expect(SidebarFilter.matches("", workspace: found))
    #expect(SidebarFilter.matches("  Payments R ", workspace: found))
    #expect(SidebarFilter.matches("payments-retry", workspace: found))
    #expect(SidebarFilter.matches("QUEUE", workspace: found))
    #expect(!SidebarFilter.matches("sidebar", workspace: found))
}

@Test func theStripOffersTheDesktopsActionForEachState() {
    let expected: [GitStateKind: PullRequestAction?] = [
        .noChanges: nil,
        .noPullRequest: .createPullRequest,
        .uncommitted: .push,
        .unpushed: .push,
        .checksRunning: .review,
        .checksFailed: .fixChecks,
        .checksUnknown: .review,
        .behindBase: .updateBranch,
        .ready: .merge,
        .merged: .review,
        .closed: .review,
    ]
    for kind in GitStateKind.allCases {
        #expect(kind.action == expected[kind]!, "\(kind)")
    }
}

@Test func threeActionsShareTheReviewPrompt() {
    #expect(PullRequestAction.createPullRequest.prompt == .createPullRequest)
    #expect(PullRequestAction.push.prompt == .pushBranch)
    #expect(PullRequestAction.merge.prompt == .mergePullRequest)
    for action in [PullRequestAction.fixChecks, .updateBranch, .review] {
        #expect(action.prompt == .openPullRequest)
    }
}

@Test func aFinishedPullRequestIsOneWordOnTheStrip() {
    #expect(GitStateKind.merged.stripTitle == "Merged")
    #expect(GitStateKind.closed.stripTitle == "Closed")
    #expect(GitStateKind.behindBase.stripTitle == "Behind base")
}
