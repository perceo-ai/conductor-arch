import Foundation
import Testing

@testable import ArchcarKit

// Mirrors desktop/src/lib/archductorTargets.test.ts case for case, so the two
// pickers cannot drift apart without one of these failing.

private typealias Selection = ArchductorTargetSelection

private let parity = Selection.PickedChat(threadID: 11, workspace: "changes-count", title: "Count parity")
private let badge = Selection.PickedChat(threadID: 12, workspace: "changes-count", title: "Badge follow-up")

@Test func pickingAWorkspaceImpliesItsChatsAndDropsThemAsSinglePicks() {
    var sel = Selection.empty.togglingChat(parity)
    #expect(sel.workspaceBox("changes-count") == .part)
    #expect(sel.chatBox(workspace: "changes-count", threadID: 11) == .on)
    #expect(sel.chatBox(workspace: "changes-count", threadID: 12) == .off)

    sel = sel.togglingWorkspace("changes-count")
    #expect(sel.workspaceBox("changes-count") == .on)
    #expect(sel.chatBox(workspace: "changes-count", threadID: 11) == .implied)
    #expect(sel.chatBox(workspace: "changes-count", threadID: 12) == .implied)
    #expect(sel.chats.isEmpty)
}

@Test func anImpliedChatDoesNotToggleOnItsOwn() {
    let sel = Selection.empty.togglingWorkspace("changes-count")
    #expect(sel.togglingChat(badge) == sel)
}

@Test func unpickingTheWorkspaceLeavesNothingPickedUnderIt() {
    let sel = Selection.empty.togglingWorkspace("berlin").togglingWorkspace("berlin")
    #expect(sel.workspaceBox("berlin") == .off)
    #expect(sel == .empty)
}

@Test func togglesASingleChatOffAgain() {
    let sel = Selection.empty.togglingChat(parity).togglingChat(parity)
    #expect(sel.chats.isEmpty)
    #expect(sel.workspaceBox("changes-count") == .off)
}

@Test func hintsAllChatsOrKOfNChats() {
    let sel = Selection.empty.togglingChat(parity)
    #expect(sel.workspaceHint("changes-count", chatCount: 2) == "1 of 2 chats")
    #expect(sel.workspaceHint("remote-listener", chatCount: 1) == "all chats · 1")
    #expect(sel.togglingWorkspace("remote-listener").workspaceHint("remote-listener", chatCount: 1) == "all chats · 1")
    #expect(Selection.empty.togglingChat(parity).workspaceHint("changes-count", chatCount: 1) == "1 of 1 chat")
}

@Test func summarisesLikeTheMockup() {
    let sel = Selection.empty
        .togglingWorkspace("remote-listener")
        .togglingWorkspace("ios-restyle")
        .togglingChat(parity)
    #expect(sel.summary == "2 workspaces · 1 chat")
    #expect(Selection.empty.togglingWorkspace("a").summary == "1 workspace · 0 chats")
    #expect(Selection.empty.summary == "Nothing selected")
}

@Test func convertsToTheDaemonsSpecsWorkspacesByNameChatsByID() {
    let sel = Selection.empty.togglingWorkspace("remote-listener").togglingChat(parity)
    #expect(sel.specs == [.workspace("remote-listener"), .chat(threadID: 11)])
    #expect(sel.displayTargets == [
        .workspace(name: "remote-listener"),
        .chat(workspace: "changes-count", threadID: 11, title: "Count parity"),
    ])
}

@Test func readsTargetsBackSkippingUnknownKindsAndCoveredChats() {
    let sel = Selection(targets: [
        .workspace(name: "berlin"),
        .chat(workspace: "berlin", threadID: 3, title: "covered"),
        .chat(workspace: "changes-count", threadID: 11, title: "Count parity"),
        .chat(workspace: "changes-count", threadID: 11, title: "duplicate"),
        .chat(workspace: nil, threadID: 99, title: "unplaced"),
        .unknown(kind: "repository"),
    ])
    #expect(sel.workspaces == ["berlin"])
    #expect(sel.chats == [parity])
}

@Test func targetLabelsNameChatsByTitleFallingBackToTheirID() {
    #expect(ArchductorTarget.workspace(name: "berlin").label == "berlin")
    #expect(ArchductorTarget.chat(workspace: "berlin", threadID: 4, title: "Fix it").label == "Fix it")
    #expect(ArchductorTarget.chat(workspace: "berlin", threadID: 4, title: nil).label == "#4")
}

// --- Picker groups --------------------------------------------------------

private let pickerGroups: [ArchductorPicker.Group] = [
    .init(repository: "conductor-arch", workspaces: [
        .init(name: "remote-listener", chats: [.init(threadID: 1, title: "Fix listener drop")]),
        .init(name: "changes-count", chats: [
            .init(threadID: 11, title: "Count parity"),
            .init(threadID: 12, title: "Badge follow-up"),
        ]),
    ]),
    .init(repository: "perceo-web", workspaces: [.init(name: "pricing-page", chats: [])]),
]

@Test func filterReturnsEverythingForAnEmptyQuery() {
    #expect(ArchductorPicker.filter(pickerGroups, query: "  ") == pickerGroups)
}

@Test func filterKeepsAMatchingWorkspaceWholeAndOthersOnlyForMatchingChats() {
    #expect(ArchductorPicker.filter(pickerGroups, query: "listener") == [
        .init(repository: "conductor-arch", workspaces: [pickerGroups[0].workspaces[0]]),
    ])
    #expect(ArchductorPicker.filter(pickerGroups, query: "badge") == [
        .init(repository: "conductor-arch", workspaces: [
            .init(name: "changes-count", chats: [.init(threadID: 12, title: "Badge follow-up")]),
        ]),
    ])
    #expect(ArchductorPicker.filter(pickerGroups, query: "PERCEO") == [pickerGroups[1]])
    #expect(ArchductorPicker.filter(pickerGroups, query: "nothing-like-this").isEmpty)
}

private func workspace(
    _ name: String, repo: String, status: String = "active", awaitingInput: Bool = false,
    activeSessions: Int = 0
) throws -> WorkspaceSummary {
    let json = """
    {"id":1,"name":"\(name)","repository_name":"\(repo)","path":"/p","branch":"b",
    "base_ref":"main","status":"\(status)","open_todos":0,"active_sessions":\(activeSessions),
    "awaiting_input":\(awaitingInput),"run_running":false,"changed_files":0,
    "diff_additions":0,"diff_deletions":0,"updated_at":"1"}
    """
    return try JSONDecoder().decode(WorkspaceSummary.self, from: Data(json.utf8))
}

private func thread(_ id: Int64, _ title: String, provider: String = "claude", archived: Bool = false) throws -> ChatThread {
    let archivedAt = archived ? #","archived_at":"5""# : ""
    let json = #"{"id":\#(id),"provider":"\#(provider)","title":"\#(title)","status":"idle","updated_at":"1"\#(archivedAt)}"#
    return try JSONDecoder().decode(ChatThread.self, from: Data(json.utf8))
}

@Test func pickerGroupsComeFromTheInventoryByRepository() throws {
    let groups = ArchductorPicker.groups(
        repositories: ["conductor-arch", "empty-repo"],
        workspaces: [
            try workspace("remote-listener", repo: "conductor-arch"),
            try workspace("old", repo: "conductor-arch", status: "archived"),
            try workspace("@archductors", repo: "conductor-arch"),
            try workspace("pricing-page", repo: "perceo-web"),
        ],
        chatThreads: [
            "remote-listener": [
                try thread(1, "Fix listener drop"),
                try thread(2, "", provider: "codex"),
                try thread(3, "Terminal", provider: "shell"),
                try thread(4, "Gone", archived: true),
            ],
            "@archductors": [try thread(40, "Release Captain")],
        ])
    #expect(groups == [
        .init(repository: "conductor-arch", workspaces: [
            .init(name: "remote-listener", chats: [
                .init(threadID: 1, title: "Fix listener drop"),
                .init(threadID: 2, title: "Chat #2"),
            ]),
        ]),
        // Not in the repository list, but its workspace still needs a home.
        .init(repository: "perceo-web", workspaces: [.init(name: "pricing-page", chats: [])]),
    ])
}

// --- Chip state -----------------------------------------------------------

@Test func workspaceChipStateReadsTheInventoryRow() throws {
    #expect(ArchductorTargetState.workspace(nil) == .init(tone: .muted, label: "not open"))
    #expect(ArchductorTargetState.workspace(try workspace("a", repo: "r"))
        == .init(tone: .muted, label: "idle"))
    #expect(ArchductorTargetState.workspace(try workspace("a", repo: "r", activeSessions: 2))
        == .init(tone: .ok, label: "working"))
    // Waiting on a person outranks working: it is the one state to surface.
    #expect(ArchductorTargetState.workspace(try workspace("a", repo: "r", awaitingInput: true, activeSessions: 1))
        == .init(tone: .warn, label: "needs input"))
}

@Test func archductorNeedsInputWhenAWatchedWorkspaceDoes() throws {
    let waiting = try workspace("berlin", repo: "r", awaitingInput: true)
    let rows = ["berlin": waiting]
    func make(_ targets: [ArchductorTarget]) -> Archductor {
        Archductor(
            id: 1, threadID: 2, name: "n", provider: "claude", workspace: "@archductors",
            targets: targets, watchPaused: false, directory: nil, createdAt: "1", updatedAt: "1")
    }
    #expect(ArchductorTargetState.needsInput(make([.workspace(name: "berlin")]), workspace: { rows[$0] }))
    #expect(ArchductorTargetState.needsInput(
        make([.chat(workspace: "berlin", threadID: 3, title: nil)]), workspace: { rows[$0] }))
    #expect(!ArchductorTargetState.needsInput(make([.workspace(name: "paris")]), workspace: { rows[$0] }))
    #expect(!ArchductorTargetState.needsInput(make([.unknown(kind: "x")]), workspace: { rows[$0] }))
    let asking = Archductor(
        id: 1, threadID: 2, name: "n", provider: "claude", workspace: "@archductors",
        targets: [], watchPaused: false, directory: nil, createdAt: "1", updatedAt: "1",
        decisions: [ArchductorDecision(id: 4, question: "Merge now?")])
    #expect(ArchductorTargetState.needsInput(asking, workspace: { rows[$0] }))
}

// --- Agents ---------------------------------------------------------------

@Test func agentChoicesAreManagedLaunchableAndNeverShell() {
    let providers = [
        AgentProvider(providerKey: "shell", displayName: "Shell", launchable: true, managed: true, tier: "none", authGuidance: ""),
        AgentProvider(providerKey: "codex", displayName: "Codex", launchable: true, managed: true, tier: "full", authGuidance: ""),
        AgentProvider(providerKey: "cursor", displayName: "Cursor", launchable: true, managed: false, tier: "none", authGuidance: ""),
    ]
    let choices = ArchductorAgents.choices(from: providers)
    #expect(choices.map(\.providerKey) == ["codex"])
    // Claude is not offered here, so the default falls to the first choice.
    #expect(ArchductorAgents.defaultChoice(in: choices) == "codex")
    #expect(ArchductorAgents.choices(from: []).map(\.providerKey) == ["claude", "codex"])
    #expect(ArchductorAgents.defaultChoice(in: ArchductorAgents.fallback) == "claude")
    #expect(ArchductorAgents.defaultChoice(in: ArchductorAgents.fallback, preferred: "codex") == "codex")
    #expect(ArchductorAgents.label("codex", providers: providers) == "Codex")
    #expect(ArchductorAgents.label("claude") == "Claude")
    #expect(ArchductorAgents.label("gemini") == "Gemini")
}
