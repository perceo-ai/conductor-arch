import Foundation
import Testing

@testable import ArchcarKit

// How much a chat asks the daemon for, and when: over a phone's link, every
// request is a round trip and a long transcript is most of a second.

/// A chat of `count` rows that honours `limit`, as the daemon does.
private final class Transcript: @unchecked Sendable {
    private let lock = NSLock()
    private var count: Int
    private var asked: [(type: String, limit: Int?)] = []

    /// Only every `shownEvery`th row is of a kind the chat shows.
    private let shownEvery: Int

    init(_ count: Int, shownEvery: Int = 1) {
        self.count = count
        self.shownEvery = shownEvery
    }

    /// What a read of more than the newest rows says the count is, as if it
    /// had been answered before the latest messages.
    var answerWideReadsAsOf: Int?

    func grow(by rows: Int) { lock.withLock { count += rows } }
    var limits: [Int?] { lock.withLock { asked.filter { $0.type == "get_chat_projection" }.map(\.limit) } }
    var types: Set<String> { lock.withLock { Set(asked.map(\.type)) } }

    func answer(_ line: String) -> String? {
        guard let object = try? JSONSerialization.jsonObject(with: Data(line.utf8)) as? [String: Any],
              let id = object["id"] as? String, let payload = object["payload"] as? [String: Any],
              let type = payload["type"] as? String else { return nil }
        let limit = (payload["limit"] as? NSNumber)?.intValue
        let count = lock.withLock {
            asked.append((type, limit))
            if let limit, limit > 100, let earlier = answerWideReadsAsOf { return earlier }
            return self.count
        }
        let body: String
        switch type {
        case "list_chat_threads":
            body = """
            "type":"chat_threads","workspace":"w","threads":[\
            {"id":7,"provider":"codex","title":"Seven","status":"open","updated_at":"20"}]
            """
        case "get_chat_projection":
            let rows = (max(0, count - (limit ?? count))..<count).map { row in
                """
                {"id":"r\(row)","sequence":\(row),"render_class":"\(row % shownEvery == 0 ? "assistant_chat" : "not_for_people")","role_label":"assistant",\
                "title":"","body":"row \(row)","status":"complete","stream_state":"complete"}
                """
            }
            body = """
            "type":"chat_projection","thread_id":7,"total_top_level":\(count),"items":[\(rows.joined(separator: ","))]
            """
        case "list_queued_chat_inputs": body = #""type":"queued_chat_inputs","thread_id":7,"inputs":[]"#
        case "list_provider_interactions": body = #""type":"provider_interactions","interactions":[]"#
        case "get_chat_plan": body = #""type":"chat_plan","thread_id":7,"plan_mode":false"#
        case "list_repositories", "subscribe": return nil
        default: body = #""type":"error","message":"not in this test""#
        }
        return "{\"id\":\"\(id)\",\"payload\":{\(body)}}"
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

private func rig(_ transcript: Transcript, cache: DaemonCache? = nil) async throws -> (MockDaemon, DaemonSession) {
    let mock = try await MockDaemon()
    await mock.respond(to: { transcript.answer($0) })
    let session = DaemonSession(address: await mock.address, token: "t", cache: cache)
    try await session.connect()
    return (mock, session)
}

private let messagesUpdated =
    #"{"id":"event","payload":{"type":"session_messages_updated","session_id":1,"thread_id":7}}"#

@MainActor
@Test func aLongChatOpensWithItsNewestRowsOnly() async throws {
    let transcript = Transcript(500)
    let (mock, session) = try await rig(transcript)
    let store = ChatStore(session: session, workspace: "w", workspaceID: 1)
    await store.loadThreads()
    #expect(store.items.count == ChatStore.window)
    #expect(store.items.last?.id == "r499")
    #expect(store.hasEarlier)

    await store.showEarlier()
    #expect(store.items.count == ChatStore.window + ChatStore.windowStep)
    #expect(store.items.last?.id == "r499")
    await session.disconnect()
    await mock.stop()
}

@MainActor
@Test func aShortChatHasNothingEarlier() async throws {
    let transcript = Transcript(3)
    let (mock, session) = try await rig(transcript)
    let store = ChatStore(session: session, workspace: "w", workspaceID: 1)
    await store.loadThreads()
    #expect(store.items.count == 3)
    #expect(!store.hasEarlier)
    await session.disconnect()
    await mock.stop()
}

/// The rows someone is reading must not vanish from the top as new ones
/// arrive at the end, and a refetch need not carry them again.
@MainActor
@Test func newRowsDoNotPushOutTheOnesShown() async throws {
    let transcript = Transcript(500)
    let (mock, session) = try await rig(transcript)
    let store = ChatStore(session: session, workspace: "w", workspaceID: 1)
    await store.loadThreads()
    await store.showEarlier()
    let first = store.items.first?.id

    transcript.grow(by: 5)
    await store.refreshTimeline()
    #expect(store.items.first?.id == first)
    #expect(store.items.last?.id == "r504")
    #expect(store.items.count == ChatStore.window + ChatStore.windowStep + 5)
    #expect(Set(store.items.map(\.id)).count == store.items.count)
    #expect(transcript.limits.last == ChatStore.window)
    #expect(store.hasEarlier)
    await session.disconnect()
    await mock.stop()
}

@MainActor
@Test func rowsShownEarlierAreThereAtTheNextLaunch() async throws {
    let root = FileManager.default.temporaryDirectory.appending(path: "chat-loading-\(UUID().uuidString)")
    defer { try? FileManager.default.removeItem(at: root) }
    let cache = DaemonCaches(root: root).open("d")
    let transcript = Transcript(500)
    let (mock, session) = try await rig(transcript, cache: cache)
    let store = ChatStore(session: session, workspace: "w", workspaceID: 1)
    await store.loadThreads()
    await store.showEarlier()
    transcript.grow(by: 5)
    await store.refreshTimeline()
    cache.flush()
    await session.disconnect()

    await mock.hold("get_chat_projection")
    let next = DaemonSession(address: await mock.address, token: "t", cache: DaemonCaches(root: root).open("d"))
    let reopened = ChatStore(session: next, workspace: "w", workspaceID: 1)
    let loading = Task { await reopened.loadThreads() }
    let shown = await eventually { reopened.timelineLoaded }
    #expect(shown)
    #expect(reopened.items.map(\.id) == store.items.map(\.id))
    await mock.release()
    await loading.value
    await mock.stop()
}

/// The earlier rows were read before a message that is already on show.
@MainActor
@Test func aMessageThatOvertakesEarlierRowsIsKept() async throws {
    let transcript = Transcript(500)
    let (mock, session) = try await rig(transcript)
    let store = ChatStore(session: session, workspace: "w", workspaceID: 1)
    await store.loadThreads()
    transcript.answerWideReadsAsOf = 500
    transcript.grow(by: 1)
    await store.refreshTimeline()
    #expect(store.items.last?.id == "r500")
    await store.showEarlier()
    #expect(store.items.last?.id == "r500")
    #expect(store.items.count > ChatStore.window + 1)
    #expect(zip(store.items, store.items.dropFirst()).allSatisfy { $0.sequence < $1.sequence })
    await session.disconnect()
    await mock.stop()
}

/// Rows the chat does not show count towards what the daemon was asked for.
@MainActor
@Test func theBeginningIsReachedPastRowsThatAreNotShown() async throws {
    let transcript = Transcript(1_000, shownEvery: 5)
    let (mock, session) = try await rig(transcript)
    let store = ChatStore(session: session, workspace: "w", workspaceID: 1)
    await store.loadThreads()
    for _ in 0..<5 where store.hasEarlier { await store.showEarlier() }
    #expect(!store.hasEarlier)
    #expect(store.items.first?.id == "r0")
    #expect(store.items.count == 200)
    await session.disconnect()
    await mock.stop()
}

/// An agent's reply is one event after another. Answering each with a
/// refetch of its own leaves the phone further behind with every one.
@MainActor
@Test func aBurstOfMessagesIsNotARefetchEach() async throws {
    let transcript = Transcript(10)
    let (mock, session) = try await rig(transcript)
    let store = ChatStore(session: session, workspace: "w", workspaceID: 1)
    await store.loadThreads()
    let observing = Task { await store.observe() }
    try await Task.sleep(for: .milliseconds(150))
    let before = transcript.limits.count

    for row in 0..<20 {
        transcript.grow(by: 1)
        await mock.push(messagesUpdated)
        if row % 5 == 0 { try await Task.sleep(for: .milliseconds(10)) }
    }
    let caughtUp = await eventually { store.items.last?.id == "r29" }
    #expect(caughtUp)
    #expect(transcript.limits.count - before <= 4)
    observing.cancel()
    await session.disconnect()
    await mock.stop()
}

/// A slow transcript holds nothing else back, nor they it.
@MainActor
@Test func aChatsPartsAreAskedForTogether() async throws {
    let transcript = Transcript(10)
    let (mock, session) = try await rig(transcript)
    await mock.hold("get_chat_projection")
    let store = ChatStore(session: session, workspace: "w", workspaceID: 1)
    let loading = Task { await store.loadThreads() }
    let together = await eventually {
        transcript.types.isSuperset(of: ["get_chat_plan", "list_queued_chat_inputs", "list_provider_interactions"])
    }
    #expect(together)
    await mock.release()
    await loading.value
    #expect(store.items.count == 10)
    await session.disconnect()
    await mock.stop()
}
