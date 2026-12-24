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

private final class Switch: @unchecked Sendable {
    private let lock = NSLock()
    private var value: Bool
    init(_ value: Bool) { self.value = value }
    var isOn: Bool {
        get { lock.withLock { value } }
        set { lock.withLock { value = newValue } }
    }
}

/// Finding 5044795666: a failed first read says so, rather than leaving the
/// panel on "Loading…", and loading again recovers it.
@MainActor
@Test func aFailedScriptsReadSaysWhyAndATryAgainRecovers() async throws {
    let daemon = try await MockDaemon()
    let failing = Switch(true)
    await daemon.respond { line in
        guard let id = replyID(line), let type = payload(line)?["type"] as? String else { return nil }
        switch type {
        case "get_settings" where failing.isOn, "get_workspace_run_scripts" where failing.isOn:
            return #"{"id":"\#(id)","payload":{"type":"error","message":"daemon busy"}}"#
        case "get_settings":
            return #"{"id":"\#(id)","payload":{"type":"settings","scope":"r","toml":"[scripts]\nsetup = \"make\""}}"#
        case "get_workspace_run_scripts":
            return #"{"id":"\#(id)","payload":{"type":"workspace_run_scripts","workspace":"w","scripts":[{"id":"dev","command":"npm start","runnable_here":true}]}}"#
        case "get_run_log":
            return #"{"id":"\#(id)","payload":{"type":"run_log","workspace":"w","log":""}}"#
        default:
            return nil
        }
    }
    let session = DaemonSession(address: await daemon.address, token: "t")
    try await session.connect()
    let store = ScriptsStore(session: session, workspace: "w", repository: "r")

    await store.load()
    #expect(store.isConfigured(.setup) == nil)
    #expect(store.isConfigured(.run) == nil)
    let error = try #require(store.loadError)
    #expect(error.contains("daemon busy"))

    failing.isOn = false
    await store.load()
    #expect(store.loadError == nil)
    #expect(store.isConfigured(.setup) == true)
    #expect(store.isConfigured(.run) == true)

    await session.disconnect()
    await daemon.stop()
}

/// Finding 5044795674, the panel's half: a script that cannot run here says why.
@MainActor
@Test func aRunScriptThatCannotRunHereSaysWhy() async throws {
    let daemon = try await MockDaemon()
    await daemon.respond { line in
        guard let id = replyID(line), let type = payload(line)?["type"] as? String else { return nil }
        switch type {
        case "get_workspace_run_scripts":
            return #"{"id":"\#(id)","payload":{"type":"workspace_run_scripts","workspace":"w","scripts":[{"id":"c","command":"make dev","runnable_here":false,"unavailable_reason":"Runs in the cloud only"}]}}"#
        case "get_settings":
            return #"{"id":"\#(id)","payload":{"type":"settings","scope":"r","toml":""}}"#
        case "get_workspace_script_prompt":
            return #"{"id":"\#(id)","payload":{"type":"workspace_script_prompt","workspace":"w","kind":"run","prompt":"p"}}"#
        case "get_run_log":
            return #"{"id":"\#(id)","payload":{"type":"run_log","workspace":"w","log":""}}"#
        default:
            return nil
        }
    }
    let session = DaemonSession(address: await daemon.address, token: "t")
    try await session.connect()
    let store = ScriptsStore(session: session, workspace: "w", repository: "r")

    await store.load()
    #expect(store.unavailableRunScripts == ["make dev: Runs in the cloud only"])

    await session.disconnect()
    await daemon.stop()
}

/// Finding 5044795702, the panel's half: the briefing's failure is what the
/// Current chat section shows, and it does not follow the panel to the next
/// chat.
@MainActor
@Test func aFailedBriefingSaysWhyForThatChatOnly() async throws {
    let daemon = try await MockDaemon()
    await daemon.respond { line in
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
            guard thread == 1 else {
                return #"{"id":"\#(id)","payload":{"type":"error","message":"briefing unavailable"}}"#
            }
            return ###"{"id":"\###(id)","payload":{"type":"context_briefing","briefing":{"workspace":"w","thread_id":1,"body_markdown":"## Current chat\nNotes","summary_ids":[],"task_ids":[]}}}"###
        default:
            return nil
        }
    }
    let session = DaemonSession(address: await daemon.address, token: "t")
    try await session.connect()
    let store = SummaryStore(session: session, workspace: "w")

    await store.refresh(threadID: 2)
    #expect(store.currentChat == nil)
    #expect(store.briefingError?.contains("briefing unavailable") == true)

    await store.refresh(threadID: 1)
    #expect(store.briefingError == nil)
    #expect(store.currentChat == "Notes")

    await session.disconnect()
    await daemon.stop()
}

/// Greptile 5046395024 on #513: a read that fails after an earlier one
/// succeeded still says so, for the panel whose read it was, while the
/// value read before stays on show.
@MainActor
@Test func aScriptsReadFailingAfterASuccessStillSaysWhy() async throws {
    let daemon = try await MockDaemon()
    let failing = Switch(false)
    await daemon.respond { line in
        guard let id = replyID(line), let type = payload(line)?["type"] as? String else { return nil }
        switch type {
        case "get_workspace_run_scripts" where failing.isOn:
            return #"{"id":"\#(id)","payload":{"type":"error","message":"daemon busy"}}"#
        case "get_settings":
            return #"{"id":"\#(id)","payload":{"type":"settings","scope":"r","toml":"[scripts]\nsetup = \"make\""}}"#
        case "get_workspace_run_scripts":
            return #"{"id":"\#(id)","payload":{"type":"workspace_run_scripts","workspace":"w","scripts":[{"id":"dev","command":"npm start","runnable_here":true}]}}"#
        case "get_run_log":
            return #"{"id":"\#(id)","payload":{"type":"run_log","workspace":"w","log":""}}"#
        default:
            return nil
        }
    }
    let session = DaemonSession(address: await daemon.address, token: "t")
    try await session.connect()
    let store = ScriptsStore(session: session, workspace: "w", repository: "r")

    await store.load()
    #expect(store.readError(for: .run) == nil)
    #expect(store.isConfigured(.run) == true)

    failing.isOn = true
    await store.load()
    // The earlier answer is kept, and the failure is the Run panel's to show.
    #expect(store.isConfigured(.run) == true)
    #expect(store.readError(for: .run)?.contains("daemon busy") == true)
    #expect(store.readError(for: .setup) == nil)

    failing.isOn = false
    await store.load()
    #expect(store.readError(for: .run) == nil)

    await session.disconnect()
    await daemon.stop()
}
