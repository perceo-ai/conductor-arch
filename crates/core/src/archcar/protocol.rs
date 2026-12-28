use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::archcar::harness_contract::HarnessDescriptor;
use crate::archcar::harness_contract::{
    ProviderInteractionDraft, ProviderInteractionKind, ProviderInteractionResolution,
};
use crate::background_tasks::{BackgroundTask, StartBackgroundTask};
use crate::codex_tui::{CodexContextUsage, CodexInlineEvent};
use crate::disk_care::{DiskCarePlan, DiskCareStatus};
use crate::doctor::SetupReport;
use crate::keep_awake::KeepAwakeStatus;
use crate::provider_events::ProviderEventRecord;
use crate::provider_interactions::ProviderInteractionRecord;
use crate::self_update::{AppliedUpdate, UpdateStatus};
use crate::service::{InstallService, ServiceDoctorReport, ServiceStatus};
use crate::session_state::AgentSessionState;
use crate::text_search::{TextSearchQuery, TextSearchResult};
use crate::workspace::{
    ChatEventRecord, ChatMessageRecord, Checkpoint, DiffFileSummary, ReviewComment,
    SessionHarnessOptions, SessionKind, Todo,
};
use crate::workspace_intel::{
    ContextAttachment, ContextBriefing, DiffContribution, SessionContribution, SessionOverlap,
    SessionRunRecord, Summary, SummaryRefreshResult, Task, TaskSyncResult, TaskUpdate,
};
use crate::workspace_start::{WorkspaceFirstMessage, WorkspacePreparing};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RpcEnvelope<T> {
    pub id: String,
    pub payload: T,
}

/// A request on the wire: an [`RpcEnvelope`] that can also say which
/// Archductor sends it, and whether an agent does. A daemon that predates the
/// fields ignores them.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RequestEnvelope {
    pub id: String,
    pub payload: ArchcarRequest,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub archductor_id: Option<i64>,
    /// An agent sends this, not the person. Absent means `false`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub from_agent: bool,
    /// Proves which chat's agent sends this. See [`crate::message_sender`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sender_token: Option<String>,
    /// A command sends this that no terminal belongs to, so it may not be
    /// the person's. Absent means `false`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unattended: bool,
}

/// One agent CLI's view of the Archductor MCP server: whether that client is on
/// this machine at all, whether it lists Archductor, and what the last
/// register/unregister attempt said.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct McpClientRegistration {
    pub client: String,
    pub installed: bool,
    pub registered: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub detail: String,
}

const fn default_schedule_runs() -> usize {
    20
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ArchcarInputKind {
    User,
    /// What an Archductor's watched chats did, written by the daemon. It is
    /// handled as a user message everywhere but in whose it is said to be.
    /// Clients never send it, and are told `user`, which every version knows.
    #[serde(rename = "user", skip_deserializing)]
    WatchUpdate,
    ReviewPrompt,
    ControlCommand,
    RawTerminal,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ArchcarInputDelivery {
    #[default]
    Auto,
    Immediate,
}

impl ArchcarInputKind {
    /// Whether the input is a message to the agent that is worth sending
    /// again when the session holding it is lost. A control command answers a
    /// question that session asked, and means nothing to the next one.
    pub(crate) fn is_message(&self) -> bool {
        matches!(self, Self::User | Self::WatchUpdate)
    }
}

impl ArchcarInputDelivery {
    fn is_auto(&self) -> bool {
        *self == Self::Auto
    }

    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Immediate => "immediate",
        }
    }
}

/// Which set of file changes a workspace-changes or workspace-diff query
/// returns. The same scope drives the file list and the diff for a file picked
/// out of that list, so a file opened from a commit shows that commit's changes
/// rather than everything since the review base.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum WorkspaceChangeScope {
    /// All changes against the review base ref (working tree vs base).
    /// The default, so requests that omit `scope` keep their old behaviour.
    #[default]
    All,
    /// Uncommitted staged + unstaged + untracked changes.
    Uncommitted,
    /// A single commit's changes.
    Commit { sha: String },
}

impl WorkspaceChangeScope {
    /// Short label for CLI output and request summaries.
    pub fn label(&self) -> String {
        match self {
            Self::All => "all".to_owned(),
            Self::Uncommitted => "uncommitted".to_owned(),
            Self::Commit { sha } => format!("commit:{sha}"),
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum WorkspaceGitAction {
    CreatePr,
    PushBranch,
    MergePr,
    OpenPr,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ArchcarRequest {
    EnsureWorkspaceDefaultSession {
        workspace: String,
        kind: SessionKind,
        harness: Option<SessionHarnessOptions>,
    },
    EnsureChatThreadSession {
        workspace: String,
        thread_id: i64,
        kind: SessionKind,
        harness: Option<SessionHarnessOptions>,
    },
    SpawnSession {
        workspace: String,
        kind: SessionKind,
        harness: Option<SessionHarnessOptions>,
    },
    SendInput {
        session_id: i64,
        input: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        visible_input: Option<String>,
        kind: ArchcarInputKind,
        #[serde(default, skip_serializing_if = "ArchcarInputDelivery::is_auto")]
        delivery: ArchcarInputDelivery,
    },
    InterruptTurn {
        session_id: i64,
    },
    /// Stop one command or sub-agent a chat left running in the background,
    /// by the `background_task` id its timeline card carries. The turn and
    /// the session go on.
    StopBackgroundTask {
        thread_id: i64,
        task_id: String,
    },
    SetSessionModel {
        session_id: i64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        model: Option<String>,
    },
    SetSessionEffort {
        session_id: i64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        effort: Option<String>,
    },
    SetSessionFastMode {
        session_id: i64,
        fast_mode: bool,
    },
    SetSessionPermissionMode {
        session_id: i64,
        mode: String,
    },
    ResizeSession {
        session_id: i64,
        rows: u16,
        cols: u16,
    },
    GetSessionStatus {
        session_id: i64,
    },
    GetSessionScreen {
        session_id: i64,
    },
    GetSessionMessages {
        thread_id: i64,
    },
    GetChatSnapshot {
        thread_id: i64,
        /// Omit the thread's provider events from the response.
        ///
        /// They are the bulk of a snapshot — every row carries both its raw and
        /// normalized JSON — and the desktop timeline is built from
        /// `GetChatProjection`, so shipping them turned every refresh during a
        /// streaming turn into a multi-megabyte transfer nothing read. Absent
        /// (the CLI, and older clients) still means "include", so the wire
        /// format stays compatible in both directions.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        include_provider_events: Option<bool>,
    },
    QueueChatInput {
        thread_id: i64,
        input: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        visible_input: Option<String>,
        kind: ArchcarInputKind,
        session_kind: SessionKind,
        /// Deliver the text as written, the way `SendInput` does: no in-band
        /// Archductor metadata request appended. The CLI sets it so an
        /// operator's message reaches the agent the same whether it went
        /// straight in or waited behind a busy turn. Absent means `false`.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        verbatim: bool,
        /// Another agent wrote this, not the person. It waits like the rest of
        /// the queue behind a usage limit, where the person's own message asks
        /// to try again now. Absent means `false`.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        from_agent: bool,
    },
    ListQueuedChatInputs {
        thread_id: i64,
    },
    RemoveQueuedChatInput {
        queue_id: i64,
    },
    /// A person starts editing a queued message, or (`editing: false`) leaves
    /// it as it was. Meanwhile it and everything behind it stay queued, for
    /// half an hour at most.
    EditQueuedChatInput {
        queue_id: i64,
        editing: bool,
    },
    /// Replace the text of a queued message, which ends its edit. Its place in
    /// the queue stays.
    SaveQueuedChatInput {
        queue_id: i64,
        input: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        visible_input: Option<String>,
    },
    /// Put a chat into (or out of) plan mode. Both providers switch mid-session,
    /// so this takes effect on the live session as well as future ones.
    SetChatPlanMode {
        thread_id: i64,
        plan_mode: bool,
    },
    /// Opt a chat in to (or out of) approving each tool call.
    ///
    /// Thread-scoped rather than session-scoped on purpose: the choice is a
    /// property of the thread and has to persist for a thread that has no
    /// session running yet, which is the common case for a brand-new chat or
    /// any thread after an app relaunch.
    SetChatApprovalMode {
        thread_id: i64,
        /// The Claude permission mode to run in: `default` to ask,
        /// `bypassPermissions` to go back to running unattended.
        mode: String,
    },
    /// The plan a chat is working from, with its markdown.
    GetChatPlan {
        thread_id: i64,
    },
    /// Reorder a queued chat input one slot up (toward the front) or down.
    MoveQueuedChatInput {
        queue_id: i64,
        up: bool,
    },
    /// Save a large pasted blob under the thread's workspace
    /// (.context/archductor/{thread_id}/) so the composer can reference it as a
    /// file attachment instead of inlining a huge string.
    SaveChatPaste {
        thread_id: i64,
        text: String,
    },
    /// Save pasted file/image bytes under the thread's workspace
    /// (.context/archductor/{thread_id}/) so the composer can reference the
    /// stored file with an @ path.
    SaveChatAttachment {
        thread_id: i64,
        label: String,
        /// `image` for pasted image blobs, `file` for other pasted files.
        kind: String,
        data_base64: String,
    },
    KillSession {
        session_id: i64,
    },
    GetInventorySnapshot,
    ListWorkspaces,
    ListRepositories,
    /// Agent skills installed on the daemon's machine, merged across providers.
    ListSkills,
    /// Installable skills, annotated with what this machine already has.
    ListSkillCatalog,
    /// Clone a catalog skill into the given providers (all when empty).
    InstallCatalogSkill {
        name: String,
        #[serde(default)]
        providers: Vec<String>,
    },
    /// What syncing skills and MCP servers across providers would write.
    GetSyncPlan {
        #[serde(default)]
        selection: crate::skill_sync::SyncSelection,
    },
    /// Perform the sync. Adds and overwrites only; never deletes.
    ApplySync {
        #[serde(default)]
        selection: crate::skill_sync::SyncSelection,
    },
    ListChatThreads {
        workspace: String,
    },
    /// Chats closed in this workspace, most recently closed first, offered for
    /// restore. Closing a chat only marks it, so every one of these can be
    /// reopened with its whole history by `ReopenChatThread`.
    ListClosedChatThreads {
        workspace: String,
    },
    GetChatProjection {
        thread_id: i64,
        /// Send only the newest `limit` top-level rows (with their nested rows).
        ///
        /// A projection is as long as the thread, and a client draws a window
        /// of the newest rows: an early uncontrolled run saw a real
        /// 19,260-item thread answer this request with 38MB in 39 seconds,
        /// but a later controlled run on a 3,253-row projection measured
        /// 1,781 ms for the same request (see PR #284's Validation) — the
        /// runs differ in row count and environment, so neither figure
        /// bounds any given thread's cost, and it still fires on every
        /// refresh tick of a streaming turn.
        /// Absent (the CLI, older clients) still means "the whole timeline", so
        /// the wire format stays compatible in both directions.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        limit: Option<usize>,
    },
    /// Bytes of one image a projected timeline item carries.
    ///
    /// The projection names a card's images but never inlines them, so a
    /// surface that draws one asks for it here, by the card's id and the
    /// image's position in that card. Kept out of the projection so a chat
    /// full of screenshots still refreshes in kilobytes.
    GetChatImage {
        thread_id: i64,
        item_id: String,
        index: usize,
    },
    /// Recent non-empty chats offered as attachable context on the new-chat
    /// screen.
    ListChatTranscripts {
        workspace: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        limit: Option<usize>,
    },
    /// Conversation-only transcript of one chat: user and agent messages, no
    /// tool calls.
    GetChatTranscript {
        thread_id: i64,
    },
    /// Plan markdown saved under the workspace's `.context/plans/`.
    ListContextPlans {
        workspace: String,
    },
    ListWorkspaceFiles {
        workspace: String,
    },
    /// Find text in a workspace's files.
    SearchWorkspaceText {
        workspace: String,
        query: TextSearchQuery,
        /// Names where the search was typed, such as one window's search box.
        /// A newer search from the same place stops an older one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        place: Option<String>,
    },
    ReadWorkspaceFile {
        workspace: String,
        path: String,
    },
    WriteWorkspaceFile {
        workspace: String,
        path: String,
        content: String,
    },
    GetWorkspaceChanges {
        workspace: String,
        scope: WorkspaceChangeScope,
    },
    GetWorkspaceDiff {
        workspace: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        path: Option<String>,
        /// Defaults to `All` so older clients keep their previous behaviour.
        #[serde(default)]
        scope: WorkspaceChangeScope,
        /// Leave out changes that are only in spaces and tabs.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        ignore_whitespace: bool,
    },
    /// Mark a file as viewed, or take the mark back. The mark goes by itself
    /// when the file changes.
    SetFileViewed {
        workspace: String,
        path: String,
        viewed: bool,
    },
    ListTodos {
        workspace: String,
    },
    AddTodo {
        workspace: String,
        text: String,
    },
    ListCheckpoints {
        workspace: String,
    },
    CreateCheckpoint {
        workspace: String,
        message: String,
    },
    /// Diff a checkpoint against the current working tree.
    CompareCheckpoint {
        workspace: String,
        checkpoint_id: i64,
    },
    RestoreCheckpoint {
        workspace: String,
        checkpoint_id: i64,
    },
    GetWorkspaceProcesses {
        workspace: String,
    },
    /// List a workspace's timeline events (lifecycle history).
    ListWorkspaceTimeline {
        workspace: String,
    },
    /// List sibling workspaces that conflict with this one (overlapping files).
    ListWorkspaceConflicts {
        workspace: String,
    },
    /// List directories linked from other workspaces into this one.
    ListLinkedDirectories {
        workspace: String,
    },
    /// Recent commit oneline log for a workspace's branch.
    GetRecentCommits {
        workspace: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        limit: Option<u32>,
    },
    /// A heuristic draft commit message from the workspace's changed files.
    GetCommitMessageDraft {
        workspace: String,
    },
    /// Show a single commit's stat + patch (git show) for a workspace,
    /// optionally narrowed to one path.
    GetCommitDiff {
        workspace: String,
        commit: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        path: Option<String>,
    },
    /// Start the workspace's configured run script as a tracked process.
    RunWorkspaceScript {
        workspace: String,
    },
    /// Stop the workspace's currently running run process.
    StopWorkspaceScript {
        workspace: String,
    },
    /// Read the latest run-script log for a workspace.
    GetRunLog {
        workspace: String,
    },
    /// List the repository's configured check commands for a workspace.
    ListWorkspaceChecks {
        workspace: String,
    },
    /// Run one configured check (by key) as a tracked process.
    RunWorkspaceCheck {
        workspace: String,
        key: String,
    },
    /// Read the latest check-process log for a workspace.
    GetCheckLog {
        workspace: String,
    },
    /// PR readiness detail from GitHub (`gh pr view`): CI/status checks, review
    /// decision, deployments, review threads. Requires `gh` auth + an open PR.
    GetPullRequestReadiness {
        workspace: String,
    },
    /// The one step that brings the workspace's branch closer to its merge,
    /// from what git and GitHub say now. Changes nothing.
    GetNextShipStep {
        workspace: String,
    },
    /// Do the one `step` that `get_next_ship_step` answered, where no agent is
    /// needed for it: run lost checks again, mark a draft as ready, or merge
    /// the commit the step names. Refused when another step has become due.
    TakeShipStep {
        workspace: String,
        step: crate::ship::NextStep,
    },
    /// Take the workspace's branch all the way to its merge: open the pull
    /// request, get the checks green and the comments resolved, and merge the
    /// commit that was checked. Asking for it approves the merge.
    StartShipping {
        workspace: String,
        /// The chat whose agent does the work; the one used last without it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        thread_id: Option<i64>,
        /// Do not wait for the automatic review of the pull request there is
        /// now. Also tells it to a run that is already at work.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        without_review_bot: bool,
        /// Where the person asked for it. An agent is refused.
        #[serde(default)]
        started_by: crate::ship::run::StartedBy,
    },
    StopShipping {
        workspace: String,
    },
    /// The workspace's latest run, at work or ended.
    GetShipRun {
        workspace: String,
    },
    /// Every schedule, the one that runs next first.
    ListSchedules,
    /// The newest runs of a schedule, the newest first.
    GetScheduleRuns {
        schedule_id: i64,
        #[serde(default = "default_schedule_runs")]
        limit: usize,
    },
    /// Run a prompt at set times. An agent is refused, here and in the next
    /// three.
    CreateSchedule {
        spec: crate::schedules::ScheduleSpec,
    },
    EditSchedule {
        schedule_id: i64,
        spec: crate::schedules::ScheduleSpec,
    },
    /// Remove a schedule and its history. What its runs made stays.
    DeleteSchedule {
        schedule_id: i64,
    },
    /// Begin a run now, also of a paused schedule.
    RunScheduleNow {
        schedule_id: i64,
    },
    /// Pause or resume one schedule, or everything without an id. An agent may
    /// pause, but not resume.
    SetSchedulePaused {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        schedule_id: Option<i64>,
        paused: bool,
    },
    GetWorkspaceGitActionPrompt {
        workspace: String,
        action: WorkspaceGitAction,
        /// Chat thread the prompt is about to be queued into. When present the
        /// resolved prompt is also saved as an attachment on that thread, and
        /// `visible_input` carries a chip marker pointing at it — which is how
        /// a human can see what the agent was actually asked. Optional because
        /// the CLI prints the prompt without queuing it anywhere.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        thread_id: Option<i64>,
    },
    /// Spotlight testing: current status for a workspace (is its patch applied
    /// to the repo root for live testing).
    GetSpotlightStatus {
        workspace: String,
    },
    /// Start spotlight testing — apply the workspace's tracked changes to the
    /// repository root so the running app reflects them.
    StartSpotlight {
        workspace: String,
    },
    /// Stop spotlight testing — revert the repository root.
    StopSpotlight {
        workspace: String,
    },
    /// Commit the workspace's changes with a message; `stage_all` runs
    /// `git add -A` first, otherwise only already-staged files are committed.
    CommitWorkspaceChanges {
        workspace: String,
        message: String,
        #[serde(default)]
        stage_all: bool,
    },
    GetWorkspaceScriptPrompt {
        workspace: String,
        kind: String,
    },
    GetWorkspaceRunScripts {
        workspace: String,
    },
    StartWorkspaceSetup {
        workspace: String,
    },
    StartWorkspaceRun {
        workspace: String,
    },
    StopWorkspaceRun {
        workspace: String,
    },
    RecoverWorkspaceLifecycleJobs,
    ListReviewComments {
        workspace: String,
        /// Only those an agent may read: open, and not left over a
        /// connection that may not give agents input.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        for_agent: bool,
    },
    /// GitHub Actions runs for the workspace's branch.
    ListWorkflowRuns {
        workspace: String,
    },
    /// Why a check did not pass: its step, what the runner said, and the end
    /// of its log.
    GetCheckFailure {
        workspace: String,
        job: crate::check_failure::ActionsJob,
    },
    /// Run a check again: one job, or what failed in a run.
    RerunCheck {
        workspace: String,
        job: crate::check_failure::ActionsJob,
    },
    GetChecksSummary {
        workspace: String,
    },
    GetSettings {
        /// Repository name for repo-scoped settings; None = global app settings.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        repository: Option<String>,
    },
    /// Achievements and workspace-name discovery, derived on demand from
    /// rows the daemon already keeps. Read-only and nothing depends on it, so
    /// it is only ever asked for when a human opens the page.
    GetAchievements,
    ListLayoutPresets,
    SaveLayoutPreset {
        preset: crate::layout_presets::LayoutPreset,
    },
    DeleteLayoutPreset {
        id: String,
    },
    SetProjectDefaultPreset {
        repository: String,
        preset_id: String,
    },
    /// List a repository's local branch names (base-branch options).
    ListRepositoryBranches {
        repository: String,
    },
    /// List every agent this build knows, with how completely it can drive
    /// each one. Clients render provider pickers from this rather than
    /// hardcoding a provider list that drifts from the registry.
    ListAgentProviders,
    /// How much plan quota is left for each agent provider signed in on this
    /// machine. The daemon caches a snapshot briefly; `refresh` forces a fresh
    /// probe.
    GetProviderUsage {
        #[serde(default)]
        refresh: bool,
    },
    /// List the prompt-pack names available for a repository and which is active.
    ListPromptPacks {
        repository: String,
    },
    /// Set the active prompt pack for a repository (writes committed settings);
    /// responds with the refreshed PromptPacks list.
    SetActivePromptPack {
        repository: String,
        pack: String,
    },
    /// Read the raw, editable source TOML for one settings layer (not the merged
    /// effective view). `repository` None = global app-shared; otherwise the
    /// repository's own committed (`repository`) or `local` override layer.
    GetSettingsSource {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        repository: Option<String>,
        /// "repository" (default) or "local"; ignored for global scope.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        layer: Option<String>,
    },
    /// Overwrite one settings layer's source TOML. Validates before writing.
    SaveSettings {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        repository: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        layer: Option<String>,
        toml: String,
    },
    /// Probe host setup readiness (GitHub CLI + agent providers). `recheck`
    /// refreshes the process environment before probing so a just-installed
    /// tool is picked up.
    GetSetupReadiness {
        #[serde(default)]
        recheck: bool,
    },
    CreateChatThread {
        workspace: String,
        provider: String,
        title: String,
    },
    /// A new chat in an existing workspace, pre-filled with a carried
    /// conversation — the transcript half of `ImportWorkspaceFromRemote`, for
    /// a transfer whose target workspace already exists (a return trip).
    SeedChatThread {
        workspace: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        transcript: Vec<ArchcarChatTranscriptMessage>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        chat_title: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        provider: Option<String>,
    },
    /// Copy a conversation up to a message into a new chat.
    ///
    /// `new_workspace` is the difference between Conductor's two fork actions:
    /// absent forks into a new tab beside the original, present creates a
    /// workspace (worktree + branch) first and forks into that.
    ForkChatThread {
        thread_id: i64,
        /// Fork through this message. The CLI has message ids to hand.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        through_message_id: Option<i64>,
        /// Fork through this point on the shared timeline. The desktop timeline
        /// is projected from provider events and has no message id, only this.
        /// Ignored when `through_message_id` is given; both absent forks the
        /// whole conversation.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        through_timeline_seq: Option<i64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        new_workspace: Option<ForkWorkspaceRequest>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
    },
    CloseChatThread {
        thread_id: i64,
    },
    ReopenChatThread {
        thread_id: i64,
    },
    // --- Repository & workspace lifecycle (parity with in-process GTK flows) ---
    AddRepository {
        /// Local path to an existing git repository (or subdirectory of one).
        path: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        remote_name: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        default_branch: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        workspace_parent: Option<String>,
    },
    /// Recreate a workspace seen on another daemon, here.
    ///
    /// The caller (CLI or app) reads the source from the remote daemon and
    /// sends the result to the local one; the two daemons never talk to each
    /// other. `repository_url` is the join key — a remote daemon's `root_path`
    /// means nothing on this filesystem.
    ImportWorkspaceFromRemote {
        repository_url: String,
        branch: String,
        /// The branch as the git remote knows it — what the source workspace
        /// pushed. Defaults to `branch`; differs only when the caller renames
        /// the branch locally. The workspace starts at its tip.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        source_branch: Option<String>,
        /// The commit the source pushed. The import refuses a branch that is
        /// anywhere else here — a stale mirror, or a same-path repository an
        /// ssh alias matched by mistake.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        source_commit: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        base_ref: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
        /// Conversation to carry over, oldest first. Empty imports the
        /// workspace without a chat.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        transcript: Vec<ArchcarChatTranscriptMessage>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        chat_title: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        provider: Option<String>,
    },
    CloneRepository {
        url: String,
        /// Destination directory to clone into. The cloned repo is then added.
        dest: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
    },
    /// Drop a repository registration (and its workspace records) from the
    /// database without touching the filesystem. Used to prune a repository
    /// whose root path no longer exists on disk.
    RemoveRepository {
        repository: String,
    },
    CreateWorkspace {
        repository: String,
        name: String,
        branch: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        base_ref: Option<String>,
    },
    /// Create a workspace and answer as soon as it is recorded, with its
    /// first chat and message when one is given. Fetching the base, checking
    /// out the files and the setup script follow, and the message is sent
    /// once they are done. The workspace list says how far it is.
    StartWorkspace {
        repository: String,
        /// Blank picks a name, and a branch after it.
        #[serde(default)]
        name: String,
        #[serde(default)]
        branch: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        base_ref: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        first_message: Option<WorkspaceFirstMessage>,
        /// Sending a request again under the same id answers with the
        /// workspace it made the first time.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        request_id: Option<String>,
    },
    CreateWorkspaceFromPrompt {
        repository: String,
        prompt: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        branch: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        base_ref: Option<String>,
    },
    CreateWorkspaceFromIssue {
        repository: String,
        issue_number: u64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        branch_prefix: Option<String>,
    },
    CreateWorkspaceFromPullRequest {
        repository: String,
        pr_number: u64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        branch: Option<String>,
    },
    CreateWorkspaceFromLinear {
        repository: String,
        issue_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        branch: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        base_ref: Option<String>,
    },
    /// Hide a workspace from the active list. Archductor keeps the worktree and branch;
    /// only the repository's `archive` script, if configured, runs in it.
    ArchiveWorkspace {
        workspace: String,
        /// Retired: archive no longer removes the worktree. Still parsed so an
        /// older client that sends `false` keeps working; `true` is refused
        /// with a pointer to `delete_workspace`.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        remove_worktree: bool,
    },
    RestoreWorkspace {
        workspace: String,
    },
    RenameWorkspace {
        workspace: String,
        new_name: String,
    },
    /// Agent-supplied context metadata: the names a workspace/branch/chat should
    /// carry, the workspace summary the next agent will read, and the summary of
    /// one chat. This is the same path the hidden `<archductor_metadata>` block
    /// takes, exposed so an agent can drive it with a tool call instead of prose.
    ApplyAgentContext {
        workspace: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        thread_id: Option<i64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        workspace_name: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        branch_name: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        chat_title: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        summary: Option<String>,
        /// Needs `thread_id`: the chat whose summary this is.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        chat_summary: Option<String>,
    },
    DuplicateWorkspace {
        workspace: String,
        new_name: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        branch: Option<String>,
    },
    /// Drop a workspace's record and, when `remove_worktree` is set, remove
    /// its worktree from disk first. Removing files is opt-in on the wire: a
    /// request that does not say `remove_worktree: true` — including every
    /// older client that meant "forget the record" — never touches the disk.
    /// The CLI and desktop Delete always send it.
    DeleteWorkspace {
        workspace: String,
        #[serde(default)]
        remove_worktree: bool,
        #[serde(default)]
        delete_branch: bool,
    },
    // --- Branch, PR, review, checkpoint, linking, provider default ----------
    CreateBranch {
        workspace: String,
        branch: String,
    },
    CheckoutBranch {
        workspace: String,
        branch: String,
    },
    RenameWorkspaceBranch {
        workspace: String,
        new_branch: String,
    },
    /// After the workspace's pull request was merged: a new branch from the
    /// latest base, in the same workspace, with its chats. Without a
    /// `branch` the daemon names it after the old one.
    ContinueOnNewBranch {
        workspace: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        branch: Option<String>,
    },
    DeleteBranch {
        workspace: String,
        branch: String,
    },
    PushBranch {
        workspace: String,
        /// Force-push with lease (git `--force-with-lease`) instead of a plain
        /// push. Defaults to a plain push.
        #[serde(default)]
        force: bool,
    },
    RefreshPullRequest {
        workspace: String,
    },
    CreatePullRequest {
        workspace: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        body: Option<String>,
        #[serde(default)]
        draft: bool,
    },
    GetPullRequestDraft {
        workspace: String,
    },
    ResolveReviewThread {
        workspace: String,
        thread_id: String,
        /// true resolves the thread, false reopens it.
        resolved: bool,
    },
    MergePullRequest {
        workspace: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        method: Option<String>,
    },
    AddReviewComment {
        workspace: String,
        file_path: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        line_number: Option<i64>,
        /// The last line it is about, when it is about more than one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        end_line: Option<i64>,
        body: String,
    },
    ResolveReviewComment {
        workspace: String,
        comment_id: i64,
    },
    DeleteCheckpoint {
        workspace: String,
        checkpoint_id: i64,
    },
    LinkWorkspaceDirectory {
        workspace: String,
        target: String,
    },
    UnlinkWorkspaceDirectory {
        workspace: String,
        target: String,
    },
    SetDefaultAgentProvider {
        workspace: String,
        provider: String,
    },
    RegisterProviderInteraction {
        interaction: ProviderInteractionDraft,
    },
    GetProviderInteraction {
        interaction_id: String,
    },
    ListProviderInteractions {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        thread_id: Option<i64>,
        pending_only: bool,
    },
    ResolveProviderInteraction {
        interaction_id: String,
        resolution: ProviderInteractionResolution,
    },
    ConsumeProviderInteraction {
        interaction_id: String,
        native_response: serde_json::Value,
    },
    // ---- Daemon service and remote access ---------------------------------
    /// Which agent CLIs on this device currently list Archductor as an MCP
    /// server.
    GetMcpRegistration,
    /// Add or remove the Archductor MCP server in each agent CLI's own
    /// configuration, so it appears there like any other MCP server.
    SetMcpRegistration {
        register: bool,
        /// Empty means every client Archductor knows about.
        #[serde(default)]
        clients: Vec<String>,
        /// Register the small session tool profile rather than the full surface.
        #[serde(default = "default_true")]
        session_profile: bool,
    },
    GetServiceStatus,
    /// The daemon's version, how it was installed, and what updating it would
    /// take. Answered by the daemon because only it knows where it lives.
    GetUpdateStatus,
    /// Bring this daemon to `version` (default: the latest release) and
    /// restart it. Downloads only for a tarball install; any channel restarts
    /// onto a newer binary already on disk. Refused while an agent is mid-turn
    /// unless `force`, because a restart ends managed sessions.
    ApplyUpdate {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        version: Option<String>,
        #[serde(default)]
        force: bool,
    },
    /// Let the daemon apply updates itself while no agent is mid-turn.
    SetAutoUpdate {
        enabled: bool,
    },
    /// Whether the daemon keeps its machine awake while agents work, and
    /// whether it is doing so now.
    GetKeepAwake,
    /// Turn that on or off. It is on until someone turns it off.
    SetKeepAwake {
        enabled: bool,
    },
    /// How much the daemon stores on its disk, and whether it is tidying up.
    GetDiskCare,
    /// What `FreeUpDisk` would drop. Show it to the person before sending that.
    PlanFreeUpDisk,
    /// Drop what is no longer needed and shrink the database file. Answers at
    /// once; `GetDiskCare` follows the work.
    FreeUpDisk,
    /// Resolve the tools the daemon needs against the *service's* PATH rather
    /// than the caller's, which is the difference that makes a service-hosted
    /// daemon fail where the shell succeeds.
    ServiceDoctor,
    InstallService {
        input: InstallService,
    },
    UninstallService,
    /// Remote access details for setting up a client on another machine.
    GetRemoteAccess,
    RotateRemoteToken,
    /// Named access tokens: individually revocable, levelled credentials for
    /// the TCP transport, alongside the legacy shared token.
    ListAccessTokens,
    CreateAccessToken {
        name: String,
        /// Defaults to `read`, the safe level.
        #[serde(default)]
        level: super::access::AccessLevel,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expires_in_days: Option<u32>,
    },
    RevokeAccessToken {
        name_or_id: String,
    },
    /// Clients the OAuth server has registered (dynamic registration is
    /// unauthenticated, so the owner needs to see and prune them).
    ListOauthClients,
    RemoveOauthClient {
        client_id: String,
    },
    /// Archductor daemons on the serving machine's tailnet. Lets a client that
    /// cannot run `tailscale` itself (the phone) find peers to pair with.
    DiscoverTailscalePeers {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        port: Option<u16>,
    },
    // ---- Background development tasks -------------------------------------
    StartBackgroundTask {
        input: StartBackgroundTask,
    },
    ListBackgroundTasks {
        #[serde(default)]
        active_only: bool,
    },
    GetBackgroundTask {
        background_task_id: i64,
    },
    CancelBackgroundTask {
        background_task_id: i64,
    },
    /// Advance every active background task once, without waiting for the
    /// daemon's next supervisor tick.
    TickBackgroundTasks,
    // ---- Workspace intelligence: tasks, summaries, context ----------------
    ListTasks {
        workspace: String,
    },
    /// The cross-project attention queue: what needs the human, ranked.
    ListAttention {},
    /// Chats whose provider refused to go on, and why. `include_past` adds
    /// the stops of chats that have since gone on.
    ListChatStops {
        #[serde(default)]
        include_past: bool,
    },
    /// Accept the offer to continue a chat that a usage limit stopped or whose
    /// turn was cut off, or take that back with `cancel`. It continues after the
    /// reset, or at once when waiting would not help. `stop_id` is the stop the offer was read from;
    /// a chat that has stopped anew since is left alone. Answers `chat_stops`
    /// with that chat's stop.
    ContinueChat {
        thread_id: i64,
        stop_id: i64,
        #[serde(default)]
        cancel: bool,
    },
    /// Continue every chat whose turn was cut off because its agent or the
    /// daemon ended, except those that say `cut_off_again`. Answers `chat_stops`
    /// with the ones cut off, of which those that go on now say `continuing`.
    ResumeInterruptedChats,
    /// Whether chats that a usage limit stops from now on continue after the
    /// reset without being asked.
    GetAlwaysContinue,
    /// Turn that on or off. It is off until someone turns it on.
    SetAlwaysContinue {
        enabled: bool,
    },
    /// How full a chat's context is, and what the chat has used in all.
    GetChatUsage {
        thread_id: i64,
    },
    /// What was used over the last `days` days, today included.
    GetUsageSummary {
        days: u32,
        by: crate::usage_summary::UsageGroup,
    },
    /// Every open Archductor (a manager chat that belongs to no workspace).
    ListArchductors {},
    GetArchductor {
        id: i64,
    },
    /// What an Archductor did lately, newest first. Answers
    /// `archductor_actions`; `limit` defaults to five.
    ListArchductorActions {
        id: i64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        limit: Option<usize>,
    },
    /// Create an Archductor: its chat, its folder, and optionally its targets
    /// and a first message to start it.
    CreateArchductor {
        name: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        provider: Option<String>,
        /// The model its chat starts on. `None` leaves the choice to the
        /// provider.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        model: Option<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        targets: Vec<crate::archductors::ArchductorTargetSpec>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        message: Option<String>,
    },
    RenameArchductor {
        id: i64,
        name: String,
    },
    /// Close the Archductor's chat and drop its target list. What it watched
    /// is left exactly as it was.
    DeleteArchductor {
        id: i64,
    },
    /// Replace the target list.
    SetArchductorTargets {
        id: i64,
        targets: Vec<crate::archductors::ArchductorTargetSpec>,
    },
    /// Pause or resume watch updates.
    SetArchductorWatchPaused {
        id: i64,
        paused: bool,
    },
    /// An Archductor puts a decision before the person. It does not wait for
    /// the reply. Answers with the Archductor, the decision last among its
    /// open ones.
    AskDecision {
        archductor_id: i64,
        question: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        detail: Option<String>,
        /// Answers to choose from.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        options: Vec<String>,
    },
    /// The person answers a decision, comments on it or leaves it aside. The
    /// Archductor gets it as a message in its chat.
    ReplyToDecision {
        decision_id: i64,
        reply: crate::archductor_decisions::DecisionReply,
    },
    /// An Archductor takes back a decision it asked for.
    WithdrawDecision {
        archductor_id: i64,
        decision_id: i64,
    },
    CreateTask {
        workspace: String,
        title: String,
        #[serde(default)]
        body: String,
        #[serde(default)]
        intended_areas: Vec<String>,
    },
    UpdateTask {
        workspace: String,
        task_id: i64,
        update: TaskUpdate,
    },
    DeleteTask {
        workspace: String,
        task_id: i64,
    },
    AssignSessionTask {
        workspace: String,
        session_id: i64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        task_id: Option<i64>,
    },
    SetSessionIntendedAreas {
        workspace: String,
        session_id: i64,
        areas: Vec<String>,
    },
    ListSummaries {
        workspace: String,
    },
    SaveSummary {
        workspace: String,
        scope_type: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        scope_id: Option<i64>,
        body_markdown: String,
        #[serde(default)]
        source_refs: Vec<String>,
    },
    DeleteSummary {
        workspace: String,
        summary_id: i64,
    },
    DraftSummary {
        workspace: String,
        /// `None` drafts the workspace summary; `Some(id)` drafts that
        /// session's handoff summary.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        session_id: Option<i64>,
    },
    /// Refresh and store one continuously maintained summary. `scope_type` is
    /// `workspace`, `session`/`current_chat`, or `task`; the non-workspace
    /// scopes require `scope_id`.
    RefreshSummary {
        workspace: String,
        scope_type: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        scope_id: Option<i64>,
    },
    /// Read the combined workspace/current-chat/tasks/next-actions briefing.
    GetContextBriefing {
        workspace: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        thread_id: Option<i64>,
    },
    /// Create native workspace tasks from clear action items in chat.
    SyncChatTasks {
        workspace: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        thread_id: Option<i64>,
    },
    ListContextAttachments {
        workspace: String,
    },
    AddContextAttachment {
        workspace: String,
        source: String,
        kind: String,
        body_or_ref: String,
        #[serde(default)]
        scope: String,
        #[serde(default)]
        pinned: bool,
    },
    RemoveContextAttachment {
        workspace: String,
        attachment_id: i64,
    },
    ListSessionContributions {
        workspace: String,
    },
    ListSessionOverlaps {
        workspace: String,
    },
    /// The commands/checks/runs the daemon executed for one session.
    ListSessionRuns {
        workspace: String,
        session_id: i64,
    },
    /// Persist a durable snapshot of one session's diff contribution.
    SnapshotDiffContribution {
        workspace: String,
        session_id: i64,
        #[serde(default)]
        risks: Vec<String>,
        #[serde(default)]
        blockers: Vec<String>,
    },
    /// The stored per-session diff contributions for a workspace.
    ListDiffContributions {
        workspace: String,
    },
    RegisterNotificationDevice {
        platform: String,
        token: String,
        app_bundle: String,
    },
    Subscribe,
}

/// A registered OAuth client, for the owner's listing: ids, names and
/// timestamps only.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct OauthClientSummary {
    pub client_id: String,
    pub client_name: String,
    pub created_ms: u64,
    /// Whether the client currently holds a refresh grant.
    pub has_grant: bool,
}

/// A named access token, without its body. `token_suffix` (the last four
/// characters) is only for telling entries apart in a listing.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AccessTokenSummary {
    pub id: String,
    pub name: String,
    pub level: super::access::AccessLevel,
    pub created_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_ms: Option<u64>,
    pub token_suffix: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "snake_case")]
#[allow(clippy::large_enum_variant)]
pub enum ArchcarResponse {
    Ack,
    /// What became of an input a client sent. `Ack` says only that the daemon
    /// took the request; this says whether the agent actually got the message,
    /// which is the difference between a steer that landed and one that did
    /// not. `written` false with `queued_for_next_session` false means the
    /// session has the message but has not written it yet.
    InputAccepted {
        written: bool,
        queued_for_next_session: bool,
    },
    SessionSpawnQueued {
        workspace: String,
        kind: SessionKind,
    },
    SessionSpawned {
        session_id: i64,
        thread_id: i64,
        workspace: String,
        kind: SessionKind,
        pid: u32,
    },
    SessionStatus {
        session_id: i64,
        status: String,
        runtime_state: AgentSessionState,
        ready: bool,
        /// Pending questions or permission prompts on this session's thread.
        /// `ready = false` on its own reads as "busy"; when the reason is a
        /// human, that is a different instruction to whoever is watching.
        #[serde(default)]
        pending_interactions: usize,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        capabilities: Option<SessionHarnessCapabilities>,
    },
    /// A session stopped on request. `Ack` used to come back as soon as the
    /// kill was queued, so nobody could tell whether it landed; this is sent
    /// only once the session's exit is recorded. `survivors` are processes
    /// from its tree still alive after SIGKILL, which should always be empty.
    SessionKilled {
        session_id: i64,
        pid: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        exit_code: Option<i32>,
        /// The agent plus every descendant that was signalled.
        processes: usize,
        /// SIGTERM was not enough and SIGKILL was sent.
        forced: bool,
        survivors: Vec<u32>,
        /// The session had already ended; nothing was signalled.
        already_exited: bool,
    },
    SessionScreen {
        session_id: i64,
        screen: String,
    },
    SessionMessages {
        thread_id: i64,
        messages: Vec<ArchcarMessage>,
    },
    ChatSnapshot {
        snapshot: ArchcarChatSnapshot,
    },
    QueuedChatInput {
        input: QueuedArchcarInput,
    },
    ChatPasteSaved {
        relative_path: String,
        label: String,
    },
    QueuedChatInputs {
        thread_id: i64,
        inputs: Vec<QueuedArchcarInput>,
    },
    ChatPlan {
        thread_id: i64,
        plan_mode: bool,
        plan_path: Option<String>,
        plan_markdown: Option<String>,
    },
    InventorySnapshot {
        repositories: Vec<ArchcarRepositorySummary>,
        workspaces: Vec<ArchcarWorkspaceSummary>,
        chat_threads: BTreeMap<String, Vec<ArchcarChatThread>>,
    },
    Workspaces {
        workspaces: Vec<ArchcarWorkspaceSummary>,
    },
    Repositories {
        repositories: Vec<ArchcarRepositorySummary>,
        /// The daemon's stable self-id (see `notifications::daemon_self_id`),
        /// so the client can learn it and later match it against a stamped
        /// APNs push. Additive and optional: an older daemon's reply decodes
        /// to `None`, and older clients ignore the extra field.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        daemon_self_id: Option<String>,
    },
    Skills {
        skills: Vec<crate::skills::Skill>,
    },
    SkillCatalog {
        catalog: crate::skill_catalog::Catalog,
    },
    SkillInstalled {
        name: String,
        targets: Vec<String>,
    },
    SyncPlan {
        plan: crate::skill_sync::SyncPlan,
    },
    SyncApplied {
        applied: Vec<crate::skill_sync::SyncAction>,
    },
    ChatThreads {
        workspace: String,
        threads: Vec<ArchcarChatThread>,
    },
    ChatProjection {
        thread_id: i64,
        items: Vec<ArchcarProjectionItem>,
        /// How many top-level rows the whole timeline has, so a client that
        /// asked for a window knows how many older rows it can still ask for.
        /// Equals `items`' own top-level count when nothing was withheld.
        #[serde(default)]
        total_top_level: usize,
        #[serde(default)]
        active_subagent_count: usize,
        #[serde(default)]
        leading_user_turn: bool,
        /// How long the finished turns among `items` took, oldest first. A
        /// turn nothing timed is left out, and so are all of them by a
        /// daemon from before this field.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        turns: Vec<ArchcarTurnTiming>,
    },
    ChatImage {
        thread_id: i64,
        item_id: String,
        index: usize,
        /// MIME type the provider declared, e.g. `image/png`.
        media_type: String,
        /// The image, base64-encoded exactly as the provider sent it.
        data: String,
    },
    ChatTranscripts {
        workspace: String,
        transcripts: Vec<ArchcarChatTranscriptSummary>,
    },
    ChatTranscript {
        thread_id: i64,
        title: String,
        messages: Vec<ArchcarChatTranscriptMessage>,
    },
    ContextPlans {
        workspace: String,
        plans: Vec<ArchcarContextPlan>,
    },
    WorkspaceFiles {
        workspace: String,
        files: Vec<String>,
        /// The workspace has more files than are listed here.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        truncated: bool,
    },
    WorkspaceTextSearch {
        workspace: String,
        /// The query this answers, so a late reply to an older one can be told
        /// apart.
        query: TextSearchQuery,
        result: TextSearchResult,
    },
    WorkspaceFileContent {
        workspace: String,
        path: String,
        content: String,
    },
    WorkspaceFileWritten {
        workspace: String,
        path: String,
    },
    WorkspaceChanges {
        workspace: String,
        scope: WorkspaceChangeScope,
        files: Vec<DiffFileSummary>,
    },
    WorkspaceDiff {
        workspace: String,
        diff: String,
    },
    Todos {
        workspace: String,
        todos: Vec<Todo>,
    },
    TodoAdded {
        todo: Todo,
    },
    Checkpoints {
        workspace: String,
        checkpoints: Vec<Checkpoint>,
    },
    CheckpointSaved {
        checkpoint: Checkpoint,
    },
    CheckpointDiff {
        workspace: String,
        checkpoint_id: i64,
        diff: String,
        truncated: bool,
    },
    WorkspaceProcesses {
        workspace: String,
        text: String,
    },
    WorkspaceTimeline {
        workspace: String,
        events: Vec<ArchcarTimelineEvent>,
    },
    WorkspaceConflicts {
        workspace: String,
        conflicts: Vec<ArchcarWorkspaceConflict>,
    },
    LinkedDirectories {
        workspace: String,
        directories: Vec<ArchcarLinkedDirectory>,
    },
    RecentCommits {
        workspace: String,
        log: String,
    },
    CommitMessageDraft {
        workspace: String,
        message: String,
    },
    CommitDiff {
        workspace: String,
        commit: String,
        diff: String,
    },
    RunScriptStarted {
        workspace: String,
        pid: u32,
        log_path: String,
    },
    RunScriptStopped {
        workspace: String,
        pid: u32,
    },
    RunLog {
        workspace: String,
        log: String,
    },
    WorkspaceChecks {
        workspace: String,
        checks: Vec<ArchcarConfiguredCheck>,
    },
    CheckStarted {
        workspace: String,
        key: String,
        pid: u32,
        log_path: String,
    },
    CheckLog {
        workspace: String,
        log: String,
    },
    WorkspaceCommitted {
        workspace: String,
        output: String,
    },
    PullRequestReadiness {
        workspace: String,
        text: String,
    },
    ShipRun {
        workspace: String,
        run: Option<crate::ship::run::ShipRun>,
    },
    NextShipStep {
        workspace: String,
        step: crate::ship::NextStep,
        /// The step in words for a person.
        text: String,
    },
    Schedules {
        schedules: crate::schedules::Schedules,
    },
    Schedule {
        schedule: crate::schedules::Schedule,
    },
    ScheduleRuns {
        schedule_id: i64,
        runs: Vec<crate::schedules::ScheduleRun>,
    },
    WorkspaceGitActionPrompt {
        workspace: String,
        action: WorkspaceGitAction,
        prompt: String,
        visible_input: String,
    },
    SpotlightStatus {
        workspace: String,
        active: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        status: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        started_at: Option<String>,
    },
    WorkspaceScriptPrompt {
        workspace: String,
        kind: String,
        prompt: String,
    },
    WorkspaceRunScripts {
        workspace: String,
        scripts: Vec<ArchcarRunScript>,
    },
    WorkspaceProcessStarted {
        workspace: String,
        process: ArchcarProcessSummary,
    },
    WorkspaceProcessStopped {
        workspace: String,
        process: ArchcarProcessSummary,
    },
    WorkspaceLifecycleRecovery {
        recovered: usize,
        reconciled_processes: usize,
    },
    ReviewComments {
        workspace: String,
        comments: Vec<ReviewComment>,
    },
    WorkflowRuns {
        workspace: String,
        summary: crate::github_actions::WorkflowRunSummary,
    },
    CheckFailure {
        workspace: String,
        failure: crate::check_failure::CheckFailure,
    },
    ChecksSummary {
        workspace: String,
        summary: ArchcarChecksSummary,
    },
    Settings {
        /// "global" or the repository name.
        scope: String,
        /// Effective settings serialized as pretty TOML.
        toml: String,
    },
    Achievements {
        summary: crate::achievements::AchievementsSummary,
    },
    LayoutPresets {
        presets: Vec<crate::layout_presets::LayoutPreset>,
    },
    LayoutPresetSaved {
        preset: crate::layout_presets::LayoutPreset,
    },
    RepositoryBranches {
        repository: String,
        branches: Vec<String>,
    },
    AgentProviders {
        providers: Vec<AgentProviderSummary>,
    },
    ProviderUsage {
        providers: Vec<crate::provider_usage::ProviderUsageReport>,
        /// Epoch seconds the snapshot was collected; older than now means it
        /// came from the daemon's short-lived cache.
        collected_at: i64,
    },
    PromptPacks {
        repository: String,
        packs: Vec<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        active: Option<String>,
    },
    SettingsSource {
        /// "global" or the repository name.
        scope: String,
        /// "global", "repository", or "local".
        layer: String,
        /// Raw editable source TOML for that one layer (empty if unset).
        toml: String,
    },
    SettingsSaved {
        scope: String,
        layer: String,
    },
    SetupReadiness {
        report: SetupReport,
    },
    ChatThreadCreated {
        thread: ArchcarChatThread,
    },
    WorkspaceImported {
        workspace: String,
        repository: String,
        branch: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        thread_id: Option<i64>,
        copied_messages: usize,
    },
    ChatThreadForked {
        thread: ArchcarChatThread,
        /// Workspace the fork landed in — the original's, or the new one.
        workspace: String,
        /// True when this request also created that workspace.
        created_workspace: bool,
        copied_messages: usize,
    },
    RepositoryAdded {
        name: String,
    },
    RepositoryRemoved {
        name: String,
    },
    WorkspaceCreated {
        name: String,
        /// Set when the base could not be refreshed from the remote and the
        /// workspace started from the last-fetched (possibly stale) copy.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        warning: Option<String>,
    },
    /// The workspace is recorded and still being made.
    WorkspaceStarted {
        name: String,
        /// The chat with the first message. `None` when there was no message,
        /// or it could not be recorded.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        thread_id: Option<i64>,
    },
    WorkspaceUpdated {
        name: String,
    },
    WorkspaceRemoved {
        name: String,
    },
    ReviewCommentAdded {
        comment: ReviewComment,
    },
    ProviderInteraction {
        interaction: ProviderInteractionRecord,
    },
    ProviderInteractions {
        interactions: Vec<ProviderInteractionRecord>,
    },
    PullRequestCreated {
        workspace: String,
        output: String,
    },
    /// Where the Archductor MCP server is registered, one entry per agent CLI.
    McpRegistration {
        clients: Vec<McpClientRegistration>,
    },
    ServiceStatus {
        status: ServiceStatus,
    },
    UpdateStatus {
        status: UpdateStatus,
    },
    KeepAwakeStatus {
        status: KeepAwakeStatus,
    },
    DiskCareStatus {
        status: DiskCareStatus,
    },
    DiskCarePlan {
        plan: DiskCarePlan,
    },
    /// The update is in place and the daemon restarts right after answering;
    /// the service manager (or the desktop app) starts the new binary.
    UpdateApplied {
        update: AppliedUpdate,
    },
    ServiceDoctorReport {
        report: ServiceDoctorReport,
    },
    TailscalePeers {
        peers: Vec<crate::archcar::tailscale::TailscalePeer>,
    },
    RemoteAccess {
        /// Address the daemon is currently listening on, when it has a remote
        /// listener.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        listen: Option<String>,
        token: String,
        token_path: String,
    },
    AccessTokens {
        tokens: Vec<AccessTokenSummary>,
    },
    AccessTokenCreated {
        summary: AccessTokenSummary,
        /// The token body, shown exactly once at creation.
        token: String,
    },
    AccessTokenRevoked {
        name: String,
    },
    OauthClients {
        clients: Vec<OauthClientSummary>,
    },
    OauthClientRemoved {
        client_name: String,
    },
    BackgroundTaskSaved {
        task: BackgroundTask,
    },
    BackgroundTasks {
        tasks: Vec<BackgroundTask>,
    },
    ChatStops {
        stops: Vec<crate::turn_stop::ChatStop>,
    },
    AlwaysContinue {
        enabled: bool,
    },
    ChatUsage {
        usage: crate::chat_usage::ChatUsage,
    },
    UsageSummary {
        summary: crate::usage_summary::UsageSummary,
    },
    PullRequestDraft {
        workspace: String,
        title: String,
        body: String,
    },
    Tasks {
        workspace: String,
        tasks: Vec<Task>,
    },
    Attention {
        queue: crate::attention::AttentionQueue,
    },
    Archductors {
        archductors: Vec<crate::archductors::Archductor>,
    },
    Archductor {
        archductor: crate::archductors::Archductor,
    },
    ArchductorActions {
        id: i64,
        actions: Vec<crate::archductor_actions::ArchductorAction>,
    },
    TaskSaved {
        task: Task,
    },
    TaskDeleted {
        task_id: i64,
    },
    Summaries {
        workspace: String,
        summaries: Vec<Summary>,
    },
    SummarySaved {
        summary: Summary,
    },
    SummaryDeleted {
        summary_id: i64,
    },
    SummaryDraft {
        workspace: String,
        body_markdown: String,
    },
    SummaryRefreshed {
        workspace: String,
        result: SummaryRefreshResult,
    },
    ContextBriefing {
        briefing: ContextBriefing,
    },
    TasksSynced {
        result: TaskSyncResult,
    },
    ContextAttachments {
        workspace: String,
        attachments: Vec<ContextAttachment>,
    },
    ContextAttachmentAdded {
        attachment: ContextAttachment,
    },
    ContextAttachmentRemoved {
        attachment_id: i64,
    },
    SessionContributions {
        workspace: String,
        contributions: Vec<SessionContribution>,
    },
    SessionOverlaps {
        workspace: String,
        overlaps: Vec<SessionOverlap>,
    },
    SessionRuns {
        workspace: String,
        session_id: i64,
        runs: Vec<SessionRunRecord>,
    },
    DiffContributionSaved {
        contribution: DiffContribution,
    },
    DiffContributions {
        workspace: String,
        contributions: Vec<DiffContribution>,
    },
    Error {
        message: String,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SessionHarnessCapabilities {
    pub contract_version: u16,
    /// Derived from `extended`; `full`, `partial`, or `basic`.
    pub tier: String,
    /// The core baseline this provider meets. Every managed provider reports
    /// the same list — it is the floor, not a differentiator.
    pub required: Vec<String>,
    /// Where providers actually differ. One entry per extended feature, each
    /// with its support mode and, when unsupported, the reason.
    pub extended: Vec<SessionCapabilitySupport>,
    pub optional: Vec<SessionCapabilitySupport>,
    pub observed_native: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SessionCapabilitySupport {
    pub name: String,
    pub mode: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// One agent as the registry sees it. `managed` distinguishes an agent the
/// daemon drives with a structured transport from one that merely runs in a
/// PTY; `tier` says how complete that driving is.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AgentProviderSummary {
    pub provider_key: String,
    pub display_name: String,
    pub default_command: String,
    /// Offered as a chat provider in pickers.
    pub launchable: bool,
    /// Driven through a managed harness rather than a bare PTY.
    pub managed: bool,
    /// `full`, `partial`, `basic`, or `none` when unmanaged.
    pub tier: String,
    pub auth_guidance: String,
}

pub fn agent_provider_summaries() -> Vec<AgentProviderSummary> {
    crate::agent_tools::agent_tools()
        .map(|tool| {
            let kind = crate::session_kind::SessionKind::new(tool.provider_key);
            let managed = crate::archcar::harness::managed_harness_for_kind(kind);
            AgentProviderSummary {
                provider_key: tool.provider_key.to_owned(),
                display_name: tool.display_name.to_owned(),
                default_command: tool.default_command.to_owned(),
                launchable: tool.chat_launchable
                    && tool.launch_owner != crate::agent_tools::LaunchOwner::NotSupported,
                managed: managed.is_some(),
                tier: managed
                    .map(|harness| harness.descriptor().tier().as_str().to_owned())
                    .unwrap_or_else(|| "none".to_owned()),
                auth_guidance: tool.auth_guidance.to_owned(),
            }
        })
        .collect()
}

pub fn session_harness_capabilities_for_descriptor(
    descriptor: &HarnessDescriptor,
    observed_native: Vec<String>,
) -> SessionHarnessCapabilities {
    SessionHarnessCapabilities {
        contract_version: descriptor.contract_version,
        tier: descriptor.tier().as_str().to_owned(),
        required: descriptor
            .core_features
            .iter()
            .map(|feature| feature.as_str().to_owned())
            .collect(),
        extended: descriptor
            .extended_features
            .iter()
            .map(|(feature, support)| SessionCapabilitySupport {
                name: feature.as_str().to_owned(),
                mode: support.as_str().to_owned(),
                reason: support.reason().map(str::to_owned),
            })
            .collect(),
        optional: descriptor
            .optional_capabilities
            .iter()
            .map(|(capability, support)| SessionCapabilitySupport {
                name: capability.as_str().to_owned(),
                mode: support.as_str().to_owned(),
                reason: support.reason().map(str::to_owned),
            })
            .collect(),
        observed_native,
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ArchcarMessage {
    pub id: i64,
    pub role: String,
    pub content: String,
    pub source: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inline_event: Option<CodexInlineEvent>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_usage: Option<CodexContextUsage>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct QueuedArchcarInput {
    pub id: i64,
    pub thread_id: i64,
    pub input: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub visible_input: Option<String>,
    pub kind: ArchcarInputKind,
    pub session_kind: SessionKind,
    pub created_at: String,
    pub updated_at: String,
    /// Set while a person edits the message, which keeps it and everything
    /// behind it in the queue: when that ends by itself, in epoch seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub editing_until: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ArchcarChatSnapshot {
    pub thread_id: i64,
    pub messages: Vec<ChatMessageRecord>,
    pub events: Vec<ChatEventRecord>,
    pub provider_events: Vec<ProviderEventRecord>,
    pub queued_inputs: Vec<QueuedArchcarInput>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub live_session: Option<ArchcarChatLiveSession>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approval_mode: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ArchcarChatLiveSession {
    pub session_id: i64,
    pub status: String,
    pub runtime_state: AgentSessionState,
    pub ready: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub capabilities: Option<SessionHarnessCapabilities>,
}

/// Flat workspace row for the desktop sidebar (compact projection of
/// `WorkspaceStatusLine`). Heavy nested records (full PR, push state) are
/// reduced to the scalar fields the UI actually renders.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ArchcarWorkspaceSummary {
    pub id: i64,
    pub name: String,
    pub repository_name: String,
    pub path: String,
    pub branch: String,
    pub base_ref: String,
    pub status: String,
    pub open_todos: usize,
    #[serde(default)]
    pub open_tasks: usize,
    #[serde(default)]
    pub blocked_tasks: usize,
    pub active_sessions: usize,
    /// An agent here is blocked on a question or permission prompt. Distinct
    /// from `active_sessions`: a blocked agent is still "active" but is burning
    /// wall-clock waiting for a human, and looks identical to a working one
    /// unless it is called out.
    #[serde(default)]
    pub awaiting_input: bool,
    /// What that agent asked for. The one that has waited longest, when
    /// several do.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub waiting: Option<ArchcarWaiting>,
    pub run_running: bool,
    /// Set while the workspace is not ready for its first message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preparing: Option<WorkspacePreparing>,
    pub changed_files: usize,
    pub diff_additions: usize,
    pub diff_deletions: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pull_request_number: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pull_request_state: Option<String>,
    /// GitHub CI rollup at the last PR sync ("passing" | "failing" | "pending").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pull_request_checks: Option<String>,
    /// Per-outcome split of that rollup, for "X/Y passed, Z running".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pull_request_check_counts: Option<crate::github_pr::PullRequestCheckCounts>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pull_request_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch_ahead: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch_behind: Option<usize>,
    pub updated_at: String,
}

/// An agent's unanswered ask: which chat, and what sort of answer it needs.
///
/// Never the words of it. A workspace list goes to clients that may not read
/// chats (see `docs/access-levels.md`); one that may reads the ask itself
/// with `ListProviderInteractions`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArchcarWaiting {
    pub thread_id: i64,
    pub kind: ProviderInteractionKind,
}

/// How long one finished turn took, and what is known about it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArchcarTurnTiming {
    /// Where in the timeline the turn ended: its rows have a `timeline_seq`
    /// at or below this.
    pub ended_seq: i64,
    pub duration_ms: u64,
    /// When it ended, in milliseconds since 1970. A service that predates
    /// this does not say, and nothing does for a turn that `duration_ms`
    /// leaves a part of out: the two would not say when it began.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended_at_ms: Option<i64>,
    /// The model that wrote its last answer, by the agent's own name for it
    /// and leaving sub-agents aside. Absent when the agent did not say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
}

/// Render-ready projected timeline item (flat projection of
/// provider_projection::ProviderProjectionItem). The heavy projection/dedup
/// logic stays in core so both surfaces render the same conversation.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ArchcarProjectionItem {
    pub id: String,
    pub sequence: u64,
    /// Snake-case render class (user_chat, assistant_chat, reasoning_card, …).
    pub render_class: String,
    /// Role/category label ("user", "assistant", "reasoning", "command", …).
    pub role_label: String,
    pub title: String,
    pub body: String,
    pub status: String,
    pub stream_state: String,
    /// Position on the shared `chat_timeline_seq` counter, when the item has
    /// one. This is the handle the app forks a chat at: the timeline is
    /// projected from provider events, so it never sees a `chat_messages.id`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeline_seq: Option<i64>,
    /// Id of the item this one belongs under: a subagent's messages and tool
    /// calls name the Agent card that spawned them. Absent for top-level rows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_id: Option<String>,
    /// A `background_card` for a subagent rather than a shell command. While
    /// one runs, the chat is still working even though the main agent is
    /// idle. Omitted when false.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub background_agent: bool,
    /// Images the card holds, described rather than inlined; fetch the bytes
    /// with `GetChatImage`. Omitted when there are none, so a daemon that
    /// predates it stays wire-compatible.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub images: Vec<ArchcarProjectionImage>,
    /// Who wrote a `user_chat` row when it was not the person:
    /// [`ORIGIN_ARCHDUCTOR_WATCH`]. Absent for what the person sent, and for
    /// every row stored before this was recorded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<String>,
    /// A message sent into a running turn that the agent has not taken in
    /// yet. Only said of an agent that reports when it does (Claude), and
    /// only while its session lives. Omitted when false.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unread: bool,
    /// How a command ended, when the agent said. Absent otherwise, and from
    /// a daemon that predates it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i32>,
    /// The background work this card stands for: a command, or a sub-agent
    /// when `background_agent` is set. It is still going while the card's
    /// status is `running` and its `session_id` is the chat's live session.
    /// Omitted for every other card, and for work the agent gave no id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background_task: Option<ArchcarBackgroundTask>,
}

/// Work an agent left running behind its turn.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ArchcarBackgroundTask {
    /// What `StopBackgroundTask` takes.
    pub id: String,
    /// When it started, in milliseconds since 1970 on the daemon's clock.
    pub started_at_ms: u64,
    /// The session whose agent runs it. It ends with that agent, which often
    /// dies without a word about it, so it is still going only while this is
    /// the chat's live session. Absent when that is not known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<i64>,
}

/// [`ArchcarProjectionItem::origin`] of an Archductor's watch update.
pub const ORIGIN_ARCHDUCTOR_WATCH: &str = "archductor_watch";

/// An image a timeline card carries: what it is, not its bytes.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ArchcarProjectionImage {
    /// MIME type the provider declared, e.g. `image/png`.
    pub media_type: String,
    /// Decoded size in bytes.
    pub bytes: usize,
}

/// One workspace timeline event (creation, branch change, session lifecycle,
/// PR/check action, commit, archive, …) for the Timeline surface.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ArchcarTimelineEvent {
    pub id: i64,
    pub kind: String,
    pub summary: String,
    pub created_at: String,
}

/// A directory linked from another workspace into this one.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ArchcarLinkedDirectory {
    pub target_workspace: String,
    pub link_path: String,
    pub created_at: String,
}

/// A sibling workspace that conflicts with this one, plus the overlapping files.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ArchcarWorkspaceConflict {
    pub workspace: String,
    pub files: Vec<String>,
}

/// One configured check command (key/label/command) a workspace can run.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ArchcarConfiguredCheck {
    pub key: String,
    pub label: String,
    pub command: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ArchcarRunScript {
    pub id: String,
    pub command: String,
    pub available_in: Vec<String>,
    pub default: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    pub runnable_here: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unavailable_reason: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ArchcarProcessSummary {
    pub id: i64,
    pub kind: String,
    pub pid: u32,
    pub status: String,
    pub log_path: String,
}

/// Flat DB-only checks summary (compact projection of ChecksSummary; the
/// network `gh pr checks` portion is not included).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ArchcarChecksSummary {
    pub workspace: String,
    pub changed_files: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run_status: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub check_status: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub check_exit_code: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_status: Option<String>,
    pub active_sessions: usize,
    pub open_todos: usize,
    pub total_todos: usize,
    pub open_review_comments: usize,
    pub source_branch_ahead: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch_ahead: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch_behind: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pull_request_number: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pull_request_state: Option<String>,
    /// GitHub CI rollup at the last PR sync ("passing" | "failing" | "pending").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pull_request_checks: Option<String>,
    /// Per-outcome split of that rollup, for "X/Y passed, Z running".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pull_request_check_counts: Option<crate::github_pr::PullRequestCheckCounts>,
    pub conflicting_workspaces: usize,
}

/// Chat thread row for a workspace's chat-tab strip.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ArchcarChatThread {
    pub id: i64,
    pub provider: String,
    pub title: String,
    pub status: String,
    /// Explicit model the session was launched with, when recorded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort_mode: Option<String>,
    #[serde(default)]
    pub fast_mode: bool,
    pub updated_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub archived_at: Option<String>,
}

/// The workspace to create when forking a chat out of its current one.
///
/// `base_ref` defaults to the source workspace's own branch rather than the
/// repository default: forking a conversation means continuing that work, and
/// starting from `main` would throw away the code the conversation is about.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ForkWorkspaceRequest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_ref: Option<String>,
}

/// Past chat offered as an attachable transcript on the new-chat screen.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ArchcarChatTranscriptSummary {
    pub thread_id: i64,
    pub title: String,
    pub provider: String,
    /// Number of user + agent messages the transcript would carry.
    pub message_count: usize,
    pub updated_at: String,
}

/// One line of a chat transcript: `user` or `agent`, never a tool call.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ArchcarChatTranscriptMessage {
    pub role: String,
    pub content: String,
    pub created_at: String,
}

/// Plan markdown file under the workspace's `.context/plans/`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ArchcarContextPlan {
    pub name: String,
    pub path: String,
    pub title: String,
}

/// Repository row for the desktop sidebar projects list.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ArchcarRepositorySummary {
    pub id: i64,
    pub name: String,
    pub root_path: String,
    pub default_branch: String,
    pub remote_name: String,
    /// URL that remote points at. The only field of a repository that means
    /// anything on a different machine, so it is what a cross-daemon import
    /// matches on. Absent when the repository has no remote configured.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote_url: Option<String>,
    /// `owner/name` when that remote is on GitHub, worked out on the
    /// service's machine: `remote_url` may use an `ssh` host nickname that
    /// means nothing elsewhere. Absent otherwise, and from older services.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub github_repository: Option<String>,
    pub active_workspaces: usize,
    pub total_workspaces: usize,
}

pub fn archcar_request_summary(request: &ArchcarRequest) -> String {
    match request {
        ArchcarRequest::EnsureWorkspaceDefaultSession {
            workspace, kind, ..
        } => {
            format!(
                "ensure_workspace_default_session workspace={workspace} kind={}",
                session_kind_label(*kind)
            )
        }
        ArchcarRequest::EnsureChatThreadSession {
            workspace,
            thread_id,
            kind,
            ..
        } => {
            format!(
                "ensure_chat_thread_session workspace={workspace} thread_id={thread_id} kind={}",
                session_kind_label(*kind)
            )
        }
        ArchcarRequest::SpawnSession {
            workspace, kind, ..
        } => {
            format!(
                "spawn_session workspace={workspace} kind={}",
                session_kind_label(*kind)
            )
        }
        ArchcarRequest::SendInput {
            session_id,
            input,
            visible_input: _,
            kind,
            delivery,
        } => format!(
            "send_input session_id={session_id} kind={} delivery={} chars={}",
            input_kind_label(kind),
            delivery.as_str(),
            input.chars().count()
        ),
        ArchcarRequest::InterruptTurn { session_id } => {
            format!("interrupt_turn session_id={session_id}")
        }
        ArchcarRequest::StopBackgroundTask { thread_id, task_id } => {
            format!("stop_background_task thread_id={thread_id} task_id={task_id}")
        }
        ArchcarRequest::SetSessionModel { session_id, model } => format!(
            "set_session_model session_id={session_id} model={}",
            if model
                .as_deref()
                .is_some_and(|value| !value.trim().is_empty())
            {
                "set"
            } else {
                "default"
            }
        ),
        ArchcarRequest::SetSessionEffort { session_id, effort } => format!(
            "set_session_effort session_id={session_id} effort={}",
            effort.as_deref().unwrap_or("default")
        ),
        ArchcarRequest::SetSessionFastMode {
            session_id,
            fast_mode,
        } => format!("set_session_fast_mode session_id={session_id} fast={fast_mode}"),
        ArchcarRequest::SetSessionPermissionMode { session_id, mode } => {
            format!("set_session_permission_mode session_id={session_id} mode={mode}")
        }
        ArchcarRequest::ResizeSession {
            session_id,
            rows,
            cols,
        } => format!("resize_session session_id={session_id} rows={rows} cols={cols}"),
        ArchcarRequest::GetSessionStatus { session_id } => {
            format!("get_session_status session_id={session_id}")
        }
        ArchcarRequest::GetSessionScreen { session_id } => {
            format!("get_session_screen session_id={session_id}")
        }
        ArchcarRequest::GetSessionMessages { thread_id } => {
            format!("get_session_messages thread_id={thread_id}")
        }
        ArchcarRequest::GetChatSnapshot {
            thread_id,
            include_provider_events,
        } => {
            format!(
                "get_chat_snapshot thread_id={thread_id} include_provider_events={}",
                include_provider_events.unwrap_or(true)
            )
        }
        ArchcarRequest::QueueChatInput {
            thread_id,
            input,
            kind,
            session_kind,
            ..
        } => format!(
            "queue_chat_input thread_id={thread_id} kind={} session_kind={} chars={}",
            input_kind_label(kind),
            session_kind_label(*session_kind),
            input.chars().count()
        ),
        ArchcarRequest::ListQueuedChatInputs { thread_id } => {
            format!("list_queued_chat_inputs thread_id={thread_id}")
        }
        ArchcarRequest::RemoveQueuedChatInput { queue_id } => {
            format!("remove_queued_chat_input queue_id={queue_id}")
        }
        ArchcarRequest::EditQueuedChatInput { queue_id, editing } => {
            format!("edit_queued_chat_input queue_id={queue_id} editing={editing}")
        }
        ArchcarRequest::SaveQueuedChatInput {
            queue_id, input, ..
        } => format!(
            "save_queued_chat_input queue_id={queue_id} chars={}",
            input.chars().count()
        ),
        ArchcarRequest::SetChatPlanMode {
            thread_id,
            plan_mode,
        } => format!("set_chat_plan_mode thread_id={thread_id} plan_mode={plan_mode}"),
        ArchcarRequest::SetChatApprovalMode { thread_id, mode } => {
            format!("set_chat_approval_mode thread_id={thread_id} mode={mode}")
        }
        ArchcarRequest::GetChatPlan { thread_id } => {
            format!("get_chat_plan thread_id={thread_id}")
        }
        ArchcarRequest::MoveQueuedChatInput { queue_id, up } => {
            format!("move_queued_chat_input queue_id={queue_id} up={up}")
        }
        ArchcarRequest::SaveChatPaste { thread_id, text } => {
            format!("save_chat_paste thread_id={thread_id} chars={}", text.chars().count())
        }
        ArchcarRequest::SaveChatAttachment {
            thread_id,
            label,
            kind,
            data_base64,
        } => format!(
            "save_chat_attachment thread_id={thread_id} kind={kind} label={label} bytes_base64={}",
            data_base64.len()
        ),
        ArchcarRequest::KillSession { session_id } => {
            format!("kill_session session_id={session_id}")
        }
        ArchcarRequest::GetInventorySnapshot => "get_inventory_snapshot".to_owned(),
        ArchcarRequest::ListWorkspaces => "list_workspaces".to_owned(),
        ArchcarRequest::ListRepositories => "list_repositories".to_owned(),
        ArchcarRequest::ListSkills => "list_skills".to_owned(),
        ArchcarRequest::ListSkillCatalog => "list_skill_catalog".to_owned(),
        ArchcarRequest::ListWorkflowRuns { workspace } => {
            format!("list_workflow_runs workspace={workspace}")
        }
        ArchcarRequest::GetCheckFailure { workspace, job } => {
            format!("get_check_failure workspace={workspace} run={}", job.run)
        }
        ArchcarRequest::RerunCheck { workspace, job } => {
            format!("rerun_check workspace={workspace} run={}", job.run)
        }
        ArchcarRequest::InstallCatalogSkill { name, .. } => {
            format!("install_catalog_skill name={name}")
        }
        ArchcarRequest::GetSyncPlan { .. } => "get_sync_plan".to_owned(),
        ArchcarRequest::ApplySync { .. } => "apply_sync".to_owned(),
        ArchcarRequest::ListChatThreads { workspace } => {
            format!("list_chat_threads workspace={workspace}")
        }
        ArchcarRequest::ListClosedChatThreads { workspace } => {
            format!("list_closed_chat_threads workspace={workspace}")
        }
        ArchcarRequest::GetChatProjection { thread_id, limit } => match limit {
            Some(limit) => format!("get_chat_projection thread_id={thread_id} limit={limit}"),
            None => format!("get_chat_projection thread_id={thread_id}"),
        },
        ArchcarRequest::GetChatImage {
            thread_id,
            item_id,
            index,
        } => format!("get_chat_image thread_id={thread_id} item_id={item_id} index={index}"),
        ArchcarRequest::ListChatTranscripts { workspace, limit } => format!(
            "list_chat_transcripts workspace={workspace} limit={}",
            limit
                .map(|value| value.to_string())
                .unwrap_or_else(|| "default".to_owned())
        ),
        ArchcarRequest::GetChatTranscript { thread_id } => {
            format!("get_chat_transcript thread_id={thread_id}")
        }
        ArchcarRequest::ListContextPlans { workspace } => {
            format!("list_context_plans workspace={workspace}")
        }
        ArchcarRequest::ListWorkspaceFiles { workspace } => {
            format!("list_workspace_files workspace={workspace}")
        }
        // Summaries reach the log, and people search for secrets.
        ArchcarRequest::SearchWorkspaceText {
            workspace, query, ..
        } => format!(
            "search_workspace_text workspace={workspace} chars={}",
            query.text.chars().count()
        ),
        ArchcarRequest::ReadWorkspaceFile { workspace, path } => {
            format!("read_workspace_file workspace={workspace} path={path}")
        }
        ArchcarRequest::WriteWorkspaceFile {
            workspace,
            path,
            content,
        } => format!(
            "write_workspace_file workspace={workspace} path={path} bytes={}",
            content.len()
        ),
        ArchcarRequest::GetWorkspaceChanges { workspace, scope } => {
            format!("get_workspace_changes workspace={workspace} scope={}", scope.label())
        }
        ArchcarRequest::SetFileViewed {
            workspace,
            path,
            viewed,
        } => format!("set_file_viewed workspace={workspace} path={path} viewed={viewed}"),
        ArchcarRequest::GetWorkspaceDiff { workspace, path, scope, .. } => format!(
            "get_workspace_diff workspace={workspace} path={} scope={}",
            path.as_deref().unwrap_or("*"),
            scope.label()
        ),
        ArchcarRequest::ListTodos { workspace } => format!("list_todos workspace={workspace}"),
        ArchcarRequest::AddTodo { workspace, text } => {
            format!("add_todo workspace={workspace} chars={}", text.chars().count())
        }
        ArchcarRequest::ListCheckpoints { workspace } => {
            format!("list_checkpoints workspace={workspace}")
        }
        ArchcarRequest::CreateCheckpoint { workspace, message } => {
            format!("create_checkpoint workspace={workspace} chars={}", message.chars().count())
        }
        ArchcarRequest::CompareCheckpoint { workspace, checkpoint_id } => {
            format!("compare_checkpoint workspace={workspace} checkpoint_id={checkpoint_id}")
        }
        ArchcarRequest::RestoreCheckpoint { workspace, checkpoint_id } => {
            format!("restore_checkpoint workspace={workspace} checkpoint_id={checkpoint_id}")
        }
        ArchcarRequest::GetWorkspaceProcesses { workspace } => {
            format!("get_workspace_processes workspace={workspace}")
        }
        ArchcarRequest::ListWorkspaceTimeline { workspace } => {
            format!("list_workspace_timeline workspace={workspace}")
        }
        ArchcarRequest::ListWorkspaceConflicts { workspace } => {
            format!("list_workspace_conflicts workspace={workspace}")
        }
        ArchcarRequest::ListLinkedDirectories { workspace } => {
            format!("list_linked_directories workspace={workspace}")
        }
        ArchcarRequest::GetRecentCommits { workspace, limit } => format!(
            "get_recent_commits workspace={workspace} limit={}",
            limit.map(|n| n.to_string()).unwrap_or_else(|| "<default>".to_owned())
        ),
        ArchcarRequest::GetCommitMessageDraft { workspace } => {
            format!("get_commit_message_draft workspace={workspace}")
        }
        ArchcarRequest::GetCommitDiff { workspace, commit, path } => format!(
            "get_commit_diff workspace={workspace} commit={commit} path={}",
            path.as_deref().unwrap_or("*")
        ),
        ArchcarRequest::RunWorkspaceScript { workspace } => {
            format!("run_workspace_script workspace={workspace}")
        }
        ArchcarRequest::StopWorkspaceScript { workspace } => {
            format!("stop_workspace_script workspace={workspace}")
        }
        ArchcarRequest::GetRunLog { workspace } => {
            format!("get_run_log workspace={workspace}")
        }
        ArchcarRequest::ListWorkspaceChecks { workspace } => {
            format!("list_workspace_checks workspace={workspace}")
        }
        ArchcarRequest::RunWorkspaceCheck { workspace, key } => {
            format!("run_workspace_check workspace={workspace} key={key}")
        }
        ArchcarRequest::GetCheckLog { workspace } => {
            format!("get_check_log workspace={workspace}")
        }
        ArchcarRequest::GetPullRequestReadiness { workspace } => {
            format!("get_pull_request_readiness workspace={workspace}")
        }
        ArchcarRequest::StartShipping {
            workspace,
            thread_id,
            without_review_bot,
            ..
        } => format!(
            "start_shipping workspace={workspace} thread_id={thread_id:?} \
             without_review_bot={without_review_bot}"
        ),
        ArchcarRequest::TakeShipStep { workspace, step } => {
            format!("take_ship_step workspace={workspace} step={step:?}")
        }
        ArchcarRequest::StopShipping { workspace } => {
            format!("stop_shipping workspace={workspace}")
        }
        ArchcarRequest::GetShipRun { workspace } => {
            format!("get_ship_run workspace={workspace}")
        }
        ArchcarRequest::GetNextShipStep { workspace } => {
            format!("get_next_ship_step workspace={workspace}")
        }
        ArchcarRequest::ListSchedules => "list_schedules".to_owned(),
        ArchcarRequest::GetScheduleRuns { schedule_id, limit } => {
            format!("get_schedule_runs schedule_id={schedule_id} limit={limit}")
        }
        ArchcarRequest::CreateSchedule { spec } => {
            format!("create_schedule when={:?}", spec.when)
        }
        ArchcarRequest::EditSchedule { schedule_id, spec } => {
            format!("edit_schedule schedule_id={schedule_id} when={:?}", spec.when)
        }
        ArchcarRequest::DeleteSchedule { schedule_id } => {
            format!("delete_schedule schedule_id={schedule_id}")
        }
        ArchcarRequest::RunScheduleNow { schedule_id } => {
            format!("run_schedule_now schedule_id={schedule_id}")
        }
        ArchcarRequest::SetSchedulePaused {
            schedule_id,
            paused,
        } => format!("set_schedule_paused schedule_id={schedule_id:?} paused={paused}"),
        ArchcarRequest::GetWorkspaceGitActionPrompt {
            workspace,
            action,
            thread_id,
        } => format!(
            "get_workspace_git_action_prompt workspace={workspace} action={action:?} thread={thread_id:?}"
        ),
        ArchcarRequest::GetSpotlightStatus { workspace } => {
            format!("get_spotlight_status workspace={workspace}")
        }
        ArchcarRequest::StartSpotlight { workspace } => {
            format!("start_spotlight workspace={workspace}")
        }
        ArchcarRequest::StopSpotlight { workspace } => {
            format!("stop_spotlight workspace={workspace}")
        }
        ArchcarRequest::CommitWorkspaceChanges {
            workspace,
            message,
            stage_all,
        } => format!(
            "commit_workspace_changes workspace={workspace} stage_all={stage_all} bytes={}",
            message.len()
        ),
        ArchcarRequest::GetWorkspaceScriptPrompt { workspace, kind } => {
            format!("get_workspace_script_prompt workspace={workspace} kind={kind}")
        }
        ArchcarRequest::GetWorkspaceRunScripts { workspace } => {
            format!("get_workspace_run_scripts workspace={workspace}")
        }
        ArchcarRequest::StartWorkspaceSetup { workspace } => {
            format!("start_workspace_setup workspace={workspace}")
        }
        ArchcarRequest::StartWorkspaceRun { workspace } => {
            format!("start_workspace_run workspace={workspace}")
        }
        ArchcarRequest::StopWorkspaceRun { workspace } => {
            format!("stop_workspace_run workspace={workspace}")
        }
        ArchcarRequest::RecoverWorkspaceLifecycleJobs => {
            "recover_workspace_lifecycle_jobs".to_owned()
        }
        ArchcarRequest::ListReviewComments { workspace, .. } => {
            format!("list_review_comments workspace={workspace}")
        }
        ArchcarRequest::GetChecksSummary { workspace } => {
            format!("get_checks_summary workspace={workspace}")
        }
        ArchcarRequest::GetSettings { repository } => {
            format!("get_settings repository={}", repository.as_deref().unwrap_or("<global>"))
        }
        ArchcarRequest::GetAchievements => "get_achievements".to_owned(),
        ArchcarRequest::ListLayoutPresets => "list_layout_presets".to_owned(),
        ArchcarRequest::SaveLayoutPreset { preset } => {
            format!("save_layout_preset id={}", preset.id)
        }
        ArchcarRequest::DeleteLayoutPreset { id } => {
            format!("delete_layout_preset id={id}")
        }
        ArchcarRequest::SetProjectDefaultPreset {
            repository,
            preset_id,
        } => format!("set_project_default_preset repository={repository} id={preset_id}"),
        ArchcarRequest::ListRepositoryBranches { repository } => {
            format!("list_repository_branches repository={repository}")
        }
        ArchcarRequest::ListAgentProviders => "list_agent_providers".to_owned(),
        ArchcarRequest::GetProviderUsage { .. } => "get_provider_usage".to_owned(),
        ArchcarRequest::ListPromptPacks { repository } => {
            format!("list_prompt_packs repository={repository}")
        }
        ArchcarRequest::SetActivePromptPack { repository, pack } => {
            format!("set_active_prompt_pack repository={repository} pack={pack}")
        }
        ArchcarRequest::GetSettingsSource { repository, layer } => format!(
            "get_settings_source repository={} layer={}",
            repository.as_deref().unwrap_or("<global>"),
            layer.as_deref().unwrap_or("<default>")
        ),
        ArchcarRequest::SaveSettings {
            repository,
            layer,
            toml,
        } => format!(
            "save_settings repository={} layer={} bytes={}",
            repository.as_deref().unwrap_or("<global>"),
            layer.as_deref().unwrap_or("<default>"),
            toml.len()
        ),
        ArchcarRequest::GetSetupReadiness { recheck } => {
            format!("get_setup_readiness recheck={recheck}")
        }
        ArchcarRequest::CreateChatThread { workspace, provider, .. } => {
            format!("create_chat_thread workspace={workspace} provider={provider}")
        }
        ArchcarRequest::SeedChatThread {
            workspace,
            transcript,
            ..
        } => format!(
            "seed_chat_thread workspace={workspace} messages={}",
            transcript.len()
        ),
        ArchcarRequest::ForkChatThread {
            thread_id,
            through_message_id,
            new_workspace,
            ..
        } => format!(
            "fork_chat_thread thread_id={thread_id} through={} target={}",
            through_message_id
                .map(|id| id.to_string())
                .unwrap_or_else(|| "all".to_owned()),
            if new_workspace.is_some() {
                "new_workspace"
            } else {
                "same_workspace"
            }
        ),
        ArchcarRequest::CloseChatThread { thread_id } => {
            format!("close_chat_thread thread_id={thread_id}")
        }
        ArchcarRequest::ReopenChatThread { thread_id } => {
            format!("reopen_chat_thread thread_id={thread_id}")
        }
        ArchcarRequest::AddRepository { path, name, .. } => format!(
            "add_repository path={path} name={}",
            name.as_deref().unwrap_or("<derived>")
        ),
        ArchcarRequest::ImportWorkspaceFromRemote {
            repository_url,
            branch,
            transcript,
            ..
        } => format!(
            "import_workspace_from_remote url={repository_url} branch={branch} messages={}",
            transcript.len()
        ),
        ArchcarRequest::CloneRepository { url, dest, .. } => {
            format!("clone_repository url={url} dest={dest}")
        }
        ArchcarRequest::RemoveRepository { repository } => {
            format!("remove_repository repository={repository}")
        }
        // The message is a person's text and stays out of the log.
        ArchcarRequest::StartWorkspace {
            repository,
            name,
            branch,
            base_ref,
            first_message,
            request_id: _,
        } => format!(
            "start_workspace repository={repository} name={name} branch={branch} base={} message={}",
            base_ref.as_deref().unwrap_or("default"),
            first_message.is_some()
        ),
        ArchcarRequest::CreateWorkspace {
            repository,
            name,
            branch,
            base_ref,
        } => format!(
            "create_workspace repository={repository} name={name} branch={branch} base={}",
            base_ref.as_deref().unwrap_or("<default>")
        ),
        ArchcarRequest::CreateWorkspaceFromPrompt {
            repository, name, ..
        } => format!(
            "create_workspace_from_prompt repository={repository} name={}",
            name.as_deref().unwrap_or("<derived>")
        ),
        ArchcarRequest::CreateWorkspaceFromIssue {
            repository,
            issue_number,
            ..
        } => format!("create_workspace_from_issue repository={repository} issue={issue_number}"),
        ArchcarRequest::CreateWorkspaceFromPullRequest {
            repository,
            pr_number,
            ..
        } => format!("create_workspace_from_pull_request repository={repository} pr={pr_number}"),
        ArchcarRequest::CreateWorkspaceFromLinear {
            repository,
            issue_id,
            name,
            ..
        } => format!(
            "create_workspace_from_linear repository={repository} issue_id={issue_id} name={}",
            name.as_deref().unwrap_or("<derived>")
        ),
        ArchcarRequest::ArchiveWorkspace {
            workspace,
            remove_worktree,
        } => format!("archive_workspace workspace={workspace} remove_worktree={remove_worktree}"),
        ArchcarRequest::RestoreWorkspace { workspace } => {
            format!("restore_workspace workspace={workspace}")
        }
        ArchcarRequest::RenameWorkspace {
            workspace,
            new_name,
        } => format!("rename_workspace workspace={workspace} new_name={new_name}"),
        ArchcarRequest::ApplyAgentContext {
            workspace,
            thread_id,
            workspace_name,
            branch_name,
            chat_title,
            summary,
            chat_summary,
        } => format!(
            "apply_agent_context workspace={workspace} thread_id={} name={} branch={} title={} summary_chars={} chat_summary_chars={}",
            thread_id.map(|id| id.to_string()).unwrap_or_else(|| "-".to_owned()),
            workspace_name.as_deref().unwrap_or("-"),
            branch_name.as_deref().unwrap_or("-"),
            chat_title.as_deref().unwrap_or("-"),
            summary.as_deref().map(str::len).unwrap_or_default(),
            chat_summary.as_deref().map(str::len).unwrap_or_default(),
        ),
        ArchcarRequest::DuplicateWorkspace {
            workspace,
            new_name,
            ..
        } => format!("duplicate_workspace workspace={workspace} new_name={new_name}"),
        ArchcarRequest::DeleteWorkspace {
            workspace,
            remove_worktree,
            delete_branch,
        } => format!(
            "delete_workspace workspace={workspace} remove_worktree={remove_worktree} delete_branch={delete_branch}"
        ),
        ArchcarRequest::CreateBranch { workspace, branch } => {
            format!("create_branch workspace={workspace} branch={branch}")
        }
        ArchcarRequest::CheckoutBranch { workspace, branch } => {
            format!("checkout_branch workspace={workspace} branch={branch}")
        }
        ArchcarRequest::RenameWorkspaceBranch {
            workspace,
            new_branch,
        } => format!("rename_workspace_branch workspace={workspace} new_branch={new_branch}"),
        ArchcarRequest::ContinueOnNewBranch { workspace, branch } => format!(
            "continue_on_new_branch workspace={workspace} branch={}",
            branch.as_deref().unwrap_or("-")
        ),
        ArchcarRequest::DeleteBranch { workspace, branch } => {
            format!("delete_branch workspace={workspace} branch={branch}")
        }
        ArchcarRequest::PushBranch { workspace, force } => {
            format!("push_branch workspace={workspace} force={force}")
        }
        ArchcarRequest::RefreshPullRequest { workspace } => {
            format!("refresh_pull_request workspace={workspace}")
        }
        ArchcarRequest::ResolveReviewThread {
            workspace,
            thread_id,
            resolved,
        } => format!(
            "resolve_review_thread workspace={workspace} thread_id={thread_id} resolved={resolved}"
        ),
        ArchcarRequest::MergePullRequest { workspace, method } => format!(
            "merge_pull_request workspace={workspace} method={}",
            method.as_deref().unwrap_or("<default>")
        ),
        ArchcarRequest::AddReviewComment {
            workspace,
            file_path,
            line_number,
            body,
            ..
        } => format!(
            "add_review_comment workspace={workspace} file={file_path} line={} chars={}",
            line_number.map(|n| n.to_string()).unwrap_or_else(|| "-".to_owned()),
            body.chars().count()
        ),
        ArchcarRequest::ResolveReviewComment {
            workspace,
            comment_id,
        } => format!("resolve_review_comment workspace={workspace} comment_id={comment_id}"),
        ArchcarRequest::DeleteCheckpoint {
            workspace,
            checkpoint_id,
        } => format!("delete_checkpoint workspace={workspace} checkpoint_id={checkpoint_id}"),
        ArchcarRequest::LinkWorkspaceDirectory { workspace, target } => {
            format!("link_workspace_directory workspace={workspace} target={target}")
        }
        ArchcarRequest::UnlinkWorkspaceDirectory { workspace, target } => {
            format!("unlink_workspace_directory workspace={workspace} target={target}")
        }
        ArchcarRequest::SetDefaultAgentProvider {
            workspace,
            provider,
        } => format!("set_default_agent_provider workspace={workspace} provider={provider}"),
        ArchcarRequest::RegisterProviderInteraction { interaction } => format!(
            "register_provider_interaction provider={} session_id={} thread_id={} kind={:?} native_id={} request_bytes={}",
            interaction.provider_key,
            interaction.session_id,
            interaction.thread_id,
            interaction.kind,
            interaction.native_id,
            interaction.native_request.to_string().len()
        ),
        ArchcarRequest::GetProviderInteraction { interaction_id } => {
            format!("get_provider_interaction id={interaction_id}")
        }
        ArchcarRequest::ListProviderInteractions {
            thread_id,
            pending_only,
        } => format!(
            "list_provider_interactions thread_id={thread_id:?} pending_only={pending_only}"
        ),
        ArchcarRequest::ResolveProviderInteraction {
            interaction_id,
            resolution,
        } => format!(
            "resolve_provider_interaction id={interaction_id} {}",
            provider_interaction_resolution_summary(resolution)
        ),
        ArchcarRequest::ConsumeProviderInteraction {
            interaction_id,
            native_response,
        } => format!(
            "consume_provider_interaction id={interaction_id} response_bytes={}",
            native_response.to_string().len()
        ),
        ArchcarRequest::CreatePullRequest {
            workspace,
            title,
            body,
            draft,
        } => format!(
            "create_pull_request workspace={workspace} draft={draft} title_chars={} body_chars={}",
            title.as_deref().unwrap_or_default().chars().count(),
            body.as_deref().unwrap_or_default().chars().count()
        ),
        ArchcarRequest::GetPullRequestDraft { workspace } => {
            format!("get_pull_request_draft workspace={workspace}")
        }
        ArchcarRequest::GetMcpRegistration => "get_mcp_registration".to_owned(),
        ArchcarRequest::SetMcpRegistration {
            register,
            clients,
            session_profile,
        } => format!(
            "set_mcp_registration register={register} clients={} session_profile={session_profile}",
            if clients.is_empty() {
                "all".to_owned()
            } else {
                clients.join(",")
            }
        ),
        ArchcarRequest::GetServiceStatus => "get_service_status".to_owned(),
        ArchcarRequest::GetUpdateStatus => "get_update_status".to_owned(),
        ArchcarRequest::ApplyUpdate { version, force } => format!(
            "apply_update version={} force={force}",
            version.as_deref().unwrap_or("latest")
        ),
        ArchcarRequest::SetAutoUpdate { enabled } => format!("set_auto_update enabled={enabled}"),
        ArchcarRequest::GetKeepAwake => "get_keep_awake".to_owned(),
        ArchcarRequest::GetDiskCare => "get_disk_care".to_owned(),
        ArchcarRequest::PlanFreeUpDisk => "plan_free_up_disk".to_owned(),
        ArchcarRequest::FreeUpDisk => "free_up_disk".to_owned(),
        ArchcarRequest::SetKeepAwake { enabled } => format!("set_keep_awake enabled={enabled}"),
        ArchcarRequest::ServiceDoctor => "service_doctor".to_owned(),
        ArchcarRequest::InstallService { input } => format!(
            "install_service listen={}",
            match (&input.listen, input.no_listen) {
                (_, true) => "none",
                (Some(listen), false) => listen,
                (None, false) => "keep",
            }
        ),
        ArchcarRequest::UninstallService => "uninstall_service".to_owned(),
        ArchcarRequest::GetRemoteAccess => "get_remote_access".to_owned(),
        ArchcarRequest::RotateRemoteToken => "rotate_remote_token".to_owned(),
        ArchcarRequest::ListAccessTokens => "list_access_tokens".to_owned(),
        ArchcarRequest::CreateAccessToken {
            name,
            level,
            expires_in_days,
        } => format!(
            "create_access_token name={name} level={level} expires_in_days={}",
            expires_in_days.map_or_else(|| "never".to_owned(), |days| days.to_string())
        ),
        ArchcarRequest::RevokeAccessToken { name_or_id } => {
            format!("revoke_access_token name_or_id={name_or_id}")
        }
        ArchcarRequest::ListOauthClients => "list_oauth_clients".to_owned(),
        ArchcarRequest::RemoveOauthClient { client_id } => {
            format!("remove_oauth_client client_id={client_id}")
        }
        ArchcarRequest::DiscoverTailscalePeers { port } => format!(
            "discover_tailscale_peers port={}",
            port.map(|p| p.to_string()).unwrap_or_else(|| "default".to_owned())
        ),
        ArchcarRequest::RegisterNotificationDevice {
            platform,
            token,
            app_bundle,
        } => format!(
            "register_notification_device platform={platform} bundle={app_bundle} token_chars={}",
            token.chars().count()
        ),
        ArchcarRequest::StartBackgroundTask { input } => format!(
            "start_background_task repository={} provider={} model={} open_pr={} prompt_chars={}",
            input.repository,
            input.provider,
            input.model.as_deref().unwrap_or("-"),
            input.open_pr,
            input.prompt.chars().count()
        ),
        ArchcarRequest::ListBackgroundTasks { active_only } => {
            format!("list_background_tasks active_only={active_only}")
        }
        ArchcarRequest::GetBackgroundTask { background_task_id } => {
            format!("get_background_task id={background_task_id}")
        }
        ArchcarRequest::CancelBackgroundTask { background_task_id } => {
            format!("cancel_background_task id={background_task_id}")
        }
        ArchcarRequest::TickBackgroundTasks => "tick_background_tasks".to_owned(),
        ArchcarRequest::ListTasks { workspace } => format!("list_tasks workspace={workspace}"),
        ArchcarRequest::ListAttention {} => "list_attention".to_owned(),
        ArchcarRequest::ListChatStops { include_past } => {
            format!("list_chat_stops include_past={include_past}")
        }
        ArchcarRequest::ResumeInterruptedChats => "resume_interrupted_chats".to_owned(),
        ArchcarRequest::GetAlwaysContinue => "get_always_continue".to_owned(),
        ArchcarRequest::SetAlwaysContinue { enabled } => {
            format!("set_always_continue enabled={enabled}")
        }
        ArchcarRequest::ContinueChat {
            thread_id,
            stop_id,
            cancel,
        } => {
            format!("continue_chat thread_id={thread_id} stop_id={stop_id} cancel={cancel}")
        }
        ArchcarRequest::GetChatUsage { thread_id } => {
            format!("get_chat_usage thread_id={thread_id}")
        }
        ArchcarRequest::GetUsageSummary { days, by } => {
            format!("get_usage_summary days={days} by={by:?}")
        }
        ArchcarRequest::ListArchductors {} => "list_archductors".to_owned(),
        ArchcarRequest::GetArchductor { id } => format!("get_archductor id={id}"),
        ArchcarRequest::ListArchductorActions { id, .. } => {
            format!("list_archductor_actions id={id}")
        }
        ArchcarRequest::CreateArchductor {
            provider,
            model,
            targets,
            ..
        } => format!(
            "create_archductor provider={} model={} targets={}",
            provider.as_deref().unwrap_or("-"),
            model.as_deref().unwrap_or("-"),
            targets.len()
        ),
        ArchcarRequest::RenameArchductor { id, .. } => format!("rename_archductor id={id}"),
        ArchcarRequest::DeleteArchductor { id } => format!("delete_archductor id={id}"),
        ArchcarRequest::SetArchductorTargets { id, targets } => {
            format!("set_archductor_targets id={id} targets={}", targets.len())
        }
        ArchcarRequest::AskDecision { archductor_id, .. } => {
            format!("ask_decision archductor_id={archductor_id}")
        }
        ArchcarRequest::ReplyToDecision { decision_id, .. } => {
            format!("reply_to_decision decision_id={decision_id}")
        }
        ArchcarRequest::WithdrawDecision {
            archductor_id,
            decision_id,
        } => format!("withdraw_decision archductor_id={archductor_id} decision_id={decision_id}"),
        ArchcarRequest::SetArchductorWatchPaused { id, paused } => {
            format!("set_archductor_watch_paused id={id} paused={paused}")
        }
        ArchcarRequest::CreateTask {
            workspace, title, ..
        } => format!(
            "create_task workspace={workspace} title_chars={}",
            title.chars().count()
        ),
        ArchcarRequest::UpdateTask {
            workspace,
            task_id,
            update,
        } => format!(
            "update_task workspace={workspace} task={task_id} status={}",
            update.status.as_deref().unwrap_or("unchanged")
        ),
        ArchcarRequest::DeleteTask { workspace, task_id } => {
            format!("delete_task workspace={workspace} task={task_id}")
        }
        ArchcarRequest::AssignSessionTask {
            workspace,
            session_id,
            task_id,
        } => format!(
            "assign_session_task workspace={workspace} session={session_id} task={}",
            task_id
                .map(|id| id.to_string())
                .unwrap_or_else(|| "none".to_owned())
        ),
        ArchcarRequest::SetSessionIntendedAreas {
            workspace,
            session_id,
            areas,
        } => format!(
            "set_session_intended_areas workspace={workspace} session={session_id} areas={}",
            areas.len()
        ),
        ArchcarRequest::ListSummaries { workspace } => {
            format!("list_summaries workspace={workspace}")
        }
        ArchcarRequest::SaveSummary {
            workspace,
            scope_type,
            scope_id,
            body_markdown,
            ..
        } => format!(
            "save_summary workspace={workspace} scope={scope_type} scope_id={} chars={}",
            scope_id.unwrap_or(0),
            body_markdown.chars().count()
        ),
        ArchcarRequest::DeleteSummary {
            workspace,
            summary_id,
        } => format!("delete_summary workspace={workspace} summary={summary_id}"),
        ArchcarRequest::DraftSummary {
            workspace,
            session_id,
        } => format!(
            "draft_summary workspace={workspace} session={}",
            session_id
                .map(|id| id.to_string())
                .unwrap_or_else(|| "none".to_owned())
        ),
        ArchcarRequest::RefreshSummary {
            workspace,
            scope_type,
            scope_id,
        } => format!(
            "refresh_summary workspace={workspace} scope={scope_type} scope_id={}",
            scope_id
                .map(|id| id.to_string())
                .unwrap_or_else(|| "-".to_owned())
        ),
        ArchcarRequest::GetContextBriefing {
            workspace,
            thread_id,
        } => format!(
            "get_context_briefing workspace={workspace} thread={}",
            thread_id
                .map(|id| id.to_string())
                .unwrap_or_else(|| "-".to_owned())
        ),
        ArchcarRequest::SyncChatTasks {
            workspace,
            thread_id,
        } => format!(
            "sync_chat_tasks workspace={workspace} thread={}",
            thread_id
                .map(|id| id.to_string())
                .unwrap_or_else(|| "-".to_owned())
        ),
        ArchcarRequest::ListContextAttachments { workspace } => {
            format!("list_context_attachments workspace={workspace}")
        }
        ArchcarRequest::AddContextAttachment {
            workspace,
            source,
            kind,
            body_or_ref,
            ..
        } => format!(
            "add_context_attachment workspace={workspace} source={source} kind={kind} chars={}",
            body_or_ref.chars().count()
        ),
        ArchcarRequest::RemoveContextAttachment {
            workspace,
            attachment_id,
        } => format!("remove_context_attachment workspace={workspace} attachment={attachment_id}"),
        ArchcarRequest::ListSessionContributions { workspace } => {
            format!("list_session_contributions workspace={workspace}")
        }
        ArchcarRequest::ListSessionOverlaps { workspace } => {
            format!("list_session_overlaps workspace={workspace}")
        }
        ArchcarRequest::ListSessionRuns {
            workspace,
            session_id,
        } => format!("list_session_runs workspace={workspace} session={session_id}"),
        ArchcarRequest::SnapshotDiffContribution {
            workspace,
            session_id,
            risks,
            blockers,
        } => format!(
            "snapshot_diff_contribution workspace={workspace} session={session_id} risks={} blockers={}",
            risks.len(),
            blockers.len()
        ),
        ArchcarRequest::ListDiffContributions { workspace } => {
            format!("list_diff_contributions workspace={workspace}")
        }
        ArchcarRequest::Subscribe => "subscribe".to_owned(),
    }
}

fn provider_interaction_resolution_summary(resolution: &ProviderInteractionResolution) -> String {
    match resolution {
        ProviderInteractionResolution::Approve => "resolution=approve".to_owned(),
        ProviderInteractionResolution::ApproveForSession => {
            "resolution=approve_for_session".to_owned()
        }
        ProviderInteractionResolution::Deny { reason } => format!(
            "resolution=deny denial_reason_chars={}",
            reason.as_deref().unwrap_or_default().chars().count()
        ),
        ProviderInteractionResolution::Answer { answers } => format!(
            "resolution=answer answer_count={} answer_chars={}",
            answers.len(),
            answers
                .iter()
                .flat_map(|answer| answer.values.iter())
                .map(|value| value.chars().count())
                .sum::<usize>()
        ),
        ProviderInteractionResolution::Defer => "resolution=defer".to_owned(),
    }
}

pub fn archcar_response_summary(response: &ArchcarResponse) -> String {
    match response {
        ArchcarResponse::Ack => "ack".to_owned(),
        ArchcarResponse::InputAccepted {
            written,
            queued_for_next_session,
        } => format!(
            "input_accepted written={written} queued_for_next_session={queued_for_next_session}"
        ),
        ArchcarResponse::SessionSpawnQueued { workspace, kind } => format!(
            "session_spawn_queued workspace={workspace} kind={}",
            session_kind_label(*kind)
        ),
        ArchcarResponse::SessionSpawned {
            session_id,
            thread_id,
            workspace,
            kind,
            pid,
        } => format!(
            "session_spawned workspace={workspace} kind={} session_id={session_id} thread_id={thread_id} pid={pid}",
            session_kind_label(*kind)
        ),
        ArchcarResponse::SessionKilled {
            session_id,
            pid,
            exit_code,
            processes,
            forced,
            survivors,
            already_exited,
        } => format!(
            "session_killed session_id={session_id} pid={pid} exit_code={} processes={processes} forced={forced} survivors={survivors:?} already_exited={already_exited}",
            exit_code.map(|code| code.to_string()).unwrap_or_else(|| "none".to_owned())
        ),
        ArchcarResponse::SessionStatus {
            session_id,
            status,
            runtime_state,
            ready,
            pending_interactions,
            capabilities: _,
        } => format!(
            "session_status session_id={session_id} status={status} state={} ready={ready}{}",
            runtime_state.as_str(),
            // Only when there is something to answer — an always-on `=0` would
            // add noise to every session log line.
            if *pending_interactions > 0 {
                format!(" pending_interactions={pending_interactions}")
            } else {
                String::new()
            }
        ),
        ArchcarResponse::SessionScreen { session_id, screen } => format!(
            "session_screen session_id={session_id} chars={}",
            screen.chars().count()
        ),
        ArchcarResponse::SessionMessages { thread_id, messages } => format!(
            "session_messages thread_id={thread_id} count={}",
            messages.len()
        ),
        ArchcarResponse::ChatSnapshot { snapshot } => format!(
            "chat_snapshot thread_id={} messages={} events={} provider_events={} queued_inputs={} live_session={}",
            snapshot.thread_id,
            snapshot.messages.len(),
            snapshot.events.len(),
            snapshot.provider_events.len(),
            snapshot.queued_inputs.len(),
            snapshot.live_session.is_some()
        ),
        ArchcarResponse::QueuedChatInput { input } => {
            format!("queued_chat_input id={} thread_id={}", input.id, input.thread_id)
        }
        ArchcarResponse::QueuedChatInputs { thread_id, inputs } => {
            format!("queued_chat_inputs thread_id={thread_id} count={}", inputs.len())
        }
        ArchcarResponse::ChatPlan {
            thread_id,
            plan_mode,
            plan_path,
            plan_markdown,
        } => format!(
            "chat_plan thread_id={thread_id} plan_mode={plan_mode} plan_path={} plan_chars={}",
            plan_path.as_deref().unwrap_or("-"),
            plan_markdown.as_deref().unwrap_or_default().chars().count()
        ),
        ArchcarResponse::InventorySnapshot {
            repositories,
            workspaces,
            chat_threads,
        } => format!(
            "inventory_snapshot repositories={} workspaces={} chat_workspaces={}",
            repositories.len(),
            workspaces.len(),
            chat_threads.len()
        ),
        ArchcarResponse::Workspaces { workspaces } => {
            format!("workspaces count={}", workspaces.len())
        }
        ArchcarResponse::Repositories { repositories, .. } => {
            format!("repositories count={}", repositories.len())
        }
        ArchcarResponse::Skills { skills } => format!("skills count={}", skills.len()),
        ArchcarResponse::WorkflowRuns { workspace, summary } => format!(
            "workflow_runs workspace={workspace} runs={} failing={} running={}",
            summary.runs.len(),
            summary.failing,
            summary.running
        ),
        ArchcarResponse::CheckFailure { workspace, failure } => format!(
            "check_failure workspace={workspace} reasons={} log_chars={}",
            failure.reasons.len(),
            failure.log.len()
        ),
        ArchcarResponse::SkillCatalog { catalog } => {
            format!("skill_catalog count={}", catalog.skills.len())
        }
        ArchcarResponse::SkillInstalled { name, targets } => {
            format!("skill_installed name={name} targets={}", targets.len())
        }
        ArchcarResponse::SyncPlan { plan } => {
            format!("sync_plan actions={}", plan.actions.len())
        }
        ArchcarResponse::SyncApplied { applied } => {
            format!("sync_applied count={}", applied.len())
        }
        ArchcarResponse::ChatThreads { workspace, threads } => {
            format!("chat_threads workspace={workspace} count={}", threads.len())
        }
        ArchcarResponse::ChatProjection {
            thread_id,
            items,
            total_top_level,
            ..
        } => {
            format!(
                "chat_projection thread_id={thread_id} items={} total_top_level={total_top_level}",
                items.len()
            )
        }
        ArchcarResponse::ChatImage {
            thread_id,
            item_id,
            media_type,
            data,
            ..
        } => format!(
            "chat_image thread_id={thread_id} item_id={item_id} media_type={media_type} base64_len={}",
            data.len()
        ),
        ArchcarResponse::ChatTranscripts {
            workspace,
            transcripts,
        } => format!(
            "chat_transcripts workspace={workspace} count={}",
            transcripts.len()
        ),
        ArchcarResponse::ChatTranscript {
            thread_id,
            messages,
            ..
        } => format!(
            "chat_transcript thread_id={thread_id} messages={}",
            messages.len()
        ),
        ArchcarResponse::ContextPlans { workspace, plans } => {
            format!("context_plans workspace={workspace} count={}", plans.len())
        }
        ArchcarResponse::WorkspaceFiles {
            workspace,
            files,
            truncated,
        } => {
            format!(
                "workspace_files workspace={workspace} count={} truncated={truncated}",
                files.len()
            )
        }
        ArchcarResponse::WorkspaceTextSearch {
            workspace, result, ..
        } => format!(
            "workspace_text_search workspace={workspace} lines={} cut={:?}",
            result.lines.len(),
            result.cut
        ),
        ArchcarResponse::WorkspaceFileContent {
            workspace,
            path,
            content,
        } => format!(
            "workspace_file_content workspace={workspace} path={path} bytes={}",
            content.len()
        ),
        ArchcarResponse::WorkspaceFileWritten { workspace, path } => {
            format!("workspace_file_written workspace={workspace} path={path}")
        }
        ArchcarResponse::WorkspaceChanges { workspace, files, .. } => {
            format!("workspace_changes workspace={workspace} count={}", files.len())
        }
        ArchcarResponse::WorkspaceDiff { workspace, diff } => {
            format!("workspace_diff workspace={workspace} bytes={}", diff.len())
        }
        ArchcarResponse::Todos { workspace, todos } => {
            format!("todos workspace={workspace} count={}", todos.len())
        }
        ArchcarResponse::TodoAdded { todo } => format!("todo_added id={}", todo.id),
        ArchcarResponse::Checkpoints { workspace, checkpoints } => {
            format!("checkpoints workspace={workspace} count={}", checkpoints.len())
        }
        ArchcarResponse::CheckpointSaved { checkpoint } => {
            format!("checkpoint_saved id={}", checkpoint.id)
        }
        ArchcarResponse::CheckpointDiff {
            workspace,
            checkpoint_id,
            diff,
            truncated,
        } => format!(
            "checkpoint_diff workspace={workspace} checkpoint_id={checkpoint_id} chars={} truncated={truncated}",
            diff.chars().count()
        ),
        ArchcarResponse::WorkspaceProcesses { workspace, text } => {
            format!("workspace_processes workspace={workspace} bytes={}", text.len())
        }
        ArchcarResponse::WorkspaceTimeline { workspace, events } => {
            format!("workspace_timeline workspace={workspace} count={}", events.len())
        }
        ArchcarResponse::WorkspaceConflicts { workspace, conflicts } => {
            format!("workspace_conflicts workspace={workspace} count={}", conflicts.len())
        }
        ArchcarResponse::LinkedDirectories { workspace, directories } => {
            format!("linked_directories workspace={workspace} count={}", directories.len())
        }
        ArchcarResponse::RecentCommits { workspace, log } => {
            format!("recent_commits workspace={workspace} bytes={}", log.len())
        }
        ArchcarResponse::CommitMessageDraft { workspace, message } => {
            format!("commit_message_draft workspace={workspace} bytes={}", message.len())
        }
        ArchcarResponse::CommitDiff { workspace, commit, diff } => {
            format!("commit_diff workspace={workspace} commit={commit} bytes={}", diff.len())
        }
        ArchcarResponse::RunScriptStarted { workspace, pid, log_path } => {
            format!("run_script_started workspace={workspace} pid={pid} log={log_path}")
        }
        ArchcarResponse::RunScriptStopped { workspace, pid } => {
            format!("run_script_stopped workspace={workspace} pid={pid}")
        }
        ArchcarResponse::WorkspaceChecks { workspace, checks } => {
            format!("workspace_checks workspace={workspace} count={}", checks.len())
        }
        ArchcarResponse::CheckStarted { workspace, key, pid, log_path } => {
            format!("check_started workspace={workspace} key={key} pid={pid} log={log_path}")
        }
        ArchcarResponse::CheckLog { workspace, log } => {
            format!("check_log workspace={workspace} bytes={}", log.len())
        }
        ArchcarResponse::WorkspaceCommitted { workspace, output } => {
            format!("workspace_committed workspace={workspace} bytes={}", output.len())
        }
        ArchcarResponse::PullRequestReadiness { workspace, text } => {
            format!("pull_request_readiness workspace={workspace} bytes={}", text.len())
        }
        ArchcarResponse::ShipRun { workspace, run } => format!(
            "ship_run workspace={workspace} state={:?}",
            run.as_ref().map(|run| run.state)
        ),
        ArchcarResponse::NextShipStep {
            workspace, text, ..
        } => {
            format!("next_ship_step workspace={workspace} bytes={}", text.len())
        }
        ArchcarResponse::Schedules { schedules } => {
            format!("schedules count={}", schedules.schedules.len())
        }
        ArchcarResponse::Schedule { schedule } => format!(
            "schedule id={} next_at={:?}",
            schedule.id, schedule.next_at
        ),
        ArchcarResponse::ScheduleRuns { schedule_id, runs } => {
            format!("schedule_runs schedule_id={schedule_id} count={}", runs.len())
        }
        ArchcarResponse::WorkspaceGitActionPrompt {
            workspace,
            action,
            prompt,
            ..
        } => format!(
            "workspace_git_action_prompt workspace={workspace} action={action:?} bytes={}",
            prompt.len()
        ),
        ArchcarResponse::SpotlightStatus { workspace, active, .. } => {
            format!("spotlight_status workspace={workspace} active={active}")
        }
        ArchcarResponse::RunLog { workspace, log } => {
            format!("run_log workspace={workspace} bytes={}", log.len())
        }
        ArchcarResponse::WorkspaceScriptPrompt { workspace, kind, prompt } => {
            format!("workspace_script_prompt workspace={workspace} kind={kind} bytes={}", prompt.len())
        }
        ArchcarResponse::WorkspaceRunScripts { workspace, scripts } => {
            format!("workspace_run_scripts workspace={workspace} count={}", scripts.len())
        }
        ArchcarResponse::WorkspaceProcessStarted { workspace, process } => {
            format!("workspace_process_started workspace={workspace} kind={} pid={}", process.kind, process.pid)
        }
        ArchcarResponse::WorkspaceProcessStopped { workspace, process } => {
            format!("workspace_process_stopped workspace={workspace} kind={} pid={}", process.kind, process.pid)
        }
        ArchcarResponse::WorkspaceLifecycleRecovery {
            recovered,
            reconciled_processes,
        } => {
            format!("workspace_lifecycle_recovery recovered={recovered} reconciled_processes={reconciled_processes}")
        }
        ArchcarResponse::ReviewComments { workspace, comments } => {
            format!("review_comments workspace={workspace} count={}", comments.len())
        }
        ArchcarResponse::ChecksSummary { workspace, .. } => {
            format!("checks_summary workspace={workspace}")
        }
        ArchcarResponse::RepositoryBranches { repository, branches } => {
            format!("repository_branches repository={repository} count={}", branches.len())
        }
        ArchcarResponse::AgentProviders { providers } => format!(
            "agent_providers count={} managed={}",
            providers.len(),
            providers.iter().filter(|provider| provider.managed).count()
        ),
        ArchcarResponse::ProviderUsage { providers, collected_at } => format!(
            "provider_usage count={} ok={} collected_at={collected_at}",
            providers.len(),
            providers.iter().filter(|report| report.status == "ok").count()
        ),
        ArchcarResponse::PromptPacks { repository, packs, active } => format!(
            "prompt_packs repository={repository} count={} active={}",
            packs.len(),
            active.as_deref().unwrap_or("<none>")
        ),
        ArchcarResponse::SettingsSource { scope, layer, toml } => {
            format!("settings_source scope={scope} layer={layer} bytes={}", toml.len())
        }
        ArchcarResponse::SettingsSaved { scope, layer } => {
            format!("settings_saved scope={scope} layer={layer}")
        }
        ArchcarResponse::Settings { scope, toml } => {
            format!("settings scope={scope} bytes={}", toml.len())
        }
        ArchcarResponse::Achievements { summary } => {
            format!(
                "achievements unlocked={}/{} names={}/{}",
                summary.unlocked,
                summary.total,
                summary.discovery.discovered,
                summary.discovery.total
            )
        }
        ArchcarResponse::LayoutPresets { presets } => {
            format!("layout_presets count={}", presets.len())
        }
        ArchcarResponse::LayoutPresetSaved { preset } => {
            format!("layout_preset_saved id={}", preset.id)
        }
        ArchcarResponse::SetupReadiness { report } => {
            format!(
                "setup_readiness complete={} rows={}",
                report.complete,
                report.rows.len()
            )
        }
        ArchcarResponse::ChatThreadCreated { thread } => {
            format!("chat_thread_created id={}", thread.id)
        }
        ArchcarResponse::WorkspaceImported {
            workspace,
            repository,
            copied_messages,
            ..
        } => format!(
            "workspace_imported workspace={workspace} repository={repository} messages={copied_messages}"
        ),
        ArchcarResponse::ChatThreadForked {
            thread,
            workspace,
            copied_messages,
            ..
        } => format!(
            "chat_thread_forked id={} workspace={workspace} messages={copied_messages}",
            thread.id
        ),
        ArchcarResponse::RepositoryAdded { name } => format!("repository_added name={name}"),
        ArchcarResponse::RepositoryRemoved { name } => format!("repository_removed name={name}"),
        ArchcarResponse::ChatPasteSaved { relative_path, .. } => {
            format!("chat_paste_saved path={relative_path}")
        }
        ArchcarResponse::WorkspaceCreated { name, warning } => match warning {
            Some(warning) => format!("workspace_created name={name} warning={warning}"),
            None => format!("workspace_created name={name}"),
        },
        ArchcarResponse::WorkspaceStarted { name, thread_id } => {
            format!("workspace_started name={name} thread_id={thread_id:?}")
        }
        ArchcarResponse::WorkspaceUpdated { name } => format!("workspace_updated name={name}"),
        ArchcarResponse::WorkspaceRemoved { name } => format!("workspace_removed name={name}"),
        ArchcarResponse::ReviewCommentAdded { comment } => {
            format!("review_comment_added id={}", comment.id)
        }
        ArchcarResponse::ProviderInteraction { interaction } => format!(
            "provider_interaction id={} kind={:?} status={:?}",
            interaction.id, interaction.kind, interaction.status
        ),
        ArchcarResponse::ProviderInteractions { interactions } => {
            format!("provider_interactions count={}", interactions.len())
        }
        ArchcarResponse::PullRequestCreated { workspace, output } => format!(
            "pull_request_created workspace={workspace} chars={}",
            output.chars().count()
        ),
        ArchcarResponse::PullRequestDraft {
            workspace,
            title,
            body,
        } => format!(
            "pull_request_draft workspace={workspace} title_chars={} body_chars={}",
            title.chars().count(),
            body.chars().count()
        ),
        ArchcarResponse::UpdateStatus { status } => format!(
            "update_status current={} latest={} channel={} restart_pending={} can_self_update={} auto_update={}",
            status.current_version,
            status.latest_version.as_deref().unwrap_or("unknown"),
            status.channel.label(),
            status.restart_pending,
            status.can_self_update,
            status.auto_update
        ),
        ArchcarResponse::DiskCarePlan { plan } => format!(
            "disk_care_plan logs={} log_bytes={} questions={} raw_copies={}",
            plan.logs, plan.log_bytes, plan.questions, plan.raw_copies
        ),
        ArchcarResponse::DiskCareStatus { status } => format!(
            "disk_care_status database_bytes={} log_bytes={} activity={:?}",
            status.database_bytes, status.log_bytes, status.activity
        ),
        ArchcarResponse::KeepAwakeStatus { status } => format!(
            "keep_awake_status enabled={} held={} reason={:?}",
            status.enabled, status.held, status.reason
        ),
        ArchcarResponse::UpdateApplied { update } => format!(
            "update_applied from={} to={} downloaded={}",
            update.from_version, update.to_version, update.downloaded
        ),
        ArchcarResponse::ServiceStatus { status } => format!(
            "service_status manager={} installed={} running={} boot_persistent={}",
            status.manager, status.installed, status.running, status.boot_persistent
        ),
        ArchcarResponse::ServiceDoctorReport { report } => format!(
            "service_doctor ok={} rows={} missing={}",
            report.ok,
            report.rows.len(),
            report.rows.iter().filter(|row| !row.found()).count()
        ),
        ArchcarResponse::McpRegistration { clients } => format!(
            "mcp_registration {}",
            clients
                .iter()
                .map(|client| format!("{}={}", client.client, client.registered))
                .collect::<Vec<_>>()
                .join(" ")
        ),
        ArchcarResponse::TailscalePeers { peers } => {
            format!("tailscale_peers count={}", peers.len())
        }
        // The token is a credential: report its length, never its value.
        ArchcarResponse::RemoteAccess { listen, token, .. } => format!(
            "remote_access listen={} token_chars={}",
            listen.as_deref().unwrap_or("none"),
            token.chars().count()
        ),
        ArchcarResponse::AccessTokens { tokens } => {
            format!("access_tokens count={}", tokens.len())
        }
        // The token is a credential: report its length, never its value.
        ArchcarResponse::AccessTokenCreated { summary, token } => format!(
            "access_token_created name={} level={} token_chars={}",
            summary.name,
            summary.level,
            token.chars().count()
        ),
        ArchcarResponse::AccessTokenRevoked { name } => {
            format!("access_token_revoked name={name}")
        }
        ArchcarResponse::OauthClients { clients } => {
            format!("oauth_clients count={}", clients.len())
        }
        ArchcarResponse::OauthClientRemoved { client_name } => {
            format!("oauth_client_removed client_name={client_name}")
        }
        ArchcarResponse::BackgroundTaskSaved { task } => format!(
            "background_task_saved id={} status={} workspace={}",
            task.id,
            task.status,
            task.workspace_name.as_deref().unwrap_or("-")
        ),
        ArchcarResponse::BackgroundTasks { tasks } => {
            format!("background_tasks count={}", tasks.len())
        }
        ArchcarResponse::AlwaysContinue { enabled } => {
            format!("always_continue enabled={enabled}")
        }
        ArchcarResponse::ChatStops { stops } => format!("chat_stops count={}", stops.len()),
        ArchcarResponse::ChatUsage { usage } => {
            format!("chat_usage thread_id={}", usage.thread_id)
        }
        ArchcarResponse::UsageSummary { summary } => {
            format!("usage_summary rows={}", summary.rows.len())
        }
        ArchcarResponse::Tasks { workspace, tasks } => {
            format!("tasks workspace={workspace} count={}", tasks.len())
        }
        ArchcarResponse::Attention { queue } => {
            format!("attention count={}", queue.items.len())
        }
        ArchcarResponse::Archductors { archductors } => {
            format!("archductors count={}", archductors.len())
        }
        ArchcarResponse::Archductor { archductor } => format!(
            "archductor id={} targets={} paused={}",
            archductor.id,
            archductor.targets.len(),
            archductor.watch_paused
        ),
        ArchcarResponse::ArchductorActions { id, actions } => {
            format!("archductor_actions id={id} count={}", actions.len())
        }
        ArchcarResponse::TaskSaved { task } => {
            format!("task_saved id={} status={}", task.id, task.status)
        }
        ArchcarResponse::TaskDeleted { task_id } => format!("task_deleted id={task_id}"),
        ArchcarResponse::Summaries {
            workspace,
            summaries,
        } => format!("summaries workspace={workspace} count={}", summaries.len()),
        ArchcarResponse::SummarySaved { summary } => format!(
            "summary_saved id={} scope={} chars={}",
            summary.id,
            summary.scope_type,
            summary.body_markdown.chars().count()
        ),
        ArchcarResponse::SummaryDeleted { summary_id } => {
            format!("summary_deleted id={summary_id}")
        }
        ArchcarResponse::SummaryDraft {
            workspace,
            body_markdown,
        } => format!(
            "summary_draft workspace={workspace} chars={}",
            body_markdown.chars().count()
        ),
        ArchcarResponse::SummaryRefreshed { workspace, result } => format!(
            "summary_refreshed workspace={workspace} scope={} scope_id={} changed={}",
            result.summary.scope_type, result.summary.scope_id, result.changed
        ),
        ArchcarResponse::ContextBriefing { briefing } => format!(
            "context_briefing workspace={} chars={}",
            briefing.workspace,
            briefing.body_markdown.chars().count()
        ),
        ArchcarResponse::TasksSynced { result } => format!(
            "tasks_synced workspace={} created={} updated={}",
            result.workspace, result.created, result.updated
        ),
        ArchcarResponse::ContextAttachments {
            workspace,
            attachments,
        } => format!(
            "context_attachments workspace={workspace} count={}",
            attachments.len()
        ),
        ArchcarResponse::ContextAttachmentAdded { attachment } => format!(
            "context_attachment_added id={} source={} kind={}",
            attachment.id, attachment.source, attachment.kind
        ),
        ArchcarResponse::ContextAttachmentRemoved { attachment_id } => {
            format!("context_attachment_removed id={attachment_id}")
        }
        ArchcarResponse::SessionContributions {
            workspace,
            contributions,
        } => format!(
            "session_contributions workspace={workspace} count={}",
            contributions.len()
        ),
        ArchcarResponse::SessionOverlaps {
            workspace,
            overlaps,
        } => format!(
            "session_overlaps workspace={workspace} count={}",
            overlaps.len()
        ),
        ArchcarResponse::SessionRuns {
            workspace,
            session_id,
            runs,
        } => format!(
            "session_runs workspace={workspace} session={session_id} count={}",
            runs.len()
        ),
        ArchcarResponse::DiffContributionSaved { contribution } => format!(
            "diff_contribution_saved session={} files={}",
            contribution.session_id,
            contribution.files.len()
        ),
        ArchcarResponse::DiffContributions {
            workspace,
            contributions,
        } => format!(
            "diff_contributions workspace={workspace} count={}",
            contributions.len()
        ),
        ArchcarResponse::Error { message } => {
            format!("error chars={}", message.chars().count())
        }
    }
}

pub fn archcar_event_summary(event: &ArchcarEvent) -> String {
    match event {
        ArchcarEvent::SessionSpawnQueued { workspace, kind } => format!(
            "session_spawn_queued workspace={workspace} kind={}",
            session_kind_label(*kind)
        ),
        ArchcarEvent::SessionStarted {
            session_id,
            thread_id,
            workspace,
            kind,
            pid,
            ..
        } => format!(
            "session_started workspace={workspace} kind={} session_id={session_id} thread_id={thread_id} pid={pid}",
            session_kind_label(*kind)
        ),
        ArchcarEvent::SessionReady {
            session_id,
            thread_id,
        } => format!("session_ready session_id={session_id} thread_id={thread_id}"),
        ArchcarEvent::SessionCapabilitiesChanged {
            session_id,
            thread_id,
            capabilities,
        } => format!(
            "session_capabilities_changed session_id={session_id} thread_id={thread_id} required={} optional={} observed_native={}",
            capabilities.required.len(),
            capabilities.optional.len(),
            capabilities.observed_native.len()
        ),
        ArchcarEvent::TurnCompleted {
            session_id,
            thread_id,
            status,
            duration_ms,
        } => format!(
            "turn_completed session_id={session_id} thread_id={thread_id} status={}{}",
            status.as_deref().unwrap_or("unknown"),
            duration_ms
                .map(|ms| format!(" duration_ms={ms}"))
                .unwrap_or_default()
        ),
        ArchcarEvent::SessionScreenUpdated { session_id } => {
            format!("session_screen_updated session_id={session_id}")
        }
        ArchcarEvent::SessionMessagesUpdated { thread_id } => {
            format!("session_messages_updated thread_id={thread_id}")
        }
        ArchcarEvent::ChatStopChanged { thread_id } => {
            format!("chat_stop_changed thread_id={thread_id}")
        }
        ArchcarEvent::ChatUsageChanged { thread_id } => {
            format!("chat_usage_changed thread_id={thread_id}")
        }
        ArchcarEvent::ChatQueueUpdated { thread_id } => {
            format!("chat_queue_updated thread_id={thread_id}")
        }
        ArchcarEvent::ChatPlanUpdated {
            thread_id,
            plan_mode,
            plan_path,
        } => format!(
            "chat_plan_updated thread_id={thread_id} plan_mode={plan_mode} plan_path={}",
            plan_path.as_deref().unwrap_or("-")
        ),
        ArchcarEvent::SessionExited {
            session_id,
            exit_code,
        } => format!("session_exited session_id={session_id} exit_code={exit_code:?}"),
        ArchcarEvent::SessionError {
            session_id,
            thread_id,
            message,
            ..
        } => format!(
            "session_error session_id={session_id:?} thread_id={thread_id:?} chars={}",
            message.chars().count()
        ),
        ArchcarEvent::ProviderInteractionRequested { interaction } => format!(
            "provider_interaction_requested id={} kind={:?} status={:?}",
            interaction.id, interaction.kind, interaction.status
        ),
        ArchcarEvent::ProviderInteractionResolved { interaction } => format!(
            "provider_interaction_resolved id={} kind={:?} status={:?}",
            interaction.id, interaction.kind, interaction.status
        ),
        ArchcarEvent::SchedulesChanged {} => "schedules_changed".to_owned(),
        ArchcarEvent::SchedulePausedItself { schedule } => {
            format!("schedule_paused_itself id={}", schedule.id)
        }
        ArchcarEvent::ShipRunChanged { run } => format!(
            "ship_run_changed workspace={} state={:?}",
            run.workspace, run.state
        ),
        ArchcarEvent::BackgroundTaskUpdated { task } => format!(
            "background_task_updated id={} status={}",
            task.id, task.status
        ),
        ArchcarEvent::SummaryUpdated {
            workspace,
            summary_id,
            scope_type,
            scope_id,
        } => format!(
            "summary_updated workspace={workspace} scope={scope_type} scope_id={scope_id} summary={summary_id}"
        ),
        ArchcarEvent::TaskUpdated {
            workspace,
            task_id,
            status,
        } => format!("task_updated workspace={workspace} task={task_id} status={status}"),
        ArchcarEvent::WorkspaceRenamed { old_name, new_name } => {
            format!("workspace_renamed old_name={old_name} new_name={new_name}")
        }
        ArchcarEvent::ChatThreadRenamed { thread_id, title } => {
            format!("chat_thread_renamed thread_id={thread_id} title={title}")
        }
        ArchcarEvent::WorkspaceGitChanged { workspace } => {
            format!("workspace_git_changed workspace={workspace}")
        }
        ArchcarEvent::InventoryChanged {
            scope,
            workspace,
            repository,
        } => format!(
            "inventory_changed scope={scope} workspace={} repository={}",
            workspace.as_deref().unwrap_or("-"),
            repository.as_deref().unwrap_or("-")
        ),
        ArchcarEvent::ArchductorsChanged {} => "archductors_changed".to_owned(),
        ArchcarEvent::ReviewCommentsChanged { workspace } => {
            format!("review_comments_changed workspace={workspace}")
        }
        ArchcarEvent::DecisionAsked {
            thread_id,
            decision,
        } => format!(
            "decision_asked thread_id={thread_id} decision_id={}",
            decision.id
        ),
    }
}

fn session_kind_label(kind: SessionKind) -> &'static str {
    crate::archcar::harness::display_name_for_kind(kind)
}

fn input_kind_label(kind: &ArchcarInputKind) -> &'static str {
    match kind {
        ArchcarInputKind::User => "user",
        ArchcarInputKind::WatchUpdate => "watch_update",
        ArchcarInputKind::ReviewPrompt => "review_prompt",
        ArchcarInputKind::ControlCommand => "control_command",
        ArchcarInputKind::RawTerminal => "raw_terminal",
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ArchcarEvent {
    SessionSpawnQueued {
        workspace: String,
        kind: SessionKind,
    },
    SessionStarted {
        session_id: i64,
        thread_id: i64,
        workspace: String,
        kind: SessionKind,
        pid: u32,
        /// True when this event is the daemon replaying already-live session
        /// state to a newly connected or reconnected client, not a session that
        /// just started. The desktop sound detector must not treat a replay as
        /// new work. Omitted when false.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        replayed: bool,
        /// True when this replayed session was already ready and idle; only
        /// meaningful when `replayed` is true, a session that is genuinely just
        /// starting is always not-ready. Omitted when false.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        ready: bool,
        /// The replayed session's actual runtime state. `ready = false` alone
        /// cannot tell an agent mid-turn from one parked on a question for
        /// the user (`waiting_for_input`), and only the first is busy. Only
        /// set on replay; omitted otherwise.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        runtime_state: Option<AgentSessionState>,
    },
    SessionReady {
        session_id: i64,
        thread_id: i64,
    },
    SessionCapabilitiesChanged {
        session_id: i64,
        thread_id: i64,
        capabilities: SessionHarnessCapabilities,
    },
    TurnCompleted {
        session_id: i64,
        thread_id: i64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        status: Option<String>,
        /// How long the finished turn ran, when the session could time it.
        /// Notifications read it ("Done in 4m 12s"); an older daemon omits
        /// it, and every surface falls back to the outcome alone.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        duration_ms: Option<u64>,
    },
    SessionScreenUpdated {
        session_id: i64,
    },
    SessionMessagesUpdated {
        thread_id: i64,
    },
    ChatQueueUpdated {
        thread_id: i64,
    },
    /// A chat's provider refused to go on, or the chat went on again. Read
    /// `list_chat_stops` for the reason.
    ChatStopChanged {
        thread_id: i64,
    },
    /// `get_chat_usage` has something new for this chat. Comes with every
    /// answer of a working agent, so read it only for a chat on screen.
    ChatUsageChanged {
        thread_id: i64,
    },
    /// A chat entered or left plan mode, or its plan file changed.
    ChatPlanUpdated {
        thread_id: i64,
        plan_mode: bool,
        plan_path: Option<String>,
    },
    SessionExited {
        session_id: i64,
        exit_code: Option<i32>,
    },
    SessionError {
        session_id: Option<i64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        thread_id: Option<i64>,
        message: String,
        /// A usage limit refused the turn, which [`Self::ChatStopChanged`]
        /// tells as well. Nothing else is wrong with the session.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        usage_limit: bool,
    },
    ProviderInteractionRequested {
        interaction: ProviderInteractionRecord,
    },
    ProviderInteractionResolved {
        interaction: ProviderInteractionRecord,
    },
    /// A schedule or one of its runs changed; read them again.
    SchedulesChanged {},
    /// A schedule cannot go on without the person. `paused_because` says why.
    SchedulePausedItself {
        schedule: crate::schedules::Schedule,
    },
    /// A branch being shipped moved on, or its run ended.
    ShipRunChanged {
        run: crate::ship::run::ShipRun,
    },
    /// A background development task advanced (including reaching a terminal
    /// state), so clients can update their strips and notify the user.
    BackgroundTaskUpdated {
        task: BackgroundTask,
    },
    /// A continuously maintained summary was rewritten from new evidence.
    /// Carries ids only; clients re-read the body through the store.
    SummaryUpdated {
        workspace: String,
        summary_id: i64,
        scope_type: String,
        scope_id: i64,
    },
    /// A native workspace task changed, so context surfaces can refresh.
    TaskUpdated {
        workspace: String,
        task_id: i64,
        status: String,
    },
    /// The naming pipeline renamed a workspace — either from first-message agent
    /// metadata or from a pull request title. Clients address workspaces by name,
    /// so they must re-point selection and reload their inventory.
    WorkspaceRenamed {
        old_name: String,
        new_name: String,
    },
    /// A chat thread was retitled from agent metadata.
    ChatThreadRenamed {
        thread_id: i64,
        title: String,
    },
    /// Something in a workspace's worktree or git state changed on disk: a
    /// file written by an agent, an editor or a build, a commit, a checkout, a
    /// fetch. Sent once per settled burst, after `.gitignore` filtering, so a
    /// client showing that workspace's changes or diff knows to re-read them.
    /// The sidebar's counts follow separately as `InventoryChanged`, and only
    /// when they moved.
    WorkspaceGitChanged {
        workspace: String,
    },
    /// Coarse invalidation for clients that keep workspace/repository lists.
    /// Payload stays small so local clients refresh narrowly and remote web/mobile
    /// clients avoid blind polling after another client mutates state.
    InventoryChanged {
        scope: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        workspace: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        repository: Option<String>,
    },
    /// The Archductor list changed: one was created, renamed, deleted, paused,
    /// or had its targets reassigned. Clients re-read `ListArchductors`.
    ArchductorsChanged {},
    /// A review comment was added or resolved. Clients re-read
    /// `ListReviewComments`.
    ReviewCommentsChanged {
        workspace: String,
    },
    /// An Archductor, whose chat is `thread_id`, asks the person to decide
    /// something. `ArchductorsChanged` follows; this one is for notifying.
    DecisionAsked {
        thread_id: i64,
        decision: crate::archductor_decisions::ArchductorDecision,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_kill_confirmation_requires_survivor_list() {
        let incomplete = r#"{"type":"session_killed","session_id":1,"pid":123,"processes":1,"forced":false,"already_exited":false}"#;
        assert!(serde_json::from_str::<ArchcarResponse>(incomplete).is_err());
        let complete = r#"{"type":"session_killed","session_id":1,"pid":123,"processes":1,"forced":false,"survivors":[],"already_exited":false}"#;
        assert!(serde_json::from_str::<ArchcarResponse>(complete).is_ok());
    }
    use crate::archcar::harness_contract::{
        ProviderInteractionKind, ProviderInteractionResolution,
    };
    use crate::codex_tui::{CodexContextUsage, CodexInlineEvent, CodexToolCall};
    use crate::provider_interactions::ProviderInteractionStatus;

    #[test]
    fn repositories_response_carries_daemon_self_id_additively() {
        // An older daemon's handshake reply has no self-id: still decodes.
        let older: ArchcarResponse =
            serde_json::from_str(r#"{"type":"repositories","repositories":[]}"#).unwrap();
        assert_eq!(
            serde_json::to_value(&older).unwrap(),
            serde_json::json!({"type": "repositories", "repositories": []})
        );

        let newer: ArchcarResponse = serde_json::from_str(
            r#"{"type":"repositories","repositories":[],"daemon_self_id":"abc-123"}"#,
        )
        .unwrap();
        assert_eq!(
            serde_json::to_value(&newer).unwrap()["daemon_self_id"],
            serde_json::json!("abc-123")
        );
    }

    #[test]
    fn delete_request_only_touches_disk_when_it_says_so() {
        let removes = |json: &str| match serde_json::from_str::<ArchcarRequest>(json).unwrap() {
            ArchcarRequest::DeleteWorkspace {
                remove_worktree, ..
            } => remove_worktree,
            other => panic!("parsed {other:?}"),
        };
        // Older clients' "forget the record": field absent, or false.
        assert!(!removes(r#"{"type":"delete_workspace","workspace":"ws"}"#));
        assert!(!removes(
            r#"{"type":"delete_workspace","workspace":"ws","remove_worktree":false}"#
        ));
        // A field this change briefly used must not be read as consent either.
        assert!(!removes(
            r#"{"type":"delete_workspace","workspace":"ws","keep_worktree":false}"#
        ));
        assert!(removes(
            r#"{"type":"delete_workspace","workspace":"ws","remove_worktree":true}"#
        ));
    }

    #[test]
    fn chat_snapshot_round_trips_an_absent_approval_mode() {
        let json = serde_json::json!({
            "thread_id": 1,
            "messages": [],
            "events": [],
            "provider_events": [],
            "queued_inputs": []
        });

        let snapshot: ArchcarChatSnapshot = serde_json::from_value(json).unwrap();

        // Older daemons omit the field entirely; that must still deserialize.
        assert_eq!(snapshot.approval_mode, None);
    }

    #[test]
    fn protocol_round_trips_spawn_event() {
        let envelope = RpcEnvelope {
            id: "1".to_owned(),
            payload: ArchcarEvent::SessionStarted {
                session_id: 4,
                thread_id: 6,
                workspace: "berlin".to_owned(),
                kind: SessionKind::CODEX,
                pid: 123,
                replayed: false,
                ready: false,
                runtime_state: None,
            },
        };
        let json = serde_json::to_string(&envelope).unwrap();
        // A genuine start keeps the wire shape older clients know.
        assert!(!json.contains("replayed"), "{json}");
        let decoded: RpcEnvelope<ArchcarEvent> = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded, envelope);

        let replay = RpcEnvelope {
            id: "2".to_owned(),
            payload: ArchcarEvent::SessionStarted {
                session_id: 4,
                thread_id: 6,
                workspace: "berlin".to_owned(),
                kind: SessionKind::CODEX,
                pid: 123,
                replayed: true,
                ready: false,
                runtime_state: None,
            },
        };
        let json = serde_json::to_string(&replay).unwrap();
        assert!(json.contains("\"replayed\":true"), "{json}");
        let decoded: RpcEnvelope<ArchcarEvent> = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded, replay);
    }

    #[test]
    fn request_summary_describes_send_input() {
        let request = ArchcarRequest::SendInput {
            session_id: 9,
            input: "run tests".to_owned(),
            visible_input: None,
            kind: ArchcarInputKind::User,
            delivery: ArchcarInputDelivery::Immediate,
        };

        assert_eq!(
            archcar_request_summary(&request),
            "send_input session_id=9 kind=user delivery=immediate chars=9"
        );
    }

    #[test]
    fn send_input_delivery_defaults_to_auto_and_round_trips_immediate() {
        let legacy = r#"{"type":"send_input","session_id":9,"input":"run tests","kind":"user"}"#;
        let decoded: ArchcarRequest = serde_json::from_str(legacy).unwrap();
        let ArchcarRequest::SendInput { delivery, .. } = decoded else {
            panic!("expected send input");
        };
        assert_eq!(delivery, ArchcarInputDelivery::Auto);

        let immediate = ArchcarRequest::SendInput {
            session_id: 9,
            input: "adjust course".to_owned(),
            visible_input: None,
            kind: ArchcarInputKind::User,
            delivery: ArchcarInputDelivery::Immediate,
        };
        let json = serde_json::to_string(&immediate).unwrap();
        assert!(json.contains("\"delivery\":\"immediate\""));
        assert_eq!(
            serde_json::from_str::<ArchcarRequest>(&json).unwrap(),
            immediate
        );
    }

    #[test]
    fn queued_chat_input_protocol_round_trips() {
        let request = ArchcarRequest::QueueChatInput {
            thread_id: 42,
            input: "run tests".to_owned(),
            visible_input: Some("visible run tests".to_owned()),
            kind: ArchcarInputKind::User,
            session_kind: SessionKind::CODEX,
            verbatim: false,
            from_agent: false,
        };
        let json = serde_json::to_string(&request).unwrap();
        assert!(json.contains("\"type\":\"queue_chat_input\""));
        assert_eq!(
            archcar_request_summary(&request),
            "queue_chat_input thread_id=42 kind=user session_kind=Codex chars=9"
        );
        assert_eq!(
            serde_json::from_str::<ArchcarRequest>(&json).unwrap(),
            request
        );

        let event = ArchcarEvent::ChatQueueUpdated { thread_id: 42 };
        assert_eq!(
            archcar_event_summary(&event),
            "chat_queue_updated thread_id=42"
        );
        assert_eq!(
            serde_json::from_str::<ArchcarEvent>(&serde_json::to_string(&event).unwrap()).unwrap(),
            event
        );

        for visible_input in [Some("visible run tests".to_owned()), None] {
            let queued = QueuedArchcarInput {
                id: 7,
                thread_id: 42,
                input: "run tests".to_owned(),
                visible_input: visible_input.clone(),
                kind: ArchcarInputKind::User,
                session_kind: SessionKind::CODEX,
                created_at: "2026-07-23T12:00:00Z".to_owned(),
                updated_at: "2026-07-23T12:00:01Z".to_owned(),
                editing_until: None,
            };
            let json = serde_json::to_string(&queued).unwrap();
            assert_eq!(
                serde_json::from_str::<QueuedArchcarInput>(&json).unwrap(),
                queued
            );

            let response = ArchcarResponse::QueuedChatInput {
                input: queued.clone(),
            };
            let json = serde_json::to_string(&response).unwrap();
            assert_eq!(
                serde_json::from_str::<ArchcarResponse>(&json).unwrap(),
                response
            );

            let list = ArchcarResponse::QueuedChatInputs {
                thread_id: 42,
                inputs: vec![queued],
            };
            let json = serde_json::to_string(&list).unwrap();
            assert_eq!(
                serde_json::from_str::<ArchcarResponse>(&json).unwrap(),
                list
            );
        }
    }

    #[test]
    fn request_summary_describes_and_round_trips_set_session_model() {
        let request = ArchcarRequest::SetSessionModel {
            session_id: 9,
            model: Some("gpt-5.6-terra".to_owned()),
        };

        assert_eq!(
            archcar_request_summary(&request),
            "set_session_model session_id=9 model=set"
        );
        let json = serde_json::to_string(&request).unwrap();
        assert!(json.contains("\"type\":\"set_session_model\""));
        let decoded: ArchcarRequest = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded, request);

        let reset = ArchcarRequest::SetSessionModel {
            session_id: 9,
            model: None,
        };
        assert_eq!(
            archcar_request_summary(&reset),
            "set_session_model session_id=9 model=default"
        );
        let json = serde_json::to_string(&reset).unwrap();
        assert!(!json.contains("\"model\""));
        let decoded: ArchcarRequest = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded, reset);
    }

    #[test]
    fn set_session_effort_and_permission_mode_requests_round_trip() {
        let effort = ArchcarRequest::SetSessionEffort {
            session_id: 7,
            effort: Some("high".to_owned()),
        };
        assert_eq!(
            archcar_request_summary(&effort),
            "set_session_effort session_id=7 effort=high"
        );
        let json = serde_json::to_string(&effort).unwrap();
        assert!(json.contains("\"type\":\"set_session_effort\""));
        assert_eq!(
            serde_json::from_str::<ArchcarRequest>(&json).unwrap(),
            effort
        );

        let permission = ArchcarRequest::SetSessionPermissionMode {
            session_id: 7,
            mode: "default".to_owned(),
        };
        assert_eq!(
            archcar_request_summary(&permission),
            "set_session_permission_mode session_id=7 mode=default"
        );
        let json = serde_json::to_string(&permission).unwrap();
        assert!(json.contains("\"type\":\"set_session_permission_mode\""));
        assert_eq!(
            serde_json::from_str::<ArchcarRequest>(&json).unwrap(),
            permission
        );

        // Thread-scoped, so it reaches a thread with no session running.
        let approval = ArchcarRequest::SetChatApprovalMode {
            thread_id: 12,
            mode: "default".to_owned(),
        };
        assert_eq!(
            archcar_request_summary(&approval),
            "set_chat_approval_mode thread_id=12 mode=default"
        );
        let json = serde_json::to_string(&approval).unwrap();
        assert!(json.contains("\"type\":\"set_chat_approval_mode\""));
        assert_eq!(
            serde_json::from_str::<ArchcarRequest>(&json).unwrap(),
            approval
        );
    }

    #[test]
    fn set_session_fast_mode_request_round_trips() {
        let enabled = ArchcarRequest::SetSessionFastMode {
            session_id: 7,
            fast_mode: true,
        };
        assert_eq!(
            archcar_request_summary(&enabled),
            "set_session_fast_mode session_id=7 fast=true"
        );
        let json = serde_json::to_string(&enabled).unwrap();
        assert!(json.contains("\"type\":\"set_session_fast_mode\""));
        assert_eq!(
            serde_json::from_str::<ArchcarRequest>(&json).unwrap(),
            enabled
        );

        let disabled = ArchcarRequest::SetSessionFastMode {
            session_id: 7,
            fast_mode: false,
        };
        assert_eq!(
            archcar_request_summary(&disabled),
            "set_session_fast_mode session_id=7 fast=false"
        );
        let json = serde_json::to_string(&disabled).unwrap();
        assert_eq!(
            serde_json::from_str::<ArchcarRequest>(&json).unwrap(),
            disabled
        );
    }

    #[test]
    fn request_summary_describes_resize_session() {
        let request = ArchcarRequest::ResizeSession {
            session_id: 9,
            rows: 33,
            cols: 111,
        };

        assert_eq!(
            archcar_request_summary(&request),
            "resize_session session_id=9 rows=33 cols=111"
        );
    }

    #[test]
    fn provider_interaction_protocol_round_trips_and_summarizes_without_bodies() {
        let request = ArchcarRequest::RegisterProviderInteraction {
            interaction: ProviderInteractionDraft {
                provider_key: "claude".to_owned(),
                workspace: "berlin".to_owned(),
                thread_id: 7,
                session_id: 11,
                native_session_id: Some("session-1".to_owned()),
                native_id: "tool-1".to_owned(),
                kind: ProviderInteractionKind::UserQuestion,
                title: "Question".to_owned(),
                detail: "secret detail".to_owned(),
                questions: Vec::new(),
                auto_resolution_ms: None,
                native_request: serde_json::json!({"prompt":"secret"}),
            },
        };

        let summary = archcar_request_summary(&request);
        assert!(summary.contains("register_provider_interaction"));
        assert!(summary.contains("request_bytes="));
        assert!(!summary.contains("secret"));

        let json = serde_json::to_string(&request).unwrap();
        assert_eq!(
            serde_json::from_str::<ArchcarRequest>(&json).unwrap(),
            request
        );

        let resolve = ArchcarRequest::ResolveProviderInteraction {
            interaction_id: "interaction-1".to_owned(),
            resolution: ProviderInteractionResolution::Deny {
                reason: Some("contains secret token".to_owned()),
            },
        };
        let resolve_summary = archcar_request_summary(&resolve);
        assert!(resolve_summary.contains("interaction-1"));
        assert!(resolve_summary.contains("resolution=deny"));
        assert!(resolve_summary.contains("denial_reason_chars="));
        assert!(!resolve_summary.contains("secret"));
    }

    #[test]
    fn workspace_git_changed_round_trips_and_summarizes() {
        let event = ArchcarEvent::WorkspaceGitChanged {
            workspace: "berlin".to_owned(),
        };
        let json = serde_json::to_string(&event).unwrap();
        assert_eq!(
            json,
            r#"{"type":"workspace_git_changed","workspace":"berlin"}"#
        );
        assert_eq!(serde_json::from_str::<ArchcarEvent>(&json).unwrap(), event);
        assert_eq!(
            archcar_event_summary(&event),
            "workspace_git_changed workspace=berlin"
        );
    }

    #[test]
    fn provider_interaction_event_summary_reports_identity_and_status() {
        let interaction = ProviderInteractionRecord {
            id: "interaction-1".to_owned(),
            provider_key: "claude".to_owned(),
            workspace: "berlin".to_owned(),
            thread_id: 7,
            session_id: 11,
            native_session_id: None,
            native_id: "tool-1".to_owned(),
            kind: ProviderInteractionKind::Permission,
            title: "Permission".to_owned(),
            detail: "secret".to_owned(),
            questions: Vec::new(),
            plan_path: None,
            auto_resolution_ms: None,
            native_request: serde_json::json!({"secret": true}),
            request_fingerprint: "abc".to_owned(),
            status: ProviderInteractionStatus::Pending,
            resolution: None,
            native_response: None,
            error: None,
            created_at: "1".to_owned(),
            resolved_at: None,
            consumed_at: None,
        };
        let event = ArchcarEvent::ProviderInteractionRequested {
            interaction: interaction.clone(),
        };

        let summary = archcar_event_summary(&event);
        assert!(summary.contains("interaction-1"));
        assert!(summary.contains("Pending"));
        assert!(!summary.contains("secret"));
        assert_eq!(
            serde_json::from_str::<ArchcarEvent>(&serde_json::to_string(&event).unwrap()).unwrap(),
            event
        );
    }

    #[test]
    fn lifecycle_requests_round_trip_and_summarize() {
        let cases: Vec<(ArchcarRequest, &str, &str)> = vec![
            (
                ArchcarRequest::AddRepository {
                    path: "/tmp/repo".to_owned(),
                    name: Some("repo".to_owned()),
                    remote_name: None,
                    default_branch: None,
                    workspace_parent: None,
                },
                "\"type\":\"add_repository\"",
                "add_repository path=/tmp/repo name=repo",
            ),
            (
                ArchcarRequest::CloneRepository {
                    url: "git@example.com:o/r.git".to_owned(),
                    dest: "/tmp/r".to_owned(),
                    name: None,
                },
                "\"type\":\"clone_repository\"",
                "clone_repository url=git@example.com:o/r.git dest=/tmp/r",
            ),
            (
                ArchcarRequest::CreateWorkspace {
                    repository: "repo".to_owned(),
                    name: "ws".to_owned(),
                    branch: "feature".to_owned(),
                    base_ref: Some("main".to_owned()),
                },
                "\"type\":\"create_workspace\"",
                "create_workspace repository=repo name=ws branch=feature base=main",
            ),
            (
                ArchcarRequest::CreateWorkspaceFromPrompt {
                    repository: "repo".to_owned(),
                    prompt: "do the thing".to_owned(),
                    name: None,
                    branch: None,
                    base_ref: None,
                },
                "\"type\":\"create_workspace_from_prompt\"",
                "create_workspace_from_prompt repository=repo name=<derived>",
            ),
            (
                ArchcarRequest::CreateWorkspaceFromIssue {
                    repository: "repo".to_owned(),
                    issue_number: 42,
                    branch_prefix: None,
                },
                "\"type\":\"create_workspace_from_issue\"",
                "create_workspace_from_issue repository=repo issue=42",
            ),
            (
                ArchcarRequest::CreateWorkspaceFromLinear {
                    repository: "repo".to_owned(),
                    issue_id: "ENG-123".to_owned(),
                    name: None,
                    branch: None,
                    base_ref: None,
                },
                "\"type\":\"create_workspace_from_linear\"",
                "create_workspace_from_linear repository=repo issue_id=ENG-123 name=<derived>",
            ),
            (
                ArchcarRequest::CreateWorkspaceFromPullRequest {
                    repository: "repo".to_owned(),
                    pr_number: 7,
                    name: None,
                    branch: None,
                },
                "\"type\":\"create_workspace_from_pull_request\"",
                "create_workspace_from_pull_request repository=repo pr=7",
            ),
            (
                ArchcarRequest::CreateWorkspaceFromLinear {
                    repository: "repo".to_owned(),
                    issue_id: "ARC-123".to_owned(),
                    name: None,
                    branch: None,
                    base_ref: None,
                },
                "\"type\":\"create_workspace_from_linear\"",
                "create_workspace_from_linear repository=repo issue_id=ARC-123 name=<derived>",
            ),
            (
                ArchcarRequest::ArchiveWorkspace {
                    workspace: "ws".to_owned(),
                    remove_worktree: false,
                },
                "\"type\":\"archive_workspace\"",
                "archive_workspace workspace=ws remove_worktree=false",
            ),
            (
                ArchcarRequest::RestoreWorkspace {
                    workspace: "ws".to_owned(),
                },
                "\"type\":\"restore_workspace\"",
                "restore_workspace workspace=ws",
            ),
            (
                ArchcarRequest::RenameWorkspace {
                    workspace: "ws".to_owned(),
                    new_name: "ws2".to_owned(),
                },
                "\"type\":\"rename_workspace\"",
                "rename_workspace workspace=ws new_name=ws2",
            ),
            (
                ArchcarRequest::DuplicateWorkspace {
                    workspace: "ws".to_owned(),
                    new_name: "ws-copy".to_owned(),
                    branch: None,
                },
                "\"type\":\"duplicate_workspace\"",
                "duplicate_workspace workspace=ws new_name=ws-copy",
            ),
            (
                ArchcarRequest::DeleteWorkspace {
                    workspace: "ws".to_owned(),
                    remove_worktree: true,
                    delete_branch: false,
                },
                "\"type\":\"delete_workspace\"",
                "delete_workspace workspace=ws remove_worktree=true delete_branch=false",
            ),
        ];

        for (request, type_tag, summary) in cases {
            let json = serde_json::to_string(&request).unwrap();
            assert!(json.contains(type_tag), "missing {type_tag} in {json}");
            assert_eq!(
                serde_json::from_str::<ArchcarRequest>(&json).unwrap(),
                request
            );
            assert_eq!(archcar_request_summary(&request), summary);
        }
    }

    #[test]
    fn file_and_settings_requests_round_trip_and_summarize() {
        let cases: Vec<(ArchcarRequest, &str, &str)> = vec![
            (
                ArchcarRequest::SearchWorkspaceText {
                    workspace: "ws".to_owned(),
                    query: TextSearchQuery {
                        text: "secret".to_owned(),
                        ..TextSearchQuery::default()
                    },
                    place: None,
                },
                "\"type\":\"search_workspace_text\"",
                "search_workspace_text workspace=ws chars=6",
            ),
            (
                ArchcarRequest::ReadWorkspaceFile {
                    workspace: "ws".to_owned(),
                    path: "src/a.rs".to_owned(),
                },
                "\"type\":\"read_workspace_file\"",
                "read_workspace_file workspace=ws path=src/a.rs",
            ),
            (
                ArchcarRequest::WriteWorkspaceFile {
                    workspace: "ws".to_owned(),
                    path: "src/a.rs".to_owned(),
                    content: "hello".to_owned(),
                },
                "\"type\":\"write_workspace_file\"",
                "write_workspace_file workspace=ws path=src/a.rs bytes=5",
            ),
            (
                ArchcarRequest::GetSettingsSource {
                    repository: Some("repo".to_owned()),
                    layer: Some("local".to_owned()),
                },
                "\"type\":\"get_settings_source\"",
                "get_settings_source repository=repo layer=local",
            ),
            (
                ArchcarRequest::GetSettingsSource {
                    repository: None,
                    layer: None,
                },
                "\"type\":\"get_settings_source\"",
                "get_settings_source repository=<global> layer=<default>",
            ),
            (
                ArchcarRequest::SaveSettings {
                    repository: None,
                    layer: None,
                    toml: "x = 1".to_owned(),
                },
                "\"type\":\"save_settings\"",
                "save_settings repository=<global> layer=<default> bytes=5",
            ),
        ];

        for (request, type_tag, summary) in cases {
            let json = serde_json::to_string(&request).unwrap();
            assert!(json.contains(type_tag), "missing {type_tag} in {json}");
            assert_eq!(
                serde_json::from_str::<ArchcarRequest>(&json).unwrap(),
                request
            );
            assert_eq!(archcar_request_summary(&request), summary);
        }
    }

    #[test]
    fn run_script_requests_and_responses_round_trip_and_summarize() {
        let requests: Vec<(ArchcarRequest, &str, &str)> = vec![
            (
                ArchcarRequest::RunWorkspaceScript {
                    workspace: "ws".to_owned(),
                },
                "\"type\":\"run_workspace_script\"",
                "run_workspace_script workspace=ws",
            ),
            (
                ArchcarRequest::StopWorkspaceScript {
                    workspace: "ws".to_owned(),
                },
                "\"type\":\"stop_workspace_script\"",
                "stop_workspace_script workspace=ws",
            ),
            (
                ArchcarRequest::GetRunLog {
                    workspace: "ws".to_owned(),
                },
                "\"type\":\"get_run_log\"",
                "get_run_log workspace=ws",
            ),
        ];
        for (request, type_tag, summary) in requests {
            let json = serde_json::to_string(&request).unwrap();
            assert!(json.contains(type_tag), "missing {type_tag} in {json}");
            assert_eq!(
                serde_json::from_str::<ArchcarRequest>(&json).unwrap(),
                request
            );
            assert_eq!(archcar_request_summary(&request), summary);
        }

        let responses: Vec<(ArchcarResponse, &str, &str)> = vec![
            (
                ArchcarResponse::RunScriptStarted {
                    workspace: "ws".to_owned(),
                    pid: 4321,
                    log_path: "/tmp/run.log".to_owned(),
                },
                "\"type\":\"run_script_started\"",
                "run_script_started workspace=ws pid=4321 log=/tmp/run.log",
            ),
            (
                ArchcarResponse::RunScriptStopped {
                    workspace: "ws".to_owned(),
                    pid: 4321,
                },
                "\"type\":\"run_script_stopped\"",
                "run_script_stopped workspace=ws pid=4321",
            ),
            (
                ArchcarResponse::RunLog {
                    workspace: "ws".to_owned(),
                    log: "hello".to_owned(),
                },
                "\"type\":\"run_log\"",
                "run_log workspace=ws bytes=5",
            ),
        ];
        for (response, type_tag, summary) in responses {
            let json = serde_json::to_string(&response).unwrap();
            assert!(json.contains(type_tag), "missing {type_tag} in {json}");
            assert_eq!(
                serde_json::from_str::<ArchcarResponse>(&json).unwrap(),
                response
            );
            assert_eq!(archcar_response_summary(&response), summary);
        }
    }

    #[test]
    fn workspace_timeline_round_trips_and_summarizes() {
        let req = ArchcarRequest::ListWorkspaceTimeline {
            workspace: "ws".to_owned(),
        };
        assert_eq!(
            serde_json::from_str::<ArchcarRequest>(&serde_json::to_string(&req).unwrap()).unwrap(),
            req
        );
        assert_eq!(
            archcar_request_summary(&req),
            "list_workspace_timeline workspace=ws"
        );

        let resp = ArchcarResponse::WorkspaceTimeline {
            workspace: "ws".to_owned(),
            events: vec![ArchcarTimelineEvent {
                id: 3,
                kind: "commit.created".to_owned(),
                summary: "Committed staged changes".to_owned(),
                created_at: "2026-08-06T00:00:00Z".to_owned(),
            }],
        };
        assert_eq!(
            serde_json::from_str::<ArchcarResponse>(&serde_json::to_string(&resp).unwrap())
                .unwrap(),
            resp
        );
        assert_eq!(
            archcar_response_summary(&resp),
            "workspace_timeline workspace=ws count=1"
        );

        let creq = ArchcarRequest::ListWorkspaceConflicts {
            workspace: "ws".to_owned(),
        };
        assert_eq!(
            serde_json::from_str::<ArchcarRequest>(&serde_json::to_string(&creq).unwrap()).unwrap(),
            creq
        );
        assert_eq!(
            archcar_request_summary(&creq),
            "list_workspace_conflicts workspace=ws"
        );
        let cresp = ArchcarResponse::WorkspaceConflicts {
            workspace: "ws".to_owned(),
            conflicts: vec![ArchcarWorkspaceConflict {
                workspace: "sibling".to_owned(),
                files: vec!["a.rs".to_owned(), "b.rs".to_owned()],
            }],
        };
        assert_eq!(
            serde_json::from_str::<ArchcarResponse>(&serde_json::to_string(&cresp).unwrap())
                .unwrap(),
            cresp
        );
        assert_eq!(
            archcar_response_summary(&cresp),
            "workspace_conflicts workspace=ws count=1"
        );

        let lreq = ArchcarRequest::ListLinkedDirectories {
            workspace: "ws".to_owned(),
        };
        assert_eq!(
            serde_json::from_str::<ArchcarRequest>(&serde_json::to_string(&lreq).unwrap()).unwrap(),
            lreq
        );
        assert_eq!(
            archcar_request_summary(&lreq),
            "list_linked_directories workspace=ws"
        );
        let lresp = ArchcarResponse::LinkedDirectories {
            workspace: "ws".to_owned(),
            directories: vec![ArchcarLinkedDirectory {
                target_workspace: "sib".to_owned(),
                link_path: ".context/linked-directories/sib".to_owned(),
                created_at: "2026-08-06T00:00:00Z".to_owned(),
            }],
        };
        assert_eq!(
            serde_json::from_str::<ArchcarResponse>(&serde_json::to_string(&lresp).unwrap())
                .unwrap(),
            lresp
        );
        assert_eq!(
            archcar_response_summary(&lresp),
            "linked_directories workspace=ws count=1"
        );
    }

    #[test]
    fn existing_scope_values_still_deserialize_from_their_plain_strings() {
        // Adding the Commit variant must not change the wire shape of the two
        // scopes that already shipped, or older clients break.
        assert_eq!(
            serde_json::from_str::<WorkspaceChangeScope>("\"all\"").unwrap(),
            WorkspaceChangeScope::All
        );
        assert_eq!(
            serde_json::from_str::<WorkspaceChangeScope>("\"uncommitted\"").unwrap(),
            WorkspaceChangeScope::Uncommitted
        );
    }

    #[test]
    fn commit_scope_round_trips() {
        let scope = WorkspaceChangeScope::Commit {
            sha: "abc123".to_owned(),
        };
        assert_eq!(
            serde_json::from_str::<WorkspaceChangeScope>(&serde_json::to_string(&scope).unwrap())
                .unwrap(),
            scope
        );
        assert_eq!(scope.label(), "commit:abc123");
    }

    #[test]
    fn workspace_diff_request_defaults_to_the_all_scope() {
        // A client that predates the scope field must keep its old behaviour.
        let req: ArchcarRequest =
            serde_json::from_str(r#"{"type":"get_workspace_diff","workspace":"ws"}"#).unwrap();
        assert_eq!(
            req,
            ArchcarRequest::GetWorkspaceDiff {
                workspace: "ws".to_owned(),
                path: None,
                scope: WorkspaceChangeScope::All,
                ignore_whitespace: false,
            }
        );
    }

    #[test]
    fn scoped_workspace_diff_request_round_trips_and_summarizes() {
        let req = ArchcarRequest::GetWorkspaceDiff {
            workspace: "ws".to_owned(),
            path: Some("src/main.rs".to_owned()),
            scope: WorkspaceChangeScope::Commit {
                sha: "abc123".to_owned(),
            },
            ignore_whitespace: true,
        };
        assert_eq!(
            serde_json::from_str::<ArchcarRequest>(&serde_json::to_string(&req).unwrap()).unwrap(),
            req
        );
        assert_eq!(
            archcar_request_summary(&req),
            "get_workspace_diff workspace=ws path=src/main.rs scope=commit:abc123"
        );
    }

    #[test]
    fn recent_commits_round_trips_and_summarizes() {
        let req = ArchcarRequest::GetRecentCommits {
            workspace: "ws".to_owned(),
            limit: Some(10),
        };
        assert_eq!(
            serde_json::from_str::<ArchcarRequest>(&serde_json::to_string(&req).unwrap()).unwrap(),
            req
        );
        assert_eq!(
            archcar_request_summary(&req),
            "get_recent_commits workspace=ws limit=10"
        );
        let req_default = ArchcarRequest::GetRecentCommits {
            workspace: "ws".to_owned(),
            limit: None,
        };
        assert_eq!(
            archcar_request_summary(&req_default),
            "get_recent_commits workspace=ws limit=<default>"
        );

        let resp = ArchcarResponse::RecentCommits {
            workspace: "ws".to_owned(),
            log: "abc123 msg".to_owned(),
        };
        assert_eq!(
            serde_json::from_str::<ArchcarResponse>(&serde_json::to_string(&resp).unwrap())
                .unwrap(),
            resp
        );
        assert_eq!(
            archcar_response_summary(&resp),
            "recent_commits workspace=ws bytes=10"
        );

        let draft_req = ArchcarRequest::GetCommitMessageDraft {
            workspace: "ws".to_owned(),
        };
        assert_eq!(
            serde_json::from_str::<ArchcarRequest>(&serde_json::to_string(&draft_req).unwrap())
                .unwrap(),
            draft_req
        );
        assert_eq!(
            archcar_request_summary(&draft_req),
            "get_commit_message_draft workspace=ws"
        );
        let draft_resp = ArchcarResponse::CommitMessageDraft {
            workspace: "ws".to_owned(),
            message: "update".to_owned(),
        };
        assert_eq!(
            serde_json::from_str::<ArchcarResponse>(&serde_json::to_string(&draft_resp).unwrap())
                .unwrap(),
            draft_resp
        );
        assert_eq!(
            archcar_response_summary(&draft_resp),
            "commit_message_draft workspace=ws bytes=6"
        );

        let show_req = ArchcarRequest::GetCommitDiff {
            workspace: "ws".to_owned(),
            commit: "abc123".to_owned(),
            path: None,
        };
        assert_eq!(
            serde_json::from_str::<ArchcarRequest>(&serde_json::to_string(&show_req).unwrap())
                .unwrap(),
            show_req
        );
        assert_eq!(
            archcar_request_summary(&show_req),
            "get_commit_diff workspace=ws commit=abc123 path=*"
        );
        let show_resp = ArchcarResponse::CommitDiff {
            workspace: "ws".to_owned(),
            commit: "abc123".to_owned(),
            diff: "patch".to_owned(),
        };
        assert_eq!(
            serde_json::from_str::<ArchcarResponse>(&serde_json::to_string(&show_resp).unwrap())
                .unwrap(),
            show_resp
        );
        assert_eq!(
            archcar_response_summary(&show_resp),
            "commit_diff workspace=ws commit=abc123 bytes=5"
        );
    }

    #[test]
    fn spotlight_round_trips_and_summarizes() {
        for (req, summary) in [
            (
                ArchcarRequest::GetSpotlightStatus {
                    workspace: "ws".to_owned(),
                },
                "get_spotlight_status workspace=ws",
            ),
            (
                ArchcarRequest::StartSpotlight {
                    workspace: "ws".to_owned(),
                },
                "start_spotlight workspace=ws",
            ),
            (
                ArchcarRequest::StopSpotlight {
                    workspace: "ws".to_owned(),
                },
                "stop_spotlight workspace=ws",
            ),
        ] {
            assert_eq!(
                serde_json::from_str::<ArchcarRequest>(&serde_json::to_string(&req).unwrap())
                    .unwrap(),
                req
            );
            assert_eq!(archcar_request_summary(&req), summary);
        }
        let resp = ArchcarResponse::SpotlightStatus {
            workspace: "ws".to_owned(),
            active: true,
            status: Some("active".to_owned()),
            started_at: Some("123".to_owned()),
        };
        assert_eq!(
            serde_json::from_str::<ArchcarResponse>(&serde_json::to_string(&resp).unwrap())
                .unwrap(),
            resp
        );
        assert_eq!(
            archcar_response_summary(&resp),
            "spotlight_status workspace=ws active=true"
        );
    }

    #[test]
    fn next_ship_step_round_trips_with_its_details() {
        let resp = ArchcarResponse::NextShipStep {
            workspace: "ws".to_owned(),
            step: crate::ship::NextStep::RerunChecks {
                checks: vec!["mac".to_owned()],
                runs: vec![5],
            },
            text: "again".to_owned(),
        };
        let json = serde_json::to_value(&resp).unwrap();
        assert_eq!(json["step"]["step"], "rerun_checks");
        assert_eq!(json["step"]["runs"][0], 5);
        assert_eq!(
            serde_json::from_value::<ArchcarResponse>(json).unwrap(),
            resp
        );
    }

    #[test]
    fn pull_request_readiness_round_trips_and_summarizes() {
        let req = ArchcarRequest::GetPullRequestReadiness {
            workspace: "ws".to_owned(),
        };
        assert_eq!(
            serde_json::from_str::<ArchcarRequest>(&serde_json::to_string(&req).unwrap()).unwrap(),
            req
        );
        assert_eq!(
            archcar_request_summary(&req),
            "get_pull_request_readiness workspace=ws"
        );
        let resp = ArchcarResponse::PullRequestReadiness {
            workspace: "ws".to_owned(),
            text: "ready".to_owned(),
        };
        assert_eq!(
            serde_json::from_str::<ArchcarResponse>(&serde_json::to_string(&resp).unwrap())
                .unwrap(),
            resp
        );
        assert_eq!(
            archcar_response_summary(&resp),
            "pull_request_readiness workspace=ws bytes=5"
        );
    }

    #[test]
    fn commit_workspace_changes_round_trips_and_summarizes() {
        let req = ArchcarRequest::CommitWorkspaceChanges {
            workspace: "ws".to_owned(),
            message: "hello".to_owned(),
            stage_all: true,
        };
        assert_eq!(
            serde_json::from_str::<ArchcarRequest>(&serde_json::to_string(&req).unwrap()).unwrap(),
            req
        );
        assert_eq!(
            archcar_request_summary(&req),
            "commit_workspace_changes workspace=ws stage_all=true bytes=5"
        );

        let resp = ArchcarResponse::WorkspaceCommitted {
            workspace: "ws".to_owned(),
            output: "1 file changed".to_owned(),
        };
        assert_eq!(
            serde_json::from_str::<ArchcarResponse>(&serde_json::to_string(&resp).unwrap())
                .unwrap(),
            resp
        );
        assert_eq!(
            archcar_response_summary(&resp),
            "workspace_committed workspace=ws bytes=14"
        );
    }

    #[test]
    fn repository_branches_round_trips_and_summarizes() {
        let req = ArchcarRequest::ListRepositoryBranches {
            repository: "repo".to_owned(),
        };
        assert_eq!(
            serde_json::from_str::<ArchcarRequest>(&serde_json::to_string(&req).unwrap()).unwrap(),
            req
        );
        assert_eq!(
            archcar_request_summary(&req),
            "list_repository_branches repository=repo"
        );

        let resp = ArchcarResponse::RepositoryBranches {
            repository: "repo".to_owned(),
            branches: vec!["main".to_owned(), "dev".to_owned()],
        };
        assert_eq!(
            serde_json::from_str::<ArchcarResponse>(&serde_json::to_string(&resp).unwrap())
                .unwrap(),
            resp
        );
        assert_eq!(
            archcar_response_summary(&resp),
            "repository_branches repository=repo count=2"
        );
    }

    #[test]
    fn prompt_pack_list_round_trips_and_summarizes() {
        let req = ArchcarRequest::ListPromptPacks {
            repository: "repo".to_owned(),
        };
        assert_eq!(
            serde_json::from_str::<ArchcarRequest>(&serde_json::to_string(&req).unwrap()).unwrap(),
            req
        );
        assert_eq!(
            archcar_request_summary(&req),
            "list_prompt_packs repository=repo"
        );

        let set_req = ArchcarRequest::SetActivePromptPack {
            repository: "repo".to_owned(),
            pack: "rust".to_owned(),
        };
        assert_eq!(
            serde_json::from_str::<ArchcarRequest>(&serde_json::to_string(&set_req).unwrap())
                .unwrap(),
            set_req
        );
        assert_eq!(
            archcar_request_summary(&set_req),
            "set_active_prompt_pack repository=repo pack=rust"
        );

        let resp = ArchcarResponse::PromptPacks {
            repository: "repo".to_owned(),
            packs: vec!["default".to_owned(), "rust".to_owned()],
            active: Some("rust".to_owned()),
        };
        assert_eq!(
            serde_json::from_str::<ArchcarResponse>(&serde_json::to_string(&resp).unwrap())
                .unwrap(),
            resp
        );
        assert_eq!(
            archcar_response_summary(&resp),
            "prompt_packs repository=repo count=2 active=rust"
        );
    }

    #[test]
    fn check_requests_and_responses_round_trip_and_summarize() {
        let list_req = ArchcarRequest::ListWorkspaceChecks {
            workspace: "ws".to_owned(),
        };
        assert_eq!(
            serde_json::from_str::<ArchcarRequest>(&serde_json::to_string(&list_req).unwrap())
                .unwrap(),
            list_req
        );
        assert_eq!(
            archcar_request_summary(&list_req),
            "list_workspace_checks workspace=ws"
        );

        let run_req = ArchcarRequest::RunWorkspaceCheck {
            workspace: "ws".to_owned(),
            key: "lint".to_owned(),
        };
        assert_eq!(
            serde_json::from_str::<ArchcarRequest>(&serde_json::to_string(&run_req).unwrap())
                .unwrap(),
            run_req
        );
        assert_eq!(
            archcar_request_summary(&run_req),
            "run_workspace_check workspace=ws key=lint"
        );

        let checks_resp = ArchcarResponse::WorkspaceChecks {
            workspace: "ws".to_owned(),
            checks: vec![ArchcarConfiguredCheck {
                key: "lint".to_owned(),
                label: "Lint".to_owned(),
                command: "npm run lint".to_owned(),
            }],
        };
        assert_eq!(
            serde_json::from_str::<ArchcarResponse>(&serde_json::to_string(&checks_resp).unwrap())
                .unwrap(),
            checks_resp
        );
        assert_eq!(
            archcar_response_summary(&checks_resp),
            "workspace_checks workspace=ws count=1"
        );

        let started = ArchcarResponse::CheckStarted {
            workspace: "ws".to_owned(),
            key: "lint".to_owned(),
            pid: 9,
            log_path: "/t/c.log".to_owned(),
        };
        assert_eq!(
            serde_json::from_str::<ArchcarResponse>(&serde_json::to_string(&started).unwrap())
                .unwrap(),
            started
        );
        assert_eq!(
            archcar_response_summary(&started),
            "check_started workspace=ws key=lint pid=9 log=/t/c.log"
        );

        let log_req = ArchcarRequest::GetCheckLog {
            workspace: "ws".to_owned(),
        };
        assert_eq!(
            serde_json::from_str::<ArchcarRequest>(&serde_json::to_string(&log_req).unwrap())
                .unwrap(),
            log_req
        );
        assert_eq!(
            archcar_request_summary(&log_req),
            "get_check_log workspace=ws"
        );

        let log_resp = ArchcarResponse::CheckLog {
            workspace: "ws".to_owned(),
            log: "hello".to_owned(),
        };
        assert_eq!(
            serde_json::from_str::<ArchcarResponse>(&serde_json::to_string(&log_resp).unwrap())
                .unwrap(),
            log_resp
        );
        assert_eq!(
            archcar_response_summary(&log_resp),
            "check_log workspace=ws bytes=5"
        );
    }

    #[test]
    fn file_and_settings_responses_round_trip_and_summarize() {
        let cases: Vec<(ArchcarResponse, &str, &str)> = vec![
            (
                ArchcarResponse::WorkspaceFileContent {
                    workspace: "ws".to_owned(),
                    path: "a.rs".to_owned(),
                    content: "hello".to_owned(),
                },
                "\"type\":\"workspace_file_content\"",
                "workspace_file_content workspace=ws path=a.rs bytes=5",
            ),
            (
                ArchcarResponse::WorkspaceFileWritten {
                    workspace: "ws".to_owned(),
                    path: "a.rs".to_owned(),
                },
                "\"type\":\"workspace_file_written\"",
                "workspace_file_written workspace=ws path=a.rs",
            ),
            (
                ArchcarResponse::SettingsSource {
                    scope: "global".to_owned(),
                    layer: "global".to_owned(),
                    toml: "x = 1".to_owned(),
                },
                "\"type\":\"settings_source\"",
                "settings_source scope=global layer=global bytes=5",
            ),
            (
                ArchcarResponse::SettingsSaved {
                    scope: "repo".to_owned(),
                    layer: "local".to_owned(),
                },
                "\"type\":\"settings_saved\"",
                "settings_saved scope=repo layer=local",
            ),
        ];

        for (response, type_tag, summary) in cases {
            let json = serde_json::to_string(&response).unwrap();
            assert!(json.contains(type_tag), "missing {type_tag} in {json}");
            assert_eq!(
                serde_json::from_str::<ArchcarResponse>(&json).unwrap(),
                response
            );
            assert_eq!(archcar_response_summary(&response), summary);
        }
    }

    #[test]
    fn branch_pr_review_requests_round_trip_and_summarize() {
        let cases: Vec<(ArchcarRequest, &str, &str)> = vec![
            (
                ArchcarRequest::CreateBranch {
                    workspace: "ws".to_owned(),
                    branch: "feat".to_owned(),
                },
                "\"type\":\"create_branch\"",
                "create_branch workspace=ws branch=feat",
            ),
            (
                ArchcarRequest::ContinueOnNewBranch {
                    workspace: "ws".to_owned(),
                    branch: None,
                },
                "\"type\":\"continue_on_new_branch\"",
                "continue_on_new_branch workspace=ws branch=-",
            ),
            (
                ArchcarRequest::CheckoutBranch {
                    workspace: "ws".to_owned(),
                    branch: "feat".to_owned(),
                },
                "\"type\":\"checkout_branch\"",
                "checkout_branch workspace=ws branch=feat",
            ),
            (
                ArchcarRequest::RenameWorkspaceBranch {
                    workspace: "ws".to_owned(),
                    new_branch: "feat2".to_owned(),
                },
                "\"type\":\"rename_workspace_branch\"",
                "rename_workspace_branch workspace=ws new_branch=feat2",
            ),
            (
                ArchcarRequest::DeleteBranch {
                    workspace: "ws".to_owned(),
                    branch: "old".to_owned(),
                },
                "\"type\":\"delete_branch\"",
                "delete_branch workspace=ws branch=old",
            ),
            (
                ArchcarRequest::PushBranch {
                    workspace: "ws".to_owned(),
                    force: false,
                },
                "\"type\":\"push_branch\"",
                "push_branch workspace=ws force=false",
            ),
            (
                ArchcarRequest::PushBranch {
                    workspace: "ws".to_owned(),
                    force: true,
                },
                "\"type\":\"push_branch\"",
                "push_branch workspace=ws force=true",
            ),
            (
                ArchcarRequest::RefreshPullRequest {
                    workspace: "ws".to_owned(),
                },
                "\"type\":\"refresh_pull_request\"",
                "refresh_pull_request workspace=ws",
            ),
            (
                ArchcarRequest::ResolveReviewThread {
                    workspace: "ws".to_owned(),
                    thread_id: "T_123".to_owned(),
                    resolved: true,
                },
                "\"type\":\"resolve_review_thread\"",
                "resolve_review_thread workspace=ws thread_id=T_123 resolved=true",
            ),
            (
                ArchcarRequest::MergePullRequest {
                    workspace: "ws".to_owned(),
                    method: Some("squash".to_owned()),
                },
                "\"type\":\"merge_pull_request\"",
                "merge_pull_request workspace=ws method=squash",
            ),
            (
                ArchcarRequest::AddReviewComment {
                    workspace: "ws".to_owned(),
                    file_path: "src/lib.rs".to_owned(),
                    line_number: Some(12),
                    end_line: None,
                    body: "nit".to_owned(),
                },
                "\"type\":\"add_review_comment\"",
                "add_review_comment workspace=ws file=src/lib.rs line=12 chars=3",
            ),
            (
                ArchcarRequest::DeleteCheckpoint {
                    workspace: "ws".to_owned(),
                    checkpoint_id: 5,
                },
                "\"type\":\"delete_checkpoint\"",
                "delete_checkpoint workspace=ws checkpoint_id=5",
            ),
            (
                ArchcarRequest::LinkWorkspaceDirectory {
                    workspace: "ws".to_owned(),
                    target: "other".to_owned(),
                },
                "\"type\":\"link_workspace_directory\"",
                "link_workspace_directory workspace=ws target=other",
            ),
            (
                ArchcarRequest::UnlinkWorkspaceDirectory {
                    workspace: "ws".to_owned(),
                    target: "other".to_owned(),
                },
                "\"type\":\"unlink_workspace_directory\"",
                "unlink_workspace_directory workspace=ws target=other",
            ),
            (
                ArchcarRequest::SetDefaultAgentProvider {
                    workspace: "ws".to_owned(),
                    provider: "codex".to_owned(),
                },
                "\"type\":\"set_default_agent_provider\"",
                "set_default_agent_provider workspace=ws provider=codex",
            ),
        ];
        for (request, type_tag, summary) in cases {
            let json = serde_json::to_string(&request).unwrap();
            assert!(json.contains(type_tag), "missing {type_tag} in {json}");
            assert_eq!(
                serde_json::from_str::<ArchcarRequest>(&json).unwrap(),
                request
            );
            assert_eq!(archcar_request_summary(&request), summary);
        }
    }

    #[test]
    fn lifecycle_responses_round_trip_and_summarize() {
        let cases: Vec<(ArchcarResponse, &str)> = vec![
            (
                ArchcarResponse::RepositoryAdded {
                    name: "repo".to_owned(),
                },
                "repository_added name=repo",
            ),
            (
                ArchcarResponse::WorkspaceCreated {
                    name: "ws".to_owned(),
                    warning: None,
                },
                "workspace_created name=ws",
            ),
            (
                ArchcarResponse::WorkspaceUpdated {
                    name: "ws".to_owned(),
                },
                "workspace_updated name=ws",
            ),
            (
                ArchcarResponse::WorkspaceRemoved {
                    name: "ws".to_owned(),
                },
                "workspace_removed name=ws",
            ),
        ];
        for (response, summary) in cases {
            let json = serde_json::to_string(&response).unwrap();
            assert_eq!(
                serde_json::from_str::<ArchcarResponse>(&json).unwrap(),
                response
            );
            assert_eq!(archcar_response_summary(&response), summary);
        }
    }

    #[test]
    fn workspace_run_scripts_protocol_round_trips_without_logging_commands() {
        let request = ArchcarRequest::GetWorkspaceRunScripts {
            workspace: "berlin".to_owned(),
        };
        let response = ArchcarResponse::WorkspaceRunScripts {
            workspace: "berlin".to_owned(),
            scripts: vec![ArchcarRunScript {
                id: "dev".to_owned(),
                command: "pnpm dev --token secret".to_owned(),
                available_in: vec!["local".to_owned()],
                default: true,
                icon: Some("play".to_owned()),
                runnable_here: true,
                unavailable_reason: None,
            }],
        };

        let request_json = serde_json::to_string(&request).unwrap();
        let response_json = serde_json::to_string(&response).unwrap();

        assert!(request_json.contains("\"type\":\"get_workspace_run_scripts\""));
        assert_eq!(
            serde_json::from_str::<ArchcarRequest>(&request_json).unwrap(),
            request
        );
        assert_eq!(
            serde_json::from_str::<ArchcarResponse>(&response_json).unwrap(),
            response
        );
        assert_eq!(
            archcar_request_summary(&request),
            "get_workspace_run_scripts workspace=berlin"
        );
        assert_eq!(
            archcar_response_summary(&response),
            "workspace_run_scripts workspace=berlin count=1"
        );
        assert!(!archcar_response_summary(&response).contains("secret"));
    }

    #[test]
    fn workspace_script_start_protocol_round_trips_process_summary() {
        let requests = [
            (
                ArchcarRequest::StartWorkspaceSetup {
                    workspace: "berlin".to_owned(),
                },
                "\"type\":\"start_workspace_setup\"",
                "start_workspace_setup workspace=berlin",
            ),
            (
                ArchcarRequest::StartWorkspaceRun {
                    workspace: "berlin".to_owned(),
                },
                "\"type\":\"start_workspace_run\"",
                "start_workspace_run workspace=berlin",
            ),
            (
                ArchcarRequest::StopWorkspaceRun {
                    workspace: "berlin".to_owned(),
                },
                "\"type\":\"stop_workspace_run\"",
                "stop_workspace_run workspace=berlin",
            ),
        ];
        for (request, tag, summary) in requests {
            let json = serde_json::to_string(&request).unwrap();
            assert!(json.contains(tag), "{json}");
            assert_eq!(
                serde_json::from_str::<ArchcarRequest>(&json).unwrap(),
                request
            );
            assert_eq!(archcar_request_summary(&request), summary);
        }

        let response = ArchcarResponse::WorkspaceProcessStarted {
            workspace: "berlin".to_owned(),
            process: ArchcarProcessSummary {
                id: 7,
                kind: "run".to_owned(),
                pid: 123,
                status: "running".to_owned(),
                log_path: "/tmp/run.log".to_owned(),
            },
        };
        let json = serde_json::to_string(&response).unwrap();
        assert!(json.contains("\"type\":\"workspace_process_started\""));
        assert_eq!(
            serde_json::from_str::<ArchcarResponse>(&json).unwrap(),
            response
        );
        assert_eq!(
            archcar_response_summary(&response),
            "workspace_process_started workspace=berlin kind=run pid=123"
        );

        let stopped = ArchcarResponse::WorkspaceProcessStopped {
            workspace: "berlin".to_owned(),
            process: ArchcarProcessSummary {
                id: 7,
                kind: "run".to_owned(),
                pid: 123,
                status: "stopped".to_owned(),
                log_path: "/tmp/run.log".to_owned(),
            },
        };
        let stopped_json = serde_json::to_string(&stopped).unwrap();
        assert!(stopped_json.contains("\"type\":\"workspace_process_stopped\""));
        assert_eq!(
            serde_json::from_str::<ArchcarResponse>(&stopped_json).unwrap(),
            stopped
        );
        assert_eq!(
            archcar_response_summary(&stopped),
            "workspace_process_stopped workspace=berlin kind=run pid=123"
        );

        let recovery = ArchcarRequest::RecoverWorkspaceLifecycleJobs;
        let recovery_json = serde_json::to_string(&recovery).unwrap();
        assert!(recovery_json.contains("\"type\":\"recover_workspace_lifecycle_jobs\""));
        assert_eq!(
            serde_json::from_str::<ArchcarRequest>(&recovery_json).unwrap(),
            recovery
        );
        assert_eq!(
            archcar_request_summary(&recovery),
            "recover_workspace_lifecycle_jobs"
        );

        let recovery_response = ArchcarResponse::WorkspaceLifecycleRecovery {
            recovered: 2,
            reconciled_processes: 3,
        };
        let recovery_response_json = serde_json::to_string(&recovery_response).unwrap();
        assert!(recovery_response_json.contains("\"type\":\"workspace_lifecycle_recovery\""));
        assert_eq!(
            serde_json::from_str::<ArchcarResponse>(&recovery_response_json).unwrap(),
            recovery_response
        );
        assert_eq!(
            archcar_response_summary(&recovery_response),
            "workspace_lifecycle_recovery recovered=2 reconciled_processes=3"
        );
    }

    #[test]
    fn request_summary_describes_and_round_trips_interrupt_turn() {
        let request = ArchcarRequest::InterruptTurn { session_id: 9 };

        assert_eq!(
            archcar_request_summary(&request),
            "interrupt_turn session_id=9"
        );
        let json = serde_json::to_string(&request).unwrap();
        assert!(json.contains("\"type\":\"interrupt_turn\""));
        let decoded: ArchcarRequest = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded, request);
    }

    #[test]
    fn archcar_message_skips_absent_codex_metadata_and_round_trips_present_metadata() {
        let message = ArchcarMessage {
            id: 1,
            role: "assistant".to_owned(),
            content: "Running tests".to_owned(),
            source: "codex".to_owned(),
            inline_event: None,
            context_usage: None,
        };
        let json = serde_json::to_string(&message).unwrap();
        assert!(!json.contains("inline_event"));
        assert!(!json.contains("context_usage"));
        let decoded: ArchcarMessage = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded, message);

        let message = ArchcarMessage {
            inline_event: Some(CodexInlineEvent::Tool(CodexToolCall {
                namespace: "web".to_owned(),
                name: "run".to_owned(),
                marker: "web.run".to_owned(),
            })),
            context_usage: Some(CodexContextUsage {
                percent: Some(42),
                used_tokens: None,
                total_tokens: None,
            }),
            ..message
        };
        let json = serde_json::to_string(&message).unwrap();
        assert!(json.contains("inline_event"));
        assert!(json.contains("context_usage"));
        let decoded: ArchcarMessage = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded, message);
    }

    #[test]
    fn response_summary_describes_spawned_session() {
        let response = ArchcarResponse::SessionSpawned {
            session_id: 7,
            thread_id: 3,
            workspace: "hoi-an".to_owned(),
            kind: SessionKind::CODEX,
            pid: 4242,
        };

        assert_eq!(
            archcar_response_summary(&response),
            "session_spawned workspace=hoi-an kind=Codex session_id=7 thread_id=3 pid=4242"
        );
    }

    #[test]
    fn response_summaries_omit_screen_and_message_bodies() {
        let screen_response = ArchcarResponse::SessionScreen {
            session_id: 7,
            screen: "prompt with OPENAI_API_KEY=sk-secret".to_owned(),
        };
        let messages_response = ArchcarResponse::SessionMessages {
            thread_id: 3,
            messages: vec![ArchcarMessage {
                id: 1,
                role: "assistant".to_owned(),
                content: "staged review prompt: keep this private".to_owned(),
                source: "agent_screen_parse".to_owned(),
                inline_event: None,
                context_usage: None,
            }],
        };

        let screen_summary = archcar_response_summary(&screen_response);
        let messages_summary = archcar_response_summary(&messages_response);

        assert_eq!(screen_summary, "session_screen session_id=7 chars=36");
        assert_eq!(messages_summary, "session_messages thread_id=3 count=1");
        assert!(!screen_summary.contains("sk-secret"));
        assert!(!messages_summary.contains("staged review prompt"));
    }

    #[test]
    fn event_summary_describes_ready_session() {
        let event = ArchcarEvent::SessionReady {
            session_id: 11,
            thread_id: 5,
        };

        assert_eq!(
            archcar_event_summary(&event),
            "session_ready session_id=11 thread_id=5"
        );
    }

    #[test]
    fn context_management_protocol_round_trips_without_leaking_body() {
        let req = ArchcarRequest::RefreshSummary {
            workspace: "berlin".to_owned(),
            scope_type: "workspace".to_owned(),
            scope_id: None,
        };
        let json = serde_json::to_string(&req).unwrap();
        let decoded: ArchcarRequest = serde_json::from_str(&json).unwrap();

        assert_eq!(decoded, req);
        assert_eq!(
            archcar_request_summary(&req),
            "refresh_summary workspace=berlin scope=workspace scope_id=-"
        );

        let briefing_req = ArchcarRequest::GetContextBriefing {
            workspace: "berlin".to_owned(),
            thread_id: Some(7),
        };
        assert_eq!(
            archcar_request_summary(&briefing_req),
            "get_context_briefing workspace=berlin thread=7"
        );

        // Response summaries stay compact: no markdown bodies in logs.
        let response = ArchcarResponse::ContextBriefing {
            briefing: ContextBriefing {
                workspace: "berlin".to_owned(),
                thread_id: Some(7),
                body_markdown: "## Workspace\n\nsecret details".to_owned(),
                summary_ids: vec![1],
                task_ids: vec![2],
            },
        };
        let summary = archcar_response_summary(&response);
        assert_eq!(summary, "context_briefing workspace=berlin chars=28");
        assert!(!summary.contains("secret"));
    }

    #[test]
    fn summary_updated_event_summary_is_compact() {
        let event = ArchcarEvent::SummaryUpdated {
            workspace: "berlin".to_owned(),
            summary_id: 9,
            scope_type: "session".to_owned(),
            scope_id: 7,
        };

        assert_eq!(
            archcar_event_summary(&event),
            "summary_updated workspace=berlin scope=session scope_id=7 summary=9"
        );

        let task_event = ArchcarEvent::TaskUpdated {
            workspace: "berlin".to_owned(),
            task_id: 3,
            status: "in_progress".to_owned(),
        };
        assert_eq!(
            archcar_event_summary(&task_event),
            "task_updated workspace=berlin task=3 status=in_progress"
        );
    }

    #[test]
    fn event_summary_describes_completed_turn_boundary() {
        let event = ArchcarEvent::TurnCompleted {
            session_id: 11,
            thread_id: 5,
            status: Some("cancelled".to_owned()),
            duration_ms: None,
        };

        assert_eq!(
            archcar_event_summary(&event),
            "turn_completed session_id=11 thread_id=5 status=cancelled"
        );

        assert_eq!(
            archcar_event_summary(&ArchcarEvent::TurnCompleted {
                session_id: 11,
                thread_id: 5,
                status: Some("success".to_owned()),
                duration_ms: Some(252_000),
            }),
            "turn_completed session_id=11 thread_id=5 status=success duration_ms=252000"
        );
    }

    #[test]
    fn session_capabilities_event_serializes_descriptor_payload() {
        let capabilities = SessionHarnessCapabilities {
            contract_version: 1,
            tier: "partial".to_owned(),
            required: vec!["preflight".to_owned(), "streaming_events".to_owned()],
            extended: vec![SessionCapabilitySupport {
                name: "resume".to_owned(),
                mode: "unsupported".to_owned(),
                reason: Some("no session id to resume from".to_owned()),
            }],
            optional: vec![SessionCapabilitySupport {
                name: "goals".to_owned(),
                mode: "native".to_owned(),
                reason: None,
            }],
            observed_native: vec!["streaming".to_owned()],
        };
        let event = ArchcarEvent::SessionCapabilitiesChanged {
            session_id: 11,
            thread_id: 5,
            capabilities: capabilities.clone(),
        };

        let json = serde_json::to_string(&event).unwrap();
        assert!(json.contains("\"type\":\"session_capabilities_changed\""));
        assert!(json.contains("\"observed_native\":[\"streaming\"]"));
        assert_eq!(serde_json::from_str::<ArchcarEvent>(&json).unwrap(), event);
        assert_eq!(
            archcar_event_summary(&event),
            "session_capabilities_changed session_id=11 thread_id=5 required=2 optional=1 observed_native=1"
        );
    }

    #[test]
    fn session_status_summary_names_the_human_a_session_is_waiting_on() {
        // `ready=false` alone reads as "busy"; a parked session needs to be
        // distinguishable from a working one in the one-line summary.
        let blocked = ArchcarResponse::SessionStatus {
            session_id: 4,
            status: "running".to_owned(),
            ready: false,
            pending_interactions: 1,
            runtime_state: crate::session_state::AgentSessionState::WaitingForInput,
            capabilities: None,
        };
        let summary = archcar_response_summary(&blocked);
        assert!(summary.contains("pending_interactions=1"), "{summary}");

        let working = ArchcarResponse::SessionStatus {
            session_id: 4,
            status: "running".to_owned(),
            ready: false,
            pending_interactions: 0,
            runtime_state: crate::session_state::AgentSessionState::ToolRunning,
            capabilities: None,
        };
        assert!(
            !archcar_response_summary(&working).contains("pending_interactions"),
            "a working session must not look blocked"
        );
    }

    #[test]
    fn session_status_response_carries_typed_runtime_state() {
        let response = ArchcarResponse::SessionStatus {
            session_id: 11,
            status: "running".to_owned(),
            ready: false,
            pending_interactions: 0,
            runtime_state: crate::session_state::AgentSessionState::ToolRunning,
            capabilities: Some(SessionHarnessCapabilities {
                contract_version: 1,
                tier: "basic".to_owned(),
                required: vec!["preflight".to_owned()],
                extended: Vec::new(),
                optional: Vec::new(),
                observed_native: Vec::new(),
            }),
        };

        let encoded = serde_json::to_string(&response).unwrap();

        assert!(encoded.contains("\"runtime_state\":\"tool_running\""));
        assert!(encoded.contains("\"capabilities\""));
        assert_eq!(
            archcar_response_summary(&response),
            "session_status session_id=11 status=running state=tool_running ready=false"
        );
    }

    #[test]
    fn workspace_intelligence_requests_round_trip_and_summarize() {
        let requests = vec![
            ArchcarRequest::ListTasks {
                workspace: "berlin".to_owned(),
            },
            ArchcarRequest::CreateTask {
                workspace: "berlin".to_owned(),
                title: "Wire Context tab".to_owned(),
                body: "local + archivum".to_owned(),
                intended_areas: vec!["desktop/src".to_owned()],
            },
            ArchcarRequest::UpdateTask {
                workspace: "berlin".to_owned(),
                task_id: 4,
                update: TaskUpdate {
                    status: Some("blocked".to_owned()),
                    blocked_reason: Some(Some("needs auth".to_owned())),
                    ..TaskUpdate::default()
                },
            },
            ArchcarRequest::SaveSummary {
                workspace: "berlin".to_owned(),
                scope_type: "session".to_owned(),
                scope_id: Some(9),
                body_markdown: "did things".to_owned(),
                source_refs: vec!["git status".to_owned()],
            },
            ArchcarRequest::DraftSummary {
                workspace: "berlin".to_owned(),
                session_id: None,
            },
            ArchcarRequest::AddContextAttachment {
                workspace: "berlin".to_owned(),
                source: "local".to_owned(),
                kind: "note".to_owned(),
                body_or_ref: "ports are per-workspace".to_owned(),
                scope: String::new(),
                pinned: true,
            },
            ArchcarRequest::ListSessionContributions {
                workspace: "berlin".to_owned(),
            },
            ArchcarRequest::ListSessionOverlaps {
                workspace: "berlin".to_owned(),
            },
        ];

        for request in requests {
            let json = serde_json::to_string(&request).unwrap();
            let decoded: ArchcarRequest = serde_json::from_str(&json).unwrap();
            assert_eq!(decoded, request, "round trip {json}");
        }

        assert_eq!(
            archcar_request_summary(&ArchcarRequest::UpdateTask {
                workspace: "berlin".to_owned(),
                task_id: 4,
                update: TaskUpdate {
                    status: Some("blocked".to_owned()),
                    ..TaskUpdate::default()
                },
            }),
            "update_task workspace=berlin task=4 status=blocked"
        );
    }

    #[test]
    fn workspace_intelligence_responses_summarize_without_bodies() {
        let response = ArchcarResponse::SummaryDraft {
            workspace: "berlin".to_owned(),
            body_markdown: "# secret plans".to_owned(),
        };
        let summary = archcar_response_summary(&response);
        assert_eq!(summary, "summary_draft workspace=berlin chars=14");
        assert!(!summary.contains("secret"));
    }

    #[test]
    fn layout_preset_protocol_round_trips_without_logging_json_bodies() {
        let preset = crate::layout_presets::LayoutPreset {
            id: "custom-one".to_owned(),
            name: "Custom one".to_owned(),
            builtin: false,
            layout_json: "{\"secret\":true}".to_owned(),
            hidden_json: "[]".to_owned(),
            created_at: "1".to_owned(),
            updated_at: "2".to_owned(),
        };
        let cases = [
            (
                ArchcarRequest::ListLayoutPresets,
                "\"type\":\"list_layout_presets\"",
                "list_layout_presets",
            ),
            (
                ArchcarRequest::SaveLayoutPreset {
                    preset: preset.clone(),
                },
                "\"type\":\"save_layout_preset\"",
                "save_layout_preset id=custom-one",
            ),
            (
                ArchcarRequest::DeleteLayoutPreset {
                    id: "custom-one".to_owned(),
                },
                "\"type\":\"delete_layout_preset\"",
                "delete_layout_preset id=custom-one",
            ),
            (
                ArchcarRequest::SetProjectDefaultPreset {
                    repository: "demo".to_owned(),
                    preset_id: "custom-one".to_owned(),
                },
                "\"type\":\"set_project_default_preset\"",
                "set_project_default_preset repository=demo id=custom-one",
            ),
        ];
        for (request, type_tag, summary) in cases {
            let json = serde_json::to_string(&request).unwrap();
            assert!(json.contains(type_tag));
            assert_eq!(
                serde_json::from_str::<ArchcarRequest>(&json).unwrap(),
                request
            );
            assert_eq!(archcar_request_summary(&request), summary);
            assert!(!summary.contains("secret"));
        }

        let response = ArchcarResponse::LayoutPresets {
            presets: vec![preset.clone()],
        };
        assert_eq!(
            archcar_response_summary(&response),
            "layout_presets count=1"
        );
        assert!(!archcar_response_summary(&response).contains("secret"));
        let saved = ArchcarResponse::LayoutPresetSaved { preset };
        assert_eq!(
            archcar_response_summary(&saved),
            "layout_preset_saved id=custom-one"
        );
    }

    #[test]
    fn archductor_requests_and_responses_round_trip() {
        let wire = r#"{"type":"create_archductor","name":"Captain","targets":[{"kind":"workspace","workspace":"berlin"},{"kind":"chat","thread_id":7}],"message":"go"}"#;
        let parsed: ArchcarRequest = serde_json::from_str(wire).unwrap();
        assert!(matches!(
            &parsed,
            ArchcarRequest::CreateArchductor { name, provider: None, model: None, targets, message: Some(m) }
                if name == "Captain" && targets.len() == 2 && m == "go"
        ));
        assert_eq!(serde_json::to_string(&parsed).unwrap(), wire);
        let paused: ArchcarRequest =
            serde_json::from_str(r#"{"type":"set_archductor_watch_paused","id":3,"paused":true}"#)
                .unwrap();
        assert!(matches!(
            paused,
            ArchcarRequest::SetArchductorWatchPaused {
                id: 3,
                paused: true
            }
        ));
        let reply = r#"{"type":"reply_to_decision","decision_id":4,"reply":{"kind":"ignore"}}"#;
        assert!(matches!(
            serde_json::from_str(reply).unwrap(),
            ArchcarRequest::ReplyToDecision {
                decision_id: 4,
                reply: crate::archductor_decisions::DecisionReply::Ignore {},
            }
        ));
        let event = serde_json::to_string(&ArchcarEvent::ArchductorsChanged {}).unwrap();
        assert_eq!(event, r#"{"type":"archductors_changed"}"#);
        let response = ArchcarResponse::Archductor {
            archductor: crate::archductors::Archductor {
                id: 1,
                thread_id: 40,
                name: "Captain".into(),
                provider: "claude".into(),
                workspace: "@archductors".into(),
                targets: vec![crate::archductors::ArchductorTarget::Chat {
                    workspace: "berlin".into(),
                    thread_id: 7,
                    title: Some("Fix login".into()),
                }],
                watch_paused: false,
                running: None,
                decisions: Vec::new(),
                directory: "/d/1".into(),
                created_at: "0".into(),
                updated_at: "0".into(),
            },
        };
        let json = serde_json::to_value(&response).unwrap();
        assert_eq!(json["type"], "archductor");
        assert_eq!(json["archductor"]["targets"][0]["kind"], "chat");
        assert_eq!(json["archductor"]["targets"][0]["title"], "Fix login");
    }

    #[test]
    fn list_attention_request_and_response_round_trip() {
        use crate::attention::{AttentionItem, AttentionKind, AttentionQueue};

        // Same tagging as its neighbours: an internally tagged object.
        let tasks = serde_json::to_string(&ArchcarRequest::ListTasks {
            workspace: "berlin".to_owned(),
        })
        .unwrap();
        assert!(tasks.contains("\"type\":\"list_tasks\""), "{tasks}");
        let wire = serde_json::to_string(&ArchcarRequest::ListAttention {}).unwrap();
        assert_eq!(wire, r#"{"type":"list_attention"}"#);
        let parsed: ArchcarRequest = serde_json::from_str(&wire).unwrap();
        assert!(matches!(parsed, ArchcarRequest::ListAttention {}));

        let queue = AttentionQueue {
            generated_at: "2026-11-19T00:00:00Z".to_owned(),
            items: vec![
                AttentionItem {
                    kind: AttentionKind::AgentAsked,
                    workspace: "berlin".to_owned(),
                    repository: "conductor".to_owned(),
                    thread_id: Some(3),
                    session_id: Some(11),
                    headline: "Approve rm -rf target".to_owned(),
                    detail: None,
                    rank: 0,
                },
                AttentionItem {
                    kind: AttentionKind::Stalled,
                    workspace: "oslo".to_owned(),
                    repository: "conductor".to_owned(),
                    thread_id: None,
                    session_id: Some(12),
                    headline: "No progress".to_owned(),
                    detail: Some("12m".to_owned()),
                    // Stalled is rank 1, tied with a failed session. A reader
                    // takes this fixture as the contract, so it must agree
                    // with `AttentionKind::rank`.
                    rank: 1,
                },
            ],
        };
        let response = ArchcarResponse::Attention {
            queue: queue.clone(),
        };
        let encoded = serde_json::to_string(&response).unwrap();
        assert!(encoded.contains("\"type\":\"attention\""), "{encoded}");
        assert_eq!(
            encoded,
            concat!(
                r#"{"type":"attention","queue":{"generated_at":"2026-11-19T00:00:00Z","items":["#,
                r#"{"kind":"agent_asked","workspace":"berlin","repository":"conductor","#,
                r#""thread_id":3,"session_id":11,"headline":"Approve rm -rf target","#,
                r#""detail":null,"rank":0},"#,
                r#"{"kind":"stalled","workspace":"oslo","repository":"conductor","#,
                r#""thread_id":null,"session_id":12,"headline":"No progress","#,
                r#""detail":"12m","rank":1}]}}"#
            )
        );
        let decoded: ArchcarResponse = serde_json::from_str(&encoded).unwrap();
        assert!(matches!(decoded, ArchcarResponse::Attention { queue: q } if q == queue));
        assert_eq!(archcar_response_summary(&response), "attention count=2");
    }
}
