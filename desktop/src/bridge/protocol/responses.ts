// Every response the daemon can send back, as one discriminated union.
// --- Responses -------------------------------------------------------------
import type { Archductor } from "./archductors";
import type { BackgroundTask } from "./background";
import type { ArchcarMessage, ChatSnapshot, QueuedArchcarInput } from "./chat";
import type { AgentProviderSummary, AgentSkill, LayoutPresetRecord, SessionKind, SyncAction, SyncPlan, WorkflowRunSummary, WorkspaceGitAction } from "./common";
import type { ProviderInteractionRecord } from "./events";
import type { WorkspaceChangeScope } from "./requests";
import type { ArchcarProcessSummary, ArchcarRunScript, SetupReport } from "./setup";
import type { ContextAttachment, ContextBriefing, DiffContribution, SessionContribution, SessionOverlap, SessionRunRecord, Summary, SummaryRefreshResult, Task, TaskSyncResult } from "./tasks";
import type { ArchcarChatThread, ArchcarChatTranscriptMessage, ArchcarChatTranscriptSummary, ArchcarContextPlan, ArchcarProjectionItem, ArchcarRepositorySummary } from "./threads";
import type { ArchcarChecksSummary, ArchcarConfiguredCheck, ArchcarTimelineEvent, ArchcarWorkspaceConflict, ArchcarWorkspaceSummary, Checkpoint, DiffFileSummary, ReviewComment, Todo } from "./workspace";

export type ArchcarResponse =
  | { type: "ack" }
  // What became of an input: written means the agent has it, queued_for_next_session
  // means the write failed and the message went back on the chat's queue.
  | { type: "input_accepted"; written: boolean; queued_for_next_session: boolean }
  | { type: "session_spawn_queued"; workspace: string; kind: SessionKind }
  | { type: "session_spawned"; session_id: number; thread_id: number; workspace: string; kind: SessionKind; pid: number }
  | { type: "session_messages"; thread_id: number; messages: ArchcarMessage[] }
  | { type: "queued_chat_input"; input: QueuedArchcarInput }
  | { type: "session_status"; session_id: number; status: string; runtime_state: string; ready: boolean }
  // A session stopped on request, sent only once its exit is recorded. `processes`
  // counts the agent plus every descendant signalled; `survivors` are any still
  // alive after SIGKILL, which should always be empty.
  | {
      type: "session_killed";
      session_id: number;
      pid: number;
      exit_code?: number;
      processes: number;
      forced: boolean;
      survivors: number[];
      already_exited: boolean;
    }
  | { type: "session_screen"; session_id: number; screen: string }
  | { type: "chat_snapshot"; snapshot: ChatSnapshot }
  | { type: "queued_chat_inputs"; thread_id: number; inputs: QueuedArchcarInput[] }
  | {
      type: "inventory_snapshot";
      repositories: ArchcarRepositorySummary[];
      workspaces: ArchcarWorkspaceSummary[];
      chat_threads: Record<string, ArchcarChatThread[]>;
    }
  | { type: "workspaces"; workspaces: ArchcarWorkspaceSummary[] }
  | {
      type: "repositories";
      repositories: ArchcarRepositorySummary[];
      /** The daemon's stable self-id, stamped on its APNs pushes. Absent from older daemons. */
      daemon_self_id?: string;
    }
  | { type: "skills"; skills: AgentSkill[] }
  | { type: "workflow_runs"; workspace: string; summary: WorkflowRunSummary }
  | { type: "sync_plan"; plan: SyncPlan }
  | { type: "sync_applied"; applied: SyncAction[] }
  | { type: "chat_threads"; workspace: string; threads: ArchcarChatThread[] }
  | {
      type: "chat_projection";
      thread_id: number;
      items: ArchcarProjectionItem[];
      /** Top-level rows the whole timeline has; a windowed pull returns fewer. */
      total_top_level?: number;
      active_subagent_count?: number;
      leading_user_turn?: boolean;
    }
  | {
      type: "chat_image";
      thread_id: number;
      item_id: string;
      index: number;
      /** MIME type the provider declared, e.g. `image/png`. */
      media_type: string;
      /** The image, base64-encoded exactly as the provider sent it. */
      data: string;
    }
  | { type: "chat_transcripts"; workspace: string; transcripts: ArchcarChatTranscriptSummary[] }
  | { type: "chat_transcript"; thread_id: number; title: string; messages: ArchcarChatTranscriptMessage[] }
  | { type: "context_plans"; workspace: string; plans: ArchcarContextPlan[] }
  | { type: "provider_interactions"; interactions: ProviderInteractionRecord[] }
  | {
      type: "chat_plan";
      thread_id: number;
      plan_mode: boolean;
      plan_path?: string;
      plan_markdown?: string;
    }
  | { type: "workspace_files"; workspace: string; files: string[] }
  | { type: "workspace_file_content"; workspace: string; path: string; content: string }
  | { type: "workspace_file_written"; workspace: string; path: string }
  | {
      type: "workspace_changes";
      workspace: string;
      scope: WorkspaceChangeScope;
      files: DiffFileSummary[];
    }
  | { type: "workspace_diff"; workspace: string; diff: string }
  | { type: "todos"; workspace: string; todos: Todo[] }
  | { type: "todo_added"; todo: Todo }
  | { type: "checkpoints"; workspace: string; checkpoints: Checkpoint[] }
  | { type: "checkpoint_saved"; checkpoint: Checkpoint }
  | {
      type: "checkpoint_diff";
      workspace: string;
      checkpoint_id: number;
      diff: string;
      truncated: boolean;
    }
  | { type: "workspace_processes"; workspace: string; text: string }
  | { type: "workspace_timeline"; workspace: string; events: ArchcarTimelineEvent[] }
  | { type: "workspace_conflicts"; workspace: string; conflicts: ArchcarWorkspaceConflict[] }
  | {
      type: "linked_directories";
      workspace: string;
      directories: { target_workspace: string; link_path: string; created_at: string }[];
    }
  | { type: "recent_commits"; workspace: string; log: string }
  | { type: "commit_message_draft"; workspace: string; message: string }
  | { type: "commit_diff"; workspace: string; commit: string; diff: string }
  | { type: "run_script_started"; workspace: string; pid: number; log_path: string }
  | { type: "run_script_stopped"; workspace: string; pid: number }
  | { type: "run_log"; workspace: string; log: string }
  | { type: "workspace_checks"; workspace: string; checks: ArchcarConfiguredCheck[] }
  | { type: "check_started"; workspace: string; key: string; pid: number; log_path: string }
  | { type: "check_log"; workspace: string; log: string }
  | { type: "workspace_committed"; workspace: string; output: string }
  | { type: "pull_request_readiness"; workspace: string; text: string }
  | {
      type: "workspace_git_action_prompt";
      workspace: string;
      action: WorkspaceGitAction;
      prompt: string;
      visible_input: string;
    }
  | { type: "spotlight_status"; workspace: string; active: boolean; status?: string; started_at?: string }
  | { type: "workspace_script_prompt"; workspace: string; kind: string; prompt: string }
  | { type: "workspace_run_scripts"; workspace: string; scripts: ArchcarRunScript[] }
  | { type: "workspace_process_started"; workspace: string; process: ArchcarProcessSummary }
  | { type: "workspace_process_stopped"; workspace: string; process: ArchcarProcessSummary }
  | { type: "workspace_lifecycle_recovery"; recovered: number; reconciled_processes: number }
  | { type: "review_comments"; workspace: string; comments: ReviewComment[] }
  | { type: "checks_summary"; workspace: string; summary: ArchcarChecksSummary }
  | { type: "settings"; scope: string; toml: string }
  | { type: "achievements"; summary: AchievementsSummary }
  | { type: "attention"; queue: AttentionQueue }
  | { type: "archductors"; archductors: Archductor[] }
  | { type: "archductor"; archductor: Archductor }
  | { type: "layout_presets"; presets: LayoutPresetRecord[] }
  | { type: "layout_preset_saved"; preset: LayoutPresetRecord }
  | { type: "repository_branches"; repository: string; branches: string[] }
  | { type: "agent_providers"; providers: AgentProviderSummary[] }
  | { type: "provider_usage"; providers: ProviderUsageReport[]; collected_at: number }
  | { type: "prompt_packs"; repository: string; packs: string[]; active?: string }
  | { type: "settings_source"; scope: string; layer: string; toml: string }
  | { type: "settings_saved"; scope: string; layer: string }
  | { type: "setup_readiness"; report: SetupReport }
  | { type: "chat_thread_created"; thread: ArchcarChatThread }
  | {
      type: "workspace_imported";
      workspace: string;
      repository: string;
      branch: string;
      thread_id?: number;
      copied_messages: number;
    }
  | {
      type: "chat_thread_forked";
      thread: ArchcarChatThread;
      workspace: string;
      created_workspace: boolean;
      copied_messages: number;
    }
  | { type: "repository_added"; name: string }
  | { type: "repository_removed"; name: string }
  | { type: "chat_paste_saved"; relative_path: string; label: string }
  | {
      type: "workspace_created";
      name: string;
      /** Set when the base could not be refreshed from the remote and the
       *  workspace started from the last-fetched (possibly stale) copy. */
      warning?: string;
    }
  | { type: "workspace_updated"; name: string }
  | { type: "workspace_removed"; name: string }
  | { type: "review_comment_added"; comment: ReviewComment }
  | { type: "service_status"; status: ServiceStatus }
  | { type: "update_status"; status: DaemonUpdateStatus }
  | { type: "update_applied"; update: AppliedDaemonUpdate }
  | { type: "service_doctor_report"; report: ServiceDoctorReport }
  | { type: "remote_access"; listen?: string; token: string; token_path: string }
  | { type: "tailscale_peers"; peers: import("../client").TailscalePeer[] }
  | { type: "mcp_registration"; clients: McpClientRegistration[] }
  | { type: "background_task_saved"; task: BackgroundTask }
  | { type: "background_tasks"; tasks: BackgroundTask[] }
  | { type: "pull_request_created"; workspace: string; output: string }
  | { type: "pull_request_draft"; workspace: string; title: string; body: string }
  | { type: "tasks"; workspace: string; tasks: Task[] }
  | { type: "task_saved"; task: Task }
  | { type: "task_deleted"; task_id: number }
  | { type: "summaries"; workspace: string; summaries: Summary[] }
  | { type: "summary_saved"; summary: Summary }
  | { type: "summary_deleted"; summary_id: number }
  | { type: "summary_draft"; workspace: string; body_markdown: string }
  | { type: "summary_refreshed"; workspace: string; result: SummaryRefreshResult }
  | { type: "context_briefing"; briefing: ContextBriefing }
  | { type: "tasks_synced"; result: TaskSyncResult }
  | { type: "context_attachments"; workspace: string; attachments: ContextAttachment[] }
  | { type: "context_attachment_added"; attachment: ContextAttachment }
  | { type: "context_attachment_removed"; attachment_id: number }
  | { type: "session_contributions"; workspace: string; contributions: SessionContribution[] }
  | { type: "session_overlaps"; workspace: string; overlaps: SessionOverlap[] }
  | { type: "session_runs"; workspace: string; session_id: number; runs: SessionRunRecord[] }
  | { type: "diff_contribution_saved"; contribution: DiffContribution }
  | { type: "diff_contributions"; workspace: string; contributions: DiffContribution[] }
  | { type: "error"; message: string };

// --- Daemon service (launchd / systemd) ------------------------------------
// Mirrors crates/core/src/service.rs.

/// One agent CLI's view of the Archductor MCP server.
/// Mirrors crates/core/src/archcar/protocol.rs.
export interface McpClientRegistration {
  client: string; // "claude" | "codex"
  installed: boolean;
  registered: boolean;
  detail?: string;
}

/** Mirrors `self_update::UpdateStatus`: the daemon describing its own install. */
export interface DaemonUpdateStatus {
  current_version: string;
  latest_version?: string;
  checked_at?: number;
  update_available: boolean;
  channel:
    | "tarball"
    | "desktop_app"
    | "homebrew"
    | "nix"
    | "apt"
    | "rpm"
    | "pacman"
    | "app_image"
    | "development"
    | "unsupported";
  binary_path: string;
  on_disk_version?: string;
  /** A newer binary is already on disk; applying only restarts onto it. */
  restart_pending: boolean;
  can_self_update: boolean;
  guidance?: string;
  auto_update: boolean;
}

export interface AppliedDaemonUpdate {
  from_version: string;
  to_version: string;
  downloaded: boolean;
}

export interface ServiceStatus {
  manager: string; // "launchd" | "systemd" | "unsupported"
  installed: boolean;
  running: boolean;
  unit_path?: string | null;
  listen?: string | null;
  /** Whether the daemon survives this user logging out. */
  boot_persistent?: boolean;
  /** The PATH recorded in the unit, when it records one. */
  path?: string | null;
  /** Conditions that did not fail the operation but change what it means. */
  warnings?: string[];
  detail: string;
}

/** One tool the daemon needs, resolved against the *service's* PATH. */
export interface ServiceDoctorRow {
  name: string;
  command: string;
  resolved?: string | null;
  /**
   * Where it resolved on the host's broadest PATH. Present here but absent from
   * `resolved` means the unit needs re-recording; absent from both means the
   * tool is not installed at all — opposite fixes.
   */
  host_resolved?: string | null;
  required: boolean;
  detail: string;
}

export interface ServiceDoctorReport {
  status: ServiceStatus;
  path: string;
  path_source: string;
  rows: ServiceDoctorRow[];
  ok: boolean;
  feedback: string;
}

// --- Background development tasks -----------------------------------------
// Mirrors crates/core/src/background_tasks.rs.

/** Mirrors `archductor_core::provider_usage`. One bar in the usage settings. */
export interface UsageMeter {
  /** Window name as the provider words it: "This week", "Fable", "Today". */
  label: string;
  /** 0-100, percent *used*: a full bar means no headroom left. */
  percent_used: number;
  detail?: string | null;
  /** Epoch seconds, like every other archcar timestamp. */
  resets_at?: number | null;
  severity: "normal" | "warning" | "critical" | string;
}

export interface ProviderUsageReport {
  provider_key: string;
  display_name: string;
  /** ok | unauthenticated | unsupported | error. */
  status: string;
  plan?: string | null;
  account?: string | null;
  /** Why there are no meters, or a note alongside them. */
  message?: string | null;
  meters: UsageMeter[];
  manage_url?: string | null;
  checked_at: number;
}

/**
 * Mirrors `archductor_core::attention`. `stalled` means "might be stuck": the
 * session is alive and mid-turn but silent past a threshold, and a long quiet
 * tool trips it too.
 */
export type AttentionKind =
  | "agent_asked"
  | "session_failed"
  | "stalled"
  | "task_finished"
  | "checks_failed"
  | "pr_open"
  | "diff_ready"
  | "idle";

export interface AttentionItem {
  kind: AttentionKind;
  workspace: string;
  repository: string;
  thread_id: number | null;
  session_id: number | null;
  headline: string;
  detail: string | null;
  /** 0 is most urgent. Already the order the daemon sorted by. */
  rank: number;
}

export interface AttentionQueue {
  /** RFC3339 (unlike most archcar timestamps, which are epoch seconds). */
  generated_at: string;
  items: AttentionItem[];
}

/** Mirrors `archductor_core::achievements`. Derived on demand by the daemon. */
export interface AchievementProgress {
  id: string;
  name: string;
  description: string;
  category: string;
  /** What the metric actually counts, shown under "what counts". */
  counts: string;
  metric: string;
  kind: "lifetime" | "best_session";
  value: number;
  /** Highest tier earned, 1-based; absent when nothing is earned yet. */
  tier?: number | null;
  tier_name?: string | null;
  next_threshold?: number | null;
  tier_thresholds: number[];
  secret: boolean;
  /** Whether a surface may show this entry. Absent from older daemons. */
  revealed?: boolean;
}

export interface DiscoveredName {
  name: string;
  discovered: boolean;
}

export interface DiscoverySummary {
  total: number;
  discovered: number;
  names: DiscoveredName[];
}

export interface AchievementsSummary {
  achievements: AchievementProgress[];
  discovery: DiscoverySummary;
  metrics: Record<string, number>;
  unlocked: number;
  tiers_earned: number;
  total: number;
}
