import Foundation
import Testing

@testable import ArchcarKit

private func workspace(
    id: Int = 1, status: String = "active", awaiting: Bool = false, blocked: Int = 0,
    sessions: Int = 0, running: Bool = false, pr: Int? = nil, prState: String? = nil,
    updatedAt: Int = 1000
) throws -> WorkspaceSummary {
    var optional = ""
    if let pr { optional += "\"pull_request_number\":\(pr)," }
    if let prState { optional += "\"pull_request_state\":\"\(prState)\"," }
    let json = """
    {"id":\(id),"name":"w\(id)","repository_name":"r","path":"/p","branch":"b",
    "base_ref":"main","status":"\(status)","open_todos":0,"blocked_tasks":\(blocked),
    "active_sessions":\(sessions),"awaiting_input":\(awaiting),"run_running":\(running),
    "changed_files":0,"diff_additions":0,"diff_deletions":0,\(optional)"updated_at":"\(updatedAt)"}
    """
    return try JSONDecoder().decode(WorkspaceSummary.self, from: Data(json.utf8))
}

// The desktop's rule (`domain/stage.rs`), case for case.

@Test func aWorkspaceIsStagedByWhatItWaitsOn() throws {
    #expect(WorkspaceStage.of(try workspace()) == .ready)
    #expect(WorkspaceStage.of(try workspace(sessions: 1)) == .running)
    #expect(WorkspaceStage.of(try workspace(running: true)) == .running)
    #expect(WorkspaceStage.of(try workspace(pr: 4, prState: "open")) == .review)
    #expect(WorkspaceStage.of(try workspace(awaiting: true)) == .needsYou)
    #expect(WorkspaceStage.of(try workspace(blocked: 1)) == .needsYou)
    #expect(WorkspaceStage.of(try workspace(status: "archived")) == .archived)
}

@Test func waitingOutranksReviewAndReviewOutranksRunning() throws {
    #expect(WorkspaceStage.of(try workspace(awaiting: true, sessions: 2, pr: 4, prState: "open")) == .needsYou)
    #expect(WorkspaceStage.of(try workspace(sessions: 2, pr: 4, prState: "open")) == .review)
    // A finished pull request is not in review.
    #expect(WorkspaceStage.of(try workspace(sessions: 1, pr: 4, prState: "merged")) == .running)
    #expect(WorkspaceStage.of(try workspace(pr: 4, prState: "closed")) == .ready)
}

@Test func archivedOutranksEverythingAndDeletingIsShownNowhere() throws {
    #expect(WorkspaceStage.of(try workspace(status: "archived", awaiting: true)) == .archived)
    #expect(WorkspaceStage.of(try workspace(status: "deleting")) == nil)
}

@Test func historyPutsTheMostUrgentFirstThenTheNewest() throws {
    let list = [
        try workspace(id: 1, status: "archived", updatedAt: 900),
        try workspace(id: 2, updatedAt: 100),
        try workspace(id: 3, updatedAt: 200),
        try workspace(id: 4, sessions: 1, updatedAt: 50),
        try workspace(id: 5, awaiting: true, updatedAt: 10),
        try workspace(id: 6, status: "deleting", updatedAt: 999),
        try workspace(id: 7, pr: 1, prState: "open", updatedAt: 60),
    ]
    #expect(HistoryFilter.all.apply(to: list).map(\.id) == [5, 4, 7, 3, 2, 1])
    #expect(HistoryFilter.active.apply(to: list).map(\.id) == [5, 4, 7, 3, 2])
    #expect(HistoryFilter.archived.apply(to: list).map(\.id) == [1])
}

@Test func everyStageHasItsColumnAndItsWords() {
    #expect(WorkspaceStage.columns.map(\.title) == ["Needs you", "Ready", "Running", "Review", "Archived"])
    #expect(Set(WorkspaceStage.columns) == Set(WorkspaceStage.allCases))
    for stage in WorkspaceStage.allCases {
        #expect(!stage.emptyText.isEmpty)
    }
}

@Test func searchListsPagesThenWorkspacesAndSkipsArchivedOnes() throws {
    let list = [
        try workspace(id: 1),
        try workspace(id: 2, status: "archived"),
    ]
    let everything = QuickSearch.entries(matching: "", workspaces: list, archductors: [])
    #expect(everything.map(\.title) == ["Dashboard", "Attention", "History", "Settings", "W1"])
    #expect(everything.last?.hint == "r")
    #expect(everything.first?.hint == "Go")

    let pages = QuickSearch.entries(matching: " hist ", workspaces: list, archductors: [])
    #expect(pages.map(\.target) == [.page(.history)])

    // By repository name too, as the palette's hint is searchable there.
    let byRepository = QuickSearch.entries(matching: "r", workspaces: list, archductors: [])
    #expect(byRepository.contains { $0.target == .workspace(id: 1) })
    #expect(!byRepository.contains { $0.target == .workspace(id: 2) })

    #expect(QuickSearch.entries(matching: "zzz", workspaces: list, archductors: []).isEmpty)
}
