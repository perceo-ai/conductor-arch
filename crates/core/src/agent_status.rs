//! What every agent on the board is actually doing, for `archductor status`.
//!
//! The `processes` table is not a liveness signal on its own: a Claude
//! transport restart used to spawn a new process without recording its PID, so
//! a live agent could sit on a dead PID (and a dead one on a live PID), and the
//! status line's "stopped" was the run script's state, never the agent's. The
//! report here asks the daemon, which holds the child process, whether each
//! session is alive, falls back to the PID only when the daemon cannot answer,
//! and reads activity and outcomes from the provider stream itself.

use std::collections::BTreeMap;
use std::path::Path;
use std::time::UNIX_EPOCH;

use anyhow::Result;
use serde::Serialize;

use crate::chat_transcript::{
    build_chat_transcript, current_tool, last_outcome, latest_pr_url, rfc3339_from_ms, EntryKind,
    TranscriptOptions, TranscriptTurn, TurnOutcome,
};
use crate::provider_events::{ProviderEventRecord, ProviderEventStore};
use crate::provider_interactions::ProviderInteractionStore;
use crate::session_state::AgentSessionState;
use crate::turn_stop::TurnStopCause;
use crate::workspace::{
    ChatThreadRecord, ProcessRecord, ProcessStatus, WorkspaceStatusLine, WorkspaceStore,
};

/// Version of the `status --json` document. Bump on any breaking change.
pub const STATUS_SCHEMA_VERSION: u32 = 2;

/// Stopped sessions listed per workspace beyond the live ones, newest first.
const STOPPED_SESSIONS_PER_WORKSPACE: usize = 3;

/// Sessions the stopped-session cap in `session_reports` must never drop,
/// because something is explicitly watching them. Bypasses the cap only —
/// it is not a larger cap, and archived-workspace pruning is unaffected.
#[derive(Debug, Default, Clone)]
pub struct WatchedIds {
    pub workspaces: std::collections::HashSet<String>,
    pub threads: std::collections::HashSet<i64>,
}

/// Read-only caches and scope [`collect_status_with_facts`] may consult
/// instead of deriving inline. `StatusFacts::default()` is the plain board:
/// no caches, nothing watched.
#[derive(Debug, Default, Clone, Copy)]
pub struct StatusFacts<'a> {
    pub git_facts: Option<&'a crate::git_facts::GitFactCache>,
    pub transcripts: Option<&'a TranscriptFactsMemo>,
    /// `None` is the same as an empty set.
    pub watched: Option<&'a WatchedIds>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentActivity {
    /// Alive and mid-turn: thinking, streaming, or running a tool. Excludes
    /// sessions reported as `Stalled`; a client counting working agents must
    /// add those back if it wants every mid-turn agent.
    Working,
    /// Alive and mid-turn, but nothing observable has happened for longer than
    /// the stall threshold: suspected stuck, not proven. A long silent tool
    /// (a 15-minute build) trips it, so clients should present it as "might
    /// be stuck", not "stuck".
    Stalled,
    /// Alive and blocked on a human: a permission prompt, a question, a plan to
    /// approve, or a fresh session that has not been given a task.
    AwaitingInput,
    /// The last turn completed successfully; the agent is idle or has exited.
    Finished,
    /// The last turn ended in an error, or the daemon marked the session failed.
    Failed,
    /// Not running, and the last turn did not finish (killed, interrupted, or
    /// never started).
    Stopped,
}

impl AgentActivity {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Working => "working",
            Self::Stalled => "stalled",
            Self::AwaitingInput => "awaiting_input",
            Self::Finished => "finished",
            Self::Failed => "failed",
            Self::Stopped => "stopped",
        }
    }

    /// Which state a workspace with several agents reports: the one that most
    /// needs an operator.
    fn urgency(self) -> u8 {
        match self {
            Self::AwaitingInput => 4,
            Self::Failed | Self::Stalled => 3,
            Self::Working => 2,
            Self::Finished => 1,
            Self::Stopped => 0,
        }
    }
}

/// The daemon's view of one session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LiveProbe {
    pub alive: bool,
    pub runtime_state: Option<AgentSessionState>,
}

/// Whether a session the daemon holds has ended, given its status string and
/// runtime state. Shared by the CLI (which asks the daemon over the socket)
/// and the daemon (which answers about its own sessions directly).
pub fn session_is_terminal(status: &str, runtime_state: AgentSessionState) -> bool {
    status != "running"
        || matches!(
            runtime_state,
            AgentSessionState::Interrupted
                | AgentSessionState::Failed
                | AgentSessionState::Exited
                | AgentSessionState::Archived
        )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LivenessSource {
    /// The daemon that owns the child process answered.
    Daemon,
    /// The daemon was unreachable; the recorded PID was checked instead.
    Pid,
}

pub fn derive_activity(
    alive: bool,
    runtime_state: Option<AgentSessionState>,
    pending_interactions: usize,
    last_turn: Option<TurnOutcome>,
) -> AgentActivity {
    let by_outcome = |unfinished| match last_turn {
        Some(TurnOutcome::Success) => AgentActivity::Finished,
        Some(TurnOutcome::Failed) => AgentActivity::Failed,
        _ => unfinished,
    };
    // A session the daemon marked failed is failed even though it is no longer
    // alive and its last turn may have succeeded: the session-level failure
    // outranks the last turn's outcome.
    if runtime_state == Some(AgentSessionState::Failed) {
        return AgentActivity::Failed;
    }
    if !alive {
        return by_outcome(AgentActivity::Stopped);
    }
    if pending_interactions > 0 {
        return AgentActivity::AwaitingInput;
    }
    match runtime_state {
        Some(
            AgentSessionState::Starting
            | AgentSessionState::Running
            | AgentSessionState::Streaming
            | AgentSessionState::ToolRunning,
        ) => AgentActivity::Working,
        // Only the PID was checked: an open turn means work in progress.
        None if last_turn == Some(TurnOutcome::Running) => AgentActivity::Working,
        _ => by_outcome(AgentActivity::AwaitingInput),
    }
}

/// Promote a working session to `Stalled` once it has shown no progress for
/// `stall_threshold_seconds`. Only a daemon probe counts: the PID fallback
/// (daemon unreachable, e.g. mid-restart) gives no basis to call anything
/// stuck, and an absent idle time is "unknown", not "long".
pub fn stall_if_idle(
    activity: AgentActivity,
    source: LivenessSource,
    idle_seconds: Option<u64>,
    stall_threshold_seconds: u64,
) -> AgentActivity {
    let past_threshold = idle_seconds.is_some_and(|idle| idle >= stall_threshold_seconds);
    if activity == AgentActivity::Working && source == LivenessSource::Daemon && past_threshold {
        AgentActivity::Stalled
    } else {
        activity
    }
}

pub fn idle_seconds(last_activity_ms: u64, now_ms: u64) -> u64 {
    now_ms.saturating_sub(last_activity_ms) / 1000
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SessionReport {
    pub session_id: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thread_id: Option<i64>,
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    pub alive: bool,
    pub liveness_source: LivenessSource,
    pub state: AgentActivity,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_activity: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub idle_seconds: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub current_tool: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub turn_outcome: Option<TurnOutcome>,
    pub turns: usize,
    pub pending_interactions: usize,
    pub queued_inputs: usize,
    /// Why the newest turn failed, on one line.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub failure: Option<String>,
    /// How full the chat's context is, 0 to 100, once the agent has said.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub context_percent: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pr_url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PullRequestReport {
    pub number: i64,
    pub state: String,
    pub url: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub checks: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WorkspaceReport {
    pub workspace: String,
    pub repository: String,
    pub status: String,
    pub branch: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub has_upstream: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ahead: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub behind: Option<usize>,
    pub additions: usize,
    pub deletions: usize,
    pub open_todos: usize,
    /// The workspace run script, not an agent: `running` or `stopped`.
    pub run_script: String,
    /// The most urgent agent state in the workspace; absent with no agents.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub state: Option<AgentActivity>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pr: Option<PullRequestReport>,
    /// The workspace PR, else the newest PR link an agent produced.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pr_url: Option<String>,
    pub sessions: Vec<SessionReport>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StatusReport {
    pub schema_version: u32,
    pub generated_at: String,
    pub workspaces: Vec<WorkspaceReport>,
}

/// Build the board report. `probe` asks the daemon about one session and
/// returns `None` when the daemon cannot answer, in which case the recorded
/// PID is checked.
pub fn collect_status(
    store: &WorkspaceStore,
    db_path: &Path,
    only_workspace: Option<&str>,
    now_ms: u64,
    probe: &mut dyn FnMut(&ProcessRecord) -> Option<LiveProbe>,
) -> Result<StatusReport> {
    collect_status_with_facts(
        store,
        db_path,
        only_workspace,
        now_ms,
        probe,
        StatusFacts::default(),
    )
}

/// As [`collect_status`], reading the git-derived fields from `facts.git_facts`
/// rather than deriving them, when a cache is supplied.
///
/// Deriving costs about six git subprocesses per active workspace. A one-shot
/// CLI invocation pays that once and is welcome to; the daemon's attention
/// sweep runs for every workspace on the board, unattended, on a three-second
/// cache — so it is the caller that most needs to not pay it. Passing `None`
/// keeps the old inline behaviour.
///
/// `facts.transcripts` does the same for the per-session half: with it, a thread
/// whose events have not changed since the last sweep is not re-read or
/// re-parsed. Only the daemon may pass one — see [`TranscriptFactsMemo`].
///
/// Sessions in `facts.watched` are always reported, even past the
/// stopped-session cap; leave it `None` for the plain board.
pub fn collect_status_with_facts(
    store: &WorkspaceStore,
    db_path: &Path,
    only_workspace: Option<&str>,
    now_ms: u64,
    probe: &mut dyn FnMut(&ProcessRecord) -> Option<LiveProbe>,
    facts: StatusFacts<'_>,
) -> Result<StatusReport> {
    let StatusFacts {
        git_facts,
        transcripts,
        watched,
    } = facts;
    let unwatched = WatchedIds::default();
    let watched = watched.unwrap_or(&unwatched);
    let events = ProviderEventStore::new(db_path);
    // Every pending ask on the board in one read, rather than a connection
    // and a query per session. A failed read counts as none, as it always has.
    let mut pending = BTreeMap::<i64, usize>::new();
    for ask in ProviderInteractionStore::new(db_path.to_path_buf())
        .list(None, true)
        .unwrap_or_default()
    {
        *pending.entry(ask.thread_id).or_default() += 1;
    }
    // Resolved once per sweep: `cache_for` canonicalizes the path and takes a
    // process-wide lock.
    let transcripts = transcripts.map(|memo| (memo, crate::projection_cache::cache_for(db_path)));
    let sources = TranscriptSources {
        events: &events,
        memo: transcripts
            .as_ref()
            .map(|(memo, projections)| (*memo, projections.as_ref())),
    };
    let mut workspaces = Vec::new();
    let lines = match git_facts {
        Some(cache) => {
            let mut lines = store.list_status_without_git()?;
            for line in &mut lines {
                crate::git_facts::fill_status_line_from_facts(line, cache, |name| {
                    store.stored_git_facts(name).ok().flatten()
                });
            }
            lines
        }
        None => store.list_status()?,
    };
    for line in lines {
        if only_workspace.is_some_and(|name| name != line.workspace.name) {
            continue;
        }
        let sessions = session_reports(store, &sources, &pending, &line, now_ms, probe, watched)?;
        workspaces.push(workspace_report(line, sessions));
    }
    if let Some(name) = only_workspace {
        anyhow::ensure!(!workspaces.is_empty(), "workspace {name} not found");
    }
    Ok(StatusReport {
        schema_version: STATUS_SCHEMA_VERSION,
        generated_at: rfc3339_from_ms(now_ms),
        workspaces,
    })
}

fn workspace_report(line: WorkspaceStatusLine, sessions: Vec<SessionReport>) -> WorkspaceReport {
    let state = sessions
        .iter()
        .map(|session| session.state)
        .max_by_key(|state| state.urgency());
    let pr = line.pull_request.as_ref().map(|pr| PullRequestReport {
        number: pr.number,
        state: pr.state.clone(),
        url: pr.url.clone(),
        checks: pr.checks_state.clone(),
    });
    let pr_url = pr
        .as_ref()
        .map(|pr| pr.url.clone())
        .or_else(|| sessions.iter().find_map(|s| s.pr_url.clone()));
    let push = line.branch_push_state.as_ref();
    WorkspaceReport {
        workspace: line.workspace.name,
        repository: line.repository_name,
        status: line.workspace.status,
        branch: line.workspace.branch,
        has_upstream: push.map(|p| p.has_upstream),
        ahead: push.filter(|p| p.has_upstream).map(|p| p.ahead),
        behind: push.filter(|p| p.has_upstream).map(|p| p.behind),
        additions: line.diff_additions,
        deletions: line.diff_deletions,
        open_todos: line.open_todos,
        run_script: if line.run_running {
            "running"
        } else {
            "stopped"
        }
        .to_owned(),
        state,
        pr,
        pr_url,
        sessions,
    }
}

fn session_reports(
    store: &WorkspaceStore,
    sources: &TranscriptSources<'_>,
    pending: &BTreeMap<i64, usize>,
    line: &WorkspaceStatusLine,
    now_ms: u64,
    probe: &mut dyn FnMut(&ProcessRecord) -> Option<LiveProbe>,
    watched: &WatchedIds,
) -> Result<Vec<SessionReport>> {
    let workspace = &line.workspace;
    let threads = store
        .list_chat_threads(&workspace.name)?
        .into_iter()
        .map(|thread| (thread.id, thread))
        .collect::<BTreeMap<_, _>>();
    // The newest session of each agent chat: older ones were replaced.
    let mut newest = BTreeMap::<i64, ProcessRecord>::new();
    for process in store.list_sessions(&workspace.name)? {
        let Some(thread_id) = process.chat_thread_id else {
            continue;
        };
        if newest
            .get(&thread_id)
            .is_none_or(|kept| kept.id < process.id)
        {
            newest.insert(thread_id, process);
        }
    }

    // Live agents always; the rest only while the workspace is in use, and
    // only the most recent few, so an old workspace does not flood the output.
    //
    // Decided before any events are read: reading and parsing a session's
    // whole history only to drop the report was most of `status`'s time on a
    // database with long, finished chats.
    let archived = workspace.status == "archived";
    let mut newest = newest.into_iter().collect::<Vec<_>>();
    newest.sort_by_key(|(_, process)| std::cmp::Reverse(process.id));
    let mut stopped = 0;
    let mut reports = Vec::new();
    for (thread_id, process) in newest {
        let live = probe(&process);
        let alive = match live {
            Some(live) => live.alive,
            None => {
                process.status == ProcessStatus::Running
                    && crate::platform::process_alive(process.pid)
            }
        };
        if !alive {
            stopped += 1;
            if archived {
                continue;
            }
            // A watched chat must stay visible however many newer sessions
            // stopped after it, or its watcher never sees it exit.
            let always_keep = watched.threads.contains(&thread_id)
                || watched.workspaces.contains(workspace.name.as_str());
            if stopped > STOPPED_SESSIONS_PER_WORKSPACE && !always_keep {
                continue;
            }
        }
        // The first look reuses the answer just taken; a second look, when
        // `read_session` needs one, asks again.
        let mut first = Some(live);
        let mut probe_once = |process: &ProcessRecord| match first.take() {
            Some(live) => live,
            None => probe(process),
        };
        let (live, facts) = read_session_facts(
            &process,
            &mut probe_once,
            sources,
            thread_id,
            &workspace.path,
        )?;
        reports.push(session_report_from_facts(
            store,
            &process,
            threads.get(&thread_id),
            live,
            &facts,
            pending.get(&thread_id).copied().unwrap_or(0),
            now_ms,
        ));
    }
    Ok(reports)
}

/// The daemon's answer and the events it goes with, from [`read_session`].
pub struct SessionRead {
    pub live: Option<LiveProbe>,
    pub records: Vec<ProviderEventRecord>,
    pub turns: Vec<TranscriptTurn>,
}

/// Reads a session's daemon state and its events so they agree about the turn
/// boundary. The two live in different places and cannot be read at one moment,
/// so this leans on the order session loops write them in.
///
/// At a turn's end the loop persists the terminal event, then marks ready. So
/// the daemon is asked first: events read after a ready answer hold that turn's
/// end. The other way round, events from before the turn ended meet the ready
/// mark that came after it, and a finished turn reports as `AwaitingInput`.
///
/// At a turn's start the loop marks busy, then persists the input. So an idle
/// answer followed by an open turn can be a send that landed between the two
/// reads, and both are read once more: the second answer sees that busy mark,
/// or, if the turn has ended by then, the second events see its end. A second
/// look that still pairs idle with an open turn is a turn that never recorded
/// an end, and stands. Only another turn opening inside the second look, after
/// a whole turn inside the first, could still mislead it.
pub fn read_session(
    process: Option<&ProcessRecord>,
    probe: &mut dyn FnMut(&ProcessRecord) -> Option<LiveProbe>,
    events: &ProviderEventStore,
    thread_id: i64,
    options: &TranscriptOptions<'_>,
) -> Result<SessionRead> {
    let mut read = || -> Result<SessionRead> {
        let live = process.and_then(&mut *probe);
        let records = events.list_for_chat_thread(thread_id)?;
        let turns = build_chat_transcript(&records, options);
        Ok(SessionRead {
            live,
            records,
            turns,
        })
    };
    let first = read()?;
    if idle_with_an_open_turn(&first) {
        return read();
    }
    Ok(first)
}

fn idle_with_an_open_turn(read: &SessionRead) -> bool {
    idle_with_open_outcome(read.live, last_outcome(&read.turns))
}

fn idle_with_open_outcome(live: Option<LiveProbe>, last_turn: Option<TurnOutcome>) -> bool {
    last_turn == Some(TurnOutcome::Running)
        && live.is_some_and(|live| {
            derive_activity(live.alive, live.runtime_state, 0, last_turn)
                == AgentActivity::AwaitingInput
        })
}

/// Everything a [`SessionReport`] takes from a thread's transcript.
///
/// Building the transcript means reading every event the thread ever recorded
/// and parsing both JSON blobs on each: hundreds of milliseconds for one long
/// chat. These few values are all the report keeps of it, which is what makes
/// them worth memoizing across sweeps.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TranscriptFacts {
    /// The newest event's time; `None` for a thread with no events.
    last_event_ms: Option<u64>,
    turns: usize,
    outcome: Option<TurnOutcome>,
    /// The running tool, if the newest turn is open. Only shown while the
    /// session is working, which is decided later, against the live probe.
    current_tool: Option<String>,
    /// What the agent said went wrong, when the newest turn failed.
    failure: Option<String>,
    pr_url: Option<String>,
}

impl TranscriptFacts {
    fn from_transcript(records: &[ProviderEventRecord], turns: &[TranscriptTurn]) -> Self {
        Self {
            last_event_ms: records.iter().map(|record| record.occurred_at_ms).max(),
            turns: turns.len(),
            outcome: last_outcome(turns),
            current_tool: current_tool(turns),
            failure: failure(turns),
            pr_url: latest_pr_url(turns),
        }
    }

    fn read(events: &ProviderEventStore, thread_id: i64, workspace_root: &Path) -> Result<Self> {
        let records = events.list_for_chat_thread(thread_id)?;
        let turns = build_chat_transcript(
            &records,
            &TranscriptOptions {
                workspace_root: Some(workspace_root),
                include_thinking: false,
                full: false,
            },
        );
        Ok(Self::from_transcript(&records, &turns))
    }
}

/// The last error of the newest turn, on one line, if that turn failed. The
/// transcript has already shortened it and taken its secrets out.
///
/// A tool call that failed, or a subagent's error, is not why the turn did,
/// and a tool call's text still has its secrets.
fn failure(turns: &[TranscriptTurn]) -> Option<String> {
    let turn = turns.last()?;
    if turn.outcome != TurnOutcome::Failed {
        return None;
    }
    let error = turn
        .entries
        .iter()
        .rev()
        .find(|entry| entry.kind == EntryKind::Error && !entry.from_tool && !entry.nested)?;
    let line = error.text.split_whitespace().collect::<Vec<_>>().join(" ");
    // How a turn's own result is titled says nothing about what went wrong.
    let line = line.strip_prefix("Turn result: ").unwrap_or(&line);
    (!line.is_empty()).then(|| line.to_owned())
}

/// Why the chat's newest turn failed. A reason the service recognised is
/// clearer than the agent's own words, which are the next best.
fn failure_reason(
    store: &WorkspaceStore,
    thread_id: Option<i64>,
    facts: &TranscriptFacts,
    now_ms: u64,
) -> Option<String> {
    let now = i64::try_from(now_ms / 1000).unwrap_or(i64::MAX);
    thread_id
        .and_then(|id| store.current_chat_stop(id).ok().flatten())
        .filter(|stop| stop.cause != TurnStopCause::Unclear)
        .map(|stop| stop.describe(now))
        .or_else(|| facts.failure.clone())
}

/// The daemon's memo of [`TranscriptFacts`], one entry per chat thread.
///
/// An entry is good for as long as the thread's write generation in the
/// projection cache has not moved. Every provider event the daemon writes
/// bumps it (`RuntimeSessionStore::append_provider_event` →
/// `ProjectionCache::note_record`), and so does every write that goes around
/// that funnel (`ProjectionCache::invalidate`). The chat projection cache
/// already depends on that, so this adds no new invariant.
///
/// It does assume the process holding it is the one writing the events, which
/// is only true of the daemon. A CLI or MCP process sees the daemon's writes
/// in SQLite but never its generation bumps, and would serve stale facts
/// forever — so those pass no memo and read the store every time.
///
/// Entries are a handful of small values per chat thread and are never
/// evicted; a thread that leaves the board simply stops being looked up.
#[derive(Debug, Default)]
pub struct TranscriptFactsMemo {
    entries: std::sync::Mutex<std::collections::HashMap<i64, MemoEntry>>,
}

#[derive(Debug)]
struct MemoEntry {
    generation: u64,
    /// Tool arguments in the transcript are relative to this, so the same
    /// thread read against a different root is a different answer.
    workspace_root: std::path::PathBuf,
    facts: TranscriptFacts,
}

impl TranscriptFactsMemo {
    /// How the last turn of a chat ended, or that it is still running.
    pub(crate) fn last_turn(
        &self,
        db_path: &Path,
        thread_id: i64,
        workspace_root: &Path,
    ) -> Result<Option<TurnOutcome>> {
        let projections = crate::projection_cache::cache_for(db_path);
        let events = ProviderEventStore::new(db_path);
        let facts = self.facts(&projections, &events, thread_id, workspace_root)?;
        Ok(facts.outcome)
    }

    fn facts(
        &self,
        projections: &crate::projection_cache::ProjectionCache,
        events: &ProviderEventStore,
        thread_id: i64,
        workspace_root: &Path,
    ) -> Result<TranscriptFacts> {
        // Noted before the read and checked again after it, as the projection
        // cache does: an event written in between makes what was read stale,
        // and memoizing it under the older generation would hide that write
        // until the next one.
        let generation = projections.write_generation(thread_id);
        if let Some(entry) = self.entries.lock().ok().and_then(|entries| {
            entries.get(&thread_id).and_then(|entry| {
                (entry.generation == generation && entry.workspace_root == workspace_root)
                    .then(|| entry.facts.clone())
            })
        }) {
            return Ok(entry);
        }
        let facts = TranscriptFacts::read(events, thread_id, workspace_root)?;
        if projections.write_generation(thread_id) == generation {
            if let Ok(mut entries) = self.entries.lock() {
                entries.insert(
                    thread_id,
                    MemoEntry {
                        generation,
                        workspace_root: workspace_root.to_path_buf(),
                        facts: facts.clone(),
                    },
                );
            }
        }
        Ok(facts)
    }
}

/// Where a sweep reads transcripts from: the store, through the daemon's memo
/// when it has one.
struct TranscriptSources<'a> {
    events: &'a ProviderEventStore,
    memo: Option<(
        &'a TranscriptFactsMemo,
        &'a crate::projection_cache::ProjectionCache,
    )>,
}

impl TranscriptSources<'_> {
    fn facts(&self, thread_id: i64, workspace_root: &Path) -> Result<TranscriptFacts> {
        match self.memo {
            Some((memo, projections)) => {
                memo.facts(projections, self.events, thread_id, workspace_root)
            }
            None => TranscriptFacts::read(self.events, thread_id, workspace_root),
        }
    }
}

/// [`read_session`], keeping only the [`TranscriptFacts`]. The same ordering
/// argument holds: the daemon is asked first, and an idle answer next to an
/// open turn earns one second look. A memo hit stands in for the events read
/// because a session loop bumps the write generation (inside
/// `append_provider_event`) before it marks the session ready, so a ready
/// answer can never meet a memo entry from before that turn's end.
fn read_session_facts(
    process: &ProcessRecord,
    probe: &mut dyn FnMut(&ProcessRecord) -> Option<LiveProbe>,
    sources: &TranscriptSources<'_>,
    thread_id: i64,
    workspace_root: &Path,
) -> Result<(Option<LiveProbe>, TranscriptFacts)> {
    let mut read = || -> Result<(Option<LiveProbe>, TranscriptFacts)> {
        let live = probe(process);
        let facts = sources.facts(thread_id, workspace_root)?;
        Ok((live, facts))
    };
    let first = read()?;
    if idle_with_open_outcome(first.0, first.1.outcome) {
        return read();
    }
    Ok(first)
}

/// What one session's report is read from.
pub struct SessionSignals<'a> {
    pub process: &'a ProcessRecord,
    pub thread: Option<&'a ChatThreadRecord>,
    /// The daemon's answer, `None` if it could not say. Take it and `records`
    /// from one [`read_session`]: read apart, they can disagree about a turn
    /// boundary.
    pub live: Option<LiveProbe>,
    /// The chat thread's provider events, oldest first.
    pub records: &'a [ProviderEventRecord],
    /// The transcript built from `records`.
    pub turns: &'a [TranscriptTurn],
}

pub fn session_report(
    store: &WorkspaceStore,
    interactions: &ProviderInteractionStore,
    signals: SessionSignals<'_>,
    now_ms: u64,
) -> SessionReport {
    let SessionSignals {
        process,
        thread,
        live,
        records,
        turns,
    } = signals;
    let pending_interactions = process
        .chat_thread_id
        .and_then(|id| interactions.list(Some(id), true).ok())
        .map_or(0, |pending| pending.len());
    session_report_from_facts(
        store,
        process,
        thread,
        live,
        &TranscriptFacts::from_transcript(records, turns),
        pending_interactions,
        now_ms,
    )
}

fn session_report_from_facts(
    store: &WorkspaceStore,
    process: &ProcessRecord,
    thread: Option<&ChatThreadRecord>,
    live: Option<LiveProbe>,
    facts: &TranscriptFacts,
    pending_interactions: usize,
    now_ms: u64,
) -> SessionReport {
    let (alive, runtime_state, source) = match live {
        Some(live) => (live.alive, live.runtime_state, LivenessSource::Daemon),
        None => (
            process.status == ProcessStatus::Running && crate::platform::process_alive(process.pid),
            None,
            LivenessSource::Pid,
        ),
    };
    let thread_id = process.chat_thread_id;
    let last_activity_ms = facts
        .last_event_ms
        .or_else(|| file_modified_ms(&process.log_path));
    let queued_inputs = thread_id
        .and_then(|id| store.list_queued_chat_inputs(id).ok())
        .map_or(0, |queued| queued.len());
    let outcome = facts.outcome;
    let idle = last_activity_ms.map(|ms| idle_seconds(ms, now_ms));
    let state = stall_if_idle(
        derive_activity(alive, runtime_state, pending_interactions, outcome),
        source,
        idle,
        crate::attention::STALL_THRESHOLD_SECONDS,
    );
    SessionReport {
        session_id: process.id,
        thread_id,
        kind: thread
            .map(|thread| thread.provider.clone())
            .unwrap_or_else(|| "agent".to_owned()),
        title: thread.map(|thread| thread.title.clone()),
        alive,
        liveness_source: source,
        state,
        last_activity: last_activity_ms.map(rfc3339_from_ms),
        idle_seconds: idle,
        current_tool: matches!(state, AgentActivity::Working | AgentActivity::Stalled)
            .then(|| facts.current_tool.clone())
            .flatten(),
        turn_outcome: outcome,
        turns: facts.turns,
        pending_interactions,
        queued_inputs,
        failure: (state == AgentActivity::Failed)
            .then(|| failure_reason(store, thread_id, facts, now_ms))
            .flatten(),
        context_percent: thread_id
            .and_then(|id| store.context_usage(id).ok().flatten())
            .and_then(|context| context.percent),
        pr_url: facts.pr_url.clone(),
    }
}

fn file_modified_ms(path: &Path) -> Option<u64> {
    let modified = std::fs::metadata(path).ok()?.modified().ok()?;
    Some(modified.duration_since(UNIX_EPOCH).ok()?.as_millis() as u64)
}

pub fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as u64)
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chat_transcript::tests::{store_claude_records, FINISHED_TURN, MID_TOOL_CALL_TURN};
    use crate::repository::{AddRepository, RepositoryStore};
    use crate::workspace::{CreateWorkspace, SessionKind, SessionLaunch};
    use std::process::Command;

    fn git(repo: &Path, args: &[&str]) {
        let status = Command::new("git")
            .arg("-C")
            .arg(repo)
            .args([
                "-c",
                "user.name=Archductor",
                "-c",
                "user.email=archductor@example.test",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(args)
            .status()
            .unwrap();
        assert!(status.success());
    }

    /// A workspace whose one Claude chat has a session row pointing at a PID
    /// that no longer exists — what a transport restart left behind — and a
    /// stream that stopped mid tool call.
    fn board_with_a_stale_pid(
        temp: &Path,
    ) -> (WorkspaceStore, std::path::PathBuf, ProcessRecord, u64) {
        let repo = temp.join("demo");
        std::fs::create_dir(&repo).unwrap();
        git(&repo, &["init", "--initial-branch", "main"]);
        std::fs::write(repo.join("README.md"), "demo\n").unwrap();
        git(&repo, &["add", "."]);
        git(&repo, &["commit", "-m", "initial"]);
        let db_path = temp.join("state.db");
        RepositoryStore::open(&db_path)
            .unwrap()
            .add(AddRepository {
                name: Some("demo".to_owned()),
                root_path: repo,
                default_branch: Some("main".to_owned()),
                remote_name: "origin".to_owned(),
                workspace_parent_path: Some(temp.join("workspaces")),
            })
            .unwrap();
        let store = WorkspaceStore::open_with_logs(&db_path, temp.join("logs")).unwrap();
        store
            .create(CreateWorkspace {
                repository_name: "demo".to_owned(),
                name: "berlin".to_owned(),
                branch: "lc/berlin".to_owned(),
                base_ref: Some("main".to_owned()),
            })
            .unwrap();
        let thread = store
            .create_chat_thread("berlin", "claude", "Run the tests", None)
            .unwrap();
        let mut exited = Command::new("true").spawn().unwrap();
        let dead_pid = exited.id();
        exited.wait().unwrap();
        let process = store
            .record_session_process_for_thread(
                "berlin",
                thread.id,
                &SessionLaunch {
                    kind: SessionKind::CLAUDE,
                    program: "claude".into(),
                    args: vec!["-p".to_owned()],
                    cwd: temp.to_path_buf(),
                    env: Vec::new(),
                    harness_metadata: None,
                    session_resume_id: None,
                },
                dead_pid,
            )
            .unwrap();
        let base_ms = 1_790_757_000_000;
        let native = format!("{FINISHED_TURN}{MID_TOOL_CALL_TURN}");
        let records = store_claude_records(&db_path, Some(thread.id), &native, base_ms);
        let last_ms = records.iter().map(|r| r.occurred_at_ms).max().unwrap();
        (store, db_path, process, last_ms)
    }

    #[test]
    fn collect_status_reads_cached_git_facts_instead_of_running_git() {
        let temp = tempfile::tempdir().unwrap();
        let (store, db_path, _process, last_ms) = board_with_a_stale_pid(temp.path());
        let cache = crate::git_facts::GitFactCache::default();
        // The worktree's real diff is not this. Anything that shelled out to
        // git would report that instead, so these numbers can only have come
        // from the cache.
        cache.publish(
            "berlin",
            crate::workspace::WorkspaceGitFacts {
                changed_files: 9,
                diff_additions: 123,
                diff_deletions: 45,
                push: Some(crate::workspace::BranchPushState {
                    ahead: 2,
                    behind: 1,
                    has_upstream: true,
                }),
                computed_at_ms: 1,
            },
        );

        let report = collect_status_with_facts(
            &store,
            &db_path,
            None,
            last_ms,
            &mut |_| None,
            StatusFacts {
                git_facts: Some(&cache),
                ..StatusFacts::default()
            },
        )
        .unwrap();

        let workspace = report
            .workspaces
            .iter()
            .find(|w| w.workspace == "berlin")
            .expect("the board lists berlin");
        assert_eq!(workspace.additions, 123);
        assert_eq!(workspace.deletions, 45);
        assert_eq!(workspace.ahead, Some(2));
        assert_eq!(workspace.behind, Some(1));
    }

    #[test]
    fn a_daemon_owned_session_on_a_stale_pid_reports_alive_and_its_running_tool() {
        let temp = tempfile::tempdir().unwrap();
        let (store, db_path, process, last_ms) = board_with_a_stale_pid(temp.path());
        assert!(!crate::platform::process_alive(process.pid));

        let report = collect_status(&store, &db_path, None, last_ms + 42_000, &mut |_| {
            Some(LiveProbe {
                alive: true,
                runtime_state: Some(AgentSessionState::ToolRunning),
            })
        })
        .unwrap();

        let workspace = &report.workspaces[0];
        assert_eq!(workspace.state, Some(AgentActivity::Working));
        assert_eq!(workspace.run_script, "stopped");
        assert_eq!(
            workspace.pr_url.as_deref(),
            Some("https://github.com/perceo/archductor/pull/150")
        );
        let session = &workspace.sessions[0];
        assert_eq!(session.session_id, process.id);
        assert!(session.alive);
        assert_eq!(session.liveness_source, LivenessSource::Daemon);
        assert_eq!(session.state, AgentActivity::Working);
        assert_eq!(session.idle_seconds, Some(42));
        assert_eq!(
            session.last_activity.as_deref(),
            Some(rfc3339_from_ms(last_ms).as_str())
        );
        assert_eq!(
            session.current_tool.as_deref(),
            Some("Bash: cargo clippy --all-targets")
        );
        assert_eq!(session.turn_outcome, Some(TurnOutcome::Running));
        assert_eq!(session.turns, 2);

        let json = serde_json::to_value(&report).unwrap();
        assert_eq!(json["schema_version"], 2);
        assert_eq!(json["workspaces"][0]["sessions"][0]["state"], "working");
    }

    const TURN_RESULT: &str = concat!(
        r#"{"type":"result","subtype":"success","is_error":false,"session_id":"s1","result":"Clean.","duration_ms":900}"#,
        "\n",
    );
    const NEXT_TURN_INPUT: &str = concat!(
        r#"{"type":"user","session_id":"s1","message":{"role":"user","content":[{"type":"text","text":"now ship it"}]}}"#,
        "\n",
    );

    /// Failure this guards: turn start writes the other way round from turn
    /// end, busy mark first and input event second. A send landing between the
    /// probe and the events read met an idle answer and an open turn, and a
    /// turn that had just started read as `awaiting_input`.
    #[test]
    fn a_turn_starting_during_a_status_read_reports_working() {
        let temp = tempfile::tempdir().unwrap();
        let (store, db_path, process, last_ms) = board_with_a_stale_pid(temp.path());
        let base_ms = 1_790_757_000_000;
        let thread = process.chat_thread_id;
        let idle = format!("{FINISHED_TURN}{MID_TOOL_CALL_TURN}{TURN_RESULT}");
        store_claude_records(&db_path, thread, &idle, base_ms);
        let started = format!("{idle}{NEXT_TURN_INPUT}");
        let mut asked = 0;

        let report = collect_status(&store, &db_path, None, last_ms, &mut |_| {
            asked += 1;
            let runtime_state = if asked == 1 {
                store_claude_records(&db_path, thread, &started, base_ms);
                AgentSessionState::WaitingForInput
            } else {
                AgentSessionState::Running
            };
            Some(LiveProbe {
                alive: true,
                runtime_state: Some(runtime_state),
            })
        })
        .unwrap();

        let session = &report.workspaces[0].sessions[0];
        assert_eq!(session.state, AgentActivity::Working);
        assert_eq!(session.turn_outcome, Some(TurnOutcome::Running));
    }

    /// The second look has to read the events again, not only the daemon: a
    /// turn that opens and ends inside one read leaves the second answer idle,
    /// and the first events still show that turn open.
    #[test]
    fn a_whole_turn_inside_a_status_read_reports_finished() {
        let temp = tempfile::tempdir().unwrap();
        let (store, db_path, process, last_ms) = board_with_a_stale_pid(temp.path());
        let base_ms = 1_790_757_000_000;
        let thread = process.chat_thread_id;
        let idle = format!("{FINISHED_TURN}{MID_TOOL_CALL_TURN}{TURN_RESULT}");
        store_claude_records(&db_path, thread, &idle, base_ms);
        let started = format!("{idle}{NEXT_TURN_INPUT}");
        let ended = format!("{started}{TURN_RESULT}");
        let mut asked = 0;

        let report = collect_status(&store, &db_path, None, last_ms, &mut |_| {
            asked += 1;
            let native = if asked == 1 { &started } else { &ended };
            store_claude_records(&db_path, thread, native, base_ms);
            Some(LiveProbe {
                alive: true,
                runtime_state: Some(AgentSessionState::WaitingForInput),
            })
        })
        .unwrap();

        let session = &report.workspaces[0].sessions[0];
        assert_eq!(session.state, AgentActivity::Finished);
        assert_eq!(session.turn_outcome, Some(TurnOutcome::Success));
    }

    /// A turn that never recorded an end, on a session the daemon calls idle,
    /// is not a torn read: the answer stands, after one second look.
    #[test]
    fn an_idle_session_with_a_turn_that_never_ended_awaits_input() {
        let temp = tempfile::tempdir().unwrap();
        let (store, db_path, _, last_ms) = board_with_a_stale_pid(temp.path());
        let mut asked = 0;

        let report = collect_status(&store, &db_path, None, last_ms, &mut |_| {
            asked += 1;
            Some(LiveProbe {
                alive: true,
                runtime_state: Some(AgentSessionState::WaitingForInput),
            })
        })
        .unwrap();

        let session = &report.workspaces[0].sessions[0];
        assert_eq!(session.state, AgentActivity::AwaitingInput);
        assert_eq!(session.turn_outcome, Some(TurnOutcome::Running));
        assert_eq!(asked, 2);
    }

    /// Failure this guards: `status` read the events, then asked the daemon. A
    /// turn that ended between the two paired events with no terminal record
    /// and the loop's ready mark, and a finished turn read as `awaiting_input`.
    /// The probe here ends the turn the way a session loop does -- terminal
    /// event first, ready second -- so it lands in exactly that gap.
    #[test]
    fn a_turn_ending_during_a_status_read_reports_finished_either_side_of_the_late_mark() {
        let temp = tempfile::tempdir().unwrap();
        let (store, db_path, process, last_ms) = board_with_a_stale_pid(temp.path());
        let base_ms = 1_790_757_000_000;
        let ended = format!("{FINISHED_TURN}{MID_TOOL_CALL_TURN}{TURN_RESULT}");
        let mut turn_is_open = true;
        let mut probe = |_: &ProcessRecord| {
            if std::mem::take(&mut turn_is_open) {
                store_claude_records(&db_path, process.chat_thread_id, &ended, base_ms);
            }
            Some(LiveProbe {
                alive: true,
                runtime_state: Some(AgentSessionState::WaitingForInput),
            })
        };

        // Loop's ready mark is in; the daemon's own mark is still held back.
        let before_mark = collect_status(&store, &db_path, None, last_ms, &mut probe).unwrap();
        // The late mark has landed: same runtime state, same answer.
        let after_mark = collect_status(&store, &db_path, None, last_ms, &mut probe).unwrap();

        for report in [before_mark, after_mark] {
            let session = &report.workspaces[0].sessions[0];
            assert_eq!(session.state, AgentActivity::Finished);
            assert_eq!(session.turn_outcome, Some(TurnOutcome::Success));
        }
    }

    #[test]
    fn a_failed_turn_says_why_and_a_recognised_reason_comes_first() {
        let temp = tempfile::tempdir().unwrap();
        let (store, db_path, process, last_ms) = board_with_a_stale_pid(temp.path());
        let thread_id = process.chat_thread_id.unwrap();
        let failed = concat!(
            r#"{"type":"result","subtype":"success","is_error":true,"session_id":"s1","#,
            r#""uuid":"r-failed","result":"API Error: 500\nmade-up detail"}"#,
            "\n"
        );
        let ended = format!("{FINISHED_TURN}{MID_TOOL_CALL_TURN}{failed}");
        store_claude_records(&db_path, Some(thread_id), &ended, 1_790_757_000_000);
        let read = || {
            collect_status(&store, &db_path, None, last_ms, &mut |_| None)
                .unwrap()
                .workspaces[0]
                .sessions[0]
                .clone()
        };
        let session = read();
        assert_eq!(session.state, AgentActivity::Failed);
        assert_eq!(session.context_percent, None);
        assert_eq!(
            session.failure.as_deref(),
            Some("API Error: 500 made-up detail")
        );

        let stop = crate::turn_stop::TurnStop {
            cause: TurnStopCause::SignIn,
            window: None,
            resets_at: None,
            shapes: Vec::new(),
            nothing_done: false,
            not_begun: false,
        };
        store.record_turn_stop(thread_id, &stop).unwrap();
        let fill = crate::chat_usage::ContextFill {
            used: Some(87),
            window: Some(100),
            model: None,
        };
        store.record_context_fill(thread_id, fill).unwrap();
        let session = read();
        assert_eq!(
            session.failure.as_deref(),
            Some("The agent is signed out; sign in again")
        );
        assert_eq!(session.context_percent, Some(87));
    }

    #[test]
    fn a_failed_workers_secrets_do_not_reach_its_managers_chat() {
        use crate::archductors::{
            digest_message, targets_snapshot, transitions, ArchductorTarget, TargetSnapshot,
        };

        let message = |error: &str| {
            let temp = tempfile::tempdir().unwrap();
            let (store, db_path, process, last_ms) = board_with_a_stale_pid(temp.path());
            let failed = serde_json::json!({
                "type": "result", "subtype": "success", "is_error": true,
                "session_id": "s1", "uuid": "r-failed", "result": error,
            });
            let ended = format!("{FINISHED_TURN}{MID_TOOL_CALL_TURN}{failed}\n");
            store_claude_records(&db_path, process.chat_thread_id, &ended, 1_790_757_000_000);
            let report = collect_status(&store, &db_path, None, last_ms, &mut |_| None).unwrap();
            let target = ArchductorTarget::Workspace {
                workspace: report.workspaces[0].workspace.clone(),
            };
            let now = targets_snapshot(&report, &[target]);
            digest_message(&transitions(&TargetSnapshot::new(), &now))
        };
        let url = "https://ada:madeup-password-123456@example.com/demo.git";
        let said = message(&format!(
            "git push {url} failed\nAPI_KEY=madeup-key-2 --token madeup-flag-3 ghp_madeupmadeup4444"
        ));
        assert!(
            said.contains("failed: git push https://[redacted]@example.com/demo.git failed"),
            "{said}"
        );
        assert!(!said.contains("mad"), "{said}");
        // The transcript cuts an error at 160 characters; these addresses
        // lie across that.
        for before in [100, 115, 130, 145, 155] {
            let error = format!("{} {url} {}", "x".repeat(before), "y".repeat(160));
            let said = message(&error);
            assert!(said.contains("chars]"), "it was cut: {said}");
            assert!(!said.contains("ada:") && !said.contains("mad"), "{said}");
        }
    }

    #[test]
    fn a_failed_command_is_not_why_a_turn_failed() {
        let temp = tempfile::tempdir().unwrap();
        let result = r#"{"type":"result","subtype":"success","is_error":true,"session_id":"s1","uuid":"r-failed","result":"the turn's own error"}"#;
        // The command is reported after the turn's own error.
        let command = concat!(
            r#"{"type":"assistant","session_id":"s1","message":{"id":"m5","role":"assistant","content":[{"type":"tool_use","id":"toolu_9","name":"Bash","input":{"command":"curl --token madeup-flag-3"}}]}}"#,
            "\n",
            r#"{"type":"user","session_id":"s1","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"toolu_9","is_error":true,"content":"exit 1"}]}}"#,
            "\n",
        );
        let (_, db_path, process, _) = board_with_a_stale_pid(temp.path());
        let ended = format!("{FINISHED_TURN}{MID_TOOL_CALL_TURN}{result}\n{command}");
        store_claude_records(&db_path, process.chat_thread_id, &ended, 1_790_757_000_000);
        let records = ProviderEventStore::new(&db_path)
            .list_for_chat_thread(process.chat_thread_id.unwrap())
            .unwrap();
        let options = TranscriptOptions {
            workspace_root: None,
            include_thinking: false,
            full: false,
        };
        let mut turns = build_chat_transcript(&records, &options);
        let turn = turns.last_mut().unwrap();
        assert_eq!(turn.outcome, TurnOutcome::Failed);
        let last = turn.entries.last().unwrap();
        assert_eq!(last.kind, EntryKind::Error);
        assert!(last.text.contains("madeup-flag-3"), "{last:?}");
        assert_eq!(failure(&turns).as_deref(), Some("the turn's own error"));

        // Without that error there is no reason to give, whether or not the
        // tool has a name.
        let turn = turns.last_mut().unwrap();
        turn.entries
            .retain(|entry| entry.kind != EntryKind::Error || entry.from_tool);
        assert_eq!(failure(&turns), None);
        for entry in &mut turns.last_mut().unwrap().entries {
            entry.tool = None;
        }
        assert_eq!(failure(&turns), None);
    }

    #[test]
    fn without_the_daemon_a_dead_pid_mid_turn_is_stopped_not_working() {
        let temp = tempfile::tempdir().unwrap();
        let (store, db_path, _, last_ms) = board_with_a_stale_pid(temp.path());

        let report =
            collect_status(&store, &db_path, Some("berlin"), last_ms, &mut |_| None).unwrap();

        let session = &report.workspaces[0].sessions[0];
        assert!(!session.alive);
        assert_eq!(session.liveness_source, LivenessSource::Pid);
        assert_eq!(session.state, AgentActivity::Stopped);
        assert_eq!(session.current_tool, None);
        assert!(collect_status(&store, &db_path, Some("nope"), last_ms, &mut |_| None).is_err());
    }

    #[test]
    fn a_streaming_session_is_never_reported_as_stopped() {
        for state in [
            AgentSessionState::Starting,
            AgentSessionState::Running,
            AgentSessionState::Streaming,
            AgentSessionState::ToolRunning,
        ] {
            for outcome in [
                None,
                Some(TurnOutcome::Running),
                Some(TurnOutcome::Success),
                Some(TurnOutcome::Failed),
            ] {
                assert_eq!(
                    derive_activity(true, Some(state), 0, outcome),
                    AgentActivity::Working,
                    "{state:?} {outcome:?}"
                );
            }
        }
    }

    #[test]
    fn an_idle_live_session_reports_how_its_last_turn_ended() {
        let idle = Some(AgentSessionState::WaitingForInput);
        assert_eq!(
            derive_activity(true, idle, 0, Some(TurnOutcome::Success)),
            AgentActivity::Finished
        );
        assert_eq!(
            derive_activity(true, idle, 0, Some(TurnOutcome::Failed)),
            AgentActivity::Failed
        );
        // Fresh session with nothing to do yet.
        assert_eq!(
            derive_activity(true, idle, 0, None),
            AgentActivity::AwaitingInput
        );
    }

    #[test]
    fn a_pending_permission_prompt_wins_over_everything_while_alive() {
        assert_eq!(
            derive_activity(true, Some(AgentSessionState::ToolRunning), 1, None),
            AgentActivity::AwaitingInput
        );
    }

    #[test]
    fn a_dead_session_is_finished_failed_or_stopped_by_its_last_turn() {
        assert_eq!(
            derive_activity(false, None, 0, Some(TurnOutcome::Success)),
            AgentActivity::Finished
        );
        assert_eq!(
            derive_activity(false, None, 0, Some(TurnOutcome::Failed)),
            AgentActivity::Failed
        );
        // Died mid-turn: its prompt is no longer waiting on anyone.
        assert_eq!(
            derive_activity(false, None, 1, Some(TurnOutcome::Running)),
            AgentActivity::Stopped
        );
        assert_eq!(
            derive_activity(false, None, 0, None),
            AgentActivity::Stopped
        );
    }

    #[test]
    fn a_daemon_failed_session_is_failed_whatever_its_last_turn() {
        // The daemon reports a failed session as not alive; its failure still
        // outranks a last turn that succeeded.
        for alive in [false, true] {
            for outcome in [
                None,
                Some(TurnOutcome::Running),
                Some(TurnOutcome::Success),
                Some(TurnOutcome::Failed),
            ] {
                assert_eq!(
                    derive_activity(alive, Some(AgentSessionState::Failed), 0, outcome),
                    AgentActivity::Failed,
                    "alive={alive} {outcome:?}"
                );
            }
        }
    }

    #[test]
    fn exited_archived_and_interrupted_sessions_still_report_their_last_turn() {
        // The daemon reports every one of these as not alive; unlike Failed,
        // they fall through to how the last turn ended.
        for state in [
            AgentSessionState::Exited,
            AgentSessionState::Archived,
            AgentSessionState::Interrupted,
        ] {
            assert_eq!(
                derive_activity(false, Some(state), 0, Some(TurnOutcome::Success)),
                AgentActivity::Finished,
                "{state:?}"
            );
            assert_eq!(
                derive_activity(false, Some(state), 0, Some(TurnOutcome::Failed)),
                AgentActivity::Failed,
                "{state:?}"
            );
            assert_eq!(
                derive_activity(false, Some(state), 1, Some(TurnOutcome::Running)),
                AgentActivity::Stopped,
                "{state:?}"
            );
            assert_eq!(
                derive_activity(false, Some(state), 0, None),
                AgentActivity::Stopped,
                "{state:?}"
            );
        }
    }

    #[test]
    fn without_the_daemon_an_open_turn_on_a_live_pid_is_working() {
        assert_eq!(
            derive_activity(true, None, 0, Some(TurnOutcome::Running)),
            AgentActivity::Working
        );
        assert_eq!(
            derive_activity(true, None, 0, Some(TurnOutcome::Success)),
            AgentActivity::Finished
        );
    }

    #[test]
    fn a_daemon_probed_session_idle_past_the_threshold_is_reported_stalled() {
        let temp = tempfile::tempdir().unwrap();
        let (store, db_path, process, last_ms) = board_with_a_stale_pid(temp.path());
        let now_ms = last_ms + (THRESHOLD + 5) * 1000;
        let probe = LiveProbe {
            alive: true,
            runtime_state: Some(AgentSessionState::ToolRunning),
        };

        let report = collect_status(&store, &db_path, None, now_ms, &mut |_| Some(probe)).unwrap();
        let session = &report.workspaces[0].sessions[0];
        assert_eq!(session.session_id, process.id);
        assert_eq!(session.state, AgentActivity::Stalled);
        assert_eq!(report.workspaces[0].state, Some(AgentActivity::Stalled));

        // The same silence with no daemon answer (PID fallback) is not a stall.
        let report = collect_status(&store, &db_path, None, now_ms, &mut |_| None).unwrap();
        assert_ne!(
            report.workspaces[0].sessions[0].state,
            AgentActivity::Stalled
        );
    }

    #[test]
    fn only_live_sessions_and_the_newest_stopped_ones_are_read() {
        let temp = tempfile::tempdir().unwrap();
        let (store, db_path, first, last_ms) = board_with_a_stale_pid(temp.path());
        let mut processes = vec![first];
        for index in 0..5 {
            let thread = store
                .create_chat_thread("berlin", "claude", &format!("chat {index}"), None)
                .unwrap();
            processes.push(
                store
                    .record_session_process_for_thread(
                        "berlin",
                        thread.id,
                        &SessionLaunch {
                            kind: SessionKind::CLAUDE,
                            program: "claude".into(),
                            args: Vec::new(),
                            cwd: temp.path().to_path_buf(),
                            env: Vec::new(),
                            harness_metadata: None,
                            session_resume_id: None,
                        },
                        processes[0].pid,
                    )
                    .unwrap(),
            );
        }
        // The oldest session is live; the other five have stopped.
        let live_id = processes[0].id;
        let mut probed = Vec::new();
        let report = collect_status(&store, &db_path, None, last_ms, &mut |process| {
            probed.push(process.id);
            Some(LiveProbe {
                alive: process.id == live_id,
                runtime_state: None,
            })
        })
        .unwrap();
        let mut reported = report.workspaces[0]
            .sessions
            .iter()
            .map(|session| session.session_id)
            .collect::<Vec<_>>();
        reported.sort_unstable();
        let mut expected = processes[3..].iter().map(|p| p.id).collect::<Vec<_>>();
        expected.push(live_id);
        expected.sort_unstable();
        assert_eq!(reported, expected);
        // Each session is asked about once, and none twice for a report that
        // is then thrown away.
        probed.sort_unstable();
        probed.dedup();
        assert_eq!(probed.len(), processes.len());
    }

    #[test]
    fn a_watched_stopped_chat_survives_the_stopped_session_cap() {
        let temp = tempfile::tempdir().unwrap();
        let (store, db_path, first, last_ms) = board_with_a_stale_pid(temp.path());
        let mut processes = vec![first];
        for index in 0..5 {
            let thread = store
                .create_chat_thread("berlin", "claude", &format!("chat {index}"), None)
                .unwrap();
            processes.push(
                store
                    .record_session_process_for_thread(
                        "berlin",
                        thread.id,
                        &SessionLaunch {
                            kind: SessionKind::CLAUDE,
                            program: "claude".into(),
                            args: Vec::new(),
                            cwd: temp.path().to_path_buf(),
                            env: Vec::new(),
                            harness_metadata: None,
                            session_resume_id: None,
                        },
                        processes[0].pid,
                    )
                    .unwrap(),
            );
        }
        // All six stopped; the oldest is the one a manager watches, with five
        // newer stopped sessions ahead of it in the same workspace.
        let watched_thread = processes[0].chat_thread_id.unwrap();
        let watched = WatchedIds {
            threads: [watched_thread].into(),
            ..WatchedIds::default()
        };
        let report = collect_status_with_facts(
            &store,
            &db_path,
            None,
            last_ms,
            &mut |_| {
                Some(LiveProbe {
                    alive: false,
                    runtime_state: None,
                })
            },
            StatusFacts {
                watched: Some(&watched),
                ..StatusFacts::default()
            },
        )
        .unwrap();
        let mut reported = report.workspaces[0]
            .sessions
            .iter()
            .map(|session| session.session_id)
            .collect::<Vec<_>>();
        reported.sort_unstable();
        // The watched chat, plus the newest three; the two unwatched sessions
        // past the cap are still dropped.
        let mut expected = processes[3..].iter().map(|p| p.id).collect::<Vec<_>>();
        expected.push(processes[0].id);
        expected.sort_unstable();
        assert_eq!(reported, expected);
        assert!(!reported.contains(&processes[1].id));
        assert!(!reported.contains(&processes[2].id));
    }

    #[test]
    fn idle_seconds_count_from_the_last_stream_event() {
        assert_eq!(idle_seconds(1_000, 62_999), 61);
        // Clock skew never goes negative.
        assert_eq!(idle_seconds(5_000, 1_000), 0);
    }

    #[test]
    fn the_workspace_reports_its_most_urgent_agent() {
        let mut states = [
            AgentActivity::Finished,
            AgentActivity::Working,
            AgentActivity::AwaitingInput,
            AgentActivity::Stopped,
        ];
        states.sort_by_key(|s| std::cmp::Reverse(s.urgency()));
        assert_eq!(states[0], AgentActivity::AwaitingInput);
    }

    const THRESHOLD: u64 = crate::attention::STALL_THRESHOLD_SECONDS;

    #[test]
    fn working_session_past_the_threshold_is_stalled() {
        let stalled = |idle| {
            stall_if_idle(
                AgentActivity::Working,
                LivenessSource::Daemon,
                idle,
                THRESHOLD,
            )
        };
        assert_eq!(stalled(Some(THRESHOLD)), AgentActivity::Stalled);
        assert_eq!(stalled(Some(THRESHOLD + 1)), AgentActivity::Stalled);
        assert_eq!(stalled(Some(THRESHOLD - 1)), AgentActivity::Working);
    }

    #[test]
    fn working_session_without_idle_seconds_is_never_stalled() {
        assert_eq!(
            stall_if_idle(
                AgentActivity::Working,
                LivenessSource::Daemon,
                None,
                THRESHOLD
            ),
            AgentActivity::Working
        );
    }

    #[test]
    fn pid_fallback_liveness_is_never_stalled() {
        assert_eq!(
            stall_if_idle(
                AgentActivity::Working,
                LivenessSource::Pid,
                Some(THRESHOLD * 10),
                THRESHOLD
            ),
            AgentActivity::Working
        );
    }

    #[test]
    fn stalled_outranks_working_for_the_workspace_state() {
        assert!(AgentActivity::Stalled.urgency() > AgentActivity::Working.urgency());
        assert_eq!(
            AgentActivity::Stalled.urgency(),
            AgentActivity::Failed.urgency()
        );
        assert!(AgentActivity::Stalled.urgency() < AgentActivity::AwaitingInput.urgency());
        // Only a working session can stall.
        for other in [AgentActivity::Finished, AgentActivity::AwaitingInput] {
            assert_eq!(
                stall_if_idle(other, LivenessSource::Daemon, Some(THRESHOLD), THRESHOLD),
                other
            );
        }
    }

    /// What a session loop does with each event it writes: store it, then
    /// fold it into the projection cache, which bumps the thread's generation.
    fn write_like_the_daemon(db_path: &Path, thread: Option<i64>, native: &str) {
        let projections = crate::projection_cache::cache_for(db_path);
        for record in store_claude_records(db_path, thread, native, 1_790_757_000_000) {
            projections.note_record(&record);
        }
    }

    fn sweep(
        store: &WorkspaceStore,
        db_path: &Path,
        now_ms: u64,
        memo: Option<&TranscriptFactsMemo>,
    ) -> StatusReport {
        collect_status_with_facts(
            store,
            db_path,
            None,
            now_ms,
            &mut |_| None,
            StatusFacts {
                transcripts: memo,
                ..StatusFacts::default()
            },
        )
        .unwrap()
    }

    /// The memo is the attention sweep's whole speed-up: an unchanged thread
    /// is not read again. The events here are written behind the daemon's
    /// back, so only a re-read could see them, and the memo must not.
    #[test]
    fn the_daemon_memo_serves_an_unchanged_thread_without_reading_it() {
        let temp = tempfile::tempdir().unwrap();
        let (store, db_path, process, last_ms) = board_with_a_stale_pid(temp.path());
        let memo = TranscriptFactsMemo::default();

        let first = sweep(&store, &db_path, last_ms, Some(&memo));
        assert_eq!(first, sweep(&store, &db_path, last_ms, None));
        assert_eq!(
            first.workspaces[0].sessions[0].turn_outcome,
            Some(TurnOutcome::Running)
        );

        let ended = format!("{FINISHED_TURN}{MID_TOOL_CALL_TURN}{TURN_RESULT}");
        store_claude_records(&db_path, process.chat_thread_id, &ended, 1_790_757_000_000);

        let memoized = sweep(&store, &db_path, last_ms, Some(&memo));
        assert_eq!(
            memoized.workspaces[0].sessions[0].turn_outcome,
            Some(TurnOutcome::Running),
            "a write that did not move the generation must not be read"
        );
        assert_eq!(
            sweep(&store, &db_path, last_ms, None).workspaces[0].sessions[0].turn_outcome,
            Some(TurnOutcome::Success),
            "the uncached path reads the store every time"
        );
    }

    /// Every way the daemon writes a thread moves its generation, and the
    /// next sweep reads it again: an appended event, and an invalidation.
    #[test]
    fn the_daemon_memo_rereads_a_thread_the_daemon_wrote() {
        let temp = tempfile::tempdir().unwrap();
        let (store, db_path, process, last_ms) = board_with_a_stale_pid(temp.path());
        let thread = process.chat_thread_id;
        let memo = TranscriptFactsMemo::default();
        sweep(&store, &db_path, last_ms, Some(&memo));

        let ended = format!("{FINISHED_TURN}{MID_TOOL_CALL_TURN}{TURN_RESULT}");
        write_like_the_daemon(&db_path, thread, &ended);
        let after_append = sweep(&store, &db_path, last_ms, Some(&memo));
        assert_eq!(after_append, sweep(&store, &db_path, last_ms, None));
        let session = &after_append.workspaces[0].sessions[0];
        assert_eq!(session.turn_outcome, Some(TurnOutcome::Success));
        assert_eq!(session.state, AgentActivity::Finished);

        let started = format!("{ended}{NEXT_TURN_INPUT}");
        store_claude_records(&db_path, thread, &started, 1_790_757_000_000);
        crate::projection_cache::cache_for(&db_path).invalidate(thread.unwrap());
        let after_invalidate = sweep(&store, &db_path, last_ms, Some(&memo));
        assert_eq!(after_invalidate, sweep(&store, &db_path, last_ms, None));
        assert_eq!(
            after_invalidate.workspaces[0].sessions[0].turn_outcome,
            Some(TurnOutcome::Running)
        );
    }

    /// The torn-read guard still holds with the memo: a turn that ends while
    /// the daemon is being asked, written the way a session loop writes it
    /// (terminal event, then ready), reports finished. The memo already holds
    /// that turn open from the previous sweep, so only the generation bump
    /// keeps it from being served against the ready answer.
    #[test]
    fn the_daemon_memo_keeps_the_second_look_for_a_turn_ending_mid_read() {
        let temp = tempfile::tempdir().unwrap();
        let (store, db_path, process, last_ms) = board_with_a_stale_pid(temp.path());
        let memo = TranscriptFactsMemo::default();
        sweep(&store, &db_path, last_ms, Some(&memo));
        let ended = format!("{FINISHED_TURN}{MID_TOOL_CALL_TURN}{TURN_RESULT}");
        let mut asked = 0;

        let report = collect_status_with_facts(
            &store,
            &db_path,
            None,
            last_ms,
            &mut |_| {
                asked += 1;
                if asked == 1 {
                    write_like_the_daemon(&db_path, process.chat_thread_id, &ended);
                }
                Some(LiveProbe {
                    alive: true,
                    runtime_state: Some(AgentSessionState::WaitingForInput),
                })
            },
            StatusFacts {
                transcripts: Some(&memo),
                ..StatusFacts::default()
            },
        )
        .unwrap();

        let session = &report.workspaces[0].sessions[0];
        assert_eq!(asked, 1, "a finished turn needs no second look");
        assert_eq!(session.state, AgentActivity::Finished);
        assert_eq!(session.turn_outcome, Some(TurnOutcome::Success));
    }
}
