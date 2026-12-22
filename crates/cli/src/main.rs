use anyhow::{Context, Result};
use archductor_core::archcar::client::{
    configured_remote_endpoint, ArchcarClient, ArchcarEndpoint,
};
use archductor_core::archcar::harness_contract::{
    InteractionAnswer, ProviderInteractionResolution,
};
use archductor_core::archcar::protocol::{
    ArchcarInputDelivery, ArchcarInputKind, ArchcarMessage, ArchcarProjectionItem, ArchcarRequest,
    ArchcarResponse, QueuedArchcarInput, WorkspaceChangeScope, WorkspaceGitAction,
};
use archductor_core::archcar::remote;
use archductor_core::archcar::server::{reconcile_managed_sessions_on_startup, ArchcarServer};
use archductor_core::attention::AttentionKind;
use archductor_core::background_tasks::{BackgroundAgentSpec, StartBackgroundTask};
use archductor_core::chat_attachments::MAX_CHAT_ATTACHMENT_BYTES;
use archductor_core::doctor;
use archductor_core::import::{default_conductor_app_database, import_conductor_app_database};
use archductor_core::paths::AppPaths;
use archductor_core::provider_adapters::claude_hooks::handle_claude_hook_json;
use archductor_core::provider_interactions::ProviderInteractionRecord;
use archductor_core::repository::{AddRepository, RepositoryStore};
use archductor_core::service;
use archductor_core::settings::{
    app_shared_settings_to_toml, repository_settings_from_toml, save_app_shared_settings_from_toml,
    save_repository_settings_from_toml, SettingsLayer,
};
use archductor_core::workspace::{
    CreateWorkspace, LinkedDirectory, LocalChatHistoryMessage, LocalChatHistorySummary,
    ProcessRecord, ProcessStatus, SessionHarnessOptions, SessionKind, SessionLaunch, Workspace,
    WorkspaceStore, WorkspaceTimelineEvent,
};
use archductor_core::workspace_intel::TaskUpdate;
use base64::Engine as _;
use clap::{Parser, Subcommand, ValueEnum};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::fs::OpenOptions;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command as ProcessCommand;
use std::thread;
use std::time::{Duration, Instant};

mod archductor_cmd;
mod observe;

#[derive(Debug, Parser)]
#[command(name = "archductor")]
#[command(about = "Archductor Git worktree workflow for parallel coding agents")]
// With a daemon on every machine, "which build is this box running?" is a
// question the CLI has to be able to answer — version skew between a client and
// its remote daemon is otherwise invisible.
// The crate version is not bumped per release; the release pipeline stamps the
// tag into the binary instead, so report that when it is present.
#[command(version = archductor_core::update_check::current_version())]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    Doctor,
    /// Probe host setup readiness (GitHub CLI + agent providers). Mirrors the
    /// desktop first-run setup gate.
    Setup {
        /// Refresh the process environment before probing so a just-installed
        /// tool is picked up.
        #[arg(long)]
        recheck: bool,
    },
    Settings {
        #[command(subcommand)]
        command: AppSettingsCommand,
    },
    Layout {
        #[command(subcommand)]
        command: LayoutCommand,
    },
    Repo {
        #[command(subcommand)]
        command: RepoCommand,
    },
    Workspace {
        #[command(subcommand)]
        command: WorkspaceCommand,
    },
    Run {
        workspace: String,
    },
    Stop {
        workspace: String,
    },
    /// Raw log of the latest run script or agent session. An agent session's
    /// log is the provider's own stream; `archductor chat` is the readable form.
    Logs {
        workspace: String,
        #[arg(long)]
        run: bool,
        #[arg(long)]
        session: bool,
    },
    /// A chat as readable turns: user requests, agent prose, one line per tool
    /// call with its result clipped, errors and prompts called out. Newest last.
    Chat {
        workspace: String,
        /// Read the chat this session belongs to (the id `status` lists).
        #[arg(long, conflicts_with = "thread")]
        session: Option<i64>,
        /// Read this chat thread. Default: the chat that streamed most recently.
        #[arg(long)]
        thread: Option<i64>,
        /// Show the last K turns.
        #[arg(long, default_value_t = 2, value_name = "K")]
        tail: usize,
        /// Show at most N steps per turn (the request is always kept; the
        /// earliest steps are elided).
        #[arg(long, default_value_t = archductor_core::chat_transcript::DEFAULT_MAX_TURN_ENTRIES, value_name = "N")]
        steps: usize,
        /// Only steps at or after this time (RFC 3339, e.g. 2026-09-30T08:00:00Z).
        #[arg(long, value_name = "RFC3339")]
        since: Option<String>,
        /// JSON Lines: a `chat` header record, then one `turn` record per turn.
        #[arg(long)]
        json: bool,
        /// Leave out the one-line thinking markers.
        #[arg(long)]
        no_thinking: bool,
        /// Do not clip text or elide steps.
        #[arg(long)]
        full: bool,
    },
    Runs {
        workspace: String,
    },
    Diff {
        workspace: String,
        #[arg(long)]
        name_only: bool,
        #[arg(long)]
        file: Option<PathBuf>,
        /// Include staged changes too, diffing everything against HEAD
        /// (default: unstaged only).
        #[arg(long)]
        uncommitted: bool,
        /// Diff one commit's changes. Takes precedence over --uncommitted.
        #[arg(long, value_name = "SHA")]
        commit: Option<String>,
    },
    Pr {
        #[command(subcommand)]
        command: PrCommand,
    },
    Session {
        #[command(subcommand)]
        command: SessionCommand,
    },
    Todo {
        #[command(subcommand)]
        command: TodoCommand,
    },
    Checks {
        workspace: String,
    },
    Open {
        workspace: String,
        #[arg(long, default_value = "code")]
        editor: String,
    },
    Mcp {
        #[command(subcommand)]
        command: McpCommand,
    },
    Review {
        #[command(subcommand)]
        command: ReviewCommand,
    },
    /// Hide a workspace from the sidebar. The worktree, branch, and chats stay;
    /// the repository's `archive` script, if any, still runs.
    Archive {
        name: String,
        /// Retired: archive no longer touches the disk. Use `workspace delete`.
        #[arg(long, hide = true)]
        remove_worktree: bool,
    },
    /// Every workspace with its branch, PR, run script, and what each agent is
    /// doing, read from the daemon and the agent's stream rather than the
    /// session table.
    Status {
        /// Only this workspace.
        workspace: Option<String>,
        /// One JSON document (schema_version 2) for programmatic use.
        #[arg(long)]
        json: bool,
    },
    Checkpoint {
        #[command(subcommand)]
        command: CheckpointCommand,
    },
    Conflicts {
        workspace: String,
    },
    Discard {
        name: String,
    },
    Import {
        #[command(subcommand)]
        command: ImportCommand,
    },
    History {
        #[command(subcommand)]
        command: HistoryCommand,
    },
    Archcar {
        #[command(subcommand)]
        command: ArchcarCommand,
    },
    /// Archductors: manager chats that belong to no workspace and watch the
    /// workspaces and chats you assign them.
    #[command(visible_alias = "archductors")]
    Archductor {
        #[command(subcommand)]
        command: archductor_cmd::ArchductorCommand,
    },
    /// Manage the archcar background service (launchd / systemd).
    Service {
        #[command(subcommand)]
        command: ServiceCommand,
    },
    /// Point this machine's Archductor clients at a server-hosted daemon.
    Remote {
        #[command(subcommand)]
        command: RemoteCommand,
    },
    /// Launch the Archductor desktop app (the Electron GUI). `gtk` is a
    /// backwards-compatible alias from when the desktop app was a GTK build.
    #[command(alias = "gtk")]
    Gui,
}

#[derive(Debug, Subcommand)]
enum RemoteCommand {
    /// Save a remote daemon as a client and switch to it (verifies it responds).
    Connect {
        /// `ssh://[user@]host[:port][/path/to/archductor]` (encrypted, needs no
        /// token or open port), or `host:port` for the token-guarded TCP
        /// listener.
        address: String,
        /// Access token for a `host:port` address (print it on the server with
        /// `archductor service token`). Not used by `ssh://` addresses, which
        /// authenticate as your SSH identity.
        #[arg(long)]
        token: Option<String>,
        /// Name for this client in the switcher; defaults to the address.
        #[arg(long)]
        label: Option<String>,
        /// Save the client without contacting the daemon.
        #[arg(long)]
        no_verify: bool,
    },
    /// List the saved clients, marking the active one.
    List,
    /// Suggest Archductor daemons on this machine's tailnet.
    ///
    /// Reads `tailscale status`, probes each online peer's archcar listener
    /// with a deliberately wrong token (a real daemon answers with its fixed
    /// rejection, so no credential is sent), and notes which peers offer
    /// Tailscale SSH. Each suggestion comes with the `remote connect` line to
    /// run: `ssh://` when available (no token), else `host:port` (needs the
    /// server's `archductor service token`).
    Discover {
        /// Listener port to probe. Defaults to 7420.
        #[arg(long)]
        port: Option<u16>,
        /// Print the suggestions as JSON.
        #[arg(long)]
        json: bool,
    },
    /// Switch to a saved client by name or id.
    Use {
        /// Client name or id; `local` or `this-machine` selects the local daemon.
        client: String,
        /// Switch without contacting the daemon first.
        #[arg(long)]
        no_verify: bool,
    },
    /// Forget a saved client.
    Remove {
        /// Client name or id.
        client: String,
    },
    /// Copy a workspace from a saved remote daemon onto this machine.
    ///
    /// Reads the workspace's repository and branch (and optionally a chat) from
    /// the remote, then recreates it against a *local* clone of the same
    /// repository. Both daemons are contacted; neither talks to the other.
    Import {
        /// Workspace name on the remote daemon.
        workspace: String,
        /// Saved client to read from. Defaults to the active one.
        #[arg(long)]
        from: Option<String>,
        /// Carry this chat's conversation across. Omit to import no chat.
        #[arg(long)]
        thread_id: Option<i64>,
        /// Name for the local workspace. Defaults to the remote's name.
        #[arg(long)]
        name: Option<String>,
        /// Branch for the local workspace. Defaults to the remote's branch.
        #[arg(long)]
        branch: Option<String>,
        /// Clone the repository here first when this machine has no copy of it.
        ///
        /// Without this the import stops and asks, because picking a directory
        /// on someone's disk is not the daemon's call. With it the whole
        /// first-time flow is one command — which matters because `repo add`
        /// is refused while a remote profile is active, i.e. exactly here.
        #[arg(long, value_name = "DIR")]
        clone_into: Option<String>,
    },
    /// Move a workspace from one daemon to another, chat and all.
    ///
    /// `remote import` copies: the source keeps running, so two daemons can
    /// drive the same branch, and the chat lands inert for a human to restart.
    /// This moves. In order: stop the source's sessions, push its branch,
    /// recreate the workspace on `--to`, start a session there and hand it the
    /// conversation, and only then archive the source workspace (reversible —
    /// the worktree stays on disk).
    ///
    /// Neither end has to be this machine. Omitting `--to` targets this
    /// machine; omitting `--from` reads from the active client, as `import`
    /// does.
    ///
    /// The resumed session is handed one message, built from the end of the
    /// transcript: the last user message replayed under a transfer preamble if
    /// the transcript ends with one, otherwise a fixed "pick up where you left
    /// off" prompt, because a transcript ending on the agent has no pending ask
    /// to replay.
    ///
    /// Safe to re-run: a transfer that failed part-way resumes from the first
    /// unfinished step rather than making a second copy.
    Transfer {
        /// Workspace name on the source daemon.
        workspace: String,
        /// Saved client to move the workspace off. Defaults to the active one.
        #[arg(long)]
        from: Option<String>,
        /// Saved client to move it onto, or `local` for this machine.
        /// Defaults to this machine.
        #[arg(long)]
        to: Option<String>,
        /// Move this chat. Defaults to the workspace's most recent live chat.
        #[arg(long)]
        thread_id: Option<i64>,
        /// Name for the workspace on the target. Defaults to the source's name.
        #[arg(long)]
        name: Option<String>,
        /// Branch for the workspace on the target. Defaults to the source's.
        #[arg(long)]
        branch: Option<String>,
        /// Clone the repository on the target first when it has no copy of it.
        #[arg(long, value_name = "DIR")]
        clone_into: Option<String>,
        /// Stop the source's sessions even if an agent is mid-turn. Without
        /// this a running session refuses the transfer and nothing is pushed.
        #[arg(long)]
        force: bool,
    },
    /// Update saved daemons from here, without switching to them.
    ///
    /// Each daemon updates itself: a tarball install downloads the release and
    /// swaps its binaries; any install restarts onto a newer binary its package
    /// manager or the desktop app already put on disk; anything else prints the
    /// command that will. Waits for each daemon to come back on the new version.
    Update {
        /// Saved client name or id, or `local` for this machine. Defaults to the
        /// active one.
        client: Option<String>,
        /// Every saved client, plus this machine.
        #[arg(long, conflicts_with = "client")]
        all: bool,
        /// Report versions only; change nothing.
        #[arg(long)]
        check: bool,
        /// Install this version instead of the latest release.
        #[arg(long)]
        version: Option<String>,
        /// Restart even if agents are mid-turn (their turns are stopped).
        #[arg(long)]
        force: bool,
    },
    /// Show where archcar requests from this machine currently go.
    Status,
    /// Switch back to this machine's local daemon (saved clients are kept).
    Disconnect,
}

#[derive(Debug, Subcommand)]
enum AppSettingsCommand {
    Export {
        #[arg(long)]
        output: PathBuf,
    },
    Import {
        input: PathBuf,
    },
}

#[derive(Debug, Subcommand)]
enum LayoutCommand {
    Presets {
        #[arg(long)]
        repository: Option<String>,
    },
    Show {
        id: String,
    },
    Delete {
        id: String,
    },
    SetDefault {
        id: String,
        #[arg(long)]
        repository: String,
    },
}

#[derive(Debug, Subcommand)]
enum ImportCommand {
    Conductor {
        #[arg(long)]
        source: Option<PathBuf>,
    },
}

#[derive(Debug, Subcommand)]
enum HistoryCommand {
    List {
        #[arg(long)]
        workspace: Option<String>,
    },
    /// The messages saved for a session. For the whole conversation (agent
    /// replies, tool calls, results) run `archductor chat <workspace> --session <id>`.
    Show { process_id: i64 },
}

#[derive(Debug, Subcommand)]
enum ArchcarCommand {
    Ensure {
        workspace: String,
        #[arg(long, value_parser = session_kind_parser(), default_value = "codex")]
        kind: SessionKind,
    },
    Spawn {
        workspace: String,
        #[arg(long, value_parser = session_kind_parser(), default_value = "shell")]
        kind: SessionKind,
    },
    Status {
        session_id: i64,
    },
    Screen {
        session_id: i64,
    },
    Messages {
        thread_id: i64,
    },
    Queue {
        #[command(subcommand)]
        command: ArchcarQueueCommand,
    },
    Interactions {
        #[command(subcommand)]
        command: ArchcarInteractionsCommand,
    },
    /// Everything that needs you across every workspace, most urgent first.
    Attention {
        /// Print the queue as JSON instead of one line per item.
        #[arg(long)]
        json: bool,
    },
    Send {
        session_id: i64,
        #[arg(long, value_enum, default_value_t = CliArchcarInputKind::User)]
        kind: CliArchcarInputKind,
        #[arg(long)]
        visible_input: Option<String>,
        #[arg(
            long,
            help = "Deliver now: steer an active agent turn, or send as soon as the current one ends for an agent that cannot be steered"
        )]
        immediate: bool,
        input: Vec<String>,
    },
    Model {
        session_id: i64,
        model: String,
    },
    Effort {
        session_id: i64,
        level: String,
    },
    Fast {
        session_id: i64,
        #[arg(long)]
        off: bool,
    },
    PermissionMode {
        session_id: i64,
        mode: String,
    },
    Interrupt {
        session_id: i64,
    },
    Resize {
        session_id: i64,
        rows: u16,
        cols: u16,
    },
    Kill {
        session_id: i64,
    },
    /// Put a chat into or out of plan mode (agent researches and proposes
    /// instead of building).
    PlanMode {
        thread_id: i64,
        #[arg(long, conflicts_with = "off")]
        on: bool,
        #[arg(long)]
        off: bool,
    },
    /// Ask before each tool call on a Claude chat, or go back to running
    /// tools unattended. Persists on the thread, so it survives a restart.
    ApprovalMode {
        thread_id: i64,
        #[arg(long, conflicts_with = "off")]
        on: bool,
        #[arg(long)]
        off: bool,
    },
    /// Show the plan a chat is working from.
    Plan {
        thread_id: i64,
    },
    /// Save a local file into a chat's attachment directory and print its
    /// repo-relative @ path.
    SaveAttachment {
        thread_id: i64,
        file: PathBuf,
        #[arg(long)]
        label: Option<String>,
        #[arg(long, value_parser = ["file", "image"])]
        kind: Option<String>,
    },
    /// List all workspaces with status counts.
    Workspaces,
    /// Pump the local archcar socket over stdin/stdout. This is what a client
    /// runs on the far side of `ssh`, not something to invoke by hand.
    #[command(hide = true)]
    StdioProxy {
        /// Suppress the startup banner so the stream carries protocol only.
        #[arg(long)]
        quiet: bool,
    },
    /// Push a workspace's branch to its remote. `create-pr` needs an upstream
    /// before `gh` will open a pull request.
    PushBranch {
        workspace: String,
        /// Force push with lease, for a rebased or amended branch.
        #[arg(long)]
        force: bool,
    },
    /// Achievements and workspace-name discovery for the connected daemon.
    /// Purely for fun: every number is derived on demand from rows the daemon
    /// already keeps, so this costs nothing until it is asked for.
    Achievements {
        /// Include achievements with no tier earned yet. Secret ones stay
        /// hidden until their first tier.
        #[arg(long)]
        locked: bool,
        /// List the generated workspace names and which ones are discovered.
        #[arg(long)]
        names: bool,
    },
    /// Background service status for the daemon this client is talking to.
    /// Unlike `archductor service status`, this follows a remote connection,
    /// so it answers for the server rather than for this machine.
    ServiceStatus,
    /// Tools the connected daemon can reach through its own PATH. The remote
    /// counterpart of `archductor service doctor`.
    ServiceDoctor,
    /// Version, install channel, and update state of the connected daemon.
    UpdateStatus,
    /// Update the connected daemon and restart it. `archductor remote update`
    /// does the same for any saved client without switching to it.
    Update {
        #[arg(long)]
        version: Option<String>,
        /// Restart even if agents are mid-turn.
        #[arg(long)]
        force: bool,
    },
    /// Let the connected daemon apply updates itself while agents are idle.
    AutoUpdate {
        #[arg(value_parser = ["on", "off"])]
        state: String,
    },
    /// List repositories, workspaces, and active chat strips in one request.
    InventorySnapshot,
    /// List repositories with workspace counts.
    Repositories,
    /// List agent skills installed on the daemon's machine.
    Skills,
    /// List GitHub Actions runs for a workspace's branch.
    WorkflowRuns {
        workspace: String,
    },
    /// List installable skills from the catalog.
    SkillCatalog,
    /// Install a catalog skill into every provider (or the ones named).
    InstallSkill {
        name: String,
        #[arg(long)]
        provider: Vec<String>,
    },
    /// Show what syncing skills and MCP servers across providers would write.
    SyncPlan,
    /// Sync skills and MCP servers across providers (adds only, never deletes).
    Sync,
    /// Register a git repository with the daemon (paths resolve on the daemon's
    /// machine, so this works against a remote where `repo add` cannot).
    AddRepository {
        /// Path to an existing git repository, on the daemon's filesystem.
        path: String,
        #[arg(long)]
        name: Option<String>,
        #[arg(long)]
        remote_name: Option<String>,
        #[arg(long)]
        default_branch: Option<String>,
        #[arg(long)]
        workspace_parent: Option<String>,
    },
    /// Create a workspace (worktree + branch) on the daemon.
    CreateWorkspace {
        repository: String,
        name: String,
        branch: String,
        #[arg(long)]
        base_ref: Option<String>,
    },
    /// List chat threads for a workspace.
    ChatThreads {
        workspace: String,
    },
    /// List a workspace's closed chats, most recently closed first.
    ///
    /// Closing a chat only archives it, so any of these can be brought back
    /// whole with `reopen-chat <thread-id>`.
    ClosedChats {
        workspace: String,
    },
    /// Print the projected chat timeline for a thread.
    ChatProjection {
        thread_id: i64,
        /// Print every body in full (command output, subagent reports)
        /// instead of a one-line preview.
        #[arg(long)]
        full: bool,
        /// Ask only for the newest N top-level rows, as the desktop does.
        ///
        /// A long thread's whole timeline is megabytes; this is the same
        /// window the app reads, and the header still reports the total.
        #[arg(long)]
        limit: Option<usize>,
    },
    /// List recent non-empty chats offered as attachable transcripts.
    ChatTranscripts {
        workspace: String,
        #[arg(long)]
        limit: Option<usize>,
    },
    /// Print one chat's user/agent transcript (no tool calls).
    ChatTranscript {
        thread_id: i64,
    },
    /// Fork a chat into a new one, carrying the conversation up to a message.
    ///
    /// Without `--new-workspace` the fork is a second chat in the same
    /// workspace; with it, a workspace (worktree + branch) is created from the
    /// source workspace's branch and the fork lands there.
    ForkChat {
        thread_id: i64,
        /// Carry the conversation through this message. Omit for the whole chat.
        #[arg(long)]
        through_message_id: Option<i64>,
        /// Carry the conversation through this point on the shared timeline.
        /// The desktop app uses this; `--through-message-id` wins if both given.
        #[arg(long)]
        through_timeline_seq: Option<i64>,
        /// Create a workspace for the fork instead of reusing the source's.
        #[arg(long)]
        new_workspace: bool,
        /// Name for that workspace. Defaults to `<source>-fork`.
        #[arg(long, requires = "new_workspace")]
        workspace_name: Option<String>,
        /// Branch for that workspace. Defaults to `<source-branch>-fork`.
        #[arg(long, requires = "new_workspace")]
        workspace_branch: Option<String>,
        /// Base the new branch here. Defaults to the source workspace's branch.
        #[arg(long, requires = "new_workspace")]
        base_ref: Option<String>,
        /// Title for the forked chat. Defaults to `<source title> (fork)`.
        #[arg(long)]
        title: Option<String>,
    },
    /// List plan markdown saved under the workspace's .context/plans/.
    ContextPlans {
        workspace: String,
    },
    /// List files in a workspace checkout (for the file browser).
    WorkspaceFiles {
        workspace: String,
    },
    /// Start the workspace's configured run script.
    RunScript {
        workspace: String,
    },
    /// Stop the workspace's running run process.
    StopScript {
        workspace: String,
    },
    /// Print the latest run-script log for a workspace.
    RunLog {
        workspace: String,
    },
    /// Print a workspace's timeline events.
    Timeline {
        workspace: String,
    },
    /// Print sibling workspaces that conflict with this one.
    Conflicts {
        workspace: String,
    },
    /// Print directories linked into a workspace.
    LinkedDirs {
        workspace: String,
    },
    /// Print recent commits for a workspace.
    Commits {
        workspace: String,
        #[arg(long)]
        limit: Option<u32>,
    },
    /// Print a heuristic draft commit message for a workspace.
    CommitDraft {
        workspace: String,
    },
    /// Show a single commit's stat + patch for a workspace.
    CommitDiff {
        workspace: String,
        commit: String,
        /// Limit the patch to one file.
        #[arg(long)]
        path: Option<String>,
    },
    /// List a workspace's configured check commands.
    CheckList {
        workspace: String,
    },
    /// Run one configured check (by key) for a workspace.
    RunCheck {
        workspace: String,
        key: String,
    },
    /// Print the latest check-process log for a workspace.
    CheckLog {
        workspace: String,
    },
    /// Commit a workspace's changes (optionally staging all first).
    Commit {
        workspace: String,
        message: String,
        #[arg(long)]
        stage_all: bool,
    },
    /// Create a workspace from a Linear issue (needs LINEAR_API_KEY).
    CreateFromLinear {
        repository: String,
        issue: String,
    },
    /// Print GitHub PR readiness detail (gh pr view) for a workspace.
    PrReadiness {
        workspace: String,
    },
    /// Print the prompt-pack-resolved agent prompt for a workspace Git action.
    GitActionPrompt {
        workspace: String,
        #[arg(long, value_enum)]
        action: CliWorkspaceGitAction,
        /// Chat thread to save the resolved prompt against, so it is reachable
        /// from the chat as a file chip. Omit to just print the prompt.
        #[arg(long)]
        thread: Option<i64>,
    },
    /// Show spotlight-testing status for a workspace.
    SpotlightStatus {
        workspace: String,
    },
    /// Start spotlight testing for a workspace.
    SpotlightStart {
        workspace: String,
    },
    /// Stop spotlight testing for a workspace.
    SpotlightStop {
        workspace: String,
    },
    /// Read a UTF-8 text file from a workspace checkout.
    ReadFile {
        workspace: String,
        path: String,
    },
    /// Overwrite a text file in a workspace checkout with stdin content.
    WriteFile {
        workspace: String,
        path: String,
        /// Inline content (if omitted, read from stdin).
        content: Option<String>,
    },
    /// List changed-file summaries for a workspace.
    WorkspaceChanges {
        workspace: String,
        /// Show all changes vs the review base (default: uncommitted only).
        #[arg(long)]
        all: bool,
        /// Show one commit's changes instead. Takes precedence over --all.
        #[arg(long, value_name = "SHA")]
        commit: Option<String>,
    },
    /// Print the unified diff for a workspace, or for one file in it.
    WorkspaceDiff {
        workspace: String,
        path: Option<String>,
        /// Diff uncommitted changes only (default: everything vs the review base).
        #[arg(long)]
        uncommitted: bool,
        /// Diff one commit's changes. Takes precedence over --uncommitted.
        #[arg(long, value_name = "SHA")]
        commit: Option<String>,
    },
    /// List todos for a workspace.
    Todos {
        workspace: String,
    },
    /// Add a todo to a workspace.
    AddTodo {
        workspace: String,
        text: String,
    },
    /// List checkpoints for a workspace.
    Checkpoints {
        workspace: String,
    },
    /// Create a checkpoint in a workspace.
    CreateCheckpoint {
        workspace: String,
        message: String,
    },
    /// Restore a workspace to a checkpoint.
    RestoreCheckpoint {
        workspace: String,
        checkpoint_id: i64,
    },
    /// Diff a checkpoint against the current working tree.
    CheckpointDiff {
        workspace: String,
        checkpoint_id: i64,
    },
    /// Print the processes text (setups/runs/checks/sessions) for a workspace.
    Processes {
        workspace: String,
    },
    /// List review comments for a workspace.
    Review {
        workspace: String,
    },
    /// Print the DB-only checks summary for a workspace.
    Checks {
        workspace: String,
    },
    /// Print effective settings as JSON (global, or --repository <name>).
    Settings {
        #[arg(long)]
        repository: Option<String>,
    },
    /// List layout presets known to the daemon.
    LayoutPresets,
    /// Read one settings layer's raw editable source TOML.
    SettingsSource {
        #[arg(long)]
        repository: Option<String>,
        #[arg(long)]
        layer: Option<String>,
    },
    /// List a repository's local branches.
    Branches {
        repository: String,
    },
    /// List every agent this build knows and how completely it drives each.
    Providers,
    /// Show how much plan quota is left for each signed-in agent provider.
    Usage {
        /// Skip the daemon's short-lived cache and probe the providers again.
        #[arg(long)]
        refresh: bool,
    },
    /// List a repository's available prompt packs and the active one.
    PromptPacks {
        repository: String,
    },
    /// Set a repository's active prompt pack.
    SetPromptPack {
        repository: String,
        pack: String,
    },
    /// Overwrite one settings layer's source TOML from stdin (or --content).
    SaveSettings {
        #[arg(long)]
        repository: Option<String>,
        #[arg(long)]
        layer: Option<String>,
        #[arg(long)]
        content: Option<String>,
    },
    /// Re-run pending workspace lifecycle recovery jobs.
    RecoverWorkspaceLifecycleJobs,
    /// Create a new chat thread in a workspace.
    CreateChat {
        workspace: String,
        #[arg(long, default_value = "codex")]
        provider: String,
        #[arg(long, default_value = "New chat")]
        title: String,
    },
    /// Close (archive) a chat thread.
    CloseChat {
        thread_id: i64,
    },
    /// Reopen a closed chat thread.
    ReopenChat {
        thread_id: i64,
    },
    /// Start a background development task (creates a workspace, runs an agent).
    StartBackgroundTask {
        repository: String,
        prompt: String,
        #[arg(long)]
        title: Option<String>,
        #[arg(long)]
        name: Option<String>,
        #[arg(long)]
        branch: Option<String>,
        #[arg(long)]
        base: Option<String>,
        #[arg(long, default_value = "codex")]
        provider: String,
        /// Skip the repository's configured checks when the agent goes idle.
        #[arg(long)]
        no_checks: bool,
        /// Commit, push, and open a pull request when the work settles.
        #[arg(long)]
        open_pr: bool,
        /// Open the pull request ready for review instead of as a draft.
        #[arg(long)]
        ready_pr: bool,
        /// Extra agent to run in the same workspace, as `provider` or
        /// `provider=prompt` (repeatable). Prompt defaults to the task prompt.
        #[arg(long = "agent")]
        agents: Vec<String>,
    },
    /// List background development tasks.
    BackgroundTasks {
        #[arg(long)]
        active_only: bool,
    },
    /// Show one background development task.
    BackgroundTask {
        background_task_id: i64,
    },
    /// Cancel a background development task.
    CancelBackgroundTask {
        background_task_id: i64,
    },
    /// Advance every active background task once, without waiting for the tick.
    TickBackgroundTasks,
    /// Create a GitHub pull request for a workspace (uses local `gh` auth).
    CreatePr {
        workspace: String,
        #[arg(long)]
        title: Option<String>,
        #[arg(long)]
        body: Option<String>,
        #[arg(long)]
        draft: bool,
        /// Fill title/body from the generated PR draft when not supplied.
        #[arg(long)]
        from_draft: bool,
    },
    /// Print the generated pull-request title and body for a workspace.
    PrDraft {
        workspace: String,
    },
    /// List workspace tasks.
    Tasks {
        workspace: String,
    },
    /// Create a workspace task.
    CreateTask {
        workspace: String,
        title: String,
        #[arg(long, default_value = "")]
        body: String,
        /// Files/areas this task is expected to touch (repeatable).
        #[arg(long = "area")]
        areas: Vec<String>,
    },
    /// Update a workspace task.
    UpdateTask {
        workspace: String,
        task_id: i64,
        #[arg(long)]
        title: Option<String>,
        #[arg(long)]
        body: Option<String>,
        /// todo | in_progress | blocked | review | done
        #[arg(long)]
        status: Option<String>,
        #[arg(long)]
        owner_session: Option<i64>,
        /// Human owner name/handle; pass an empty string to clear.
        #[arg(long)]
        owner: Option<String>,
        #[arg(long)]
        blocked_reason: Option<String>,
        /// Reviewer notes for this task.
        #[arg(long)]
        review_notes: Option<String>,
        #[arg(long = "area")]
        areas: Vec<String>,
    },
    /// Delete a workspace task.
    DeleteTask {
        workspace: String,
        task_id: i64,
    },
    /// Attach an agent session to a task (omit --task to detach).
    AssignSessionTask {
        workspace: String,
        session_id: i64,
        #[arg(long = "task")]
        task_id: Option<i64>,
    },
    /// Declare the files/areas an agent session intends to touch.
    SessionAreas {
        workspace: String,
        session_id: i64,
        #[arg(long = "area")]
        areas: Vec<String>,
    },
    /// List stored workspace summaries.
    Summaries {
        workspace: String,
    },
    /// Save a summary for a workspace/session/task/review/handoff scope.
    SaveSummary {
        workspace: String,
        /// workspace | session | task | review | handoff
        #[arg(long, default_value = "workspace")]
        scope: String,
        #[arg(long = "scope-id")]
        scope_id: Option<i64>,
        body: String,
        #[arg(long = "source")]
        source_refs: Vec<String>,
    },
    /// Delete a stored summary.
    DeleteSummary {
        workspace: String,
        summary_id: i64,
    },
    /// Draft an operational summary without storing it.
    DraftSummary {
        workspace: String,
        #[arg(long = "session")]
        session_id: Option<i64>,
    },
    /// Refresh and store a continuously maintained summary.
    RefreshSummary {
        workspace: String,
        /// workspace | session | current_chat | task
        #[arg(long = "scope-type", default_value = "workspace")]
        scope_type: String,
        #[arg(long = "scope-id")]
        scope_id: Option<i64>,
    },
    /// Print the combined workspace/current-chat/tasks context briefing.
    ContextBriefing {
        workspace: String,
        #[arg(long = "thread-id")]
        thread_id: Option<i64>,
    },
    /// Create native tasks from clear action items in chat.
    SyncChatTasks {
        workspace: String,
        #[arg(long = "thread-id")]
        thread_id: Option<i64>,
    },
    /// List branch-local context attachments.
    Context {
        workspace: String,
    },
    /// Add a branch-local context attachment.
    AddContext {
        workspace: String,
        body_or_ref: String,
        /// local | archivum
        #[arg(long, default_value = "local")]
        source: String,
        /// note | summary | context_pack | file | memory
        #[arg(long, default_value = "note")]
        kind: String,
        #[arg(long, default_value = "")]
        scope: String,
        #[arg(long)]
        pinned: bool,
    },
    /// Remove a context attachment.
    RemoveContext {
        workspace: String,
        attachment_id: i64,
    },
    /// List per-session diff contributions in a workspace.
    Contributions {
        workspace: String,
    },
    /// List overlapping agent sessions in a workspace.
    Overlaps {
        workspace: String,
    },
    /// List the commands/checks/runs executed for one agent session.
    SessionRuns {
        workspace: String,
        session_id: i64,
    },
    /// Persist a durable snapshot of one session's diff contribution.
    SnapshotContribution {
        workspace: String,
        session_id: i64,
        /// Known risks to record with the snapshot (repeatable).
        #[arg(long = "risk")]
        risks: Vec<String>,
        /// Blocker details to record with the snapshot (repeatable).
        #[arg(long = "blocker")]
        blockers: Vec<String>,
    },
    /// List the stored per-session diff contributions in a workspace.
    DiffContributions {
        workspace: String,
    },
}

#[derive(Debug, Subcommand)]
enum ArchcarQueueCommand {
    Add {
        thread_id: i64,
        #[arg(long, value_enum, default_value_t = CliArchcarInputKind::User)]
        kind: CliArchcarInputKind,
        #[arg(long, value_parser = session_kind_parser(), default_value = "codex")]
        session_kind: SessionKind,
        #[arg(long)]
        visible_input: Option<String>,
        input: Vec<String>,
    },
    List {
        thread_id: i64,
    },
    Remove {
        queue_id: i64,
    },
}

#[derive(Debug, Subcommand)]
enum ArchcarInteractionsCommand {
    List {
        #[arg(long)]
        thread_id: Option<i64>,
        #[arg(long)]
        all: bool,
        #[arg(long)]
        detail: bool,
    },
    Show {
        interaction_id: String,
    },
    Allow {
        interaction_id: String,
        #[arg(long)]
        always: bool,
    },
    Deny {
        interaction_id: String,
        #[arg(long)]
        message: Option<String>,
    },
    Answer {
        interaction_id: String,
        #[arg(long)]
        answers_json: String,
    },
}

#[derive(Debug, Subcommand)]
enum McpCommand {
    Status {
        workspace: String,
    },
    /// Run the Archductor MCP server on stdio (what an MCP client spawns).
    Serve {
        /// Refuse tools that change state.
        #[arg(long)]
        read_only: bool,
        /// Which tool surface to expose: `full` for an external client, or
        /// `session` for the small set an agent uses to keep its own workspace
        /// context current.
        #[arg(long, default_value = "full")]
        profile: String,
    },
    /// Register the Archductor MCP server with the agent CLIs on this device
    /// (claude and codex), so it appears alongside every other MCP server.
    Register {
        /// Register only this client (`claude` or `codex`). Defaults to both.
        #[arg(long)]
        client: Option<String>,
        /// Expose the full tool surface instead of the session profile.
        #[arg(long)]
        full: bool,
    },
    /// Remove the Archductor MCP server registration from the agent CLIs.
    Unregister {
        /// Unregister only this client (`claude` or `codex`). Defaults to both.
        #[arg(long)]
        client: Option<String>,
    },
    /// First-run setup for an MCP client: install the archcar background
    /// service, make sure an access token exists, and print the MCP client
    /// configuration. For a headless server, `archductor service setup` runs
    /// the same install and reports the daemon's environment instead.
    Setup {
        /// Address for the token-guarded TCP listener. Defaults to loopback.
        #[arg(long)]
        listen: Option<String>,
        /// Skip installing the native background service.
        #[arg(long)]
        no_service: bool,
        /// Path to the archcar binary, when it is not beside this one.
        #[arg(long)]
        archcar_path: Option<String>,
    },
}

#[derive(Debug, Subcommand)]
enum ServiceCommand {
    /// Headless first-run setup: install the background service, provision the
    /// access token, and print the client and MCP configuration.
    Setup {
        /// Address for the token-guarded TCP listener. Defaults to loopback.
        #[arg(long)]
        listen: Option<String>,
        /// Skip installing the native background service.
        #[arg(long)]
        no_service: bool,
        /// Path to the archcar binary, when it is not beside this one.
        #[arg(long)]
        archcar_path: Option<String>,
    },
    /// Install and start the archcar background service for this user.
    Install {
        /// Address for the token-guarded TCP listener (e.g. `7420`, or
        /// `0.0.0.0:7420` to accept connections from other machines).
        #[arg(long)]
        listen: Option<String>,
        #[arg(long)]
        archcar_path: Option<String>,
    },
    /// Stop and remove the archcar background service.
    Uninstall,
    /// Show whether the background service is installed and running.
    Status,
    /// Check the tools the daemon can reach through the *service's* PATH,
    /// which is narrower than your shell's and is the usual reason a
    /// service-hosted daemon fails where the CLI works.
    Doctor,
    /// Print the remote access token, creating one if needed.
    Token {
        /// Replace the existing token, invalidating current remote clients.
        #[arg(long)]
        rotate: bool,
    },
}

#[derive(Debug, Subcommand)]
enum ReviewCommand {
    Add {
        workspace: String,
        file: String,
        #[arg(long)]
        line: Option<i64>,
        body: Vec<String>,
    },
    List {
        workspace: String,
    },
    Resolve {
        id: i64,
    },
}

#[derive(Debug, Subcommand)]
enum RepoCommand {
    Add {
        path: PathBuf,
        #[arg(long)]
        name: Option<String>,
        #[arg(long, default_value = "origin")]
        remote: String,
        #[arg(long)]
        default_branch: Option<String>,
        #[arg(long)]
        workspace_parent: Option<PathBuf>,
    },
    List,
    Doctor {
        name: Option<String>,
    },
    Update {
        name: String,
    },
    Settings {
        name: String,
        #[command(subcommand)]
        command: RepoSettingsCommand,
    },
}

#[derive(Debug, Subcommand)]
enum RepoSettingsCommand {
    Export {
        #[arg(long)]
        local: bool,
        #[arg(long)]
        output: Option<PathBuf>,
    },
    Import {
        input: PathBuf,
        #[arg(long)]
        local: bool,
    },
}

#[derive(Debug, Subcommand)]
enum WorkspaceCommand {
    Create {
        repository: String,
        #[arg(long)]
        name: Option<String>,
        #[arg(long)]
        branch: Option<String>,
        #[arg(long)]
        base: Option<String>,
        #[arg(long)]
        from_issue: Option<u64>,
        #[arg(long)]
        from_pr: Option<u64>,
        #[arg(long)]
        from_linear: Option<String>,
        #[arg(long)]
        prompt: Option<String>,
        #[arg(long)]
        branch_prefix: Option<String>,
    },
    List {
        #[arg(long)]
        active: bool,
    },
    /// Hide a workspace from the sidebar. Its record, chats, branch, and
    /// worktree all stay (the repository's `archive` script, if any, still
    /// runs); `restore` brings it back.
    Archive {
        name: String,
        /// Retired: archive no longer touches the disk. Use `workspace delete`.
        #[arg(long, hide = true)]
        remove_worktree: bool,
    },
    /// Bring an archived workspace back into the sidebar.
    Restore {
        name: String,
    },
    /// Archive, remove the worktree, and delete the local branch, keeping the
    /// archived record in history.
    Discard {
        name: String,
    },
    /// Remove the worktree from disk (uncommitted changes included), delete the
    /// local branch, and drop the workspace record. Works on archived
    /// workspaces too.
    Delete {
        name: String,
        /// Accepted for older scripts; removing the worktree is now the default.
        #[arg(long, hide = true, conflicts_with = "keep_worktree")]
        remove_worktree: bool,
        /// Drop the record only and leave the worktree on disk.
        #[arg(long)]
        keep_worktree: bool,
        /// Accepted for older scripts; deleting the local branch is now the
        /// default.
        #[arg(long, hide = true, conflicts_with = "keep_branch")]
        delete_branch: bool,
        /// Keep the local branch instead of deleting it.
        #[arg(long)]
        keep_branch: bool,
    },
    Rename {
        name: String,
        new_name: String,
    },
    Duplicate {
        name: String,
        new_name: String,
        #[arg(long)]
        branch: Option<String>,
    },
    LinkDir {
        workspace: String,
        target: String,
    },
    UnlinkDir {
        workspace: String,
        target: String,
    },
    LinkedDirs {
        workspace: String,
    },
    Branch {
        workspace: String,
        #[command(subcommand)]
        command: WorkspaceBranchCommand,
    },
    Timeline {
        workspace: String,
        #[arg(long)]
        kind: Option<String>,
    },
    SourcePreflight,
}

#[derive(Debug, Subcommand)]
enum WorkspaceBranchCommand {
    Create { branch: String },
    Checkout { branch: String },
    Rename { branch: String },
    Delete { branch: String },
}

#[derive(Debug, Subcommand)]
enum SessionCommand {
    Start {
        workspace: String,
        #[arg(long, value_parser = session_kind_parser(), default_value = "shell")]
        kind: SessionKind,
        #[arg(long)]
        plan_mode: bool,
        #[arg(long)]
        fast_mode: bool,
        #[arg(long)]
        model: Option<String>,
        #[arg(long)]
        approval_mode: Option<String>,
        #[arg(long)]
        reasoning_mode: Option<String>,
        #[arg(long)]
        effort_mode: Option<String>,
        #[arg(long)]
        codex_personality: Option<String>,
        #[arg(long)]
        codex_goals: Option<String>,
        #[arg(long)]
        codex_skills: Option<String>,
    },
    Open {
        workspace: String,
        #[arg(long, value_parser = session_kind_parser(), default_value = "shell")]
        kind: SessionKind,
        #[arg(long)]
        terminal: Option<String>,
        #[arg(long)]
        print_command: bool,
        #[arg(long)]
        plan_mode: bool,
        #[arg(long)]
        fast_mode: bool,
        #[arg(long)]
        model: Option<String>,
        #[arg(long)]
        approval_mode: Option<String>,
        #[arg(long)]
        reasoning_mode: Option<String>,
        #[arg(long)]
        effort_mode: Option<String>,
        #[arg(long)]
        codex_personality: Option<String>,
        #[arg(long)]
        codex_goals: Option<String>,
        #[arg(long)]
        codex_skills: Option<String>,
    },
    Stop {
        workspace: String,
    },
    Attach {
        workspace: String,
        #[arg(long)]
        process_id: Option<i64>,
        #[arg(long)]
        print_pty_path: bool,
    },
    /// Send a message to an agent. A session busy mid-turn gets the message
    /// queued and delivered at its next turn boundary; `--immediate` steers the
    /// running turn instead, or goes next for an ACP agent, which cannot be
    /// steered.
    Send {
        workspace: String,
        /// Agent to message. Default: the provider of `--thread-id`, else of the
        /// workspace's most recent chat, else codex.
        #[arg(long, value_parser = session_kind_parser())]
        kind: Option<SessionKind>,
        #[arg(long)]
        thread_id: Option<i64>,
        #[arg(long, value_enum, default_value_t = CliArchcarInputKind::User)]
        input_kind: CliArchcarInputKind,
        #[arg(long)]
        visible_input: Option<String>,
        #[arg(long, default_value_t = 10_000)]
        timeout_ms: u64,
        #[arg(
            long,
            help = "Deliver now: steer an active agent turn, or send as soon as the current one ends for an agent that cannot be steered"
        )]
        immediate: bool,
        message: Vec<String>,
    },
    List {
        workspace: String,
    },
}

#[derive(Debug, Subcommand)]
enum PrCommand {
    Create {
        workspace: String,
        #[arg(long)]
        title: Option<String>,
        #[arg(long)]
        body: Option<String>,
        #[arg(long)]
        draft: bool,
        #[arg(long)]
        from_context: bool,
    },
    Checks {
        workspace: String,
    },
    Summary {
        workspace: String,
        #[arg(long)]
        agent_prompt: bool,
    },
    ResolveThread {
        workspace: String,
        thread_id: String,
    },
    ReopenThread {
        workspace: String,
        thread_id: String,
    },
    View {
        workspace: String,
    },
    Merge {
        workspace: String,
        #[arg(long)]
        method: Option<String>,
    },
}

#[derive(Debug, Subcommand)]
enum TodoCommand {
    Add {
        workspace: String,
        text: Vec<String>,
    },
    List {
        workspace: String,
    },
    Done {
        id: i64,
    },
    Sync {
        workspace: String,
    },
}

#[derive(Debug, Subcommand)]
enum CheckpointCommand {
    Create {
        workspace: String,
        #[arg(long)]
        session: Option<i64>,
        message: Vec<String>,
    },
    List {
        workspace: String,
    },
    /// Diff a checkpoint against the current working tree.
    Compare {
        workspace: String,
        id: i64,
    },
    Restore {
        workspace: String,
        id: i64,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
enum CliArchcarInputKind {
    User,
    ReviewPrompt,
    ControlCommand,
    RawTerminal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
enum CliWorkspaceGitAction {
    CreatePr,
    PushBranch,
    MergePr,
    OpenPr,
}

#[cfg(windows)]
fn main() -> Result<()> {
    thread::Builder::new()
        .name("archductor-cli".to_owned())
        .stack_size(8 * 1024 * 1024)
        .spawn(run_cli)?
        .join()
        .map_err(|panic| {
            if let Some(message) = panic.downcast_ref::<&str>() {
                anyhow::anyhow!("archductor CLI panicked: {message}")
            } else if let Some(message) = panic.downcast_ref::<String>() {
                anyhow::anyhow!("archductor CLI panicked: {message}")
            } else {
                anyhow::anyhow!("archductor CLI panicked")
            }
        })?
}

#[cfg(not(windows))]
fn main() -> Result<()> {
    run_cli()
}

/// Environment opt-out for the behind-latest notice. Scripts that parse CLI
/// output should not need it — the notice goes to stderr — but a CI log full
/// of upgrade nags is still noise someone will want gone.
const UPDATE_NOTICE_OPT_OUT: &str = "ARCHDUCTOR_NO_UPDATE_NOTICE";

/// Tell the user, once per command, that this build is behind the latest
/// release. Reads the cache the daemon refreshes; never touches the network,
/// so it costs nothing and works offline.
///
/// stderr, not stdout: several commands emit JSON that a caller parses.
fn print_update_notice(paths: &AppPaths) {
    // A dev build has no release version to compare against, so it would
    // otherwise nag on every command.
    if !archductor_core::update_check::is_release_build() {
        return;
    }
    if archductor_core::env_flags::enabled(UPDATE_NOTICE_OPT_OUT) {
        return;
    }
    if let Some(notice) = archductor_core::update_check::cached_update_notice(
        paths,
        archductor_core::update_check::current_version(),
    ) {
        eprintln!("{notice}");
    }
}

/// What `workspace delete` says about uncommitted changes it threw away.
/// Commits are only promised to survive when the branch holding them does.
fn discarded_changes_message(
    discarded: Option<usize>,
    branch: &str,
    delete_branch: bool,
) -> Option<String> {
    let kept = if delete_branch {
        String::new()
    } else {
        format!("; commits on {branch} are kept")
    };
    match discarded {
        Some(0) => None,
        Some(count) => Some(format!("Discarded {count} uncommitted change(s){kept}")),
        None => Some(format!(
            "Could not count uncommitted changes before removing it; any there were discarded{kept}"
        )),
    }
}

fn run_cli() -> Result<()> {
    if handle_archcar_claude_hook()? {
        return Ok(());
    }
    if should_run_archcar_server_mode(std::env::args()) {
        // The daemon clients launch by default (see `archcar::client`), so it
        // needs the same raised open-file limit as the `archcar` binary.
        archductor_core::fd_limit::raise_for_daemon();
        let paths = AppPaths::from_env();
        reconcile_managed_sessions_on_startup(&paths)?;
        return ArchcarServer::bind(paths)?.serve();
    }
    let cli = Cli::parse();
    let paths = AppPaths::from_env();

    print_update_notice(&paths);

    // These commands read this machine's SQLite database directly. Pointed at a
    // remote daemon they would quietly maintain a second, divergent inventory
    // while `remote status` and every `archcar` verb talk to the server.
    if let Some(name) = local_store_command_name(&cli.command) {
        if let Some(ArchcarEndpoint::Remote { address, .. }) = configured_remote_endpoint(&paths)? {
            anyhow::bail!(
                "`archductor {name}` reads this machine's database, but Archductor is connected to \
                 the remote daemon at {address}.\nUse `archductor archcar <command>` for \
                 remote-backed work, or run `archductor remote disconnect` first."
            );
        }
    }

    match cli.command {
        Command::Doctor => print_doctor(doctor::report_from_host()),
        Command::Setup { recheck } => print_setup(doctor::setup_report(recheck, &[])),
        Command::Settings { command } => match command {
            AppSettingsCommand::Export { output } => {
                let contents = app_shared_settings_to_toml(&paths.shared_settings_path())?;
                fs::write(&output, contents)
                    .with_context(|| format!("write {}", output.display()))?;
                println!("Exported Shared settings to {}", output.display());
            }
            AppSettingsCommand::Import { input } => {
                let contents = fs::read_to_string(&input)
                    .with_context(|| format!("read {}", input.display()))?;
                save_app_shared_settings_from_toml(&paths.shared_settings_path(), &contents)?;
                let refreshed = refresh_all_repository_prompt_snapshots(&paths)?;
                println!(
                    "Imported Shared settings from {} and refreshed {refreshed} prompt snapshot(s)",
                    input.display()
                );
            }
        },
        Command::Layout { command } => {
            let client = ArchcarClient::from_paths(&paths);
            match command {
                LayoutCommand::Presets { repository } => {
                    let presets = layout_presets_from_response(
                        client.send(ArchcarRequest::ListLayoutPresets)?,
                    )?;
                    let default = match repository {
                        Some(repository) => match client.send(ArchcarRequest::GetSettings {
                            repository: Some(repository),
                        })? {
                            ArchcarResponse::Settings { toml, .. } => {
                                repository_settings_from_toml(&toml)?
                                    .customization
                                    .view
                                    .default_layout_preset
                            }
                            ArchcarResponse::Error { message } => anyhow::bail!(message),
                            response => anyhow::bail!(
                                "unexpected layout settings response: {}",
                                archductor_core::archcar::protocol::archcar_response_summary(
                                    &response
                                )
                            ),
                        },
                        None => None,
                    };
                    print!(
                        "{}",
                        render_layout_preset_list(&presets, default.as_deref())
                    );
                }
                LayoutCommand::Show { id } => {
                    let presets = layout_presets_from_response(
                        client.send(ArchcarRequest::ListLayoutPresets)?,
                    )?;
                    let preset = presets
                        .into_iter()
                        .find(|preset| preset.id == id)
                        .with_context(|| format!("unknown layout preset {id}"))?;
                    println!("{}", preset.layout_json);
                }
                LayoutCommand::Delete { id } => {
                    print_archcar_response(client.send(ArchcarRequest::DeleteLayoutPreset { id })?);
                }
                LayoutCommand::SetDefault { id, repository } => {
                    print_archcar_response(client.send(
                        ArchcarRequest::SetProjectDefaultPreset {
                            repository,
                            preset_id: id,
                        },
                    )?);
                }
            }
        }
        Command::Import { command } => match command {
            ImportCommand::Conductor { source } => {
                let source = source.unwrap_or_else(default_conductor_app_database);
                let summary = import_conductor_app_database(&source, &paths.database_path)?;
                println!(
                    "Imported {} repositories and {} workspaces from {}",
                    summary.repositories_imported,
                    summary.workspaces_imported,
                    source.display()
                );
                if summary.renamed_duplicate_workspaces > 0 {
                    println!(
                        "Renamed {} duplicate workspace(s) with repository prefixes for CLI safety.",
                        summary.renamed_duplicate_workspaces
                    );
                }
                if summary.skipped_workspaces > 0 {
                    println!(
                        "Skipped {} workspace(s) with missing repository or name data.",
                        summary.skipped_workspaces
                    );
                }
            }
        },
        Command::History { command } => {
            let store = WorkspaceStore::open_app_with_logs(paths.database_path, paths.logs_dir)?;
            match command {
                HistoryCommand::List { workspace } => {
                    let workspace_path = workspace
                        .as_deref()
                        .map(|name| store.workspace_path(name))
                        .transpose()?;
                    let sessions = store.list_local_chat_history(workspace_path.as_deref())?;
                    print!("{}", render_history_list(&sessions));
                }
                HistoryCommand::Show { process_id } => {
                    let messages = store.local_chat_history_messages(process_id)?;
                    print!("{}", render_history_messages(&messages));
                }
            }
        }
        Command::Archductor { command } => archductor_cmd::run(&paths, command)?,
        Command::Archcar { command } => {
            // The stdio proxy is the far side of the ssh transport: it must
            // reach *this* machine's daemon even when this machine also has a
            // remote profile saved, so it never goes through `from_paths`.
            if let ArchcarCommand::StdioProxy { quiet } = command {
                return run_stdio_proxy(&paths, quiet);
            }
            let client = ArchcarClient::from_paths(&paths);
            match command {
                ArchcarCommand::Ensure { workspace, kind } => {
                    print_archcar_response(client.send(
                        ArchcarRequest::EnsureWorkspaceDefaultSession {
                            workspace,
                            kind,
                            harness: None,
                        },
                    )?);
                }
                ArchcarCommand::Spawn { workspace, kind } => {
                    print_archcar_response(client.send(ArchcarRequest::SpawnSession {
                        workspace,
                        kind,
                        harness: None,
                    })?);
                }
                ArchcarCommand::Status { session_id } => {
                    print_archcar_response(
                        client.send(ArchcarRequest::GetSessionStatus { session_id })?,
                    );
                }
                ArchcarCommand::Screen { session_id } => {
                    print_archcar_response(
                        client.send(ArchcarRequest::GetSessionScreen { session_id })?,
                    );
                }
                ArchcarCommand::Messages { thread_id } => {
                    match client.send(ArchcarRequest::GetSessionMessages { thread_id })? {
                        ArchcarResponse::Error { message } => anyhow::bail!(message),
                        response => print_archcar_response(response),
                    }
                }
                ArchcarCommand::PlanMode { thread_id, on, off } => {
                    let plan_mode = if off { false } else { on || !off };
                    match client.send(ArchcarRequest::SetChatPlanMode {
                        thread_id,
                        plan_mode,
                    })? {
                        ArchcarResponse::Error { message } => anyhow::bail!(message),
                        response => print_archcar_response(response),
                    }
                }
                ArchcarCommand::ApprovalMode { thread_id, on, off } => {
                    let ask = if off { false } else { on || !off };
                    match client.send(ArchcarRequest::SetChatApprovalMode {
                        thread_id,
                        mode: if ask { "default" } else { "bypassPermissions" }.to_owned(),
                    })? {
                        ArchcarResponse::Error { message } => anyhow::bail!(message),
                        response => print_archcar_response(response),
                    }
                }
                ArchcarCommand::Plan { thread_id } => {
                    match client.send(ArchcarRequest::GetChatPlan { thread_id })? {
                        ArchcarResponse::Error { message } => anyhow::bail!(message),
                        response => print_archcar_response(response),
                    }
                }
                ArchcarCommand::SaveAttachment {
                    thread_id,
                    file,
                    label,
                    kind,
                } => {
                    let size = std::fs::metadata(&file)
                        .with_context(|| format!("inspect attachment {}", file.display()))?
                        .len();
                    if size > MAX_CHAT_ATTACHMENT_BYTES as u64 {
                        anyhow::bail!("attachment {} is larger than 25 MiB", file.display());
                    }
                    let bytes = std::fs::read(&file)
                        .with_context(|| format!("read attachment {}", file.display()))?;
                    let label = label.unwrap_or_else(|| {
                        file.file_name()
                            .and_then(|name| name.to_str())
                            .unwrap_or("attachment.bin")
                            .to_owned()
                    });
                    let kind = kind.unwrap_or_else(|| attachment_kind_from_label(&label));
                    match client.send(ArchcarRequest::SaveChatAttachment {
                        thread_id,
                        label,
                        kind,
                        data_base64: base64::engine::general_purpose::STANDARD.encode(bytes),
                    })? {
                        ArchcarResponse::ChatPasteSaved { relative_path, .. } => {
                            println!("@{relative_path}");
                        }
                        ArchcarResponse::Error { message } => anyhow::bail!(message),
                        response => print_archcar_response(response),
                    }
                }
                ArchcarCommand::Queue { command } => match command {
                    ArchcarQueueCommand::Add {
                        thread_id,
                        kind,
                        session_kind,
                        visible_input,
                        input,
                    } => match client.send(ArchcarRequest::QueueChatInput {
                        thread_id,
                        input: input.join(" "),
                        visible_input,
                        kind: kind.into(),
                        session_kind,
                        verbatim: false,
                    })? {
                        ArchcarResponse::Error { message } => anyhow::bail!(message),
                        response => print_archcar_response(response),
                    },
                    ArchcarQueueCommand::List { thread_id } => {
                        match client.send(ArchcarRequest::ListQueuedChatInputs { thread_id })? {
                            ArchcarResponse::Error { message } => anyhow::bail!(message),
                            ArchcarResponse::QueuedChatInputs { inputs, .. } => {
                                print!("{}", render_queued_archcar_inputs(&inputs));
                            }
                            response => print_archcar_response(response),
                        }
                    }
                    ArchcarQueueCommand::Remove { queue_id } => {
                        match client.send(ArchcarRequest::RemoveQueuedChatInput { queue_id })? {
                            ArchcarResponse::Error { message } => anyhow::bail!(message),
                            response => print_archcar_response(response),
                        }
                    }
                },
                ArchcarCommand::Interactions { command } => match command {
                    ArchcarInteractionsCommand::List {
                        thread_id,
                        all,
                        detail,
                    } => match client.send(ArchcarRequest::ListProviderInteractions {
                        thread_id,
                        pending_only: !all,
                    })? {
                        ArchcarResponse::Error { message } => anyhow::bail!(message),
                        ArchcarResponse::ProviderInteractions { interactions } => {
                            print!("{}", render_provider_interactions(&interactions, detail));
                        }
                        response => print_archcar_response(response),
                    },
                    ArchcarInteractionsCommand::Show { interaction_id } => {
                        match client
                            .send(ArchcarRequest::GetProviderInteraction { interaction_id })?
                        {
                            ArchcarResponse::Error { message } => anyhow::bail!(message),
                            ArchcarResponse::ProviderInteraction { interaction } => {
                                print!("{}", render_provider_interaction_detail(&interaction));
                            }
                            response => print_archcar_response(response),
                        }
                    }
                    ArchcarInteractionsCommand::Allow {
                        interaction_id,
                        always,
                    } => match client.send(ArchcarRequest::ResolveProviderInteraction {
                        interaction_id,
                        resolution: archcar_allow_resolution(always)?,
                    })? {
                        ArchcarResponse::Error { message } => anyhow::bail!(message),
                        response => print_archcar_response(response),
                    },
                    ArchcarInteractionsCommand::Deny {
                        interaction_id,
                        message,
                    } => match client.send(ArchcarRequest::ResolveProviderInteraction {
                        interaction_id,
                        resolution: ProviderInteractionResolution::Deny { reason: message },
                    })? {
                        ArchcarResponse::Error { message } => anyhow::bail!(message),
                        response => print_archcar_response(response),
                    },
                    ArchcarInteractionsCommand::Answer {
                        interaction_id,
                        answers_json,
                    } => {
                        let answers = parse_answers_json(&answers_json)?;
                        match client.send(ArchcarRequest::ResolveProviderInteraction {
                            interaction_id,
                            resolution: ProviderInteractionResolution::Answer { answers },
                        })? {
                            ArchcarResponse::Error { message } => anyhow::bail!(message),
                            response => print_archcar_response(response),
                        }
                    }
                },
                ArchcarCommand::Send {
                    session_id,
                    kind,
                    visible_input,
                    immediate,
                    input,
                } => {
                    print_archcar_response(client.send(ArchcarRequest::SendInput {
                        session_id,
                        input: input.join(" "),
                        visible_input,
                        kind: kind.into(),
                        delivery: cli_input_delivery(immediate),
                    })?);
                }
                ArchcarCommand::Model { session_id, model } => {
                    match client.send(ArchcarRequest::SetSessionModel {
                        session_id,
                        model: Some(model),
                    })? {
                        ArchcarResponse::Error { message } => anyhow::bail!(message),
                        response => print_archcar_response(response),
                    }
                }
                ArchcarCommand::Effort { session_id, level } => {
                    match client.send(ArchcarRequest::SetSessionEffort {
                        session_id,
                        effort: Some(level),
                    })? {
                        ArchcarResponse::Error { message } => anyhow::bail!(message),
                        response => print_archcar_response(response),
                    }
                }
                ArchcarCommand::Fast { session_id, off } => {
                    match client.send(ArchcarRequest::SetSessionFastMode {
                        session_id,
                        fast_mode: !off,
                    })? {
                        ArchcarResponse::Error { message } => anyhow::bail!(message),
                        response => print_archcar_response(response),
                    }
                }
                ArchcarCommand::PermissionMode { session_id, mode } => {
                    match client
                        .send(ArchcarRequest::SetSessionPermissionMode { session_id, mode })?
                    {
                        ArchcarResponse::Error { message } => anyhow::bail!(message),
                        response => print_archcar_response(response),
                    }
                }
                ArchcarCommand::Interrupt { session_id } => {
                    match client.send(ArchcarRequest::InterruptTurn { session_id })? {
                        ArchcarResponse::Error { message } => anyhow::bail!(message),
                        response => print_archcar_response(response),
                    }
                }
                ArchcarCommand::Resize {
                    session_id,
                    rows,
                    cols,
                } => {
                    print_archcar_response(client.send(ArchcarRequest::ResizeSession {
                        session_id,
                        rows,
                        cols,
                    })?);
                }
                ArchcarCommand::Kill { session_id } => {
                    print_archcar_response(confirmed_session_stop(
                        client.send(ArchcarRequest::KillSession { session_id })?,
                    )?);
                }
                ArchcarCommand::Workspaces => {
                    print_archcar_response(client.send(ArchcarRequest::ListWorkspaces)?);
                }
                // Handled above, before the client is built: the proxy has to
                // reach the local daemon regardless of any remote profile.
                ArchcarCommand::StdioProxy { .. } => unreachable!("dispatched before this match"),
                ArchcarCommand::PushBranch { workspace, force } => {
                    print_archcar_response(
                        client.send(ArchcarRequest::PushBranch { workspace, force })?,
                    );
                }
                ArchcarCommand::ServiceStatus => {
                    print_archcar_response(client.send(ArchcarRequest::GetServiceStatus)?);
                }
                ArchcarCommand::UpdateStatus => {
                    print_archcar_response(client.send(ArchcarRequest::GetUpdateStatus)?);
                }
                ArchcarCommand::Update { version, force } => {
                    update_daemon(&client, "the connected daemon", false, version, force)?;
                }
                ArchcarCommand::AutoUpdate { state } => {
                    print_archcar_response(client.send(ArchcarRequest::SetAutoUpdate {
                        enabled: state == "on",
                    })?);
                }
                ArchcarCommand::Achievements { locked, names } => {
                    match client.send(ArchcarRequest::GetAchievements)? {
                        ArchcarResponse::Achievements { summary } => {
                            print!("{}", render_achievements(&summary, locked, names));
                        }
                        ArchcarResponse::Error { message } => anyhow::bail!(message),
                        other => print_archcar_response(other),
                    }
                }
                ArchcarCommand::ServiceDoctor => {
                    print_archcar_response(client.send(ArchcarRequest::ServiceDoctor)?);
                }
                ArchcarCommand::InventorySnapshot => {
                    match client.send(ArchcarRequest::GetInventorySnapshot)? {
                        ArchcarResponse::Error { message } => anyhow::bail!(message),
                        response => print_archcar_response(response),
                    }
                }
                ArchcarCommand::Repositories => {
                    print_archcar_response(client.send(ArchcarRequest::ListRepositories)?);
                }
                ArchcarCommand::Skills => {
                    print_archcar_response(client.send(ArchcarRequest::ListSkills)?);
                }
                ArchcarCommand::WorkflowRuns { workspace } => {
                    print_archcar_response(
                        client.send(ArchcarRequest::ListWorkflowRuns { workspace })?,
                    );
                }
                ArchcarCommand::SkillCatalog => {
                    print_archcar_response(client.send(ArchcarRequest::ListSkillCatalog)?);
                }
                ArchcarCommand::InstallSkill { name, provider } => {
                    print_archcar_response(client.send(ArchcarRequest::InstallCatalogSkill {
                        name,
                        providers: provider,
                    })?);
                }
                ArchcarCommand::SyncPlan => {
                    print_archcar_response(client.send(ArchcarRequest::GetSyncPlan {
                        selection: Default::default(),
                    })?);
                }
                ArchcarCommand::Sync => {
                    print_archcar_response(client.send(ArchcarRequest::ApplySync {
                        selection: Default::default(),
                    })?);
                }
                ArchcarCommand::AddRepository {
                    path,
                    name,
                    remote_name,
                    default_branch,
                    workspace_parent,
                } => {
                    print_archcar_response(client.send(ArchcarRequest::AddRepository {
                        path,
                        name,
                        remote_name,
                        default_branch,
                        workspace_parent,
                    })?);
                }
                ArchcarCommand::CreateWorkspace {
                    repository,
                    name,
                    branch,
                    base_ref,
                } => {
                    print_archcar_response(client.send(ArchcarRequest::CreateWorkspace {
                        repository,
                        name,
                        branch,
                        base_ref,
                    })?);
                }
                ArchcarCommand::ChatThreads { workspace } => {
                    print_archcar_response(
                        client.send(ArchcarRequest::ListChatThreads { workspace })?,
                    );
                }
                ArchcarCommand::ClosedChats { workspace } => {
                    print_archcar_response(
                        client.send(ArchcarRequest::ListClosedChatThreads { workspace })?,
                    );
                }
                ArchcarCommand::ChatProjection {
                    thread_id,
                    full,
                    limit,
                } => match client.send(ArchcarRequest::GetChatProjection { thread_id, limit })? {
                    ArchcarResponse::ChatProjection {
                        thread_id,
                        items,
                        total_top_level,
                        ..
                    } => {
                        print!(
                            "{}",
                            format_chat_projection(thread_id, &items, full, total_top_level)
                        );
                    }
                    other => print_archcar_response(other),
                },
                ArchcarCommand::ChatTranscripts { workspace, limit } => {
                    print_archcar_response(
                        client.send(ArchcarRequest::ListChatTranscripts { workspace, limit })?,
                    );
                }
                ArchcarCommand::ChatTranscript { thread_id } => {
                    print_archcar_response(
                        client.send(ArchcarRequest::GetChatTranscript { thread_id })?,
                    );
                }
                ArchcarCommand::ForkChat {
                    thread_id,
                    through_message_id,
                    through_timeline_seq,
                    new_workspace,
                    workspace_name,
                    workspace_branch,
                    base_ref,
                    title,
                } => {
                    print_archcar_response(client.send(ArchcarRequest::ForkChatThread {
                        thread_id,
                        through_message_id,
                        through_timeline_seq,
                        new_workspace: new_workspace.then_some(
                            archductor_core::archcar::protocol::ForkWorkspaceRequest {
                                name: workspace_name,
                                branch: workspace_branch,
                                base_ref,
                            },
                        ),
                        title,
                    })?);
                }
                ArchcarCommand::ContextPlans { workspace } => {
                    print_archcar_response(
                        client.send(ArchcarRequest::ListContextPlans { workspace })?,
                    );
                }
                ArchcarCommand::WorkspaceFiles { workspace } => {
                    print_archcar_response(
                        client.send(ArchcarRequest::ListWorkspaceFiles { workspace })?,
                    );
                }
                ArchcarCommand::RunScript { workspace } => {
                    print_archcar_response(
                        client.send(ArchcarRequest::RunWorkspaceScript { workspace })?,
                    );
                }
                ArchcarCommand::StopScript { workspace } => {
                    print_archcar_response(
                        client.send(ArchcarRequest::StopWorkspaceScript { workspace })?,
                    );
                }
                ArchcarCommand::RunLog { workspace } => {
                    print_archcar_response(client.send(ArchcarRequest::GetRunLog { workspace })?);
                }
                ArchcarCommand::Timeline { workspace } => {
                    print_archcar_response(
                        client.send(ArchcarRequest::ListWorkspaceTimeline { workspace })?,
                    );
                }
                ArchcarCommand::Conflicts { workspace } => {
                    print_archcar_response(
                        client.send(ArchcarRequest::ListWorkspaceConflicts { workspace })?,
                    );
                }
                ArchcarCommand::LinkedDirs { workspace } => {
                    print_archcar_response(
                        client.send(ArchcarRequest::ListLinkedDirectories { workspace })?,
                    );
                }
                ArchcarCommand::Commits { workspace, limit } => {
                    print_archcar_response(
                        client.send(ArchcarRequest::GetRecentCommits { workspace, limit })?,
                    );
                }
                ArchcarCommand::CommitDraft { workspace } => {
                    print_archcar_response(
                        client.send(ArchcarRequest::GetCommitMessageDraft { workspace })?,
                    );
                }
                ArchcarCommand::CommitDiff {
                    workspace,
                    commit,
                    path,
                } => {
                    print_archcar_response(client.send(ArchcarRequest::GetCommitDiff {
                        workspace,
                        commit,
                        path,
                    })?);
                }
                ArchcarCommand::CheckList { workspace } => {
                    print_archcar_response(
                        client.send(ArchcarRequest::ListWorkspaceChecks { workspace })?,
                    );
                }
                ArchcarCommand::RunCheck { workspace, key } => {
                    print_archcar_response(
                        client.send(ArchcarRequest::RunWorkspaceCheck { workspace, key })?,
                    );
                }
                ArchcarCommand::CheckLog { workspace } => {
                    print_archcar_response(client.send(ArchcarRequest::GetCheckLog { workspace })?);
                }
                ArchcarCommand::Commit {
                    workspace,
                    message,
                    stage_all,
                } => {
                    // A refused commit has to fail the command: printing the
                    // error and exiting 0 let a script carry on as if the
                    // commit had landed.
                    match client.send(ArchcarRequest::CommitWorkspaceChanges {
                        workspace: workspace.clone(),
                        message,
                        stage_all,
                    })? {
                        ArchcarResponse::Error { message } => {
                            anyhow::bail!("could not commit `{workspace}`: {message}")
                        }
                        response => print_archcar_response(response),
                    }
                }
                ArchcarCommand::CreateFromLinear { repository, issue } => {
                    print_archcar_response(client.send(
                        ArchcarRequest::CreateWorkspaceFromLinear {
                            repository,
                            issue_id: issue,
                            name: None,
                            branch: None,
                            base_ref: None,
                        },
                    )?);
                }
                ArchcarCommand::PrReadiness { workspace } => {
                    print_archcar_response(
                        client.send(ArchcarRequest::GetPullRequestReadiness { workspace })?,
                    );
                }
                ArchcarCommand::GitActionPrompt {
                    workspace,
                    action,
                    thread,
                } => {
                    print_archcar_response(client.send(
                        ArchcarRequest::GetWorkspaceGitActionPrompt {
                            workspace,
                            action: action.into(),
                            thread_id: thread,
                        },
                    )?);
                }
                ArchcarCommand::SpotlightStatus { workspace } => {
                    print_archcar_response(
                        client.send(ArchcarRequest::GetSpotlightStatus { workspace })?,
                    );
                }
                ArchcarCommand::SpotlightStart { workspace } => {
                    print_archcar_response(
                        client.send(ArchcarRequest::StartSpotlight { workspace })?,
                    );
                }
                ArchcarCommand::SpotlightStop { workspace } => {
                    print_archcar_response(
                        client.send(ArchcarRequest::StopSpotlight { workspace })?,
                    );
                }
                ArchcarCommand::ReadFile { workspace, path } => {
                    print_archcar_response(
                        client.send(ArchcarRequest::ReadWorkspaceFile { workspace, path })?,
                    );
                }
                ArchcarCommand::WriteFile {
                    workspace,
                    path,
                    content,
                } => {
                    let content = match content {
                        Some(c) => c,
                        None => {
                            let mut buf = String::new();
                            std::io::Read::read_to_string(&mut std::io::stdin(), &mut buf)?;
                            buf
                        }
                    };
                    print_archcar_response(client.send(ArchcarRequest::WriteWorkspaceFile {
                        workspace,
                        path,
                        content,
                    })?);
                }
                ArchcarCommand::WorkspaceChanges {
                    workspace,
                    all,
                    commit,
                } => {
                    let scope = change_scope(
                        commit,
                        if all {
                            WorkspaceChangeScope::All
                        } else {
                            WorkspaceChangeScope::Uncommitted
                        },
                    );
                    print_archcar_response(
                        client.send(ArchcarRequest::GetWorkspaceChanges { workspace, scope })?,
                    );
                }
                ArchcarCommand::WorkspaceDiff {
                    workspace,
                    path,
                    uncommitted,
                    commit,
                } => {
                    let scope = change_scope(
                        commit,
                        if uncommitted {
                            WorkspaceChangeScope::Uncommitted
                        } else {
                            WorkspaceChangeScope::All
                        },
                    );
                    print_archcar_response(client.send(ArchcarRequest::GetWorkspaceDiff {
                        workspace,
                        path,
                        scope,
                    })?);
                }
                ArchcarCommand::Todos { workspace } => {
                    print_archcar_response(client.send(ArchcarRequest::ListTodos { workspace })?);
                }
                ArchcarCommand::StartBackgroundTask {
                    repository,
                    prompt,
                    title,
                    name,
                    branch,
                    base,
                    provider,
                    no_checks,
                    open_pr,
                    ready_pr,
                    agents,
                } => {
                    let extra_agents = agents
                        .into_iter()
                        .map(|spec| match spec.split_once('=') {
                            Some((provider, prompt)) => BackgroundAgentSpec {
                                provider: provider.trim().to_owned(),
                                prompt: Some(prompt.trim().to_owned()),
                            },
                            None => BackgroundAgentSpec {
                                provider: spec.trim().to_owned(),
                                prompt: None,
                            },
                        })
                        .collect();
                    print_archcar_response(client.send(ArchcarRequest::StartBackgroundTask {
                        input: StartBackgroundTask {
                            repository,
                            prompt,
                            title,
                            workspace_name: name,
                            branch,
                            base_ref: base,
                            provider,
                            run_checks: !no_checks,
                            open_pr,
                            draft_pr: !ready_pr,
                            extra_agents,
                        },
                    })?);
                }
                ArchcarCommand::BackgroundTasks { active_only } => {
                    print_archcar_response(
                        client.send(ArchcarRequest::ListBackgroundTasks { active_only })?,
                    );
                }
                ArchcarCommand::BackgroundTask { background_task_id } => {
                    print_archcar_response(
                        client.send(ArchcarRequest::GetBackgroundTask { background_task_id })?,
                    );
                }
                ArchcarCommand::CancelBackgroundTask { background_task_id } => {
                    print_archcar_response(
                        client.send(ArchcarRequest::CancelBackgroundTask { background_task_id })?,
                    );
                }
                ArchcarCommand::TickBackgroundTasks => {
                    print_archcar_response(client.send(ArchcarRequest::TickBackgroundTasks)?);
                }
                ArchcarCommand::CreatePr {
                    workspace,
                    title,
                    body,
                    draft,
                    from_draft,
                } => {
                    let (title, body) = if from_draft && (title.is_none() || body.is_none()) {
                        match client.send(ArchcarRequest::GetPullRequestDraft {
                            workspace: workspace.clone(),
                        })? {
                            ArchcarResponse::PullRequestDraft {
                                title: drafted_title,
                                body: drafted_body,
                                ..
                            } => (
                                Some(title.unwrap_or(drafted_title)),
                                Some(body.unwrap_or(drafted_body)),
                            ),
                            ArchcarResponse::Error { message } => anyhow::bail!(message),
                            other => {
                                print_archcar_response(other);
                                (title, body)
                            }
                        }
                    } else {
                        (title, body)
                    };
                    print_archcar_response(client.send(ArchcarRequest::CreatePullRequest {
                        workspace,
                        title,
                        body,
                        draft,
                    })?);
                }
                ArchcarCommand::PrDraft { workspace } => {
                    print_archcar_response(
                        client.send(ArchcarRequest::GetPullRequestDraft { workspace })?,
                    );
                }
                ArchcarCommand::Attention { json } => {
                    let response = client.send(ArchcarRequest::ListAttention {})?;
                    match response {
                        // The shared printer is line-oriented text; the JSON
                        // form is the queue itself, in the daemon's order.
                        ArchcarResponse::Attention { queue } if json => {
                            println!("{}", serde_json::to_string_pretty(&queue)?);
                        }
                        other => print_archcar_response(other),
                    }
                }
                ArchcarCommand::Tasks { workspace } => {
                    print_archcar_response(client.send(ArchcarRequest::ListTasks { workspace })?);
                }
                ArchcarCommand::CreateTask {
                    workspace,
                    title,
                    body,
                    areas,
                } => {
                    print_archcar_response(client.send(ArchcarRequest::CreateTask {
                        workspace,
                        title,
                        body,
                        intended_areas: areas,
                    })?);
                }
                ArchcarCommand::UpdateTask {
                    workspace,
                    task_id,
                    title,
                    body,
                    status,
                    owner_session,
                    owner,
                    blocked_reason,
                    review_notes,
                    areas,
                } => {
                    let update = TaskUpdate {
                        title,
                        body,
                        status,
                        owner_session_id: owner_session.map(Some),
                        owner: owner.map(Some),
                        intended_areas: (!areas.is_empty()).then_some(areas),
                        blocked_reason: blocked_reason.map(Some),
                        review_notes,
                    };
                    print_archcar_response(client.send(ArchcarRequest::UpdateTask {
                        workspace,
                        task_id,
                        update,
                    })?);
                }
                ArchcarCommand::DeleteTask { workspace, task_id } => {
                    print_archcar_response(
                        client.send(ArchcarRequest::DeleteTask { workspace, task_id })?,
                    );
                }
                ArchcarCommand::AssignSessionTask {
                    workspace,
                    session_id,
                    task_id,
                } => {
                    print_archcar_response(client.send(ArchcarRequest::AssignSessionTask {
                        workspace,
                        session_id,
                        task_id,
                    })?);
                }
                ArchcarCommand::SessionAreas {
                    workspace,
                    session_id,
                    areas,
                } => {
                    print_archcar_response(client.send(
                        ArchcarRequest::SetSessionIntendedAreas {
                            workspace,
                            session_id,
                            areas,
                        },
                    )?);
                }
                ArchcarCommand::Summaries { workspace } => {
                    print_archcar_response(
                        client.send(ArchcarRequest::ListSummaries { workspace })?,
                    );
                }
                ArchcarCommand::SaveSummary {
                    workspace,
                    scope,
                    scope_id,
                    body,
                    source_refs,
                } => {
                    print_archcar_response(client.send(ArchcarRequest::SaveSummary {
                        workspace,
                        scope_type: scope,
                        scope_id,
                        body_markdown: body,
                        source_refs,
                    })?);
                }
                ArchcarCommand::DeleteSummary {
                    workspace,
                    summary_id,
                } => {
                    print_archcar_response(client.send(ArchcarRequest::DeleteSummary {
                        workspace,
                        summary_id,
                    })?);
                }
                ArchcarCommand::DraftSummary {
                    workspace,
                    session_id,
                } => {
                    print_archcar_response(client.send(ArchcarRequest::DraftSummary {
                        workspace,
                        session_id,
                    })?);
                }
                ArchcarCommand::RefreshSummary {
                    workspace,
                    scope_type,
                    scope_id,
                } => {
                    print_archcar_response(client.send(ArchcarRequest::RefreshSummary {
                        workspace,
                        scope_type,
                        scope_id,
                    })?);
                }
                ArchcarCommand::ContextBriefing {
                    workspace,
                    thread_id,
                } => {
                    print_archcar_response(client.send(ArchcarRequest::GetContextBriefing {
                        workspace,
                        thread_id,
                    })?);
                }
                ArchcarCommand::SyncChatTasks {
                    workspace,
                    thread_id,
                } => {
                    print_archcar_response(client.send(ArchcarRequest::SyncChatTasks {
                        workspace,
                        thread_id,
                    })?);
                }
                ArchcarCommand::Context { workspace } => {
                    print_archcar_response(
                        client.send(ArchcarRequest::ListContextAttachments { workspace })?,
                    );
                }
                ArchcarCommand::AddContext {
                    workspace,
                    body_or_ref,
                    source,
                    kind,
                    scope,
                    pinned,
                } => {
                    print_archcar_response(client.send(ArchcarRequest::AddContextAttachment {
                        workspace,
                        source,
                        kind,
                        body_or_ref,
                        scope,
                        pinned,
                    })?);
                }
                ArchcarCommand::RemoveContext {
                    workspace,
                    attachment_id,
                } => {
                    print_archcar_response(client.send(
                        ArchcarRequest::RemoveContextAttachment {
                            workspace,
                            attachment_id,
                        },
                    )?);
                }
                ArchcarCommand::Contributions { workspace } => {
                    print_archcar_response(
                        client.send(ArchcarRequest::ListSessionContributions { workspace })?,
                    );
                }
                ArchcarCommand::SessionRuns {
                    workspace,
                    session_id,
                } => {
                    print_archcar_response(client.send(ArchcarRequest::ListSessionRuns {
                        workspace,
                        session_id,
                    })?);
                }
                ArchcarCommand::SnapshotContribution {
                    workspace,
                    session_id,
                    risks,
                    blockers,
                } => {
                    print_archcar_response(client.send(
                        ArchcarRequest::SnapshotDiffContribution {
                            workspace,
                            session_id,
                            risks,
                            blockers,
                        },
                    )?);
                }
                ArchcarCommand::DiffContributions { workspace } => {
                    print_archcar_response(
                        client.send(ArchcarRequest::ListDiffContributions { workspace })?,
                    );
                }
                ArchcarCommand::Overlaps { workspace } => {
                    print_archcar_response(
                        client.send(ArchcarRequest::ListSessionOverlaps { workspace })?,
                    );
                }
                ArchcarCommand::AddTodo { workspace, text } => {
                    print_archcar_response(
                        client.send(ArchcarRequest::AddTodo { workspace, text })?,
                    );
                }
                ArchcarCommand::Checkpoints { workspace } => {
                    print_archcar_response(
                        client.send(ArchcarRequest::ListCheckpoints { workspace })?,
                    );
                }
                ArchcarCommand::CreateCheckpoint { workspace, message } => {
                    print_archcar_response(
                        client.send(ArchcarRequest::CreateCheckpoint { workspace, message })?,
                    );
                }
                ArchcarCommand::RestoreCheckpoint {
                    workspace,
                    checkpoint_id,
                } => {
                    print_archcar_response(client.send(ArchcarRequest::RestoreCheckpoint {
                        workspace,
                        checkpoint_id,
                    })?);
                }
                ArchcarCommand::CheckpointDiff {
                    workspace,
                    checkpoint_id,
                } => {
                    print_archcar_response(client.send(ArchcarRequest::CompareCheckpoint {
                        workspace,
                        checkpoint_id,
                    })?);
                }
                ArchcarCommand::Processes { workspace } => {
                    print_archcar_response(
                        client.send(ArchcarRequest::GetWorkspaceProcesses { workspace })?,
                    );
                }
                ArchcarCommand::Review { workspace } => {
                    print_archcar_response(
                        client.send(ArchcarRequest::ListReviewComments { workspace })?,
                    );
                }
                ArchcarCommand::Checks { workspace } => {
                    print_archcar_response(
                        client.send(ArchcarRequest::GetChecksSummary { workspace })?,
                    );
                }
                ArchcarCommand::Settings { repository } => {
                    print_archcar_response(
                        client.send(ArchcarRequest::GetSettings { repository })?,
                    );
                }
                ArchcarCommand::LayoutPresets => {
                    print_archcar_response(client.send(ArchcarRequest::ListLayoutPresets)?);
                }
                ArchcarCommand::SettingsSource { repository, layer } => {
                    print_archcar_response(
                        client.send(ArchcarRequest::GetSettingsSource { repository, layer })?,
                    );
                }
                ArchcarCommand::Branches { repository } => {
                    print_archcar_response(
                        client.send(ArchcarRequest::ListRepositoryBranches { repository })?,
                    );
                }
                ArchcarCommand::Providers => {
                    print_archcar_response(client.send(ArchcarRequest::ListAgentProviders)?);
                }
                ArchcarCommand::Usage { refresh } => {
                    print_archcar_response(
                        client.send(ArchcarRequest::GetProviderUsage { refresh })?,
                    );
                }
                ArchcarCommand::PromptPacks { repository } => {
                    print_archcar_response(
                        client.send(ArchcarRequest::ListPromptPacks { repository })?,
                    );
                }
                ArchcarCommand::SetPromptPack { repository, pack } => {
                    print_archcar_response(
                        client.send(ArchcarRequest::SetActivePromptPack { repository, pack })?,
                    );
                }
                ArchcarCommand::SaveSettings {
                    repository,
                    layer,
                    content,
                } => {
                    let toml = match content {
                        Some(c) => c,
                        None => {
                            let mut buf = String::new();
                            std::io::Read::read_to_string(&mut std::io::stdin(), &mut buf)?;
                            buf
                        }
                    };
                    print_archcar_response(client.send(ArchcarRequest::SaveSettings {
                        repository,
                        layer,
                        toml,
                    })?);
                }
                ArchcarCommand::RecoverWorkspaceLifecycleJobs => {
                    print_archcar_response(
                        client.send(ArchcarRequest::RecoverWorkspaceLifecycleJobs)?,
                    );
                }
                ArchcarCommand::CreateChat {
                    workspace,
                    provider,
                    title,
                } => {
                    print_archcar_response(client.send(ArchcarRequest::CreateChatThread {
                        workspace,
                        provider,
                        title,
                    })?);
                }
                ArchcarCommand::CloseChat { thread_id } => {
                    print_archcar_response(
                        client.send(ArchcarRequest::CloseChatThread { thread_id })?,
                    );
                }
                ArchcarCommand::ReopenChat { thread_id } => {
                    print_archcar_response(
                        client.send(ArchcarRequest::ReopenChatThread { thread_id })?,
                    );
                }
            }
        }
        Command::Repo { command } => {
            let store = RepositoryStore::open(&paths.database_path)?;
            match command {
                RepoCommand::Add {
                    path,
                    name,
                    remote,
                    default_branch,
                    workspace_parent,
                } => {
                    let repo = store.add(AddRepository {
                        name,
                        root_path: path,
                        default_branch,
                        remote_name: remote,
                        workspace_parent_path: workspace_parent,
                    })?;
                    println!(
                        "Added {} at {} (default branch: {}, workspace parent: {})",
                        repo.name,
                        repo.root_path.display(),
                        repo.default_branch,
                        repo.workspace_parent_path.display()
                    );
                }
                RepoCommand::List => {
                    for (repo, active, total) in store.list_with_workspace_counts()? {
                        println!(
                            "{:<20} {:<10} {:<6} {:>2} active / {:>2} total  {}",
                            repo.name,
                            repo.default_branch,
                            repo.remote_name,
                            active,
                            total,
                            repo.root_path.display(),
                        );
                    }
                }
                RepoCommand::Doctor { name: _ } => {
                    print_doctor(doctor::report_from_host());
                    let roots: Vec<std::path::PathBuf> = store
                        .list()?
                        .into_iter()
                        .map(|repo| repo.root_path)
                        .collect();
                    print_daemon_file_access(&paths, &roots);
                }
                RepoCommand::Update { name } => {
                    let repo = store.update(&name)?;
                    println!(
                        "Updated {} (default branch: {})",
                        repo.name, repo.default_branch
                    );
                }
                RepoCommand::Settings { name, command } => {
                    let repo = store.get_by_name(&name)?;
                    match command {
                        RepoSettingsCommand::Export { local, output } => {
                            let layer = repo_settings_layer(local);
                            let path = repo_settings_path(&repo.root_path, layer);
                            let contents = fs::read_to_string(&path)
                                .with_context(|| format!("read {}", path.display()))?;
                            if let Some(output) = output {
                                fs::write(&output, contents)
                                    .with_context(|| format!("write {}", output.display()))?;
                                println!(
                                    "Exported {} settings for {} to {}",
                                    repo_settings_layer_label(layer),
                                    repo.name,
                                    output.display()
                                );
                            } else {
                                print!("{contents}");
                            }
                        }
                        RepoSettingsCommand::Import { input, local } => {
                            let contents = fs::read_to_string(&input)
                                .with_context(|| format!("read {}", input.display()))?;
                            let layer = repo_settings_layer(local);
                            save_repository_settings_from_toml(&repo.root_path, layer, &contents)?;
                            let refreshed = WorkspaceStore::open_app_with_logs(
                                &paths.database_path,
                                &paths.logs_dir,
                            )?
                            .refresh_repository_prompt_snapshots(repo.id)?;
                            println!(
                                "Imported {} settings for {} from {} and refreshed {refreshed} prompt snapshot(s)",
                                repo_settings_layer_label(layer),
                                repo.name,
                                input.display()
                            );
                        }
                    }
                }
            }
        }
        Command::Workspace { command } => {
            let store = WorkspaceStore::open_app_with_logs(paths.database_path, paths.logs_dir)?;
            store.recover_workspace_lifecycle_jobs()?;
            match command {
                WorkspaceCommand::Create {
                    repository,
                    name,
                    branch,
                    base,
                    from_issue,
                    from_pr,
                    from_linear,
                    prompt,
                    branch_prefix,
                } => {
                    let selected_sources = [
                        from_issue.is_some(),
                        from_pr.is_some(),
                        from_linear.is_some(),
                        prompt.is_some(),
                    ]
                    .into_iter()
                    .filter(|selected| *selected)
                    .count();
                    anyhow::ensure!(
                        selected_sources <= 1,
                        "choose only one source: --from-issue, --from-pr, --from-linear, or --prompt"
                    );
                    let workspace = if let Some(issue) = from_issue {
                        store.create_from_issue(&repository, issue, branch_prefix.as_deref())?
                    } else if let Some(pr) = from_pr {
                        store.create_from_pull_request(
                            &repository,
                            pr,
                            name.as_deref(),
                            branch.as_deref(),
                        )?
                    } else if let Some(linear) = from_linear {
                        store.create_from_linear_issue(
                            &repository,
                            &linear,
                            name.as_deref(),
                            branch.as_deref(),
                            base.as_deref(),
                        )?
                    } else if let Some(prompt) = prompt {
                        store.create_from_prompt(
                            &repository,
                            &prompt,
                            name.as_deref(),
                            branch.as_deref(),
                            base.as_deref(),
                        )?
                    } else {
                        let name = name
                            .with_context(|| "--name is required when not using a source option")?;
                        let branch = branch.with_context(|| {
                            "--branch is required when not using a source option"
                        })?;
                        store.create_lifecycle_job(CreateWorkspace {
                            repository_name: repository,
                            name,
                            branch,
                            base_ref: base,
                        })?
                    };
                    println!(
                        "Created {} at {} (branch: {}, base: {})",
                        workspace.name,
                        workspace.path.display(),
                        workspace.branch,
                        workspace.base_ref
                    );
                    print_creation_base_warning(&store, &workspace);
                }
                WorkspaceCommand::List { active } => {
                    for workspace in store.list()? {
                        if active && workspace.status != "active" {
                            continue;
                        }
                        println!(
                            "{}\t{}\t{}\t{}\t{}",
                            workspace.name,
                            workspace.path.display(),
                            workspace.branch,
                            workspace.base_ref,
                            workspace.status
                        );
                    }
                }
                WorkspaceCommand::Archive {
                    name,
                    remove_worktree,
                } => archive_workspace_command(&store, &name, remove_worktree)?,
                WorkspaceCommand::Restore { name } => {
                    let workspace = store.restore(&name)?;
                    println!(
                        "Restored {} at {} (branch: {})",
                        workspace.name,
                        workspace.path.display(),
                        workspace.branch
                    );
                }
                WorkspaceCommand::Discard { name } => {
                    let workspace = store.discard(&name)?;
                    println!(
                        "Discarded {} — worktree removed and branch deleted",
                        workspace.name
                    );
                }
                WorkspaceCommand::Delete {
                    name,
                    remove_worktree: _,
                    keep_worktree,
                    delete_branch: _,
                    keep_branch,
                } => {
                    let delete_branch = !keep_branch;
                    let result =
                        store.delete_lifecycle_job(&name, !keep_worktree, delete_branch)?;
                    let workspace = &result.workspace;
                    if keep_worktree {
                        println!(
                            "Deleted workspace {} (worktree left at {})",
                            workspace.name,
                            workspace.path.display()
                        );
                    } else {
                        println!(
                            "Deleted workspace {} and removed {}",
                            workspace.name,
                            workspace.path.display()
                        );
                        if let Some(message) = discarded_changes_message(
                            result.discarded_changes,
                            &workspace.branch,
                            delete_branch,
                        ) {
                            println!("{message}");
                        }
                    }
                    if delete_branch {
                        if let Some(err) = result.cleanup_error {
                            anyhow::bail!(
                                "deleted workspace {} but could not delete branch {}: {err}",
                                workspace.name,
                                workspace.branch
                            );
                        }
                        println!("Deleted branch {}", workspace.branch);
                    }
                }
                WorkspaceCommand::Rename { name, new_name } => {
                    let workspace = store.rename(&name, &new_name)?;
                    println!(
                        "Renamed {} to {} at {}",
                        name,
                        workspace.name,
                        workspace.path.display()
                    );
                }
                WorkspaceCommand::Duplicate {
                    name,
                    new_name,
                    branch,
                } => {
                    let workspace = store.duplicate(&name, &new_name, branch.as_deref())?;
                    println!(
                        "Duplicated {} to {} at {} (branch: {})",
                        name,
                        workspace.name,
                        workspace.path.display(),
                        workspace.branch
                    );
                    print_creation_base_warning(&store, &workspace);
                }
                WorkspaceCommand::LinkDir { workspace, target } => {
                    let link = store.link_workspace_directory(&workspace, &target)?;
                    println!(
                        "Linked {} into {} at {}",
                        link.target_workspace_name,
                        link.workspace_name,
                        link.link_path.display()
                    );
                }
                WorkspaceCommand::UnlinkDir { workspace, target } => {
                    let link = store.unlink_workspace_directory(&workspace, &target)?;
                    println!(
                        "Unlinked {} from {}",
                        link.target_workspace_name, link.workspace_name
                    );
                }
                WorkspaceCommand::LinkedDirs { workspace } => {
                    print!(
                        "{}",
                        render_linked_directories(&store.list_linked_directories(&workspace)?)
                    );
                }
                WorkspaceCommand::Branch { workspace, command } => match command {
                    WorkspaceBranchCommand::Create { branch } => {
                        store.create_branch(&workspace, &branch)?;
                        println!("Created branch {branch} for {workspace}");
                    }
                    WorkspaceBranchCommand::Checkout { branch } => {
                        let updated = store.checkout_branch(&workspace, &branch)?;
                        println!("Checked out {} in {}", updated.branch, updated.name);
                    }
                    WorkspaceBranchCommand::Rename { branch } => {
                        let updated = store.rename_branch(&workspace, &branch)?;
                        println!("Renamed workspace branch to {}", updated.branch);
                    }
                    WorkspaceBranchCommand::Delete { branch } => {
                        store.delete_branch(&workspace, &branch)?;
                        println!("Deleted branch {branch} for {workspace}");
                    }
                },
                WorkspaceCommand::Timeline { workspace, kind } => {
                    print!(
                        "{}",
                        render_workspace_timeline(
                            &store.workspace_timeline(&workspace, kind.as_deref())?
                        )
                    );
                }
                WorkspaceCommand::SourcePreflight => {
                    print_source_preflight(store.source_preflight());
                }
            }
        }
        Command::Run { workspace } => {
            let store = WorkspaceStore::open_app_with_logs(paths.database_path, paths.logs_dir)?;
            let process = store.run_workspace(&workspace)?;
            println!(
                "Started run for {} as pid {} (log: {})",
                workspace,
                process.pid,
                process.log_path.display()
            );
        }
        Command::Stop { workspace } => {
            let store = WorkspaceStore::open_app_with_logs(paths.database_path, paths.logs_dir)?;
            let process = store.stop_workspace(&workspace)?;
            println!("Stopped run for {} (pid {})", workspace, process.pid);
        }
        Command::Logs {
            workspace,
            run,
            session,
        } => {
            if run == session {
                anyhow::bail!(
                    "choose exactly one log stream, for example: archductor logs {workspace} --run"
                );
            }
            let store = WorkspaceStore::open_app_with_logs(paths.database_path, paths.logs_dir)?;
            if run {
                print!("{}", store.read_latest_run_log(&workspace)?);
            } else {
                print!("{}", store.read_latest_session_log(&workspace)?);
            }
        }
        Command::Runs { workspace } => {
            let store = WorkspaceStore::open_app_with_logs(paths.database_path, paths.logs_dir)?;
            for run in store.list_runs(&workspace)? {
                println!(
                    "#{}\t{}\t{}\t{}\t{}",
                    run.id,
                    run.status.as_str(),
                    run.started_at,
                    run.ended_at.as_deref().unwrap_or("-"),
                    run.log_path.display(),
                );
            }
        }
        Command::Diff {
            workspace,
            name_only,
            file,
            uncommitted,
            commit,
        } => {
            let store = WorkspaceStore::open_app_with_logs(paths.database_path, paths.logs_dir)?;
            if name_only {
                for path in store.changed_files(&workspace)? {
                    println!("{path}");
                }
            } else if let Some(commit) = commit {
                print!(
                    "{}",
                    store.commit_diff(&workspace, &commit, file.as_deref())?
                );
            } else if uncommitted {
                print!("{}", store.uncommitted_diff(&workspace, file.as_deref())?);
            } else {
                print!("{}", store.unified_diff(&workspace, file.as_deref())?);
            }
        }
        Command::Pr { command } => {
            let store = WorkspaceStore::open_app_with_logs(paths.database_path, paths.logs_dir)?;
            match command {
                PrCommand::Create {
                    workspace,
                    title,
                    body,
                    draft,
                    from_context,
                } => {
                    let body = if from_context && body.is_none() {
                        store.read_context_brief(&workspace)?
                    } else {
                        body
                    };
                    store.push_branch(&workspace)?;
                    print!(
                        "{}",
                        store.create_pull_request(
                            &workspace,
                            title.as_deref(),
                            body.as_deref(),
                            draft
                        )?
                    );
                }
                PrCommand::Checks { workspace } => {
                    print!("{}", store.pull_request_checks(&workspace)?);
                }
                PrCommand::Summary {
                    workspace,
                    agent_prompt,
                } => {
                    if agent_prompt {
                        print!("{}", store.pull_request_readiness_agent_prompt(&workspace)?);
                    } else {
                        print!("{}", store.pull_request_readiness_text(&workspace)?);
                    }
                }
                PrCommand::ResolveThread {
                    workspace,
                    thread_id,
                } => {
                    let thread = store
                        .set_pull_request_review_thread_resolution(&workspace, &thread_id, true)?;
                    println!(
                        "Resolved review thread {} for {}",
                        thread.id.as_deref().unwrap_or(thread_id.as_str()),
                        workspace
                    );
                }
                PrCommand::ReopenThread {
                    workspace,
                    thread_id,
                } => {
                    let thread = store
                        .set_pull_request_review_thread_resolution(&workspace, &thread_id, false)?;
                    println!(
                        "Reopened review thread {} for {}",
                        thread.id.as_deref().unwrap_or(thread_id.as_str()),
                        workspace
                    );
                }
                PrCommand::View { workspace } => {
                    match store.refresh_pull_request_state(&workspace)? {
                        Some(pr) => println!(
                            "#{} {} (state: {}, checks: {})",
                            pr.number,
                            pr.url,
                            pr.state,
                            pr.checks_label().as_deref().unwrap_or("none reported")
                        ),
                        None => println!("No pull request recorded for {workspace}"),
                    }
                }
                PrCommand::Merge { workspace, method } => {
                    print!(
                        "{}",
                        store.merge_pull_request(&workspace, method.as_deref())?
                    );
                    println!("Merged pull request for {workspace}");
                }
            }
        }
        Command::Session { command } => {
            let store = WorkspaceStore::open_app_with_logs(
                paths.database_path.clone(),
                paths.logs_dir.clone(),
            )?;
            match command {
                SessionCommand::Start {
                    workspace,
                    kind,
                    plan_mode,
                    fast_mode,
                    model,
                    approval_mode,
                    reasoning_mode,
                    effort_mode,
                    codex_personality,
                    codex_goals,
                    codex_skills,
                } => {
                    let harness = SessionHarnessOptions {
                        plan_mode,
                        fast_mode,
                        model,
                        approval_mode,
                        reasoning_mode,
                        effort_mode,
                        codex_personality,
                        codex_goals,
                        codex_skills,
                    };
                    let process = if cli_session_start_uses_archcar(kind) {
                        let existing_ids = running_session_ids(&store, &workspace)?;
                        let client = ArchcarClient::from_paths(&paths);
                        let kind: SessionKind = kind;
                        print_archcar_response(client.send(ArchcarRequest::SpawnSession {
                            workspace: workspace.clone(),
                            kind,
                            harness: Some(harness.clone()),
                        })?);
                        wait_for_new_session_process(
                            &store,
                            &workspace,
                            kind,
                            &existing_ids,
                            Duration::from_secs(5),
                        )?
                    } else {
                        store.start_session_with_options(&workspace, kind, harness)?
                    };
                    println!(
                        "Started session for {} as pid {} (log: {})",
                        workspace,
                        process.pid,
                        process.log_path.display()
                    );
                }
                SessionCommand::Open {
                    workspace,
                    kind,
                    terminal,
                    print_command,
                    plan_mode,
                    fast_mode,
                    model,
                    approval_mode,
                    reasoning_mode,
                    effort_mode,
                    codex_personality,
                    codex_goals,
                    codex_skills,
                } => {
                    let launch = store.session_launch_with_options(
                        &workspace,
                        kind,
                        SessionHarnessOptions {
                            plan_mode,
                            fast_mode,
                            model,
                            approval_mode,
                            reasoning_mode,
                            effort_mode,
                            codex_personality,
                            codex_goals,
                            codex_skills,
                        },
                    )?;
                    if print_command {
                        println!("{}", render_manual_session_command(&launch));
                    } else {
                        open_interactive_session(&launch, terminal.as_deref())?;
                    }
                }
                SessionCommand::Stop { workspace } => {
                    let sessions = store.list_sessions_reconciled(&workspace)?;
                    let record = latest_running_session(&sessions).with_context(|| {
                        format!("no running session found for workspace {workspace}")
                    })?;
                    if cli_session_stop_uses_archcar(session_kind_from_process_record(
                        &store, record,
                    )?) {
                        let client = ArchcarClient::from_paths(&paths);
                        let response = client.send(ArchcarRequest::KillSession {
                            session_id: record.id,
                        })?;
                        print_archcar_response(confirmed_session_stop(response)?);
                    } else {
                        let process = store.stop_session_process(&workspace, record.id)?;
                        println!("Stopped session for {} (pid {})", workspace, process.pid);
                    }
                }
                SessionCommand::Attach {
                    workspace,
                    process_id,
                    print_pty_path,
                } => {
                    let process = resolve_attachable_session(&store, &workspace, process_id)?;
                    let pty_path = terminal_device_path_for_pid(process.pid)?;
                    if print_pty_path {
                        println!("{}", pty_path.display());
                    } else {
                        attach_to_session_pty(&pty_path)?;
                    }
                }
                SessionCommand::Send {
                    workspace,
                    kind,
                    thread_id,
                    input_kind,
                    visible_input,
                    timeout_ms,
                    immediate,
                    message,
                } => {
                    let kind = resolve_send_kind(&store, &workspace, kind, thread_id)?;
                    // Structured send needs a managed transport, not a specific
                    // vendor: any ACP-speaking agent in the registry qualifies.
                    anyhow::ensure!(
                        archductor_core::archcar::harness::managed_harness_for_kind(kind)
                            .is_some(),
                        "session send needs an agent with a managed transport; `{}` runs as a plain terminal in this build",
                        kind.as_str()
                    );
                    let input = message_text_or_stdin(message)?;
                    let client = ArchcarClient::from_paths(&paths);
                    let deadline = Instant::now() + Duration::from_millis(timeout_ms);
                    let (session_id, resolved_thread_id) = ensure_session_send_target(
                        &client, &store, &workspace, kind, thread_id, deadline,
                    )?;
                    let readiness = archcar_session_readiness(&client, session_id, deadline)?;
                    let input_kind: ArchcarInputKind = input_kind.into();
                    match session_send_route(&readiness, immediate, &input_kind) {
                        SessionSendRoute::Now => {}
                        SessionSendRoute::WaitForReady => {
                            wait_for_archcar_session_ready(&client, session_id, deadline)?
                        }
                        SessionSendRoute::Queue => {
                            let queued = match client.send(ArchcarRequest::QueueChatInput {
                                thread_id: resolved_thread_id,
                                input,
                                visible_input,
                                kind: input_kind,
                                session_kind: kind,
                                verbatim: true,
                            })? {
                                ArchcarResponse::QueuedChatInput { input } => input,
                                ArchcarResponse::Error { message } => anyhow::bail!(message),
                                other => anyhow::bail!("unexpected archcar response: {other:?}"),
                            };
                            // The daemon delivers straight away if the turn
                            // ended in the meantime; say which happened.
                            let waiting =
                                match client.send(ArchcarRequest::ListQueuedChatInputs {
                                    thread_id: resolved_thread_id,
                                })? {
                                    ArchcarResponse::QueuedChatInputs { inputs, .. } => inputs
                                        .iter()
                                        .position(|input| input.id == queued.id)
                                        .map(|index| (index + 1, inputs.len())),
                                    _ => None,
                                };
                            match waiting {
                                Some((position, total)) => println!(
                                    "queued {} message #{} for session {} thread {}: session is busy ({}); \
                                     delivers at the next turn boundary (position {position} of {total})",
                                    session_kind_label(kind),
                                    queued.id,
                                    session_id,
                                    resolved_thread_id,
                                    readiness.state.as_str(),
                                ),
                                None => println!(
                                    "sent {} message to session {} thread {} (queued, delivered as the turn ended)",
                                    session_kind_label(kind),
                                    session_id,
                                    resolved_thread_id
                                ),
                            }
                            return Ok(());
                        }
                    }
                    match client.send(ArchcarRequest::SendInput {
                        session_id,
                        input,
                        visible_input,
                        kind: input_kind,
                        delivery: cli_input_delivery(immediate),
                    })? {
                        // "sent" is only said when the agent really took the
                        // message. Saying it for a write that had not happened
                        // yet is half of why steering looked broken: the
                        // command reported success and the agent carried on
                        // with the turn the message was meant to redirect.
                        ArchcarResponse::InputAccepted {
                            written,
                            queued_for_next_session,
                        } => {
                            let label = session_kind_label(kind);
                            let immediate_label = if immediate { " immediate" } else { "" };
                            if written {
                                println!(
                                    "sent {label}{immediate_label} message to session {session_id} thread {resolved_thread_id}"
                                );
                            } else if queued_for_next_session {
                                println!(
                                    "{label} session {session_id} could not take this message, so it is queued \
                                     at the head of thread {resolved_thread_id}; the next session delivers it"
                                );
                            } else {
                                // Still in the loop's hands. The message is on
                                // its way, so the verb does not change; what
                                // changes is that we do not claim the agent has
                                // it when we have not been told so.
                                println!(
                                    "sent {label}{immediate_label} message to session {session_id} thread \
                                     {resolved_thread_id} (not confirmed by the agent yet)"
                                );
                            }
                        }
                        ArchcarResponse::Ack => {
                            println!(
                                "sent {}{} message to session {} thread {}",
                                session_kind_label(kind),
                                if immediate { " immediate" } else { "" },
                                session_id,
                                resolved_thread_id
                            );
                        }
                        ArchcarResponse::Error { message } => anyhow::bail!(message),
                        other => print_archcar_response(other),
                    }
                }
                SessionCommand::List { workspace } => {
                    for session in store.list_sessions_reconciled(&workspace)? {
                        println!(
                            "#{}\t{}\t{}\t{}\t{}",
                            session.id,
                            session.status.as_str(),
                            session.started_at,
                            session.ended_at.as_deref().unwrap_or("-"),
                            session.command,
                        );
                    }
                }
            }
        }
        Command::Todo { command } => {
            let store = WorkspaceStore::open_app_with_logs(paths.database_path, paths.logs_dir)?;
            match command {
                TodoCommand::Add { workspace, text } => {
                    let todo = store.add_todo(&workspace, &text.join(" "))?;
                    println!("Added todo #{} to {}: {}", todo.id, workspace, todo.text);
                }
                TodoCommand::List { workspace } => {
                    for todo in store.list_todos(&workspace)? {
                        println!("#{}\t{}\t{}", todo.id, todo.status, todo.text);
                    }
                }
                TodoCommand::Done { id } => {
                    let todo = store.complete_todo(id)?;
                    println!("Completed todo #{}: {}", todo.id, todo.text);
                }
                TodoCommand::Sync { workspace } => {
                    let n = store.sync_todos_from_context(&workspace)?;
                    println!("Imported {n} todo(s) from .context/todos.md into {workspace}");
                }
            }
        }
        Command::Checks { workspace } => {
            let store = WorkspaceStore::open_app_with_logs(paths.database_path, paths.logs_dir)?;
            print_checks_summary(store.checks_summary(&workspace)?);
        }
        Command::Open { workspace, editor } => {
            let store = WorkspaceStore::open_app_with_logs(paths.database_path, paths.logs_dir)?;
            let launch = store.editor_launch(&workspace, &editor)?;
            let mut cmd = std::process::Command::new(&launch.program);
            cmd.args(&launch.args)
                .current_dir(&launch.cwd)
                .envs(launch.env);
            cmd.spawn()
                .with_context(|| format!("launch editor {editor} for workspace {workspace}"))?;
            println!("Opened {} in {editor}", launch.cwd.display());
        }
        Command::Mcp { command } => match command {
            McpCommand::Status { workspace } => {
                let store =
                    WorkspaceStore::open_app_with_logs(paths.database_path, paths.logs_dir)?;
                print_mcp_status(store.mcp_status(&workspace)?);
            }
            McpCommand::Serve { read_only, profile } => {
                let client = ArchcarClient::from_paths(&paths);
                let options = archductor_core::mcp_server::McpOptions::new(
                    read_only,
                    archductor_core::mcp_server::McpProfile::parse(&profile)?,
                )
                .for_session_environment(
                    std::env::var(archductor_core::archductors::ARCHDUCTOR_ENV)
                        .ok()
                        .as_deref(),
                );
                archductor_core::mcp_server::serve_stdio(&client, options)?;
            }
            McpCommand::Register { client, full } => {
                let clients = mcp_clients(client.as_deref())?;
                let exe = archductor_core::mcp::resolve_archductor_cli()?;
                print_mcp_registrations(archductor_core::mcp::register_archductor_mcp(
                    &exe, &clients, !full,
                ));
            }
            McpCommand::Unregister { client } => {
                let clients = mcp_clients(client.as_deref())?;
                print_mcp_registrations(archductor_core::mcp::unregister_archductor_mcp(&clients));
            }
            McpCommand::Setup {
                listen,
                no_service,
                archcar_path,
            } => run_mcp_setup(&paths, listen, no_service, archcar_path)?,
        },
        Command::Service { command } => match command {
            ServiceCommand::Setup {
                listen,
                no_service,
                archcar_path,
            } => run_service_setup(&paths, listen, no_service, archcar_path)?,
            ServiceCommand::Install {
                listen,
                archcar_path,
            } => {
                // The CLI is not the daemon, so it has no listener of its own.
                let status = service::install(
                    &paths,
                    &service::InstallService {
                        listen,
                        archcar_path,
                    },
                    None,
                )?;
                print_service_status(&status);
            }
            ServiceCommand::Uninstall => print_service_status(&service::uninstall(&paths)?),
            ServiceCommand::Status => print_service_status(&service::status(&paths)?),
            ServiceCommand::Doctor => {
                print_service_doctor(&service::doctor(&paths)?);
                println!();
                print_daemon_file_access(&paths, &[]);
            }
            ServiceCommand::Token { rotate } => {
                let token = if rotate {
                    remote::rotate_token(&paths)?
                } else {
                    remote::ensure_token(&paths)?
                };
                println!("{token}");
                eprintln!("stored in {}", remote::token_path(&paths).display());
            }
        },
        Command::Remote { command } => match command {
            RemoteCommand::Connect {
                address,
                token,
                label,
                no_verify,
            } => {
                let address = address.trim().to_owned();
                let ssh = remote::is_ssh_address(&address);
                // An ssh:// address carries no token; a TCP one cannot work
                // without it, so say which is missing rather than failing later
                // at the handshake.
                let token = match (ssh, token) {
                    (true, Some(_)) => anyhow::bail!(
                        "--token does not apply to an ssh:// address; ssh authenticates you as \
                         your SSH identity and the daemon needs no shared secret"
                    ),
                    (true, None) => String::new(),
                    (false, Some(token)) => token.trim().to_owned(),
                    (false, None) => anyhow::bail!(
                        "a host:port address needs --token (print it on the server with \
                         `archductor service token`).\nTo connect over SSH instead, which needs \
                         no token and no open port, use: archductor remote connect ssh://{address}"
                    ),
                };
                if !no_verify {
                    verify_client(&address, &token)?;
                }
                let mut clients = remote::load_clients(&paths)?;
                let id = clients.upsert(label.as_deref(), &address, &token);
                clients.active_id = Some(id);
                remote::save_clients(&paths, &clients)?;
                println!("Connected: this machine's Archductor clients now use {address}.");
                if ssh {
                    println!("Transport: ssh (encrypted; no listener or token on the server).");
                }
                println!("Saved clients: {}", remote::clients_path(&paths).display());
                println!("Switch with `archductor remote use <client>` or `remote disconnect`.");
            }
            RemoteCommand::List => {
                let clients = remote::load_clients(&paths)?;
                let env_remote = std::env::var(remote::REMOTE_ENV)
                    .ok()
                    .filter(|value| !value.trim().is_empty());
                if let Some(address) = &env_remote {
                    println!("  (environment)      {address}  <- overrides the selection below");
                }
                let marker = |active: bool| if active { "*" } else { " " };
                println!(
                    "{} this-machine       {}",
                    marker(clients.active_id.is_none()),
                    paths.archcar_endpoint_path().display()
                );
                for client in &clients.clients {
                    println!(
                        "{} {:<18} {}",
                        marker(clients.active_id.as_deref() == Some(client.id.as_str())),
                        client.id,
                        client.address
                    );
                }
            }
            RemoteCommand::Discover { port, json } => run_remote_discover(&paths, port, json)?,
            RemoteCommand::Use { client, no_verify } => {
                let key = client.trim();
                let mut clients = remote::load_clients(&paths)?;
                if matches!(key, "local" | "this-machine" | "this machine") {
                    clients.active_id = None;
                    remote::save_clients(&paths, &clients)?;
                    println!("Using this machine's local daemon.");
                } else {
                    let Some(target) = clients.find(key).cloned() else {
                        anyhow::bail!(
                            "no saved client named {key}; run `archductor remote list` to see them"
                        );
                    };
                    if !no_verify {
                        verify_client(&target.address, &target.token)?;
                    }
                    clients.active_id = Some(target.id.clone());
                    remote::save_clients(&paths, &clients)?;
                    println!("Switched to {} ({}).", target.label, target.address);
                }
            }
            RemoteCommand::Remove { client } => {
                let mut clients = remote::load_clients(&paths)?;
                let was_active = clients
                    .find(client.trim())
                    .is_some_and(|c| clients.active_id.as_deref() == Some(c.id.as_str()));
                if !clients.remove(client.trim()) {
                    anyhow::bail!("no saved client named {client}");
                }
                remote::save_clients(&paths, &clients)?;
                println!("Removed {client}.");
                if was_active {
                    println!("Now using this machine's local daemon.");
                }
            }
            RemoteCommand::Import {
                workspace,
                from,
                thread_id,
                name,
                branch,
                clone_into,
            } => run_remote_import(
                &paths,
                &workspace,
                from.as_deref(),
                thread_id,
                name,
                branch,
                clone_into,
            )?,
            RemoteCommand::Transfer {
                workspace,
                from,
                to,
                thread_id,
                name,
                branch,
                clone_into,
                force,
            } => run_remote_transfer(
                &paths,
                &workspace,
                from.as_deref(),
                to.as_deref(),
                thread_id,
                name,
                branch,
                clone_into,
                force,
            )?,
            RemoteCommand::Update {
                client,
                all,
                check,
                version,
                force,
            } => run_remote_update(&paths, client.as_deref(), all, check, version, force)?,
            RemoteCommand::Status => {
                let env_remote = std::env::var(remote::REMOTE_ENV)
                    .ok()
                    .filter(|value| !value.trim().is_empty());
                // Report through `label()`/`is_remote()` rather than matching
                // one variant, so a new transport cannot silently fall into the
                // "local daemon" arm and misreport where requests go.
                match configured_remote_endpoint(&paths)? {
                    Some(endpoint) if endpoint.is_remote() => {
                        let source = if env_remote.is_some() {
                            "environment"
                        } else {
                            "saved profile"
                        };
                        let transport = match endpoint {
                            ArchcarEndpoint::Ssh(_) => "ssh",
                            _ => "tcp",
                        };
                        println!(
                            "remote {} (from {source}, transport {transport})",
                            endpoint.label()
                        );
                    }
                    _ => println!("local daemon ({})", paths.archcar_endpoint_path().display()),
                }
                if env_remote.is_none() && remote::load_profile(&paths)?.is_some() {
                    println!("profile file: {}", remote::profile_path(&paths).display());
                }
            }
            RemoteCommand::Disconnect => {
                let mut clients = remote::load_clients(&paths)?;
                match clients.active().map(|c| c.label.clone()) {
                    Some(label) => {
                        clients.active_id = None;
                        remote::save_clients(&paths, &clients)?;
                        println!("Left {label}; using this machine's local daemon.");
                        println!("It stays saved — switch back with `archductor remote use`.");
                    }
                    None => println!("Already using this machine's local daemon."),
                }
                if std::env::var(remote::REMOTE_ENV).is_ok() {
                    println!(
                        "Note: {} is set in this environment and still overrides the local daemon.",
                        remote::REMOTE_ENV
                    );
                }
            }
        },
        Command::Review { command } => {
            let store = WorkspaceStore::open_app_with_logs(paths.database_path, paths.logs_dir)?;
            match command {
                ReviewCommand::Add {
                    workspace,
                    file,
                    line,
                    body,
                } => {
                    let comment =
                        store.add_review_comment(&workspace, &file, line, &body.join(" "))?;
                    println!(
                        "Added review comment #{} on {}{}",
                        comment.id,
                        file,
                        line.map(|l| format!(":{l}")).unwrap_or_default()
                    );
                }
                ReviewCommand::List { workspace } => {
                    for comment in store.list_review_comments(&workspace)? {
                        let line = comment
                            .line_number
                            .map(|l| format!(":{l}"))
                            .unwrap_or_default();
                        println!(
                            "#{}\t{}\t{}{}\t{}",
                            comment.id, comment.status, comment.file_path, line, comment.body
                        );
                    }
                }
                ReviewCommand::Resolve { id } => {
                    let comment = store.resolve_review_comment(id)?;
                    println!(
                        "Resolved review comment #{} on {}",
                        comment.id, comment.file_path
                    );
                }
            }
        }
        Command::Archive {
            name,
            remove_worktree,
        } => {
            let store = WorkspaceStore::open_app_with_logs(paths.database_path, paths.logs_dir)?;
            archive_workspace_command(&store, &name, remove_worktree)?;
        }
        Command::Status { workspace, json } => {
            let store = WorkspaceStore::open_app_with_logs(&paths.database_path, &paths.logs_dir)?;
            let report = observe::status_report(&paths, &store, workspace.as_deref())?;
            if json {
                print!("{}", observe::render_status_json(&report)?);
            } else {
                print!("{}", observe::render_status_text(&report));
            }
        }
        Command::Chat {
            workspace,
            session,
            thread,
            tail,
            steps,
            since,
            json,
            no_thinking,
            full,
        } => {
            let store = WorkspaceStore::open_app_with_logs(&paths.database_path, &paths.logs_dir)?;
            print!(
                "{}",
                observe::run_chat(
                    &paths,
                    &store,
                    observe::ChatArgs {
                        workspace,
                        session,
                        thread,
                        tail,
                        steps,
                        since,
                        json,
                        no_thinking,
                        full,
                    },
                )?
            );
        }
        Command::Checkpoint { command } => {
            let store = WorkspaceStore::open_app_with_logs(paths.database_path, paths.logs_dir)?;
            match command {
                CheckpointCommand::Create {
                    workspace,
                    session,
                    message,
                } => {
                    let cp = store.checkpoint_create(&workspace, &message.join(" "), session)?;
                    println!(
                        "Created checkpoint #{} for {} (ref: {})",
                        cp.id, workspace, cp.git_ref
                    );
                }
                CheckpointCommand::List { workspace } => {
                    for cp in store.checkpoint_list(&workspace)? {
                        println!("#{}\t{}\t{}", cp.id, cp.created_at, cp.message);
                    }
                }
                CheckpointCommand::Compare { workspace, id } => {
                    let (diff, truncated) = store.checkpoint_compare(&workspace, id)?;
                    if diff.trim().is_empty() {
                        println!("No differences between checkpoint #{id} and the working tree.");
                    } else {
                        println!("{diff}");
                        if truncated {
                            println!("[diff truncated]");
                        }
                    }
                }
                CheckpointCommand::Restore { workspace, id } => {
                    let cp = store.checkpoint_restore(&workspace, id)?;
                    println!(
                        "Restored {} to checkpoint #{} ({})",
                        workspace, cp.id, cp.git_ref
                    );
                    println!("Warning: untracked files removed. Re-run setup if needed.");
                }
            }
        }
        Command::Conflicts { workspace } => {
            let store = WorkspaceStore::open_app_with_logs(paths.database_path, paths.logs_dir)?;
            let conflicts = store.find_conflicting_workspaces(&workspace)?;
            if conflicts.is_empty() {
                println!("No file conflicts with other active workspaces.");
            } else {
                for (other, files) in &conflicts {
                    println!("Conflicts with {other}:");
                    for f in files {
                        println!("  {f}");
                    }
                }
            }
        }
        Command::Discard { name } => {
            let store = WorkspaceStore::open_app_with_logs(paths.database_path, paths.logs_dir)?;
            let workspace = store.discard(&name)?;
            println!(
                "Discarded {} — worktree removed and branch deleted",
                workspace.name
            );
        }
        Command::Gui => launch_desktop_gui()?,
    }

    Ok(())
}

fn archive_workspace_command(
    store: &WorkspaceStore,
    name: &str,
    remove_worktree: bool,
) -> anyhow::Result<()> {
    if remove_worktree {
        eprintln!(
            "warning: --remove-worktree is ignored; archive only hides a workspace now. \
             To remove it from disk, run `archductor workspace delete {name}`."
        );
    }
    let workspace = store.archive(name)?;
    println!(
        "Archived {} (hidden; worktree kept at {}). Restore with `archductor workspace restore {}`.",
        workspace.name,
        workspace.path.display(),
        workspace.name
    );
    Ok(())
}

fn should_run_archcar_server_mode<I, S>(args: I) -> bool
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut args = args.into_iter();
    let _program = args.next();
    matches!(
        args.next().as_ref().map(|arg| arg.as_ref()),
        Some("--archcar-serve")
    )
}

fn handle_archcar_claude_hook() -> Result<bool> {
    let args = std::env::args().collect::<Vec<_>>();
    let Some(index) = args.iter().position(|arg| arg == "--archcar-claude-hook") else {
        return Ok(false);
    };
    let thread_id = args
        .get(index + 1)
        .context("--archcar-claude-hook requires a thread id")?
        .parse::<i64>()
        .context("parse Claude hook thread id")?;
    let mut stdin = String::new();
    io::stdin()
        .read_to_string(&mut stdin)
        .context("read Claude hook stdin")?;
    let output = match claude_hook_context_reply(thread_id, &stdin) {
        Some(reply) => reply,
        None => handle_claude_hook_json(thread_id, &stdin),
    };
    println!("{output}");
    Ok(true)
}

/// Answer the context-maintenance hooks. `SessionStart` hands over Archductor's
/// contract and the stored summary; `PostToolUse` reminds a session whose
/// context has drifted. Everything else falls through to the permission path.
///
/// Failures here are silent on purpose: a hook that cannot reach the database
/// must not break the session it is attached to.
fn claude_hook_context_reply(thread_id: i64, stdin: &str) -> Option<serde_json::Value> {
    use archductor_core::provider_adapters::claude_hooks::{
        classify_claude_hook_request, encode_claude_hook_context, encode_claude_hook_noop,
        ClaudeHookRequest,
    };

    let request = serde_json::from_str::<serde_json::Value>(stdin).ok()?;
    let request = classify_claude_hook_request(&request);
    if !request.is_context_event() {
        return None;
    }
    let paths = AppPaths::from_env();
    let store = WorkspaceStore::open_app(&paths.database_path).ok()?;
    // An Archductor is not working on a workspace: its SessionStart context is
    // its own role and targets, and it is never nudged to name or summarise
    // the hidden home.
    if let Ok(Some(archductor)) = store.archductor_for_thread(thread_id) {
        return Some(match request {
            ClaudeHookRequest::SessionStart => encode_claude_hook_context(
                "SessionStart",
                &archductor_core::archductors::archductor_system_prompt(&archductor),
            ),
            _ => encode_claude_hook_noop(),
        });
    }
    let gaps = store.workspace_context_gaps(thread_id).ok()?;
    match request {
        ClaudeHookRequest::SessionStart => Some(encode_claude_hook_context(
            "SessionStart",
            &archductor_core::workspace::archductor_session_system_prompt(
                &gaps.workspace,
                gaps.summary.as_deref(),
                gaps.chat_summary.as_deref(),
                &store
                    .branch_changed_files(&gaps.workspace)
                    .unwrap_or_default(),
            ),
        )),
        ClaudeHookRequest::PostToolUse if !gaps.is_empty() => {
            let _ = store.note_context_nudge(thread_id, &gaps);
            Some(encode_claude_hook_context(
                "PostToolUse",
                &archductor_core::workspace::archductor_context_nudge(&gaps),
            ))
        }
        _ => Some(encode_claude_hook_noop()),
    }
}

fn refresh_all_repository_prompt_snapshots(paths: &AppPaths) -> Result<usize> {
    let repositories = RepositoryStore::open(&paths.database_path)?.list()?;
    let store = WorkspaceStore::open_app_with_logs(&paths.database_path, &paths.logs_dir)?;
    repositories.into_iter().try_fold(0, |total, repository| {
        Ok(total + store.refresh_repository_prompt_snapshots(repository.id)?)
    })
}

/// Resolve a change scope from CLI flags. Naming a commit is unambiguous about
/// which changes are wanted, so it wins over the working-tree flags.
fn change_scope(commit: Option<String>, default: WorkspaceChangeScope) -> WorkspaceChangeScope {
    match commit {
        Some(sha) => WorkspaceChangeScope::Commit { sha },
        None => default,
    }
}

/// Contact a daemon before pointing this machine at it, so a typo or a dead
/// host fails here instead of leaving every surface talking to nothing.
fn run_remote_discover(paths: &AppPaths, port: Option<u16>, json: bool) -> Result<()> {
    let saved: Vec<String> = remote::load_clients(paths)?
        .clients
        .into_iter()
        .map(|client| client.address)
        .collect();
    let peers = archductor_core::archcar::tailscale::discover(port, &saved)?;
    if json {
        println!("{}", serde_json::to_string_pretty(&peers)?);
        return Ok(());
    }
    if peers.is_empty() {
        println!("No Archductor daemons found on your tailnet.");
        println!(
            "On the other machine, enable Tailscale SSH (`tailscale set --ssh`) or run \
             `archductor service install --listen 0.0.0.0:7420`."
        );
        return Ok(());
    }
    for peer in &peers {
        let mut how = Vec::new();
        if peer.archcar_listener {
            how.push(format!("archcar on :{}", peer.listener_port));
        }
        if peer.tailscale_ssh {
            how.push("Tailscale SSH".to_owned());
        }
        let saved = if peer.saved { "  (saved)" } else { "" };
        println!(
            "{:<20} {:<16} {}{saved}",
            peer.host_name,
            peer.ip,
            how.join(", ")
        );
        if !peer.saved {
            let token = if peer.needs_token {
                " --token <token>"
            } else {
                ""
            };
            // Host names carry spaces and apostrophes ("Sam’s MacBook Pro");
            // quote so the printed line pastes straight into a shell.
            let label = format!("'{}'", peer.host_name.replace('\'', "'\\''"));
            println!(
                "  archductor remote connect {}{token} --label {label}",
                peer.suggested_address
            );
        }
    }
    Ok(())
}

fn verify_client(address: &str, token: &str) -> Result<()> {
    let client = if let Some(target) = remote::parse_ssh_address(address) {
        ArchcarClient::ssh(target?)
    } else {
        ArchcarClient::remote(address.to_owned(), token.to_owned())
    };
    match client.send(ArchcarRequest::GetRemoteAccess)? {
        ArchcarResponse::Error { message } => {
            anyhow::bail!("remote daemon at {address} refused: {message}")
        }
        _ => {
            println!("Verified archcar at {address}.");
            Ok(())
        }
    }
}

/// The commands that open `WorkspaceStore`/`RepositoryStore` against the local
/// database instead of going through `ArchcarClient`. Returns the name to print
/// in the refusal, or `None` for commands that are safe under a remote profile.
///
/// `archcar`, `remote`, `service`, and `mcp` are absent on purpose: they either
/// speak to the configured daemon already or configure the connection itself.
/// `doctor`/`setup`/`settings` only touch host state and config files.
fn local_store_command_name(command: &Command) -> Option<&'static str> {
    match command {
        Command::History { .. } => Some("history"),
        Command::Repo { .. } => Some("repo"),
        Command::Workspace { .. } => Some("workspace"),
        Command::Run { .. } => Some("run"),
        Command::Stop { .. } => Some("stop"),
        Command::Logs { .. } => Some("logs"),
        Command::Runs { .. } => Some("runs"),
        Command::Diff { .. } => Some("diff"),
        Command::Pr { .. } => Some("pr"),
        Command::Session { .. } => Some("session"),
        Command::Todo { .. } => Some("todo"),
        Command::Checks { .. } => Some("checks"),
        Command::Open { .. } => Some("open"),
        Command::Review { .. } => Some("review"),
        Command::Archive { .. } => Some("archive"),
        Command::Status { .. } => Some("status"),
        Command::Chat { .. } => Some("chat"),
        // Reading an Archductor's chat goes to the local store, as `chat` does;
        // everything else in `archductor archductor` is an RPC.
        Command::Archductor {
            command: archductor_cmd::ArchductorCommand::Chat { .. },
        } => Some("archductor chat"),
        Command::Checkpoint { .. } => Some("checkpoint"),
        Command::Conflicts { .. } => Some("conflicts"),
        Command::Discard { .. } => Some("discard"),
        _ => None,
    }
}

fn attachment_kind_from_label(label: &str) -> String {
    let ext = label
        .rsplit_once('.')
        .map(|(_, ext)| ext.to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "gif" | "jpeg" | "jpg" | "png" | "webp" => "image".to_owned(),
        _ => "file".to_owned(),
    }
}

/// Resolve the installed Archductor desktop launcher. Mirrors the sidecar
/// lookup in the Electron app: an explicit override, then PATH, then the known
/// package install locations.
fn resolve_desktop_binary() -> Result<PathBuf> {
    if let Some(bin) = std::env::var_os("ARCHDUCTOR_DESKTOP_BIN") {
        let path = PathBuf::from(bin);
        if path.is_file() {
            return Ok(path);
        }
    }

    // Installed launcher name (electron-builder executableName) or the `gtk` alias.
    if let Some(path_var) = std::env::var_os("PATH") {
        for name in ["archductor-desktop", "archductor-gtk"] {
            if let Some(hit) = std::env::split_paths(&path_var)
                .map(|dir| dir.join(name))
                .find(|candidate| candidate.is_file())
            {
                return Ok(hit);
            }
        }
    }

    // Known package install locations (AUR /opt, per-user local install).
    let mut candidates = vec![PathBuf::from("/opt/archductor/archductor-desktop")];
    if let Some(home) = std::env::var_os("HOME") {
        candidates.push(PathBuf::from(home).join(".local/opt/archductor/archductor-desktop"));
    }
    if let Some(hit) = candidates.into_iter().find(|candidate| candidate.is_file()) {
        return Ok(hit);
    }

    anyhow::bail!(
        "could not find the Archductor desktop app. Install the package that ships \
         `archductor-desktop` (AUR, .deb/.rpm, or AppImage), or point ARCHDUCTOR_DESKTOP_BIN \
         at the launcher binary."
    )
}

/// Launch the desktop GUI detached so it outlives this CLI invocation and does
/// not tie up the terminal.
fn launch_desktop_gui() -> Result<()> {
    let program = resolve_desktop_binary()?;
    ProcessCommand::new(&program)
        .spawn()
        .with_context(|| format!("failed to launch the desktop app at {}", program.display()))?;
    println!("Launched Archductor desktop ({}).", program.display());
    Ok(())
}

fn layout_presets_from_response(
    response: ArchcarResponse,
) -> Result<Vec<archductor_core::layout_presets::LayoutPreset>> {
    match response {
        ArchcarResponse::LayoutPresets { presets } => Ok(presets),
        ArchcarResponse::Error { message } => anyhow::bail!(message),
        response => anyhow::bail!(
            "unexpected layout preset response: {}",
            archductor_core::archcar::protocol::archcar_response_summary(&response)
        ),
    }
}

fn render_layout_preset_list(
    presets: &[archductor_core::layout_presets::LayoutPreset],
    default: Option<&str>,
) -> String {
    presets
        .iter()
        .map(|preset| {
            format!(
                "{} {}\t{}{}\n",
                if default == Some(preset.id.as_str()) {
                    "*"
                } else {
                    " "
                },
                preset.id,
                preset.name,
                if preset.builtin { " [built-in]" } else { "" }
            )
        })
        .collect()
}

/// The chat timeline as text. A card leads with its title (the command, the
/// file, the task), and a subagent's items sit indented under the Agent card
/// that spawned them, the way the desktop app nests them.
fn format_chat_projection(
    thread_id: i64,
    items: &[ArchcarProjectionItem],
    full: bool,
    total_top_level: usize,
) -> String {
    let ids = items
        .iter()
        .map(|item| item.id.as_str())
        .collect::<HashSet<_>>();
    let mut children = HashMap::<&str, Vec<&ArchcarProjectionItem>>::new();
    let mut top = Vec::new();
    for item in items {
        match item.parent_id.as_deref() {
            Some(parent) if parent != item.id && ids.contains(parent) => {
                children.entry(parent).or_default().push(item);
            }
            _ => top.push(item),
        }
    }
    // `rows` is what came back, `of` the whole timeline: a windowed pull says
    // how many older rows it did not ask for rather than looking truncated.
    let mut out = format!(
        "chat_projection thread {} items {} rows {} of {}\n",
        thread_id,
        items.len(),
        top.len(),
        total_top_level
    );
    let mut stack = top
        .into_iter()
        .rev()
        .map(|item| (item, 0))
        .collect::<Vec<_>>();
    while let Some((item, depth)) = stack.pop() {
        out.push_str(&format_chat_projection_item(item, depth, full));
        if let Some(nested) = children.get(item.id.as_str()) {
            stack.extend(nested.iter().rev().map(|child| (*child, depth + 1)));
        }
    }
    out
}

/// Human-readable size of an image the terminal is only naming.
fn format_image_bytes(bytes: usize) -> String {
    if bytes >= 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    } else if bytes >= 1024 {
        format!("{} KB", bytes / 1024)
    } else {
        format!("{bytes} B")
    }
}

fn format_chat_projection_item(item: &ArchcarProjectionItem, depth: usize, full: bool) -> String {
    let indent = "  ".repeat(depth);
    let is_text = matches!(
        item.render_class.as_str(),
        "user_chat" | "assistant_chat" | "reasoning_card"
    );
    let title = if is_text { "" } else { item.title.trim() };
    let mut line = format!("{indent}[{}] {}", item.render_class, item.status);
    if !title.is_empty() {
        line.push(' ');
        line.push_str(title.lines().next().unwrap_or_default());
    }
    // A terminal cannot draw the image, so say it is there and how big it is.
    // The desktop timeline renders the same bytes inline.
    for image in &item.images {
        line.push_str(&format!(
            " [{} {}]",
            image.media_type,
            format_image_bytes(image.bytes)
        ));
    }
    let body = item.body.trim_end();
    if full {
        let mut out = format!("{line}\n");
        for body_line in body.lines() {
            out.push_str(&format!("{indent}    {body_line}\n"));
        }
        return out;
    }
    let preview = body.replace('\n', " ");
    let preview: String = preview.chars().take(80).collect();
    if preview.trim().is_empty() {
        format!("{line}\n")
    } else if title.is_empty() {
        format!("{line} {preview}\n")
    } else {
        format!("{line}: {preview}\n")
    }
}

/// Render the achievements summary. `locked` adds entries with no tier yet
/// (secret ones stay hidden until their first tier, same as the desktop
/// surface), `names` adds the workspace-name discovery list.
fn render_achievements(
    summary: &archductor_core::achievements::AchievementsSummary,
    locked: bool,
    names: bool,
) -> String {
    use std::fmt::Write as _;

    let mut out = String::new();
    let _ = writeln!(
        out,
        "achievements {}/{} unlocked, {} tiers earned",
        summary.unlocked, summary.total, summary.tiers_earned
    );
    let _ = writeln!(
        out,
        "discovery {}/{} workspace names",
        summary.discovery.discovered, summary.discovery.total
    );

    let mut category = String::new();
    for entry in &summary.achievements {
        let shown = entry.is_revealed() && (locked || entry.unlocked());
        if !shown {
            continue;
        }
        if entry.category != category {
            category = entry.category.clone();
            let _ = writeln!(out, "\n[{category}]");
        }
        let tier = entry.tier_name.as_deref().unwrap_or("-");
        let next = match entry.next_threshold {
            Some(threshold) => format!(" next {threshold}"),
            None => " maxed".to_owned(),
        };
        let _ = writeln!(
            out,
            "  {:<9} {:<28} {}{}",
            tier, entry.name, entry.value, next
        );
    }

    let hidden = summary
        .achievements
        .iter()
        .filter(|entry| !entry.is_revealed())
        .count();
    if hidden > 0 {
        let _ = writeln!(out, "\n{hidden} secret achievement(s) still hidden");
    }

    if names {
        let _ = writeln!(out, "\n[discovery]");
        for entry in &summary.discovery.names {
            let mark = if entry.discovered { "x" } else { " " };
            let _ = writeln!(out, "  [{mark}] {}", entry.name);
        }
    }
    out
}

/// One ASCII mark per attention kind, so a column of items scans at a glance.
fn attention_glyph(kind: AttentionKind) -> char {
    match kind {
        AttentionKind::AgentAsked => '?',
        AttentionKind::SessionFailed => '!',
        AttentionKind::Stalled => '~',
        AttentionKind::TaskFinished => '+',
        AttentionKind::ChecksFailed => 'x',
        AttentionKind::PrOpen => 'o',
        AttentionKind::DiffReady => '*',
        AttentionKind::Idle => '.',
    }
}

/// One line saying what a kill did, so "did it go through" has an answer.
fn describe_session_killed(
    session_id: i64,
    pid: u32,
    exit_code: Option<i32>,
    processes: usize,
    forced: bool,
    survivors: &[u32],
    already_exited: bool,
) -> String {
    if already_exited {
        return format!("session {session_id} (pid {pid}) had already exited; nothing to stop");
    }
    let how = if forced {
        "needed SIGKILL"
    } else {
        "exited on SIGTERM"
    };
    let code = exit_code
        .map(|code| format!("exit code {code}"))
        .unwrap_or_else(|| "signalled".to_owned());
    let mut line = format!(
        "stopped session {session_id} (pid {pid}): {processes} process{} signalled, {how}, {code}",
        if processes == 1 { "" } else { "es" }
    );
    if !survivors.is_empty() {
        let pids: Vec<String> = survivors.iter().map(u32::to_string).collect();
        line.push_str(&format!(
            "; still running after SIGKILL: {}",
            pids.join(", ")
        ));
    }
    line
}

fn confirmed_session_stop(response: ArchcarResponse) -> Result<ArchcarResponse> {
    match &response {
        ArchcarResponse::SessionKilled { survivors, .. } if survivors.is_empty() => Ok(response),
        ArchcarResponse::SessionKilled { survivors, .. } => {
            anyhow::bail!("session stop incomplete; possible survivors: {survivors:?}")
        }
        ArchcarResponse::Error { message } => anyhow::bail!("could not stop session: {message}"),
        _ => anyhow::bail!("daemon did not confirm the session stop"),
    }
}

fn print_archcar_response(response: ArchcarResponse) {
    match response {
        ArchcarResponse::Ack => println!("ok"),
        ArchcarResponse::InputAccepted {
            written,
            queued_for_next_session,
        } => {
            if written {
                println!("ok: the agent took the message");
            } else if queued_for_next_session {
                println!("queued: the session could not take it; the next one delivers it");
            } else {
                println!("accepted: not written to the agent yet");
            }
        }
        // Base64 image bytes are not something to spill into a terminal; the
        // line says what arrived so a caller can confirm the fetch worked.
        ArchcarResponse::ChatImage {
            item_id,
            index,
            media_type,
            data,
            ..
        } => println!(
            "{item_id}[{index}]: {media_type}, {} base64 chars",
            data.len()
        ),
        ArchcarResponse::McpRegistration { clients } => {
            for client in clients {
                let state = if !client.installed {
                    "not installed"
                } else if client.registered {
                    "registered"
                } else {
                    "not registered"
                };
                if client.detail.is_empty() {
                    println!("{}: {state}", client.client);
                } else {
                    println!("{}: {state} — {}", client.client, client.detail);
                }
            }
        }
        ArchcarResponse::SessionKilled {
            session_id,
            pid,
            exit_code,
            processes,
            forced,
            survivors,
            already_exited,
        } => println!(
            "{}",
            describe_session_killed(
                session_id,
                pid,
                exit_code,
                processes,
                forced,
                &survivors,
                already_exited
            )
        ),
        ArchcarResponse::SessionSpawnQueued { workspace, kind } => {
            println!("queued {} session for {}", kind.display_name(), workspace);
            // The id does not exist until the spawn lands, and `send` needs
            // one — say where to get it rather than leaving a dead end.
            println!(
                "session id appears in `archductor archcar processes {workspace}` once it starts"
            );
        }
        ArchcarResponse::SessionSpawned {
            session_id,
            thread_id,
            workspace,
            kind,
            pid,
        } => {
            println!(
                "spawned {:?} session {} thread {} for {} pid {}",
                kind, session_id, thread_id, workspace, pid
            );
        }
        ArchcarResponse::SessionStatus {
            session_id,
            status,
            runtime_state,
            ready,
            pending_interactions,
            capabilities,
        } => {
            println!(
                "session {} status={} state={} ready={}{}",
                session_id,
                status,
                runtime_state.as_str(),
                ready,
                // Without this, a session parked on a question is reported as
                // `waiting_for_input ready=false` — which reads as "still
                // working" rather than "waiting on you".
                if pending_interactions > 0 {
                    format!(" awaiting-input={pending_interactions}")
                } else {
                    String::new()
                }
            );
            if let Some(capabilities) = capabilities {
                println!(
                    "capabilities contract={} required={} optional={} observed_native={}",
                    capabilities.contract_version,
                    capabilities.required.len(),
                    capabilities.optional.len(),
                    capabilities.observed_native.len()
                );
            }
        }
        ArchcarResponse::SessionScreen { screen, .. } => print!("{screen}"),
        ArchcarResponse::SessionMessages { messages, .. } => {
            print!("{}", render_archcar_protocol_messages(&messages));
        }
        ArchcarResponse::ChatSnapshot { snapshot } => {
            println!(
                "chat snapshot thread {} messages={} events={} provider_events={} queued_inputs={} live_session={}",
                snapshot.thread_id,
                snapshot.messages.len(),
                snapshot.events.len(),
                snapshot.provider_events.len(),
                snapshot.queued_inputs.len(),
                snapshot.live_session.is_some()
            );
        }
        ArchcarResponse::QueuedChatInput { input } => {
            print!("{}", render_queued_archcar_inputs(&[input]));
        }
        ArchcarResponse::QueuedChatInputs { inputs, .. } => {
            print!("{}", render_queued_archcar_inputs(&inputs));
        }
        ArchcarResponse::ProviderInteraction { interaction } => {
            print!("{}", render_provider_interactions(&[interaction], false));
        }
        ArchcarResponse::ProviderInteractions { interactions } => {
            print!("{}", render_provider_interactions(&interactions, false));
        }
        ArchcarResponse::Workspaces { workspaces } => {
            println!("workspaces {}", workspaces.len());
            for ws in workspaces {
                println!(
                    "{} repo={} branch={} status={} +{} -{} todos={} sessions={}{}{}",
                    ws.name,
                    ws.repository_name,
                    ws.branch,
                    ws.status,
                    ws.diff_additions,
                    ws.diff_deletions,
                    ws.open_todos,
                    ws.active_sessions,
                    // A blocked agent reads as busy without this; it is the
                    // difference between "wait" and "go answer it".
                    if ws.awaiting_input {
                        " awaiting-input"
                    } else {
                        ""
                    },
                    ws.pull_request_number
                        .map(|n| format!(" pr=#{n}"))
                        .unwrap_or_default()
                );
            }
        }
        ArchcarResponse::InventorySnapshot {
            repositories,
            workspaces,
            chat_threads,
        } => {
            println!(
                "inventory_snapshot repositories={} workspaces={} chat_workspaces={}",
                repositories.len(),
                workspaces.len(),
                chat_threads.len()
            );
            for repo in repositories {
                println!(
                    "repo {} active_workspaces={} total_workspaces={}",
                    repo.name, repo.active_workspaces, repo.total_workspaces
                );
            }
            for ws in workspaces {
                let chat_count = chat_threads.get(&ws.name).map(Vec::len).unwrap_or(0);
                println!(
                    "workspace {} repo={} branch={} status={} chats={}",
                    ws.name, ws.repository_name, ws.branch, ws.status, chat_count
                );
            }
        }
        ArchcarResponse::WorkspaceImported {
            workspace,
            repository,
            branch,
            thread_id,
            copied_messages,
        } => {
            println!("imported {workspace} (repository {repository}, branch {branch})");
            match thread_id {
                Some(thread_id) => {
                    println!("chat {thread_id} carried {copied_messages} message(s)")
                }
                None => println!("no chat imported"),
            }
        }
        ArchcarResponse::ChatThreadForked {
            thread,
            workspace,
            created_workspace,
            copied_messages,
        } => {
            println!(
                "forked chat {} \"{}\" into workspace {workspace}{}",
                thread.id,
                thread.title,
                if created_workspace { " (created)" } else { "" }
            );
            println!("carried {copied_messages} message(s)");
        }
        ArchcarResponse::ChatThreads { workspace, threads } => {
            println!("chat_threads {} {}", workspace, threads.len());
            for t in threads {
                println!(
                    "{} provider={} status={} updated={} {}",
                    t.id, t.provider, t.status, t.updated_at, t.title
                );
            }
        }
        ArchcarResponse::ChatProjection {
            thread_id,
            items,
            total_top_level,
            ..
        } => {
            print!(
                "{}",
                format_chat_projection(thread_id, &items, false, total_top_level)
            );
        }
        ArchcarResponse::ChatTranscripts {
            workspace,
            transcripts,
        } => {
            println!("chat_transcripts {} {}", workspace, transcripts.len());
            for t in transcripts {
                println!(
                    "{} provider={} messages={} updated={} {}",
                    t.thread_id, t.provider, t.message_count, t.updated_at, t.title
                );
            }
        }
        ArchcarResponse::ChatTranscript {
            thread_id,
            title,
            messages,
        } => {
            println!("chat_transcript {} {} {}", thread_id, messages.len(), title);
            for message in messages {
                let preview = message.content.replace('\n', " ");
                let preview: String = preview.chars().take(120).collect();
                println!("[{}] {}", message.role, preview);
            }
        }
        ArchcarResponse::ContextPlans { workspace, plans } => {
            println!("context_plans {} {}", workspace, plans.len());
            for plan in plans {
                println!("{} {}", plan.path, plan.title);
            }
        }
        ArchcarResponse::WorkspaceFiles { workspace, files } => {
            println!("workspace_files {} {}", workspace, files.len());
            for f in files {
                println!("{f}");
            }
        }
        ArchcarResponse::WorkspaceFileContent {
            workspace,
            path,
            content,
        } => {
            println!(
                "workspace_file_content {} {} {}",
                workspace,
                path,
                content.len()
            );
            print!("{content}");
        }
        ArchcarResponse::WorkspaceFileWritten { workspace, path } => {
            println!("workspace_file_written {workspace} {path}");
        }
        ArchcarResponse::WorkspaceChanges {
            workspace, files, ..
        } => {
            println!("workspace_changes {} {}", workspace, files.len());
            for f in files {
                let counts = match (f.additions, f.deletions) {
                    (Some(a), Some(d)) => format!("+{a} -{d}"),
                    _ => "binary".to_owned(),
                };
                println!("{} {}", f.path, counts);
            }
        }
        ArchcarResponse::WorkspaceDiff { workspace, diff } => {
            println!("workspace_diff {} {} bytes", workspace, diff.len());
            print!("{diff}");
        }
        ArchcarResponse::Todos { workspace, todos } => {
            println!("todos {} {}", workspace, todos.len());
            for t in todos {
                println!("#{} [{}] {}", t.id, t.status, t.text);
            }
        }
        ArchcarResponse::TodoAdded { todo } => {
            println!("todo_added #{} {}", todo.id, todo.text);
        }
        ArchcarResponse::Checkpoints {
            workspace,
            checkpoints,
        } => {
            println!("checkpoints {} {}", workspace, checkpoints.len());
            for c in checkpoints {
                println!("#{} {} {}", c.id, c.created_at, c.message);
            }
        }
        ArchcarResponse::CheckpointSaved { checkpoint } => {
            println!("checkpoint_saved #{} {}", checkpoint.id, checkpoint.message);
        }
        ArchcarResponse::WorkspaceProcesses { workspace, text } => {
            println!("workspace_processes {}", workspace);
            print!("{text}");
        }
        ArchcarResponse::WorkspaceTimeline { workspace, events } => {
            println!("workspace_timeline {workspace} {}", events.len());
            for e in events {
                println!("#{}\t{}\t{}\t{}", e.id, e.created_at, e.kind, e.summary);
            }
        }
        ArchcarResponse::WorkspaceConflicts {
            workspace,
            conflicts,
        } => {
            println!("workspace_conflicts {workspace} {}", conflicts.len());
            for c in conflicts {
                println!("{}\t{}", c.workspace, c.files.join(","));
            }
        }
        ArchcarResponse::LinkedDirectories {
            workspace,
            directories,
        } => {
            println!("linked_directories {workspace} {}", directories.len());
            for d in directories {
                println!("{}\t{}\t{}", d.target_workspace, d.link_path, d.created_at);
            }
        }
        ArchcarResponse::RecentCommits { workspace, log } => {
            println!("recent_commits {workspace}");
            print!("{log}");
        }
        ArchcarResponse::CommitMessageDraft { workspace, message } => {
            println!("commit_message_draft {workspace}");
            // Drafts have no trailing newline of their own, so printing them
            // raw ran the message into the next shell prompt.
            println!("{}", message.trim_end());
        }
        ArchcarResponse::CommitDiff {
            workspace,
            commit,
            diff,
        } => {
            println!("commit_diff {workspace} {commit}");
            print!("{diff}");
        }
        ArchcarResponse::RunScriptStarted {
            workspace,
            pid,
            log_path,
        } => {
            println!("run_script_started {workspace} pid={pid} log={log_path}");
        }
        ArchcarResponse::RunScriptStopped { workspace, pid } => {
            println!("run_script_stopped {workspace} pid={pid}");
        }
        ArchcarResponse::RunLog { workspace, log } => {
            println!("run_log {workspace}");
            print!("{log}");
        }
        ArchcarResponse::WorkspaceChecks { workspace, checks } => {
            println!("workspace_checks {workspace} {}", checks.len());
            for c in checks {
                println!("{}\t{}\t{}", c.key, c.label, c.command);
            }
        }
        ArchcarResponse::CheckStarted {
            workspace,
            key,
            pid,
            log_path,
        } => {
            println!("check_started {workspace} key={key} pid={pid} log={log_path}");
        }
        ArchcarResponse::CheckLog { workspace, log } => {
            println!("check_log {workspace}");
            print!("{log}");
        }
        ArchcarResponse::WorkspaceCommitted { workspace, output } => {
            println!("workspace_committed {workspace}");
            print!("{output}");
        }
        ArchcarResponse::PullRequestReadiness { workspace, text } => {
            println!("pull_request_readiness {workspace}");
            print!("{text}");
        }
        ArchcarResponse::SpotlightStatus {
            workspace,
            active,
            status,
            started_at,
        } => {
            println!(
                "spotlight_status {workspace} active={active} status={} started_at={}",
                status.as_deref().unwrap_or("-"),
                started_at.as_deref().unwrap_or("-")
            );
        }
        ArchcarResponse::WorkspaceRunScripts { workspace, scripts } => {
            println!("workspace_run_scripts {} {}", workspace, scripts.len());
            for script in scripts {
                let availability = if script.available_in.is_empty() {
                    "local".to_owned()
                } else {
                    script.available_in.join(",")
                };
                let marker = if script.default { " default" } else { "" };
                let status = if script.runnable_here {
                    "runnable"
                } else {
                    "disabled"
                };
                println!(
                    "[{status}] {} available_in={availability}{marker}",
                    script.id
                );
                if let Some(reason) = script.unavailable_reason {
                    println!("  {reason}");
                }
            }
        }
        ArchcarResponse::WorkspaceProcessStarted { workspace, process } => {
            println!(
                "workspace_process_started {} kind={} pid={} status={} log={}",
                workspace, process.kind, process.pid, process.status, process.log_path
            );
        }
        ArchcarResponse::WorkspaceProcessStopped { workspace, process } => {
            println!(
                "workspace_process_stopped {} kind={} pid={} status={} log={}",
                workspace, process.kind, process.pid, process.status, process.log_path
            );
        }
        ArchcarResponse::WorkspaceLifecycleRecovery {
            recovered,
            reconciled_processes,
        } => {
            println!(
                "workspace_lifecycle_recovery recovered={recovered} reconciled_processes={reconciled_processes}"
            );
        }
        ArchcarResponse::ReviewComments {
            workspace,
            comments,
        } => {
            println!("review_comments {} {}", workspace, comments.len());
            for c in comments {
                let loc = c.line_number.map(|n| format!(":{n}")).unwrap_or_default();
                println!("#{} [{}] {}{} {}", c.id, c.status, c.file_path, loc, c.body);
            }
        }
        ArchcarResponse::Settings { scope, toml } => {
            println!("settings {scope}");
            print!("{toml}");
        }
        ArchcarResponse::Achievements { summary } => {
            print!("{}", render_achievements(&summary, false, false));
        }
        ArchcarResponse::LayoutPresets { presets } => {
            print!("{}", render_layout_preset_list(&presets, None));
        }
        ArchcarResponse::LayoutPresetSaved { preset } => {
            println!("layout_preset_saved {}", preset.id);
        }
        ArchcarResponse::RepositoryBranches {
            repository,
            branches,
        } => {
            println!("repository_branches {repository} {}", branches.len());
            for b in branches {
                println!("{b}");
            }
        }
        ArchcarResponse::ProviderUsage {
            providers,
            collected_at,
        } => {
            println!(
                "provider_usage {} collected_at={collected_at}",
                providers.len()
            );
            for report in providers {
                println!(
                    "{:<14} {:<14} {}",
                    report.provider_key,
                    report.status,
                    report
                        .plan
                        .as_deref()
                        .or(report.message.as_deref())
                        .unwrap_or("")
                );
                for meter in &report.meters {
                    let resets = meter
                        .resets_at
                        .map(|at| format!(" resets_at={at}"))
                        .unwrap_or_default();
                    let detail = meter
                        .detail
                        .as_deref()
                        .map(|detail| format!(" ({detail})"))
                        .unwrap_or_default();
                    println!(
                        "  {:<22} {:>3}% used {}{resets}{detail}",
                        meter.label, meter.percent_used, meter.severity
                    );
                }
            }
        }
        ArchcarResponse::AgentProviders { providers } => {
            println!("agent_providers {}", providers.len());
            for provider in providers {
                println!(
                    "{:<14} {:<20} launchable={:<5} tier={:<7} {}",
                    provider.provider_key,
                    provider.display_name,
                    provider.launchable,
                    provider.tier,
                    provider.default_command
                );
            }
        }
        ArchcarResponse::PromptPacks {
            repository,
            packs,
            active,
        } => {
            println!(
                "prompt_packs {repository} {} active={}",
                packs.len(),
                active.as_deref().unwrap_or("<none>")
            );
            for p in packs {
                println!("{p}");
            }
        }
        ArchcarResponse::SettingsSource { scope, layer, toml } => {
            println!("settings_source {scope} {layer}");
            print!("{toml}");
        }
        ArchcarResponse::SettingsSaved { scope, layer } => {
            println!("settings_saved {scope} {layer}");
        }
        ArchcarResponse::SetupReadiness { report } => {
            println!(
                "setup_readiness complete={} — {}",
                report.complete, report.feedback
            );
            for row in report.rows {
                let state = match row.state {
                    archductor_core::doctor::SetupRowState::Ready => "ready",
                    archductor_core::doctor::SetupRowState::Action => "action",
                    archductor_core::doctor::SetupRowState::Missing => "missing",
                };
                let flag = if row.required { "required" } else { "optional" };
                println!("  [{state}] {} ({flag}) — {}", row.name, row.detail);
            }
        }
        ArchcarResponse::ChatThreadCreated { thread } => {
            println!(
                "chat_thread_created id={} provider={} {}",
                thread.id, thread.provider, thread.title
            );
        }
        ArchcarResponse::ChecksSummary { workspace, summary } => {
            println!("checks_summary {workspace}");
            println!(
                "changed_files={} run={} check={} pr_checks={} session={} active_sessions={} todos={}/{} review={} ahead={} conflicts={}",
                summary.changed_files,
                summary.run_status.as_deref().unwrap_or("-"),
                summary.check_status.as_deref().unwrap_or("-"),
                summary.pull_request_checks.as_deref().unwrap_or("-"),
                summary.session_status.as_deref().unwrap_or("-"),
                summary.active_sessions,
                summary.open_todos,
                summary.total_todos,
                summary.open_review_comments,
                summary.source_branch_ahead,
                summary.conflicting_workspaces,
            );
        }
        ArchcarResponse::WorkflowRuns { workspace, summary } => {
            match &summary.unavailable {
                Some(reason) => println!("workflow_runs {workspace} unavailable: {reason}"),
                None => println!(
                    "workflow_runs {workspace} {} (failing={} running={} succeeded={})",
                    summary.runs.len(),
                    summary.failing,
                    summary.running,
                    summary.succeeded
                ),
            }
            for run in summary.runs {
                println!(
                    "{:<28} {:<12} {:<10} #{} {}",
                    run.name,
                    run.status,
                    if run.conclusion.is_empty() {
                        "-"
                    } else {
                        &run.conclusion
                    },
                    run.number,
                    run.url
                );
            }
        }
        ArchcarResponse::SkillCatalog { catalog } => {
            println!("skill_catalog {}", catalog.skills.len());
            for skill in catalog.skills {
                println!(
                    "{:<22} {:<12} {:<16} {}",
                    skill.name,
                    skill.category,
                    if skill.installed_for.is_empty() {
                        "-".to_owned()
                    } else {
                        skill.installed_for.join(",")
                    },
                    skill.description
                );
            }
        }
        ArchcarResponse::SkillInstalled { name, targets } => {
            println!("skill_installed {name}");
            for target in targets {
                println!("  {target}");
            }
        }
        ArchcarResponse::SyncPlan { plan } => {
            println!(
                "sync_plan providers={} skills={} mcp_servers={} actions={}",
                plan.providers.join(","),
                plan.skills.len(),
                plan.mcp_servers.len(),
                plan.actions.len()
            );
            for action in plan.actions {
                println!(
                    "{:<6} {:<28} -> {:<8} {}{}",
                    action.kind,
                    action.item,
                    action.provider,
                    action.target,
                    if action.overwrite { " (overwrite)" } else { "" }
                );
            }
        }
        ArchcarResponse::SyncApplied { applied } => {
            println!("sync_applied {}", applied.len());
            for action in applied {
                println!(
                    "{:<6} {:<28} -> {}",
                    action.kind, action.item, action.provider
                );
            }
        }
        ArchcarResponse::Skills { skills } => {
            println!("skills {}", skills.len());
            for skill in skills {
                println!(
                    "{:<28} {:<16} {}",
                    skill.name,
                    skill.providers.join(","),
                    skill.description
                );
            }
        }
        ArchcarResponse::Repositories { repositories, .. } => {
            println!("repositories {}", repositories.len());
            for repo in repositories {
                println!(
                    "{} branch={} remote={} workspaces={}/{} path={}",
                    repo.name,
                    repo.default_branch,
                    repo.remote_name,
                    repo.active_workspaces,
                    repo.total_workspaces,
                    repo.root_path
                );
            }
        }
        ArchcarResponse::RepositoryAdded { name } => println!("repository_added {name}"),
        ArchcarResponse::RepositoryRemoved { name } => println!("repository_removed {name}"),
        ArchcarResponse::ChatPasteSaved {
            relative_path,
            label,
        } => {
            println!("chat_paste_saved path={relative_path} label={label}")
        }
        ArchcarResponse::WorkspaceCreated { name, warning } => {
            println!("workspace_created {name}");
            if let Some(warning) = warning {
                eprintln!("warning: {warning}");
            }
        }
        ArchcarResponse::WorkspaceUpdated { name } => println!("workspace_updated {name}"),
        ArchcarResponse::WorkspaceRemoved { name } => println!("workspace_removed {name}"),
        ArchcarResponse::ReviewCommentAdded { comment } => {
            println!(
                "review_comment_added id={} file={}",
                comment.id, comment.file_path
            )
        }
        ArchcarResponse::WorkspaceScriptPrompt {
            workspace,
            kind,
            prompt,
        } => {
            println!("workspace_script_prompt workspace={workspace} kind={kind}");
            println!("{prompt}");
        }
        ArchcarResponse::ServiceStatus { status } => print_service_status(&status),
        ArchcarResponse::UpdateStatus { status } => print_update_status(&status),
        ArchcarResponse::UpdateApplied { update } => {
            if update.downloaded {
                println!(
                    "installed v{} (was v{}); the daemon is restarting",
                    update.to_version, update.from_version
                );
            } else {
                println!(
                    "restarting onto v{} already on disk (was v{})",
                    update.to_version, update.from_version
                );
            }
        }
        ArchcarResponse::ServiceDoctorReport { report } => print_service_doctor(&report),
        ArchcarResponse::RemoteAccess {
            listen,
            token,
            token_path,
        } => {
            println!("remote listen={}", listen.as_deref().unwrap_or("disabled"));
            println!("token stored in {token_path}");
            println!("{token}");
        }
        ArchcarResponse::TailscalePeers { peers } => {
            for peer in peers {
                println!(
                    "{} {} listener={} tailscale_ssh={} {}",
                    peer.host_name,
                    peer.ip,
                    peer.archcar_listener,
                    peer.tailscale_ssh,
                    peer.suggested_address
                );
            }
        }
        ArchcarResponse::BackgroundTaskSaved { task } => {
            println!(
                "background_task #{} [{}] {} (workspace {})",
                task.id,
                task.status,
                task.title,
                task.workspace_name.as_deref().unwrap_or("-")
            );
            if !task.detail.is_empty() {
                println!("{}", task.detail);
            }
            if let Some(error) = task.error {
                eprintln!("error: {error}");
            }
        }
        ArchcarResponse::BackgroundTasks { tasks } => {
            println!("background_tasks count={}", tasks.len());
            for task in tasks {
                println!(
                    "#{} [{}] {} — {} ({})",
                    task.id,
                    task.status,
                    task.title,
                    task.detail,
                    task.workspace_name.as_deref().unwrap_or("-")
                );
            }
        }
        ArchcarResponse::PullRequestCreated { workspace, output } => {
            println!("pull_request_created workspace={workspace}");
            println!("{output}");
        }
        ArchcarResponse::PullRequestDraft {
            workspace,
            title,
            body,
        } => {
            println!("pull_request_draft workspace={workspace}");
            println!("title: {title}");
            println!("{body}");
        }
        ArchcarResponse::WorkspaceGitActionPrompt {
            workspace,
            action,
            prompt,
            visible_input,
        } => {
            println!("workspace_git_action_prompt workspace={workspace} action={action:?}");
            println!("visible_input: {visible_input}");
            println!("{prompt}");
        }
        ArchcarResponse::Archductors { archductors } => {
            for archductor in &archductors {
                println!("{}", archductor_cmd::render_line(archductor));
            }
        }
        ArchcarResponse::Archductor { archductor } => {
            println!("{}", archductor_cmd::render_line(&archductor));
        }
        // Already ranked by the daemon; print in the order received.
        ArchcarResponse::Attention { queue } => {
            if queue.items.is_empty() {
                println!("Nothing needs you");
            }
            for item in queue.items {
                println!(
                    "{} {}  {}",
                    attention_glyph(item.kind),
                    item.workspace,
                    item.headline
                );
            }
        }
        ArchcarResponse::Tasks { workspace, tasks } => {
            println!("tasks workspace={workspace} count={}", tasks.len());
            for task in tasks {
                let sessions = if task.linked_session_ids.is_empty() {
                    String::new()
                } else {
                    format!(
                        " (sessions: {})",
                        task.linked_session_ids
                            .iter()
                            .map(|id| id.to_string())
                            .collect::<Vec<_>>()
                            .join(",")
                    )
                };
                let review = if task.review_notes.is_empty() {
                    String::new()
                } else {
                    format!(" (review: {})", task.review_notes)
                };
                println!(
                    "#{} [{}] {}{}{sessions}{}{review}",
                    task.id,
                    task.status,
                    task.title,
                    task.owner
                        .map(|owner| format!(" (owner: {owner})"))
                        .unwrap_or_default(),
                    task.blocked_reason
                        .map(|reason| format!(" (blocked: {reason})"))
                        .unwrap_or_default()
                );
            }
        }
        ArchcarResponse::TaskSaved { task } => {
            println!("task_saved #{} [{}] {}", task.id, task.status, task.title);
        }
        ArchcarResponse::TaskDeleted { task_id } => println!("task_deleted #{task_id}"),
        ArchcarResponse::Summaries {
            workspace,
            summaries,
        } => {
            println!("summaries workspace={workspace} count={}", summaries.len());
            for summary in summaries {
                println!(
                    "#{} {}:{} ({} chars)",
                    summary.id,
                    summary.scope_type,
                    summary.scope_id,
                    summary.body_markdown.chars().count()
                );
            }
        }
        ArchcarResponse::SummarySaved { summary } => {
            println!(
                "summary_saved #{} {}:{}",
                summary.id, summary.scope_type, summary.scope_id
            );
        }
        ArchcarResponse::SummaryDeleted { summary_id } => {
            println!("summary_deleted #{summary_id}")
        }
        ArchcarResponse::SummaryDraft {
            workspace,
            body_markdown,
        } => {
            println!("summary_draft workspace={workspace}");
            println!("{body_markdown}");
        }
        ArchcarResponse::SummaryRefreshed { workspace, result } => {
            println!(
                "summary_refreshed workspace={workspace} scope={} scope_id={} changed={} summary=#{}",
                result.summary.scope_type,
                result.summary.scope_id,
                result.changed,
                result.summary.id
            );
        }
        ArchcarResponse::ContextBriefing { briefing } => {
            println!(
                "context_briefing workspace={} chars={}",
                briefing.workspace,
                briefing.body_markdown.chars().count()
            );
            println!("{}", briefing.body_markdown);
        }
        ArchcarResponse::TasksSynced { result } => {
            println!(
                "tasks_synced workspace={} created={} updated={} task_ids={:?}",
                result.workspace, result.created, result.updated, result.task_ids
            );
        }
        ArchcarResponse::ContextAttachments {
            workspace,
            attachments,
        } => {
            println!(
                "context_attachments workspace={workspace} count={}",
                attachments.len()
            );
            for attachment in attachments {
                println!(
                    "#{} {}/{}{} {}",
                    attachment.id,
                    attachment.source,
                    attachment.kind,
                    if attachment.pinned { " pinned" } else { "" },
                    attachment.body_or_ref
                );
            }
        }
        ArchcarResponse::ContextAttachmentAdded { attachment } => {
            println!(
                "context_attachment_added #{} {}/{}",
                attachment.id, attachment.source, attachment.kind
            );
        }
        ArchcarResponse::ContextAttachmentRemoved { attachment_id } => {
            println!("context_attachment_removed #{attachment_id}")
        }
        ArchcarResponse::SessionContributions {
            workspace,
            contributions,
        } => {
            println!(
                "session_contributions workspace={workspace} count={}",
                contributions.len()
            );
            for contribution in contributions {
                println!(
                    "session {} [{}] {} — {} file(s), {} still changed{}{}",
                    contribution.session_id,
                    contribution.status,
                    contribution.title,
                    contribution.files_touched.len(),
                    contribution.still_present.len(),
                    contribution
                        .model
                        .map(|model| format!(" model={model}"))
                        .unwrap_or_default(),
                    contribution
                        .task_title
                        .map(|title| format!(" task={title}"))
                        .unwrap_or_default()
                );
            }
        }
        ArchcarResponse::SessionOverlaps {
            workspace,
            overlaps,
        } => {
            println!(
                "session_overlaps workspace={workspace} count={}",
                overlaps.len()
            );
            for overlap in overlaps {
                println!(
                    "sessions {} and {} overlap on {}",
                    overlap.session_id,
                    overlap.other_session_id,
                    overlap.paths.join(", ")
                );
            }
        }
        ArchcarResponse::SessionRuns {
            workspace,
            session_id,
            runs,
        } => {
            println!(
                "session_runs workspace={workspace} session={session_id} count={}",
                runs.len()
            );
            for run in runs {
                println!(
                    "#{} [{}] {} — {}{}",
                    run.process_id,
                    run.kind,
                    run.command,
                    run.status,
                    run.exit_code
                        .map(|code| format!(" (exit {code})"))
                        .unwrap_or_default()
                );
            }
        }
        ArchcarResponse::CheckpointDiff {
            workspace,
            checkpoint_id,
            diff,
            truncated,
        } => {
            println!("checkpoint_diff workspace={workspace} checkpoint={checkpoint_id}");
            if diff.trim().is_empty() {
                println!("No differences from the working tree.");
            } else {
                println!("{diff}");
                if truncated {
                    println!("[diff truncated]");
                }
            }
        }
        ArchcarResponse::DiffContributionSaved { contribution } => {
            println!(
                "diff_contribution_saved session={} files={} patch={}",
                contribution.session_id,
                contribution.files.len(),
                contribution.patch_ref.as_deref().unwrap_or("-")
            );
        }
        ArchcarResponse::DiffContributions {
            workspace,
            contributions,
        } => {
            println!(
                "diff_contributions workspace={workspace} count={}",
                contributions.len()
            );
            for contribution in contributions {
                let risks = if contribution.risks.is_empty() {
                    String::new()
                } else {
                    format!(", risks: {}", contribution.risks.join("; "))
                };
                let blockers = if contribution.blockers.is_empty() {
                    String::new()
                } else {
                    format!(", blockers: {}", contribution.blockers.join("; "))
                };
                println!(
                    "session {} — {} file(s), {} still changed, patch={}{risks}{blockers}",
                    contribution.session_id,
                    contribution.files.len(),
                    contribution.still_present.len(),
                    contribution.patch_ref.as_deref().unwrap_or("-")
                );
            }
        }
        ArchcarResponse::ChatPlan {
            thread_id,
            plan_mode,
            plan_path,
            plan_markdown,
        } => {
            println!(
                "chat_plan thread={thread_id} plan_mode={plan_mode} path={}",
                plan_path.as_deref().unwrap_or("-")
            );
            if let Some(markdown) = plan_markdown {
                println!("{markdown}");
            }
        }
        ArchcarResponse::Error { message } => {
            eprintln!("{message}");
        }
    }
}

fn render_queued_archcar_inputs(inputs: &[QueuedArchcarInput]) -> String {
    let mut output = String::new();
    if inputs.is_empty() {
        output.push_str("queued chat inputs 0\n");
        return output;
    }
    for input in inputs {
        let preview = input
            .visible_input
            .as_deref()
            .unwrap_or(&input.input)
            .replace('\n', " ");
        output.push_str(&format!(
            "{} thread={} kind={:?} session_kind={:?} chars={} {}\n",
            input.id,
            input.thread_id,
            input.kind,
            input.session_kind,
            input.input.chars().count(),
            preview
        ));
    }
    output
}

fn render_provider_interactions(
    interactions: &[ProviderInteractionRecord],
    detail: bool,
) -> String {
    let mut output = String::new();
    if interactions.is_empty() {
        output.push_str("provider interactions 0\n");
        return output;
    }
    for interaction in interactions {
        output.push_str(&render_provider_interaction_line(interaction));
        output.push('\n');
        if detail {
            output.push_str(&render_provider_interaction_detail(interaction));
        }
    }
    output
}

fn render_provider_interaction_line(interaction: &ProviderInteractionRecord) -> String {
    let summary = interaction_summary(interaction);
    format!(
        "{} provider={} kind={} status={} thread={} {}",
        interaction.id,
        interaction.provider_key,
        provider_interaction_kind_label(interaction),
        provider_interaction_status_label(interaction),
        interaction.thread_id,
        summary
    )
}

fn render_provider_interaction_detail(interaction: &ProviderInteractionRecord) -> String {
    format!(
        "{}\nrequest={}\n",
        render_provider_interaction_line(interaction),
        serde_json::to_string_pretty(&interaction.native_request)
            .unwrap_or_else(|_| "{}".to_owned())
    )
}

fn interaction_summary(interaction: &ProviderInteractionRecord) -> String {
    let title = interaction.title.trim();
    let detail = interaction.detail.trim();
    match (title.is_empty(), detail.is_empty()) {
        (true, true) => interaction.native_id.clone(),
        (false, true) => title.to_owned(),
        (true, false) => detail.to_owned(),
        (false, false) => format!("{title}: {detail}"),
    }
}

fn provider_interaction_kind_label(interaction: &ProviderInteractionRecord) -> &'static str {
    match interaction.kind {
        archductor_core::archcar::harness_contract::ProviderInteractionKind::Permission => {
            "permission"
        }
        archductor_core::archcar::harness_contract::ProviderInteractionKind::UserQuestion => {
            "question"
        }
        archductor_core::archcar::harness_contract::ProviderInteractionKind::PlanApproval => "plan",
    }
}

fn provider_interaction_status_label(interaction: &ProviderInteractionRecord) -> &'static str {
    match interaction.status {
        archductor_core::provider_interactions::ProviderInteractionStatus::Pending => "pending",
        archductor_core::provider_interactions::ProviderInteractionStatus::Allowed => "allowed",
        archductor_core::provider_interactions::ProviderInteractionStatus::Denied => "denied",
        archductor_core::provider_interactions::ProviderInteractionStatus::Answered => "answered",
        archductor_core::provider_interactions::ProviderInteractionStatus::Expired => "expired",
        archductor_core::provider_interactions::ProviderInteractionStatus::Failed => "failed",
    }
}

/// `{"question-id": "answer"}` or `{"question-id": ["a", "b"]}` — providers
/// allow more than one choice per question.
fn parse_answers_json(value: &str) -> Result<Vec<InteractionAnswer>> {
    let json = serde_json::from_str::<serde_json::Value>(value).context("parse --answers-json")?;
    let object = json
        .as_object()
        .context("--answers-json must be a JSON object")?;
    Ok(object
        .iter()
        .map(|(key, value)| InteractionAnswer {
            question_id: key.clone(),
            values: match value {
                serde_json::Value::Array(values) => values
                    .iter()
                    .map(|value| {
                        value
                            .as_str()
                            .map(str::to_owned)
                            .unwrap_or_else(|| value.to_string())
                    })
                    .collect(),
                serde_json::Value::String(value) => vec![value.clone()],
                other => vec![other.to_string()],
            },
        })
        .collect())
}

fn archcar_allow_resolution(always: bool) -> Result<ProviderInteractionResolution> {
    if always {
        anyhow::bail!(
            "--always is not supported yet; run allow without --always for a one-time approval"
        );
    }
    Ok(ProviderInteractionResolution::Approve)
}

/// Only managed providers route through archcar; everything else, including
/// registered agents with no adapter, runs as a local PTY session.
fn cli_session_start_uses_archcar(kind: SessionKind) -> bool {
    archductor_core::archcar::harness::managed_harness_for_kind(kind).is_some()
}

/// Builds the `--kind` parser from the registry, so `--help` lists every
/// agent this build knows and an unknown value is rejected with that list
/// rather than failing later as a missing executable.
fn session_kind_parser() -> impl clap::builder::TypedValueParser<Value = SessionKind> {
    use clap::builder::TypedValueParser as _;
    let mut names = vec!["shell"];
    names.extend(archductor_core::agent_tools::agent_tools().map(|tool| tool.provider_key));
    clap::builder::PossibleValuesParser::new(names).map(|value| SessionKind::new(&value))
}

fn cli_session_stop_uses_archcar(kind: SessionKind) -> bool {
    matches!(kind, SessionKind::CODEX | SessionKind::CLAUDE)
}

fn render_archcar_protocol_messages(messages: &[ArchcarMessage]) -> String {
    let mut out = String::new();
    for message in messages {
        let label = archcar_role_label(&message.role);
        let content = if message.source == "provider_event"
            && !matches!(message.role.as_str(), "user" | "agent" | "assistant")
        {
            archcar_message_content_without_duplicate_title(&label, &message.content)
        } else {
            &message.content
        };
        let content = content.trim();
        if content.is_empty() {
            continue;
        }
        out.push_str(&format!("{label}\n{content}\n\n"));
    }
    out
}

fn archcar_role_label(role: &str) -> String {
    match role {
        "user" => "You".to_owned(),
        "agent" | "assistant" => "Assistant".to_owned(),
        other => sentence_case_label(other),
    }
}

fn archcar_message_content_without_duplicate_title<'a>(label: &str, content: &'a str) -> &'a str {
    content
        .strip_prefix(label)
        .and_then(|rest| rest.strip_prefix('\n'))
        .unwrap_or(content)
}

fn sentence_case_label(value: &str) -> String {
    let label = value.replace(['_', '-'], " ");
    let mut chars = label.chars();
    let Some(first) = chars.next() else {
        return String::new();
    };
    format!("{}{}", first.to_uppercase(), chars.as_str())
}

fn print_checks_summary(summary: archductor_core::workspace::ChecksSummary) {
    println!(
        "Workspace: {} ({})",
        summary.workspace.name, summary.workspace.status
    );
    println!("Branch:    {}", summary.workspace.branch);
    match &summary.branch_push_state {
        Some(state) if !state.has_upstream => {
            println!("Push:      no upstream set (push with: archductor pr create)");
        }
        Some(state) => println!(
            "Push:      {} ahead, {} behind upstream",
            state.ahead, state.behind
        ),
        None => {}
    }
    if summary.source_branch_ahead > 0 {
        println!(
            "Source:    {} commit(s) ahead; merge before creating PR",
            summary.source_branch_ahead
        );
    }
    println!("Changed:   {} file(s)", summary.changed_files);
    println!(
        "Run:       {}",
        summary
            .run_status
            .map(|s| s.as_str())
            .unwrap_or("not started")
    );
    println!(
        "Session:   {} ({} active)",
        summary
            .session_status
            .map(|s| s.as_str())
            .unwrap_or("not started"),
        summary.active_sessions
    );
    match summary.pull_request {
        Some(pr) => {
            println!("PR:        #{} {} ({})", pr.number, pr.url, pr.state);
            println!(
                "PR checks: {}",
                pr.checks_label()
                    .as_deref()
                    .unwrap_or("unknown (refresh with: archductor pr view)")
            );
        }
        None => println!("PR:        none"),
    }
    println!(
        "Todos:     {} open / {} total",
        summary.open_todos, summary.total_todos
    );
    println!(
        "Review:    {} open comment(s)",
        summary.open_review_comments
    );
    if !summary.conflicting_workspaces.is_empty() {
        println!("Conflicts:");
        for (other, files) in &summary.conflicting_workspaces {
            println!("  {other}: {}", files.join(", "));
        }
    }
}

fn print_source_preflight(preflight: archductor_core::workspace::WorkspaceSourcePreflight) {
    println!("Workspace source preflight");
    println!("GitHub: {}", preflight.github_status());
    println!("Linear: {}", preflight.linear_status());
}

fn render_linked_directories(links: &[LinkedDirectory]) -> String {
    if links.is_empty() {
        return "No linked directories.\n".to_owned();
    }
    let mut out = String::new();
    for link in links {
        out.push_str(&format!(
            "{}\t{}\t{}\n",
            link.target_workspace_name,
            link.target_workspace_path.display(),
            link.link_path.display()
        ));
    }
    out
}

fn render_workspace_timeline(events: &[WorkspaceTimelineEvent]) -> String {
    let mut out = String::new();
    for event in events {
        out.push_str(&format!(
            "#{}\t{}\t{}\t{}\n",
            event.id, event.created_at, event.kind, event.summary
        ));
    }
    out
}

fn render_history_list(sessions: &[LocalChatHistorySummary]) -> String {
    if sessions.is_empty() {
        return "No local chat history found.\n".to_owned();
    }
    let mut out = String::new();
    for session in sessions {
        out.push_str(&format!(
            "#{}\t{}\t{}\t{}\t{}\t{} message(s)\t{}\n",
            session.process_id,
            session.status,
            session.updated_at,
            session.repository_name,
            session.workspace_name,
            session.message_count,
            session.preview.replace('\n', " ")
        ));
    }
    out
}

fn render_history_messages(messages: &[LocalChatHistoryMessage]) -> String {
    if messages.is_empty() {
        return "No messages in this chat.\n".to_owned();
    }
    let mut out = String::new();
    for message in messages {
        out.push_str(history_role_label(&message.role));
        out.push('\n');
        out.push_str(&message.content);
        if !out.ends_with('\n') {
            out.push('\n');
        }
        out.push('\n');
    }
    out
}

fn history_role_label(role: &str) -> &'static str {
    match role {
        "user" => "You",
        "review" => "Review Prompt",
        "system" => "System",
        _ => "Agent",
    }
}

fn repo_settings_layer(local: bool) -> SettingsLayer {
    if local {
        SettingsLayer::LocalOverride
    } else {
        SettingsLayer::RepositoryShared
    }
}

fn repo_settings_layer_label(layer: SettingsLayer) -> &'static str {
    match layer {
        SettingsLayer::RepositoryShared => "shared",
        SettingsLayer::LocalOverride => "local",
    }
}

fn repo_settings_path(repo_path: &Path, layer: SettingsLayer) -> PathBuf {
    match layer {
        SettingsLayer::RepositoryShared => repo_path.join(".archductor/settings.toml"),
        SettingsLayer::LocalOverride => repo_path.join(".archductor/settings.local.toml"),
    }
}

fn print_service_status(status: &service::ServiceStatus) {
    println!(
        "service manager={} installed={} running={} boot_persistent={}",
        status.manager, status.installed, status.running, status.boot_persistent
    );
    if let Some(path) = &status.unit_path {
        println!("unit {path}");
    }
    if let Some(listen) = &status.listen {
        println!("listening on {listen}");
    }
    if !status.detail.is_empty() {
        println!("{}", status.detail);
    }
    // Warnings go to stderr: an un-lingered user manager is the difference
    // between "works until you log out" and "works", and it should be visible
    // even when stdout is being parsed.
    for warning in &status.warnings {
        eprintln!("warning: {warning}");
    }
}

/// Render the file-access section. Split from printing so the wording is
/// testable — the states it describes cannot be arranged in a test.
fn file_access_lines(
    probes: &[archductor_core::file_access::FileAccessProbe],
    probed_by_daemon: bool,
) -> Vec<String> {
    use archductor_core::file_access::FileAccessState;
    if probes.is_empty() {
        return Vec::new();
    }
    let mut lines = vec!["file access:".to_owned()];
    if !probed_by_daemon {
        lines.push(
            "  (probed by this shell, not the daemon — start archcar for the real answer)"
                .to_owned(),
        );
    }
    for probe in probes {
        let mark = match probe.state {
            FileAccessState::Granted => "ok",
            FileAccessState::Denied => "DENIED",
            FileAccessState::Absent => "--",
        };
        lines.push(format!("{mark:>7}  {}", probe.root.display()));
    }
    if probes
        .iter()
        .any(|probe| probe.state == FileAccessState::Denied)
    {
        lines.push(
            "  Grant Full Disk Access to the archcar binary, then restart the daemon.".to_owned(),
        );
    }
    lines
}

/// Ask the daemon what it can read, falling back to a labeled local probe.
///
/// The daemon's answer is the only one that counts: this shell has file access
/// the daemon may not, so a local probe would report "granted" for exactly the
/// folders that are broken.
fn print_daemon_file_access(paths: &AppPaths, fallback_roots: &[std::path::PathBuf]) {
    let client = ArchcarClient::from_paths(paths);
    // Never `send` here: that spawns a sidecar when nothing is listening, and a
    // sidecar spawned by this shell inherits this shell's file access — it
    // would report "ok" for exactly the folders the real daemon is refused,
    // with no sign that the answer came from somewhere else.
    match client.send_without_spawning(ArchcarRequest::GetSetupReadiness { recheck: false }) {
        Ok(ArchcarResponse::SetupReadiness { report }) => {
            print_file_access(&report.file_access, true)
        }
        _ => print_file_access(
            &archductor_core::file_access::probe_roots(fallback_roots),
            false,
        ),
    }
}

fn print_file_access(
    probes: &[archductor_core::file_access::FileAccessProbe],
    probed_by_daemon: bool,
) {
    for line in file_access_lines(probes, probed_by_daemon) {
        println!("{line}");
    }
}

fn print_service_doctor(report: &service::ServiceDoctorReport) {
    print_service_status(&report.status);
    println!();
    println!("daemon PATH ({}):", report.path_source);
    // Windows separates with `;`; everything else with `:`.
    for dir in std::env::split_paths(&report.path).filter(|dir| !dir.as_os_str().is_empty()) {
        println!("  {}", dir.display());
    }
    println!();
    for row in &report.rows {
        let mark = if row.found() {
            "ok"
        } else if row.required {
            "MISSING"
        } else {
            "--"
        };
        println!(
            "{mark:>7}  {:<14} {}",
            row.command,
            row.resolved.as_deref().unwrap_or(&row.detail)
        );
    }
    println!();
    println!("{}", report.feedback);
}

/// The server end of the SSH transport: copy bytes between this process's
/// stdin/stdout and the local archcar socket.
///
/// This exists so a remote client needs no open port and no shared token. sshd
/// has already authenticated whoever is on the other end of the pipe, and the
/// socket this connects to is guarded by filesystem permissions, so the proxy
/// adds no authentication of its own — it must therefore never be reachable by
/// anything other than a process that already runs as this user.
fn run_stdio_proxy(paths: &AppPaths, quiet: bool) -> anyhow::Result<()> {
    use archductor_core::archcar::transport::DuplexStream;
    use std::io::{Read, Write};

    let socket = archductor_core::archcar::client::connect_local_daemon(paths)
        .context("connect to the local archcar daemon for the ssh stdio proxy")?;
    if !quiet {
        eprintln!("archcar stdio proxy ready");
    }

    let mut to_daemon = socket.try_clone_stream().context("clone archcar socket")?;
    // stdin -> daemon on its own thread; daemon -> stdout on this one. Either
    // side closing ends the session, which is what a client disconnect and a
    // daemon restart both look like.
    let pump_in = std::thread::spawn(move || {
        let mut stdin = std::io::stdin().lock();
        let _ = std::io::copy(&mut stdin, &mut to_daemon);
        // Tell the daemon no more requests are coming so it releases the
        // connection instead of waiting on a peer that has gone.
        let _ = to_daemon.shutdown(std::net::Shutdown::Write);
    });

    let mut from_daemon = socket;
    let mut stdout = std::io::stdout().lock();
    let mut buffer = [0_u8; 16 * 1024];
    loop {
        match from_daemon.read(&mut buffer) {
            Ok(0) => break,
            Ok(read) => {
                stdout.write_all(&buffer[..read])?;
                // Unbuffered by line would be wrong (payloads are large); flush
                // every chunk so a reply is never stuck waiting for more input.
                stdout.flush()?;
            }
            Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(err) => return Err(err).context("read from the archcar socket"),
        }
    }
    let _ = pump_in.join();
    Ok(())
}

/// Shared first-run work behind `service setup` and `mcp setup`: put the daemon
/// under the service manager, make sure the access token exists, and report
/// what happened. Returns the resolved listen address and the token.
fn run_first_run_setup(
    paths: &AppPaths,
    listen: Option<String>,
    no_service: bool,
    archcar_path: Option<String>,
) -> anyhow::Result<FirstRunOutcome> {
    let listen = listen.unwrap_or_else(|| remote::DEFAULT_REMOTE_PORT.to_string());
    let address = remote::parse_listen_addr(&listen)?;
    let token = remote::ensure_token(paths)?;

    let mut daemon = DaemonOutcome::Started;
    if no_service {
        println!("skipped service install (--no-service)");
        // Not a failure: the operator is running archcar themselves, and may
        // already have. Neither "listening" nor "not listening" is knowable.
        daemon = DaemonOutcome::Skipped;
    } else {
        match service::install(
            paths,
            &service::InstallService {
                listen: Some(listen.clone()),
                archcar_path,
            },
            None,
        ) {
            Ok(status) => print_service_status(&status),
            // A missing service manager should not block the rest of setup —
            // the token and the environment check are still worth printing —
            // but it must not be reported as if the daemon came up.
            Err(err) => {
                eprintln!("service install failed: {err:#}");
                eprintln!();
                eprintln!(
                    "Nothing is listening yet. Either fix the cause above and rerun \
                     `archductor service setup`, or start archcar yourself and rerun with \
                     --no-service."
                );
                daemon = DaemonOutcome::Failed;
            }
        }
    }
    Ok(FirstRunOutcome {
        address,
        token,
        daemon,
    })
}

/// What `service setup` and `mcp setup` need to know about the run: where the
/// daemon would listen, the token, and — the part that used to be dropped —
/// what actually happened to the daemon.
struct FirstRunOutcome {
    address: std::net::SocketAddr,
    token: String,
    daemon: DaemonOutcome,
}

/// Three outcomes, not two. Collapsing `Skipped` into `Failed` would report a
/// deliberate `--no-service` run as a broken one; collapsing it into `Started`
/// is what made a failed install print connection instructions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DaemonOutcome {
    /// The service manager took it and reported it running.
    Started,
    /// Install was attempted and did not work. Nothing is up.
    Failed,
    /// `--no-service`: the operator owns the process, so its state is unknown.
    Skipped,
}

impl DaemonOutcome {
    /// Whether to print the address as a live listener rather than a plan.
    fn is_running(self) -> bool {
        self == Self::Started
    }

    /// Whether client connection instructions are worth printing: true unless
    /// we know for a fact there is nothing to connect to.
    fn worth_connecting_to(self) -> bool {
        self != Self::Failed
    }
}

/// Copy a remote daemon's workspace onto this machine.
///
/// Two clients on purpose: the saved remote for reads, and an explicitly *local*
/// one for the write. `ArchcarClient::from_paths` follows the saved profile, so
/// using it here would send the import straight back to the machine it came
/// from — which is the bug this whole command exists to avoid.
fn run_remote_import(
    paths: &AppPaths,
    workspace: &str,
    from: Option<&str>,
    thread_id: Option<i64>,
    name: Option<String>,
    branch: Option<String>,
    clone_into: Option<String>,
) -> Result<()> {
    let clients = remote::load_clients(paths)?;
    let profile = match from {
        Some(key) => clients
            .find(key)
            .ok_or_else(|| anyhow::anyhow!("no saved client named `{key}`"))?,
        None => clients.active().ok_or_else(|| {
            anyhow::anyhow!(
                "this machine is using its local daemon; name the source with `--from <client>`"
            )
        })?,
    };
    let source = archductor_core::archcar::client::ArchcarClient::from_saved_client(profile)?;

    let remote_workspace = match source.send(ArchcarRequest::ListWorkspaces)? {
        ArchcarResponse::Workspaces { workspaces } => workspaces
            .into_iter()
            .find(|candidate| candidate.name == workspace)
            .ok_or_else(|| {
                anyhow::anyhow!("`{workspace}` is not a workspace on {}", profile.label)
            })?,
        ArchcarResponse::Error { message } => anyhow::bail!("{}: {message}", profile.label),
        other => anyhow::bail!(
            "unexpected response listing workspaces: {}",
            archductor_core::archcar::protocol::archcar_response_summary(&other)
        ),
    };

    let repository_url = match source.send(ArchcarRequest::ListRepositories)? {
        ArchcarResponse::Repositories { repositories, .. } => repositories
            .into_iter()
            .find(|repo| repo.name == remote_workspace.repository_name)
            .and_then(|repo| repo.remote_url)
            .ok_or_else(|| {
                anyhow::anyhow!(
                    "repository `{}` on {} has no remote URL, so there is nothing to match a \
                     local clone against",
                    remote_workspace.repository_name,
                    profile.label
                )
            })?,
        ArchcarResponse::Error { message } => anyhow::bail!("{}: {message}", profile.label),
        other => anyhow::bail!(
            "unexpected response listing repositories: {}",
            archductor_core::archcar::protocol::archcar_response_summary(&other)
        ),
    };

    let (transcript, chat_title) = match thread_id {
        Some(thread_id) => match source.send(ArchcarRequest::GetChatTranscript { thread_id })? {
            ArchcarResponse::ChatTranscript {
                title, messages, ..
            } => (messages, Some(title)),
            ArchcarResponse::Error { message } => anyhow::bail!("{}: {message}", profile.label),
            other => anyhow::bail!(
                "unexpected response reading the chat: {}",
                archductor_core::archcar::protocol::archcar_response_summary(&other)
            ),
        },
        None => (Vec::new(), None),
    };
    // The chat continues under the agent it was held with; the daemon would
    // otherwise default an imported chat to Codex.
    let provider = match thread_id {
        Some(thread_id) => match source.send(ArchcarRequest::ListChatThreads {
            workspace: remote_workspace.name.clone(),
        })? {
            ArchcarResponse::ChatThreads { threads, .. } => threads
                .into_iter()
                .find(|thread| thread.id == thread_id)
                .map(|thread| thread.provider),
            _ => None,
        },
        None => None,
    };

    // The branch is the work. It crosses machines through the git remote, so
    // the source has to be committed and pushed before there is anything here
    // to start from.
    let source_commit = publish_source_branch(
        &source,
        &profile.label,
        &remote_workspace.name,
        &format!(
            "Transfer {} before copying workspace",
            remote_workspace.name
        ),
    )?;

    let local = archductor_core::archcar::client::ArchcarClient::local(paths);
    if let Some(dest) = clone_into {
        // Clone through the local daemon rather than shelling out here, so the
        // clone is registered as a repository in the same step.
        println!("cloning {repository_url} into {dest}");
        match local.send(ArchcarRequest::CloneRepository {
            url: repository_url.clone(),
            dest,
            name: None,
        })? {
            ArchcarResponse::Error { message } => anyhow::bail!("clone failed: {message}"),
            response => print_archcar_response(response),
        }
    }
    match local.send(ArchcarRequest::ImportWorkspaceFromRemote {
        repository_url,
        branch: branch.unwrap_or_else(|| remote_workspace.branch.clone()),
        source_branch: Some(remote_workspace.branch),
        source_commit,
        base_ref: Some(remote_workspace.base_ref),
        name: name.or(Some(remote_workspace.name)),
        transcript,
        chat_title,
        provider,
    })? {
        ArchcarResponse::Error { message } => anyhow::bail!("{message}"),
        response => print_archcar_response(response),
    }
    Ok(())
}

/// Which end of a transfer an unnamed client defaults to.
#[derive(Clone, Copy, PartialEq, Eq)]
enum TransferRole {
    Source,
    Target,
}

/// One end of a transfer: a saved client, or this machine.
struct TransferEndpoint {
    label: String,
    /// What identifies the daemon rather than the name someone gave it, so
    /// "move it onto the daemon it is already on" is caught before anything is
    /// stopped. Two saved labels can point at one address.
    address: String,
    client: ArchcarClient,
}

/// `--from` / `--to`, resolved the same way every other `remote` subcommand
/// resolves a client: by saved label or id, with `local`/`this-machine` naming
/// the local daemon explicitly.
///
/// The defaults differ by end on purpose. An omitted `--from` means the active
/// client, matching `remote import`: the daemon this machine is pointed at is
/// the one the workspace is on. An omitted `--to` means this machine, which is
/// the common "bring it here" case and what `import` could only ever do.
fn resolve_transfer_endpoint(
    paths: &AppPaths,
    clients: &remote::ClientsFile,
    key: Option<&str>,
    role: TransferRole,
) -> Result<TransferEndpoint> {
    let this_machine = || TransferEndpoint {
        label: "this machine".to_owned(),
        address: "local".to_owned(),
        client: ArchcarClient::local(paths),
    };
    let saved = |profile: &remote::ClientProfile| -> Result<TransferEndpoint> {
        Ok(TransferEndpoint {
            label: profile.label.clone(),
            address: profile.address.clone(),
            client: ArchcarClient::from_saved_client(profile)?,
        })
    };
    match key {
        Some("local" | "this-machine") => Ok(this_machine()),
        Some(key) => saved(
            clients
                .find(key)
                .ok_or_else(|| anyhow::anyhow!("no saved client named `{key}`"))?,
        ),
        None => match role {
            TransferRole::Source => saved(clients.active().ok_or_else(|| {
                anyhow::anyhow!(
                    "this machine is using its local daemon; name the source with `--from <client>`"
                )
            })?),
            TransferRole::Target => Ok(this_machine()),
        },
    }
}

/// What a daemon says it is, for telling two ends of a transfer apart.
///
/// `GetRemoteAccess` answers out of the *serving* daemon's own
/// `AppPaths::from_env()`, so its token path and token are properties of that
/// daemon and come back identical however it was reached — a unix socket, a
/// token-guarded port, or an ssh alias. Configured addresses cannot do this:
/// one daemon has as many of those as the operator has names for it.
///
/// Returns `None` when the daemon will not answer, which means "unknown", not
/// "different". The pair is only ever compared, never printed: the token is a
/// credential.
fn transfer_daemon_identity(endpoint: &TransferEndpoint) -> Option<String> {
    match endpoint.client.send(ArchcarRequest::GetRemoteAccess) {
        Ok(ArchcarResponse::RemoteAccess {
            token, token_path, ..
        }) => {
            // Newline-separated: neither a path nor a generated token contains
            // one, so the pair cannot be made ambiguous by concatenation.
            Some(format!("{token_path}\n{token}"))
        }
        _ => None,
    }
}

/// A chat on the source that the transfer has to account for, with the session
/// holding it if one is live.
struct TransferChat {
    thread_id: i64,
    provider: String,
    title: String,
    updated_at: String,
    live_session: Option<i64>,
}

/// How far a transfer got. A failure after the source was stopped leaves real
/// state on two machines, so the command says what exists rather than only what
/// broke — and the same command re-run picks up from here.
#[derive(Default)]
struct TransferProgress {
    sessions_stopped: bool,
    pushed_commit: Option<String>,
    target_workspace: Option<String>,
    target_thread: Option<i64>,
    message_delivered: bool,
    source_archived: bool,
}

/// `archductor remote transfer`: move a workspace between two daemons.
///
/// The destructive sibling of `run_remote_import`. It shares that command's
/// reads and reuses `publish_source_branch` unchanged, and adds the four things
/// a copy cannot do: it stops the source's agents first, it writes to a target
/// chosen by `--to` instead of always this machine, it starts a session on the
/// target and hands it the conversation, and it archives the source once that
/// has landed.
#[allow(clippy::too_many_arguments)]
fn run_remote_transfer(
    paths: &AppPaths,
    workspace: &str,
    from: Option<&str>,
    to: Option<&str>,
    thread_id: Option<i64>,
    name: Option<String>,
    branch: Option<String>,
    clone_into: Option<String>,
    force: bool,
) -> Result<()> {
    let clients = remote::load_clients(paths)?;
    let source = resolve_transfer_endpoint(paths, &clients, from, TransferRole::Source)?;
    let target = resolve_transfer_endpoint(paths, &clients, to, TransferRole::Target)?;
    // Identity, not the strings the operator typed. `--from <alias-for-this-box>
    // --to local` is two address strings and one daemon, and that passed the old
    // string compare: the run then adopted the source workspace as its own
    // target (the branch matches), handed it the transfer message, and archived
    // it — leaving a live session inside an archived workspace.
    match (
        transfer_daemon_identity(&source),
        transfer_daemon_identity(&target),
    ) {
        (Some(from_identity), Some(to_identity)) => anyhow::ensure!(
            from_identity != to_identity,
            "`--from {}` and `--to {}` are the same daemon reached two ways; a transfer needs \
             two. Moving a workspace onto the daemon it is already on would archive the very \
             workspace it just resumed",
            source.label,
            target.label
        ),
        // One end would not say who it is — a daemon predating `GetRemoteAccess`.
        // Fall back to the addresses, which still catches the identical-string
        // case, and say the weaker check ran rather than implying the stronger
        // one did.
        _ => {
            eprintln!(
                "warning: {} or {} did not report its own identity, so the two ends could only \
                 be compared as addresses; check yourself that they are different daemons",
                source.label, target.label
            );
            anyhow::ensure!(
                source.address != target.address,
                "`--from` and `--to` are the same daemon ({}); a transfer needs two",
                source.label
            );
        }
    }

    let mut progress = TransferProgress::default();
    let result = transfer_workspace(
        workspace,
        &source,
        &target,
        thread_id,
        name,
        branch,
        clone_into,
        force,
        &mut progress,
    );
    // Only once something has actually been done: a transfer that refused at
    // the first step has changed nothing, and a checklist of five empty boxes
    // would bury the one line that says why.
    if result.is_err() {
        if let Some(state) = transfer_failure_state(workspace, &source, &target, &progress) {
            eprintln!("{state}");
        }
    }
    result
}

/// What exists right now, for the operator reading a failure.
///
/// Named by step rather than by error so a retry is obvious: everything listed
/// as done is skipped by the next run. `None` when no step finished, i.e. there
/// is no state to describe and the error itself is the whole story.
fn transfer_failure_state(
    workspace: &str,
    source: &TransferEndpoint,
    target: &TransferEndpoint,
    progress: &TransferProgress,
) -> Option<String> {
    if !progress.sessions_stopped {
        return None;
    }
    let mut lines = vec![format!(
        "transfer of `{workspace}` from {} to {} stopped part-way. State now:",
        source.label, target.label
    )];
    let step = |done: bool, text: String| format!("  [{}] {text}", if done { "x" } else { " " });
    lines.push(step(
        progress.sessions_stopped,
        format!("stop: the source's sessions on {}", source.label),
    ));
    lines.push(step(
        progress.pushed_commit.is_some(),
        match &progress.pushed_commit {
            Some(sha) => format!("publish: branch pushed at {sha}"),
            None => "publish: branch pushed to the git remote".to_owned(),
        },
    ));
    lines.push(step(
        progress.target_workspace.is_some(),
        match &progress.target_workspace {
            Some(name) => format!("create: `{name}` on {}", target.label),
            None => format!("create: the workspace on {}", target.label),
        },
    ));
    lines.push(step(
        progress.message_delivered,
        "resume: session started on the target and handed the conversation".to_owned(),
    ));
    lines.push(step(
        progress.source_archived,
        format!("retire: source workspace archived on {}", source.label),
    ));
    lines.push(
        "Re-run the same command to continue; finished steps are detected and skipped.".to_owned(),
    );
    Some(lines.join("\n"))
}

#[allow(clippy::too_many_arguments)]
fn transfer_workspace(
    workspace: &str,
    source: &TransferEndpoint,
    target: &TransferEndpoint,
    thread_id: Option<i64>,
    name: Option<String>,
    branch: Option<String>,
    clone_into: Option<String>,
    force: bool,
    progress: &mut TransferProgress,
) -> Result<()> {
    let remote_workspace = transfer_find_workspace(source, workspace)?;
    let repository_url = transfer_repository_url(source, &remote_workspace.repository_name)?;
    let chats = source_chats(source, &remote_workspace.name)?;

    // Which chat moves, decided before anything is stopped: a mistyped
    // `--thread-id` must not cost an agent its turn. Explicit wins; otherwise
    // the most recently touched live chat, which is the one a human would have
    // been looking at.
    let moving = match thread_id {
        Some(id) => Some(
            chats
                .iter()
                .find(|chat| chat.thread_id == id)
                .ok_or_else(|| {
                    anyhow::anyhow!(
                        "chat {id} is not a live chat of `{workspace}` on {}",
                        source.label
                    )
                })?,
        ),
        None => chats.iter().max_by(|a, b| a.updated_at.cmp(&b.updated_at)),
    };

    // Step 1: stop. Before the push, because the branch about to be published
    // is the one an agent here is still writing.
    stop_source_sessions(source, workspace, &chats, force)?;
    progress.sessions_stopped = true;

    // Read after the stop, so whatever the agent flushed on its way out is
    // part of the conversation the target picks up.
    let (transcript, chat_title, provider) = match moving {
        Some(chat) => {
            let (messages, title) = transfer_transcript(source, chat.thread_id)?;
            (messages, Some(title), Some(chat.provider.clone()))
        }
        None => (Vec::new(), None, None),
    };
    let moved_chat_title = chat_title.clone();

    // Step 2: publish. Reused as-is from `remote import`: commit any source
    // changes first so the branch push carries the full working tree.
    let source_commit = publish_source_branch(
        &source.client,
        &source.label,
        &remote_workspace.name,
        &format!("Transfer {} before moving workspace", remote_workspace.name),
    )?;
    progress.pushed_commit = source_commit.clone();

    // Step 3: create, on the `--to` daemon.
    let target_branch = branch.unwrap_or_else(|| remote_workspace.branch.clone());
    let target_name = name.unwrap_or_else(|| remote_workspace.name.clone());
    let (target_workspace, target_thread) = create_on_target(
        target,
        TargetWorkspaceSpec {
            repository_url,
            branch: target_branch,
            source_branch: remote_workspace.branch.clone(),
            source_commit: source_commit.clone(),
            base_ref: remote_workspace.base_ref.clone(),
            name: target_name,
            transcript: &transcript,
            chat_title,
            provider: provider.clone(),
            clone_into,
        },
    )?;
    progress.target_workspace = Some(target_workspace.clone());
    progress.target_thread = target_thread;

    // Step 4: resume. Nothing is archived until this lands.
    match (target_thread, provider) {
        (Some(thread_id), Some(provider)) => {
            resume_on_target(
                target,
                &source.label,
                &target_workspace,
                thread_id,
                &provider,
                &transcript,
                source_commit.as_deref(),
            )?;
            progress.message_delivered = true;
        }
        (_, None) => {
            // No chat moved, so there is no conversation to resume and nothing
            // to confirm. Say so rather than silently skipping a named step.
            println!(
                "no chat moved with `{workspace}`, so no session was started on {}",
                target.label
            );
            progress.message_delivered = true;
        }
        // A live chat with nothing said in it yet. `import_workspace_from_remote`
        // only seeds a thread when there are messages to seed, so the target has
        // none — and the old code mistook that for a half-finished earlier
        // attempt and bailed, unrecoverably: by then the sessions were killed
        // and the branch pushed, so a re-run hit the identical bail. There is
        // also nothing to recover; the chat is empty. Give the target the thread
        // and the continuation prompt the empty-transcript rule already
        // promises.
        (None, Some(provider)) if transcript.is_empty() => {
            let thread_id = create_target_thread(
                target,
                &target_workspace,
                &provider,
                moved_chat_title.as_deref().unwrap_or("Transferred chat"),
            )?;
            progress.target_thread = Some(thread_id);
            resume_on_target(
                target,
                &source.label,
                &target_workspace,
                thread_id,
                &provider,
                &transcript,
                source_commit.as_deref(),
            )?;
            progress.message_delivered = true;
        }
        // A conversation with real history that was never seeded on the target:
        // an earlier attempt created the workspace and failed before the chat.
        // Creating a bare thread here would silently drop that history, so
        // refuse — removing the empty workspace there lets a re-run seed it.
        (None, Some(_)) => anyhow::bail!(
            "`{target_workspace}` is on {} but has none of the conversation, so an earlier \
             attempt created it without the chat. Remove that workspace there and re-run; \
             `{workspace}` on {} has been left alone",
            target.label,
            source.label
        ),
    }

    // Step 5: retire. Reversible: the worktree stays on disk and
    // `archductor workspace restore` brings it back.
    archive_source_workspace(source, &remote_workspace.name)?;
    progress.source_archived = true;

    println!(
        "moved `{}` from {} to {} as `{target_workspace}`",
        remote_workspace.name, source.label, target.label
    );
    Ok(())
}

fn transfer_find_workspace(
    source: &TransferEndpoint,
    workspace: &str,
) -> Result<archductor_core::archcar::protocol::ArchcarWorkspaceSummary> {
    match source.client.send(ArchcarRequest::ListWorkspaces)? {
        ArchcarResponse::Workspaces { workspaces } => workspaces
            .into_iter()
            .find(|candidate| candidate.name == workspace)
            .ok_or_else(|| anyhow::anyhow!("`{workspace}` is not a workspace on {}", source.label)),
        ArchcarResponse::Error { message } => anyhow::bail!("{}: {message}", source.label),
        other => anyhow::bail!(
            "unexpected response listing workspaces: {}",
            archductor_core::archcar::protocol::archcar_response_summary(&other)
        ),
    }
}

fn transfer_repository_url(source: &TransferEndpoint, repository_name: &str) -> Result<String> {
    match source.client.send(ArchcarRequest::ListRepositories)? {
        ArchcarResponse::Repositories { repositories, .. } => repositories
            .into_iter()
            .find(|repo| repo.name == repository_name)
            .and_then(|repo| repo.remote_url)
            .ok_or_else(|| {
                anyhow::anyhow!(
                    "repository `{repository_name}` on {} has no remote URL, so there is nothing \
                     for the target to match a clone against",
                    source.label
                )
            }),
        ArchcarResponse::Error { message } => anyhow::bail!("{}: {message}", source.label),
        other => anyhow::bail!(
            "unexpected response listing repositories: {}",
            archductor_core::archcar::protocol::archcar_response_summary(&other)
        ),
    }
}

fn transfer_transcript(
    source: &TransferEndpoint,
    thread_id: i64,
) -> Result<(
    Vec<archductor_core::archcar::protocol::ArchcarChatTranscriptMessage>,
    String,
)> {
    match source
        .client
        .send(ArchcarRequest::GetChatTranscript { thread_id })?
    {
        ArchcarResponse::ChatTranscript {
            title, messages, ..
        } => Ok((messages, title)),
        ArchcarResponse::Error { message } => anyhow::bail!("{}: {message}", source.label),
        other => anyhow::bail!(
            "unexpected response reading the chat: {}",
            archductor_core::archcar::protocol::archcar_response_summary(&other)
        ),
    }
}

/// The workspace's live chats on the source, each with the session running it.
///
/// `GetChatSnapshot` is the only request that maps a chat to its session id,
/// which `KillSession` needs: the chat-thread id and the session id are
/// different keys (`KillSession`'s handler resolves its argument through
/// `get_process_record`, a session-process row, in
/// crates/core/src/archcar/server.rs). Provider events are the bulk of a
/// snapshot and nothing here reads them, so they are left behind.
fn source_chats(source: &TransferEndpoint, workspace: &str) -> Result<Vec<TransferChat>> {
    let threads = match source.client.send(ArchcarRequest::ListChatThreads {
        workspace: workspace.to_owned(),
    })? {
        ArchcarResponse::ChatThreads { threads, .. } => threads,
        ArchcarResponse::Error { message } => anyhow::bail!("{}: {message}", source.label),
        other => anyhow::bail!(
            "unexpected response listing chats: {}",
            archductor_core::archcar::protocol::archcar_response_summary(&other)
        ),
    };
    let mut chats = Vec::new();
    for thread in threads {
        if thread.archived_at.is_some() {
            continue;
        }
        let live_session = match source.client.send(ArchcarRequest::GetChatSnapshot {
            thread_id: thread.id,
            include_provider_events: Some(false),
        })? {
            ArchcarResponse::ChatSnapshot { snapshot } => snapshot
                .live_session
                .filter(|live| !archcar_status_is_terminal(&live.status, live.runtime_state))
                .map(|live| live.session_id),
            ArchcarResponse::Error { message } => {
                anyhow::bail!("{}: reading chat {}: {message}", source.label, thread.id)
            }
            other => anyhow::bail!(
                "unexpected response reading chat {}: {}",
                thread.id,
                archductor_core::archcar::protocol::archcar_response_summary(&other)
            ),
        };
        chats.push(TransferChat {
            thread_id: thread.id,
            provider: thread.provider,
            title: thread.title,
            updated_at: thread.updated_at,
            live_session,
        });
    }
    Ok(chats)
}

/// Step 1: get the source's agents out of the way, or refuse.
///
/// A live session is the whole reason this is not `remote import`: the agent is
/// still writing the worktree the next step pushes, so the target would resume
/// from a commit the source has already moved past. Refusing by default and
/// stopping only under `--force` is how `remote update` treats a mid-turn agent
/// too, and nothing has been pushed or changed when the refusal fires.
fn stop_source_sessions(
    source: &TransferEndpoint,
    workspace: &str,
    chats: &[TransferChat],
    force: bool,
) -> Result<()> {
    stop_source_sessions_with(&source.label, workspace, chats, force, &mut |request| {
        source.client.send(request)
    })
}

fn stop_source_sessions_with(
    source_label: &str,
    workspace: &str,
    chats: &[TransferChat],
    force: bool,
    send: &mut impl FnMut(ArchcarRequest) -> Result<ArchcarResponse>,
) -> Result<()> {
    let live: Vec<(&TransferChat, i64)> = chats
        .iter()
        .filter_map(|chat| chat.live_session.map(|session| (chat, session)))
        .collect();
    if live.is_empty() {
        return Ok(());
    }
    if !force {
        let named = live
            .iter()
            .map(|(chat, session)| {
                format!("session {session} ({}, \"{}\")", chat.provider, chat.title)
            })
            .collect::<Vec<_>>()
            .join(", ");
        anyhow::bail!(
            "`{workspace}` on {} still has {} running: {named}. Nothing has been pushed and \
             nothing has changed. Let it finish, or retry with `--force` to stop it — its turn \
             is lost either way",
            source_label,
            if live.len() == 1 {
                "a session".to_owned()
            } else {
                format!("{} sessions", live.len())
            }
        );
    }
    for (chat, session) in &live {
        println!(
            "stopping session {session} ({}) on {}",
            chat.provider, source_label
        );
        match send(ArchcarRequest::KillSession {
            session_id: *session,
        })? {
            ArchcarResponse::Error { message } => {
                anyhow::bail!("could not stop session {session} on {source_label}: {message}")
            }
            ArchcarResponse::SessionKilled {
                session_id,
                survivors,
                ..
            } if session_id == *session => {
                if !survivors.is_empty() {
                    let pids = survivors
                        .iter()
                        .map(u32::to_string)
                        .collect::<Vec<_>>()
                        .join(", ");
                    anyhow::bail!(
                        "session {session} on {source_label} still has running processes: {pids}; nothing has been pushed"
                    );
                }
            }
            _ => {
                anyhow::bail!(
                    "{source_label} did not confirm session {session} stopped; update the source daemon and retry; nothing has been pushed"
                );
            }
        }
    }
    Ok(())
}

/// Everything the target needs to recreate the workspace.
struct TargetWorkspaceSpec<'a> {
    repository_url: String,
    branch: String,
    source_branch: String,
    source_commit: Option<String>,
    base_ref: String,
    name: String,
    transcript: &'a [archductor_core::archcar::protocol::ArchcarChatTranscriptMessage],
    chat_title: Option<String>,
    provider: Option<String>,
    clone_into: Option<String>,
}

/// Step 3: the workspace on the target, created or adopted.
///
/// `ImportWorkspaceFromRemote` needed no protocol change to address a second
/// daemon: its handler (`import_workspace_from_remote`, crates/core/src/archcar
/// /server.rs) opens the *serving* daemon's own store from its `ServerState`,
/// so which daemon receives the request is which daemon gets the workspace.
/// `remote import` only ever reached the local one because it hardcodes
/// `ArchcarClient::local`, not because the request says so.
///
/// Adoption is what makes a retry safe. A workspace already on the target whose
/// branch matches the branch being moved is taken to be this transfer's own
/// earlier attempt, and is reused instead of imported again — matching on the
/// branch rather than the name because the branch *is* the work being moved,
/// and two worktrees on one branch is the divergence this command exists to
/// prevent. The name is a fallback, for a first attempt whose workspace the
/// target had to rename to avoid a collision.
fn create_on_target(
    target: &TransferEndpoint,
    spec: TargetWorkspaceSpec<'_>,
) -> Result<(String, Option<i64>)> {
    // At most one pass restores: a workspace coming back to a daemon it was
    // transferred off is still there, archived, holding this branch. Restoring
    // it and re-checking is the round trip; the checks below then adopt it (or
    // refuse, if that copy has commits of its own).
    let mut restored = false;
    loop {
        match existing_target_workspace(
            target,
            &spec.repository_url,
            &spec.branch,
            &spec.name,
            spec.source_commit.as_deref(),
        )? {
            TargetWorkspaceMatch::Retired { name, branch } if !restored => {
                println!(
                    "`{name}` on {} is archived on branch {branch} — this workspace is coming back; \
                     restoring it",
                    target.label
                );
                if let ArchcarResponse::Error { message } = target.client.send(
                    ArchcarRequest::RestoreWorkspace {
                        workspace: name.clone(),
                    },
                )? {
                    anyhow::bail!(
                        "restoring `{name}` on {} failed: {message}. Nothing else has been changed \
                         there; restore or delete it on that machine and re-run the transfer",
                        target.label
                    );
                }
                restored = true;
                continue;
            }
            TargetWorkspaceMatch::Adopt(existing) => {
                println!(
                    "`{}` is already on {} (branch {}); keeping it rather than importing a second copy",
                    existing.name, target.label, existing.branch
                );
                // This leg's chat is the one seeded with *this* transcript —
                // identified by content, not by whether this pass restored, so
                // a return trip interrupted after the restore still finds (or
                // seeds) the current conversation on retry. A chat from an
                // earlier leg cannot match: the source's transcript has grown
                // since by at least the handover it received. Any other chat
                // is stale: adopting it would drop what was said since, and
                // its old handover would read as this leg's delivery.
                let thread = match (&spec.provider, spec.transcript.is_empty()) {
                    (None, _) => target_thread_for(target, &existing.name)?,
                    (Some(_), true) if !restored => target_thread_for(target, &existing.name)?,
                    (Some(_), true) => Some(reseed_workspace(target, &existing.name, &spec, true)?),
                    (Some(_), false) => match thread_carrying(target, &existing.name, spec.transcript)? {
                        Some(id) => Some(id),
                        None => Some(reseed_workspace(target, &existing.name, &spec, restored)?),
                    },
                };
                return Ok((existing.name, thread));
            }
            TargetWorkspaceMatch::Diverged { name, branch, head } if restored => anyhow::bail!(
                "restored `{name}` on {} to take this workspace back, but it is at {} on branch \
                 {branch}, not the {} this transfer pushed — the work moved on after it left, and \
                 there is no fast-forward step yet. `{name}` is active there again; pull \
                 {branch} into it on that machine and re-run the transfer",
                target.label,
                head.as_deref().unwrap_or("an unknown commit"),
                spec.source_commit.as_deref().unwrap_or("commit"),
            ),
            TargetWorkspaceMatch::Diverged { name, branch, head } => anyhow::bail!(
                "`{name}` on {} is on branch {branch} but at {}, not the {} this transfer pushed — \
                 that daemon's copy of this branch has its own commits. Importing a second workspace \
                 onto one branch is what this command exists to prevent, and re-seeding its chat \
                 would start that work twice, so nothing has been changed. If the transfer already \
                 completed there is nothing to re-run; otherwise move or rename `{name}` on {} and \
                 retry",
                target.label,
                head.as_deref().unwrap_or("an unknown commit"),
                spec.source_commit.as_deref().unwrap_or("commit"),
                target.label
            ),
            TargetWorkspaceMatch::Retired { name, branch } => anyhow::bail!(
                "`{name}` on {} is archived but still holds branch {branch}, the branch this \
                 transfer moves. It cannot be resumed while archived, and importing alongside it \
                 would put a second worktree on a `-v2` branch with another agent replaying this \
                 conversation — so nothing has been changed. Restore it there \
                 (`archductor workspace restore {name}`) to continue the transfer into it, or \
                 delete it if it is finished with",
                target.label
            ),
            TargetWorkspaceMatch::NameTaken { name, used_by } => anyhow::bail!(
                "{} already uses the workspace name `{name}` for {used_by}, and it keeps those \
                 names unique — so importing would quietly rename this transfer's workspace *and* \
                 its branch to `-v2` forms, leaving something a retry could no longer recognise. \
                 Nothing has been changed. Give it a free name with `--name <name>` (and \
                 `--branch <branch>` if that collides too), or clear the one on {} first",
                target.label,
                target.label
            ),
            TargetWorkspaceMatch::Absent => break,
        }
    }

    if let Some(dest) = spec.clone_into {
        // Through the target daemon, so the clone is registered as one of its
        // repositories in the same step.
        println!(
            "cloning {} into {dest} on {}",
            spec.repository_url, target.label
        );
        match target.client.send(ArchcarRequest::CloneRepository {
            url: spec.repository_url.clone(),
            dest,
            name: None,
        })? {
            ArchcarResponse::Error { message } => {
                anyhow::bail!("clone on {} failed: {message}", target.label)
            }
            response => print_archcar_response(response),
        }
    }

    // Resolved *after* the clone, not before: `--clone-into` registers the
    // repository, so a reading from before it ran reports "no repository here"
    // for every first-time transfer. Deciding the check below on that stale
    // answer rejected the branch rename the daemon does for an ordinary
    // name collision in some *other* repository — after creating the workspace,
    // with the source already stopped and its branch pushed.
    //
    // Both ways round it is now right. If the repository was absent until the
    // clone, the clone's repository has no workspaces at all, so nothing there
    // can be on our branch and a rename can only be a collision elsewhere. If
    // it was already present, the lookup above scoped itself to it properly.
    let import_guarded_by_branch_rename =
        target_repository_name(target, &spec.repository_url)?.is_none();
    // The daemon renames a branch it already has, and that rename is the one
    // signal that catches a collision no lookup could see.
    let requested_branch = spec.branch.clone();
    match target
        .client
        .send(ArchcarRequest::ImportWorkspaceFromRemote {
            repository_url: spec.repository_url,
            branch: spec.branch,
            source_branch: Some(spec.source_branch),
            source_commit: spec.source_commit,
            base_ref: Some(spec.base_ref),
            name: Some(spec.name),
            transcript: spec.transcript.to_vec(),
            chat_title: spec.chat_title,
            provider: spec.provider,
        })? {
        ArchcarResponse::WorkspaceImported {
            workspace,
            branch,
            thread_id,
            copied_messages,
            ..
        } => {
            // The daemon suffixes a branch name it already has anywhere on the
            // machine, so a rename on its own is not evidence of trouble — the
            // collision is usually with an unrelated repository, which is
            // harmless. It only matters when the lookup above could not resolve
            // this repository on the target and so never got to check our own
            // branch: then a rename is the only sign that something here is
            // already on it, and continuing would leave two worktrees on one
            // branch with two agents replaying one conversation. The daemon
            // cannot tell us until the workspace exists, so say so plainly
            // rather than resuming into it or archiving the source.
            anyhow::ensure!(
                branch == requested_branch || !import_guarded_by_branch_rename,
                "{} already has branch {requested_branch}, so it created `{workspace}` on \
                 {branch} instead. That would be a second worktree on this branch with another \
                 agent replaying the same conversation, so the transfer stopped here: nothing \
                 was resumed and the source workspace was not archived. Remove `{workspace}` on \
                 {}, sort out what already holds {requested_branch} there, and re-run",
                target.label,
                target.label
            );
            println!(
                "created `{workspace}` on {} at branch {branch} ({copied_messages} message(s) \
                 carried over)",
                target.label
            );
            Ok((workspace, thread_id))
        }
        ArchcarResponse::Error { message } => {
            anyhow::bail!("{}: {message}", target.label)
        }
        other => anyhow::bail!(
            "unexpected response importing the workspace: {}",
            archductor_core::archcar::protocol::archcar_response_summary(&other)
        ),
    }
}

/// What the target already has for the branch being moved.
enum TargetWorkspaceMatch {
    /// Nothing of this transfer's there; import.
    Absent,
    /// This transfer's own earlier attempt, still at the commit it pushed.
    Adopt(Box<archductor_core::archcar::protocol::ArchcarWorkspaceSummary>),
    /// That daemon's copy of this branch has its own commits. Importing a
    /// second workspace onto one branch is the divergence this whole command
    /// exists to prevent, and re-seeding the chat would start that work twice.
    Diverged {
        name: String,
        branch: String,
        head: Option<String>,
    },
    /// The workspace name this transfer wants is already in use on that daemon.
    /// Names are unique machine-wide, and the daemon quietly versions both the
    /// name *and* the branch around a collision — leaving a workspace this
    /// command can no longer recognise by either, so a retry cannot find it.
    /// Refusing keeps the name the operator asked for meaningful; `--name` and
    /// `--branch` are how they choose another.
    NameTaken { name: String, used_by: String },
    /// Holding our branch, but archived. It cannot be adopted — resuming inside
    /// a workspace the target has retired is invisible on its board — and it
    /// must not be imported around either: the daemon suffixes a branch it
    /// already has, so that would quietly produce a second worktree on a `-v2`
    /// branch with a second agent replaying the same conversation.
    Retired { name: String, branch: String },
}

/// What the target already holds for this branch, and whether it is safe to
/// reuse.
///
/// A branch or workspace name is not an identity — two repositories routinely
/// share both — so candidates are first narrowed to the same repository,
/// resolved on the target by remote URL rather than by the source's name for
/// it (registration names are per-daemon). Archived ones are excluded:
/// resuming inside a workspace the target has retired would look like success
/// while being invisible on its board.
///
/// Then the commit decides, and it decides three ways rather than two. The
/// earlier version of this treated "not at our commit" as "not ours, import
/// it", which is how a *completed* transfer whose target had since made its own
/// commits got a second workspace imported onto the same branch and its chat
/// seeded a second time. Within one repository a branch name *is* the branch,
/// so a workspace sitting on it is either this transfer's own attempt (same
/// commit, safe to adopt and resume) or work that has moved on (refuse).
fn existing_target_workspace(
    target: &TransferEndpoint,
    repository_url: &str,
    branch: &str,
    name: &str,
    source_commit: Option<&str>,
) -> Result<TargetWorkspaceMatch> {
    let workspaces = match target.client.send(ArchcarRequest::ListWorkspaces)? {
        ArchcarResponse::Workspaces { workspaces } => workspaces,
        ArchcarResponse::Error { message } => anyhow::bail!("{}: {message}", target.label),
        other => anyhow::bail!(
            "unexpected response listing the target's workspaces: {}",
            archductor_core::archcar::protocol::archcar_response_summary(&other)
        ),
    };
    let repository = target_repository_name(target, repository_url)?;
    // Everything in this repository, archived included. Archived rows are not
    // adoptable, but they still *hold their branch*, so they have to be seen
    // here or the import below collides with one and suffixes its way into a
    // duplicate.
    let in_repository: Vec<&archductor_core::archcar::protocol::ArchcarWorkspaceSummary> =
        workspaces
            .iter()
            .filter(|candidate| match &repository {
                Some(repository) => &candidate.repository_name == repository,
                // The target has no repository at this URL as far as this
                // lookup can tell; the daemon's own matcher is more forgiving,
                // so the post-import check covers what is missed here.
                None => false,
            })
            .collect();

    let on_branch = in_repository
        .iter()
        .find(|candidate| candidate.branch == branch)
        .copied();
    if let Some(matched) = on_branch {
        if matched.status == "archived" {
            return Ok(TargetWorkspaceMatch::Retired {
                name: matched.name.clone(),
                branch: matched.branch.clone(),
            });
        }
    }

    // Without a pushed sha there is nothing to compare, so a branch match is
    // taken at face value. Re-seeding is still blocked downstream: the handover
    // only happens for a chat that has not already had one delivered.
    let Some(expected) = source_commit else {
        return Ok(match on_branch {
            Some(matched) => TargetWorkspaceMatch::Adopt(Box::new(matched.clone())),
            None => TargetWorkspaceMatch::Absent,
        });
    };

    // Our own earlier attempt, found by *what it is* rather than what it is
    // called: in this repository, at the commit this transfer pushed. Checked
    // before the branch, because a first attempt the daemon versioned around a
    // name collision sits on neither the branch nor the name we would look
    // for, and this is the only thing that still recognises it.
    for candidate in &in_repository {
        if candidate.status == "archived" {
            continue;
        }
        if workspace_head_commit(target, &candidate.name)?
            .as_deref()
            .is_some_and(|head| commits_match(head, expected))
        {
            return Ok(TargetWorkspaceMatch::Adopt(Box::new((*candidate).clone())));
        }
    }

    if let Some(matched) = on_branch {
        let head = workspace_head_commit(target, &matched.name)?;
        return Ok(
            if head
                .as_deref()
                .is_some_and(|head| commits_match(head, expected))
            {
                TargetWorkspaceMatch::Adopt(Box::new(matched.clone()))
            } else {
                TargetWorkspaceMatch::Diverged {
                    name: matched.name.clone(),
                    branch: matched.branch.clone(),
                    head,
                }
            },
        );
    }

    // Nothing of ours is there. Before importing, refuse a name already in use
    // anywhere on that daemon: names are unique machine-wide, and the daemon
    // versions the name and the branch together, leaving a workspace neither
    // this lookup nor a later retry could recognise by either.
    if let Some(taken) = workspaces
        .iter()
        .find(|candidate| candidate.name == name)
        .or_else(|| {
            // A branch is unique per repository, so only this repository's own
            // copy of it can force a rename.
            in_repository
                .iter()
                .find(|candidate| candidate.branch == branch)
                .copied()
        })
    {
        return Ok(TargetWorkspaceMatch::NameTaken {
            name: name.to_owned(),
            used_by: format!(
                "`{}` ({}, branch {})",
                taken.name, taken.repository_name, taken.branch
            ),
        });
    }
    Ok(TargetWorkspaceMatch::Absent)
}

/// What the target calls the repository at `repository_url`.
///
/// Registration names are per-daemon — one clone can be `app` here and
/// `my-app` there — so the source's name cannot filter the target's workspaces.
/// Matched on the remote URL instead: exactly, then by its `owner/repo` tail,
/// which is how the same repository appears across the `git@host:`,
/// `https://host/` and `ssh://host:22/` forms two machines use.
fn target_repository_name(
    target: &TransferEndpoint,
    repository_url: &str,
) -> Result<Option<String>> {
    let repositories = match target.client.send(ArchcarRequest::ListRepositories)? {
        ArchcarResponse::Repositories { repositories, .. } => repositories,
        ArchcarResponse::Error { message } => anyhow::bail!("{}: {message}", target.label),
        other => anyhow::bail!(
            "unexpected response listing the target's repositories: {}",
            archductor_core::archcar::protocol::archcar_response_summary(&other)
        ),
    };
    let wanted = repository_url_tail(repository_url);
    Ok(repositories
        .iter()
        .find(|repo| repo.remote_url.as_deref() == Some(repository_url))
        .or_else(|| {
            repositories.iter().find(|repo| {
                !wanted.is_empty()
                    && repo
                        .remote_url
                        .as_deref()
                        .map(repository_url_tail)
                        .as_deref()
                        == Some(wanted.as_str())
            })
        })
        .map(|repo| repo.name.clone()))
}

/// The `owner/repo` tail of a git remote URL, lowercased and without `.git`.
fn repository_url_tail(url: &str) -> String {
    let trimmed = url.trim().trim_end_matches('/');
    let trimmed = trimmed.strip_suffix(".git").unwrap_or(trimmed);
    let path = trimmed
        .split_once("://")
        .map(|(_, rest)| rest)
        .unwrap_or(trimmed);
    // `git@host:owner/repo` and `host:22/owner/repo` both reduce to the tail.
    let path = path.split_once(':').map(|(_, rest)| rest).unwrap_or(path);
    let segments: Vec<&str> = path.split('/').filter(|part| !part.is_empty()).collect();
    segments[segments.len().saturating_sub(2)..]
        .join("/")
        .to_ascii_lowercase()
}

/// Two abbreviated shas naming one commit. Both ends report through
/// `GetRecentCommits`, which abbreviates, so neither width is fixed.
fn commits_match(left: &str, right: &str) -> bool {
    let left = left.trim().to_ascii_lowercase();
    let right = right.trim().to_ascii_lowercase();
    let shared = left.len().min(right.len());
    shared >= 7
        && left.bytes().all(|byte| byte.is_ascii_hexdigit())
        && right.bytes().all(|byte| byte.is_ascii_hexdigit())
        && left[..shared] == right[..shared]
}

fn workspace_head_commit(endpoint: &TransferEndpoint, workspace: &str) -> Result<Option<String>> {
    Ok(
        match endpoint.client.send(ArchcarRequest::GetRecentCommits {
            workspace: workspace.to_owned(),
            limit: Some(1),
        })? {
            ArchcarResponse::RecentCommits { log, .. } => {
                log.split_whitespace().next().map(str::to_owned)
            }
            _ => None,
        },
    )
}

/// Open a chat on the target for a conversation the import did not seed.
///
/// Only reached for a source chat with an empty transcript: there is nothing to
/// carry, so the thread is created under the same provider and title and the
/// continuation prompt goes into it.
fn create_target_thread(
    target: &TransferEndpoint,
    workspace: &str,
    provider: &str,
    title: &str,
) -> Result<i64> {
    match target.client.send(ArchcarRequest::CreateChatThread {
        workspace: workspace.to_owned(),
        provider: provider.to_owned(),
        title: title.to_owned(),
    })? {
        ArchcarResponse::ChatThreadCreated { thread } => Ok(thread.id),
        ArchcarResponse::Error { message } => anyhow::bail!(
            "could not open a chat for `{workspace}` on {}: {message}",
            target.label
        ),
        other => anyhow::bail!(
            "unexpected response opening a chat on the target: {}",
            archductor_core::archcar::protocol::archcar_response_summary(&other)
        ),
    }
}

/// The live chat in `workspace` whose seeded rows are exactly `transcript`.
fn thread_carrying(
    target: &TransferEndpoint,
    workspace: &str,
    transcript: &[archductor_core::archcar::protocol::ArchcarChatTranscriptMessage],
) -> Result<Option<i64>> {
    let threads = match target.client.send(ArchcarRequest::ListChatThreads {
        workspace: workspace.to_owned(),
    })? {
        ArchcarResponse::ChatThreads { threads, .. } => threads,
        ArchcarResponse::Error { message } => anyhow::bail!("{}: {message}", target.label),
        _ => return Ok(None),
    };
    for thread in threads.iter().filter(|thread| thread.archived_at.is_none()) {
        if let ArchcarResponse::ChatSnapshot { snapshot } =
            target.client.send(ArchcarRequest::GetChatSnapshot {
                thread_id: thread.id,
                include_provider_events: Some(false),
            })?
        {
            let seeded = snapshot
                .messages
                .iter()
                .filter(|message| {
                    message.source == archductor_core::workspace::FORKED_MESSAGE_SOURCE
                })
                .map(|message| (message.role.as_str(), message.content.as_str()));
            if seeded.eq(transcript
                .iter()
                .map(|message| (message.role.as_str(), message.content.as_str())))
            {
                return Ok(Some(thread.id));
            }
        }
    }
    Ok(None)
}

/// Seed the moving conversation into a fresh chat, first closing the
/// workspace's other chats when it was just restored (they are the
/// conversation as it left). Closing is reversible.
fn reseed_workspace(
    target: &TransferEndpoint,
    workspace: &str,
    spec: &TargetWorkspaceSpec<'_>,
    close_stale: bool,
) -> Result<i64> {
    if !close_stale {
        return seed_chat(target, workspace, spec);
    }
    if let ArchcarResponse::ChatThreads { threads, .. } =
        target.client.send(ArchcarRequest::ListChatThreads {
            workspace: workspace.to_owned(),
        })?
    {
        for thread in threads.iter().filter(|thread| thread.archived_at.is_none()) {
            if let ArchcarResponse::Error { message } =
                target.client.send(ArchcarRequest::CloseChatThread {
                    thread_id: thread.id,
                })?
            {
                anyhow::bail!(
                    "closing a stale chat in `{workspace}` on {} failed: {message}",
                    target.label
                );
            }
        }
    }
    seed_chat(target, workspace, spec)
}

fn seed_chat(
    target: &TransferEndpoint,
    workspace: &str,
    spec: &TargetWorkspaceSpec<'_>,
) -> Result<i64> {
    match target.client.send(ArchcarRequest::SeedChatThread {
        workspace: workspace.to_owned(),
        transcript: spec.transcript.to_vec(),
        chat_title: spec.chat_title.clone(),
        provider: spec.provider.clone(),
    })? {
        ArchcarResponse::ChatThreadCreated { thread } => {
            println!(
                "carried the current conversation into a new chat in `{workspace}` on {}",
                target.label
            );
            Ok(thread.id)
        }
        ArchcarResponse::Error { message } if message.contains("unknown variant") => anyhow::bail!(
            "{} is too old to take a conversation into a workspace it already has; update it \
             (`archductor remote update`) and re-run the transfer",
            target.label
        ),
        ArchcarResponse::Error { message } => anyhow::bail!("{}: {message}", target.label),
        other => anyhow::bail!(
            "unexpected response seeding the chat on {}: {}",
            target.label,
            archductor_core::archcar::protocol::archcar_response_summary(&other)
        ),
    }
}

/// The chat in an adopted workspace that actually holds the transferred
/// conversation.
///
/// "Newest thread" was not good enough. Adoption proves the *workspace* is this
/// transfer's (same repository, same branch, same commit) but says nothing
/// about which chat in it is the imported one — and an operator who opened
/// their own chat there after an interrupted transfer would have the handover
/// delivered into that instead. So the imported chat is identified rather than
/// guessed, in order of how strong the evidence is:
///
/// 1. A chat this transfer has already handed over (a delivered, non-seeded
///    transfer preamble). A retry then leaves exactly that one alone.
/// 2. A chat carrying seeded history, which is what an import writes.
/// 3. Failing both, the most recently touched one — a workspace adopted before
///    its chat was ever seeded has nothing better to offer, and the caller
///    refuses rather than guessing when a conversation was supposed to be here.
fn target_thread_for(target: &TransferEndpoint, workspace: &str) -> Result<Option<i64>> {
    let threads = match target.client.send(ArchcarRequest::ListChatThreads {
        workspace: workspace.to_owned(),
    })? {
        ArchcarResponse::ChatThreads { threads, .. } => threads,
        ArchcarResponse::Error { message } => anyhow::bail!("{}: {message}", target.label),
        other => anyhow::bail!(
            "unexpected response listing the target's chats: {}",
            archductor_core::archcar::protocol::archcar_response_summary(&other)
        ),
    };
    let mut live: Vec<_> = threads
        .into_iter()
        .filter(|thread| thread.archived_at.is_none())
        .collect();
    live.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));

    let mut seeded = None;
    for thread in &live {
        match target.client.send(ArchcarRequest::GetChatSnapshot {
            thread_id: thread.id,
            include_provider_events: Some(false),
        })? {
            ArchcarResponse::ChatSnapshot { snapshot } => {
                if snapshot.messages.iter().any(|message| {
                    message.role == "user"
                        && message.source != archductor_core::workspace::FORKED_MESSAGE_SOURCE
                        && message.content.starts_with(TRANSFER_PREAMBLE_PREFIX)
                }) {
                    return Ok(Some(thread.id));
                }
                if seeded.is_none()
                    && snapshot.messages.iter().any(|message| {
                        message.source == archductor_core::workspace::FORKED_MESSAGE_SOURCE
                    })
                {
                    seeded = Some(thread.id);
                }
            }
            // A chat that cannot be read is not evidence either way.
            _ => continue,
        }
    }
    Ok(seeded.or_else(|| live.first().map(|thread| thread.id)))
}

/// Opens the message a transfer hands its resumed session, and so doubles as
/// the marker that a chat has already been handed over. Both the builder below
/// and `target_already_resumed` key off it, so they cannot drift apart.
const TRANSFER_PREAMBLE_PREFIX: &str = "This conversation moved from daemon ";

/// Whether a transfer message was *delivered to a session on this daemon* for
/// this chat.
///
/// One predicate, asked twice: before resuming (has an earlier attempt already
/// handed over?) and after queueing (did the provider actually take it?). Two
/// things make it the right question, and the obvious alternatives are both
/// wrong:
///
/// - **Not queue emptiness.** `claim_next_queued_chat_input` is a
///   `DELETE ... RETURNING`, so the row leaves the queue *before* the session
///   writes the line, and a failed write puts it back via
///   `requeue_claimed_chat_input_front`. An empty queue therefore means
///   "claimed", not "delivered", and archiving the source on it can retire work
///   the target never received. The message row is the real signal: the session
///   appends it only once the write succeeded (crates/core/src/archcar/
///   session.rs, "Recorded once the line is written, not before").
/// - **Not any preamble-shaped message.** `seed_imported_chat` copies a carried
///   transcript verbatim, so a workspace moved A→B arrives at C with B's
///   preamble already in its seeded history. Seeded rows carry
///   `FORKED_MESSAGE_SOURCE`, so excluding them is what keeps the second hop of
///   a chain from being skipped as "already resumed" — which would archive B
///   having never started a session on C.
fn transfer_message_delivered(target: &TransferEndpoint, thread_id: i64) -> Result<bool> {
    match target.client.send(ArchcarRequest::GetChatSnapshot {
        thread_id,
        include_provider_events: Some(false),
    })? {
        ArchcarResponse::ChatSnapshot { snapshot } => Ok(snapshot.messages.iter().any(|message| {
            message.role == "user"
                && message.source != archductor_core::workspace::FORKED_MESSAGE_SOURCE
                && message.content.starts_with(TRANSFER_PREAMBLE_PREFIX)
        })),
        ArchcarResponse::Error { message } => anyhow::bail!("{}: {message}", target.label),
        other => anyhow::bail!(
            "unexpected response reading the target's chat: {}",
            archductor_core::archcar::protocol::archcar_response_summary(&other)
        ),
    }
}

/// Whether the target's chat still has a session that could take a message.
enum TargetSessionLiveness {
    Live,
    /// Registered and finished: failed its handshake, exited, or was killed.
    Gone,
    /// No session registered for this chat right now.
    Unknown,
}

fn target_session_liveness(
    target: &TransferEndpoint,
    thread_id: i64,
) -> Result<TargetSessionLiveness> {
    match target.client.send(ArchcarRequest::GetChatSnapshot {
        thread_id,
        include_provider_events: Some(false),
    })? {
        ArchcarResponse::ChatSnapshot { snapshot } => Ok(match snapshot.live_session {
            Some(live) if archcar_status_is_terminal(&live.status, live.runtime_state) => {
                TargetSessionLiveness::Gone
            }
            Some(_) => TargetSessionLiveness::Live,
            None => TargetSessionLiveness::Unknown,
        }),
        ArchcarResponse::Error { message } => anyhow::bail!("{}: {message}", target.label),
        other => anyhow::bail!(
            "unexpected response reading the target's session: {}",
            archductor_core::archcar::protocol::archcar_response_summary(&other)
        ),
    }
}

/// The one message the resumed session is handed.
///
/// The transcript itself is already seeded on the target and replayed to the
/// agent on its first turn, so this only has to say what moved and what to do
/// next. Which of the two forms it takes is decided by the transcript's last
/// message, not by whether the agent happened to be mid-turn: a transcript
/// ending on the user has a pending ask, which is replayed verbatim under the
/// preamble, and one ending on the agent (or an empty one) has nothing to
/// replay and gets a fixed continuation prompt instead. Keying off the role
/// keeps it deterministic — the same transcript always produces the same
/// message, whatever stopped the source.
fn transfer_resume_message(
    transcript: &[archductor_core::archcar::protocol::ArchcarChatTranscriptMessage],
    from_label: &str,
    to_label: &str,
    commit: Option<&str>,
) -> String {
    let branch_state = match commit {
        Some(sha) if !sha.trim().is_empty() => {
            format!("the branch is at {}", &sha[..sha.len().min(12)])
        }
        _ => "the branch has been pushed".to_owned(),
    };
    let preamble = format!("{TRANSFER_PREAMBLE_PREFIX}{from_label} to {to_label}; {branch_state}.");
    match transcript.last() {
        Some(last) if last.role == "user" => format!(
            "{preamble} Continue from where the transcript leaves off — do not redo completed \
             work.\n\n{}",
            last.content.trim()
        ),
        _ => format!(
            "{preamble} Pick up where you left off and continue the work — do not redo anything \
             already done."
        ),
    }
}

const TRANSFER_DELIVERY_TIMEOUT: Duration = Duration::from_secs(60);

/// Step 4: start a session on the target and hand it the conversation.
///
/// Session first, then the message, which is the order the desktop and the
/// background-task path already use: the queue drains into a session that is
/// coming up. The message is queued rather than sent straight at the session so
/// a target still finishing its handshake does not drop it, and `verbatim`
/// because the preamble is operator text that must reach the agent as written.
///
/// Returns only once the queue has drained, i.e. the message actually reached
/// the provider. Step 5 depends on that: a target that never took the message
/// must not cost the operator the source workspace.
fn resume_on_target(
    target: &TransferEndpoint,
    from_label: &str,
    workspace: &str,
    thread_id: i64,
    provider: &str,
    transcript: &[archductor_core::archcar::protocol::ArchcarChatTranscriptMessage],
    commit: Option<&str>,
) -> Result<()> {
    if transfer_message_delivered(target, thread_id)? {
        println!(
            "`{workspace}` on {} was already handed the conversation; leaving its session alone",
            target.label
        );
        return Ok(());
    }
    let kind = SessionKind::new(provider);
    anyhow::ensure!(
        !kind.is_shell(),
        "the chat moved with `{workspace}` runs under `{provider}`, which has no turns to resume; \
         the workspace is on {} and its branch is pushed, but start a session there yourself",
        target.label
    );
    println!(
        "starting a {provider} session for `{workspace}` on {}",
        target.label
    );
    match target
        .client
        .send(ArchcarRequest::EnsureChatThreadSession {
            workspace: workspace.to_owned(),
            thread_id,
            kind,
            harness: None,
        })? {
        // Queued is as good as spawned here: the daemon owns the spawn, and the
        // queued message below only drains once a session is actually up.
        ArchcarResponse::SessionSpawned { .. } | ArchcarResponse::SessionSpawnQueued { .. } => {}
        ArchcarResponse::Error { message } => anyhow::bail!(
            "could not start a session for `{workspace}` on {}: {message}",
            target.label
        ),
        other => anyhow::bail!(
            "unexpected response starting the session: {}",
            archductor_core::archcar::protocol::archcar_response_summary(&other)
        ),
    }

    let message = transfer_resume_message(transcript, from_label, &target.label, commit);
    match target.client.send(ArchcarRequest::QueueChatInput {
        thread_id,
        input: message.clone(),
        visible_input: Some(message),
        kind: ArchcarInputKind::User,
        session_kind: kind,
        verbatim: true,
    })? {
        ArchcarResponse::QueuedChatInput { .. } => {}
        ArchcarResponse::Error { message } => anyhow::bail!(
            "started a session for `{workspace}` on {} but could not hand it the conversation: \
             {message}",
            target.label
        ),
        other => anyhow::bail!(
            "unexpected response handing over the conversation: {}",
            archductor_core::archcar::protocol::archcar_response_summary(&other)
        ),
    }

    // Wait for the message row, and give up early when the session that was
    // supposed to take it has died — a provider that fails its handshake would
    // otherwise cost the operator the full timeout for an answer already known.
    let deadline = Instant::now() + TRANSFER_DELIVERY_TIMEOUT;
    let mut session_seen_live = false;
    while !transfer_message_delivered(target, thread_id)? {
        match target_session_liveness(target, thread_id)? {
            TargetSessionLiveness::Live => session_seen_live = true,
            TargetSessionLiveness::Gone => anyhow::bail!(
                "the session started for `{workspace}` on {} stopped before taking the \
                 conversation, so it was never delivered; `{workspace}` on the source has been \
                 left alone — fix the agent there and re-run",
                target.label
            ),
            // Not registered yet. Only "gone" once it has been seen running,
            // because a spawn still in flight looks the same from here.
            TargetSessionLiveness::Unknown if session_seen_live => anyhow::bail!(
                "the session started for `{workspace}` on {} disappeared before taking the \
                 conversation, so it was never delivered; `{workspace}` on the source has been \
                 left alone — fix the agent there and re-run",
                target.label
            ),
            TargetSessionLiveness::Unknown => {}
        }
        anyhow::ensure!(
            Instant::now() < deadline,
            "the conversation was queued for `{workspace}` on {} but no session there had taken \
             it within {}s; the source workspace has been left alone",
            target.label,
            TRANSFER_DELIVERY_TIMEOUT.as_secs()
        );
        thread::sleep(Duration::from_millis(100));
    }
    println!("handed the conversation to the session on {}", target.label);
    Ok(())
}

/// Step 5: retire the source workspace.
///
/// Archive, never delete: the worktree stays on disk and
/// `archductor workspace restore` brings the workspace back, because the one
/// irreversible mistake this command could make is throwing away work the
/// target did not actually take.
fn archive_source_workspace(source: &TransferEndpoint, workspace: &str) -> Result<()> {
    match source.client.send(ArchcarRequest::ArchiveWorkspace {
        workspace: workspace.to_owned(),
        remove_worktree: false,
    })? {
        ArchcarResponse::WorkspaceUpdated { .. } => {
            println!(
                "archived `{workspace}` on {} (its worktree is still there; \
                 `archductor workspace restore {workspace}` undoes this)",
                source.label
            );
            Ok(())
        }
        ArchcarResponse::Error { message } => anyhow::bail!(
            "`{workspace}` is live on {} but could not be archived on {}: {message}",
            source.label,
            source.label
        ),
        other => anyhow::bail!(
            "unexpected response archiving the source workspace: {}",
            archductor_core::archcar::protocol::archcar_response_summary(&other)
        ),
    }
}

fn print_update_status(status: &archductor_core::self_update::UpdateStatus) {
    println!(
        "version v{} ({} install, {})",
        status.current_version,
        status.channel.label(),
        status.binary_path
    );
    match (&status.latest_version, status.update_available) {
        (Some(latest), true) => println!("latest  v{latest} — update available"),
        (Some(latest), false) => println!("latest  v{latest} — up to date"),
        (None, _) => println!("latest  unknown (the daemon has not checked yet)"),
    }
    if status.restart_pending {
        println!(
            "pending v{} is on disk; applying restarts onto it",
            status.on_disk_version.as_deref().unwrap_or("?")
        );
    }
    if !status.can_self_update && !status.restart_pending {
        if let Some(guidance) = &status.guidance {
            println!("how     {guidance}");
        }
    }
    println!("auto    {}", if status.auto_update { "on" } else { "off" });
}

/// Update one daemon and wait for it to come back on the new version.
///
/// A daemon that cannot update itself is reported with its channel's upgrade
/// command, not treated as a failure; one that does not come back is.
fn update_daemon(
    client: &archductor_core::archcar::client::ArchcarClient,
    label: &str,
    check: bool,
    version: Option<String>,
    force: bool,
) -> Result<()> {
    // A daemon from before remote updates cannot parse the request and closes
    // the connection without a word; say that rather than "empty response".
    let response = client
        .send(ArchcarRequest::GetUpdateStatus)
        .map_err(|err| {
            if format!("{err:#}").contains("empty response") {
                anyhow::anyhow!(
                    "{label} predates remote updates: install the new release on it by hand \
                 once and restart its service; `archductor remote update` handles it after that"
                )
            } else {
                err.context(format!("{label} did not answer"))
            }
        })?;
    let status = match response {
        ArchcarResponse::UpdateStatus { status } => status,
        ArchcarResponse::Error { message } => anyhow::bail!("{label}: {message}"),
        other => anyhow::bail!(
            "{label} did not answer the update status request ({}); it predates remote \
             updates, so update it by hand once",
            archductor_core::archcar::protocol::archcar_response_summary(&other)
        ),
    };
    print_update_status(&status);
    if check {
        return Ok(());
    }
    if version.is_none() && !status.actionable() {
        if status.update_available {
            println!("{label}: not updated — see `how` above");
        } else {
            println!("{label}: nothing to do");
        }
        return Ok(());
    }
    let update = match client.send(ArchcarRequest::ApplyUpdate { version, force })? {
        ArchcarResponse::UpdateApplied { update } => update,
        ArchcarResponse::Error { message } => anyhow::bail!("{label}: {message}"),
        other => anyhow::bail!(
            "{label}: unexpected response applying the update: {}",
            archductor_core::archcar::protocol::archcar_response_summary(&other)
        ),
    };
    print_archcar_response(ArchcarResponse::UpdateApplied {
        update: update.clone(),
    });
    // The old process answers first and restarts a moment later, so wait for
    // that before trusting an answer to be the new one. Never spawn a daemon
    // while waiting: one started in a restart gap takes the socket and the
    // service manager's restart then fails against it.
    std::thread::sleep(std::time::Duration::from_secs(2));
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
    loop {
        if let Ok(ArchcarResponse::UpdateStatus { status }) =
            client.send_without_spawning(ArchcarRequest::GetUpdateStatus)
        {
            if status.current_version == update.to_version {
                println!("{label}: running v{}", status.current_version);
                return Ok(());
            }
        }
        if std::time::Instant::now() >= deadline {
            anyhow::bail!(
                "{label} did not come back on v{} within a minute; check its service \
                 (`archductor archcar service-status`) — the previous binaries are kept \
                 beside the new ones as *.previous",
                update.to_version
            );
        }
        std::thread::sleep(std::time::Duration::from_secs(1));
    }
}

/// `archductor remote update`: update saved daemons without switching to them.
fn run_remote_update(
    paths: &AppPaths,
    client: Option<&str>,
    all: bool,
    check: bool,
    version: Option<String>,
    force: bool,
) -> Result<()> {
    use archductor_core::archcar::client::ArchcarClient;
    let clients = remote::load_clients(paths)?;
    let is_local = |key: &str| matches!(key, "local" | "this-machine");
    let mut targets: Vec<(String, ArchcarClient)> = Vec::new();
    if all {
        targets.push(("this machine".to_owned(), ArchcarClient::local(paths)));
        for profile in &clients.clients {
            targets.push((
                profile.label.clone(),
                ArchcarClient::from_saved_client(profile)?,
            ));
        }
    } else {
        match client {
            Some(key) if is_local(key) => {
                targets.push(("this machine".to_owned(), ArchcarClient::local(paths)))
            }
            Some(key) => {
                let profile = clients
                    .find(key)
                    .ok_or_else(|| anyhow::anyhow!("no saved client named `{key}`"))?;
                targets.push((
                    profile.label.clone(),
                    ArchcarClient::from_saved_client(profile)?,
                ));
            }
            None => match clients.active() {
                Some(profile) => targets.push((
                    profile.label.clone(),
                    ArchcarClient::from_saved_client(profile)?,
                )),
                None => targets.push(("this machine".to_owned(), ArchcarClient::local(paths))),
            },
        }
    }

    let mut failures = Vec::new();
    for (label, client) in &targets {
        println!("== {label}");
        if let Err(err) = update_daemon(client, label, check, version.clone(), force) {
            eprintln!("{err:#}");
            failures.push(label.clone());
        }
    }
    anyhow::ensure!(
        failures.is_empty(),
        "update failed for {}",
        failures.join(", ")
    );
    Ok(())
}

/// Get a remote workspace's branch onto its git remote before importing it.
///
/// Commits uncommitted source changes first, so the transfer/import carries the
/// full working tree instead of asking the operator to handle the checkpoint.
fn publish_source_branch(
    source: &archductor_core::archcar::client::ArchcarClient,
    label: &str,
    workspace: &str,
    commit_message: &str,
) -> Result<Option<String>> {
    let visible_changes = match source.send(ArchcarRequest::GetWorkspaceChanges {
        workspace: workspace.to_owned(),
        scope: WorkspaceChangeScope::Uncommitted,
    })? {
        ArchcarResponse::WorkspaceChanges { files, .. } if !files.is_empty() => {
            println!("committing {} uncommitted file(s) on {label}", files.len());
            files.len()
        }
        ArchcarResponse::WorkspaceChanges { .. } => 0,
        ArchcarResponse::Error { message } => anyhow::bail!("{label}: {message}"),
        other => anyhow::bail!(
            "unexpected response reading changes: {}",
            archductor_core::archcar::protocol::archcar_response_summary(&other)
        ),
    };
    match source.send(ArchcarRequest::CommitWorkspaceChanges {
        workspace: workspace.to_owned(),
        message: commit_message.to_owned(),
        stage_all: true,
    })? {
        ArchcarResponse::WorkspaceCommitted { .. } => {}
        ArchcarResponse::Error { message }
            if visible_changes == 0 && message == "stage at least one file before committing" => {}
        ArchcarResponse::Error { message } => {
            anyhow::bail!("could not commit `{workspace}` on {label}: {message}")
        }
        other => anyhow::bail!(
            "unexpected response committing changes: {}",
            archductor_core::archcar::protocol::archcar_response_summary(&other)
        ),
    }
    println!("pushing {workspace}'s branch from {label}");
    if let ArchcarResponse::Error { message } = source.send(ArchcarRequest::PushBranch {
        workspace: workspace.to_owned(),
        force: false,
    })? {
        anyhow::bail!("could not push `{workspace}` on {label}: {message}");
    }
    // The commit just pushed, so this machine can check it lands on exactly
    // that — not a stale mirror or a different repository sharing the path.
    Ok(
        match source.send(ArchcarRequest::GetRecentCommits {
            workspace: workspace.to_owned(),
            limit: Some(1),
        })? {
            ArchcarResponse::RecentCommits { log, .. } => {
                log.split_whitespace().next().map(str::to_owned)
            }
            _ => None,
        },
    )
}

/// Headless server bootstrap: one command to go from a fresh box to a daemon
/// other machines can connect to. Ends with the daemon-environment check,
/// because a service that starts and then cannot find `gh` looks identical to a
/// working one until the first session fails.
fn run_service_setup(
    paths: &AppPaths,
    listen: Option<String>,
    no_service: bool,
    archcar_path: Option<String>,
) -> anyhow::Result<()> {
    let outcome = run_first_run_setup(paths, listen, no_service, archcar_path)?;

    println!();
    match service::doctor(paths) {
        Ok(report) => {
            for row in report
                .rows
                .iter()
                .filter(|row| row.required && !row.found())
            {
                println!("MISSING  {} — {}", row.command, row.detail);
            }
            println!("{}", report.feedback);
            println!("Full detail: archductor service doctor");
        }
        Err(err) => eprintln!("could not check the daemon environment: {err:#}"),
    }

    println!();
    print_remote_access_hint(paths, outcome.address, &outcome.token, outcome.daemon);
    if outcome.daemon.worth_connecting_to() {
        println!();
        println!("On each client machine:");
        println!(
            "  archductor remote connect <this-host>:{} --token {token}",
            outcome.address.port(),
            token = outcome.token
        );
    }
    // Setup that could not start the daemon has not set the machine up. Saying
    // so in the exit status is the only part a provisioning script can read.
    if outcome.daemon == DaemonOutcome::Failed {
        anyhow::bail!("service setup did not start the daemon");
    }
    Ok(())
}

/// The listener, the token, and the warning that has to go with a public bind.
fn print_remote_access_hint(
    paths: &AppPaths,
    address: std::net::SocketAddr,
    token: &str,
    daemon: DaemonOutcome,
) {
    if daemon.is_running() {
        println!(
            "archcar listens on {address}; token stored in {}",
            remote::token_path(paths).display()
        );
    } else {
        // The token is real and worth keeping; the listener is not up yet.
        // Printing the first without the second is what made a failed run read
        // as a successful one.
        println!(
            "archcar is not running yet. Once it starts it will listen on {address}; token \
             stored in {}",
            remote::token_path(paths).display()
        );
    }
    if remote::is_public_addr(&address) {
        println!(
            "WARNING: {address} is reachable from other machines. The connection is not encrypted \
             and the token is the only guard — put it behind a VPN, an SSH tunnel, or a TLS \
             reverse proxy you trust."
        );
    }
    println!("Token: {token}");
}

/// First-run MCP setup: make the daemon a managed background service, make sure
/// a token exists, and hand back the exact client configuration to paste.
fn run_mcp_setup(
    paths: &AppPaths,
    listen: Option<String>,
    no_service: bool,
    archcar_path: Option<String>,
) -> anyhow::Result<()> {
    let outcome = run_first_run_setup(paths, listen, no_service, archcar_path)?;

    println!();
    println!("Archductor MCP server is `archductor mcp serve` (stdio).");
    println!("Add this to your MCP client configuration:");
    println!();
    let exe = std::env::current_exe()
        .map(|path| path.display().to_string())
        .unwrap_or_else(|_| "archductor".to_owned());
    println!("{}", mcp_client_config_json(&exe));
    println!();
    print_remote_access_hint(paths, outcome.address, &outcome.token, outcome.daemon);
    println!(
        "To drive this daemon from another machine, set {}=<host>:{} and {}=<token> there.",
        remote::REMOTE_ENV,
        outcome.address.port(),
        remote::TOKEN_ENV
    );
    if outcome.daemon == DaemonOutcome::Failed {
        anyhow::bail!("mcp setup did not start the daemon");
    }
    Ok(())
}

/// The `mcpServers` entry an MCP client needs. Kept as a helper so it is
/// covered by a test and cannot drift from the actual command name.
fn mcp_client_config_json(executable: &str) -> String {
    serde_json::to_string_pretty(&serde_json::json!({
        "mcpServers": {
            "archductor": {
                "command": executable,
                "args": ["mcp", "serve"],
            }
        }
    }))
    .unwrap_or_default()
}

/// Which agent CLIs a register/unregister run should touch. No `--client` means
/// every client Archductor knows how to talk to.
fn mcp_clients(client: Option<&str>) -> anyhow::Result<Vec<archductor_core::mcp::McpClientKind>> {
    use archductor_core::mcp::McpClientKind;
    match client {
        None => Ok(McpClientKind::ALL.to_vec()),
        Some(name) => McpClientKind::parse(name)
            .map(|client| vec![client])
            .ok_or_else(|| {
                anyhow::anyhow!("unknown MCP client `{name}` (expected claude or codex)")
            }),
    }
}

fn print_mcp_registrations(outcomes: Vec<archductor_core::mcp::McpRegistrationOutcome>) {
    for outcome in outcomes {
        let mark = if outcome.ok { "ok" } else { "skipped" };
        if outcome.detail.is_empty() {
            println!("{}: {mark}", outcome.client);
        } else {
            println!("{}: {mark} — {}", outcome.client, outcome.detail);
        }
    }
}

fn print_mcp_status(status: archductor_core::mcp::McpStatus) {
    println!("MCP status for {}", status.workspace_path.display());
    let groups = [
        ("Claude user (~/.claude.json)", &status.claude_user),
        ("Claude project (.mcp.json)", &status.claude_project),
        ("Codex user (~/.codex/config.toml)", &status.codex_user),
        ("Codex project (.codex/config.toml)", &status.codex_project),
        ("Cursor user (~/.cursor/mcp.json)", &status.cursor_user),
        ("Cursor project (.cursor/mcp.json)", &status.cursor_project),
    ];
    for (label, servers) in groups {
        if servers.is_empty() {
            println!("  {label}: none");
        } else {
            let names: Vec<_> = servers.iter().map(|s| s.name.as_str()).collect();
            println!("  {label}: {}", names.join(", "));
        }
    }
}

impl From<CliArchcarInputKind> for ArchcarInputKind {
    fn from(value: CliArchcarInputKind) -> Self {
        match value {
            CliArchcarInputKind::User => Self::User,
            CliArchcarInputKind::ReviewPrompt => Self::ReviewPrompt,
            CliArchcarInputKind::ControlCommand => Self::ControlCommand,
            CliArchcarInputKind::RawTerminal => Self::RawTerminal,
        }
    }
}

impl From<CliWorkspaceGitAction> for WorkspaceGitAction {
    fn from(value: CliWorkspaceGitAction) -> Self {
        match value {
            CliWorkspaceGitAction::CreatePr => Self::CreatePr,
            CliWorkspaceGitAction::PushBranch => Self::PushBranch,
            CliWorkspaceGitAction::MergePr => Self::MergePr,
            CliWorkspaceGitAction::OpenPr => Self::OpenPr,
        }
    }
}

fn cli_input_delivery(immediate: bool) -> ArchcarInputDelivery {
    if immediate {
        ArchcarInputDelivery::Immediate
    } else {
        ArchcarInputDelivery::Auto
    }
}

fn open_interactive_session(launch: &SessionLaunch, terminal: Option<&str>) -> Result<()> {
    let terminal = terminal
        .map(str::to_owned)
        .or_else(detect_terminal)
        .with_context(|| {
            format!(
                "no supported terminal emulator found; run manually:\n{}",
                render_manual_session_command(launch)
            )
        })?;
    let invocation = build_terminal_invocation(&terminal, &render_manual_session_command(launch))
        .with_context(|| format!("unsupported terminal emulator: {terminal}"))?;
    ProcessCommand::new(&invocation.program)
        .args(&invocation.args)
        .current_dir(&launch.cwd)
        .envs(launch.env.iter().map(|(key, value)| (key, value)))
        .spawn()
        .with_context(|| format!("open interactive session in {}", launch.cwd.display()))?;
    println!(
        "Opened {} session in {}",
        session_kind_label(launch.kind),
        launch.cwd.display()
    );
    Ok(())
}

#[derive(Debug, PartialEq, Eq)]
struct TerminalInvocation {
    program: String,
    args: Vec<String>,
}

fn build_terminal_invocation(terminal: &str, command: &str) -> Option<TerminalInvocation> {
    let terminal_key = terminal_key(terminal)?;
    let args = match terminal_key.as_str() {
        "wt" | "wt.exe" | "windows-terminal" => vec![
            "new-tab".to_owned(),
            "cmd.exe".to_owned(),
            "/D".to_owned(),
            "/S".to_owned(),
            "/C".to_owned(),
            command.to_owned(),
        ],
        "gnome-terminal" | "kgx" => vec![
            "--".to_owned(),
            "bash".to_owned(),
            "-lc".to_owned(),
            command.to_owned(),
        ],
        "konsole" | "alacritty" | "kitty" | "xterm" => {
            vec![
                "-e".to_owned(),
                "bash".to_owned(),
                "-lc".to_owned(),
                command.to_owned(),
            ]
        }
        "tilix" | "terminator" => {
            vec![
                "-e".to_owned(),
                format!("bash -lc {}", quote_shell_word(command)),
            ]
        }
        "foot" => vec!["bash".to_owned(), "-lc".to_owned(), command.to_owned()],
        "wezterm" => vec![
            "start".to_owned(),
            "--".to_owned(),
            "bash".to_owned(),
            "-lc".to_owned(),
            command.to_owned(),
        ],
        "macos-terminal" | "terminal.app" => {
            return Some(TerminalInvocation {
                program: "osascript".to_owned(),
                args: vec![
                    "-e".to_owned(),
                    format!(
                        "tell application \"Terminal\" to do script \"{}\"",
                        escape_applescript_string(command)
                    ),
                    "-e".to_owned(),
                    "tell application \"Terminal\" to activate".to_owned(),
                ],
            });
        }
        "xfce4-terminal" => {
            vec![
                "--command".to_owned(),
                format!("bash -lc {}", quote_shell_word(command)),
            ]
        }
        _ => return None,
    };
    Some(TerminalInvocation {
        program: terminal.to_owned(),
        args,
    })
}

fn terminal_key(terminal: &str) -> Option<String> {
    let trimmed = terminal.trim();
    if trimmed.is_empty() {
        return None;
    }
    Path::new(trimmed)
        .file_name()
        .and_then(|name| name.to_str())
        .map(|name| name.to_ascii_lowercase())
        .or_else(|| Some(trimmed.to_ascii_lowercase()))
}

fn detect_terminal() -> Option<String> {
    if let Ok(term) = std::env::var("TERMINAL") {
        if !term.trim().is_empty() && command_exists(&term) {
            return Some(term);
        }
    }
    #[cfg(windows)]
    let candidates = ["wt.exe"];
    #[cfg(not(windows))]
    let candidates = [
        "gnome-terminal",
        "kgx",
        "konsole",
        "alacritty",
        "kitty",
        "xterm",
        "tilix",
        "terminator",
        "xfce4-terminal",
    ];
    candidates
        .into_iter()
        .find(|candidate| command_exists(candidate))
        .map(str::to_owned)
        .or_else(|| {
            if cfg!(target_os = "macos") && command_exists("osascript") {
                Some("macos-terminal".to_owned())
            } else {
                None
            }
        })
}

fn command_exists(command: &str) -> bool {
    doctor::command_exists(command)
}

#[cfg(not(windows))]
fn interactive_session_command(launch: &SessionLaunch) -> String {
    format!("exec {}", shell_words(&launch.program, &launch.args))
}

#[cfg(windows)]
fn interactive_session_command(launch: &SessionLaunch) -> String {
    shell_words(&launch.program, &launch.args)
}

fn render_manual_session_command(launch: &SessionLaunch) -> String {
    #[cfg(windows)]
    {
        let env = launch
            .env
            .iter()
            .filter_map(|(key, value)| {
                value
                    .to_str()
                    .map(|value| format!("set \"{key}={}\"", escape_cmd_set_value(value)))
            })
            .collect::<Vec<_>>();
        let mut parts = env;
        parts.push(format!(
            "cd /D {}",
            quote_shell_word(&launch.cwd.to_string_lossy())
        ));
        parts.push(interactive_session_command(launch));
        parts.join(" && ")
    }
    #[cfg(not(windows))]
    {
        let mut env_parts = Vec::new();
        for (key, value) in &launch.env {
            if let Some(value) = value.to_str() {
                env_parts.push(format!("{key}={}", quote_shell_word(value)));
            }
        }
        let launch_command = if env_parts.is_empty() {
            interactive_session_command(launch)
        } else {
            format!(
                "{} {}",
                env_parts.join(" "),
                interactive_session_command(launch)
            )
        };
        format!(
            "cd {} && {}",
            quote_shell_word(&launch.cwd.to_string_lossy()),
            launch_command
        )
    }
}

fn session_kind_label(kind: SessionKind) -> &'static str {
    kind.as_str()
}

/// The provider a session row's command belongs to, resolved through the agent
/// registry rather than a hardcoded pair, so a row running any registered agent
/// is recognised as that agent instead of as a shell.
fn command_session_kind_label(command: &str) -> &'static str {
    let executable = command.split_whitespace().next().unwrap_or("").trim();
    let file_name = PathBuf::from(executable)
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("")
        .to_owned();
    archductor_core::agent_tools::agent_tools()
        .find(|tool| tool.default_command == file_name)
        .map(|tool| tool.provider_key)
        .unwrap_or("shell")
}

fn wait_for_session_process(
    store: &WorkspaceStore,
    workspace: &str,
    kind: SessionKind,
    timeout: Duration,
) -> Result<ProcessRecord> {
    wait_for_session_process_matching(store, workspace, kind, None, None, timeout)
}

fn wait_for_new_session_process(
    store: &WorkspaceStore,
    workspace: &str,
    kind: SessionKind,
    existing_ids: &HashSet<i64>,
    timeout: Duration,
) -> Result<ProcessRecord> {
    wait_for_session_process_matching(store, workspace, kind, None, Some(existing_ids), timeout)
}

fn wait_for_thread_session_process(
    store: &WorkspaceStore,
    workspace: &str,
    kind: SessionKind,
    thread_id: i64,
    timeout: Duration,
) -> Result<ProcessRecord> {
    wait_for_session_process_matching(store, workspace, kind, Some(thread_id), None, timeout)
}

fn wait_for_session_process_matching(
    store: &WorkspaceStore,
    workspace: &str,
    kind: SessionKind,
    thread_id: Option<i64>,
    excluded_ids: Option<&HashSet<i64>>,
    timeout: Duration,
) -> Result<ProcessRecord> {
    let started = Instant::now();
    loop {
        for record in store.list_sessions(workspace)? {
            if record.status == ProcessStatus::Running
                && session_record_matches_kind(store, &record, kind)?
                && thread_id.is_none_or(|thread_id| record.chat_thread_id == Some(thread_id))
                && excluded_ids.is_none_or(|ids| !ids.contains(&record.id))
            {
                return Ok(record);
            }
        }
        if started.elapsed() >= timeout {
            anyhow::bail!(
                "timed out waiting for {:?} session record for workspace {}",
                kind,
                workspace
            );
        }
        thread::sleep(Duration::from_millis(50));
    }
}

fn running_session_ids(store: &WorkspaceStore, workspace: &str) -> Result<HashSet<i64>> {
    Ok(store
        .list_sessions(workspace)?
        .into_iter()
        .filter(|record| record.status == ProcessStatus::Running)
        .map(|record| record.id)
        .collect())
}

fn latest_running_session(sessions: &[ProcessRecord]) -> Option<&ProcessRecord> {
    sessions
        .iter()
        .filter(|session| session.status == ProcessStatus::Running)
        .max_by_key(|session| session.id)
}

/// A registered agent's kind, or shell for anything else. Identity is open, so
/// an unknown provider string is not an agent this build can address.
fn registered_agent_kind(provider: &str) -> SessionKind {
    match archductor_core::agent_tools::supported_agent_provider_key(provider) {
        Some(key) => SessionKind::new(key),
        None => SessionKind::SHELL,
    }
}

fn session_record_matches_kind(
    store: &WorkspaceStore,
    record: &ProcessRecord,
    kind: SessionKind,
) -> Result<bool> {
    Ok(session_kind_from_process_record(store, record)? == kind)
}

/// Tell the user when a new workspace started from a base that could not be
/// refreshed from its remote. Stderr, so scripted stdout stays parseable.
fn print_creation_base_warning(store: &WorkspaceStore, workspace: &Workspace) {
    if let Ok(Some(warning)) = store.creation_base_warning(workspace.id) {
        eprintln!("warning: {warning}");
    }
}

fn session_kind_from_process_record(
    store: &WorkspaceStore,
    record: &ProcessRecord,
) -> Result<SessionKind> {
    if let Some(thread_id) = record.chat_thread_id {
        let thread = store.get_chat_thread_record(thread_id)?;
        return Ok(registered_agent_kind(&thread.provider));
    }

    Ok(registered_agent_kind(command_session_kind_label(
        &record.command,
    )))
}

fn ensure_session_send_target(
    client: &ArchcarClient,
    store: &WorkspaceStore,
    workspace: &str,
    kind: SessionKind,
    thread_id: Option<i64>,
    deadline: Instant,
) -> Result<(i64, i64)> {
    let response = if let Some(thread_id) = thread_id {
        client.send(ArchcarRequest::EnsureChatThreadSession {
            workspace: workspace.to_owned(),
            thread_id,
            kind,
            harness: None,
        })?
    } else {
        client.send(ArchcarRequest::EnsureWorkspaceDefaultSession {
            workspace: workspace.to_owned(),
            kind,
            harness: None,
        })?
    };

    let target = match response {
        ArchcarResponse::SessionSpawned {
            session_id,
            thread_id,
            ..
        } => (session_id, thread_id),
        ArchcarResponse::SessionSpawnQueued { .. } => {
            let remaining = remaining_duration(deadline)?;
            let process = if let Some(thread_id) = thread_id {
                wait_for_thread_session_process(store, workspace, kind, thread_id, remaining)?
            } else {
                wait_for_session_process(store, workspace, kind, remaining)?
            };
            let thread_id = process
                .chat_thread_id
                .context("queued provider session did not record a chat thread id")?;
            (process.id, thread_id)
        }
        ArchcarResponse::Error { message } => anyhow::bail!(message),
        other => anyhow::bail!("unexpected archcar response: {:?}", other),
    };
    Ok(target)
}

/// The session's state at the moment of sending.
struct SessionReadiness {
    ready: bool,
    state: archductor_core::session_state::AgentSessionState,
}

/// The session's state now. A session spawned a moment ago may not be
/// registered with the daemon yet, so "unknown" is retried until `deadline`.
fn archcar_session_readiness(
    client: &ArchcarClient,
    session_id: i64,
    deadline: Instant,
) -> Result<SessionReadiness> {
    loop {
        match client.send(ArchcarRequest::GetSessionStatus { session_id })? {
            ArchcarResponse::SessionStatus {
                status,
                runtime_state,
                ready,
                ..
            } => {
                anyhow::ensure!(
                    !archcar_status_is_terminal(&status, runtime_state),
                    "session {session_id} is not running ({}); \
                     send again without --thread-id to start a new one",
                    archcar_terminal_reason(&status, runtime_state)
                );
                return Ok(SessionReadiness {
                    ready,
                    state: runtime_state,
                });
            }
            ArchcarResponse::Error { message }
                if message.contains("unknown session") && Instant::now() < deadline => {}
            ArchcarResponse::Error { message } => {
                anyhow::bail!("session {session_id} does not exist: {message}")
            }
            other => anyhow::bail!("unexpected archcar response: {other:?}"),
        }
        thread::sleep(Duration::from_millis(50));
    }
}

#[derive(Debug, PartialEq, Eq)]
enum SessionSendRoute {
    /// Write the input to the session now.
    Now,
    /// The session is still starting, or the input is raw terminal bytes
    /// (which cannot be queued): wait for it to be ready, then write it.
    WaitForReady,
    /// The agent is mid-turn. Persist the message in the chat's queue; the
    /// daemon delivers it at the next turn boundary, so steering a busy agent
    /// never times out.
    Queue,
}

fn session_send_route(
    readiness: &SessionReadiness,
    immediate: bool,
    input_kind: &ArchcarInputKind,
) -> SessionSendRoute {
    use archductor_core::session_state::AgentSessionState;
    if readiness.ready || immediate {
        SessionSendRoute::Now
    } else if *input_kind == ArchcarInputKind::RawTerminal
        // A booting session has no turn to wait behind. Its first message
        // goes in directly once it is up, exactly as before queueing existed.
        || readiness.state == AgentSessionState::Starting
    {
        SessionSendRoute::WaitForReady
    } else {
        SessionSendRoute::Queue
    }
}

/// `--kind` when given; otherwise the provider of the chat being messaged, so
/// `archductor session send <ws> "..."` reaches the agent already working there.
fn resolve_send_kind(
    store: &WorkspaceStore,
    workspace: &str,
    kind: Option<SessionKind>,
    thread_id: Option<i64>,
) -> Result<SessionKind> {
    if let Some(kind) = kind {
        return Ok(kind);
    }
    let provider = match thread_id {
        Some(thread_id) => Some(store.get_chat_thread_record(thread_id)?.provider),
        None => store
            .list_chat_threads(workspace)?
            .into_iter()
            .map(|thread| thread.provider)
            // Newest first: the chat to continue is the latest one with an
            // agent `session send` can drive, whichever agent that is.
            .find(|provider| {
                archductor_core::archcar::harness::managed_harness_for_kind(SessionKind::new(
                    provider,
                ))
                .is_some()
            }),
    };
    Ok(provider.map_or(SessionKind::CODEX, |provider| SessionKind::new(&provider)))
}

fn wait_for_archcar_session_ready(
    client: &ArchcarClient,
    session_id: i64,
    deadline: Instant,
) -> Result<()> {
    loop {
        match client.send(ArchcarRequest::GetSessionStatus { session_id })? {
            ArchcarResponse::SessionStatus { ready: true, .. } => return Ok(()),
            ArchcarResponse::SessionStatus {
                status,
                runtime_state,
                ..
            } if archcar_status_is_terminal(&status, runtime_state) => {
                anyhow::bail!(
                    "session {session_id} exited before becoming ready: {}",
                    archcar_terminal_reason(&status, runtime_state)
                );
            }
            ArchcarResponse::SessionStatus { runtime_state, .. } => {
                if Instant::now() >= deadline {
                    anyhow::bail!(
                        "timed out waiting for session {session_id} to become ready (still state={})",
                        runtime_state.as_str()
                    );
                }
            }
            ArchcarResponse::Error { message } if message.contains("unknown session") => {
                anyhow::bail!("session {session_id} disappeared before becoming ready: {message}");
            }
            ArchcarResponse::Error { message } => anyhow::bail!(message),
            other => anyhow::bail!("unexpected archcar response: {:?}", other),
        }
        thread::sleep(Duration::from_millis(50));
    }
}

fn remaining_duration(deadline: Instant) -> Result<Duration> {
    deadline
        .checked_duration_since(Instant::now())
        .filter(|duration| !duration.is_zero())
        .context("timed out waiting for provider session")
}

fn archcar_status_is_terminal(
    status: &str,
    runtime_state: archductor_core::session_state::AgentSessionState,
) -> bool {
    !matches!(status, "running")
        || matches!(
            runtime_state,
            archductor_core::session_state::AgentSessionState::Interrupted
                | archductor_core::session_state::AgentSessionState::Failed
                | archductor_core::session_state::AgentSessionState::Exited
                | archductor_core::session_state::AgentSessionState::Archived
        )
}

/// Why `archcar_status_is_terminal` said so, as one field. A provider that
/// fails its handshake leaves `status` at "running" while `runtime_state` is
/// failed, so printing both would call the session running and not running at
/// once. Name the provider state when it is terminal, else the process status.
fn archcar_terminal_reason(
    status: &str,
    runtime_state: archductor_core::session_state::AgentSessionState,
) -> String {
    if archcar_status_is_terminal("running", runtime_state) {
        format!("state={}", runtime_state.as_str())
    } else {
        format!("status={status}")
    }
}

fn message_text_or_stdin(message: Vec<String>) -> Result<String> {
    if !message.is_empty() {
        let input = message.join(" ");
        anyhow::ensure!(!input.trim().is_empty(), "message is required");
        return Ok(input);
    }
    let mut input = String::new();
    io::stdin()
        .read_to_string(&mut input)
        .context("read message from stdin")?;
    let input = input.trim_end_matches(['\r', '\n']).to_owned();
    anyhow::ensure!(!input.trim().is_empty(), "message is required");
    Ok(input)
}

fn resolve_attachable_session(
    store: &WorkspaceStore,
    workspace: &str,
    process_id: Option<i64>,
) -> Result<ProcessRecord> {
    let sessions = store.list_sessions_reconciled(workspace)?;
    let process = if let Some(process_id) = process_id {
        sessions
            .into_iter()
            .find(|session| session.id == process_id)
            .with_context(|| {
                format!("session process {process_id} not found for workspace {workspace}")
            })?
    } else {
        // Sessions come newest first. With none running, name the latest one
        // so a session that died says so rather than seeming never to exist.
        let running = sessions
            .iter()
            .position(|session| session.status == ProcessStatus::Running)
            .unwrap_or(0);
        sessions
            .into_iter()
            .nth(running)
            .with_context(|| format!("no running session found for workspace {workspace}"))?
    };
    // A chat-thread row keeps its stored status (archcar restores those), so
    // check its process here too rather than reading a dead pid's /proc entry
    // as a PTY problem.
    anyhow::ensure!(
        process.status == ProcessStatus::Running && store.session_process_alive(&process)?,
        "session #{} for workspace {} is no longer running (pid {} has exited)",
        process.id,
        workspace,
        process.pid
    );
    Ok(process)
}

fn terminal_device_path_for_pid(process_id: u32) -> Result<PathBuf> {
    let fd = format!("/proc/{process_id}/fd/0");
    let target = fs::read_link(&fd)
        .with_context(|| format!("process {process_id} is not attached to a PTY slave"))?;
    anyhow::ensure!(
        target.starts_with("/dev/pts/"),
        "process {process_id} is not attached to a PTY slave"
    );
    Ok(target)
}

fn attach_to_session_pty(path: &Path) -> Result<()> {
    let mut reader = OpenOptions::new()
        .read(true)
        .open(path)
        .with_context(|| format!("open PTY for reading {}", path.display()))?;
    let mut writer = OpenOptions::new()
        .write(true)
        .open(path)
        .with_context(|| format!("open PTY for writing {}", path.display()))?;

    let stdin_thread = thread::spawn(move || {
        let mut stdin = io::stdin().lock();
        let mut buffer = [0u8; 4096];
        loop {
            match stdin.read(&mut buffer) {
                Ok(0) => break,
                Ok(n) => {
                    if writer.write_all(&buffer[..n]).is_err() {
                        break;
                    }
                    if writer.flush().is_err() {
                        break;
                    }
                }
                Err(_) => break,
            }
        }
    });

    let mut stdout = io::stdout().lock();
    let mut buffer = [0u8; 4096];
    loop {
        match reader.read(&mut buffer) {
            Ok(0) => break,
            Ok(n) => {
                stdout
                    .write_all(&buffer[..n])
                    .context("write PTY output to stdout")?;
                stdout.flush().context("flush stdout")?;
            }
            Err(err) => return Err(err).context("read PTY output"),
        }
    }

    let _ = stdin_thread.join();
    Ok(())
}

fn shell_words(program: &std::path::Path, args: &[String]) -> String {
    let mut words = vec![quote_shell_word(&program.to_string_lossy())];
    words.extend(args.iter().map(|arg| quote_shell_word(arg)));
    words.join(" ")
}

fn quote_shell_word(value: &str) -> String {
    #[cfg(windows)]
    {
        if value.bytes().all(|byte| {
            byte.is_ascii_alphanumeric() || matches!(byte, b'/' | b'\\' | b':' | b'.' | b'_' | b'-')
        }) {
            return value.to_owned();
        }
        format!("\"{}\"", value.replace('"', "\\\""))
    }
    #[cfg(not(windows))]
    {
        if value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'/' | b'.' | b'_' | b'-'))
        {
            return value.to_owned();
        }
        format!("'{}'", value.replace('\'', "'\"'\"'"))
    }
}

#[cfg(windows)]
fn escape_cmd_set_value(value: &str) -> String {
    value.replace('"', "^\"")
}

fn escape_applescript_string(value: &str) -> String {
    value.replace('\\', "\\\\").replace('"', "\\\"")
}

fn print_doctor(report: doctor::DoctorReport) {
    let distro = report.distro_id.as_deref().unwrap_or("unknown");
    println!("Distro: {distro}");

    if let Some(command) = report.install_command {
        println!("Install required tools: {command}");
    } else {
        println!(
            "Install required tools: see your distro packages for git, gh, sqlite, and openssh"
        );
    }

    for dependency in report.dependencies {
        let required = if dependency.required {
            "required"
        } else {
            "optional"
        };
        let status = if dependency.installed {
            "ok"
        } else {
            "missing"
        };
        println!("{:<8} {:<8} {}", dependency.name, required, status);
    }
}

fn print_setup(report: doctor::SetupReport) {
    println!(
        "setup_readiness complete={} — {}",
        report.complete, report.feedback
    );
    for row in report.rows {
        let state = match row.state {
            doctor::SetupRowState::Ready => "ready",
            doctor::SetupRowState::Action => "action",
            doctor::SetupRowState::Missing => "missing",
        };
        let flag = if row.required { "required" } else { "optional" };
        println!("  [{state:<7}] {:<18} ({flag}) — {}", row.name, row.detail);
    }
    if let Some(error) = report.refresh_error {
        eprintln!("environment refresh failed: {error}");
    }
}

#[cfg(test)]
mod tests {
    use super::{format_chat_projection, ArchcarCommand, ArchcarProjectionItem, Command};

    #[test]
    fn transfer_stop_refuses_survivors_and_errors_before_publishing() {
        use super::{stop_source_sessions_with, ArchcarRequest, ArchcarResponse, TransferChat};
        use archductor_core::session_state::AgentSessionState;

        let chats = [TransferChat {
            thread_id: 7,
            provider: "codex".into(),
            title: "Parser".into(),
            updated_at: "1".into(),
            live_session: Some(42),
        }];
        for scenario in [
            "survivors",
            "kill error",
            "handle removed",
            "ack",
            "wrong session",
            "clean",
        ] {
            let mut requests = Vec::new();
            let result = stop_source_sessions_with("src", "parser", &chats, true, &mut |request| {
                match request {
                    ArchcarRequest::KillSession { .. } => {
                        requests.push("kill");
                        Ok(match scenario {
                            "kill error" => ArchcarResponse::Error {
                                message: "kill denied".into(),
                            },
                            "ack" => ArchcarResponse::Ack,
                            _ => ArchcarResponse::SessionKilled {
                                session_id: if scenario == "wrong session" { 99 } else { 42 },
                                pid: 10,
                                exit_code: None,
                                processes: 2,
                                forced: true,
                                survivors: if scenario == "survivors" {
                                    vec![123, 456]
                                } else {
                                    vec![]
                                },
                                already_exited: false,
                            },
                        })
                    }
                    ArchcarRequest::GetSessionStatus { .. } => {
                        requests.push("status");
                        Ok(if scenario == "handle removed" {
                            ArchcarResponse::Error {
                                message: "unknown session 42".into(),
                            }
                        } else {
                            ArchcarResponse::SessionStatus {
                                session_id: 42,
                                status: "exited".into(),
                                runtime_state: AgentSessionState::Exited,
                                ready: false,
                                pending_interactions: 0,
                                capabilities: None,
                            }
                        })
                    }
                    _ => panic!("unexpected request"),
                }
            });
            match scenario {
                "survivors" | "kill error" | "ack" | "wrong session" => {
                    let message = result.unwrap_err().to_string();
                    let expected = match scenario {
                        "survivors" => "123, 456",
                        "kill error" => "kill denied",
                        _ => "did not confirm",
                    };
                    assert!(message.contains(expected), "{message}");
                }
                _ => assert!(result.is_ok()),
            }
            assert_eq!(requests[0], "kill");
            assert!(!requests.contains(&"status"));
        }
    }

    #[test]
    fn a_kill_says_what_it_stopped_and_what_survived() {
        use super::describe_session_killed;
        assert_eq!(
            describe_session_killed(7, 4242, None, 3, false, &[], false),
            "stopped session 7 (pid 4242): 3 processes signalled, exited on SIGTERM, signalled"
        );
        assert_eq!(
            describe_session_killed(7, 4242, Some(137), 1, true, &[99, 100], false),
            "stopped session 7 (pid 4242): 1 process signalled, needed SIGKILL, exit code 137; \
             still running after SIGKILL: 99, 100"
        );
        assert_eq!(
            describe_session_killed(7, 4242, None, 0, false, &[], true),
            "session 7 (pid 4242) had already exited; nothing to stop"
        );
    }

    #[test]
    fn a_session_stop_must_be_confirmed_without_survivors() {
        let response = |survivors| ArchcarResponse::SessionKilled {
            session_id: 7,
            pid: 4242,
            exit_code: None,
            processes: 1,
            forced: false,
            survivors,
            already_exited: false,
        };
        assert!(confirmed_session_stop(response(vec![])).is_ok());
        assert!(confirmed_session_stop(response(vec![99])).is_err());
        assert!(confirmed_session_stop(ArchcarResponse::Error {
            message: "unverified".into(),
        })
        .is_err());
        assert!(confirmed_session_stop(ArchcarResponse::Ack).is_err());
    }

    fn projection_item(
        id: &str,
        render_class: &str,
        title: &str,
        body: &str,
        parent_id: Option<&str>,
    ) -> ArchcarProjectionItem {
        ArchcarProjectionItem {
            id: id.to_owned(),
            sequence: 0,
            render_class: render_class.to_owned(),
            role_label: String::new(),
            title: title.to_owned(),
            body: body.to_owned(),
            status: "complete".to_owned(),
            stream_state: "complete".to_owned(),
            timeline_seq: None,
            parent_id: parent_id.map(ToOwned::to_owned),
            background_agent: false,
            images: Vec::new(),
        }
    }

    /// `session send` resolves a row's agent from the registry, so a session
    /// running a newly registered agent is addressable instead of being
    /// misread as a shell and waited on forever.
    #[test]
    fn session_kinds_resolve_through_the_agent_registry() {
        assert_eq!(registered_agent_kind("devin"), SessionKind::new("devin"));
        assert_eq!(registered_agent_kind("gemini"), SessionKind::new("gemini"));
        assert_eq!(registered_agent_kind("codex"), SessionKind::CODEX);
        assert_eq!(registered_agent_kind("not-an-agent"), SessionKind::SHELL);

        assert_eq!(
            command_session_kind_label("/usr/local/bin/devin acp"),
            "devin"
        );
        assert_eq!(command_session_kind_label("claude -p"), "claude");
        assert_eq!(command_session_kind_label("/bin/zsh -l"), "shell");
    }

    fn send_kind_store(root: &std::path::Path) -> super::WorkspaceStore {
        let repo = root.join("demo");
        std::fs::create_dir(&repo).unwrap();
        let git = |args: &[&str]| {
            assert!(std::process::Command::new("git")
                .arg("-C")
                .arg(&repo)
                .args(args)
                .status()
                .unwrap()
                .success());
        };
        git(&["init", "--initial-branch", "main"]);
        std::fs::write(repo.join("README.md"), "demo\n").unwrap();
        git(&["add", "."]);
        git(&[
            "-c",
            "user.name=Archductor",
            "-c",
            "user.email=archductor@example.test",
            "-c",
            "commit.gpgsign=false",
            "commit",
            "-m",
            "init",
        ]);
        let db_path = root.join("state.db");
        super::RepositoryStore::open(&db_path)
            .unwrap()
            .add(super::AddRepository {
                name: Some("demo".to_owned()),
                root_path: repo.clone(),
                default_branch: Some("main".to_owned()),
                remote_name: "origin".to_owned(),
                workspace_parent_path: Some(root.join("workspaces/demo")),
            })
            .unwrap();
        let store = super::WorkspaceStore::open_with_logs(&db_path, root.join("logs")).unwrap();
        store
            .create(archductor_core::workspace::CreateWorkspace {
                repository_name: "demo".to_owned(),
                name: "berlin".to_owned(),
                branch: "lc/berlin".to_owned(),
                base_ref: Some("main".to_owned()),
            })
            .unwrap();
        store
    }

    /// With neither `--kind` nor `--thread-id`, a follow-up goes to the agent
    /// the workspace is actually chatting with. A Devin or Gemini chat started
    /// after a Codex one must not have its follow-up sent to Codex.
    #[test]
    fn send_without_kind_or_thread_continues_the_latest_acp_chat() {
        for provider in ["devin", "gemini"] {
            let temp = tempfile::tempdir().unwrap();
            let store = send_kind_store(temp.path());
            store
                .create_chat_thread("berlin", "codex", "Older Codex chat", None)
                .unwrap();
            store
                .create_chat_thread("berlin", provider, "Newer chat", None)
                .unwrap();

            let kind = super::resolve_send_kind(&store, "berlin", None, None).unwrap();

            assert_eq!(kind, SessionKind::new(provider), "{provider} chat");
        }
    }

    /// A workspace whose only chat is with an ACP agent must not fall back to
    /// Codex, which would start a brand-new chat with the wrong agent.
    #[test]
    fn send_without_kind_or_thread_does_not_default_an_acp_only_workspace_to_codex() {
        for provider in ["devin", "gemini"] {
            let temp = tempfile::tempdir().unwrap();
            let store = send_kind_store(temp.path());
            store
                .create_chat_thread("berlin", provider, "Only chat", None)
                .unwrap();

            let kind = super::resolve_send_kind(&store, "berlin", None, None).unwrap();

            assert_eq!(kind, SessionKind::new(provider), "{provider} chat");
        }
    }

    #[test]
    fn chat_projection_names_each_card_and_nests_subagent_items() {
        let items = vec![
            projection_item(
                "agent",
                "tool_card",
                "Agent Audit",
                "Report line 1\nline 2",
                None,
            ),
            projection_item("orphan", "command_card", "Bash ls", "", Some("missing")),
            projection_item("child", "command_card", "Bash rg x", "hit", Some("agent")),
        ];

        assert_eq!(
            format_chat_projection(7, &items, false, 2),
            "chat_projection thread 7 items 3 rows 2 of 2\n\
             [tool_card] complete Agent Audit: Report line 1 line 2\n\
             \x20 [command_card] complete Bash rg x: hit\n\
             [command_card] complete Bash ls\n"
        );
        assert_eq!(
            // A window: two rows came back out of nine the thread has.
            format_chat_projection(7, &[items[0].clone(), items[2].clone()], true, 9),
            "chat_projection thread 7 items 2 rows 1 of 9\n\
             [tool_card] complete Agent Audit\n\
             \x20   Report line 1\n\
             \x20   line 2\n\
             \x20 [command_card] complete Bash rg x\n\
             \x20     hit\n"
        );
    }

    /// `service doctor` exists to expose a daemon whose file access differs from
    /// the calling shell's. Spawning a daemon to answer the question defeats it:
    /// the child inherits the shell's grants and reports "ok" for the very
    /// folders the real daemon is refused.
    #[test]
    fn diagnostics_never_spawn_the_daemon_they_are_diagnosing() {
        let source = include_str!("main.rs");
        let body = source
            .split_once("fn print_daemon_file_access(")
            .expect("print_daemon_file_access exists")
            .1
            .split_once("\nfn ")
            .expect("function ends")
            .0;
        assert!(
            body.contains("send_without_spawning"),
            "print_daemon_file_access must not use the spawning send: {body}"
        );
    }

    #[test]
    fn file_access_lines_mark_denied_roots_and_say_who_probed() {
        use archductor_core::file_access::{FileAccessProbe, FileAccessState};
        let probes = vec![
            FileAccessProbe {
                root: std::path::PathBuf::from("/Users/x/Desktop"),
                state: FileAccessState::Granted,
                detail: "readable".to_owned(),
                registered: false,
            },
            FileAccessProbe {
                root: std::path::PathBuf::from("/Users/x/Documents"),
                state: FileAccessState::Denied,
                detail: "denied".to_owned(),
                registered: true,
            },
        ];

        let daemon = super::file_access_lines(&probes, true);
        assert!(daemon
            .iter()
            .any(|line| line.contains("DENIED") && line.contains("Documents")));
        assert!(daemon
            .iter()
            .any(|line| line.contains("ok") && line.contains("Desktop")));

        let shell = super::file_access_lines(&probes, false);
        assert!(
            shell
                .iter()
                .any(|line| line.contains("probed by this shell, not the daemon")),
            "a shell-side probe must say so: {shell:?}"
        );
    }

    #[test]
    fn mcp_client_config_points_at_this_binary_and_the_serve_subcommand() {
        let config = super::mcp_client_config_json("/usr/local/bin/archductor");

        let value: serde_json::Value = serde_json::from_str(&config).unwrap();
        assert_eq!(
            value["mcpServers"]["archductor"]["command"],
            "/usr/local/bin/archductor"
        );
        assert_eq!(
            value["mcpServers"]["archductor"]["args"],
            serde_json::json!(["mcp", "serve"])
        );
    }

    use super::*;
    use std::ffi::OsString;

    /// Parse arguments on a thread with a generous stack.
    ///
    /// clap's derive builds every subcommand of this (very large) CLI inside a
    /// single generated frame, and in a debug build that frame runs to a few
    /// MiB — more than the ~2 MiB libtest gives a test thread. The binary
    /// itself parses on the main thread, which has 8 MiB and is unaffected;
    /// only the tests need the extra room. Without this, adding a subcommand
    /// aborts the whole test binary with a stack overflow in whichever parse
    /// test happens to run first.
    fn try_parse<I, T>(args: I) -> Result<Cli, clap::Error>
    where
        I: IntoIterator<Item = T> + Send + 'static,
        T: Into<OsString> + Clone + Send + 'static,
    {
        std::thread::Builder::new()
            .stack_size(16 * 1024 * 1024)
            .spawn(move || Cli::try_parse_from(args))
            .expect("spawn the CLI parse thread")
            .join()
            .expect("the CLI parse thread panicked")
    }

    fn command_of(args: &[&str]) -> Command {
        // Own the arguments so they can cross into the parse thread.
        let owned: Vec<OsString> = args.iter().map(OsString::from).collect();
        try_parse(owned).unwrap().command
    }

    #[test]
    fn remote_update_targets_one_client_or_all_but_not_both() {
        match command_of(&[
            "archductor",
            "remote",
            "update",
            "build",
            "--version",
            "0.8.3",
        ]) {
            Command::Remote {
                command:
                    RemoteCommand::Update {
                        client,
                        all,
                        check,
                        version,
                        force,
                    },
            } => {
                assert_eq!(client.as_deref(), Some("build"));
                assert_eq!(version.as_deref(), Some("0.8.3"));
                assert!(!all && !check && !force);
            }
            other => panic!("parsed as {other:?}"),
        }
        assert!(try_parse(["archductor", "remote", "update", "build", "--all"]).is_err());
    }

    #[test]
    fn attention_subcommand_parses() {
        assert!(matches!(
            command_of(&["archductor", "archcar", "attention"]),
            Command::Archcar {
                command: ArchcarCommand::Attention { json: false }
            }
        ));
        assert!(matches!(
            command_of(&["archductor", "archcar", "attention", "--json"]),
            Command::Archcar {
                command: ArchcarCommand::Attention { json: true }
            }
        ));
    }

    #[test]
    fn auto_update_takes_on_or_off_only() {
        assert!(matches!(
            command_of(&["archductor", "archcar", "auto-update", "on"]),
            Command::Archcar {
                command: ArchcarCommand::AutoUpdate { .. }
            }
        ));
        assert!(try_parse(["archductor", "archcar", "auto-update", "maybe"]).is_err());
    }

    #[test]
    fn archductor_commands_parse() {
        match command_of(&[
            "archductor",
            "archductor",
            "create",
            "Captain",
            "--provider",
            "codex",
            "--workspace",
            "berlin",
            "--chat",
            "7",
            "--message",
            "keep them moving",
        ]) {
            Command::Archductor {
                command:
                    archductor_cmd::ArchductorCommand::Create {
                        name,
                        provider,
                        workspaces,
                        chats,
                        message,
                    },
            } => {
                assert_eq!(name, "Captain");
                assert_eq!(provider.as_deref(), Some("codex"));
                assert_eq!(workspaces, vec!["berlin".to_owned()]);
                assert_eq!(chats, vec![7]);
                assert_eq!(message.as_deref(), Some("keep them moving"));
            }
            other => panic!("unexpected {other:?}"),
        }
        assert!(matches!(
            command_of(&[
                "archductor",
                "archductors",
                "send",
                "Captain",
                "how",
                "is",
                "it"
            ]),
            Command::Archductor {
                command: archductor_cmd::ArchductorCommand::Send { .. }
            }
        ));
        assert!(matches!(
            command_of(&["archductor", "archductor", "unwatch", "1", "--all"]),
            Command::Archductor {
                command: archductor_cmd::ArchductorCommand::Unwatch { all: true, .. }
            }
        ));
        assert!(try_parse([
            "archductor",
            "archductor",
            "unwatch",
            "1",
            "--all",
            "--chat",
            "3"
        ])
        .is_err());
        assert_eq!(
            local_store_command_name(&command_of(&["archductor", "archductor", "chat", "1"])),
            Some("archductor chat")
        );
        assert_eq!(
            local_store_command_name(&command_of(&["archductor", "archductor", "list"])),
            None
        );
    }

    #[test]
    fn direct_store_commands_are_named_so_a_remote_profile_can_refuse_them() {
        for (args, expected) in [
            (vec!["archductor", "status"], "status"),
            (vec!["archductor", "repo", "list"], "repo"),
            (vec!["archductor", "workspace", "list"], "workspace"),
            (vec!["archductor", "conflicts", "ws"], "conflicts"),
        ] {
            assert_eq!(
                local_store_command_name(&command_of(&args)),
                Some(expected),
                "{args:?} opens the local store and must be refused under a remote profile"
            );
        }
    }

    #[test]
    fn connection_and_daemon_backed_commands_stay_usable_under_a_remote_profile() {
        for args in [
            vec!["archductor", "archcar", "workspaces"],
            vec!["archductor", "remote", "status"],
            vec!["archductor", "remote", "update", "--all", "--check"],
            vec!["archductor", "archcar", "update-status"],
            vec!["archductor", "doctor"],
            vec!["archductor", "mcp", "serve"],
        ] {
            assert_eq!(
                local_store_command_name(&command_of(&args)),
                None,
                "{args:?} must keep working while a remote daemon is configured"
            );
        }
    }

    /// The desktop's restore picker needs a CLI equivalent: listing a
    /// workspace's closed chats is how `reopen-chat` gets a thread id.
    #[test]
    fn closed_chats_lists_one_workspaces_restorable_chats() {
        let listed = command_of(&["archductor", "archcar", "closed-chats", "berlin"]);
        let Command::Archcar {
            command: ArchcarCommand::ClosedChats { workspace },
        } = listed
        else {
            panic!("expected archcar closed-chats");
        };
        assert_eq!(workspace, "berlin");
    }

    #[test]
    fn archcar_gained_the_verbs_a_remote_only_client_needs_to_bootstrap() {
        let add = command_of(&["archductor", "archcar", "add-repository", "/srv/repo"]);
        let Command::Archcar {
            command: ArchcarCommand::AddRepository { path, .. },
        } = add
        else {
            panic!("expected archcar add-repository");
        };
        assert_eq!(path, "/srv/repo");

        let create = command_of(&[
            "archductor",
            "archcar",
            "create-workspace",
            "demo",
            "ws",
            "feature/ws",
        ]);
        let Command::Archcar {
            command:
                ArchcarCommand::CreateWorkspace {
                    repository, branch, ..
                },
        } = create
        else {
            panic!("expected archcar create-workspace");
        };
        assert_eq!(repository, "demo");
        assert_eq!(branch, "feature/ws");
    }

    #[test]
    fn parses_layout_preset_commands() {
        let presets = command_of(&["archductor", "layout", "presets", "--repository", "demo"]);
        assert!(matches!(
            presets,
            Command::Layout {
                command: LayoutCommand::Presets { repository: Some(ref name) }
            } if name == "demo"
        ));
        assert!(matches!(
            command_of(&["archductor", "layout", "show", "custom-one"]),
            Command::Layout {
                command: LayoutCommand::Show { ref id }
            } if id == "custom-one"
        ));
        assert!(matches!(
            command_of(&["archductor", "layout", "delete", "custom-one"]),
            Command::Layout {
                command: LayoutCommand::Delete { ref id }
            } if id == "custom-one"
        ));
        assert!(matches!(
            command_of(&[
                "archductor",
                "layout",
                "set-default",
                "custom-one",
                "--repository",
                "demo",
            ]),
            Command::Layout {
                command: LayoutCommand::SetDefault { ref id, ref repository }
            } if id == "custom-one" && repository == "demo"
        ));
        assert!(matches!(
            command_of(&["archductor", "archcar", "layout-presets"]),
            Command::Archcar {
                command: ArchcarCommand::LayoutPresets
            }
        ));
    }

    #[test]
    fn layout_preset_list_marks_default_and_builtins() {
        let presets = vec![
            archductor_core::layout_presets::LayoutPreset {
                id: "code".to_owned(),
                name: "Code".to_owned(),
                builtin: true,
                layout_json: "{}".to_owned(),
                hidden_json: "[]".to_owned(),
                created_at: "0".to_owned(),
                updated_at: "0".to_owned(),
            },
            archductor_core::layout_presets::LayoutPreset {
                id: "custom-one".to_owned(),
                name: "My layout".to_owned(),
                builtin: false,
                layout_json: "{}".to_owned(),
                hidden_json: "[]".to_owned(),
                created_at: "1".to_owned(),
                updated_at: "1".to_owned(),
            },
        ];
        assert_eq!(
            render_layout_preset_list(&presets, Some("custom-one")),
            "  code\tCode [built-in]\n* custom-one\tMy layout\n"
        );
    }

    #[test]
    fn parses_archcar_achievements_flags() {
        let cli = try_parse([
            "archductor",
            "archcar",
            "achievements",
            "--locked",
            "--names",
        ])
        .unwrap();
        let Command::Archcar { command, .. } = cli.command else {
            panic!("expected an archcar command");
        };
        assert!(matches!(
            command,
            ArchcarCommand::Achievements {
                locked: true,
                names: true
            }
        ));
    }

    #[test]
    fn renders_unlocked_achievements_and_hides_untouched_secrets() {
        use archductor_core::achievements::{
            AchievementKind, AchievementProgress, AchievementsSummary, DiscoveredName,
            DiscoverySummary,
        };

        fn entry(
            id: &str,
            name: &str,
            tier: Option<u8>,
            secret: bool,
            value: i64,
        ) -> AchievementProgress {
            AchievementProgress {
                id: id.to_owned(),
                name: name.to_owned(),
                description: "d".to_owned(),
                category: "Workspaces".to_owned(),
                counts: "c".to_owned(),
                metric: "m".to_owned(),
                kind: AchievementKind::Lifetime,
                value,
                tier,
                tier_name: tier.map(|_| "Copper".to_owned()),
                next_threshold: Some(25),
                tier_thresholds: vec![5, 25, 100, 400, 1500],
                secret,
                // What an older daemon deserializes to: the renderer must
                // decide from `secret` and `tier`, not trust this field.
                revealed: false,
            }
        }

        let summary = AchievementsSummary {
            achievements: vec![
                entry("earned", "Worktree Wrangler", Some(1), false, 7),
                entry("locked", "Merge Merchant", None, false, 0),
                entry("hidden", "Red Text Connoisseur", None, true, 0),
                // The metric moved but no tier is earned: still a secret.
                entry("tempted", "Permission Denied Any%", None, true, 3),
            ],
            discovery: DiscoverySummary {
                total: 2,
                discovered: 1,
                names: vec![
                    DiscoveredName {
                        name: "pipewire".to_owned(),
                        discovered: true,
                    },
                    DiscoveredName {
                        name: "gentoo".to_owned(),
                        discovered: false,
                    },
                ],
            },
            metrics: Default::default(),
            unlocked: 1,
            tiers_earned: 1,
            total: 4,
        };

        let default = render_achievements(&summary, false, false);
        assert!(default.contains("achievements 1/4 unlocked, 1 tiers earned"));
        assert!(default.contains("discovery 1/2 workspace names"));
        assert!(default.contains("Worktree Wrangler"));
        assert!(
            !default.contains("Merge Merchant"),
            "locked entries are opt-in"
        );
        assert!(
            !default.contains("Red Text Connoisseur"),
            "untouched secrets stay hidden"
        );
        assert!(default.contains("2 secret achievement(s) still hidden"));
        assert!(!default.contains("[discovery]"));

        let verbose = render_achievements(&summary, true, true);
        assert!(verbose.contains("Merge Merchant"));
        assert!(
            !verbose.contains("Red Text Connoisseur"),
            "--locked must not reveal secrets"
        );
        assert!(
            !verbose.contains("Permission Denied Any%"),
            "a positive value below the first threshold is not a reveal"
        );
        assert!(verbose.contains("[discovery]"));
        assert!(verbose.contains("[x] pipewire"));
        assert!(verbose.contains("[ ] gentoo"));
    }

    #[test]
    fn parses_app_shared_settings_export() {
        let cli = try_parse([
            "archductor",
            "settings",
            "export",
            "--output",
            "shared.toml",
        ])
        .unwrap();
        assert!(matches!(cli.command, Command::Settings { .. }));
    }

    #[test]
    fn archcar_save_settings_accepts_complete_appearance_toml() {
        let appearance = r##"[customization.view]
theme = "system"
ui_font = "Inter, sans-serif"
ui_font_size = 14
code_font = "JetBrains Mono, monospace"
code_font_size = 13
terminal_font = "Iosevka, monospace"
terminal_font_size = 15
terminal_scrollback = 9000

[customization.view.colors]
background = "#101010"
accent = "#5b9dff"
text = "#f0f0f0"
"##;
        let cli = try_parse([
            "archductor",
            "archcar",
            "save-settings",
            "--content",
            appearance,
        ])
        .unwrap();

        let Command::Archcar {
            command: ArchcarCommand::SaveSettings { content, .. },
        } = cli.command
        else {
            panic!("expected archcar save-settings");
        };
        assert_eq!(content.as_deref(), Some(appearance));
    }

    #[test]
    fn terminal_invocation_wraps_interactive_command() {
        let invocation =
            build_terminal_invocation("gnome-terminal", "cd /tmp && exec codex").unwrap();
        assert_eq!(invocation.program, "gnome-terminal");
        assert_eq!(
            invocation.args,
            vec!["--", "bash", "-lc", "cd /tmp && exec codex"]
        );

        let invocation = build_terminal_invocation("kitty", "cd /tmp && exec claude").unwrap();
        assert_eq!(
            invocation.args,
            vec!["-e", "bash", "-lc", "cd /tmp && exec claude"]
        );
    }

    #[test]
    fn terminal_invocation_supports_macos_terminal() {
        let invocation =
            build_terminal_invocation("macos-terminal", "cd \"/tmp/work\" && exec codex").unwrap();
        assert_eq!(invocation.program, "osascript");
        assert_eq!(
            invocation.args,
            vec![
                "-e",
                "tell application \"Terminal\" to do script \"cd \\\"/tmp/work\\\" && exec codex\"",
                "-e",
                "tell application \"Terminal\" to activate"
            ]
        );
    }

    #[test]
    fn terminal_invocation_accepts_path_and_case_variants() {
        let invocation =
            build_terminal_invocation("/usr/bin/Kitty", "cd /tmp && exec codex").unwrap();

        assert_eq!(invocation.program, "/usr/bin/Kitty");
        assert_eq!(
            invocation.args,
            vec!["-e", "bash", "-lc", "cd /tmp && exec codex"]
        );
    }

    #[test]
    fn terminal_invocation_matches_gtk_terminal_adapters() {
        let foot = build_terminal_invocation("foot", "cd /tmp && exec codex").unwrap();
        assert_eq!(foot.args, vec!["bash", "-lc", "cd /tmp && exec codex"]);

        let wezterm = build_terminal_invocation("wezterm", "cd /tmp && exec codex").unwrap();
        assert_eq!(
            wezterm.args,
            vec!["start", "--", "bash", "-lc", "cd /tmp && exec codex"]
        );
    }

    #[cfg(windows)]
    #[test]
    fn windows_terminal_invocation_uses_native_cmd_shell() {
        let invocation = build_terminal_invocation("wt.exe", "codex --help").unwrap();
        assert_eq!(invocation.program, "wt.exe");
        assert_eq!(
            invocation.args,
            vec!["new-tab", "cmd.exe", "/D", "/S", "/C", "codex --help"]
        );
    }

    #[cfg(windows)]
    #[test]
    fn windows_manual_session_command_sets_env_and_changes_drive() {
        let launch = SessionLaunch {
            kind: SessionKind::CODEX,
            program: PathBuf::from("codex.exe"),
            args: vec!["--model".to_owned(), "gpt-test".to_owned()],
            cwd: PathBuf::from(r"C:\work space"),
            env: vec![(
                "ARCHDUCTOR_WORKSPACE_NAME".to_owned(),
                OsString::from("berlin"),
            )],
            harness_metadata: None,
            session_resume_id: None,
        };

        let command = render_manual_session_command(&launch);
        assert!(command.contains("set \"ARCHDUCTOR_WORKSPACE_NAME=berlin\""));
        assert!(command.contains("cd /D \"C:\\work space\""));
        assert!(command.ends_with("codex.exe --model gpt-test"));
        assert!(!command.contains("exec "));
    }

    #[test]
    #[cfg(not(windows))]
    fn manual_session_command_includes_workspace_env_and_program() {
        let launch = SessionLaunch {
            kind: SessionKind::CODEX,
            program: PathBuf::from("codex"),
            args: Vec::new(),
            cwd: PathBuf::from("/tmp/work space"),
            env: vec![
                (
                    "ARCHDUCTOR_WORKSPACE_NAME".to_owned(),
                    OsString::from("berlin"),
                ),
                ("ARCHDUCTOR_PORT".to_owned(), OsString::from("3000")),
            ],
            harness_metadata: None,
            session_resume_id: None,
        };

        let command = render_manual_session_command(&launch);
        assert!(command.contains("cd '/tmp/work space'"));
        assert!(command.contains("ARCHDUCTOR_WORKSPACE_NAME=berlin"));
        assert!(command.contains("ARCHDUCTOR_PORT=3000"));
        assert!(command.contains("ARCHDUCTOR_PORT=3000 exec codex"));
        assert!(command.ends_with("exec codex"));
    }

    #[test]
    fn manual_codex_session_command_keeps_bootstrap_env_out_of_prompt() {
        let launch = SessionLaunch {
            kind: SessionKind::CODEX,
            program: PathBuf::from("codex"),
            args: vec!["--model".to_owned(), "gpt-5.6-sol".to_owned()],
            cwd: PathBuf::from("/tmp/work"),
            env: vec![
                (
                    "ARCHDUCTOR_WORKSPACE_NAME".to_owned(),
                    OsString::from("berlin"),
                ),
                (
                    "ARCHDUCTOR_SESSION_BOOTSTRAP".to_owned(),
                    OsString::from("[archductor bootstrap for codex]\n/plan\n"),
                ),
            ],
            harness_metadata: Some("harness=codex;plan=true".to_owned()),
            session_resume_id: None,
        };

        let command = render_manual_session_command(&launch);
        assert!(command.contains("ARCHDUCTOR_SESSION_BOOTSTRAP"));
        #[cfg(not(windows))]
        {
            assert!(command.contains("exec codex --model gpt-5.6-sol"));
            assert!(!command.ends_with("'[archductor bootstrap for codex]\n/plan\n'"));
            assert!(!command.contains("exec codex '[archductor bootstrap for codex]"));
        }
        #[cfg(windows)]
        {
            assert!(command.contains(
                "set \"ARCHDUCTOR_SESSION_BOOTSTRAP=[archductor bootstrap for codex]\n/plan\n\""
            ));
            assert!(command.ends_with("codex --model gpt-5.6-sol"));
            assert!(!command.ends_with("[archductor bootstrap for codex]\n/plan\n"));
        }
    }

    #[test]
    fn cli_session_start_and_open_accept_explicit_model() {
        let start = try_parse([
            "archductor",
            "session",
            "start",
            "berlin",
            "--kind",
            "codex",
            "--model",
            "gpt-5.6-luna",
        ])
        .unwrap();
        let Command::Session {
            command: SessionCommand::Start {
                model: start_model, ..
            },
        } = start.command
        else {
            panic!("expected session start");
        };
        assert_eq!(start_model.as_deref(), Some("gpt-5.6-luna"));

        let open = try_parse([
            "archductor",
            "session",
            "open",
            "berlin",
            "--kind",
            "claude",
            "--model",
            "claude-sonnet-5",
            "--print-command",
        ])
        .unwrap();
        let Command::Session {
            command: SessionCommand::Open {
                model: open_model, ..
            },
        } = open.command
        else {
            panic!("expected session open");
        };
        assert_eq!(open_model.as_deref(), Some("claude-sonnet-5"));
    }

    #[test]
    fn cli_session_start_routes_provider_native_agents_through_archcar() {
        assert!(cli_session_start_uses_archcar(SessionKind::CODEX));
        assert!(cli_session_start_uses_archcar(SessionKind::CLAUDE));
        assert!(!cli_session_start_uses_archcar(SessionKind::SHELL));
    }

    #[test]
    fn cli_session_stop_routes_provider_native_agents_through_archcar() {
        assert!(cli_session_stop_uses_archcar(SessionKind::CODEX));
        assert!(cli_session_stop_uses_archcar(SessionKind::CLAUDE));
        assert!(!cli_session_stop_uses_archcar(SessionKind::SHELL));
    }

    #[test]
    fn cli_archcar_send_accepts_automation_input_kinds() {
        let control = try_parse([
            "archductor",
            "archcar",
            "send",
            "7",
            "--kind",
            "control-command",
            "/model",
            "gpt-5.6-sol",
        ])
        .unwrap();
        let Command::Archcar {
            command:
                ArchcarCommand::Send {
                    session_id,
                    kind,
                    visible_input,
                    immediate,
                    input,
                },
        } = control.command
        else {
            panic!("expected archcar send");
        };
        assert_eq!(session_id, 7);
        assert_eq!(kind, CliArchcarInputKind::ControlCommand);
        assert_eq!(visible_input, None);
        assert!(!immediate);
        assert_eq!(input, vec!["/model".to_owned(), "gpt-5.6-sol".to_owned()]);

        let review = try_parse([
            "archductor",
            "archcar",
            "send",
            "8",
            "--kind",
            "review-prompt",
            "--visible-input",
            "Review selected comments",
            "--immediate",
            "address",
            "comments",
        ])
        .unwrap();
        let Command::Archcar {
            command:
                ArchcarCommand::Send {
                    session_id,
                    kind,
                    visible_input,
                    immediate,
                    input,
                },
        } = review.command
        else {
            panic!("expected archcar send");
        };
        assert_eq!(session_id, 8);
        assert_eq!(kind, CliArchcarInputKind::ReviewPrompt);
        assert_eq!(visible_input.as_deref(), Some("Review selected comments"));
        assert!(immediate);
        assert_eq!(input, vec!["address".to_owned(), "comments".to_owned()]);

        let raw = try_parse([
            "archductor",
            "archcar",
            "send",
            "9",
            "--kind",
            "raw-terminal",
            "pwd\n",
        ])
        .unwrap();
        let Command::Archcar {
            command:
                ArchcarCommand::Send {
                    session_id,
                    kind,
                    visible_input,
                    immediate,
                    input,
                },
        } = raw.command
        else {
            panic!("expected archcar send");
        };
        assert_eq!(session_id, 9);
        assert_eq!(kind, CliArchcarInputKind::RawTerminal);
        assert_eq!(visible_input, None);
        assert!(!immediate);
        assert_eq!(input, vec!["pwd\n".to_owned()]);
    }

    #[test]
    fn cli_archcar_model_uses_structured_model_request() {
        let cli = try_parse(["archductor", "archcar", "model", "7", "gpt-5.6-terra"]).unwrap();

        let Command::Archcar {
            command: ArchcarCommand::Model { session_id, model },
        } = cli.command
        else {
            panic!("expected archcar model");
        };
        assert_eq!(session_id, 7);
        assert_eq!(model, "gpt-5.6-terra");
    }

    #[test]
    fn cli_archcar_control_parses_effort_and_permission_mode() {
        let effort = try_parse(["archductor", "archcar", "effort", "7", "high"]).unwrap();
        let Command::Archcar {
            command: ArchcarCommand::Effort { session_id, level },
        } = effort.command
        else {
            panic!("expected archcar effort");
        };
        assert_eq!(session_id, 7);
        assert_eq!(level, "high");

        let fast = try_parse(["archductor", "archcar", "fast", "7"]).unwrap();
        let Command::Archcar {
            command: ArchcarCommand::Fast { session_id, off },
        } = fast.command
        else {
            panic!("expected archcar fast");
        };
        assert_eq!(session_id, 7);
        assert!(!off);

        let slow = try_parse(["archductor", "archcar", "fast", "7", "--off"]).unwrap();
        let Command::Archcar {
            command: ArchcarCommand::Fast { session_id, off },
        } = slow.command
        else {
            panic!("expected archcar fast --off");
        };
        assert_eq!(session_id, 7);
        assert!(off);

        let permission =
            try_parse(["archductor", "archcar", "permission-mode", "7", "default"]).unwrap();
        let Command::Archcar {
            command: ArchcarCommand::PermissionMode { session_id, mode },
        } = permission.command
        else {
            panic!("expected archcar permission-mode");
        };
        assert_eq!(session_id, 7);
        assert_eq!(mode, "default");
    }

    #[test]
    fn cli_archcar_interrupt_parses_session_id() {
        let cli = try_parse(["archductor", "archcar", "interrupt", "7"]).unwrap();

        let Command::Archcar {
            command: ArchcarCommand::Interrupt { session_id },
        } = cli.command
        else {
            panic!("expected archcar interrupt");
        };

        assert_eq!(session_id, 7);
    }

    #[test]
    fn cli_archcar_messages_reads_thread_messages() {
        let cli = try_parse(["archductor", "archcar", "messages", "42"]).unwrap();

        let Command::Archcar {
            command: ArchcarCommand::Messages { thread_id },
        } = cli.command
        else {
            panic!("expected archcar messages");
        };

        assert_eq!(thread_id, 42);
    }

    #[test]
    fn cli_archcar_queue_parses_shared_archcar_queue_commands() {
        let add = try_parse([
            "archductor",
            "archcar",
            "queue",
            "add",
            "42",
            "--kind",
            "review-prompt",
            "--session-kind",
            "claude",
            "--visible-input",
            "Review staged comments",
            "address",
            "comments",
        ])
        .unwrap();
        let Command::Archcar {
            command:
                ArchcarCommand::Queue {
                    command:
                        ArchcarQueueCommand::Add {
                            thread_id,
                            kind,
                            session_kind,
                            visible_input,
                            input,
                        },
                },
        } = add.command
        else {
            panic!("expected archcar queue add");
        };
        assert_eq!(thread_id, 42);
        assert_eq!(kind, CliArchcarInputKind::ReviewPrompt);
        assert_eq!(session_kind, SessionKind::CLAUDE);
        assert_eq!(visible_input.as_deref(), Some("Review staged comments"));
        assert_eq!(input, vec!["address".to_owned(), "comments".to_owned()]);

        let list = try_parse(["archductor", "archcar", "queue", "list", "42"]).unwrap();
        let Command::Archcar {
            command:
                ArchcarCommand::Queue {
                    command: ArchcarQueueCommand::List { thread_id },
                },
        } = list.command
        else {
            panic!("expected archcar queue list");
        };
        assert_eq!(thread_id, 42);

        let remove = try_parse(["archductor", "archcar", "queue", "remove", "99"]).unwrap();
        let Command::Archcar {
            command:
                ArchcarCommand::Queue {
                    command: ArchcarQueueCommand::Remove { queue_id },
                },
        } = remove.command
        else {
            panic!("expected archcar queue remove");
        };
        assert_eq!(queue_id, 99);
    }

    #[test]
    fn cli_archcar_provider_interactions_parse_commands() {
        let list = try_parse([
            "archductor",
            "archcar",
            "interactions",
            "list",
            "--thread-id",
            "42",
            "--all",
        ])
        .unwrap();
        let Command::Archcar {
            command:
                ArchcarCommand::Interactions {
                    command: ArchcarInteractionsCommand::List { thread_id, all, .. },
                },
        } = list.command
        else {
            panic!("expected archcar interactions list");
        };
        assert_eq!(thread_id, Some(42));
        assert!(all);

        let answer = try_parse([
            "archductor",
            "archcar",
            "interactions",
            "answer",
            "interaction-1",
            "--answers-json",
            r#"{"scope":"yes"}"#,
        ])
        .unwrap();
        let Command::Archcar {
            command:
                ArchcarCommand::Interactions {
                    command:
                        ArchcarInteractionsCommand::Answer {
                            interaction_id,
                            answers_json,
                        },
                },
        } = answer.command
        else {
            panic!("expected archcar interactions answer");
        };
        assert_eq!(interaction_id, "interaction-1");
        assert_eq!(
            parse_answers_json(&answers_json).unwrap(),
            vec![InteractionAnswer {
                question_id: "scope".to_owned(),
                values: vec!["yes".to_owned()],
            }]
        );

        let always = try_parse([
            "archductor",
            "archcar",
            "interactions",
            "allow",
            "interaction-1",
            "--always",
        ])
        .unwrap();
        assert!(matches!(
            always.command,
            Command::Archcar {
                command: ArchcarCommand::Interactions {
                    command: ArchcarInteractionsCommand::Allow { always: true, .. }
                }
            }
        ));
    }

    #[test]
    fn archcar_interactions_allow_always_is_rejected_until_persistence_exists() {
        assert_eq!(
            archcar_allow_resolution(true).unwrap_err().to_string(),
            "--always is not supported yet; run allow without --always for a one-time approval"
        );
    }

    #[test]
    fn provider_interactions_render_concise_lines_without_raw_payload() {
        let interaction = provider_interaction_fixture();
        let concise = render_provider_interactions(std::slice::from_ref(&interaction), false);
        let detail = render_provider_interactions(&[interaction], true);

        assert!(concise.contains("interaction-1 provider=claude kind=question status=pending"));
        assert!(concise.contains("Need input: Pick a scope"));
        assert!(!concise.contains("\"secret\""));
        assert!(detail.contains("request="));
        assert!(detail.contains("\"secret\""));
    }

    #[test]
    fn cli_session_send_accepts_provider_thread_and_message() {
        let cli = try_parse([
            "archductor",
            "session",
            "send",
            "berlin",
            "--kind",
            "claude",
            "--thread-id",
            "42",
            "--input-kind",
            "review-prompt",
            "--visible-input",
            "Review selected comments",
            "--timeout-ms",
            "2500",
            "--immediate",
            "fix",
            "the",
            "bug",
        ])
        .unwrap();

        let Command::Session {
            command:
                SessionCommand::Send {
                    workspace,
                    kind,
                    thread_id,
                    input_kind,
                    visible_input,
                    timeout_ms,
                    immediate,
                    message,
                },
        } = cli.command
        else {
            panic!("expected session send");
        };

        assert_eq!(workspace, "berlin");
        assert_eq!(kind, Some(SessionKind::CLAUDE));
        assert_eq!(thread_id, Some(42));
        assert_eq!(input_kind, CliArchcarInputKind::ReviewPrompt);
        assert_eq!(visible_input.as_deref(), Some("Review selected comments"));
        assert_eq!(timeout_ms, 2500);
        assert!(immediate);
        assert_eq!(
            message,
            vec!["fix".to_owned(), "the".to_owned(), "bug".to_owned()]
        );
    }

    #[test]
    fn cli_session_send_keeps_distinct_claude_thread_targets() {
        let first = try_parse([
            "archductor",
            "session",
            "send",
            "berlin",
            "--kind",
            "claude",
            "--thread-id",
            "101",
            "first",
        ])
        .unwrap();
        let second = try_parse([
            "archductor",
            "session",
            "send",
            "berlin",
            "--kind",
            "claude",
            "--thread-id",
            "202",
            "second",
        ])
        .unwrap();

        assert_eq!(
            session_send_thread_target(first),
            Some((101, "first".to_owned()))
        );
        assert_eq!(
            session_send_thread_target(second),
            Some((202, "second".to_owned()))
        );
    }

    #[test]
    fn archcar_terminal_reason_names_the_one_field_that_is_terminal() {
        use archductor_core::session_state::AgentSessionState;
        // Handshake failure: the process status is stale, the state is not.
        assert_eq!(
            archcar_terminal_reason("running", AgentSessionState::Failed),
            "state=failed"
        );
        // The process is gone but the provider state never caught up.
        assert_eq!(
            archcar_terminal_reason("exited", AgentSessionState::Running),
            "status=exited"
        );
    }

    #[test]
    fn session_send_queues_for_a_busy_session_instead_of_waiting() {
        use archductor_core::session_state::AgentSessionState;
        let busy = SessionReadiness {
            ready: false,
            state: AgentSessionState::ToolRunning,
        };
        let idle = SessionReadiness {
            ready: true,
            state: AgentSessionState::WaitingForInput,
        };
        let user = ArchcarInputKind::User;

        assert_eq!(
            session_send_route(&busy, false, &user),
            SessionSendRoute::Queue
        );
        assert_eq!(
            session_send_route(&idle, false, &user),
            SessionSendRoute::Now
        );
        // Steering writes into the running turn.
        assert_eq!(
            session_send_route(&busy, true, &user),
            SessionSendRoute::Now
        );
        assert_eq!(
            session_send_route(&busy, false, &ArchcarInputKind::RawTerminal),
            SessionSendRoute::WaitForReady
        );
        // A session still booting is not busy: its first message waits for it
        // and goes in directly, keeping the first-turn prefix contract. A new
        // Claude session reports this until its transport is up.
        let starting = SessionReadiness {
            ready: false,
            state: AgentSessionState::Starting,
        };
        assert_eq!(
            session_send_route(&starting, false, &user),
            SessionSendRoute::WaitForReady
        );
    }

    fn session_send_thread_target(cli: Cli) -> Option<(i64, String)> {
        let Command::Session {
            command:
                SessionCommand::Send {
                    kind,
                    thread_id,
                    message,
                    ..
                },
        } = cli.command
        else {
            return None;
        };
        if kind == Some(SessionKind::CLAUDE) {
            thread_id.map(|thread_id| (thread_id, message.join(" ")))
        } else {
            None
        }
    }

    #[test]
    fn history_list_render_shows_local_session_rows() {
        let text = render_history_list(&[LocalChatHistorySummary {
            process_id: 9,
            chat_thread_id: None,
            repository_name: "demo".to_owned(),
            workspace_name: "berlin".to_owned(),
            workspace_path: PathBuf::from("/tmp/berlin"),
            agent_type: "Codex".to_owned(),
            status: "exited".to_owned(),
            started_at: "2026-06-21T01:00:00Z".to_owned(),
            updated_at: "2026-06-21T01:05:00Z".to_owned(),
            message_count: 3,
            preview: "fixed tests\nwith detail".to_owned(),
            harness: Some("plan=true".to_owned()),
        }]);

        assert!(text.contains("#9\texited\t2026-06-21T01:05:00Z\tdemo\tberlin\t3 message(s)"));
        assert!(text.contains("fixed tests with detail"));
    }

    #[test]
    fn history_message_render_labels_transcript_roles() {
        let text = render_history_messages(&[
            LocalChatHistoryMessage {
                role: "user".to_owned(),
                content: "run tests".to_owned(),
            },
            LocalChatHistoryMessage {
                role: "agent".to_owned(),
                content: "tests passed".to_owned(),
            },
        ]);

        assert!(text.contains("You\nrun tests\n\n"));
        assert!(text.contains("Agent\ntests passed\n\n"));
    }

    #[test]
    fn archcar_messages_render_projected_provider_events_without_raw_payloads() {
        let text = render_archcar_protocol_messages(&[
            ArchcarMessage {
                id: -1,
                role: "assistant".to_owned(),
                content: "Here is the answer".to_owned(),
                source: "provider_event".to_owned(),
                inline_event: None,
                context_usage: None,
            },
            ArchcarMessage {
                id: -2,
                role: "reasoning".to_owned(),
                content: "Reasoning\nChecking constraints".to_owned(),
                source: "provider_event".to_owned(),
                inline_event: None,
                context_usage: None,
            },
        ]);

        assert!(text.contains("Assistant\nHere is the answer\n\n"));
        assert!(text.contains("Reasoning\nChecking constraints\n\n"));
    }

    #[test]
    fn archcar_message_render_preserves_chat_content_that_starts_with_label() {
        let text = render_archcar_protocol_messages(&[
            ArchcarMessage {
                id: 1,
                role: "user".to_owned(),
                content: "You\nshould keep this heading".to_owned(),
                source: "user_send".to_owned(),
                inline_event: None,
                context_usage: None,
            },
            ArchcarMessage {
                id: -1,
                role: "reasoning".to_owned(),
                content: "Reasoning\nbut projection titles can be stripped".to_owned(),
                source: "provider_event".to_owned(),
                inline_event: None,
                context_usage: None,
            },
        ]);

        assert!(text.contains("You\nYou\nshould keep this heading\n\n"));
        assert!(text.contains("Reasoning\nbut projection titles can be stripped\n\n"));
    }

    #[test]
    fn message_text_or_stdin_rejects_blank_positional_message() {
        let err = message_text_or_stdin(vec!["   ".to_owned(), "\t".to_owned()]).unwrap_err();

        assert!(err.to_string().contains("message is required"));
    }

    #[test]
    fn linked_directory_render_lists_target_and_context_link() {
        let text = render_linked_directories(&[LinkedDirectory {
            id: 1,
            workspace_id: 10,
            workspace_name: "frontend".to_owned(),
            workspace_path: PathBuf::from("/tmp/frontend"),
            target_workspace_id: 11,
            target_workspace_name: "backend".to_owned(),
            target_workspace_path: PathBuf::from("/tmp/backend"),
            link_path: PathBuf::from("/tmp/frontend/.context/linked-directories/backend"),
            created_at: "2026-06-21T12:00:00Z".to_owned(),
        }]);

        assert_eq!(
            text,
            "backend\t/tmp/backend\t/tmp/frontend/.context/linked-directories/backend\n"
        );
    }

    #[test]
    fn cli_rejects_removed_internal_run_codex_session_command() {
        let parse = try_parse(["archductor", "internal", "run-codex-session", "demo"]);

        assert!(parse.is_err());
    }

    #[test]
    fn server_mode_detection_ignores_gtk_trailing_archcar_serve() {
        assert!(should_run_archcar_server_mode([
            "archductor",
            "--archcar-serve"
        ]));
        assert!(!should_run_archcar_server_mode([
            "archductor",
            "gtk",
            "--archcar-serve"
        ]));
    }

    #[test]
    fn cli_parses_workspace_delete_cleanup_flags() {
        let parse = try_parse([
            "archductor",
            "workspace",
            "delete",
            "berlin",
            "--remove-worktree",
            "--delete-branch",
        ])
        .unwrap();

        match parse.command {
            Command::Workspace {
                command:
                    WorkspaceCommand::Delete {
                        name,
                        keep_worktree,
                        keep_branch,
                        ..
                    },
            } => {
                assert_eq!(name, "berlin");
                assert!(!keep_worktree);
                // The worktree and the branch both go unless asked otherwise;
                // the old opt-in flags are accepted and mean nothing new.
                assert!(!keep_branch);
            }
            other => panic!("unexpected command: {other:?}"),
        }
    }

    #[test]
    fn workspace_delete_promises_kept_commits_only_when_the_branch_stays() {
        assert_eq!(discarded_changes_message(Some(0), "lc/berlin", true), None);
        assert_eq!(
            discarded_changes_message(Some(2), "lc/berlin", false).as_deref(),
            Some("Discarded 2 uncommitted change(s); commits on lc/berlin are kept")
        );
        // The default delete takes the branch with it: no promise about it.
        for message in [
            discarded_changes_message(Some(2), "lc/berlin", true),
            discarded_changes_message(None, "lc/berlin", true),
        ] {
            let message = message.unwrap();
            assert!(message.contains("discarded") || message.starts_with("Discarded"));
            assert!(!message.contains("kept"), "{message}");
            assert!(!message.contains("lc/berlin"), "{message}");
        }
    }

    #[test]
    fn cli_workspace_delete_keeps_the_branch_only_when_asked() {
        let bare = try_parse(["archductor", "workspace", "delete", "berlin"]).unwrap();
        let kept = try_parse([
            "archductor",
            "workspace",
            "delete",
            "berlin",
            "--keep-branch",
        ])
        .unwrap();
        let keep_branch_of = |parse: Cli| match parse.command {
            Command::Workspace {
                command: WorkspaceCommand::Delete { keep_branch, .. },
            } => keep_branch,
            other => panic!("unexpected command: {other:?}"),
        };

        assert!(!keep_branch_of(bare));
        assert!(keep_branch_of(kept));
        // Contradicting itself is a usage error, not a silent winner.
        assert!(try_parse([
            "archductor",
            "workspace",
            "delete",
            "berlin",
            "--keep-branch",
            "--delete-branch",
        ])
        .is_err());
    }

    #[test]
    fn cli_workspace_delete_keep_worktree_conflicts_with_remove_worktree() {
        assert!(try_parse([
            "archductor",
            "workspace",
            "delete",
            "berlin",
            "--keep-worktree",
        ])
        .is_ok());
        assert!(try_parse([
            "archductor",
            "workspace",
            "delete",
            "berlin",
            "--keep-worktree",
            "--remove-worktree",
        ])
        .is_err());
    }

    #[test]
    fn cli_parses_workspace_branch_actions() {
        let parse = try_parse([
            "archductor",
            "workspace",
            "branch",
            "berlin",
            "checkout",
            "lc/next",
        ])
        .unwrap();

        match parse.command {
            Command::Workspace {
                command:
                    WorkspaceCommand::Branch {
                        workspace,
                        command: WorkspaceBranchCommand::Checkout { branch },
                    },
            } => {
                assert_eq!(workspace, "berlin");
                assert_eq!(branch, "lc/next");
            }
            other => panic!("unexpected command: {other:?}"),
        }
    }

    #[test]
    fn cli_parses_workspace_duplicate_branch() {
        let parse = try_parse([
            "archductor",
            "workspace",
            "duplicate",
            "berlin",
            "oslo",
            "--branch",
            "lc/oslo",
        ])
        .unwrap();

        match parse.command {
            Command::Workspace {
                command:
                    WorkspaceCommand::Duplicate {
                        name,
                        new_name,
                        branch,
                    },
            } => {
                assert_eq!(name, "berlin");
                assert_eq!(new_name, "oslo");
                assert_eq!(branch.as_deref(), Some("lc/oslo"));
            }
            other => panic!("unexpected command: {other:?}"),
        }
    }

    #[test]
    fn cli_parses_workspace_timeline_filter() {
        let parse = try_parse([
            "archductor",
            "workspace",
            "timeline",
            "berlin",
            "--kind",
            "branch.renamed",
        ])
        .unwrap();

        match parse.command {
            Command::Workspace {
                command: WorkspaceCommand::Timeline { workspace, kind },
            } => {
                assert_eq!(workspace, "berlin");
                assert_eq!(kind.as_deref(), Some("branch.renamed"));
            }
            other => panic!("unexpected command: {other:?}"),
        }
    }

    #[test]
    fn timeline_render_outputs_append_only_rows() {
        let text = render_workspace_timeline(&[WorkspaceTimelineEvent {
            id: 7,
            workspace_id: 2,
            workspace_name: "berlin".to_owned(),
            kind: "branch.renamed".to_owned(),
            summary: "Renamed branch lc/a to lc/b".to_owned(),
            created_at: "2026-07-09T12:00:00Z".to_owned(),
        }]);

        assert_eq!(
            text,
            "#7\t2026-07-09T12:00:00Z\tbranch.renamed\tRenamed branch lc/a to lc/b\n"
        );
    }

    fn provider_interaction_fixture() -> ProviderInteractionRecord {
        ProviderInteractionRecord {
            id: "interaction-1".to_owned(),
            provider_key: "claude".to_owned(),
            workspace: "berlin".to_owned(),
            thread_id: 42,
            session_id: 7,
            native_session_id: Some("claude-session-1".to_owned()),
            native_id: "toolu-1".to_owned(),
            kind: archductor_core::archcar::harness_contract::ProviderInteractionKind::UserQuestion,
            title: "Need input".to_owned(),
            detail: "Pick a scope".to_owned(),
            questions: vec![
                archductor_core::archcar::harness_contract::InteractionQuestion {
                    id: "scope".to_owned(),
                    header: "Scope".to_owned(),
                    question: "Pick a scope".to_owned(),
                    options: ["yes", "no"]
                        .into_iter()
                        .map(|label| {
                            archductor_core::archcar::harness_contract::InteractionOption {
                                label: label.to_owned(),
                                description: String::new(),
                            }
                        })
                        .collect(),
                    allow_other: false,
                    multi_select: false,
                },
            ],
            auto_resolution_ms: None,
            plan_path: None,
            native_request: serde_json::json!({"secret": "raw"}),
            request_fingerprint: "fingerprint".to_owned(),
            status: archductor_core::provider_interactions::ProviderInteractionStatus::Pending,
            resolution: None,
            native_response: None,
            error: None,
            created_at: "1".to_owned(),
            resolved_at: None,
            consumed_at: None,
        }
    }
}
