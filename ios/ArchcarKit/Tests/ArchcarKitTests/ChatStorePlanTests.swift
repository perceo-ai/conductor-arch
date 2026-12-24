import Foundation
import Testing

@testable import ArchcarKit

// Chat 7 is in plan mode; chat 8's plan read fails. Pins that the Plan
// toggle never shows, or flips, another chat's state.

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

private let planResponder: @Sendable (String) -> String? = { line in
    guard let id = replyID(line), let type = requestType(line) else { return nil }
    let thread = threadID(line) ?? 0
    switch type {
    case "get_chat_plan" where thread == 7:
        return #"{"id":"\#(id)","payload":{"type":"chat_plan","thread_id":7,"plan_mode":true,"plan_markdown":"plan for 7"}}"#
    case "get_chat_plan", "set_chat_plan_mode":
        return #"{"id":"\#(id)","payload":{"type":"error","message":"plan unavailable"}}"#
    case "get_chat_projection":
        return #"{"id":"\#(id)","payload":{"type":"chat_projection","thread_id":\#(thread),"items":[]}}"#
    case "list_queued_chat_inputs":
        return #"{"id":"\#(id)","payload":{"type":"queued_chat_inputs","thread_id":\#(thread),"inputs":[]}}"#
    case "list_provider_interactions":
        return #"{"id":"\#(id)","payload":{"type":"provider_interactions","interactions":[]}}"#
    default:
        return nil
    }
}

/// Greptile 5046395014 on #513: switching chats does not carry the previous
/// chat's plan mode, while the next chat's plan read is out or after it fails.
@MainActor
@Test func switchingChatsDoesNotKeepThePreviousChatsPlan() async throws {
    let daemon = try await MockDaemon()
    await daemon.respond(to: planResponder)
    let session = DaemonSession(address: await daemon.address, token: "t")
    try await session.connect()
    let store = ChatStore(session: session, workspace: "w")

    await store.select(threadID: 7)
    #expect(store.planMode == true)
    #expect(store.planMarkdown == "plan for 7")

    await daemon.hold { line in requestType(line) == "get_chat_plan" && threadID(line) == 8 }
    let switching = Task { await store.select(threadID: 8) }
    #expect(await eventually { await daemon.heldCount == 1 })
    // While chat 8's plan is being read.
    #expect(store.planMode == false)
    #expect(store.planMarkdown == nil)

    await daemon.release()
    await switching.value
    // And once it has failed.
    #expect(store.selectedThreadID == 8)
    #expect(store.planMode == false)
    #expect(store.planMarkdown == nil)

    await session.disconnect()
    await daemon.stop()
}

/// The same finding's other half: a refused Plan switch does not claim it
/// went through.
@MainActor
@Test func aRefusedPlanSwitchKeepsThePlanModeItHad() async throws {
    let daemon = try await MockDaemon()
    await daemon.respond(to: planResponder)
    let session = DaemonSession(address: await daemon.address, token: "t")
    try await session.connect()
    let store = ChatStore(session: session, workspace: "w")
    await store.select(threadID: 8)
    #expect(store.planMode == false)

    await store.setPlanMode(true)
    #expect(store.planMode == false)

    await session.disconnect()
    await daemon.stop()
}
