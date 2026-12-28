import Foundation
import Testing

@testable import ArchcarKit

// What the workspace pane keeps outside its SwiftUI view, and the store
// behaviour the pane draws from. The views themselves have no test target;
// these pin the state they read.

private func payload(_ line: String) -> [String: Any]? {
    guard let object = try? JSONSerialization.jsonObject(with: Data(line.utf8)) as? [String: Any]
    else { return nil }
    return object["payload"] as? [String: Any]
}

private func requestType(_ line: String) -> String? { payload(line)?["type"] as? String }

private func replyID(_ line: String) -> String? {
    guard let object = try? JSONSerialization.jsonObject(with: Data(line.utf8)) as? [String: Any]
    else { return nil }
    return object["id"] as? String
}

private final class Switch: @unchecked Sendable {
    private let lock = NSLock()
    private var value: Bool
    init(_ value: Bool) { self.value = value }
    var isOn: Bool {
        get { lock.withLock { value } }
        set { lock.withLock { value = newValue } }
    }
}

private let daemon = SavedDaemon(id: "target", label: "Studio", address: DaemonAddress(host: "10.0.0.2", port: 7777))

/// One agent chat, 7, in whatever workspace the request names.
private func chatResponder(threadsFail: Switch = Switch(false)) -> @Sendable (String) -> String? {
    { line in
        guard let id = replyID(line), let type = requestType(line) else { return nil }
        switch type {
        case "list_chat_threads" where threadsFail.isOn:
            return #"{"id":"\#(id)","payload":{"type":"error","message":"threads unavailable"}}"#
        case "list_chat_threads":
            let workspace = payload(line)?["workspace"] as? String ?? ""
            return """
            {"id":"\(id)","payload":{"type":"chat_threads","workspace":"\(workspace)","threads":[\
            {"id":7,"provider":"codex","title":"Fix auth","status":"open","updated_at":"1"}]}}
            """
        case "get_chat_projection":
            return #"{"id":"\#(id)","payload":{"type":"chat_projection","thread_id":7,"items":[]}}"#
        case "list_queued_chat_inputs":
            return #"{"id":"\#(id)","payload":{"type":"queued_chat_inputs","thread_id":7,"inputs":[]}}"#
        case "list_provider_interactions":
            return #"{"id":"\#(id)","payload":{"type":"provider_interactions","interactions":[]}}"#
        case "get_chat_plan":
            return #"{"id":"\#(id)","payload":{"type":"chat_plan","thread_id":7,"plan_mode":false}}"#
        default:
            return nil
        }
    }
}

/// Finding 5044214354: a rename keeps the pane's state and its chat on show;
/// the stores ask under the new name from then on.
@MainActor
@Test func aRenameKeepsThePanesDraftsAndChatAndAsksUnderTheNewName() async throws {
    let mock = try await MockDaemon()
    await mock.respond(to: chatResponder())
    let session = DaemonSession(address: await mock.address, token: "t")
    try await session.connect()

    let states = WorkspacePaneStates()
    states.state(daemon: "home", workspace: 1).drafts.set("half a thought", for: 7)
    let store = ChatStore(session: session, workspace: "untitled-1")
    await store.loadThreads()
    #expect(store.selectedThreadID == 7)

    store.rename(to: "fix-auth")
    await store.refreshThreads()

    // Keyed by id: the state the rebuilt or renamed pane looks up is the same one.
    #expect(states.state(daemon: "home", workspace: 1).drafts.text(for: 7) == "half a thought")
    #expect(store.workspace == "fix-auth")
    #expect(store.selectedThreadID == 7)
    let asked = await mock.receivedLines.filter { requestType($0) == "list_chat_threads" }
        .compactMap { payload($0)?["workspace"] as? String }
    #expect(asked == ["untitled-1", "fix-auth"])

    // Every store the pane holds follows the rename the same way.
    let review = ReviewStore(session: session, workspace: "untitled-1")
    let files = FilesStore(session: session, workspace: "untitled-1")
    let terminal = TerminalStore(session: session, workspace: "untitled-1")
    let summary = SummaryStore(session: session, workspace: "untitled-1")
    let scripts = ScriptsStore(session: session, workspace: "untitled-1", repository: "r")
    review.rename(to: "fix-auth")
    files.rename(to: "fix-auth")
    terminal.rename(to: "fix-auth")
    summary.rename(to: "fix-auth")
    scripts.rename(to: "fix-auth")
    #expect([review.workspace, files.workspace, terminal.workspace, summary.workspace, scripts.workspace]
        == Array(repeating: "fix-auth", count: 5))

    await session.disconnect()
    await mock.stop()
}

/// Finding 5042889730: the transfer lock belongs to the workspace, so a pane
/// built again for it while the transfer runs is locked too.
@MainActor
@Test func aTransferLockHoldsForEveryPaneOfTheWorkspaceUntilItEnds() {
    let states = WorkspacePaneStates()
    let source = states.state(daemon: "home", workspace: 1)
    #expect(source.beginTransfer(to: daemon))

    // Leaving for another page and coming back looks the state up again.
    let reopened = states.state(daemon: "home", workspace: 1)
    #expect(reopened.isTransferring)
    #expect(reopened.transferringTo == daemon)
    #expect(reopened.beginTransfer(to: daemon) == false)
    // Another workspace, or the same id on another machine, is not locked.
    #expect(states.state(daemon: "home", workspace: 2).isTransferring == false)
    #expect(states.state(daemon: "other", workspace: 1).isTransferring == false)

    reopened.endTransfer()
    #expect(states.state(daemon: "home", workspace: 1).isTransferring == false)
}

/// Finding 5042889717: each chat tab has its own draft.
@MainActor
@Test func draftsStayWithTheChatTheyWereTypedIn() {
    let drafts = ChatDrafts()
    drafts.set("for seven", for: 7)
    #expect(drafts.text(for: 8) == "")
    drafts.set("for eight", for: 8)
    #expect(drafts.text(for: 7) == "for seven")

    #expect(drafts.take(for: 7) == "for seven")
    #expect(drafts.text(for: 7) == "")
    #expect(drafts.text(for: 8) == "for eight")
}

/// Finding 5044795656: a working chat's tab draws a spinner.
@Test func aWorkingTabDrawsASpinner() {
    #expect(ChatTabMark.working.indicator == .spinner)
    #expect(ChatTabMark.needsInput.indicator == .dot(.warning))
    #expect(ChatTabMark.stopped(.signIn).indicator == .dot(.failure))
    #expect(ChatTabMark.finished.indicator == .dot(.quiet))
    #expect(ChatTabMark.none.indicator == .none)
}

/// Finding 5044214372: a failed first read of the chats is not "No chats
/// yet", and trying again opens the chat it found.
@MainActor
@Test func aFailedChatListReadSaysSoAndTryingAgainOpensAChat() async throws {
    let mock = try await MockDaemon()
    let failing = Switch(true)
    await mock.respond(to: chatResponder(threadsFail: failing))
    let session = DaemonSession(address: await mock.address, token: "t")
    try await session.connect()
    let store = ChatStore(session: session, workspace: "w")
    #expect(store.threadList == .loading)

    await store.loadThreads()
    guard case .failed(let reason) = store.threadList else {
        Issue.record("expected a failed read, got \(store.threadList)")
        return
    }
    #expect(reason.contains("threads unavailable"))
    #expect(store.threads.isEmpty)

    failing.isOn = false
    await store.loadThreads()
    #expect(store.threadList == .loaded)
    #expect(store.selectedThreadID == 7)

    await session.disconnect()
    await mock.stop()
}

/// Finding 5042889737: a refused Restore keeps its reason for the History
/// page to show, even once later requests succeed.
@MainActor
@Test func aRefusedRestoreKeepsItsReasonUntilShown() async throws {
    let mock = try await MockDaemon()
    await mock.respond { line in
        guard let id = replyID(line), let type = requestType(line) else { return nil }
        switch type {
        case "restore_workspace":
            return #"{"id":"\#(id)","payload":{"type":"error","message":"branch fix-auth is checked out elsewhere"}}"#
        case "get_inventory_snapshot":
            return #"{"id":"\#(id)","payload":{"type":"inventory_snapshot","repositories":[],"workspaces":[{"id":7,"name":"fix-auth","repository_name":"demo","path":"/p","branch":"b","base_ref":"main","status":"archived","open_todos":0,"active_sessions":0,"run_running":false,"changed_files":0,"diff_additions":0,"diff_deletions":0,"updated_at":"2"}],"chat_threads":{}}}"#
        default:
            return nil
        }
    }
    let session = DaemonSession(address: await mock.address, token: "t")
    try await session.connect()
    let store = WorkspacesStore(session: session)
    await store.refresh()
    let workspace = try #require(store.workspaces.first)

    #expect(await store.restore(workspace) == false)
    #expect(store.restoreError?.contains("checked out elsewhere") == true)

    // A refresh succeeding clears `lastError`, not this.
    await store.refresh()
    #expect(store.lastError == nil)
    #expect(store.restoreError?.contains("checked out elsewhere") == true)

    store.restoreError = nil
    await session.disconnect()
    await mock.stop()
}

/// Finding 5041906107: the size a font is drawn at, at the default text size
/// and at accessibility sizes, as `Typeface.font` computes it.
@Test func typeScalesWithTheUISizeAndDynamicTypeOnce() {
    let uiSize = 15.0
    // Default text size: Dynamic Type leaves the size alone.
    let body = Theme.TypeScale.body.scaledPoints(uiSize: uiSize) { $0 }
    #expect(abs(body - 15) < 0.0001)
    // Code keeps its own size whatever the UI size.
    #expect(Theme.TypeScale.code.points(uiSize: uiSize) == Theme.TypeScale.code.size)
    #expect(abs(Theme.TypeScale.small.points(uiSize: uiSize) - 12.0 * 15 / 13) < 0.0001)

    // An accessibility size: the system's factor applies once, to the
    // UI-sized value rather than the desktop's.
    var asked: [Double] = []
    let large = Theme.TypeScale.body.scaledPoints(uiSize: uiSize) { points in
        asked.append(points)
        return points * 2.35
    }
    #expect(asked.count == 1)
    #expect(abs((asked.first ?? 0) - 15) < 0.0001)
    #expect(abs(large - 35.25) < 0.0001)
    // Bigger text sizes never shrink a style, and the order of the scale holds.
    for factor in [1.0, 1.4, 2.35, 3.1] {
        let scale: (Double) -> Double = { $0 * factor }
        #expect(Theme.TypeScale.display.scaledPoints(uiSize: uiSize, scale: scale)
            > Theme.TypeScale.body.scaledPoints(uiSize: uiSize, scale: scale))
        #expect(Theme.TypeScale.body.scaledPoints(uiSize: uiSize, scale: scale)
            >= Theme.TypeScale.body.points(uiSize: uiSize))
    }
}

/// PR #514 Greptile finding: `Typeface.compact` must scale the desktop's
/// own size (`compactPoints`), not the UI-size-scaled value `font(_:)`
/// uses -- the two differ for every sans style, which is exactly what
/// `Typeface.compact(_:)` discarding its `points` argument broke.
@Test func compactScalesTheDesktopSizeNotTheUISize() {
    let body = Theme.TypeScale.body
    // Default text size: Dynamic Type leaves the size alone.
    #expect(abs(body.compactScaledPoints(scale: { $0 }) - 13) < 0.0001)
    // The regular interface path scales a different, bigger base (15 at
    // the phone's uiSize) -- compact must not collapse onto it.
    #expect(abs(body.scaledPoints(uiSize: 15, scale: { $0 }) - 15) < 0.0001)
    #expect(body.compactScaledPoints(scale: { $0 }) != body.scaledPoints(uiSize: 15, scale: { $0 }))

    // An accessibility size: the system's factor applies once, to the
    // desktop's own size, same contract as the regular path.
    var asked: [Double] = []
    let large = body.compactScaledPoints { points in
        asked.append(points)
        return points * 2.35
    }
    #expect(asked.count == 1)
    #expect(abs((asked.first ?? 0) - 13) < 0.0001)
    #expect(abs(large - 30.55) < 0.0001)
}
