import CoreGraphics
import Foundation
import Testing

@testable import ArchcarKit

// Leaving a chat, a section or a workspace and coming back shows what was
// there, at once, with the refetch behind it; so does the next launch.

private func payload(_ line: String) -> [String: Any]? {
    let object = try? JSONSerialization.jsonObject(with: Data(line.utf8)) as? [String: Any]
    return object?["payload"] as? [String: Any]
}

/// Two chats, 7 and 8, one changed file and one todo.
private func respond(_ line: String) -> String? {
    guard let object = try? JSONSerialization.jsonObject(with: Data(line.utf8)) as? [String: Any],
          let id = object["id"] as? String, let type = payload(line)?["type"] as? String else { return nil }
    let thread = (payload(line)?["thread_id"] as? NSNumber)?.int64Value ?? 0
    let body: String
    switch type {
    case "list_chat_threads":
        body = """
        "type":"chat_threads","workspace":"w","threads":[\
        {"id":7,"provider":"codex","title":"Seven","status":"open","updated_at":"20"},\
        {"id":8,"provider":"codex","title":"Eight","status":"open","updated_at":"10"}]
        """
    case "get_chat_projection":
        body = """
        "type":"chat_projection","thread_id":\(thread),"items":[\
        {"id":"a\(thread)","sequence":1,"render_class":"assistant_chat","role_label":"assistant",\
        "title":"","body":"thread \(thread)","status":"complete","stream_state":"complete"}]
        """
    case "list_queued_chat_inputs": body = #""type":"queued_chat_inputs","thread_id":\#(thread),"inputs":[]"#
    case "list_provider_interactions": body = #""type":"provider_interactions","interactions":[]"#
    case "get_chat_plan": body = #""type":"chat_plan","thread_id":\#(thread),"plan_mode":false"#
    case "get_workspace_changes":
        body = """
        "type":"workspace_changes","workspace":"w","files":[\
        {"path":"src/a.rs","additions":1,"deletions":0,"committed":false,"staged":false,"unstaged":true,"untracked":false}]
        """
    case "list_todos": body = #""type":"todos","workspace":"w","todos":[]"#
    case "get_workspace_diff": body = ##""type":"workspace_diff","workspace":"w","diff":"@@ -1 +1 @@\n+new"##  + "\""
    case "list_workspace_files": body = #""type":"workspace_files","workspace":"w","files":["b.rs","a.rs"]"#
    // The mock answers the handshake itself.
    case "list_repositories", "subscribe": return nil
    default: body = #""type":"error","message":"not in this test""#
    }
    return "{\"id\":\"\(id)\",\"payload\":{\(body)}}"
}

private func workspace(_ id: Int64 = 1, name: String = "w") throws -> WorkspaceSummary {
    let json = """
    {"id":\(id),"name":"\(name)","repository_name":"r","branch":"b","base_ref":"main","path":"/w","status":"active",\
    "port_base":1,"created_at":"1","updated_at":"1","changed_files":0,"diff_additions":0,"diff_deletions":0,\
    "active_sessions":0,"open_todos":0,"open_tasks":0,"blocked_tasks":0,"run_running":false,"awaiting_input":false}
    """
    return try JSONDecoder().decode(WorkspaceSummary.self, from: Data(json.utf8))
}

private struct Rig {
    let mock: MockDaemon
    let caches: DaemonCaches
    let root = FileManager.default.temporaryDirectory.appending(path: "kept-state-\(UUID().uuidString)")

    init() async throws {
        mock = try await MockDaemon()
        await mock.respond(to: respond)
        caches = DaemonCaches(root: root)
    }

    func session(_ cache: DaemonCache? = nil) async -> DaemonSession {
        DaemonSession(address: await mock.address, token: "t", cache: cache)
    }

    func end() async {
        await mock.stop()
        try? FileManager.default.removeItem(at: root)
    }
}

@MainActor
private func eventually(_ holds: @MainActor () -> Bool) async -> Bool {
    for _ in 0..<300 {
        if holds() { return true }
        try? await Task.sleep(for: .milliseconds(10))
    }
    return false
}

@MainActor
@Test func goingBackToAChatShowsItBeforeTheDaemonAnswers() async throws {
    let rig = try await Rig()
    let session = await rig.session()
    try await session.connect()
    let store = ChatStore(session: session, workspace: "w", workspaceID: 1)
    await store.loadThreads()
    #expect(store.timelineLoaded)
    await store.select(threadID: 8)

    await rig.mock.hold("get_chat_projection")
    let back = Task { await store.select(threadID: 7) }
    let arrived = await eventually { store.selectedThreadID == 7 }
    #expect(arrived)
    #expect(store.items.map(\.id) == ["a7"])
    #expect(store.timelineLoaded)

    await rig.mock.release()
    await back.value
    await session.disconnect()
    await rig.end()
}

@MainActor
@Test func aChatNotReadYetIsNotTakenForAnEmptyOne() async throws {
    let rig = try await Rig()
    let session = await rig.session()
    try await session.connect()
    let store = ChatStore(session: session, workspace: "w", workspaceID: 1)
    await rig.mock.hold("get_chat_projection")
    let load = Task { await store.loadThreads() }
    let arrived = await eventually { store.selectedThreadID == 7 }
    #expect(arrived)
    #expect(store.items.isEmpty)
    #expect(!store.timelineLoaded)
    await rig.mock.release()
    await load.value
    #expect(store.timelineLoaded)
    await session.disconnect()
    await rig.end()
}

@MainActor
@Test func theNextLaunchShowsTheLastChatWithNoConnectionAtAll() async throws {
    let rig = try await Rig()
    let cache = rig.caches.open("d")
    let session = await rig.session(cache)
    try await session.connect()
    let review = ReviewStore(session: session, workspace: "w", workspaceID: 1)
    let files = FilesStore(session: session, workspace: "w", workspaceID: 1)
    let chat = ChatStore(session: session, workspace: "w", workspaceID: 1)
    await chat.loadThreads()
    await chat.select(threadID: 8)
    await review.refreshAll()
    await review.loadDiff(of: "src/a.rs")
    await files.refresh()
    cache.flush()
    await session.disconnect()
    await rig.mock.stop()

    let later = await rig.session(rig.caches.open("d"))
    let kept = ChatStore(session: later, workspace: "w", workspaceID: 1)
    await kept.loadThreads(last: 8)
    #expect(kept.threads.map(\.id) == [7, 8])
    #expect(kept.selectedThreadID == 8)
    #expect(kept.items.map(\.id) == ["a8"])

    let keptReview = ReviewStore(session: later, workspace: "w", workspaceID: 1)
    #expect(!keptReview.changesLoaded)
    await keptReview.prime()
    #expect(keptReview.files.map(\.path) == ["src/a.rs"])
    #expect(keptReview.todosLoaded)
    #expect(await keptReview.loadDiff(of: "src/a.rs") == false)
    #expect(keptReview.diff(of: "src/a.rs")?.lines.count == 2)

    let keptFiles = FilesStore(session: later, workspace: "w", workspaceID: 1)
    await keptFiles.prime()
    #expect(keptFiles.paths == ["a.rs", "b.rs"])

    // Another workspace is not shown this one's.
    let other = ReviewStore(session: later, workspace: "w", workspaceID: 2)
    await other.prime()
    #expect(!other.changesLoaded)
    await rig.end()
}

@MainActor
@Test func theOtherScopesChangesStayWhileOneIsOnShow() async throws {
    let rig = try await Rig()
    let session = await rig.session()
    try await session.connect()
    let review = ReviewStore(session: session, workspace: "w", workspaceID: 1)
    await review.refreshChanges()
    await review.setScope(.uncommitted)
    await rig.mock.hold("get_workspace_changes")
    let back = Task { await review.setScope(.all) }
    let arrived = await eventually { review.scope == .all }
    #expect(arrived)
    #expect(review.files.count == 1)
    await rig.mock.release()
    await back.value
    await session.disconnect()
    await rig.end()
}

@MainActor
@Test func aPaneKeepsItsStoresUntilItsSessionIsReplaced() async throws {
    let rig = try await Rig()
    let first = await rig.session(), second = await rig.session()
    let states = WorkspacePaneStates()
    let row = try workspace()
    let stores = states.state(daemon: "d", workspace: 1).stores(session: first, workspace: row)
    #expect(states.state(daemon: "d", workspace: 1).stores(session: first, workspace: row) === stores)
    #expect(states.state(daemon: "d", workspace: 1).stores(session: second, workspace: row) !== stores)
    await rig.end()
}

@MainActor
@Test func onlyThePanesUsedLastKeepTheirStoresAndTheirPlaces() async throws {
    let rig = try await Rig()
    let session = await rig.session()
    let states = WorkspacePaneStates()
    func pane(_ id: Int64) throws -> PaneStores {
        try states.state(daemon: "d", workspace: id).stores(session: session, workspace: workspace(id))
    }
    let first = try pane(1)
    states.state(daemon: "d", workspace: 1).drafts.set("half a thought", for: 7)
    for id in 2...7 as ClosedRange<Int64> { _ = try pane(id) }
    #expect(try pane(1) !== first)
    #expect(states.state(daemon: "d", workspace: 1).drafts.text(for: 7) == "half a thought")

    // One being moved to another machine stays locked however old it gets.
    let moving = states.state(daemon: "d", workspace: 2)
    #expect(moving.beginTransfer(to: SavedDaemon(id: "t", label: "T", address: await rig.mock.address)))
    for id in 100...160 as ClosedRange<Int64> { _ = states.state(daemon: "d", workspace: id) }
    #expect(states.state(daemon: "d", workspace: 1).drafts.text(for: 7).isEmpty)
    #expect(states.state(daemon: "d", workspace: 2).isTransferring)
    #expect(states.kept(daemon: "d").count == WorkspacePaneStates.keptLimit)
    await rig.end()
}

@MainActor
@Test func aPanesPlacesAndDraftsSurviveBeingWrittenDown() throws {
    let states = WorkspacePaneStates()
    let pane = states.state(daemon: "d", workspace: 1)
    pane.sideShown = true
    pane.panel = "Changes"
    pane.path = [.directory(prefix: "src"), .file(path: "src/a.rs")]
    pane.drafts.set("half a thought", for: 7)
    pane.todoDraft = "todo"
    pane.summaryDraft = "summary"
    pane.commandDraft = "export TOKEN=x"
    pane.setEdit("edited", of: "src/a.rs")
    pane.setEdit(String(repeating: "x", count: WorkspacePaneState.editLimit + 1), of: "huge")
    pane.scroll["Changes"] = CGPoint(x: 0, y: 120)
    pane.place(in: 7).anchor = .init(item: "a7", offset: -14)
    pane.place(in: 7).expanded = ["t1"]

    let data = try JSONEncoder().encode(states.kept(daemon: "d"))
    #expect(!String(decoding: data, as: UTF8.self).contains("TOKEN"))
    let later = WorkspacePaneStates()
    later.restore(try JSONDecoder().decode([WorkspacePaneStates.KeptPane].self, from: data), daemon: "d")

    let kept = later.state(daemon: "d", workspace: 1)
    #expect(kept.sideShown && kept.panel == "Changes" && kept.path == pane.path)
    #expect(kept.drafts.text(for: 7) == "half a thought")
    #expect(kept.todoDraft == "todo" && kept.summaryDraft == "summary")
    #expect(kept.edit(of: "src/a.rs") == "edited" && kept.edit(of: "huge") == nil)
    #expect(kept.scroll["Changes"] == CGPoint(x: 0, y: 120))
    #expect(kept.place(in: 7).anchor == .init(item: "a7", offset: -14))
    #expect(kept.place(in: 7).expanded == ["t1"])
    #expect(kept.place(in: 8).atTail)
    // The same workspace id on another machine is another workspace.
    #expect(later.state(daemon: "other", workspace: 1).drafts.text(for: 7).isEmpty)

    later.forget(daemon: "d")
    #expect(later.state(daemon: "d", workspace: 1).drafts.text(for: 7).isEmpty)
}
