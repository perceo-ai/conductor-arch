import Foundation
import Testing

@testable import ArchcarKit

private func object(_ line: String) -> [String: Any]? {
    try? JSONSerialization.jsonObject(with: Data(line.utf8)) as? [String: Any]
}

private func payload(_ line: String) -> [String: Any]? { object(line)?["payload"] as? [String: Any] }

/// Answers what starting a workspace asks. `refusing` names a request type the
/// daemon turns down.
private func responder(refusing: String? = nil) -> @Sendable (String) -> String? {
    { line in
        guard let id = object(line)?["id"] as? String, let type = payload(line)?["type"] as? String
        else { return nil }
        let reply: String
        switch type {
        case refusing: reply = #"{"type":"error","message":"refused"}"#
        case "list_repositories": reply = #"{"type":"repositories","repositories":[]}"#
        case "create_workspace": reply = #"{"type":"workspace_created","name":"berlin"}"#
        case "get_inventory_snapshot":
            reply = """
            {"type":"inventory_snapshot","repositories":[],"workspaces":[{"id":7,"name":"berlin",\
            "repository_name":"demo","path":"/p","branch":"b","base_ref":"main","status":"active",\
            "open_todos":0,"active_sessions":0,"run_running":false,"changed_files":0,\
            "diff_additions":0,"diff_deletions":0,"updated_at":"2"}]}
            """
        case "list_chat_threads": reply = #"{"type":"chat_threads","workspace":"berlin","threads":[]}"#
        case "create_chat_thread":
            reply = """
            {"type":"chat_thread_created","thread":{"id":4,"provider":"claude","title":"New chat",\
            "status":"open","updated_at":"1"}}
            """
        case "ensure_chat_thread_session":
            reply = #"{"type":"session_spawn_queued","workspace":"berlin","kind":"claude"}"#
        case "queue_chat_input":
            reply = """
            {"type":"queued_chat_input","input":{"id":9,"thread_id":4,"input":"fix login","kind":"user",\
            "session_kind":"claude","created_at":"1","updated_at":"1"}}
            """
        case "list_repository_branches":
            reply = #"{"type":"repository_branches","repository":"demo","branches":["main","dev"]}"#
        // Answered, so a read these tests do not care about fails at once
        // instead of holding the store until its timeout.
        default: reply = #"{"type":"error","message":"not in this test"}"#
        }
        return #"{"id":"\#(id)","payload":\#(reply)}"#
    }
}

private func connected(refusing: String? = nil) async throws -> (MockDaemon, DaemonSession) {
    let daemon = try await MockDaemon()
    await daemon.respond(to: responder(refusing: refusing))
    let session = DaemonSession(address: await daemon.address, token: "t")
    try await session.connect()
    return (daemon, session)
}

private let claude = AgentChoice(agent: "claude", model: "claude-opus-5-5")
private let message = FirstMessage(text: "fix login", agent: claude)

/// The bug: a task made a worktree and nothing else. It has to reach an agent.
@MainActor
@Test func aTaskStartsAnAgentAndSendsItTheTask() async throws {
    let (daemon, session) = try await connected()
    let store = WorkspacesStore(session: session)

    let started = try #require(await store.startWorkspace(
        in: "demo", .branch(name: "", branch: "", baseRef: nil), firstMessage: message))

    #expect(started.workspace?.id == 7)
    #expect(started.threadID == 4)
    #expect(!started.firstMessageLost)
    let sent = await daemon.receivedLines.compactMap(payload)
    let steps = sent.compactMap { $0["type"] as? String }.filter {
        ["create_workspace", "create_chat_thread", "ensure_chat_thread_session", "queue_chat_input"].contains($0)
    }
    #expect(steps == [
        "create_workspace", "create_chat_thread", "ensure_chat_thread_session", "queue_chat_input",
    ])
    let ensure = try #require(sent.first { $0["type"] as? String == "ensure_chat_thread_session" })
    #expect(ensure["kind"] as? String == "claude")
    #expect((ensure["harness"] as? [String: Any])?["model"] as? String == "claude-opus-5-5")
    let queued = try #require(sent.first { $0["type"] as? String == "queue_chat_input" })
    #expect(queued["input"] as? String == "fix login")

    await session.disconnect()
    await daemon.stop()
}

/// The workspace exists by then, so it is reported rather than called a
/// failure: a second try would make a second workspace.
@MainActor
@Test(arguments: ["create_chat_thread", "ensure_chat_thread_session", "queue_chat_input"])
func aLostFirstMessageStillReportsTheWorkspace(refusing: String) async throws {
    let (daemon, session) = try await connected(refusing: refusing)
    let store = WorkspacesStore(session: session)

    let started = try #require(await store.startWorkspace(
        in: "demo", .branch(name: "", branch: "", baseRef: nil), firstMessage: message))

    #expect(started.firstMessageLost)
    #expect(started.workspace?.name == "berlin")
    #expect(started.threadID == (refusing == "create_chat_thread" ? nil : 4))

    await session.disconnect()
    await daemon.stop()
}

@MainActor
@Test func aRefusedWorkspaceStartsNothing() async throws {
    let (daemon, session) = try await connected(refusing: "create_workspace")
    let store = WorkspacesStore(session: session)

    #expect(await store.startWorkspace(
        in: "demo", .branch(name: "", branch: "", baseRef: nil), firstMessage: message) == nil)
    #expect(store.lastError?.contains("refused") == true)
    let types = await daemon.receivedLines.compactMap { payload($0)?["type"] as? String }
    #expect(!types.contains("create_chat_thread"))

    await session.disconnect()
    await daemon.stop()
}

@MainActor
@Test func aNewChatStartsItsAgentOnTheChosenModel() async throws {
    let (daemon, session) = try await connected()
    let store = ChatStore(session: session, workspace: "berlin")

    #expect(await store.startChat(with: claude, title: "New chat")?.id == 4)

    let ensure = try #require(await daemon.receivedLines.compactMap(payload).first {
        $0["type"] as? String == "ensure_chat_thread_session"
    })
    #expect(ensure["thread_id"] as? Int == 4)
    #expect((ensure["harness"] as? [String: Any])?["model"] as? String == "claude-opus-5-5")

    await session.disconnect()
    await daemon.stop()
}

@MainActor
@Test func aRefusedChatSaysWhy() async throws {
    let (daemon, session) = try await connected(refusing: "create_chat_thread")
    let store = ChatStore(session: session, workspace: "berlin")

    #expect(await store.startChat(with: claude, title: "New chat") == nil)
    #expect(store.composerError?.contains("refused") == true)

    await session.disconnect()
    await daemon.stop()
}

@MainActor
@Test func listsARepositorysBranches() async throws {
    let (daemon, session) = try await connected()
    #expect(await WorkspacesStore(session: session).branches(of: "demo") == ["main", "dev"])
    await session.disconnect()
    await daemon.stop()
}

// MARK: The form

private func provider(_ key: String, _ name: String) -> AgentProvider {
    AgentProvider(
        providerKey: key, displayName: name, launchable: true, managed: true, tier: "full",
        authGuidance: "Run `\(key) login`.")
}

private let providers = [provider("codex", "Codex"), provider("claude", "Claude Code"), provider("devin", "Devin CLI")]

@Test func theAgentIsThePickedOneThenTheRememberedOneThenTheFirst() {
    #expect(AgentChoice.resolve(picked: claude, remembered: nil, in: providers) == claude)
    #expect(AgentChoice.resolve(picked: nil, remembered: claude, in: providers) == claude)
    #expect(AgentChoice.resolve(picked: nil, remembered: nil, in: providers)
        == AgentChoice(agent: "codex", model: AgentModels.models(for: "codex").first))
    // A machine without the remembered agent, and a model since retired.
    #expect(AgentChoice.resolve(picked: nil, remembered: claude, in: [providers[0]])?.agent == "codex")
    #expect(AgentChoice.resolve(
        picked: nil, remembered: AgentChoice(agent: "claude", model: "claude-gone"), in: providers)
        == AgentChoice(agent: "claude", model: AgentModels.models(for: "claude").first))
    #expect(AgentChoice.resolve(picked: nil, remembered: nil, in: []) == nil)
}

@Test func aChoiceIsNamedAndSurvivesStorage() {
    #expect(claude.label(in: providers) == "Claude Code · Claude Opus 5.5")
    let bare = AgentChoice(agent: "devin", model: nil)
    #expect(bare.label(in: providers) == "Devin CLI")
    #expect(AgentChoice(stored: claude.stored) == claude)
    #expect(AgentChoice(stored: bare.stored) == bare)
    #expect(AgentChoice(stored: "") == nil)
}

@Test func theFormAsksForWhatItsSourceNeeds() {
    var form = NewWorkspaceForm()
    #expect(form.request == .branch(name: "", branch: "", baseRef: nil))
    #expect(form.firstMessage(to: claude) == nil)
    form.task = "  fix login \n"
    #expect(form.firstMessage(to: claude) == message)

    form.source = .branch
    // The task typed under another source is not sent.
    #expect(form.firstMessage(to: claude) == nil)
    form.name = " auth "
    form.base = "dev"
    #expect(form.request == .branch(name: "auth", branch: "", baseRef: "dev"))

    form.source = .github
    #expect(form.request == nil)
    form.number = "#12"
    #expect(form.request == .issue(number: 12))
    form.work = .pullRequest
    #expect(form.request == .pullRequest(number: 12))
    form.number = "0"
    #expect(form.request == nil)

    form.source = .linear
    #expect(form.request == nil)
    form.issue = " ENG-1 "
    #expect(form.request == .linear(id: "ENG-1"))
}

@Test func theSummarySaysWhatWillBeMade() {
    var form = NewWorkspaceForm()
    #expect(form.summary(agent: "Codex").map(\.value) == ["Named for you", "None"])
    form.task = "x"
    #expect(form.summary(agent: "Codex").map(\.value) == ["Named for you", "Sent to Codex"])
    form.source = .branch
    #expect(form.summary(agent: nil).map(\.label) == ["Workspace", "Branch", "Base"])
    form.source = .github
    #expect(form.summary(agent: nil).map(\.value) == ["Nothing selected yet"])
    form.number = "12"
    #expect(form.summary(agent: nil).map(\.value) == ["Issue #12"])
}
