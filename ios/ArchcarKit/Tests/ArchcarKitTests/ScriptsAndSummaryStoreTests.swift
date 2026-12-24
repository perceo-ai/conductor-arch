import Foundation
import Testing

@testable import ArchcarKit

private func payload(_ line: String) -> [String: Any]? {
    guard let object = try? JSONSerialization.jsonObject(with: Data(line.utf8)) as? [String: Any]
    else { return nil }
    return object["payload"] as? [String: Any]
}

private func replyID(_ line: String) -> String? {
    guard let object = try? JSONSerialization.jsonObject(with: Data(line.utf8)) as? [String: Any]
    else { return nil }
    return object["id"] as? String
}

private func error(_ id: String, _ message: String) -> String {
    #"{"id":"\#(id)","payload":{"type":"error","message":"\#(message)"}}"#
}

/// The Setup and Run reads, with the run scripts given and nothing else set.
private func scriptsResponder(runScripts: String, settingsFail: Bool = false) -> @Sendable (String) -> String? {
    { line in
        guard let id = replyID(line), let type = payload(line)?["type"] as? String else { return nil }
        switch type {
        case "get_settings":
            if settingsFail { return error(id, "settings unavailable") }
            return #"{"id":"\#(id)","payload":{"type":"settings","scope":"r","toml":""}}"#
        case "get_workspace_run_scripts":
            return #"{"id":"\#(id)","payload":{"type":"workspace_run_scripts","workspace":"w","scripts":\#(runScripts)}}"#
        case "get_workspace_script_prompt":
            let kind = payload(line)?["kind"] as? String ?? ""
            return #"{"id":"\#(id)","payload":{"type":"workspace_script_prompt","workspace":"w","kind":"\#(kind)","prompt":"write a \#(kind) script"}}"#
        case "get_run_log":
            return #"{"id":"\#(id)","payload":{"type":"run_log","workspace":"w","log":""}}"#
        default:
            return nil
        }
    }
}

/// Finding 5044795674: a run script that can only run in the cloud is not a
/// run script this machine can start, so the panel offers the prompt instead
/// of a Run the daemon would refuse.
@MainActor
@Test func cloudOnlyRunScriptsDoNotOfferRun() async throws {
    let daemon = try await MockDaemon()
    await daemon.respond(to: scriptsResponder(runScripts: """
        [{"id":"cloud","command":"make dev","runnable_here":false,"unavailable_reason":"Runs in the cloud only"}]
        """))
    let session = DaemonSession(address: await daemon.address, token: "t")
    try await session.connect()
    let store = ScriptsStore(session: session, workspace: "w", repository: "r")

    await store.load()

    #expect(store.isConfigured(.run) == false)
    #expect(store.prompts[.run] == "write a run script")

    await session.disconnect()
    await daemon.stop()
}

/// The other side of it: one script this machine can run is enough.
@MainActor
@Test func aRunScriptThisMachineCanRunStillOffersRun() async throws {
    let daemon = try await MockDaemon()
    await daemon.respond(to: scriptsResponder(runScripts: """
        [{"id":"cloud","command":"make dev","runnable_here":false,"unavailable_reason":"Cloud only"},\
        {"id":"local","command":"npm start","runnable_here":true}]
        """))
    let session = DaemonSession(address: await daemon.address, token: "t")
    try await session.connect()
    let store = ScriptsStore(session: session, workspace: "w", repository: "r")

    await store.load()

    #expect(store.isConfigured(.run) == true)

    await session.disconnect()
    await daemon.stop()
}

/// What the Summary panel asks for, with chat 1's briefing answered and
/// chat 2's refused.
private func summaryResponder() -> @Sendable (String) -> String? {
    { line in
        guard let id = replyID(line), let type = payload(line)?["type"] as? String else { return nil }
        switch type {
        case "list_summaries":
            return #"{"id":"\#(id)","payload":{"type":"summaries","workspace":"w","summaries":[]}}"#
        case "list_tasks":
            return #"{"id":"\#(id)","payload":{"type":"tasks","workspace":"w","tasks":[]}}"#
        case "list_session_overlaps":
            return #"{"id":"\#(id)","payload":{"type":"session_overlaps","workspace":"w","overlaps":[]}}"#
        case "get_context_briefing":
            let thread = (payload(line)?["thread_id"] as? NSNumber)?.int64Value ?? 0
            guard thread == 1 else { return error(id, "briefing unavailable") }
            return ###"{"id":"\###(id)","payload":{"type":"context_briefing","briefing":{"workspace":"w","thread_id":1,"body_markdown":"## Current chat\nChat one's notes","summary_ids":[],"task_ids":[]}}}"###
        default:
            return nil
        }
    }
}

/// Finding 5044795702: when the next chat's briefing fails, the panel does
/// not go on showing the previous chat's text as this one's.
@MainActor
@Test func aFailedBriefingDoesNotShowThePreviousChatsSummary() async throws {
    let daemon = try await MockDaemon()
    await daemon.respond(to: summaryResponder())
    let session = DaemonSession(address: await daemon.address, token: "t")
    try await session.connect()
    let store = SummaryStore(session: session, workspace: "w")

    await store.refresh(threadID: 1)
    #expect(store.currentChat == "Chat one's notes")

    await store.refresh(threadID: 2)
    #expect(store.threadID == 2)
    #expect(store.currentChat == nil)

    await session.disconnect()
    await daemon.stop()
}
