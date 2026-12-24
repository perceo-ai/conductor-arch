import Foundation
import Testing

@testable import ArchcarKit

// A workspace with two agent chats, 7 and 8, where every reply names the chat
// it was asked about. These pin what happens when the chat on show changes
// while a request for the previous one is still out.

private func payload(_ line: String) -> [String: Any]? {
    guard let object = try? JSONSerialization.jsonObject(with: Data(line.utf8)) as? [String: Any]
    else { return nil }
    return object["payload"] as? [String: Any]
}

private func requestType(_ line: String) -> String? { payload(line)?["type"] as? String }

private func threadID(_ line: String) -> Int64? {
    (payload(line)?["thread_id"] as? NSNumber)?.int64Value
}

private func replyID(_ line: String) -> String? {
    guard let object = try? JSONSerialization.jsonObject(with: Data(line.utf8)) as? [String: Any]
    else { return nil }
    return object["id"] as? String
}

/// Flipped by a test while the store is running, read by the responder on
/// whatever queue the mock answers from.
private final class Switch: @unchecked Sendable {
    private let lock = NSLock()
    private var value: Bool
    init(_ value: Bool) { self.value = value }
    var isOn: Bool {
        get { lock.withLock { value } }
        set { lock.withLock { value = newValue } }
    }
}

private func interaction(thread: Int64) -> String {
    """
    {"id":"i\(thread)","provider_key":"codex","workspace":"w","thread_id":\(thread),"session_id":\(30 + thread),\
    "native_id":"n","kind":"permission","title":"Run tests?","detail":"cargo test",\
    "questions":[],"native_request":{},"request_fingerprint":"f\(thread)","status":"pending",\
    "created_at":"1"}
    """
}

private func twoChatResponder(eightNeedsInput: Switch = Switch(false)) -> @Sendable (String) -> String? {
    { line in
        guard let id = replyID(line), let type = requestType(line) else { return nil }
        let thread = threadID(line) ?? 0
        switch type {
        case "list_chat_threads":
            return """
            {"id":"\(id)","payload":{"type":"chat_threads","workspace":"w","threads":[\
            {"id":7,"provider":"codex","title":"Seven","status":"open","updated_at":"20"},\
            {"id":8,"provider":"codex","title":"Eight","status":"open","updated_at":"10"}]}}
            """
        case "get_chat_projection":
            return """
            {"id":"\(id)","payload":{"type":"chat_projection","thread_id":\(thread),"items":[\
            {"id":"a\(thread)","sequence":1,"render_class":"assistant_chat","role_label":"assistant",\
            "title":"","body":"thread \(thread)","status":"complete","stream_state":"complete"}]}}
            """
        case "list_queued_chat_inputs":
            return """
            {"id":"\(id)","payload":{"type":"queued_chat_inputs","thread_id":\(thread),"inputs":[\
            {"id":\(thread),"thread_id":\(thread),"input":"queued for \(thread)","kind":"user",\
            "session_kind":"codex","created_at":"1","updated_at":"1"}]}}
            """
        case "list_provider_interactions":
            // Scoped to one chat when the request names one, else every chat
            // with a question waiting, which is what the tab marks ask.
            var pending: [Int64] = payload(line)?["thread_id"] == nil ? [] : [thread]
            if payload(line)?["thread_id"] == nil, eightNeedsInput.isOn { pending.append(8) }
            let body = pending.map(interaction(thread:)).joined(separator: ",")
            return #"{"id":"\#(id)","payload":{"type":"provider_interactions","interactions":[\#(body)]}}"#
        case "get_chat_plan":
            return """
            {"id":"\(id)","payload":{"type":"chat_plan","thread_id":\(thread),"plan_mode":false,\
            "plan_markdown":"plan for \(thread)"}}
            """
        case "get_workspace_git_action_prompt":
            return """
            {"id":"\(id)","payload":{"type":"workspace_git_action_prompt",\
            "prompt":"push the branch of \(thread)","visible_input":"Push branch"}}
            """
        case "ensure_chat_thread_session":
            return """
            {"id":"\(id)","payload":{"type":"session_spawned","session_id":\(30 + thread),"thread_id":\(thread),\
            "workspace":"w","kind":"codex"}}
            """
        case "get_session_status":
            return """
            {"id":"\(id)","payload":{"type":"session_status","session_id":37,"status":"running",\
            "runtime_state":"waiting_for_input","ready":true,"pending_interactions":0}}
            """
        case "queue_chat_input":
            return """
            {"id":"\(id)","payload":{"type":"queued_chat_input","input":\
            {"id":99,"thread_id":\(thread),"input":"x","kind":"user","session_kind":"codex",\
            "created_at":"1","updated_at":"1"}}}
            """
        default:
            return nil
        }
    }
}

/// Finding 5043817512: every panel's reply is checked against the chat on
/// show before it lands, so a slow reply for chat 7 cannot paint chat 8.
@MainActor
@Test(arguments: ["get_chat_projection", "list_queued_chat_inputs", "list_provider_interactions", "get_chat_plan"])
func aLateReplyForTheChatLeftDoesNotLandInTheChatOnShow(_ held: String) async throws {
    let daemon = try await MockDaemon()
    await daemon.respond(to: twoChatResponder())
    let session = DaemonSession(address: await daemon.address, token: "t")
    try await session.connect()
    let store = ChatStore(session: session, workspace: "w")
    await store.refreshThreads()

    await daemon.hold { line in requestType(line) == held && threadID(line) == 7 }
    let leaving = Task { await store.select(threadID: 7) }
    #expect(await eventually { await daemon.heldCount == 1 })
    await store.select(threadID: 8)
    await daemon.release()
    await leaving.value

    #expect(store.selectedThreadID == 8)
    #expect(store.items.map(\.body) == ["thread 8"])
    #expect(store.queued.map(\.input) == ["queued for 8"])
    #expect(store.pendingInteractions.map(\.threadID) == [8])
    #expect(store.planMarkdown == "plan for 8")

    await session.disconnect()
    await daemon.stop()
}

/// Finding 5042889725: the prompt is written for the chat it was asked in,
/// and is queued there even if another tab was opened while it was written.
@MainActor
@Test func aGitActionIsQueuedInTheChatItWasAskedIn() async throws {
    let daemon = try await MockDaemon()
    await daemon.respond(to: twoChatResponder())
    let session = DaemonSession(address: await daemon.address, token: "t")
    try await session.connect()
    let store = ChatStore(session: session, workspace: "w")
    await store.refreshThreads()
    await store.select(threadID: 7)

    await daemon.hold("get_workspace_git_action_prompt")
    let asking = Task { await store.ask(.pushBranch) }
    #expect(await eventually { await daemon.heldCount == 1 })
    await store.select(threadID: 8)
    await daemon.release()
    #expect(await asking.value)

    let lines = await daemon.receivedLines
    #expect(lines.filter { requestType($0) == "queue_chat_input" }.compactMap(threadID) == [7])
    #expect(!lines.filter { requestType($0) == "ensure_chat_thread_session" }.compactMap(threadID).contains(8))
    // Chat 8 is still the one on show, and has not been handed chat 7's session.
    #expect(store.selectedThreadID == 8)
    #expect(store.hasLiveSession == false)

    await session.disconnect()
    await daemon.stop()
}

/// Finding 5044795661: a question answered while the phone was offline does
/// not leave its warning on a tab the reconnect could have cleared.
@MainActor
@Test func aReconnectRereadsTheTabMarks() async throws {
    let daemon = try await MockDaemon()
    let eightNeedsInput = Switch(true)
    await daemon.respond(to: twoChatResponder(eightNeedsInput: eightNeedsInput))
    // Too slow to reconnect on its own, so the outage lasts until the test ends it.
    let session = DaemonSession(
        address: await daemon.address, token: "t",
        backoff: Backoff(base: .seconds(30), cap: .seconds(30)))
    try await session.connect()
    let store = ChatStore(session: session, workspace: "w")
    await store.refreshThreads()
    await store.select(threadID: 7)
    let eight = try #require(store.threads.first { $0.id == 8 })
    #expect(store.mark(for: eight) == .needsInput)

    let observing = Task { await store.observe() }
    try await Task.sleep(for: .milliseconds(150))
    await daemon.endEventConnection()
    #expect(await eventually { @MainActor in store.isDisconnected })

    // Answered on the desktop while the phone could not hear about it.
    eightNeedsInput.isOn = false
    await session.reconnectNow()
    #expect(await eventually { await session.connectionState == .connected })
    #expect(await eventually(within: .seconds(8)) { @MainActor in store.mark(for: eight) == .none })

    observing.cancel()
    await session.disconnect()
    await daemon.stop()
}
