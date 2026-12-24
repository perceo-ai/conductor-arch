import Foundation
import Testing

@testable import ArchcarKit

private func decodeResponse(_ json: String) throws -> ArchcarResponse {
    try JSONDecoder().decode(ResponseEnvelope.self, from: Data(json.utf8)).payload
}

private func payloadObject<Body: ArchcarRequestBody>(_ body: Body) throws -> [String: Any] {
    let line = try RequestEnvelope(id: "1", body: body).encodedLine()
    let object = try #require(try JSONSerialization.jsonObject(with: line) as? [String: Any])
    return try #require(object["payload"] as? [String: Any])
}

private func summary(refs: [String]) -> SavedSummary {
    SavedSummary(
        id: 1, scopeType: "workspace", scopeID: 4, bodyMarkdown: "Goal", sourceRefs: refs,
        updatedAt: "1766500000")
}

@Test func aSummarySaysWhoWroteIt() {
    #expect(summary(refs: ["archductor:agent", "human:desktop"]).author == "Written by an agent")
    #expect(summary(refs: []).author == "First draft")
    #expect(summary(refs: ["archductor:refresh"]).author == "First draft")
    #expect(summary(refs: ["human:ios"]).author == "Edited by a person")
}

@Test func theBriefingGivesOnlyTheCurrentChatSection() {
    let briefing = ContextBriefing(bodyMarkdown: """
        # Briefing
        ## Workspace
        Ships retries.
        ## Current chat
        Fixing the backoff.

        Tests are next.
        ## Open work
        - one
        """)
    #expect(briefing.currentChat == "Fixing the backoff.\n\nTests are next.")
    #expect(ContextBriefing(bodyMarkdown: "## Workspace\nx\n## Current chat\n\n## Open work").currentChat == nil)
    #expect(ContextBriefing(bodyMarkdown: "nothing").currentChat == nil)
}

@Test func aTaskIsNamedTheDesktopsWay() {
    #expect(TrackedTask(id: 1, title: "t", status: "in_progress").statusLabel == "In progress")
    #expect(TrackedTask(id: 1, title: "t", status: "review").statusLabel == "In review")
    #expect(TrackedTask(id: 1, title: "t", status: "todo").isOpen)
    #expect(!TrackedTask(id: 1, title: "t", status: "done").isOpen)
}

@Test func decodesSummaryResponses() throws {
    let saved = #"{"id":3,"workspace_id":1,"scope_type":"workspace","scope_id":1,"body_markdown":"Goal","source_refs":["archductor:agent"],"created_at":"1","updated_at":"2"}"#
    guard case .summaries("w", let all) = try decodeResponse(
        #"{"id":"1","payload":{"type":"summaries","workspace":"w","summaries":[\#(saved)]}}"#)
    else { Issue.record("not summaries"); return }
    #expect(all.first?.bodyMarkdown == "Goal")

    guard case .summaryRefreshed(_, let result) = try decodeResponse(
        #"{"id":"1","payload":{"type":"summary_refreshed","workspace":"w","result":{"summary":\#(saved),"state":{"id":1},"changed":true}}}"#)
    else { Issue.record("not refreshed"); return }
    #expect(result.changed)

    guard case .summaryDraft(_, "Draft") = try decodeResponse(
        #"{"id":"1","payload":{"type":"summary_draft","workspace":"w","body_markdown":"Draft"}}"#)
    else { Issue.record("not a draft"); return }

    guard case .tasks(_, let tasks) = try decodeResponse(
        #"{"id":"1","payload":{"type":"tasks","workspace":"w","tasks":[{"id":9,"workspace_id":1,"title":"Retry","body":"","status":"blocked","owner_session_id":null,"owner":null,"intended_areas":[],"blocked_reason":"waiting","review_notes":"","created_at":"1","updated_at":"2"}]}}"#)
    else { Issue.record("not tasks"); return }
    #expect(tasks.first?.blockedReason == "waiting")

    guard case .contextBriefing(let briefing) = try decodeResponse(
        ###"{"id":"1","payload":{"type":"context_briefing","briefing":{"workspace":"w","thread_id":2,"body_markdown":"## Current chat\nHi","summary_ids":[],"task_ids":[]}}}"###)
    else { Issue.record("not a briefing"); return }
    #expect(briefing.currentChat == "Hi")
}

@Test func encodesSummaryRequests() throws {
    let save = try payloadObject(SaveSummaryRequest(workspace: "w", bodyMarkdown: "Goal"))
    #expect(save["type"] as? String == "save_summary")
    #expect(save["scope_type"] as? String == "workspace")
    #expect(save["body_markdown"] as? String == "Goal")
    #expect(save["source_refs"] as? [String] == ["human:ios"])

    let refresh = try payloadObject(RefreshSummaryRequest(workspace: "w"))
    #expect(refresh["type"] as? String == "refresh_summary")
    #expect(refresh["scope_type"] as? String == "workspace")

    let briefing = try payloadObject(GetContextBriefingRequest(workspace: "w", threadID: 7))
    #expect(briefing["thread_id"] as? Int == 7)
    #expect(try payloadObject(GetContextBriefingRequest(workspace: "w", threadID: nil))["thread_id"] == nil)
}

@Test func encodesAndDecodesTheScripts() throws {
    let prompt = try payloadObject(GetWorkspaceScriptPromptRequest(workspace: "w", kind: .setup))
    #expect(prompt["type"] as? String == "get_workspace_script_prompt")
    #expect(prompt["kind"] as? String == "setup")
    #expect(try payloadObject(StopWorkspaceRunRequest(workspace: "w"))["type"] as? String == "stop_workspace_run")

    guard case .workspaceRunScripts(_, let scripts) = try decodeResponse(
        #"{"id":"1","payload":{"type":"workspace_run_scripts","workspace":"w","scripts":[{"id":"run","command":"npm start","available_in":["workspace"],"default":true,"runnable_here":true}]}}"#)
    else { Issue.record("not scripts"); return }
    #expect(scripts.first?.command == "npm start")

    guard case .workspaceProcessStarted(_, let process) = try decodeResponse(
        #"{"id":"1","payload":{"type":"workspace_process_started","workspace":"w","process":{"id":4,"kind":"run","pid":10,"status":"running","log_path":"/tmp/x"}}}"#)
    else { Issue.record("not started"); return }
    #expect(process.kind == "run")

    guard case .runLog(_, "ready\n") = try decodeResponse(
        #"{"id":"1","payload":{"type":"run_log","workspace":"w","log":"ready\n"}}"#)
    else { Issue.record("not a log"); return }
}

@Test func theSetupScriptIsReadOutOfTheSettings() {
    let set = "[git]\nsetup = \"\"\n\n[scripts]\nrun = \"npm start\"\nsetup = \"npm install\"\n\n[prompts]\n"
    #expect(TomlPeek.isSet(set, table: "scripts", key: "setup"))
    #expect(!TomlPeek.isSet("[scripts]\nsetup = \"\"\n", table: "scripts", key: "setup"))
    #expect(!TomlPeek.isSet("[scripts]\nrun = \"x\"\n[other]\nsetup = \"y\"\n", table: "scripts", key: "setup"))
    #expect(TomlPeek.isSet("[scripts]\nsetup = \"\"\"\nnpm i\n\"\"\"\n", table: "scripts", key: "setup"))
    #expect(!TomlPeek.isSet("", table: "scripts", key: "setup"))
}

@Test func decodesTheMachineSettings() throws {
    guard case .setupReadiness(let report) = try decodeResponse(
        #"{"id":"1","payload":{"type":"setup_readiness","report":{"rows":[{"name":"GitHub","detail":"Signed in","state":"ready","required":true},{"name":"Codex","detail":"Not found","state":"missing","required":false,"provider_key":"codex","launchable":false}],"feedback":"","complete":true}}}"#)
    else { Issue.record("not readiness"); return }
    #expect(report.rows.map(\.stateLabel) == ["Ready", "Not set up"])

    guard case .mcpRegistration(let clients) = try decodeResponse(
        #"{"id":"1","payload":{"type":"mcp_registration","clients":[{"client":"claude","installed":true,"registered":false},{"client":"codex","installed":false,"registered":false,"detail":"x"}]}}"#)
    else { Issue.record("not mcp"); return }
    #expect(clients[0].statusLine == "Not registered with this agent.")
    #expect(clients[1].statusLine == "This agent is not installed on this machine.")

    guard case .skills(let skills) = try decodeResponse(
        #"{"id":"1","payload":{"type":"skills","skills":[{"name":"review","description":"Reviews","providers":["claude"],"plugin":false}]}}"#)
    else { Issue.record("not skills"); return }
    #expect(skills.first?.name == "review")

    guard case .providerUsage(let providers) = try decodeResponse(
        #"{"id":"1","payload":{"type":"provider_usage","providers":[{"provider_key":"claude","display_name":"Claude","status":"ok","meters":[{"label":"5-hour limit","percent_used":40,"severity":"ok"},{"label":"Weekly limit","percent_used":85,"resets_at":1000,"severity":"warning"}],"checked_at":1},{"provider_key":"codex","display_name":"Codex","status":"signed_out","checked_at":1}],"collected_at":1}}"#)
    else { Issue.record("not usage"); return }
    #expect(providers[0].headline == "15% left on Weekly limit.")
    #expect(providers[1].headline == nil)

    guard case .updateStatus(let status) = try decodeResponse(
        #"{"id":"1","payload":{"type":"update_status","status":{"current_version":"1.0.0","update_available":false,"channel":"tarball","binary_path":"/x","restart_pending":false,"can_self_update":true,"auto_update":true}}}"#)
    else { Issue.record("not update status"); return }
    #expect(status.autoUpdate)

    guard case .workspaceLifecycleRecovery(2, 1) = try decodeResponse(
        #"{"id":"1","payload":{"type":"workspace_lifecycle_recovery","recovered":2,"reconciled_processes":1}}"#)
    else { Issue.record("not recovery"); return }

    guard case .settingsSource(_, "local", "a = 1\n") = try decodeResponse(
        #"{"id":"1","payload":{"type":"settings_source","scope":"repo","layer":"local","toml":"a = 1\n"}}"#)
    else { Issue.record("not a settings source"); return }
}

@Test func usageReadsTheDesktopsWay() {
    let report = { (used: Int) in
        ProviderUsageReport(
            providerKey: "c", displayName: "C", meters: [UsageMeter(label: "Weekly limit", percentUsed: used)])
    }
    #expect(report(30).headline == "On track. 70% left on Weekly limit.")
    #expect(report(92).headline == "8% left on Weekly limit.")
    #expect(report(100).headline == "Out of room on Weekly limit.")

    let now = Date(timeIntervalSince1970: 1000)
    let meter = { (at: Int64?) in UsageMeter(label: "l", percentUsed: 1, resetsAt: at) }
    #expect(meter(1000 + 4 * 3600 + 12 * 60).resetLine(now: now) == "Resets in 4h 12m")
    #expect(meter(1030).resetLine(now: now) == "Resetting now")
    #expect(meter(nil).resetLine(now: now) == nil)
}

@Test func recoveryReadsTheDesktopsWay() {
    #expect(MachineSettingsStore.recoverySentence(recovered: 0, processes: 0) == "Nothing was left unfinished.")
    #expect(MachineSettingsStore.recoverySentence(recovered: 1, processes: 2)
        == "Finished 1 job and tidied up 2 processes.")
}

@Test func encodesTheMachineSettingsRequests() throws {
    let register = try payloadObject(SetMcpRegistrationRequest(register: true, clients: ["claude"]))
    #expect(register["type"] as? String == "set_mcp_registration")
    #expect(register["session_profile"] as? Bool == true)
    let save = try payloadObject(SaveSettingsRequest(repository: "r", layer: "local", toml: "a = 1"))
    #expect(save["type"] as? String == "save_settings")
    #expect(save["layer"] as? String == "local")
    #expect(try payloadObject(RecoverWorkspaceLifecycleJobsRequest())["type"] as? String
        == "recover_workspace_lifecycle_jobs")
    #expect(try payloadObject(GetProviderUsageRequest(refresh: true))["refresh"] as? Bool == true)
}
