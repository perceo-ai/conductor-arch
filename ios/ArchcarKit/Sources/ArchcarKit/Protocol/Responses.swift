import Foundation

/// A response the app understands, plus a catch-all.
///
/// P0 decodes only the responses P0 sends requests for. Everything else lands
/// in `.unknown`, which is deliberate: a phone on an older build must degrade
/// to "I don't render that" rather than failing to decode the line at all.
public enum ArchcarResponse: Sendable {
    case ack
    case workspaces([WorkspaceSummary])
    /// `daemonSelfID` is the daemon's stable self-id, the one it stamps on
    /// APNs pushes. Nil from a daemon that predates it.
    case repositories([RepositorySummary], daemonSelfID: String?)
    case inventorySnapshot(
        repositories: [RepositorySummary],
        workspaces: [WorkspaceSummary],
        chatThreads: [String: [ChatThread]])
    case remoteAccess(listen: String?, token: String)
    case chatThreads(workspace: String, threads: [ChatThread])
    case chatThreadCreated(ChatThread)
    /// `total` counts the whole timeline's top-level rows, however few came.
    case chatProjection(threadID: Int64, items: [ProjectionItem], total: Int)
    case queuedChatInput(QueuedChatInput)
    case queuedChatInputs(threadID: Int64, inputs: [QueuedChatInput])
    case chatPlan(threadID: Int64, planMode: Bool, planPath: String?, planMarkdown: String?)
    case sessionStatus(SessionStatus)
    case sessionSpawned(sessionID: Int64, threadID: Int64, workspace: String, kind: SessionKind)
    /// The spawn was accepted but has not happened yet, so there is no session
    /// id to report. The `session_started` event carries it when it lands.
    case sessionSpawnQueued(workspace: String, kind: SessionKind)
    case workspaceChanges(workspace: String, files: [DiffFileSummary])
    case workspaceDiff(workspace: String, diff: String)
    case todos(workspace: String, todos: [Todo])
    case todoAdded(Todo)
    case checksSummary(workspace: String, summary: ChecksSummary)
    case workflowRuns(workspace: String, summary: WorkflowRunSummary)
    case pullRequestReadiness(workspace: String, text: String)
    case pullRequestDraft(title: String, body: String)
    case pullRequestCreated(workspace: String, output: String)
    /// A prompt the daemon wrote, and what the chat shows in its place.
    case workspaceGitActionPrompt(prompt: String, visibleInput: String)
    case summaries(workspace: String, summaries: [SavedSummary])
    case summarySaved(SavedSummary)
    case summaryDraft(workspace: String, bodyMarkdown: String)
    case summaryRefreshed(workspace: String, result: SummaryRefreshResult)
    case tasks(workspace: String, tasks: [TrackedTask])
    case sessionOverlaps(workspace: String, overlaps: [SessionOverlap])
    case contextBriefing(ContextBriefing)
    case workspaceScriptPrompt(workspace: String, kind: String, prompt: String)
    case workspaceRunScripts(workspace: String, scripts: [RunScript])
    case workspaceProcessStarted(workspace: String, process: WorkspaceProcess)
    case workspaceProcessStopped(workspace: String, process: WorkspaceProcess)
    case runLog(workspace: String, log: String)
    /// The settings in force, every layer folded together.
    case settings(scope: String, toml: String)
    /// One layer of the settings, as its file reads.
    case settingsSource(scope: String, layer: String, toml: String)
    case settingsSaved(scope: String, layer: String)
    case setupReadiness(SetupReport)
    case mcpRegistration([McpClientRegistration])
    case skills([InstalledSkill])
    case providerUsage([ProviderUsageReport])
    case workspaceLifecycleRecovery(recovered: Int, reconciledProcesses: Int)
    case updateStatus(UpdateStatus)
    case chatStops([ChatStop])
    case alwaysContinue(Bool)
    case workspaceCreated(name: String)
    case workspaceUpdated(name: String)
    case workspaceRemoved(name: String)
    case repositoryAdded(name: String)
    case repositoryBranches([String])
    case agentProviders([AgentProvider])
    case workspaceFiles(workspace: String, files: [String])
    case workspaceFileContent(workspace: String, path: String, content: String)
    case workspaceFileWritten(workspace: String, path: String)
    case sessionScreen(sessionID: Int64, screen: String)
    case workspaceProcesses(workspace: String, text: String)
    case providerInteraction(ProviderInteraction)
    case providerInteractions([ProviderInteraction])
    case attention(AttentionQueue)
    case archductors([Archductor])
    case archductor(Archductor)
    case error(String)
    case unknown(type: String)
}

extension ArchcarResponse: Decodable {
    private enum CodingKeys: String, CodingKey {
        case type, workspaces, repositories, message, listen, token
        case workspace, threads, items, inputs, thread, interaction, interactions, kind
        case threadID = "thread_id"
        case totalTopLevel = "total_top_level"
        case sessionID = "session_id"
        case planMode = "plan_mode"
        case planPath = "plan_path"
        case planMarkdown = "plan_markdown"
        case input, files, todos, todo, summary, diff, text, title, body, output, name
        case branches, providers, content, screen, path, queue, archductors, archductor
        case chatThreads = "chat_threads"
        case daemonSelfID = "daemon_self_id"
        case prompt
        case visibleInput = "visible_input"
        case summaries, result, tasks, overlaps, briefing, scripts, process, log
        case stops, enabled
        case scope, toml, layer, report, clients, skills, recovered, status
        case bodyMarkdown = "body_markdown"
        case reconciledProcesses = "reconciled_processes"
    }

    public init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        let type = try container.decode(String.self, forKey: .type)
        switch type {
        case "ack":
            self = .ack
        case "workspaces":
            self = .workspaces(try container.decode([WorkspaceSummary].self, forKey: .workspaces))
        case "repositories":
            self = .repositories(
                try container.decode([RepositorySummary].self, forKey: .repositories),
                daemonSelfID: try container.decodeIfPresent(String.self, forKey: .daemonSelfID))
        case "inventory_snapshot":
            self = .inventorySnapshot(
                repositories: try container.decode([RepositorySummary].self, forKey: .repositories),
                workspaces: try container.decode([WorkspaceSummary].self, forKey: .workspaces),
                // Keyed by workspace name. This is what makes a cross-workspace
                // "which chats are live" view one request instead of N.
                chatThreads: try container.decodeIfPresent(
                    [String: [ChatThread]].self, forKey: .chatThreads) ?? [:]
            )
        case "remote_access":
            self = .remoteAccess(
                listen: try container.decodeIfPresent(String.self, forKey: .listen),
                token: try container.decode(String.self, forKey: .token)
            )
        case "chat_threads":
            self = .chatThreads(
                workspace: try container.decode(String.self, forKey: .workspace),
                threads: try container.decode([ChatThread].self, forKey: .threads))
        case "chat_thread_created":
            self = .chatThreadCreated(try container.decode(ChatThread.self, forKey: .thread))
        case "chat_projection":
            self = .chatProjection(
                threadID: try container.decode(Int64.self, forKey: .threadID),
                items: try container.decode([ProjectionItem].self, forKey: .items),
                total: try container.decodeIfPresent(Int.self, forKey: .totalTopLevel) ?? 0)
        case "queued_chat_input":
            self = .queuedChatInput(try container.decode(QueuedChatInput.self, forKey: .input))
        case "queued_chat_inputs":
            self = .queuedChatInputs(
                threadID: try container.decode(Int64.self, forKey: .threadID),
                inputs: try container.decode([QueuedChatInput].self, forKey: .inputs))
        case "chat_plan":
            self = .chatPlan(
                threadID: try container.decode(Int64.self, forKey: .threadID),
                planMode: try container.decode(Bool.self, forKey: .planMode),
                planPath: try container.decodeIfPresent(String.self, forKey: .planPath),
                planMarkdown: try container.decodeIfPresent(String.self, forKey: .planMarkdown))
        case "session_status":
            self = .sessionStatus(try SessionStatus(from: decoder))
        case "session_spawn_queued":
            self = .sessionSpawnQueued(
                workspace: try container.decode(String.self, forKey: .workspace),
                kind: try container.decode(SessionKind.self, forKey: .kind))
        case "session_spawned":
            self = .sessionSpawned(
                sessionID: try container.decode(Int64.self, forKey: .sessionID),
                threadID: try container.decode(Int64.self, forKey: .threadID),
                workspace: try container.decode(String.self, forKey: .workspace),
                kind: try container.decode(SessionKind.self, forKey: .kind))
        case "workspace_changes":
            self = .workspaceChanges(
                workspace: try container.decode(String.self, forKey: .workspace),
                files: try container.decode([DiffFileSummary].self, forKey: .files))
        case "workspace_diff":
            self = .workspaceDiff(
                workspace: try container.decode(String.self, forKey: .workspace),
                diff: try container.decode(String.self, forKey: .diff))
        case "todos":
            self = .todos(
                workspace: try container.decode(String.self, forKey: .workspace),
                todos: try container.decode([Todo].self, forKey: .todos))
        case "todo_added":
            self = .todoAdded(try container.decode(Todo.self, forKey: .todo))
        case "checks_summary":
            self = .checksSummary(
                workspace: try container.decode(String.self, forKey: .workspace),
                summary: try container.decode(ChecksSummary.self, forKey: .summary))
        case "workflow_runs":
            self = .workflowRuns(
                workspace: try container.decode(String.self, forKey: .workspace),
                summary: try container.decode(WorkflowRunSummary.self, forKey: .summary))
        case "pull_request_readiness":
            self = .pullRequestReadiness(
                workspace: try container.decode(String.self, forKey: .workspace),
                text: try container.decode(String.self, forKey: .text))
        case "pull_request_draft":
            self = .pullRequestDraft(
                title: try container.decode(String.self, forKey: .title),
                body: try container.decode(String.self, forKey: .body))
        case "workspace_git_action_prompt":
            self = .workspaceGitActionPrompt(
                prompt: try container.decode(String.self, forKey: .prompt),
                visibleInput: try container.decode(String.self, forKey: .visibleInput))
        case "pull_request_created":
            self = .pullRequestCreated(
                workspace: try container.decode(String.self, forKey: .workspace),
                output: try container.decode(String.self, forKey: .output))
        case "workspace_created":
            self = .workspaceCreated(name: try container.decode(String.self, forKey: .name))
        case "workspace_updated":
            self = .workspaceUpdated(name: try container.decode(String.self, forKey: .name))
        case "workspace_removed":
            self = .workspaceRemoved(name: try container.decode(String.self, forKey: .name))
        case "repository_added":
            self = .repositoryAdded(name: try container.decode(String.self, forKey: .name))
        case "workspace_files":
            self = .workspaceFiles(
                workspace: try container.decode(String.self, forKey: .workspace),
                files: try container.decode([String].self, forKey: .files))
        case "workspace_file_content":
            self = .workspaceFileContent(
                workspace: try container.decode(String.self, forKey: .workspace),
                path: try container.decode(String.self, forKey: .path),
                content: try container.decode(String.self, forKey: .content))
        case "workspace_file_written":
            self = .workspaceFileWritten(
                workspace: try container.decode(String.self, forKey: .workspace),
                path: try container.decode(String.self, forKey: .path))
        case "session_screen":
            self = .sessionScreen(
                sessionID: try container.decode(Int64.self, forKey: .sessionID),
                screen: try container.decode(String.self, forKey: .screen))
        case "workspace_processes":
            self = .workspaceProcesses(
                workspace: try container.decode(String.self, forKey: .workspace),
                text: try container.decode(String.self, forKey: .text))
        case "repository_branches":
            self = .repositoryBranches(try container.decode([String].self, forKey: .branches))
        case "agent_providers":
            self = .agentProviders(try container.decode([AgentProvider].self, forKey: .providers))
        case "provider_interaction":
            self = .providerInteraction(
                try container.decode(ProviderInteraction.self, forKey: .interaction))
        case "provider_interactions":
            self = .providerInteractions(
                try container.decode([ProviderInteraction].self, forKey: .interactions))
        case "attention":
            self = .attention(try container.decode(AttentionQueue.self, forKey: .queue))
        case "archductors":
            self = .archductors(try container.decode([Archductor].self, forKey: .archductors))
        case "archductor":
            self = .archductor(try container.decode(Archductor.self, forKey: .archductor))
        case "summaries":
            self = .summaries(
                workspace: try container.decode(String.self, forKey: .workspace),
                summaries: try container.decode([SavedSummary].self, forKey: .summaries))
        case "summary_saved":
            self = .summarySaved(try container.decode(SavedSummary.self, forKey: .summary))
        case "summary_draft":
            self = .summaryDraft(
                workspace: try container.decode(String.self, forKey: .workspace),
                bodyMarkdown: try container.decode(String.self, forKey: .bodyMarkdown))
        case "summary_refreshed":
            self = .summaryRefreshed(
                workspace: try container.decode(String.self, forKey: .workspace),
                result: try container.decode(SummaryRefreshResult.self, forKey: .result))
        case "tasks":
            self = .tasks(
                workspace: try container.decode(String.self, forKey: .workspace),
                tasks: try container.decode([TrackedTask].self, forKey: .tasks))
        case "session_overlaps":
            self = .sessionOverlaps(
                workspace: try container.decode(String.self, forKey: .workspace),
                overlaps: try container.decode([SessionOverlap].self, forKey: .overlaps))
        case "context_briefing":
            self = .contextBriefing(try container.decode(ContextBriefing.self, forKey: .briefing))
        case "workspace_script_prompt":
            self = .workspaceScriptPrompt(
                workspace: try container.decode(String.self, forKey: .workspace),
                kind: try container.decode(String.self, forKey: .kind),
                prompt: try container.decode(String.self, forKey: .prompt))
        case "workspace_run_scripts":
            self = .workspaceRunScripts(
                workspace: try container.decode(String.self, forKey: .workspace),
                scripts: try container.decode([RunScript].self, forKey: .scripts))
        case "workspace_process_started":
            self = .workspaceProcessStarted(
                workspace: try container.decode(String.self, forKey: .workspace),
                process: try container.decode(WorkspaceProcess.self, forKey: .process))
        case "workspace_process_stopped":
            self = .workspaceProcessStopped(
                workspace: try container.decode(String.self, forKey: .workspace),
                process: try container.decode(WorkspaceProcess.self, forKey: .process))
        case "run_log":
            self = .runLog(
                workspace: try container.decode(String.self, forKey: .workspace),
                log: try container.decode(String.self, forKey: .log))
        case "settings":
            self = .settings(
                scope: try container.decode(String.self, forKey: .scope),
                toml: try container.decode(String.self, forKey: .toml))
        case "settings_source":
            self = .settingsSource(
                scope: try container.decode(String.self, forKey: .scope),
                layer: try container.decode(String.self, forKey: .layer),
                toml: try container.decode(String.self, forKey: .toml))
        case "settings_saved":
            self = .settingsSaved(
                scope: try container.decode(String.self, forKey: .scope),
                layer: try container.decode(String.self, forKey: .layer))
        case "setup_readiness":
            self = .setupReadiness(try container.decode(SetupReport.self, forKey: .report))
        case "mcp_registration":
            self = .mcpRegistration(
                try container.decode([McpClientRegistration].self, forKey: .clients))
        case "skills":
            self = .skills(try container.decode([InstalledSkill].self, forKey: .skills))
        case "provider_usage":
            self = .providerUsage(
                try container.decode([ProviderUsageReport].self, forKey: .providers))
        case "workspace_lifecycle_recovery":
            self = .workspaceLifecycleRecovery(
                recovered: try container.decode(Int.self, forKey: .recovered),
                reconciledProcesses: try container.decode(Int.self, forKey: .reconciledProcesses))
        case "chat_stops":
            self = .chatStops(try container.decode([ChatStop].self, forKey: .stops))
        case "always_continue":
            self = .alwaysContinue(try container.decode(Bool.self, forKey: .enabled))
        case "update_status":
            self = .updateStatus(try container.decode(UpdateStatus.self, forKey: .status))
        case "error":
            self = .error(try container.decode(String.self, forKey: .message))
        default:
            self = .unknown(type: type)
        }
    }
}

public struct ResponseEnvelope: Decodable, Sendable {
    public let id: String
    public let payload: ArchcarResponse
}
