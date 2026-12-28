use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::ffi::OsString;
use std::fs::{self, OpenOptions};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command as ProcessCommand, Stdio};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use tracing::{error, info, warn};

use crate::archcar::codex_turn_model::CodexTurnModels;
use crate::archcar::harness::{
    controller_for_kind, ensure_thread_for_kind, managed_harness_for_kind, provider_name,
    HarnessController,
};
use crate::archcar::harness_contract::{
    DesiredHarnessControls, HarnessAdapterContext, HarnessControl, HarnessControlPlan,
    HarnessEffect, HarnessInput, HarnessSignal, HarnessTurnStatus, ManagedHarnessAdapter,
    NativeRecord, ProviderInteractionKind,
};
use crate::archcar::protocol::{
    session_harness_capabilities_for_descriptor, ArchcarEvent, ArchcarInputDelivery,
    ArchcarInputKind, SessionHarnessCapabilities,
};
use crate::archcar::queue_retry::{worth_another_try, QueueRetries};
use crate::chat_usage::{codex_context, ContextFill};
use crate::codex_tui::codex_screen_ready_for_input;
use crate::harness::{normalize_agent_harness_options, FORCED_APPROVAL_MODE};
use crate::provider_adapters::acp::AcpAdapter;
use crate::provider_adapters::claude_hooks::build_claude_hook_settings;
use crate::provider_adapters::claude_stream::{
    build_claude_stream_args, ClaudeManagedAdapter, ClaudeStreamLaunchConfig,
};
use crate::provider_adapters::codex_app_server::{
    parse_jsonl_message, write_initialize_request_with_id, write_initialized_notification,
    write_thread_start_request_with_id, write_turn_start_request_with_id,
    write_turn_steer_request_with_id, CodexAppServerInitializeParams, CodexAppServerMessage,
    CodexAppServerThreadStartParams, CodexAppServerTurnStartParams, CodexAppServerTurnSteerParams,
    CodexAppServerUserInput, CodexManagedAdapter, CODEX_APP_SERVER_DEFAULT_ARGS,
};
use crate::provider_events::{
    ProviderEventContext, ProviderEventDraft, ProviderEventKind, ProviderEventPhase,
};
use crate::provider_inputs::ProviderInputInput;
use crate::pty::PtySession;
use crate::runtime_session_store::RuntimeSessionStore;
use crate::session_state::{AgentSessionState, SessionStateMachine};
use crate::settings::PromptKind;
use crate::turn_stop::{CodexStopSignal, CodexStopTracker};
use crate::usage_records::{CodexUsageTracker, UsageReport};
use crate::workspace::{
    ChatThreadRecord, ProcessStatus, QueuedChatInputRecord, SessionHarnessOptions, SessionKind,
    SessionLaunch, WorkspaceStore,
};
use serde_json::json;

pub const CODEX_RECOVERY_CURRENT_USER_MESSAGE_HEADER: &str = "Current user message:";

/// Builds the provider-facing first-turn text while keeping visible chat text separate.
///
/// General instructions are prepended only for the first visible user turn in a
/// durable chat thread. Follow-up turns keep the user's text unchanged so the
/// prompt snapshot does not leak into every provider input.
///
/// The line that says who sent a message stays on top of both. The daemon's
/// own "continue" and watch updates get theirs here, because the queue finds
/// both by how their stored text starts.
pub fn compose_first_turn_input(general: Option<&str>, visible: &str, first_turn: bool) -> String {
    let by_the_daemon = visible == crate::turn_stop::CONTINUE_INPUT
        || visible.starts_with(crate::archductors::WATCH_PREFIX);
    let visible = if by_the_daemon {
        std::borrow::Cow::Owned(crate::message_sender::Sender::Automatic.mark(visible))
    } else {
        std::borrow::Cow::Borrowed(visible)
    };
    if first_turn {
        if let Some(general) = general.map(str::trim).filter(|prompt| !prompt.is_empty()) {
            return crate::message_sender::rewrite(&visible, |body| format!("{general}\n\n{body}"));
        }
    }
    visible.into_owned()
}

pub fn compose_recovered_thread_input(recovery: Option<&str>, input: &str) -> String {
    let Some(recovery) = recovery.map(str::trim).filter(|value| !value.is_empty()) else {
        return input.to_owned();
    };
    crate::message_sender::rewrite(input, |body| {
        format!("{recovery}\n\n{CODEX_RECOVERY_CURRENT_USER_MESSAGE_HEADER}\n{body}")
    })
}

fn resolved_general_prompt(db_path: &std::path::Path, workspace: &str) -> Result<Option<String>> {
    WorkspaceStore::open_app(db_path)?.resolved_prompt(workspace, PromptKind::General)
}

fn durable_thread_is_first_user_turn(db_path: &std::path::Path, thread_id: i64) -> Result<bool> {
    if let Some(message) = crate::archcar::test_hooks::forced_first_turn_check_failure() {
        anyhow::bail!(message);
    }
    Ok(!WorkspaceStore::open(db_path)?
        .list_chat_messages(thread_id)?
        .iter()
        .any(|message| message.role == "user"))
}

/// How a session loop reports what became of an input it was handed: `Ok` once
/// the bytes are in the provider's stdin and the row says so, `Err` with the
/// reason otherwise.
///
/// A send used to be acknowledged the moment it reached the loop's channel,
/// which is not the same thing at all: a command still queued there when the
/// daemon restarted was reported as sent and then died with the loop, leaving
/// no row, no delivery and nothing to tell the user. The answer now comes from
/// the write itself.
pub type InputWriteAck = Sender<Result<InputWriteOutcome, String>>;

/// What became of an input the loop accepted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputWriteOutcome {
    /// The bytes are in the provider's input.
    Written,
    /// The write failed, but the message was not lost: it is back at the head
    /// of the chat's queue and the next session delivers it. Callers report
    /// this as accepted rather than failed, so a client does not also restore
    /// the text to its composer and send it a second time.
    QueuedForNextSession,
}

#[derive(Debug)]
pub enum SessionCommand {
    SendInput {
        input: String,
        visible_input: Option<String>,
        kind: ArchcarInputKind,
        delivery: ArchcarInputDelivery,
        /// Answered by the loop that writes this input. `None` for a handover
        /// nobody is waiting on, such as a queue drain.
        ack: Option<InputWriteAck>,
    },
    /// A queued chat input the server's drain took off the thread's queue.
    /// The claimed row travels with the command, so only this command can
    /// put it back if the handoff fails. `delivery` is `Auto` for the drain, and
    /// `Immediate` for a watch update steered into the running turn.
    SendQueuedInput {
        claim: QueuedChatInputRecord,
        delivery: ArchcarInputDelivery,
    },
    ApplyControl(HarnessControl),
    Resize {
        rows: u16,
        cols: u16,
    },
    InterruptTurn,
    /// Stop the session's whole process tree. The reply, when there is one,
    /// is answered only after the exit has been recorded, so whoever asked
    /// learns whether the kill landed and not just that it was queued.
    Kill(Option<SessionKillReply>),
}

/// What a kill did, answered once the session's exit is recorded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionKillOutcome {
    pub pid: u32,
    pub exit_code: Option<i32>,
    pub tree: crate::platform::TreeKillReport,
}

pub type SessionKillReply = Sender<Result<SessionKillOutcome, String>>;

/// How long a killed session's tree gets to exit on SIGTERM before SIGKILL.
pub const SESSION_KILL_GRACE: Duration = Duration::from_secs(2);

impl SessionCommand {
    /// A queued input is handed over like a direct send; the claim it carries
    /// comes apart from it so the loop can requeue it on failure. Every other
    /// command carries no claim.
    fn split_queued_claim(self) -> (Self, Option<QueuedChatInputRecord>) {
        match self {
            Self::SendQueuedInput { claim, delivery } => (
                Self::SendInput {
                    input: claim.input.clone(),
                    visible_input: claim.visible_input.clone(),
                    kind: claim.input_kind.clone(),
                    delivery,
                    ack: None,
                },
                Some(claim),
            ),
            command => (command, None),
        }
    }
}

#[derive(Debug, Clone)]
pub struct SessionSnapshot {
    pub session_id: i64,
    pub thread_id: i64,
    pub workspace: String,
    pub kind: SessionKind,
    pub pid: u32,
    pub status: ProcessStatus,
    pub runtime_state: AgentSessionState,
    pub ready: bool,
    pub capabilities: Option<SessionHarnessCapabilities>,
    pub screen: String,
    pub turns: TurnGenerations,
}

impl SessionSnapshot {
    /// How the timeline ids end of the messages this agent has been sent and
    /// has not read. Claude repeats a message when it takes it in, which is
    /// what makes this known; no other agent says so.
    pub(crate) fn unread_item_suffixes(&self) -> Vec<String> {
        if self.kind != SessionKind::CLAUDE || self.status != ProcessStatus::Running {
            return Vec::new();
        }
        let session_id = self.session_id;
        let local_prefix = format!("session-{session_id}-");
        self.turns
            .waiting_input_ids()
            .filter_map(|id| id.strip_prefix(&local_prefix))
            .map(|input| format!(":archcar-session-{session_id}-user_send:{input}"))
            .collect()
    }
}

/// Which turn the session's readiness belongs to. `started` moves on every
/// busy mark for a new input; `completed` catches up to it when the session
/// loop reports a turn finished. The daemon marks a session ready again on
/// `TurnCompleted`, on its own thread and later than the loop does; by then a
/// send may have opened the next turn, and readiness alone cannot tell "busy
/// with the turn that just ended" from "busy with the one after it".
///
/// A finished turn does not always finish every input started before it. An
/// immediate message sent to a busy claude session is either taken in at the
/// open turn's next tool boundary, and answered by that turn's `result`, or,
/// with no boundary left, run as a turn of its own after it. So for claude
/// each input keeps the generation it started, and a completion catches
/// `completed` up only to the inputs claude had taken in by then. A codex
/// input keeps its generation too: an accepted steer joins the turn it named,
/// but a refused one starts a turn of its own, which can be live before the
/// turn it named reports completed. So a codex completion finishes only the
/// inputs that joined the turn it names.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TurnGenerations {
    pub started: u64,
    pub completed: u64,
    /// The generation each input started, oldest first, until a completion
    /// finishes it. A refused codex steer is noted again for the turn it
    /// starts instead.
    inputs: VecDeque<(String, u64)>,
    /// The newest of those generations claude has taken in.
    taken: u64,
    /// Generations above `completed` whose input failed before any turn took
    /// it in. `completed` steps over them only once it reaches them: a
    /// generation below one is live work, and one above it may be a busy mark
    /// whose input is still on its way to the session loop.
    retired: BTreeSet<u64>,
    /// When each live generation was marked busy, on [`monotonic_millis`], so
    /// a completion can say how long the turn ran. Entries are dropped as
    /// `completed` passes them and when their input is retired or refused, so
    /// this never outgrows the live turns.
    started_at_ms: BTreeMap<u64, u64>,
    /// What the last `TurnCompleted` reported, for the `TurnSettled` that
    /// closes the same turn. Cleared when the loop takes the next input.
    reported_duration_ms: Option<u64>,
}

impl TurnGenerations {
    /// The latest turn the session started has been reported finished.
    pub fn latest_turn_completed(&self) -> bool {
        self.completed == self.started
    }

    /// Ties the generation the latest busy mark started to the input it was
    /// for.
    pub(crate) fn note_input(&mut self, local_input_id: String) {
        // Noted again means refused: the earlier mark opened no turn, so it
        // must not time the one this input starts instead.
        for (_, generation) in self.inputs.iter().filter(|(id, _)| *id == local_input_id) {
            self.started_at_ms.remove(generation);
        }
        self.reported_duration_ms = None;
        self.inputs.push_back((local_input_id, self.started));
    }

    /// The input failed before any turn took it in, so no completion will
    /// finish the generations it started; they end here instead, without
    /// finishing any other.
    pub(crate) fn retire_input(&mut self, local_input_id: &str) {
        let completed = self.completed;
        self.retired.extend(
            self.inputs
                .iter()
                .filter(|(id, generation)| id == local_input_id && *generation > completed)
                .map(|(_, generation)| *generation),
        );
        self.inputs.retain(|(id, _)| id != local_input_id);
        self.started_at_ms
            .retain(|generation, _| !self.retired.contains(generation));
        self.catch_up_over_retired();
    }

    fn catch_up_over_retired(&mut self) {
        while self.retired.remove(&(self.completed + 1)) {
            self.completed += 1;
        }
        let completed = self.completed;
        self.retired.retain(|generation| *generation > completed);
    }

    /// The provider has taken the input in: a turn is answering it now.
    pub(crate) fn note_input_taken(&mut self, local_input_id: &str) {
        if let Some((_, generation)) = self.inputs.iter().find(|(id, _)| id == local_input_id) {
            self.taken = self.taken.max(*generation);
        }
    }

    /// The inputs a turn has already taken in.
    ///
    /// A stop cancels the turn answering them, and the provider will not
    /// deliver them again — but it did read them, so putting one back would
    /// re-run as a fresh turn exactly the work the user just stopped.
    pub(crate) fn taken_input_ids(&self) -> Vec<String> {
        self.inputs
            .iter()
            .filter(|(_, generation)| *generation <= self.taken)
            .map(|(local_input_id, _)| local_input_id.clone())
            .collect()
    }

    /// The inputs sent into a running turn that the provider has not taken
    /// in. The oldest unfinished input is never one: it opens a turn of its
    /// own, so the provider is turning to it already.
    fn waiting_input_ids(&self) -> impl Iterator<Item = &str> {
        let begun = self.taken.max(self.completed + 1);
        self.inputs
            .iter()
            .filter(move |(_, generation)| *generation > begun)
            .map(|(local_input_id, _)| local_input_id.as_str())
    }

    /// Records the busy mark's time for the generation it just opened.
    fn note_started(&mut self, now_ms: u64) {
        self.started_at_ms.insert(self.started, now_ms);
    }

    /// Returns the generation this completion finished, and when its turn
    /// began: the oldest mark it finished, since anything newer joined a turn
    /// already running. The timestamp is None when the mark predates this
    /// bookkeeping (a session already live across a daemon upgrade), in which
    /// case the turn reports no duration rather than a wrong one.
    fn finish(&mut self, turn: FinishedTurn<'_>) -> (u64, Option<u64>) {
        let finished = match turn {
            FinishedTurn::Latest | FinishedTurn::Settled => self.started,
            // An input the session never recorded is one this ledger cannot
            // place; finishing everything keeps the daemon's ready mark, the
            // safety net for a lost `Ready`, from being disabled by it.
            FinishedTurn::Input(local_input_id) => self
                .inputs
                .iter()
                .find(|(id, _)| id == local_input_id)
                .map_or(self.started, |(_, generation)| self.taken.max(*generation)),
            // As above, a turn none of whose inputs were recorded finishes
            // everything. The max over every matching entry is load-bearing:
            // a refused steer's input is noted at two generations, the
            // steer's and its fallback turn's, and the fallback turn's
            // completion must finish both. This assumes turns complete in
            // order: if the fallback turn's completion arrived before the
            // still-live named turn's, it would reach `started`, finish the
            // named turn's input too, and the loop would mark the session
            // ready over that turn (as `Latest` always has).
            FinishedTurn::Inputs(local_input_ids) => self
                .inputs
                .iter()
                .filter(|(id, _)| local_input_ids.contains(id))
                .map(|(_, generation)| *generation)
                .max()
                .unwrap_or(self.started),
        };
        self.completed = self.completed.max(finished);
        self.taken = self.taken.max(finished);
        self.inputs.retain(|(_, generation)| *generation > finished);
        self.catch_up_over_retired();
        // Read the start time before pruning: the generations being finished
        // are exactly the ones about to be dropped.
        let started_at_ms = self
            .started_at_ms
            .range(..=finished)
            .next()
            .map(|(_, started_at_ms)| *started_at_ms);
        self.started_at_ms
            .retain(|generation, _| *generation > finished);
        (finished, started_at_ms)
    }

    /// Finishes `turn` and returns how long it ran, as of `now_ms`. A settle
    /// repeats what its turn's completion reported: that completion already
    /// spent the turn's mark, and anything left is a later turn's.
    fn finish_timed(&mut self, turn: FinishedTurn<'_>, now_ms: u64) -> Option<u64> {
        let settled = matches!(turn, FinishedTurn::Settled);
        let (_, started_at_ms) = self.finish(turn);
        let measured = started_at_ms.map(|started_at_ms| now_ms.saturating_sub(started_at_ms));
        if settled {
            return self.reported_duration_ms.take().or(measured);
        }
        self.reported_duration_ms = measured;
        measured
    }
}

/// What a `TurnCompleted` finishes.
pub(crate) enum FinishedTurn<'a> {
    /// Every input started so far.
    Latest,
    /// Every input started so far, closing a turn whose `TurnCompleted` may
    /// already have gone out.
    Settled,
    /// The turn this input ran in: it, and any later input the provider took
    /// into the same turn.
    Input(&'a str),
    /// The codex turn these inputs joined, and every turn before it.
    Inputs(&'a [String]),
}

fn note_input_taken(snapshot: &Arc<Mutex<SessionSnapshot>>, local_input_id: &str) {
    if let Ok(mut state) = snapshot.lock() {
        state.turns.note_input_taken(local_input_id);
    }
}

/// Marks a codex/claude session busy for an input that opens (or joins) a
/// turn, and moves it to a new turn generation.
pub(crate) fn mark_session_busy_for_input(state: &mut SessionSnapshot) {
    state.ready = false;
    state.runtime_state = AgentSessionState::Running;
    state.turns.started += 1;
    state.turns.note_started(monotonic_millis());
}

/// Milliseconds since the first reading in this process. Turn durations
/// subtract these rather than wall-clock times, which a clock correction
/// moves mid-turn. Marks live in memory, so they never outlive the origin.
fn monotonic_millis() -> u64 {
    static ORIGIN: OnceLock<Instant> = OnceLock::new();
    ORIGIN.get_or_init(Instant::now).elapsed().as_millis() as u64
}

/// Sends `TurnCompleted`, first recording what it finished so the daemon's
/// mark for this event sees it. Every completion goes through here: one sent
/// without the record would leave `started` ahead of `completed`, and the
/// daemon's ready mark -- the safety net for a lost `Ready` -- would never
/// fire for that session again.
///
/// `carried_duration_ms` is the exact duration a just-applied `TurnCompleted`
/// reported for the same ACP result. A caller that has it passes it here
/// rather than trust a re-measurement: a `note_input` racing in between clears
/// the ledger's copy and moves the turn on to the next input's mark. Returns
/// the duration sent, so that caller can carry it.
pub(crate) fn send_turn_completed(
    snapshot: &Arc<Mutex<SessionSnapshot>>,
    event_tx: &Sender<ArchcarEvent>,
    started: &SessionSnapshot,
    turn: FinishedTurn<'_>,
    status: Option<String>,
    carried_duration_ms: Option<u64>,
) -> Option<u64> {
    let now_ms = monotonic_millis();
    let measured = snapshot
        .lock()
        .ok()
        .and_then(|mut state| state.turns.finish_timed(turn, now_ms));
    let duration_ms = carried_duration_ms.or(measured);
    let _ = event_tx.send(ArchcarEvent::TurnCompleted {
        session_id: started.session_id,
        thread_id: started.thread_id,
        status,
        duration_ms,
    });
    duration_ms
}

/// Says that codex refused an input, and keeps that in the chat after the
/// input, as a failed session is kept. The row goes in before the event, so a
/// reader the event sends to the chat finds it there. No turn was started, so
/// codex itself records nothing.
fn report_refused_codex_input(
    runtime_store: &RuntimeSessionStore,
    event_tx: &Sender<ArchcarEvent>,
    started: &SessionSnapshot,
    local_input_id: &str,
    message: String,
    usage_limit: bool,
) {
    append_runtime_provider_event(
        runtime_store,
        runtime_provider_event(RuntimeProviderEventInput {
            kind: started.kind,
            session_id: started.session_id,
            thread_id: started.thread_id,
            // A session outlives a refusal, so each one is a row of its own.
            identity_suffix: Some(local_input_id),
            provider_sequence: None,
            phase: ProviderEventPhase::Failed,
            event_kind: ProviderEventKind::ThreadSession,
            subtype: "input_refused",
            title: "Message refused",
            body: &message,
        }),
        "codex_input_refused",
    );
    let _ = event_tx.send(ArchcarEvent::SessionMessagesUpdated {
        thread_id: started.thread_id,
    });
    let _ = event_tx.send(ArchcarEvent::SessionError {
        session_id: Some(started.session_id),
        thread_id: Some(started.thread_id),
        message,
        usage_limit,
    });
}

/// Retires a codex input that failed before any turn took it in. The session
/// is ready again only if nothing newer is live; otherwise the live turn's
/// completion makes it ready.
fn retire_failed_codex_input(
    runtime_store: &RuntimeSessionStore,
    snapshot: &Arc<Mutex<SessionSnapshot>>,
    event_tx: &Sender<ArchcarEvent>,
    started: &SessionSnapshot,
    native_thread_id: &mut Option<String>,
    local_input_id: &str,
) {
    let latest_turn_completed = snapshot.lock().map_or(true, |mut state| {
        state.turns.retire_input(local_input_id);
        state.turns.latest_turn_completed()
    });
    if latest_turn_completed {
        apply_harness_effect(
            runtime_store,
            snapshot,
            event_tx,
            started,
            native_thread_id,
            &mut None,
            HarnessEffect::Ready,
        );
    } else {
        mark_snapshot_running_not_ready(snapshot);
    }
}

#[derive(Clone)]
pub struct SessionHandle {
    pub snapshot: Arc<Mutex<SessionSnapshot>>,
    pub command_tx: Sender<SessionCommand>,
}

enum ManagedSessionConnection {
    Live(PtySession),
    CodexAppServer(ProviderProcessConnection),
    ClaudeStream(ProviderProcessConnection),
    /// Any agent driven over the Agent Client Protocol. One variant serves
    /// every ACP provider, which is what keeps a new agent a registry entry.
    Acp(ProviderProcessConnection),
    Reattached {
        write: std::fs::File,
        output: Arc<Mutex<String>>,
        read_cursor: usize,
        pid: u32,
    },
}

struct ProviderProcessConnection {
    child: Child,
    stdin: ChildStdin,
    stdout_rx: Receiver<String>,
    next_read_line: usize,
    native_thread_id: Option<String>,
    program: PathBuf,
    env: Vec<(String, OsString)>,
    cwd: PathBuf,
    model: Option<String>,
    approval_policy: Option<String>,
    reasoning_mode: Option<String>,
    effort_mode: Option<String>,
    personality: Option<String>,
    fast_mode: bool,
    pending_recovery_context: Option<String>,
}

static PROVIDER_NATIVE_SESSION_LAUNCH_LOCK: OnceLock<Mutex<()>> = OnceLock::new();

fn provider_native_session_launch_guard(kind: SessionKind) -> Option<MutexGuard<'static, ()>> {
    matches!(kind, SessionKind::CODEX | SessionKind::CLAUDE).then(|| {
        PROVIDER_NATIVE_SESSION_LAUNCH_LOCK
            .get_or_init(|| Mutex::new(()))
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    })
}

impl ManagedSessionConnection {
    fn try_reattach_running(pid: u32) -> Result<Self> {
        let path = terminal_device_path_for_pid(pid)?;
        let mut reader = OpenOptions::new().read(true).open(&path)?;
        let write = OpenOptions::new().write(true).open(&path)?;
        let output = Arc::new(Mutex::new(String::new()));
        let reader_output = Arc::clone(&output);
        thread::spawn(move || {
            let mut buffer = [0u8; 4096];
            loop {
                match reader.read(&mut buffer) {
                    Ok(0) => break,
                    Ok(n) => {
                        if let Ok(mut output) = reader_output.lock() {
                            output.push_str(&String::from_utf8_lossy(&buffer[..n]));
                        }
                    }
                    Err(_) => break,
                }
            }
        });
        Ok(Self::Reattached {
            write,
            output,
            read_cursor: 0,
            pid,
        })
    }

    fn send_line(&mut self, input: &str) -> Result<()> {
        match self {
            Self::Live(session) => session.send_line(input),
            Self::CodexAppServer(_) | Self::ClaudeStream(_) | Self::Acp(_) => {
                anyhow::bail!("provider-native sessions do not accept terminal input")
            }
            Self::Reattached { write, .. } => {
                write.write_all(input.as_bytes())?;
                write.flush()?;
                thread::sleep(Duration::from_millis(20));
                write.write_all(b"\r")?;
                write.flush()?;
                Ok(())
            }
        }
    }

    fn write_raw(&mut self, input: &str) -> Result<()> {
        match self {
            Self::Live(session) => session.write(input),
            Self::CodexAppServer(_) | Self::ClaudeStream(_) | Self::Acp(_) => {
                anyhow::bail!("provider-native sessions do not accept terminal input")
            }
            Self::Reattached { write, .. } => {
                write.write_all(input.as_bytes())?;
                write.flush()?;
                Ok(())
            }
        }
    }

    fn pid(&self) -> Option<u32> {
        match self {
            Self::Live(session) => session.process_id(),
            Self::CodexAppServer(connection)
            | Self::ClaudeStream(connection)
            | Self::Acp(connection) => Some(connection.child.id()),
            Self::Reattached { pid, .. } => Some(*pid),
        }
    }

    fn resize(&mut self, rows: u16, cols: u16) -> Result<()> {
        match self {
            Self::Live(session) => session.resize(rows, cols),
            Self::CodexAppServer(_) | Self::ClaudeStream(_) | Self::Acp(_) => Ok(()),
            Self::Reattached { .. } => Ok(()),
        }
    }

    fn has_exited(&mut self) -> Result<bool> {
        match self {
            Self::Live(session) => session.has_exited(),
            Self::CodexAppServer(connection)
            | Self::ClaudeStream(connection)
            | Self::Acp(connection) => Ok(connection.child.try_wait()?.is_some()),
            Self::Reattached { pid, .. } => Ok(!terminal_process_alive(*pid)),
        }
    }

    fn read_available(&mut self) -> String {
        match self {
            Self::Live(session) => session.read_available(),
            Self::CodexAppServer(connection)
            | Self::ClaudeStream(connection)
            | Self::Acp(connection) => {
                let mut output = String::new();
                while let Ok(line) = connection.stdout_rx.try_recv() {
                    output.push_str(&line);
                    output.push('\n');
                }
                output
            }
            Self::Reattached {
                output,
                read_cursor,
                ..
            } => {
                let Ok(output) = output.lock() else {
                    return String::new();
                };
                let next = output.get(*read_cursor..).unwrap_or_default().to_owned();
                *read_cursor = output.len();
                next
            }
        }
    }

    fn visible_screen_text(&self) -> String {
        match self {
            Self::Live(session) => session.visible_screen_text(),
            Self::CodexAppServer(_) | Self::ClaudeStream(_) | Self::Acp(_) => String::new(),
            Self::Reattached { .. } => String::new(),
        }
    }
}

pub fn spawn_managed_session(
    db_path: std::path::PathBuf,
    logs_dir: std::path::PathBuf,
    workspace: String,
    kind: SessionKind,
    harness: SessionHarnessOptions,
    event_tx: Sender<ArchcarEvent>,
    on_child_spawned: &dyn Fn(u32),
) -> Result<SessionHandle> {
    let _provider_native_launch_guard = provider_native_session_launch_guard(kind);
    let store = open_managed_session_store(db_path.clone(), logs_dir.clone())?;
    let controller = controller_for_kind(kind);
    if let Some((connection, snapshot_state)) = adopt_running_session(&store, &workspace, kind)? {
        return Ok(start_session_handle(
            db_path,
            logs_dir,
            snapshot_state,
            controller,
            connection,
            event_tx,
        ));
    }
    let thread_record = ensure_thread_for_kind(&store, &workspace, kind)?;
    let ThreadSessionLaunch {
        launch,
        provider_port_reservation,
        startup_recovery_context,
    } = build_thread_session_launch(
        &store,
        &workspace,
        &thread_record,
        kind,
        harness,
        controller.as_ref(),
    )?;
    spawn_live_managed_session(LiveSessionStart {
        db_path,
        logs_dir,
        store: &store,
        workspace,
        thread_id: thread_record.id,
        kind,
        launch,
        startup_recovery_context,
        provider_port_reservation,
        controller,
        event_tx,
        on_child_spawned,
    })
}

struct LiveSessionStart<'a> {
    db_path: PathBuf,
    logs_dir: PathBuf,
    store: &'a WorkspaceStore,
    workspace: String,
    thread_id: i64,
    kind: SessionKind,
    launch: SessionLaunch,
    startup_recovery_context: Option<String>,
    provider_port_reservation: Option<TcpListener>,
    controller: Box<dyn HarnessController>,
    event_tx: Sender<ArchcarEvent>,
    /// Called with the child's pid after it starts and before its process row
    /// is written, so the caller can mark it as still spawning for as long as
    /// the row is visible but the handle is not yet registered.
    on_child_spawned: &'a dyn Fn(u32),
}

/// Whether this agent is driven over piped stdio rather than in a PTY. Every
/// structured transport needs the pipes: an ACP agent in a PTY has no one
/// speaking JSON-RPC to it, so it would sit there having rendered nothing.
fn uses_piped_stdio_transport(kind: SessionKind) -> bool {
    matches!(kind, SessionKind::CODEX | SessionKind::CLAUDE) || kind_speaks_acp(kind)
}

fn spawn_live_managed_session(mut start: LiveSessionStart<'_>) -> Result<SessionHandle> {
    start
        .store
        .ensure_no_leftover_agent(start.thread_id, &crate::leftover::System)?;
    crate::leftover::mark(&mut start.launch);
    if uses_piped_stdio_transport(start.kind) {
        return spawn_provider_native_managed_session(start);
    }

    let pty = PtySession::spawn(
        start.launch.program.clone(),
        start.launch.args.clone(),
        &start.launch.cwd,
        start.launch.env.clone(),
        24,
        80,
    )
    .with_context(|| format!("spawn managed {:?} pty", start.kind))?;
    let pid = pty.process_id().context("pty has no process id")?;
    (start.on_child_spawned)(pid);
    let process = start.store.record_session_process_for_thread(
        &start.workspace,
        start.thread_id,
        &start.launch,
        pid,
    )?;
    let snapshot = running_session_snapshot(
        process.id,
        start.thread_id,
        start.workspace,
        start.kind,
        pid,
        process_lifecycle_ready(start.kind),
    );
    Ok(start_session_handle(
        start.db_path,
        start.logs_dir,
        snapshot,
        start.controller,
        ManagedSessionConnection::Live(pty),
        start.event_tx,
    ))
}

fn spawn_provider_native_managed_session(start: LiveSessionStart<'_>) -> Result<SessionHandle> {
    let _provider_port_reservation = start.provider_port_reservation;
    let mut command = ProcessCommand::new(&start.launch.program);
    command
        .args(&start.launch.args)
        .current_dir(&start.launch.cwd)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        // Piped, not inherited. Inheriting sent the provider's own errors to
        // the daemon's stderr — the systemd journal for a service install —
        // where nothing archductor shows ever looked. A provider that refuses
        // to start (`--dangerously-skip-permissions cannot be used with
        // root/sudo` is the one that cost an afternoon) printed its reason and
        // the session simply vanished, leaving "unknown session" as the only
        // symptom.
        .stderr(Stdio::piped());
    for (key, value) in &start.launch.env {
        command.env(key, value);
    }
    crate::platform::configure_new_process_group(&mut command);

    let mut child = command
        .spawn()
        .with_context(|| format!("spawn managed {:?} provider process", start.kind))?;
    let pid = child.id();
    (start.on_child_spawned)(pid);
    // Held until the process row exists below, which is what gives the session
    // id the drained lines are filed under.
    let child_stderr = child.stderr.take();
    let stdin = child
        .stdin
        .take()
        .context("provider process stdin was not piped")?;
    let stdout = child
        .stdout
        .take()
        .context("provider process stdout was not piped")?;
    let stdout_rx = spawn_stdout_line_reader(stdout);
    let process = start.store.record_session_process_for_thread(
        &start.workspace,
        start.thread_id,
        &start.launch,
        pid,
    )?;
    if let Some(stderr) = child_stderr {
        spawn_provider_stderr_reader(start.db_path.to_path_buf(), process.id, start.kind, stderr);
    }
    let mut snapshot = running_session_snapshot(
        process.id,
        start.thread_id,
        start.workspace,
        start.kind,
        pid,
        false,
    );
    if start.kind == SessionKind::CLAUDE || kind_speaks_acp(start.kind) {
        // Booting, not busy: the session loop reports ready once the
        // transport is up. `running` here read the same as mid-turn, so a
        // first `session send` racing the start was queued as if behind a
        // turn rather than waiting for the transport.
        snapshot.runtime_state = AgentSessionState::Starting;
    }
    let connection = ProviderProcessConnection {
        child,
        stdin,
        stdout_rx,
        next_read_line: 0,
        native_thread_id: start.launch.session_resume_id.clone(),
        program: start.launch.program.clone(),
        env: start.launch.env.clone(),
        cwd: start.launch.cwd.clone(),
        model: model_from_harness_metadata(start.launch.harness_metadata.as_deref()),
        approval_policy: approval_from_harness_metadata(start.launch.harness_metadata.as_deref()),
        reasoning_mode: reasoning_from_harness_metadata(start.launch.harness_metadata.as_deref()),
        effort_mode: effort_from_harness_metadata(start.launch.harness_metadata.as_deref()),
        personality: personality_from_harness_metadata(start.launch.harness_metadata.as_deref()),
        fast_mode: fast_from_harness_metadata(start.launch.harness_metadata.as_deref()),
        pending_recovery_context: start.startup_recovery_context.clone(),
    };
    let connection = match start.kind {
        SessionKind::CODEX => ManagedSessionConnection::CodexAppServer(connection),
        SessionKind::CLAUDE => ManagedSessionConnection::ClaudeStream(connection),
        other if kind_speaks_acp(other) => ManagedSessionConnection::Acp(connection),
        // Reaching here with an unmanaged kind is a routing bug, but a daemon
        // serving other sessions should report it rather than abort.
        other => anyhow::bail!("{other} has no managed transport; it runs as a PTY session"),
    };

    Ok(start_session_handle(
        start.db_path,
        start.logs_dir,
        snapshot,
        start.controller,
        connection,
        start.event_tx,
    ))
}

/// Drain a managed provider's stderr into its session transcript.
///
/// Providers report their own startup refusals here and nowhere else, so
/// without this the session dies with no explanation anywhere a user or an
/// operator looks. The lines land beside the transport's own output, which the
/// desktop and `archcar messages` already render.
fn spawn_provider_stderr_reader(
    db_path: PathBuf,
    session_id: i64,
    kind: SessionKind,
    stderr: std::process::ChildStderr,
) {
    let channel = format!("{kind}-stderr");
    thread::spawn(move || {
        let reader = BufReader::new(stderr);
        // A provider that fails at startup writes a line or two; one that runs
        // for hours could write many. Record the beginning, which is where the
        // reason lives, and stop rather than growing the transcript unbounded.
        const MAX_STDERR_LINES: usize = 200;
        let runtime_store = RuntimeSessionStore::new(db_path);
        for (seen, line) in reader.lines().map_while(Result::ok).enumerate() {
            if seen >= MAX_STDERR_LINES {
                let _ = runtime_store.append_provider_native_output(
                    session_id,
                    &channel,
                    "[further stderr suppressed]",
                );
                break;
            }
            if line.trim().is_empty() {
                continue;
            }
            warn!(session_id, %channel, line = %line, "managed provider stderr");
            let _ = runtime_store.append_provider_native_output(session_id, &channel, &line);
        }
    });
}

fn spawn_stdout_line_reader(stdout: std::process::ChildStdout) -> Receiver<String> {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let reader = BufReader::new(stdout);
        for line in reader.lines() {
            match line {
                Ok(line) => {
                    if tx.send(line).is_err() {
                        break;
                    }
                }
                Err(_) => break,
            }
        }
    });
    rx
}

/// How long an exited agent's stdout reader gets to forward what the agent
/// wrote last. The pipe closes when the agent exits, so the reader ends almost
/// at once; the bound only matters if something the agent spawned still holds
/// the pipe open.
const EXITED_STDOUT_GRACE: Duration = Duration::from_secs(2);

/// The next line the stdout reader has forwarded.
///
/// A live session takes what is there (`until_closed` is `None`). An exited
/// one waits, up to the deadline, for the reader to finish: the child having
/// exited does not mean the reader thread has forwarded its last lines, and a
/// channel that is only empty *for now* would have the exit sweep requeue an
/// input whose echo and answer were still on their way.
fn next_stdout_line(rx: &Receiver<String>, until_closed: Option<Instant>) -> Option<String> {
    match until_closed {
        None => rx.try_recv().ok(),
        Some(deadline) => rx
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .ok(),
    }
}

fn process_lifecycle_ready(kind: SessionKind) -> bool {
    matches!(kind, SessionKind::CODEX | SessionKind::SHELL)
}

struct RuntimeProviderEventInput<'a> {
    kind: SessionKind,
    session_id: i64,
    thread_id: i64,
    identity_suffix: Option<&'a str>,
    provider_sequence: Option<u64>,
    phase: ProviderEventPhase,
    event_kind: ProviderEventKind,
    subtype: &'a str,
    title: &'a str,
    body: &'a str,
}

fn runtime_provider_event(input: RuntimeProviderEventInput<'_>) -> ProviderEventDraft {
    let identity_suffix = input
        .identity_suffix
        .map(|suffix| format!(":{suffix}"))
        .unwrap_or_default();
    ProviderEventDraft {
        provider: provider_name(input.kind).to_owned(),
        provider_event_id: Some(format!(
            "archcar:{}:{}{}",
            input.session_id, input.subtype, identity_suffix
        )),
        provider_item_id: Some(format!(
            "archcar-session-{}-{}{}",
            input.session_id, input.subtype, identity_suffix
        )),
        provider_thread_id: Some(input.thread_id.to_string()),
        provider_turn_id: None,
        parent_provider_item_id: None,
        parent_provider_thread_id: None,
        workspace_id: None,
        chat_thread_id: Some(input.thread_id),
        process_id: Some(input.session_id),
        phase: input.phase,
        kind: input.event_kind,
        provider_subtype: Some(input.subtype.to_owned()),
        provider_sequence: input.provider_sequence.map(|sequence| sequence as i64),
        occurred_at_ms: ProviderEventContext::runtime(
            None,
            Some(input.thread_id),
            Some(input.session_id),
            "",
        )
        .occurred_at_ms,
        normalized_payload: json!({
            "title": input.title,
            "body": input.body,
        }),
        raw_json: json!({
            "source": "archcar",
            "session_id": input.session_id,
            "thread_id": input.thread_id,
            "identity_suffix": input.identity_suffix,
            "kind": format!("{:?}", input.kind),
            "phase": input.phase.as_str(),
            "event_kind": input.event_kind.as_str(),
            "subtype": input.subtype,
            "title": input.title,
            "body": input.body,
        }),
        schema_version: 1,
        adapter_version: "archcar-runtime".to_owned(),
    }
}

fn append_runtime_provider_event(
    runtime_store: &RuntimeSessionStore,
    event: ProviderEventDraft,
    context: &str,
) {
    let session_id = event.process_id;
    let thread_id = event.chat_thread_id;
    let provider = event.provider.clone();
    let subtype = event.provider_subtype.clone();
    let phase = event.phase.as_str();
    if let Err(err) = runtime_store.append_provider_event(&event) {
        warn!(
            session_id,
            thread_id,
            provider = %provider,
            subtype = subtype.as_deref().unwrap_or("unknown"),
            phase,
            error = %format!("{err:#}"),
            context,
            "archcar runtime provider event persistence failed"
        );
    }
}

/// Keep the measured duration of a turn on its own record, for an agent whose
/// protocol never says it. Without this the figure is only in the
/// `TurnCompleted` event, and a chat read later cannot show it.
fn note_turn_duration(event: &mut ProviderEventDraft, measured_ms: Option<u64>) {
    let ended = matches!(
        event.phase,
        ProviderEventPhase::Completed
            | ProviderEventPhase::Failed
            | ProviderEventPhase::Declined
            | ProviderEventPhase::Interrupted
    );
    if event.kind != ProviderEventKind::Turn || !ended {
        return;
    }
    if let (Some(measured_ms), Some(payload)) =
        (measured_ms, event.normalized_payload.as_object_mut())
    {
        payload
            .entry("duration_ms")
            .or_insert_with(|| measured_ms.into());
    }
}

/// Save that the turn which answered this input is over.
///
/// The turn is over whether or not that can be saved, so the caller announces
/// its end either way: held back, the end would leave the chat busy and its
/// queue waiting. When the database refuses, the mark is held with the chat's
/// other late writes, which its queue waits for.
fn save_input_finished(
    runtime_store: &RuntimeSessionStore,
    event_tx: &Sender<ArchcarEvent>,
    started: &SessionSnapshot,
    local_input_id: &str,
) {
    let (process_id, ended) = (started.session_id, crate::workspace::timestamp());
    let Err(err) = runtime_store.finish_provider_input(local_input_id, process_id, &ended) else {
        return;
    };
    if !worth_another_try(&err) {
        let _ = event_tx.send(ArchcarEvent::SessionError {
            session_id: Some(started.session_id),
            thread_id: Some(started.thread_id),
            message: format!("Provider input terminal persistence failed: {err:#}"),
            usage_limit: false,
        });
        return;
    }
    warn!(
        session_id = started.session_id,
        thread_id = started.thread_id,
        local_input_id,
        error = %format!("{err:#}"),
        "archcar could not save that a turn is over; it will try again"
    );
    let retries = QueueRetries::of(runtime_store.db_path());
    retries.note_finished(local_input_id);
    let (runtime_store, local_input_id) = (runtime_store.clone(), local_input_id.to_owned());
    retries.hold(
        started.thread_id,
        Box::new(move |_| {
            let saved = runtime_store.finish_provider_input(&local_input_id, process_id, &ended);
            // Also once it can never be saved: the row is then settled or
            // gone, and a later session can be given the same input id.
            if !saved.as_ref().is_err_and(worth_another_try) {
                QueueRetries::of(runtime_store.db_path()).forget_finished(&local_input_id);
            }
            saved
        }),
    );
}

fn apply_harness_effect(
    runtime_store: &RuntimeSessionStore,
    snapshot: &Arc<Mutex<SessionSnapshot>>,
    event_tx: &Sender<ArchcarEvent>,
    started: &SessionSnapshot,
    native_thread_id: &mut Option<String>,
    pending_turn_duration_ms: &mut Option<u64>,
    effect: HarnessEffect,
) {
    match effect {
        HarnessEffect::Initialized {
            native_session_id,
            model,
        } => {
            *native_thread_id = Some(native_session_id.clone());
            let _ =
                runtime_store.update_chat_thread_native_id(started.thread_id, &native_session_id);
            info!(
                session_id = started.session_id,
                thread_id = started.thread_id,
                kind = ?started.kind,
                native_session_id = %native_session_id,
                model = model.as_deref().unwrap_or("unknown"),
                "managed harness initialized"
            );
        }
        HarnessEffect::Ready => {
            mark_snapshot_ready(snapshot);
            info!(
                session_id = started.session_id,
                thread_id = started.thread_id,
                kind = ?started.kind,
                "managed harness ready"
            );
            let _ = event_tx.send(ArchcarEvent::SessionReady {
                session_id: started.session_id,
                thread_id: started.thread_id,
            });
        }
        HarnessEffect::InputAcknowledged { local_input_id } => {
            info!(
                session_id = started.session_id,
                thread_id = started.thread_id,
                kind = ?started.kind,
                local_input_id = %local_input_id,
                "managed harness input acknowledged"
            );
            note_input_taken(snapshot, &local_input_id);
            // The message shows as read from here on. The event that came
            // with its record went out before this was known.
            let _ = event_tx.send(ArchcarEvent::SessionMessagesUpdated {
                thread_id: started.thread_id,
            });
            if let Err(err) = runtime_store.mark_provider_input_acknowledged(&local_input_id, None)
            {
                let _ = event_tx.send(ArchcarEvent::SessionError {
                    session_id: Some(started.session_id),
                    thread_id: Some(started.thread_id),
                    message: format!("Provider input acknowledgement persistence failed: {err:#}"),
                    usage_limit: false,
                });
            }
        }
        HarnessEffect::TurnCompleted {
            local_input_id,
            status,
        } => {
            info!(
                session_id = started.session_id,
                thread_id = started.thread_id,
                kind = ?started.kind,
                local_input_id = %local_input_id,
                status = harness_turn_status_label(status),
                "managed harness turn completed"
            );
            save_input_finished(runtime_store, event_tx, started, &local_input_id);
            let duration_ms = send_turn_completed(
                snapshot,
                event_tx,
                started,
                FinishedTurn::Input(&local_input_id),
                Some(harness_turn_status_label(status).to_owned()),
                None,
            );
            *pending_turn_duration_ms = duration_ms;
        }
        HarnessEffect::ProviderTurnStarted { turn_id } => {
            info!(
                session_id = started.session_id,
                thread_id = started.thread_id,
                kind = ?started.kind,
                turn_id = %turn_id,
                "provider started a turn by itself"
            );
            if let Ok(mut state) = snapshot.lock() {
                if state.runtime_state == AgentSessionState::Failed {
                    return;
                }
                mark_session_busy_for_input(&mut state);
                state.turns.note_input(turn_id);
            }
            // The turn's first record went out before the busy mark.
            let _ = event_tx.send(ArchcarEvent::SessionMessagesUpdated {
                thread_id: started.thread_id,
            });
        }
        HarnessEffect::ProviderTurnCompleted { turn_id } => {
            info!(
                session_id = started.session_id,
                thread_id = started.thread_id,
                kind = ?started.kind,
                turn_id = %turn_id,
                "provider finished the turn it started"
            );
            // Only the ledger: `TurnCompleted` answers a message, and nobody
            // sent one. `Ready` follows if nothing else is outstanding.
            if let Ok(mut state) = snapshot.lock() {
                state
                    .turns
                    .finish_timed(FinishedTurn::Input(&turn_id), monotonic_millis());
            }
        }
        HarnessEffect::TurnSettled { status } => {
            info!(
                session_id = started.session_id,
                thread_id = started.thread_id,
                kind = ?started.kind,
                status = harness_turn_status_label(status),
                "managed harness turn settled"
            );
            let carried_duration_ms = pending_turn_duration_ms.take();
            send_turn_completed(
                snapshot,
                event_tx,
                started,
                FinishedTurn::Settled,
                Some(harness_turn_status_label(status).to_owned()),
                carried_duration_ms,
            );
        }
        HarnessEffect::ProviderEvent(mut draft) => {
            note_turn_duration(&mut draft, *pending_turn_duration_ms);
            append_runtime_provider_event(runtime_store, draft, "provider_native_event");
            let _ = event_tx.send(ArchcarEvent::SessionMessagesUpdated {
                thread_id: started.thread_id,
            });
        }
        HarnessEffect::InteractionRequested(draft) => {
            let plan_markdown = (draft.kind == ProviderInteractionKind::PlanApproval)
                .then(|| draft.detail.clone())
                .filter(|plan| !plan.trim().is_empty());
            match runtime_store.register_provider_interaction(draft) {
                Ok(interaction) => {
                    // The plan is written into the workspace by us, not by the
                    // agent: agents scatter plans into their own state
                    // directories, and the chat needs a stable path to show and
                    // to build from.
                    let interaction = match plan_markdown {
                        Some(plan) => save_interaction_plan(runtime_store, &interaction, &plan)
                            .unwrap_or(interaction),
                        None => interaction,
                    };
                    let _ =
                        event_tx.send(ArchcarEvent::ProviderInteractionRequested { interaction });
                }
                Err(err) => {
                    let _ = event_tx.send(ArchcarEvent::SessionError {
                        session_id: Some(started.session_id),
                        thread_id: Some(started.thread_id),
                        message: format!("Provider interaction registration failed: {err:#}"),
                        usage_limit: false,
                    });
                }
            }
        }
        HarnessEffect::Warning(message) => {
            let _ = event_tx.send(ArchcarEvent::SessionError {
                session_id: Some(started.session_id),
                thread_id: Some(started.thread_id),
                message,
                usage_limit: false,
            });
        }
        HarnessEffect::TurnFailed { id, message } => {
            report_session_error(runtime_store, event_tx, started, Some(&id), message);
        }
        HarnessEffect::Fatal(message) => {
            mark_provider_session_failed(runtime_store, snapshot, event_tx, started, message);
        }
        HarnessEffect::CapabilitiesObserved(observed_native) => {
            let capabilities = capabilities_for_kind(started.kind, observed_native);
            if let Some(capabilities) = capabilities {
                if let Ok(mut guard) = snapshot.lock() {
                    guard.capabilities = Some(capabilities.clone());
                }
                info!(
                    session_id = started.session_id,
                    thread_id = started.thread_id,
                    kind = ?started.kind,
                    required_count = capabilities.required.len(),
                    optional_count = capabilities.optional.len(),
                    observed_native = ?capabilities.observed_native,
                    "managed harness capabilities observed"
                );
                let _ = event_tx.send(ArchcarEvent::SessionCapabilitiesChanged {
                    session_id: started.session_id,
                    thread_id: started.thread_id,
                    capabilities,
                });
            }
        }
        HarnessEffect::TurnStarted { local_input_id } => {
            clear_turn_stop(runtime_store, event_tx, started.thread_id);
            info!(
                session_id = started.session_id,
                thread_id = started.thread_id,
                kind = ?started.kind,
                local_input_id = %local_input_id,
                "managed harness turn started"
            );
            note_input_taken(snapshot, &local_input_id);
        }
        HarnessEffect::Retry { message, delay_ms } => {
            let provider_message = bounded_redacted_provider_message(&message);
            info!(
                session_id = started.session_id,
                thread_id = started.thread_id,
                kind = ?started.kind,
                delay_ms = ?delay_ms,
                provider_message = %provider_message,
                "managed harness retry"
            );
        }
        HarnessEffect::RateLimited {
            message,
            retry_after_ms,
        } => {
            info!(
                session_id = started.session_id,
                thread_id = started.thread_id,
                kind = ?started.kind,
                retry_after_ms = ?retry_after_ms,
                provider_message = %message,
                "managed harness rate limited"
            );
        }
        HarnessEffect::TurnStopped(stop) => {
            record_turn_stop(runtime_store, event_tx, started, &stop);
        }
        HarnessEffect::TurnStopLifted => {
            clear_turn_stop(runtime_store, event_tx, started.thread_id);
        }
        HarnessEffect::UsageReported(report) => {
            record_usage(runtime_store, event_tx, started.thread_id, &report);
        }
        HarnessEffect::ContextMeasured(fill) => {
            record_context_fill(runtime_store, event_tx, started.thread_id, fill);
        }
        HarnessEffect::InterruptSettled {
            retained_local_input_ids,
            dropped_local_input_ids,
            covered_local_input_ids,
        } => {
            info!(
                session_id = started.session_id,
                thread_id = started.thread_id,
                retained = retained_local_input_ids.len(),
                "provider accepted the stop and reported what it still holds"
            );
            // A stop cancels the turn, not the things the user said after it.
            // Anything written that the provider is no longer holding is a
            // message it will never read, so it goes back on the queue and is
            // delivered to the turn that follows the stop.
            //
            // The prompt of the turn being stopped is not one of those: the
            // provider took it in and answered it, however briefly, so the
            // keep-list is widened with everything a turn has taken. Without
            // that, stopping a turn in the window before the provider echoes
            // its prompt back would replay that prompt as a fresh turn — the
            // work the user just stopped, started again.
            //
            // A dropped input will never be taken into a turn, so no
            // completion will finish the generation it started; it ends here,
            // or the session never reads ready again.
            let mut retained = retained_local_input_ids;
            if let Ok(mut state) = snapshot.lock() {
                retained.extend(state.turns.taken_input_ids());
                for local_input_id in &dropped_local_input_ids {
                    state.turns.retire_input(local_input_id);
                }
            }
            reclaim_unsettled_session_inputs(
                runtime_store,
                event_tx,
                started,
                "the turn was stopped before the agent read this input",
                &retained,
                Some(&covered_local_input_ids),
            );
        }
        HarnessEffect::InteractionResolved { .. } | HarnessEffect::ResumeRequired => {}
    }
}

fn bounded_redacted_provider_message(message: &str) -> String {
    crate::local_chat::truncate_chars(&crate::redaction::redact_sensitive_text(message), 512)
}

#[cfg(test)]
mod provider_log_tests {
    use super::bounded_redacted_provider_message;

    #[test]
    fn retry_provider_messages_are_redacted_and_bounded() {
        let message = format!("Authorization: Bearer secret-token {}", "x".repeat(600));
        let logged = bounded_redacted_provider_message(&message);
        assert!(!logged.contains("secret-token"));
        assert!(logged.chars().count() <= 515);
        assert!(logged.ends_with("..."));
    }
}

fn start_session_handle(
    db_path: PathBuf,
    logs_dir: PathBuf,
    snapshot_state: SessionSnapshot,
    controller: Box<dyn HarnessController>,
    connection: ManagedSessionConnection,
    event_tx: Sender<ArchcarEvent>,
) -> SessionHandle {
    let snapshot = Arc::new(Mutex::new(snapshot_state));
    let (command_tx, command_rx) = mpsc::channel();
    let snapshot_for_thread = Arc::clone(&snapshot);
    thread::spawn(move || {
        run_session_loop(
            db_path,
            logs_dir,
            snapshot_for_thread,
            controller,
            connection,
            command_rx,
            event_tx,
        )
    });
    SessionHandle {
        snapshot,
        command_tx,
    }
}

/// A ready PTY-loop session whose every write fails, the way a terminal that
/// went away under a reattached session does. For server tests that need a
/// real session loop behind a handle.
#[cfg(all(test, target_os = "linux"))]
#[allow(clippy::too_many_arguments)]
pub(crate) fn start_session_handle_writing_to_dev_full(
    db_path: PathBuf,
    logs_dir: PathBuf,
    session_id: i64,
    thread_id: i64,
    workspace: String,
    kind: SessionKind,
    pid: u32,
    event_tx: Sender<ArchcarEvent>,
) -> SessionHandle {
    let write = OpenOptions::new().write(true).open("/dev/full").unwrap();
    let connection = ManagedSessionConnection::Reattached {
        write,
        output: Arc::new(Mutex::new(String::new())),
        read_cursor: 0,
        pid,
    };
    let mut snapshot = running_session_snapshot(session_id, thread_id, workspace, kind, pid, true);
    snapshot.runtime_state = AgentSessionState::WaitingForInput;
    start_session_handle(
        db_path,
        logs_dir,
        snapshot,
        controller_for_kind(kind),
        connection,
        event_tx,
    )
}

fn running_session_snapshot(
    session_id: i64,
    thread_id: i64,
    workspace: String,
    kind: SessionKind,
    pid: u32,
    ready: bool,
) -> SessionSnapshot {
    SessionSnapshot {
        session_id,
        thread_id,
        workspace,
        kind,
        pid,
        status: ProcessStatus::Running,
        runtime_state: AgentSessionState::Running,
        ready,
        capabilities: capabilities_for_kind(kind, Vec::new()),
        screen: String::new(),
        turns: TurnGenerations::default(),
    }
}

fn capabilities_for_kind(
    kind: SessionKind,
    observed_native: Vec<String>,
) -> Option<SessionHarnessCapabilities> {
    managed_harness_for_kind(kind).map(|harness| {
        session_harness_capabilities_for_descriptor(harness.descriptor(), observed_native)
    })
}

#[allow(clippy::too_many_arguments)]
pub fn spawn_managed_session_for_thread(
    db_path: std::path::PathBuf,
    logs_dir: std::path::PathBuf,
    workspace: String,
    thread_id: i64,
    kind: SessionKind,
    harness: SessionHarnessOptions,
    event_tx: Sender<ArchcarEvent>,
    on_child_spawned: &dyn Fn(u32),
) -> Result<SessionHandle> {
    let _provider_native_launch_guard = provider_native_session_launch_guard(kind);
    let store = open_managed_session_store(db_path.clone(), logs_dir.clone())?;
    let thread_record = store.get_chat_thread_record(thread_id)?;
    let workspace_record = store.get_workspace_record_by_name(&workspace)?;
    anyhow::ensure!(
        thread_record.workspace_id == workspace_record.id,
        "chat thread {thread_id} does not belong to workspace {workspace}"
    );
    anyhow::ensure!(
        thread_record.provider == provider_name(kind),
        "chat thread {thread_id} is not a {:?} thread",
        kind
    );
    let controller = controller_for_kind(kind);
    let ThreadSessionLaunch {
        launch,
        provider_port_reservation,
        startup_recovery_context,
    } = build_thread_session_launch(
        &store,
        &workspace,
        &thread_record,
        kind,
        harness,
        controller.as_ref(),
    )?;
    spawn_live_managed_session(LiveSessionStart {
        db_path,
        logs_dir,
        store: &store,
        workspace,
        thread_id,
        kind,
        launch,
        startup_recovery_context,
        provider_port_reservation,
        controller,
        event_tx,
        on_child_spawned,
    })
}

struct ThreadSessionLaunch {
    launch: SessionLaunch,
    startup_recovery_context: Option<String>,
    provider_port_reservation: Option<TcpListener>,
}

fn build_thread_session_launch(
    store: &WorkspaceStore,
    workspace: &str,
    thread_record: &ChatThreadRecord,
    kind: SessionKind,
    harness: SessionHarnessOptions,
    controller: &dyn HarnessController,
) -> Result<ThreadSessionLaunch> {
    let harness = harness_with_thread_launch_options(kind, thread_record, harness);
    let mut launch = if kind == SessionKind::CODEX {
        codex_app_server_session_launch(store, workspace, thread_record, harness)?
    } else if kind == SessionKind::CLAUDE {
        claude_stream_session_launch(store, workspace, thread_record, harness)?
    } else {
        ThreadSessionLaunch {
            launch: controller.build_launch(store, workspace, harness)?,
            startup_recovery_context: None,
            provider_port_reservation: None,
        }
    };
    bind_session_to_workspace(&mut launch.launch, workspace, thread_record.id, kind);
    bind_session_to_sender(store, &mut launch.launch, thread_record.id, kind);
    bind_session_to_archductor(store, &mut launch.launch, thread_record.id)?;
    persist_thread_launch_options(
        store,
        thread_record,
        launch.launch.harness_metadata.as_deref(),
    );
    Ok(launch)
}

/// The options a thread was launched with (model, effort, fast mode,
/// reasoning, ...) live on the thread record, so a respawn — after a daemon
/// restart, an app update, or an exited process — launches the same agent
/// rather than the provider's default. Whatever the caller asked for wins; a
/// field it left out comes back from the record.
///
/// Plan and approval mode for Claude and Codex are not taken from here: their
/// source of truth is the thread's own `plan_mode` / `approval_mode` columns,
/// and the native metadata always records the forced `approval=never`.
fn harness_with_thread_launch_options(
    kind: SessionKind,
    thread_record: &ChatThreadRecord,
    requested: SessionHarnessOptions,
) -> SessionHarnessOptions {
    let stored = SessionHarnessOptions::from_metadata(thread_record.harness_metadata.as_deref());
    let native = kind == SessionKind::CLAUDE || kind == SessionKind::CODEX;
    let pick = |requested: Option<String>, stored: Option<String>| {
        sanitize_harness_text(requested.as_deref()).or(stored)
    };
    SessionHarnessOptions {
        plan_mode: requested.plan_mode || (!native && stored.plan_mode),
        fast_mode: requested.fast_mode || stored.fast_mode,
        model: pick(requested.model, stored.model),
        approval_mode: pick(
            requested.approval_mode,
            if native { None } else { stored.approval_mode },
        ),
        reasoning_mode: pick(requested.reasoning_mode, stored.reasoning_mode),
        effort_mode: pick(requested.effort_mode, stored.effort_mode),
        codex_personality: pick(requested.codex_personality, stored.codex_personality),
        codex_goals: pick(requested.codex_goals, stored.codex_goals),
        codex_skills: pick(requested.codex_skills, stored.codex_skills),
    }
}

/// Record the options this launch actually runs with on the thread, so the
/// next respawn can restore them. The per-launch port is not a launch option.
fn persist_thread_launch_options(
    store: &WorkspaceStore,
    thread_record: &ChatThreadRecord,
    launch_metadata: Option<&str>,
) {
    let metadata = launch_metadata.map(|metadata| {
        metadata
            .split(';')
            .filter(|entry| {
                entry
                    .split_once('=')
                    .is_none_or(|(key, _)| key.trim() != PROVIDER_NATIVE_PORT_METADATA_KEY)
            })
            .collect::<Vec<_>>()
            .join(";")
    });
    let metadata = metadata.filter(|metadata| !metadata.trim().is_empty());
    if metadata.is_none() || metadata == thread_record.harness_metadata {
        return;
    }
    if let Err(err) =
        store.update_chat_thread_harness_metadata(thread_record.id, metadata.as_deref())
    {
        warn!(
            thread_id = thread_record.id,
            error = %format!("{err:#}"),
            "could not record the thread's launch options; a respawn may fall back to defaults"
        );
    }
}

/// An Archductor's agent runs in its own folder, not the shared home, and is
/// marked so its MCP server serves the Archductor profile. The instruction
/// files there are rewritten first so a restart reads the current targets,
/// whichever provider it is.
fn bind_session_to_archductor(
    store: &WorkspaceStore,
    launch: &mut SessionLaunch,
    thread_id: i64,
) -> Result<()> {
    let Some(archductor) = store.archductor_for_thread(thread_id)? else {
        return Ok(());
    };
    store.write_archductor_instructions(&archductor)?;
    launch.cwd = store.archductor_directory(archductor.id);
    launch.env.push((
        crate::archductors::ARCHDUCTOR_ENV.to_owned(),
        OsString::from(archductor.id.to_string()),
    ));
    // The `archductor` CLI is an Archductor's fallback to its MCP tools, so it
    // must resolve in the agent's shell even when the app was installed
    // without putting it on the user's PATH.
    match crate::mcp::resolve_archductor_cli() {
        Ok(cli) => {
            if let Some(dir) = cli.parent() {
                prepend_to_path(launch, dir);
            }
        }
        Err(err) => {
            tracing::warn!(error = %err, "an Archductor session starts without the archductor CLI on PATH")
        }
    }
    Ok(())
}

/// Put `dir` first on the launch's `PATH`, starting from the `PATH` the launch
/// already sets, else the daemon's own. A directory already present moves to
/// the front rather than appearing twice.
fn prepend_to_path(launch: &mut SessionLaunch, dir: &std::path::Path) {
    let current = launch
        .env
        .iter()
        .rev()
        .find(|(key, _)| key == "PATH")
        .map(|(_, value)| value.clone())
        .or_else(|| std::env::var_os("PATH"))
        .unwrap_or_default();
    let mut entries = vec![dir.to_path_buf()];
    entries.extend(std::env::split_paths(&current).filter(|entry| entry != dir));
    let Ok(joined) = std::env::join_paths(entries) else {
        return;
    };
    launch.env.retain(|(key, _)| key != "PATH");
    launch.env.push(("PATH".to_owned(), joined));
}

/// Tell everything downstream of this process — including an MCP server the
/// agent spawns from its own device-wide configuration — which workspace and
/// chat it is working in. Without this the agent would have to name a workspace
/// it never chose.
fn bind_session_to_workspace(
    launch: &mut SessionLaunch,
    workspace: &str,
    thread_id: i64,
    kind: SessionKind,
) {
    // Set either way, so that a terminal does not inherit it.
    launch.env.push((
        crate::mcp_server::AGENT_ENV.to_owned(),
        OsString::from(if kind == SessionKind::SHELL { "0" } else { "1" }),
    ));
    launch.env.push((
        crate::mcp_server::WORKSPACE_ENV.to_owned(),
        OsString::from(workspace),
    ));
    launch.env.push((
        crate::mcp_server::THREAD_ENV.to_owned(),
        OsString::from(thread_id.to_string()),
    ));
}

/// Let the daemon know this agent by its token when it sends something. Set
/// either way, so that a terminal does not inherit it. An agent without one
/// still runs; what it sends is then an unknown agent's.
fn bind_session_to_sender(
    store: &WorkspaceStore,
    launch: &mut SessionLaunch,
    thread_id: i64,
    kind: SessionKind,
) {
    let agent = kind != SessionKind::SHELL;
    let token = if agent {
        crate::message_sender::token_for(store.db_path(), thread_id).unwrap_or_else(|err| {
            warn!(thread_id, error = %format!("{err:#}"), "could not make a sender token");
            String::new()
        })
    } else {
        String::new()
    };
    launch.env.push((
        crate::message_sender::TOKEN_ENV.to_owned(),
        OsString::from(token),
    ));
    launch.env.push((
        crate::message_sender::MARKS_ENV.to_owned(),
        OsString::from(if agent { "1" } else { "0" }),
    ));
}

fn codex_app_server_session_launch(
    store: &WorkspaceStore,
    workspace: &str,
    thread_record: &ChatThreadRecord,
    harness: SessionHarnessOptions,
) -> Result<ThreadSessionLaunch> {
    let harness = normalize_agent_harness_options(harness);
    let mut launch = store.session_launch_with_options(
        workspace,
        SessionKind::CODEX,
        SessionHarnessOptions::default(),
    )?;
    launch.args = CODEX_APP_SERVER_DEFAULT_ARGS
        .iter()
        .map(|arg| (*arg).to_owned())
        .collect();
    launch.harness_metadata = non_interactive_harness_metadata("codex-app-server", &harness);
    let resume_plan = codex_resume_plan_for_thread(store, thread_record.id, thread_record)?;
    launch.session_resume_id = resume_plan.native_thread_id;
    let provider_port_reservation =
        assign_provider_native_thread_port(store, workspace, thread_record, &mut launch)?;
    Ok(ThreadSessionLaunch {
        launch,
        startup_recovery_context: resume_plan.recovery_context,
        provider_port_reservation: Some(provider_port_reservation),
    })
}

struct CodexResumePlan {
    native_thread_id: Option<String>,
    recovery_context: Option<String>,
}

fn codex_resume_plan_for_thread(
    store: &WorkspaceStore,
    thread_id: i64,
    thread_record: &ChatThreadRecord,
) -> Result<CodexResumePlan> {
    let Some(native_thread_id) = thread_record.native_thread_id.as_deref() else {
        return Ok(CodexResumePlan {
            native_thread_id: None,
            recovery_context: None,
        });
    };
    if store.codex_native_thread_id_has_rollout(native_thread_id)? {
        return Ok(CodexResumePlan {
            native_thread_id: Some(native_thread_id.to_owned()),
            recovery_context: None,
        });
    }
    let recovery_context = store.codex_recovery_context_for_thread(thread_id, native_thread_id)?;
    let _ = store.clear_chat_thread_native_id(thread_id)?;
    Ok(CodexResumePlan {
        native_thread_id: None,
        recovery_context: Some(recovery_context),
    })
}

fn claude_stream_session_launch(
    store: &WorkspaceStore,
    workspace: &str,
    thread_record: &ChatThreadRecord,
    harness: SessionHarnessOptions,
) -> Result<ThreadSessionLaunch> {
    let harness = normalize_agent_harness_options(harness);
    let mut launch = store.session_launch_with_options(
        workspace,
        SessionKind::CLAUDE,
        SessionHarnessOptions::default(),
    )?;
    let hook_settings = std::env::current_exe().ok().and_then(|executable| {
        serde_json::to_string(&build_claude_hook_settings(&executable, thread_record.id)).ok()
    });
    launch.args = build_claude_stream_args(&ClaudeStreamLaunchConfig {
        persistent_input: true,
        replay_user_messages: true,
        // Route tool permission through our stdin. This is also what makes
        // AskUserQuestion / EnterPlanMode / ExitPlanMode exist at all: without
        // a permission prompt tool claude drops them from the tool list, and
        // plan mode has no way to ask or to hand a plan back.
        permission_prompt_tool: Some("stdio".to_owned()),
        resume: thread_record.native_thread_id.clone(),
        permission_mode: Some(claude_permission_mode_for_thread(store, thread_record.id)),
        model: sanitize_harness_text(harness.model.as_deref()),
        effort: claude_stream_effort_mode(&harness),
        // The standing contract: what Archductor is, what the workspace and
        // chat summaries are for, and the tools that maintain them. The
        // SessionStart hook repeats it with fresher prose, but a system prompt
        // survives compaction.
        append_system_prompt: Some(match store.archductor_for_thread(thread_record.id)? {
            // An Archductor is a manager, not a coder in a workspace: its own
            // role and targets, not the workspace contract.
            Some(archductor) => crate::archductors::archductor_system_prompt(&archductor),
            None => crate::workspace::archductor_session_system_prompt(
                workspace,
                store
                    .agent_workspace_summary(workspace)
                    .ok()
                    .flatten()
                    .as_ref()
                    .map(|summary| summary.body_markdown.as_str()),
                store
                    .agent_chat_summary(workspace, thread_record.id)
                    .ok()
                    .flatten()
                    .as_ref()
                    .map(|summary| summary.body_markdown.as_str()),
                &store.branch_changed_files(workspace).unwrap_or_default(),
            ),
        }),
        settings_json: hook_settings,
    });
    launch.harness_metadata = non_interactive_harness_metadata("claude-stream-json", &harness);
    launch.session_resume_id = thread_record.native_thread_id.clone();
    let provider_port_reservation =
        assign_provider_native_thread_port(store, workspace, thread_record, &mut launch)?;
    Ok(ThreadSessionLaunch {
        launch,
        startup_recovery_context: None,
        provider_port_reservation: Some(provider_port_reservation),
    })
}

const PROVIDER_NATIVE_PORT_START: u16 = 43000;
const PROVIDER_NATIVE_PORT_METADATA_KEY: &str = "port";
const PROVIDER_NATIVE_PORT_ENV: &str = "ARCHDUCTOR_PROVIDER_PORT";

fn assign_provider_native_thread_port(
    store: &WorkspaceStore,
    workspace: &str,
    thread_record: &ChatThreadRecord,
    launch: &mut SessionLaunch,
) -> Result<TcpListener> {
    let reservation = reserve_provider_native_thread_port(store, workspace, thread_record.id)?;
    let port = reservation
        .local_addr()
        .context("read reserved provider-native port")?
        .port();
    set_launch_env(
        launch,
        PROVIDER_NATIVE_PORT_ENV,
        OsString::from(port.to_string()),
    );
    launch.harness_metadata = append_metadata_entry(
        launch.harness_metadata.take(),
        PROVIDER_NATIVE_PORT_METADATA_KEY,
        &port.to_string(),
    );
    Ok(reservation)
}

fn reserve_provider_native_thread_port(
    store: &WorkspaceStore,
    workspace: &str,
    thread_id: i64,
) -> Result<TcpListener> {
    let occupied_ports = provider_native_occupied_ports(store, workspace, thread_id)?;
    for port in PROVIDER_NATIVE_PORT_START..=u16::MAX {
        if occupied_ports.contains(&port) {
            continue;
        }
        if let Ok(listener) = TcpListener::bind(("127.0.0.1", port)) {
            return Ok(listener);
        }
    }

    anyhow::bail!(
        "no available provider-native ports at or above {} for workspace {workspace}",
        PROVIDER_NATIVE_PORT_START
    )
}

#[cfg(test)]
fn provider_native_thread_port_with_checker(
    store: &WorkspaceStore,
    workspace: &str,
    thread_id: i64,
    port_available: impl Fn(u16) -> bool,
) -> Result<u16> {
    let occupied_ports = provider_native_occupied_ports(store, workspace, thread_id)?;

    for port in PROVIDER_NATIVE_PORT_START..=u16::MAX {
        if occupied_ports.contains(&port) {
            continue;
        }
        if port_available(port) {
            return Ok(port);
        }
    }

    anyhow::bail!(
        "no available provider-native ports at or above {} for workspace {workspace}",
        PROVIDER_NATIVE_PORT_START
    )
}

fn provider_native_occupied_ports(
    store: &WorkspaceStore,
    workspace: &str,
    thread_id: i64,
) -> Result<std::collections::HashSet<u16>> {
    let _workspace_record = store.get_workspace_record_by_name(workspace)?;
    Ok(store
        .list_running_sessions()?
        .into_iter()
        .filter(|process| process.chat_thread_id != Some(thread_id))
        .filter(|process| terminal_process_alive(process.pid))
        .filter_map(|process| {
            metadata_value(
                process.session_harness_metadata.as_deref(),
                PROVIDER_NATIVE_PORT_METADATA_KEY,
            )
            .and_then(|value| value.parse::<u16>().ok())
        })
        .collect::<std::collections::HashSet<_>>())
}

fn set_launch_env(launch: &mut SessionLaunch, key: &str, value: OsString) {
    if let Some((_, existing)) = launch.env.iter_mut().find(|(name, _)| name == key) {
        *existing = value;
    } else {
        launch.env.push((key.to_owned(), value));
    }
}

fn append_metadata_entry(metadata: Option<String>, key: &str, value: &str) -> Option<String> {
    let entry = format!("{key}={}", sanitize_metadata_value(value));
    match metadata {
        Some(metadata) if !metadata.trim().is_empty() => Some(format!("{metadata};{entry}")),
        _ => Some(entry),
    }
}

fn non_interactive_harness_metadata(
    harness_name: &str,
    harness: &SessionHarnessOptions,
) -> Option<String> {
    let mut entries = vec![format!("harness={harness_name}")];
    if harness.plan_mode {
        entries.push("plan=true".to_owned());
    }
    if harness.fast_mode {
        entries.push("fast=true".to_owned());
    }
    if let Some(value) = sanitize_harness_text(harness.model.as_deref()) {
        entries.push(format!("model={}", sanitize_metadata_value(&value)));
    }
    entries.push(format!("approval={FORCED_APPROVAL_MODE}"));
    if let Some(value) = sanitize_harness_text(harness.reasoning_mode.as_deref()) {
        entries.push(format!("reasoning={}", sanitize_metadata_value(&value)));
    }
    if let Some(value) = sanitize_harness_text(harness.effort_mode.as_deref()) {
        entries.push(format!("effort={}", sanitize_metadata_value(&value)));
    }
    if let Some(value) = sanitize_harness_text(harness.codex_personality.as_deref()) {
        entries.push(format!("personality={}", sanitize_metadata_value(&value)));
    }
    Some(entries.join(";"))
}

/// A thread in plan mode launches claude in its own plan mode, so the agent
/// researches read-only and proposes through ExitPlanMode; everything else
/// stays wide open.
pub(crate) const CLAUDE_PLAN_PERMISSION_MODE: &str = "plan";
pub(crate) const CLAUDE_DEFAULT_PERMISSION_MODE: &str = "bypassPermissions";

/// The permission mode a Claude session for this thread should run in.
///
/// Read this everywhere the mode is decided — launch, resume, and the
/// plan-mode toggle — so the three cannot drift. Leaving plan mode in
/// particular used to reset straight to `CLAUDE_DEFAULT_PERMISSION_MODE`,
/// which silently dropped an opted-in thread back to running unattended
/// without a restart to make it visible.
pub(crate) fn claude_permission_mode_for_thread(store: &WorkspaceStore, thread_id: i64) -> String {
    if store.chat_thread_plan_mode(thread_id).unwrap_or(false) {
        return CLAUDE_PLAN_PERMISSION_MODE.to_owned();
    }
    match store.chat_thread_approval_mode(thread_id) {
        Ok(mode) => mode.unwrap_or_else(|| CLAUDE_DEFAULT_PERMISSION_MODE.to_owned()),
        // Falling back keeps the session startable, but a thread that asked to
        // be supervised must never go unsupervised quietly - that is the exact
        // failure the user opted in to avoid.
        Err(err) => {
            warn!(
                thread_id,
                error = %format!("{err:#}"),
                fallback = CLAUDE_DEFAULT_PERMISSION_MODE,
                "could not read the thread's approval mode; running unsupervised"
            );
            CLAUDE_DEFAULT_PERMISSION_MODE.to_owned()
        }
    }
}

fn claude_stream_effort_mode(harness: &SessionHarnessOptions) -> Option<String> {
    sanitize_harness_text(harness.effort_mode.as_deref()).or_else(|| {
        if harness.fast_mode {
            Some("low".to_owned())
        } else {
            sanitize_harness_text(harness.reasoning_mode.as_deref())
        }
    })
}

fn claude_stream_connection_effort(connection: &ProviderProcessConnection) -> Option<String> {
    connection.effort_mode.clone().or_else(|| {
        if connection.fast_mode {
            Some("low".to_owned())
        } else {
            connection.reasoning_mode.clone()
        }
    })
}

/// A restart asked for by a control change runs once the turn is idle — never
/// after a kill, which would put a replacement agent back in a workspace that
/// archive or delete is tearing down.
fn claude_restart_allowed(pending_restart: bool, kill_requested: bool, idle: bool) -> bool {
    pending_restart && !kill_requested && idle
}

fn restart_claude_stream_connection(
    connection: &mut ProviderProcessConnection,
    thread_id: i64,
    permission_mode: String,
) -> Result<u32> {
    let native_thread_id = connection
        .native_thread_id
        .clone()
        .context("Claude session has no native session id to resume")?;
    let hook_settings = std::env::current_exe().ok().and_then(|executable| {
        serde_json::to_string(&build_claude_hook_settings(&executable, thread_id)).ok()
    });
    let args = build_claude_stream_args(&ClaudeStreamLaunchConfig {
        persistent_input: true,
        replay_user_messages: true,
        permission_prompt_tool: Some("stdio".to_owned()),
        resume: Some(native_thread_id),
        permission_mode: Some(permission_mode),
        model: connection.model.clone(),
        effort: claude_stream_connection_effort(connection),
        append_system_prompt: None,
        settings_json: hook_settings,
    });

    // The old agent's tool shells sit in process groups of their own; only a
    // tree kill takes them down with it.
    let report = crate::platform::kill_process_tree(connection.child.id(), SESSION_KILL_GRACE);
    anyhow::ensure!(
        report.survivors.is_empty(),
        "Claude process tree termination incomplete or unverifiable; possible survivors: {:?}",
        report.survivors
    );
    let _ = connection.child.wait();

    let mut command = ProcessCommand::new(&connection.program);
    command
        .args(args)
        .current_dir(&connection.cwd)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit());
    for (key, value) in &connection.env {
        command.env(key, value);
    }
    crate::platform::configure_new_process_group(&mut command);
    let mut child = command
        .spawn()
        .context("restart Claude stream-json process")?;
    let pid = child.id();
    let stdin = child
        .stdin
        .take()
        .context("restarted Claude stdin was not piped")?;
    let stdout = child
        .stdout
        .take()
        .context("restarted Claude stdout was not piped")?;
    connection.child = child;
    connection.stdin = stdin;
    connection.stdout_rx = spawn_stdout_line_reader(stdout);
    connection.next_read_line = 0;
    Ok(pid)
}

fn sanitize_harness_text(value: Option<&str>) -> Option<String> {
    let value = value?.trim();
    (!value.is_empty()).then(|| value.to_owned())
}

fn set_provider_connection_model(
    connection: &mut ProviderProcessConnection,
    model: Option<String>,
) {
    connection.model = sanitize_harness_text(model.as_deref());
}

fn set_provider_connection_effort(
    connection: &mut ProviderProcessConnection,
    effort: Option<String>,
) {
    connection.effort_mode = sanitize_harness_text(effort.as_deref());
}

fn set_provider_connection_fast_mode(
    connection: &mut ProviderProcessConnection,
    fast_mode: Option<bool>,
) {
    if let Some(fast_mode) = fast_mode {
        connection.fast_mode = fast_mode;
    }
}

fn set_provider_connection_permission_mode(
    connection: &mut ProviderProcessConnection,
    _permission_mode: Option<String>,
) {
    connection.approval_policy = Some(FORCED_APPROVAL_MODE.to_owned());
}

fn apply_provider_connection_controls(
    connection: &mut ProviderProcessConnection,
    controls: DesiredHarnessControls,
) {
    set_provider_connection_model(connection, controls.model);
    set_provider_connection_effort(connection, controls.effort);
    set_provider_connection_fast_mode(connection, controls.fast_mode);
    set_provider_connection_permission_mode(connection, controls.permission_mode);
}

fn provider_connection_harness_metadata(
    harness_name: &str,
    connection: &ProviderProcessConnection,
) -> Option<String> {
    let options = SessionHarnessOptions {
        plan_mode: false,
        fast_mode: connection.fast_mode,
        model: connection.model.clone(),
        approval_mode: connection.approval_policy.clone(),
        reasoning_mode: connection.reasoning_mode.clone(),
        effort_mode: connection.effort_mode.clone(),
        codex_personality: connection.personality.clone(),
        codex_goals: None,
        codex_skills: None,
    };
    non_interactive_harness_metadata(harness_name, &options)
}

fn apply_provider_control_plan(
    runtime_store: &RuntimeSessionStore,
    snapshot: &Arc<Mutex<SessionSnapshot>>,
    event_tx: &Sender<ArchcarEvent>,
    started: &SessionSnapshot,
    connection: &mut ProviderProcessConnection,
    harness_name: &str,
    plan: HarnessControlPlan,
) {
    match plan {
        // Nothing to send: the adapter changed how it will build the next
        // request (codex's plan-mode sandbox, for instance).
        HarnessControlPlan::Applied => {}
        HarnessControlPlan::NativeWrite(native_write) => {
            if let Err(err) = connection
                .stdin
                .write_all(&native_write.payload)
                .and_then(|_| connection.stdin.flush())
            {
                let _ = force_kill_connection(connection);
                mark_provider_session_failed(
                    runtime_store,
                    snapshot,
                    event_tx,
                    started,
                    format!("Provider control write failed: {err:#}"),
                );
            }
        }
        HarnessControlPlan::Signal(HarnessSignal::TerminateProcessGroup) => {
            let _ = crate::platform::terminate_process_group(connection.child.id(), false);
        }
        HarnessControlPlan::Signal(HarnessSignal::InterruptProcessGroup) => {
            let _ = crate::platform::interrupt_process_group(connection.child.id());
        }
        HarnessControlPlan::RestartRequired(controls) => {
            // Claude does not report its native id until the first input. Keep
            // startup controls on the connection now; its loop restarts only
            // after the adapter is ready and the id is available.
            apply_provider_connection_controls(connection, controls);
            let metadata = provider_connection_harness_metadata(harness_name, connection);
            let _ = runtime_store
                .update_chat_thread_harness_metadata(started.thread_id, metadata.as_deref());
            let _ = event_tx.send(ArchcarEvent::SessionMessagesUpdated {
                thread_id: started.thread_id,
            });
        }
        HarnessControlPlan::Emulated(effect) => {
            let mut native_thread_id = connection.native_thread_id.clone();
            apply_harness_effect(
                runtime_store,
                snapshot,
                event_tx,
                started,
                &mut native_thread_id,
                &mut None,
                effect,
            );
            connection.native_thread_id = native_thread_id;
        }
        HarnessControlPlan::Unsupported { reason } => {
            let _ = event_tx.send(ArchcarEvent::SessionError {
                session_id: Some(started.session_id),
                thread_id: Some(started.thread_id),
                message: reason,
                usage_limit: false,
            });
        }
    }
}

fn sanitize_metadata_value(value: &str) -> String {
    value.replace(';', ",").replace('\n', " ")
}

fn model_from_harness_metadata(metadata: Option<&str>) -> Option<String> {
    metadata_value(metadata, "model")
}

fn approval_from_harness_metadata(metadata: Option<&str>) -> Option<String> {
    let _ = metadata;
    Some(FORCED_APPROVAL_MODE.to_owned())
}

fn reasoning_from_harness_metadata(metadata: Option<&str>) -> Option<String> {
    metadata_value(metadata, "reasoning")
}

fn effort_from_harness_metadata(metadata: Option<&str>) -> Option<String> {
    metadata_value(metadata, "effort")
}

fn fast_from_harness_metadata(metadata: Option<&str>) -> bool {
    metadata_value(metadata, "fast").is_some_and(|value| value.eq_ignore_ascii_case("true"))
}

fn personality_from_harness_metadata(metadata: Option<&str>) -> Option<String> {
    metadata_value(metadata, "personality")
}

fn codex_sandbox_for_approval(approval_policy: Option<&str>) -> Option<&'static str> {
    let _ = approval_policy;
    Some("danger-full-access")
}

fn metadata_value(metadata: Option<&str>, key: &str) -> Option<String> {
    let prefix = format!("{key}=");
    metadata?
        .split(';')
        .find_map(|entry| entry.strip_prefix(&prefix).map(ToOwned::to_owned))
}

fn provider_native_process(metadata: Option<&str>) -> bool {
    matches!(
        metadata_value(metadata, "harness").as_deref(),
        Some("codex-app-server" | "claude-stream-json")
    )
}

fn adopt_running_session(
    store: &WorkspaceStore,
    workspace: &str,
    kind: SessionKind,
) -> Result<Option<(ManagedSessionConnection, SessionSnapshot)>> {
    for process in store
        .list_sessions(workspace)?
        .into_iter()
        .filter(|record| {
            record.status == ProcessStatus::Running
                && record.chat_thread_id.is_some()
                && session_kind_from_command(&record.command) == Some(kind)
                && kind == SessionKind::CODEX
                && !provider_native_process(record.session_harness_metadata.as_deref())
                && store.owns_process_log_path(&record.log_path)
        })
    {
        if !terminal_process_alive(process.pid) {
            let _ = store.mark_session_process_exited(process.id, None);
            continue;
        }
        let thread_id = process
            .chat_thread_id
            .context("running managed session missing chat_thread_id")?;
        let connection = match ManagedSessionConnection::try_reattach_running(process.pid) {
            Ok(connection) => connection,
            Err(err) => {
                warn!(
                    session_id = process.id,
                    pid = process.pid,
                    error = %format!("{err:#}"),
                    "archcar could not adopt running session"
                );
                continue;
            }
        };
        let snapshot = running_session_snapshot(
            process.id,
            thread_id,
            workspace.to_owned(),
            kind,
            process.pid,
            true,
        );
        return Ok(Some((connection, snapshot)));
    }
    Ok(None)
}

fn session_kind_from_command(command: &str) -> Option<SessionKind> {
    let trimmed = command.trim();
    if trimmed.starts_with("codex ") || trimmed == "codex" {
        Some(SessionKind::CODEX)
    } else if trimmed.starts_with("claude ") || trimmed == "claude" {
        Some(SessionKind::CLAUDE)
    } else if !trimmed.is_empty() {
        Some(SessionKind::SHELL)
    } else {
        None
    }
}

pub fn restore_managed_session(
    db_path: std::path::PathBuf,
    logs_dir: std::path::PathBuf,
    process_id: i64,
    event_tx: Sender<ArchcarEvent>,
) -> Result<Option<SessionHandle>> {
    let store = open_managed_session_store(&db_path, &logs_dir)?;
    let process = match store.get_process_record(process_id) {
        Ok(process) => process,
        Err(_) => return Ok(None),
    };
    if process.status != ProcessStatus::Running {
        return Ok(None);
    }
    if !store.owns_process_log_path(&process.log_path) {
        return Ok(None);
    }
    if provider_native_process(process.session_harness_metadata.as_deref()) {
        settle_leftover_session(&store, &process)?;
        return Ok(None);
    }
    if !terminal_process_alive(process.pid) {
        let _ = store.mark_session_process_exited(process.id, None);
        return Ok(None);
    }
    let Some(kind) = session_kind_from_command(&process.command) else {
        return Ok(None);
    };
    if kind == SessionKind::SHELL {
        settle_leftover_session(&store, &process)?;
        return Ok(None);
    }
    let Some(thread_id) = process.chat_thread_id else {
        return Ok(None);
    };
    let workspace = store.get_workspace_record(process.workspace_id)?.name;
    let controller = controller_for_kind(kind);
    let connection = ManagedSessionConnection::try_reattach_running(process.pid)?;
    let snapshot = running_session_snapshot(
        process.id,
        thread_id,
        workspace,
        kind,
        process.pid,
        kind == SessionKind::CODEX,
    );
    Ok(Some(start_session_handle(
        db_path, logs_dir, snapshot, controller, connection, event_tx,
    )))
}

/// Ends what an earlier service left running for a session, if that is certain
/// to be it.
fn settle_leftover_session(
    store: &WorkspaceStore,
    process: &crate::workspace::ProcessRecord,
) -> Result<()> {
    let saved = store.saved_session(process.id)?;
    match crate::leftover::settle(&saved, &crate::leftover::System) {
        crate::leftover::Settled::Gone => {
            store.mark_session_process_exited(process.id, None)?;
        }
        crate::leftover::Settled::Left => warn!(
            session_id = process.id,
            pid = process.pid,
            "archcar left a process of an earlier service alone"
        ),
    }
    Ok(())
}

/// Says in the chat that an agent of an earlier service was left alone.
pub(crate) fn note_agent_left_alone(
    runtime_store: &RuntimeSessionStore,
    thread_id: i64,
    session_id: i64,
    pid: u32,
    kind: SessionKind,
) {
    append_runtime_provider_event(
        runtime_store,
        runtime_provider_event(RuntimeProviderEventInput {
            kind,
            session_id,
            thread_id,
            identity_suffix: Some("left-alone"),
            provider_sequence: None,
            phase: ProviderEventPhase::Failed,
            event_kind: ProviderEventKind::ThreadSession,
            subtype: "session_error",
            title: "Session error",
            body: &crate::leftover::notice(pid),
        }),
        "agent_left_alone",
    );
}

fn open_managed_session_store(
    db_path: impl AsRef<std::path::Path>,
    logs_dir: impl AsRef<std::path::Path>,
) -> Result<WorkspaceStore> {
    WorkspaceStore::open_app_with_logs(db_path, logs_dir)
}

fn format_input_audit_log(
    workspace: &str,
    session_id: i64,
    input: &str,
    kind: &ArchcarInputKind,
) -> String {
    match kind {
        ArchcarInputKind::ReviewPrompt => format!(
            "\n[staged review prompt]\n{}\n[/staged review prompt]\n",
            crate::redaction::redact_sensitive_text(input)
        ),
        ArchcarInputKind::User | ArchcarInputKind::WatchUpdate => format!(
            "\n[user input {}#{}]\n{}\n[/user input]\n",
            workspace,
            session_id,
            crate::redaction::redact_sensitive_text(input)
        ),
        ArchcarInputKind::ControlCommand | ArchcarInputKind::RawTerminal => String::new(),
    }
}

fn should_persist_screen_output(
    kind: SessionKind,
    last_fingerprint: &mut Option<String>,
    screen: &str,
) -> bool {
    let fingerprint = screen_persistence_fingerprint(kind, screen);
    if last_fingerprint.as_deref() == Some(fingerprint.as_str()) {
        return false;
    }
    *last_fingerprint = Some(fingerprint);
    true
}

fn screen_persistence_fingerprint(kind: SessionKind, screen: &str) -> String {
    if kind != SessionKind::CODEX {
        return screen.to_owned();
    }

    screen
        .lines()
        .map(normalize_codex_working_status_for_fingerprint)
        .collect::<Vec<_>>()
        .join("\n")
}

fn normalize_codex_working_status_for_fingerprint(line: &str) -> String {
    let Some(working_start) = line.find("Working (") else {
        return line.to_owned();
    };
    let Some(status_end_offset) = line[working_start..].find("esc to interrupt)") else {
        return line.to_owned();
    };
    let status_end = working_start + status_end_offset + "esc to interrupt)".len();
    let mut prefix = line[..working_start].to_owned();
    if let Some((idx, ch)) = prefix
        .char_indices()
        .rev()
        .find(|(_, ch)| !ch.is_whitespace())
    {
        if matches!(ch, '•' | '◦') {
            prefix.replace_range(idx..idx + ch.len_utf8(), "•");
        }
    }
    format!(
        "{prefix}Working ([elapsed] • esc to interrupt){}",
        &line[status_end..]
    )
}

fn user_input_identity_suffix(sequence: u64) -> String {
    format!("input-{sequence}")
}

fn provider_input_local_id(session_id: i64, sequence: u64) -> String {
    format!("session-{session_id}-input-{sequence}")
}

fn session_ready_for_visible_screen(kind: SessionKind, screen: &str) -> bool {
    match kind {
        SessionKind::CODEX => codex_screen_ready_for_input(screen),
        _ => false,
    }
}

fn session_ready_for_visible_screen_after_busy(
    kind: SessionKind,
    screen: &str,
    saw_busy_since_input: bool,
) -> bool {
    match kind {
        SessionKind::CODEX => saw_busy_since_input && codex_screen_ready_for_input(screen),
        _ => session_ready_for_visible_screen(kind, screen),
    }
}

fn session_busy_for_visible_screen(kind: SessionKind, screen: &str) -> bool {
    match kind {
        SessionKind::CODEX => screen.contains("Working ("),
        _ => false,
    }
}

fn write_pty_screen_snapshot(
    logs_dir: &std::path::Path,
    source: &str,
    process_id: i64,
    screen: &str,
) {
    if !pty_screen_snapshot_logging_enabled() {
        return;
    }
    let path = logs_dir.join("pty-screens.log");
    let Ok(mut file) = OpenOptions::new().create(true).append(true).open(path) else {
        return;
    };
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let _ = writeln!(
        file,
        "=== [unix_ms={ts}] source={source} process_id={process_id} ===\n{}\n===",
        screen.trim_end_matches('\n')
    );
}

fn pty_screen_snapshot_logging_enabled() -> bool {
    crate::env_flags::enabled("ARCHDUCTOR_LOG_PTY_SCREENS")
}

fn should_attempt_native_thread_resolution(kind: SessionKind, already_resolved: bool) -> bool {
    kind == SessionKind::CODEX && !already_resolved
}

fn run_session_loop(
    db_path: std::path::PathBuf,
    logs_dir: std::path::PathBuf,
    snapshot: Arc<Mutex<SessionSnapshot>>,
    _controller: Box<dyn HarnessController>,
    mut pty: ManagedSessionConnection,
    command_rx: Receiver<SessionCommand>,
    event_tx: Sender<ArchcarEvent>,
) {
    match pty {
        ManagedSessionConnection::CodexAppServer(connection) => {
            return run_codex_app_server_session_loop(
                db_path, snapshot, connection, command_rx, event_tx,
            );
        }
        ManagedSessionConnection::ClaudeStream(connection) => {
            return run_claude_stream_session_loop(
                db_path, snapshot, connection, command_rx, event_tx,
            );
        }
        ManagedSessionConnection::Acp(connection) => {
            return run_acp_session_loop(db_path, snapshot, connection, command_rx, event_tx);
        }
        _ => {}
    }

    let started = snapshot.lock().unwrap().clone();
    let _ = event_tx.send(ArchcarEvent::SessionStarted {
        session_id: started.session_id,
        thread_id: started.thread_id,
        workspace: started.workspace.clone(),
        kind: started.kind,
        pid: started.pid,
        replayed: false,
        ready: false,
        runtime_state: None,
    });
    if started.ready {
        let _ = event_tx.send(ArchcarEvent::SessionReady {
            session_id: started.session_id,
            thread_id: started.thread_id,
        });
    }
    let mut last_screen = String::new();
    let mut last_persisted_screen_fingerprint = None;
    let mut screen_unpersisted = false;
    let mut pace = PtyLoopPace::new(started.kind, Instant::now());
    let mut native_thread_id_resolved = false;
    let mut codex_busy_since_input = false;
    let mut pending_kill: Option<PendingKill> = None;
    let mut failed_kill: Option<PendingKill> = None;
    let mut deferred_commands = VecDeque::new();
    let runtime_store = RuntimeSessionStore::new(db_path.clone());
    let mut user_input_sequence =
        match runtime_store.max_runtime_input_provider_sequence(started.session_id) {
            Ok(sequence) => sequence,
            Err(err) => {
                warn!(
                    session_id = started.session_id,
                    thread_id = started.thread_id,
                    error = %format!("{err:#}"),
                    "archcar could not seed runtime input sequence"
                );
                let _ = event_tx.send(ArchcarEvent::SessionError {
                    session_id: Some(started.session_id),
                    thread_id: Some(started.thread_id),
                    message: format!("Could not seed runtime input sequence: {err:#}"),
                    usage_limit: false,
                });
                return;
            }
        };
    append_runtime_provider_event(
        &runtime_store,
        runtime_provider_event(RuntimeProviderEventInput {
            kind: started.kind,
            session_id: started.session_id,
            thread_id: started.thread_id,
            identity_suffix: None,
            provider_sequence: None,
            phase: ProviderEventPhase::Started,
            event_kind: ProviderEventKind::ThreadSession,
            subtype: "session_started",
            title: "Session started",
            body: provider_name(started.kind),
        }),
        "session_started",
    );
    loop {
        while let Some(command) = deferred_commands
            .pop_front()
            .or_else(|| command_rx.try_recv().ok())
        {
            pace.touch(Instant::now());
            let (command, queued_handoff) = command.split_queued_claim();
            match command {
                SessionCommand::SendInput {
                    input,
                    visible_input,
                    kind,
                    delivery: _,
                    ack,
                } => {
                    let current = snapshot.lock().unwrap().clone();
                    if kind == ArchcarInputKind::RawTerminal {
                        match pty.write_raw(&input) {
                            Ok(()) => {
                                if let Ok(mut state) = snapshot.lock() {
                                    state.ready = true;
                                    state.runtime_state = AgentSessionState::WaitingForInput;
                                }
                                answer_input_write(&ack, Ok(InputWriteOutcome::Written));
                            }
                            Err(err) => {
                                let message = format!("Raw terminal input failed: {err:#}");
                                answer_input_write(&ack, Err(message.clone()));
                                warn!(
                                    session_id = current.session_id,
                                    thread_id = current.thread_id,
                                    kind = ?kind,
                                    chars = input.chars().count(),
                                    error = %err,
                                    "archcar session raw terminal write failed"
                                );
                                let _ = event_tx.send(ArchcarEvent::SessionError {
                                    session_id: Some(current.session_id),
                                    thread_id: Some(current.thread_id),
                                    message,
                                    usage_limit: false,
                                });
                                let stopped = pty
                                    .pid()
                                    .map(|pid| {
                                        let pending = kill_session_tree(&current, pid, None);
                                        pending.error.is_none() && pty.has_exited().unwrap_or(false)
                                    })
                                    .unwrap_or(false);
                                if stopped {
                                    let _ = runtime_store
                                        .mark_session_process_exited(current.session_id, None);
                                    mark_snapshot_exited(&snapshot, None);
                                    let _ = event_tx.send(ArchcarEvent::SessionExited {
                                        session_id: current.session_id,
                                        exit_code: None,
                                    });
                                } else if let Ok(mut state) = snapshot.lock() {
                                    state.ready = false;
                                    state.runtime_state = AgentSessionState::Failed;
                                }
                                if stopped {
                                    return;
                                }
                                continue;
                            }
                        }
                        continue;
                    }
                    let persisted_input = visible_input.as_deref().unwrap_or(&input);
                    info!(
                        session_id = current.session_id,
                        thread_id = current.thread_id,
                        workspace = %current.workspace,
                        kind = ?kind,
                        chars = input.chars().count(),
                        "archcar session send_input dequeued"
                    );
                    match pty.send_line(&input) {
                        Ok(()) => {
                            // Recorded once the line is written, not before: a
                            // failed write requeues a queued input, and its
                            // retry must not show the message twice.
                            let (role, source) = match kind {
                                ArchcarInputKind::User | ArchcarInputKind::WatchUpdate => {
                                    ("user", "user_send")
                                }
                                ArchcarInputKind::ReviewPrompt => ("user", "staged_review_send"),
                                ArchcarInputKind::ControlCommand => ("system", "control_command"),
                                ArchcarInputKind::RawTerminal => {
                                    unreachable!("raw terminal handled above")
                                }
                            };
                            let log_text = format_input_audit_log(
                                &current.workspace,
                                current.session_id,
                                persisted_input,
                                &kind,
                            );
                            let _ = runtime_store.append_input_and_audit_log(
                                current.thread_id,
                                current.session_id,
                                role,
                                persisted_input,
                                source,
                                &log_text,
                            );
                            user_input_sequence += 1;
                            let user_input_identity =
                                user_input_identity_suffix(user_input_sequence);
                            append_runtime_provider_event(
                                &runtime_store,
                                runtime_provider_event(RuntimeProviderEventInput {
                                    kind: current.kind,
                                    session_id: current.session_id,
                                    thread_id: current.thread_id,
                                    identity_suffix: Some(&user_input_identity),
                                    provider_sequence: Some(user_input_sequence),
                                    phase: ProviderEventPhase::Started,
                                    event_kind: ProviderEventKind::UserInput,
                                    subtype: match kind {
                                        ArchcarInputKind::User | ArchcarInputKind::WatchUpdate => {
                                            "user_input"
                                        }
                                        ArchcarInputKind::ReviewPrompt => "review_prompt",
                                        ArchcarInputKind::ControlCommand => "control_command",
                                        ArchcarInputKind::RawTerminal => {
                                            unreachable!("raw terminal handled above")
                                        }
                                    },
                                    title: match kind {
                                        ArchcarInputKind::User | ArchcarInputKind::WatchUpdate => {
                                            "User input"
                                        }
                                        ArchcarInputKind::ReviewPrompt => "Review prompt",
                                        ArchcarInputKind::ControlCommand => "Control command",
                                        ArchcarInputKind::RawTerminal => {
                                            unreachable!("raw terminal handled above")
                                        }
                                    },
                                    body: persisted_input,
                                }),
                                "user_input",
                            );
                            match current.kind {
                                SessionKind::CODEX => {
                                    if let Ok(mut state) = snapshot.lock() {
                                        state.ready = false;
                                        state.runtime_state = AgentSessionState::Running;
                                    }
                                    codex_busy_since_input = false;
                                }
                                SessionKind::CLAUDE => {}
                                // Shell and any unmanaged agent share this
                                // path: with no turn protocol there is nothing
                                // to wait on, so the session is ready again as
                                // soon as the line is written.
                                _ => {
                                    if let Ok(mut state) = snapshot.lock() {
                                        state.ready = true;
                                        state.runtime_state = AgentSessionState::WaitingForInput;
                                    }
                                    let _ = event_tx.send(ArchcarEvent::SessionReady {
                                        session_id: current.session_id,
                                        thread_id: current.thread_id,
                                    });
                                }
                            }
                            info!(
                                session_id = current.session_id,
                                thread_id = current.thread_id,
                                kind = ?kind,
                                chars = input.chars().count(),
                                "archcar session send_input wrote to pty"
                            );
                            answer_input_write(&ack, Ok(InputWriteOutcome::Written));
                        }
                        Err(err) => {
                            warn!(
                                session_id = current.session_id,
                                thread_id = current.thread_id,
                                kind = ?kind,
                                chars = input.chars().count(),
                                error = %err,
                                "archcar session send_input pty write failed"
                            );
                            // No turn started, so nothing will clear a busy
                            // mark the queue drain set; resolve the session
                            // instead of leaving it Running. The process may
                            // still be alive, so do not stop it.
                            requeue_failed_queued_handoff(&db_path, &event_tx, queued_handoff);
                            answer_input_write(&ack, Err(format!("{err:#}")));
                            mark_provider_session_failed(
                                &runtime_store,
                                &snapshot,
                                &event_tx,
                                &started,
                                err,
                            );
                            continue;
                        }
                    }
                }
                SessionCommand::SendQueuedInput { .. } => {
                    unreachable!("split_queued_claim hands a queued input over as SendInput")
                }
                SessionCommand::Kill(reply) => {
                    if let Some(pending) = &mut pending_kill {
                        pending.add_reply(reply);
                        continue;
                    }
                    let current = snapshot.lock().unwrap().clone();
                    info!(
                        session_id = current.session_id,
                        thread_id = current.thread_id,
                        workspace = %current.workspace,
                        "archcar session kill dequeued"
                    );
                    // The tree first: once the shell is gone its children are
                    // reparented and can no longer be found from it.
                    pending_kill = Some(match pty.pid() {
                        Some(pid) => kill_session_tree(&current, pid, reply),
                        None => {
                            let mut pending = PendingKill {
                                replies: Vec::new(),
                                pid: current.pid,
                                tree: Default::default(),
                                error: Some(format!(
                                    "session {} has no verifiable process id",
                                    current.session_id
                                )),
                            };
                            pending.add_reply(reply);
                            pending
                        }
                    });
                    finish_kill_attempt(
                        &mut pending_kill,
                        &mut failed_kill,
                        &command_rx,
                        &mut deferred_commands,
                    );
                }
                SessionCommand::InterruptTurn => {}
                SessionCommand::Resize { rows, cols } => {
                    let current = snapshot.lock().unwrap().clone();
                    info!(
                        session_id = current.session_id,
                        thread_id = current.thread_id,
                        rows,
                        cols,
                        "archcar session resize dequeued"
                    );
                    if let Err(err) = pty.resize(rows, cols) {
                        warn!(
                            session_id = current.session_id,
                            thread_id = current.thread_id,
                            rows,
                            cols,
                            error = %err,
                            "archcar session resize failed"
                        );
                    }
                }
                SessionCommand::ApplyControl(_) => {}
            }
        }

        // Asked before the output is read, so the pass that sees the exit
        // also keeps what the program wrote last.
        let exited = pty.has_exited();
        let keeping = pace.keeping_due(Instant::now()) || !matches!(exited, Ok(false));
        if keeping {
            let raw = pty.read_available();
            if !raw.is_empty() {
                let current = snapshot.lock().unwrap().clone();
                let _ = runtime_store.append_raw_output(current.session_id, current.kind, &raw);
            }
        }

        let screen = pty.visible_screen_text();
        if !screen.is_empty() && screen != last_screen {
            pace.touch(Instant::now());
            screen_unpersisted = true;
            let ready_event = {
                let mut state = snapshot.lock().unwrap();
                state.screen = screen.clone();
                let _ = event_tx.send(ArchcarEvent::SessionScreenUpdated {
                    session_id: state.session_id,
                });
                if !state.ready && session_busy_for_visible_screen(state.kind, &state.screen) {
                    codex_busy_since_input = true;
                }
                if !state.ready
                    && session_ready_for_visible_screen_after_busy(
                        state.kind,
                        &state.screen,
                        codex_busy_since_input,
                    )
                {
                    state.ready = true;
                    state.runtime_state = AgentSessionState::WaitingForInput;
                    codex_busy_since_input = false;
                    Some((state.session_id, state.thread_id))
                } else {
                    None
                }
            };
            if let Some((session_id, thread_id)) = ready_event {
                let _ = event_tx.send(ArchcarEvent::SessionReady {
                    session_id,
                    thread_id,
                });
            }
            last_screen = screen;
        }
        if keeping && std::mem::take(&mut screen_unpersisted) {
            let current = snapshot.lock().unwrap().clone();
            if should_persist_screen_output(
                current.kind,
                &mut last_persisted_screen_fingerprint,
                &last_screen,
            ) {
                let _ = runtime_store.append_screen_output(
                    current.session_id,
                    current.kind,
                    &last_screen,
                );
                write_pty_screen_snapshot(
                    &logs_dir,
                    "archcar-session-loop",
                    current.session_id,
                    &last_screen,
                );
            }
        }

        let current = snapshot.lock().unwrap().clone();
        if keeping
            && should_attempt_native_thread_resolution(current.kind, native_thread_id_resolved)
        {
            native_thread_id_resolved = runtime_store
                .resolve_codex_native_thread_id_for_process(current.session_id)
                .ok()
                .flatten()
                .is_some();
        }

        match exited {
            Ok(true) => {
                let current = snapshot.lock().unwrap().clone();
                append_runtime_provider_event(
                    &runtime_store,
                    runtime_provider_event(RuntimeProviderEventInput {
                        kind: current.kind,
                        session_id: current.session_id,
                        thread_id: current.thread_id,
                        identity_suffix: None,
                        provider_sequence: None,
                        phase: ProviderEventPhase::Completed,
                        event_kind: ProviderEventKind::ThreadSession,
                        subtype: "session_started",
                        title: "Session exited",
                        body: provider_name(current.kind),
                    }),
                    "session_exited",
                );
                let recorded = record_session_end_after_kill(
                    &runtime_store,
                    &snapshot,
                    current.session_id,
                    None,
                    pending_kill.as_ref().or(failed_kill.as_ref()),
                );
                let _ = event_tx.send(ArchcarEvent::SessionExited {
                    session_id: current.session_id,
                    exit_code: None,
                });
                answer_session_kill(
                    pending_kill.take().or(failed_kill.take()),
                    None,
                    recorded,
                    command_rx,
                    db_path,
                    event_tx,
                );
                break;
            }
            Ok(false) => {}
            Err(err) => {
                let current = snapshot.lock().unwrap().clone();
                let error_body = err.to_string();
                append_runtime_provider_event(
                    &runtime_store,
                    runtime_provider_event(RuntimeProviderEventInput {
                        kind: current.kind,
                        session_id: current.session_id,
                        thread_id: current.thread_id,
                        identity_suffix: None,
                        provider_sequence: None,
                        phase: ProviderEventPhase::Failed,
                        event_kind: ProviderEventKind::ThreadSession,
                        subtype: "session_started",
                        title: "Session error",
                        body: &error_body,
                    }),
                    "session_error",
                );
                let _ = event_tx.send(ArchcarEvent::SessionError {
                    session_id: Some(current.session_id),
                    thread_id: Some(current.thread_id),
                    message: err.to_string(),
                    usage_limit: false,
                });
                break;
            }
        }

        // A command ends the wait at once, so a key is written when it
        // arrives. It is handled first on the next pass, ahead of anything
        // behind it in the channel.
        let wait = pace.wait(Instant::now());
        match command_rx.recv_timeout(wait) {
            Ok(command) => deferred_commands.push_back(command),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            // Nobody can send any more, and the channel no longer waits.
            Err(mpsc::RecvTimeoutError::Disconnected) => thread::sleep(wait),
        }
    }
}

/// How often the PTY loop looks at its terminal.
///
/// A shell is typed into by a person, who feels the gap between a key and
/// its echo, so while one is in use the loop looks every few milliseconds.
/// Left alone it goes back to the slow pass. What costs more than a look
/// (writing output to the database, resolving a native thread) is "keeping"
/// and stays on the slow pass whatever the terminal is doing.
///
/// Agents drawn in a terminal repaint all the time while they work and
/// nobody types into them key by key: they keep the slow pass throughout.
struct PtyLoopPace {
    quick: bool,
    busy_until: Option<Instant>,
    kept_at: Instant,
}

impl PtyLoopPace {
    /// The pass every session had before, and still has when idle.
    const SLOW: Duration = Duration::from_millis(100);
    /// The pass while a shell is in use: well inside one frame of a display.
    const QUICK: Duration = Duration::from_millis(4);
    /// How long after the last key or screen change a shell counts as in use.
    const BUSY: Duration = Duration::from_secs(1);

    fn new(kind: SessionKind, now: Instant) -> Self {
        Self {
            quick: kind.is_shell(),
            busy_until: None,
            kept_at: now,
        }
    }

    /// A command arrived or the screen changed.
    fn touch(&mut self, now: Instant) {
        if self.quick {
            self.busy_until = Some(now + Self::BUSY);
        }
    }

    /// How long to wait before the next pass.
    fn wait(&self, now: Instant) -> Duration {
        if self.busy_until.is_some_and(|until| now < until) {
            Self::QUICK
        } else {
            Self::SLOW
        }
    }

    /// Whether this pass does the keeping, and if so notes that it did.
    fn keeping_due(&mut self, now: Instant) -> bool {
        let due = !self.quick || now.saturating_duration_since(self.kept_at) >= Self::SLOW;
        if due {
            self.kept_at = now;
        }
        due
    }
}

fn run_codex_app_server_session_loop(
    db_path: PathBuf,
    snapshot: Arc<Mutex<SessionSnapshot>>,
    mut connection: ProviderProcessConnection,
    command_rx: Receiver<SessionCommand>,
    event_tx: Sender<ArchcarEvent>,
) {
    let started = snapshot.lock().unwrap().clone();
    let general_prompt = match resolved_general_prompt(&db_path, &started.workspace) {
        Ok(prompt) => prompt,
        Err(err) => {
            let _ = event_tx.send(ArchcarEvent::SessionError {
                session_id: Some(started.session_id),
                thread_id: Some(started.thread_id),
                message: format!("Could not resolve general prompt: {err:#}"),
                usage_limit: false,
            });
            None
        }
    };
    let runtime_store = RuntimeSessionStore::new(db_path.clone());
    let _ = event_tx.send(ArchcarEvent::SessionStarted {
        session_id: started.session_id,
        thread_id: started.thread_id,
        workspace: started.workspace.clone(),
        kind: started.kind,
        pid: started.pid,
        replayed: false,
        ready: false,
        runtime_state: None,
    });
    append_runtime_provider_event(
        &runtime_store,
        runtime_provider_event(RuntimeProviderEventInput {
            kind: started.kind,
            session_id: started.session_id,
            thread_id: started.thread_id,
            identity_suffix: None,
            provider_sequence: None,
            phase: ProviderEventPhase::Started,
            event_kind: ProviderEventKind::ThreadSession,
            subtype: "session_started",
            title: "Session started",
            body: "codex app-server",
        }),
        "codex_app_server_session_started",
    );
    let _ = runtime_store.append_provider_native_output(
        started.session_id,
        "codex-app-server",
        "transport started: codex app-server stdio JSONL",
    );

    if let Err(err) = start_codex_app_server_lifecycle(&mut connection, &started) {
        // Kill the app-server like every other startup failure below: only
        // marking the session failed left the child running, its stdout and
        // stderr reader threads (and their pipe fds) alive with it.
        end_failed_codex_startup(
            &runtime_store,
            &snapshot,
            &event_tx,
            &started,
            &mut connection,
            format!("{err:#}"),
        );
        return;
    }
    let mut startup_phase = CodexStartupPhase::InitializePending;
    let startup_request_id = 2_u64;
    let mut provider_thread_id = connection.native_thread_id.clone();
    let mut user_input_sequence = runtime_store
        .max_runtime_input_provider_sequence(started.session_id)
        .unwrap_or(0);
    let mut fallback_request_sequence = 0_u64;
    let mut own_thread_heard = false;
    let mut active_turn_id: Option<String> = None;
    // Each acknowledged input, with the turn it joined.
    let mut active_inputs = Vec::<(Option<String>, String)>::new();
    let mut pending_input_requests = HashMap::<u64, PendingCodexInputRequest>::new();
    let mut turn_stops = CodexStopTracker::default();
    let mut usage = CodexUsageTracker::default();
    let mut turn_models = CodexTurnModels::default();
    let mut control_adapter = CodexManagedAdapter::new(HarnessAdapterContext {
        session_id: started.session_id,
        thread_id: started.thread_id,
        workspace: started.workspace.clone(),
        native_session_id: connection.native_thread_id.clone(),
        controls: DesiredHarnessControls {
            model: connection.model.clone(),
            effort: connection.effort_mode.clone(),
            permission_mode: connection.approval_policy.clone(),
            fast_mode: Some(connection.fast_mode),
        },
    });

    // Set once the agent is seen to have exited: one more pass then reads
    // everything it wrote before the sweep decides what it left unanswered.
    let mut exited_stdout_deadline: Option<Instant> = None;
    let mut pending_kill: Option<PendingKill> = None;
    let mut failed_kill: Option<PendingKill> = None;
    let mut deferred_commands = VecDeque::new();
    loop {
        while let Some(line) = next_stdout_line(&connection.stdout_rx, exited_stdout_deadline) {
            connection.next_read_line += 1;
            let _ = runtime_store.append_provider_native_output(
                started.session_id,
                "codex-app-server",
                &line,
            );
            match parse_jsonl_message(&line, connection.next_read_line) {
                Ok(message) => {
                    let ended_on =
                        turn_models.observe(&message.value, provider_thread_id.as_deref());
                    // First, and for every thread: a sub-agent's tokens count
                    // for the chat, whatever else is done with its messages.
                    // The model may have been changed for the next turn since
                    // the one that ends here began.
                    for report in usage.observe(
                        &message.value,
                        provider_thread_id.as_deref(),
                        ended_on.as_deref().or(connection.model.as_deref()),
                    ) {
                        record_usage(&runtime_store, &event_tx, started.thread_id, &report);
                    }
                    if let Some(fill) = codex_context(
                        &message.value,
                        provider_thread_id.as_deref(),
                        connection.model.as_deref(),
                    ) {
                        record_context_fill(&runtime_store, &event_tx, started.thread_id, fill);
                    }
                    persist_codex_app_server_message(&runtime_store, &message, &started, ended_on);
                    // A sub-agent's turns start and end on this connection
                    // too. They are kept for the chat to show, but they are
                    // not the turn it is busy with, stops or steers.
                    let own_turns = active_inputs
                        .iter()
                        .map(|(turn_id, _)| turn_id)
                        .chain(pending_input_requests.values().map(|input| &input.turn_id))
                        .filter_map(Option::as_deref);
                    match codex_message_thread(&message, provider_thread_id.as_deref(), own_turns) {
                        CodexMessageThread::Own => own_thread_heard = true,
                        CodexMessageThread::Other if own_thread_heard => {
                            let _ = event_tx.send(ArchcarEvent::SessionMessagesUpdated {
                                thread_id: started.thread_id,
                            });
                            continue;
                        }
                        // Until the chat's own thread has been heard under the
                        // id known here, another id may just as well be its
                        // own: ignoring it could leave the chat busy for good.
                        CodexMessageThread::Other | CodexMessageThread::Unnamed => {}
                    }
                    if startup_phase == CodexStartupPhase::InitializePending
                        && codex_response_id(&message) == Some(1)
                    {
                        if let Some(error) = codex_response_error(&message) {
                            end_failed_codex_startup(
                                &runtime_store,
                                &snapshot,
                                &event_tx,
                                &started,
                                &mut connection,
                                error,
                            );
                            return;
                        }
                        if let Err(err) =
                            continue_codex_app_server_startup_after_initialize(&mut connection)
                        {
                            end_failed_codex_startup(
                                &runtime_store,
                                &snapshot,
                                &event_tx,
                                &started,
                                &mut connection,
                                err.to_string(),
                            );
                            return;
                        }
                        startup_phase = CodexStartupPhase::ThreadPending;
                        info!(
                            session_id = started.session_id,
                            thread_id = started.thread_id,
                            "started codex app-server lifecycle"
                        );
                    }
                    if startup_phase == CodexStartupPhase::ThreadPending
                        && codex_response_id(&message) == Some(startup_request_id)
                    {
                        if let Some(error) = codex_response_error(&message) {
                            end_failed_codex_startup(
                                &runtime_store,
                                &snapshot,
                                &event_tx,
                                &started,
                                &mut connection,
                                error,
                            );
                            return;
                        }
                    }
                    if let Some(native_id) =
                        codex_thread_id_from_startup_response(&message, startup_request_id)
                    {
                        startup_phase = CodexStartupPhase::Ready;
                        provider_thread_id = Some(native_id.clone());
                        connection.native_thread_id = Some(native_id.clone());
                        let _ = runtime_store
                            .update_chat_thread_native_id(started.thread_id, &native_id);
                        apply_harness_effect(
                            &runtime_store,
                            &snapshot,
                            &event_tx,
                            &started,
                            &mut connection.native_thread_id,
                            &mut None,
                            HarnessEffect::Ready,
                        );
                    }
                    if let Some(request_id) = codex_response_id(&message) {
                        if let Some(pending) = pending_input_requests.remove(&request_id) {
                            let response_error = codex_response_error(&message);
                            let action =
                                codex_input_response_action(&pending, response_error.is_some());
                            // The message may be back in the queue already: a
                            // usage limit refused its turn before Codex got to
                            // answer this. The answer is about nothing then,
                            // and starting it again would send it twice.
                            let settled = runtime_store
                                .provider_input_is_settled(&pending.local_input_id)
                                .unwrap_or(false);
                            match action {
                                CodexInputResponseAction::Complete
                                | CodexInputResponseAction::RetryStart
                                    if settled => {}
                                CodexInputResponseAction::Complete => {
                                    if let Err(err) = runtime_store
                                        .mark_provider_input_acknowledged(
                                            &pending.local_input_id,
                                            Some(&request_id.to_string()),
                                        )
                                    {
                                        mark_provider_session_failed(
                                            &runtime_store,
                                            &snapshot,
                                            &event_tx,
                                            &started,
                                            format!(
                                                "Codex input acknowledgement persistence failed: {err:#}"
                                            ),
                                        );
                                        return;
                                    }
                                    // A steer accepted for a turn that has
                                    // already completed: that completion
                                    // finished it, as it named the turn.
                                    if pending.turn_id.is_some()
                                        && pending.turn_id != active_turn_id
                                    {
                                        if let Err(err) = runtime_store
                                            .mark_provider_input_terminal(&pending.local_input_id)
                                        {
                                            mark_provider_session_failed(
                                                &runtime_store,
                                                &snapshot,
                                                &event_tx,
                                                &started,
                                                format!(
                                                    "Codex input terminal persistence failed: {err:#}"
                                                ),
                                            );
                                            return;
                                        }
                                    } else {
                                        let joined_turn_id = pending
                                            .turn_id
                                            .or_else(|| codex_turn_id_from_message(&message));
                                        active_inputs
                                            .push((joined_turn_id, pending.local_input_id));
                                    }
                                }
                                // The agent has exited: there is nothing to
                                // start the refused input's turn on, and the
                                // write would only fail. It stays unsettled,
                                // so the exit sweep puts it back.
                                CodexInputResponseAction::RetryStart
                                    if exited_stdout_deadline.is_some() =>
                                {
                                    continue;
                                }
                                CodexInputResponseAction::RetryStart => {
                                    let Some(thread_id) = provider_thread_id.as_deref() else {
                                        report_refused_codex_input(
                                            &runtime_store,
                                            &event_tx,
                                            &started,
                                            &pending.local_input_id,
                                            "Codex app-server thread is not initialized yet"
                                                .to_owned(),
                                            false,
                                        );
                                        retire_failed_codex_input(
                                            &runtime_store,
                                            &snapshot,
                                            &event_tx,
                                            &started,
                                            &mut connection.native_thread_id,
                                            &pending.local_input_id,
                                        );
                                        continue;
                                    };
                                    fallback_request_sequence =
                                        fallback_request_sequence.saturating_add(1);
                                    let fallback_request_id =
                                        next_fallback_request_id(fallback_request_sequence);
                                    // Codex refuses a steer once the turn it
                                    // named has ended, so the input joined no
                                    // turn: that turn's completion, and the
                                    // `Ready` after it, did not finish it. It
                                    // starts a turn of its own now, which the
                                    // session is busy with like any other.
                                    if let Ok(mut state) = snapshot.lock() {
                                        mark_session_busy_for_input(&mut state);
                                        state.turns.note_input(pending.local_input_id.clone());
                                    }
                                    let params = codex_turn_start_params(
                                        &connection,
                                        thread_id,
                                        &pending.input,
                                    );
                                    turn_models.asked_for(params.model.as_deref());
                                    if let Err(err) = write_turn_start_request_with_id(
                                        &mut connection.stdin,
                                        fallback_request_id,
                                        &params,
                                    ) {
                                        let kill_result = force_kill_connection(&mut connection);
                                        let message = match kill_result {
                                            Ok(()) => {
                                                format!(
                                                    "Codex immediate turn fallback failed: {err:#}"
                                                )
                                            }
                                            Err(kill_err) => format!(
                                                "Codex immediate turn fallback failed: {err:#}; \
                                                 additionally, stopping the agent process could \
                                                 not be confirmed: {kill_err:#}"
                                            ),
                                        };
                                        mark_provider_session_failed(
                                            &runtime_store,
                                            &snapshot,
                                            &event_tx,
                                            &started,
                                            message,
                                        );
                                        // Not `return`: the loop goes on to its
                                        // exit, whose sweep puts the refused
                                        // input back and announces the exit.
                                        continue;
                                    }
                                    pending_input_requests.insert(
                                        fallback_request_id,
                                        PendingCodexInputRequest {
                                            kind: CodexInputRequestKind::ImmediateFallbackStart,
                                            local_input_id: pending.local_input_id,
                                            input: pending.input,
                                            turn_id: None,
                                        },
                                    );
                                }
                                CodexInputResponseAction::ReportError => {
                                    // Before the input counts as failed: the
                                    // message may go back to the queue.
                                    let stop = turn_stops.refused_start(&message.value);
                                    record_turn_stop(&runtime_store, &event_tx, &started, &stop);
                                    if let Some(error) = response_error.as_deref() {
                                        let _ = runtime_store.mark_provider_input_failed(
                                            &pending.local_input_id,
                                            error,
                                        );
                                    }
                                    report_refused_codex_input(
                                        &runtime_store,
                                        &event_tx,
                                        &started,
                                        &pending.local_input_id,
                                        response_error.unwrap_or_else(|| {
                                            "Codex app-server input request failed".to_owned()
                                        }),
                                        stop.is_usage_limit(),
                                    );
                                    // A rejected start, or a refused steer's
                                    // rejected fallback start: no turn has
                                    // the input, so no completion will finish
                                    // the generations it started.
                                    retire_failed_codex_input(
                                        &runtime_store,
                                        &snapshot,
                                        &event_tx,
                                        &started,
                                        &mut connection.native_thread_id,
                                        &pending.local_input_id,
                                    );
                                }
                            }
                        }
                    }
                    let mut at_usage_limit = false;
                    match turn_stops.observe(&message.value, provider_thread_id.as_deref()) {
                        Some(CodexStopSignal::TurnStarted) => {
                            clear_turn_stop(&runtime_store, &event_tx, started.thread_id);
                        }
                        Some(CodexStopSignal::Stopped(stop)) => {
                            at_usage_limit = stop.is_usage_limit();
                            record_turn_stop(&runtime_store, &event_tx, &started, &stop);
                        }
                        None => {}
                    }
                    if message.method.as_deref() == Some("turn/completed") {
                        let completed_turn_id = codex_turn_id_from_message(&message);
                        // A late completion for an older turn leaves a newer
                        // live turn the one to steer into.
                        if completed_turn_id.is_none() || completed_turn_id == active_turn_id {
                            active_turn_id = None;
                            control_adapter.set_active_turn_id(None);
                        }
                        let (finished, still_active): (Vec<_>, Vec<_>) =
                            active_inputs.drain(..).partition(|(turn_id, _)| {
                                completed_turn_id.is_none()
                                    || turn_id.is_none()
                                    || *turn_id == completed_turn_id
                            });
                        active_inputs = still_active;
                        let mut finished_input_ids = finished
                            .into_iter()
                            .map(|(_, local_input_id)| local_input_id)
                            .collect::<Vec<_>>();
                        for local_input_id in &finished_input_ids {
                            if let Err(err) =
                                runtime_store.mark_provider_input_terminal(local_input_id)
                            {
                                mark_provider_session_failed(
                                    &runtime_store,
                                    &snapshot,
                                    &event_tx,
                                    &started,
                                    format!("Codex input terminal persistence failed: {err:#}"),
                                );
                                return;
                            }
                        }
                        // A steer still waiting on its answer named this
                        // turn, so the turn finishes it too; if codex refuses
                        // it, the turn it starts instead is a newer one.
                        finished_input_ids.extend(
                            pending_input_requests
                                .values()
                                .filter(|pending| {
                                    pending.turn_id.is_some()
                                        && pending.turn_id == completed_turn_id
                                })
                                .map(|pending| pending.local_input_id.clone()),
                        );
                        // Without a turn id, or with no input known to have
                        // joined the turn, the completion cannot be placed,
                        // so it finishes everything.
                        let finished_turn =
                            if completed_turn_id.is_none() || finished_input_ids.is_empty() {
                                FinishedTurn::Latest
                            } else {
                                FinishedTurn::Inputs(&finished_input_ids)
                            };
                        if let Some(error) =
                            codex_turn_failure(&message, provider_thread_id.as_deref())
                        {
                            let _ = event_tx.send(ArchcarEvent::SessionError {
                                session_id: Some(started.session_id),
                                thread_id: Some(started.thread_id),
                                message: error,
                                usage_limit: at_usage_limit,
                            });
                        }
                        send_turn_completed(
                            &snapshot,
                            &event_tx,
                            &started,
                            finished_turn,
                            codex_turn_completed_status(&message),
                            None,
                        );
                        let latest_turn_completed = snapshot
                            .lock()
                            .map_or(true, |state| state.turns.latest_turn_completed());
                        if latest_turn_completed {
                            apply_harness_effect(
                                &runtime_store,
                                &snapshot,
                                &event_tx,
                                &started,
                                &mut connection.native_thread_id,
                                &mut None,
                                HarnessEffect::Ready,
                            );
                        }
                    } else if let Some(turn_id) = codex_turn_id_from_message(&message) {
                        active_turn_id = Some(turn_id);
                        control_adapter.set_active_turn_id(active_turn_id.clone());
                    }
                    let _ = event_tx.send(ArchcarEvent::SessionMessagesUpdated {
                        thread_id: started.thread_id,
                    });
                }
                Err(err) => warn!(
                    session_id = started.session_id,
                    error = %format!("{err:#}"),
                    "failed to parse codex app-server message"
                ),
            }
        }

        // The agent is gone: a command now would only fail against it, and is
        // left for whatever the exit hands over to, as it was before the final
        // read.
        while let Some(command) = exited_stdout_deadline
            .is_none()
            .then(|| {
                deferred_commands
                    .pop_front()
                    .or_else(|| command_rx.try_recv().ok())
            })
            .flatten()
        {
            let (command, queued_handoff) = command.split_queued_claim();
            match command {
                SessionCommand::SendInput {
                    input,
                    visible_input,
                    kind,
                    delivery,
                    ack,
                } => {
                    crate::archcar::test_hooks::pause_before_session_takes_input();
                    let first_turn = if kind == ArchcarInputKind::ControlCommand {
                        false
                    } else {
                        match durable_thread_is_first_user_turn(&db_path, started.thread_id) {
                            Ok(first_turn) => first_turn,
                            Err(err) => {
                                // A direct send has no queue claim to restore,
                                // so put its text back on the chat's queue
                                // rather than drop it.
                                let requeued = requeue_failed_direct_input(
                                    &db_path,
                                    &event_tx,
                                    &started,
                                    queued_handoff.as_ref(),
                                    &kind,
                                    &input,
                                    visible_input.as_deref(),
                                );
                                requeue_failed_queued_handoff(&db_path, &event_tx, queued_handoff);
                                // Flip the in-memory state before acking the
                                // client: the ack is this direct send's only
                                // signal to the caller, and a caller that
                                // acts on it immediately (the next send,
                                // replacing this session) must already see
                                // `Failed` -- not race this loop's own mark
                                // of it. The durable bookkeeping below can
                                // still follow the ack.
                                mark_snapshot_failed_now(&snapshot);
                                answer_input_write(
                                    &ack,
                                    if requeued {
                                        Ok(InputWriteOutcome::QueuedForNextSession)
                                    } else {
                                        Err(format!(
                                            "Could not prepare Codex input history: {err:#}"
                                        ))
                                    },
                                );
                                mark_provider_session_failed(
                                    &runtime_store,
                                    &snapshot,
                                    &event_tx,
                                    &started,
                                    format!("Could not prepare Codex input history: {err:#}"),
                                );
                                continue;
                            }
                        }
                    };
                    let provider_input =
                        compose_first_turn_input(general_prompt.as_deref(), &input, first_turn);
                    let persisted_input = visible_input.as_deref().unwrap_or(&input).to_owned();
                    let Some(thread_id) = provider_thread_id.as_deref() else {
                        requeue_failed_queued_handoff(&db_path, &event_tx, queued_handoff);
                        mark_provider_session_failed(
                            &runtime_store,
                            &snapshot,
                            &event_tx,
                            &started,
                            "Codex app-server thread is not initialized yet",
                        );
                        continue;
                    };
                    let next_input_sequence = user_input_sequence + 1;
                    let local_input_id =
                        provider_input_local_id(started.session_id, next_input_sequence);
                    let request_id = next_turn_request_id(next_input_sequence);
                    let route = codex_input_route(delivery, active_turn_id.as_deref());
                    let recovery_context = matches!(route, CodexInputRoute::Start)
                        .then(|| connection.pending_recovery_context.as_deref())
                        .flatten();
                    let uses_recovery_context = recovery_context.is_some();
                    let provider_input =
                        compose_recovered_thread_input(recovery_context, &provider_input);
                    let request_kind = match (&route, delivery) {
                        (CodexInputRoute::Start, _) => CodexInputRequestKind::Start,
                        (CodexInputRoute::Steer { .. }, ArchcarInputDelivery::Immediate) => {
                            CodexInputRequestKind::ImmediateSteer
                        }
                        (CodexInputRoute::Steer { .. }, ArchcarInputDelivery::Auto) => {
                            CodexInputRequestKind::AutoSteer
                        }
                    };
                    if let Err(err) = enqueue_provider_input(
                        &runtime_store,
                        &started,
                        &local_input_id,
                        &input,
                        visible_input.as_deref(),
                        &kind,
                        delivery,
                        connection.native_thread_id.clone(),
                    ) {
                        // Without this a direct send whose input row could not
                        // be written (the database busy past its timeout) was
                        // acknowledged to nobody and silently lost.
                        let requeued = requeue_failed_direct_input(
                            &db_path,
                            &event_tx,
                            &started,
                            queued_handoff.as_ref(),
                            &kind,
                            &input,
                            visible_input.as_deref(),
                        );
                        requeue_failed_queued_handoff(&db_path, &event_tx, queued_handoff);
                        mark_snapshot_failed_now(&snapshot);
                        answer_input_write(
                            &ack,
                            if requeued {
                                Ok(InputWriteOutcome::QueuedForNextSession)
                            } else {
                                Err(format!("Codex input persistence failed: {err:#}"))
                            },
                        );
                        mark_provider_session_failed(
                            &runtime_store,
                            &snapshot,
                            &event_tx,
                            &started,
                            format!("Codex input persistence failed: {err:#}"),
                        );
                        continue;
                    }
                    // Busy before the provider has the turn, not after: a
                    // send that read `ready` once the turn was written would
                    // be steered into it. If the write fails, the session is
                    // marked failed below, so this never outlives a turn the
                    // provider did not get.
                    if let Ok(mut state) = snapshot.lock() {
                        mark_session_busy_for_input(&mut state);
                        state.turns.note_input(local_input_id.clone());
                    }
                    let steered_turn_id = match &route {
                        CodexInputRoute::Steer { expected_turn_id } => {
                            Some(expected_turn_id.clone())
                        }
                        CodexInputRoute::Start => None,
                    };
                    let write_result = match route {
                        CodexInputRoute::Steer { expected_turn_id } => {
                            write_turn_steer_request_with_id(
                                &mut connection.stdin,
                                request_id,
                                &CodexAppServerTurnSteerParams {
                                    thread_id: thread_id.to_owned(),
                                    input: vec![CodexAppServerUserInput::Text {
                                        text: provider_input.clone(),
                                    }],
                                    expected_turn_id: Some(expected_turn_id),
                                },
                            )
                        }
                        CodexInputRoute::Start => {
                            let params =
                                codex_turn_start_params(&connection, thread_id, &provider_input);
                            turn_models.asked_for(params.model.as_deref());
                            write_turn_start_request_with_id(
                                &mut connection.stdin,
                                request_id,
                                &params,
                            )
                        }
                    };
                    if write_result.is_ok() {
                        crate::archcar::test_hooks::pause_after_provider_handoff();
                    }
                    if let Err(err) = write_result {
                        let _ = force_kill_connection(&mut connection);
                        let outcome = recover_undelivered_input(
                            &db_path,
                            &event_tx,
                            &started,
                            &local_input_id,
                            queued_handoff,
                            &kind,
                            &input,
                            visible_input.as_deref(),
                            format!("Codex turn input failed: {err:#}"),
                        );
                        mark_snapshot_failed_now(&snapshot);
                        answer_input_write(&ack, outcome);
                        mark_provider_session_failed(
                            &runtime_store,
                            &snapshot,
                            &event_tx,
                            &started,
                            format!("Codex turn input failed: {err:#}"),
                        );
                    } else if let Err(err) =
                        runtime_store.mark_provider_input_written(&local_input_id)
                    {
                        let _ = force_kill_connection(&mut connection);
                        let outcome = recover_undelivered_input(
                            &db_path,
                            &event_tx,
                            &started,
                            &local_input_id,
                            queued_handoff,
                            &kind,
                            &input,
                            visible_input.as_deref(),
                            format!("Codex input written-state persistence failed: {err:#}"),
                        );
                        // Before the ack: a client reading the ack sees
                        // `Failed` on the session already, not a window
                        // where the loop's own state still says otherwise.
                        mark_snapshot_failed_now(&snapshot);
                        answer_input_write(&ack, outcome);
                        mark_provider_session_failed(
                            &runtime_store,
                            &snapshot,
                            &event_tx,
                            &started,
                            format!("Codex input written-state persistence failed: {err:#}"),
                        );
                    } else {
                        if uses_recovery_context {
                            connection.pending_recovery_context = None;
                        }
                        pending_input_requests.insert(
                            request_id,
                            PendingCodexInputRequest {
                                kind: request_kind,
                                local_input_id: local_input_id.clone(),
                                input: provider_input.clone(),
                                turn_id: steered_turn_id,
                            },
                        );
                        user_input_sequence = next_input_sequence;
                        persist_runtime_user_input(
                            &runtime_store,
                            &started,
                            &provider_input,
                            Some(&persisted_input),
                            &kind,
                            user_input_sequence,
                        );
                        let _ = event_tx.send(ArchcarEvent::SessionMessagesUpdated {
                            thread_id: started.thread_id,
                        });
                        answer_input_write(&ack, Ok(InputWriteOutcome::Written));
                    }
                }
                SessionCommand::SendQueuedInput { .. } => {
                    unreachable!("split_queued_claim hands a queued input over as SendInput")
                }
                SessionCommand::Kill(reply) => {
                    if let Some(pending) = &mut pending_kill {
                        pending.add_reply(reply);
                    } else {
                        pending_kill =
                            Some(kill_provider_connection(&started, &mut connection, reply));
                        finish_kill_attempt(
                            &mut pending_kill,
                            &mut failed_kill,
                            &command_rx,
                            &mut deferred_commands,
                        );
                    }
                }
                SessionCommand::InterruptTurn => {
                    control_adapter.set_native_session_id(provider_thread_id.clone());
                    let plan = control_adapter.plan_control(HarnessControl::Interrupt);
                    apply_provider_control_plan(
                        &runtime_store,
                        &snapshot,
                        &event_tx,
                        &started,
                        &mut connection,
                        "codex-app-server",
                        plan,
                    );
                    if let Ok(mut state) = snapshot.lock() {
                        state.ready = false;
                        state.runtime_state = AgentSessionState::Running;
                    }
                }
                SessionCommand::ApplyControl(control) => {
                    let plan = control_adapter.plan_control(control);
                    apply_provider_control_plan(
                        &runtime_store,
                        &snapshot,
                        &event_tx,
                        &started,
                        &mut connection,
                        "codex-app-server",
                        plan,
                    );
                }
                SessionCommand::Resize { .. } => {}
            }
        }

        match connection.child.try_wait() {
            Ok(Some(_)) if exited_stdout_deadline.is_none() => {
                exited_stdout_deadline = Some(Instant::now() + EXITED_STDOUT_GRACE);
                continue;
            }
            Ok(Some(status)) => {
                let code = status.code();
                let recorded = record_session_end_after_kill(
                    &runtime_store,
                    &snapshot,
                    started.session_id,
                    code,
                    pending_kill.as_ref().or(failed_kill.as_ref()),
                );
                // An agent exits on its own as well as on command, and
                // anything it was still holding went with it. Put it back
                // before the exit is announced, so a client reacting to the
                // exit already sees the queue it will be delivered from.
                reclaim_unsettled_session_inputs(
                    &runtime_store,
                    &event_tx,
                    &started,
                    &format!(
                        "the agent's transport exited ({}) before this input was answered",
                        code.map(|code| format!("code {code}"))
                            .unwrap_or_else(|| "signalled".to_owned())
                    ),
                    &[],
                    None,
                );
                let _ = event_tx.send(ArchcarEvent::SessionExited {
                    session_id: started.session_id,
                    exit_code: code,
                });
                answer_session_kill(
                    pending_kill.take().or(failed_kill.take()),
                    code,
                    recorded,
                    command_rx,
                    db_path,
                    event_tx,
                );
                break;
            }
            Ok(None) => {}
            Err(err) => {
                mark_provider_session_failed(&runtime_store, &snapshot, &event_tx, &started, err);
                break;
            }
        }

        thread::sleep(Duration::from_millis(50));
    }
}

fn run_claude_stream_session_loop(
    db_path: PathBuf,
    snapshot: Arc<Mutex<SessionSnapshot>>,
    mut connection: ProviderProcessConnection,
    command_rx: Receiver<SessionCommand>,
    event_tx: Sender<ArchcarEvent>,
) {
    let started = snapshot.lock().unwrap().clone();
    let general_prompt = match resolved_general_prompt(&db_path, &started.workspace) {
        Ok(prompt) => prompt,
        Err(err) => {
            let _ = event_tx.send(ArchcarEvent::SessionError {
                session_id: Some(started.session_id),
                thread_id: Some(started.thread_id),
                message: format!("Could not resolve general prompt: {err:#}"),
                usage_limit: false,
            });
            None
        }
    };
    let runtime_store = RuntimeSessionStore::new(db_path.clone());
    let _ = event_tx.send(ArchcarEvent::SessionStarted {
        session_id: started.session_id,
        thread_id: started.thread_id,
        workspace: started.workspace.clone(),
        kind: started.kind,
        pid: started.pid,
        replayed: false,
        ready: false,
        runtime_state: None,
    });
    let _ = runtime_store.append_provider_native_output(
        started.session_id,
        "claude-stream-json",
        "transport started: claude -p stream-json",
    );
    let mut user_input_sequence = runtime_store
        .max_runtime_input_provider_sequence(started.session_id)
        .unwrap_or(0);
    let mut adapter = ClaudeManagedAdapter::new(HarnessAdapterContext {
        session_id: started.session_id,
        thread_id: started.thread_id,
        workspace: started.workspace.clone(),
        native_session_id: connection.native_thread_id.clone(),
        controls: DesiredHarnessControls {
            model: connection.model.clone(),
            effort: connection.effort_mode.clone(),
            permission_mode: connection.approval_policy.clone(),
            fast_mode: Some(connection.fast_mode),
        },
    });
    // `claude --input-format stream-json` emits `system/init` only after it
    // reads the first user message, so waiting for init before reporting ready
    // deadlocks the queue: the first message is never delivered. Its stdin
    // accepts input as soon as the transport is up, so that is the moment the
    // session is ready.
    crate::archcar::test_hooks::hold_before_claude_transport_ready();
    adapter.note_transport_started();
    adapter.note_plan_mode(
        runtime_store
            .chat_thread_plan_mode(started.thread_id)
            .unwrap_or(false),
    );
    apply_harness_effect(
        &runtime_store,
        &snapshot,
        &event_tx,
        &started,
        &mut connection.native_thread_id,
        &mut None,
        HarnessEffect::Ready,
    );
    let mut pending_restart = false;
    // Once killed, never restart: archive/delete stop a session and then
    // remove its worktree, and a replacement spawned after the kill would run
    // on unseen and recreate it.
    let mut kill_requested = false;
    let mut pending_kill: Option<PendingKill> = None;
    let mut failed_kill: Option<PendingKill> = None;
    let mut deferred_commands = VecDeque::new();

    loop {
        drain_claude_stdout(
            &runtime_store,
            &snapshot,
            &event_tx,
            &started,
            &mut connection,
            &mut adapter,
            None,
        );

        while let Some(command) = deferred_commands
            .pop_front()
            .or_else(|| command_rx.try_recv().ok())
        {
            let (command, queued_handoff) = command.split_queued_claim();
            match command {
                SessionCommand::SendInput {
                    input,
                    visible_input,
                    kind,
                    delivery,
                    ack,
                } => {
                    crate::archcar::test_hooks::pause_before_session_takes_input();
                    let first_turn = if kind == ArchcarInputKind::ControlCommand {
                        false
                    } else {
                        match durable_thread_is_first_user_turn(&db_path, started.thread_id) {
                            Ok(first_turn) => first_turn,
                            Err(err) => {
                                requeue_failed_queued_handoff(&db_path, &event_tx, queued_handoff);
                                answer_input_write(
                                    &ack,
                                    Err(format!("Could not prepare Claude input history: {err:#}")),
                                );
                                mark_provider_session_failed(
                                    &runtime_store,
                                    &snapshot,
                                    &event_tx,
                                    &started,
                                    format!("Could not prepare Claude input history: {err:#}"),
                                );
                                continue;
                            }
                        }
                    };
                    let provider_input =
                        compose_first_turn_input(general_prompt.as_deref(), &input, first_turn);
                    let persisted_input = visible_input.as_deref().unwrap_or(&input).to_owned();
                    let next_input_sequence = user_input_sequence + 1;
                    let local_input_id =
                        provider_input_local_id(started.session_id, next_input_sequence);
                    // The durable rows provider_input column holds `input` --
                    // the composers raw text, file chips included, with no
                    // general-prompt preamble -- not the `provider_input` local
                    // variable just composed above for the wire write. Codex
                    // already persists its pre-preamble text this way; doing the
                    // same here means a recovery that falls through to the exit
                    // sweep (reclaim_unsettled_session_inputs) can safely requeue
                    // this column verbatim without a replacement session
                    // re-running compose_first_turn_input on redelivery and
                    // doubling the prompt.
                    if let Err(err) = enqueue_provider_input(
                        &runtime_store,
                        &started,
                        &local_input_id,
                        &input,
                        Some(&persisted_input),
                        &kind,
                        delivery,
                        connection.native_thread_id.clone(),
                    ) {
                        requeue_failed_queued_handoff(&db_path, &event_tx, queued_handoff);
                        answer_input_write(
                            &ack,
                            Err(format!("Claude input persistence failed: {err:#}")),
                        );
                        mark_provider_session_failed(
                            &runtime_store,
                            &snapshot,
                            &event_tx,
                            &started,
                            format!("Claude input persistence failed: {err:#}"),
                        );
                        continue;
                    }
                    // Busy before the provider has the turn, not after: a
                    // send that read `ready` once the turn was written would
                    // be steered into it. If the write fails, the session is
                    // marked failed below, so this never outlives a turn the
                    // provider did not get.
                    if let Ok(mut state) = snapshot.lock() {
                        mark_session_busy_for_input(&mut state);
                        state.turns.note_input(local_input_id.clone());
                    }
                    let native_write = adapter.encode_input(HarnessInput {
                        local_input_id: local_input_id.clone(),
                        content: provider_input.clone(),
                        visible_content: Some(persisted_input.clone()),
                        kind: kind.clone(),
                        delivery,
                    });
                    let write_result = native_write.and_then(|native_write| {
                        anyhow::ensure!(
                            native_write.provider_key == "claude",
                            "Claude adapter encoded input for {}",
                            native_write.provider_key,
                        );
                        connection.stdin.write_all(&native_write.payload)?;
                        connection.stdin.flush()?;
                        Ok(())
                    });
                    if write_result.is_ok() {
                        crate::archcar::test_hooks::pause_after_provider_handoff();
                    }
                    if let Err(err) = write_result {
                        adapter.settle_failed_input_write(&local_input_id);
                        let _ = force_kill_connection(&mut connection);
                        let outcome = recover_undelivered_input(
                            &db_path,
                            &event_tx,
                            &started,
                            &local_input_id,
                            queued_handoff,
                            &kind,
                            &input,
                            visible_input.as_deref(),
                            format!("Claude stream input failed: {err:#}"),
                        );
                        mark_snapshot_failed_now(&snapshot);
                        answer_input_write(&ack, outcome);
                        mark_provider_session_failed(
                            &runtime_store,
                            &snapshot,
                            &event_tx,
                            &started,
                            format!("Claude stream input failed: {err:#}"),
                        );
                    } else if let Err(err) =
                        runtime_store.mark_provider_input_written(&local_input_id)
                    {
                        adapter.settle_failed_input_write(&local_input_id);
                        let _ = force_kill_connection(&mut connection);
                        let outcome = recover_undelivered_input(
                            &db_path,
                            &event_tx,
                            &started,
                            &local_input_id,
                            queued_handoff,
                            &kind,
                            &input,
                            visible_input.as_deref(),
                            format!("Claude input written-state persistence failed: {err:#}"),
                        );
                        mark_snapshot_failed_now(&snapshot);
                        answer_input_write(&ack, outcome);
                        mark_provider_session_failed(
                            &runtime_store,
                            &snapshot,
                            &event_tx,
                            &started,
                            format!("Claude input written-state persistence failed: {err:#}"),
                        );
                    } else {
                        user_input_sequence = next_input_sequence;
                        persist_runtime_user_input(
                            &runtime_store,
                            &started,
                            &provider_input,
                            Some(&persisted_input),
                            &kind,
                            user_input_sequence,
                        );
                        answer_input_write(&ack, Ok(InputWriteOutcome::Written));
                    }
                }
                SessionCommand::SendQueuedInput { .. } => {
                    unreachable!("split_queued_claim hands a queued input over as SendInput")
                }
                SessionCommand::Kill(reply) => {
                    kill_requested = true;
                    pending_restart = false;
                    if let Some(pending) = &mut pending_kill {
                        pending.add_reply(reply);
                    } else {
                        pending_kill =
                            Some(kill_provider_connection(&started, &mut connection, reply));
                        finish_kill_attempt(
                            &mut pending_kill,
                            &mut failed_kill,
                            &command_rx,
                            &mut deferred_commands,
                        );
                    }
                }
                SessionCommand::InterruptTurn => {
                    let plan = adapter.plan_control(HarnessControl::Interrupt);
                    apply_provider_control_plan(
                        &runtime_store,
                        &snapshot,
                        &event_tx,
                        &started,
                        &mut connection,
                        "claude-stream-json",
                        plan,
                    );
                }
                SessionCommand::ApplyControl(control) => {
                    let answers = matches!(control, HarnessControl::ResolveInteraction { .. });
                    let plan = adapter.plan_control(control);
                    let restart_required = matches!(plan, HarnessControlPlan::RestartRequired(_));
                    apply_provider_control_plan(
                        &runtime_store,
                        &snapshot,
                        &event_tx,
                        &started,
                        &mut connection,
                        "claude-stream-json",
                        plan,
                    );
                    if restart_required {
                        pending_restart = true;
                    }
                    if answers {
                        mark_snapshot_answered(&snapshot, &event_tx, started.thread_id);
                    }
                }
                SessionCommand::Resize { .. } => {}
            }
        }

        if claude_restart_allowed(pending_restart, kill_requested, adapter.tracker.ready()) {
            match restart_claude_stream_connection(
                &mut connection,
                started.thread_id,
                runtime_store
                    .claude_permission_mode_for_thread(started.thread_id)
                    .unwrap_or_else(|err| {
                        warn!(
                            session_id = started.session_id,
                            thread_id = started.thread_id,
                            error = %format!("{err:#}"),
                            fallback = CLAUDE_DEFAULT_PERMISSION_MODE,
                            "could not read the thread's approval mode on restart; \
                             running unsupervised"
                        );
                        CLAUDE_DEFAULT_PERMISSION_MODE.to_owned()
                    }),
            ) {
                Ok(pid) => {
                    pending_restart = false;
                    adapter = ClaudeManagedAdapter::new(HarnessAdapterContext {
                        session_id: started.session_id,
                        thread_id: started.thread_id,
                        workspace: started.workspace.clone(),
                        native_session_id: connection.native_thread_id.clone(),
                        controls: DesiredHarnessControls {
                            model: connection.model.clone(),
                            effort: connection.effort_mode.clone(),
                            permission_mode: connection.approval_policy.clone(),
                            fast_mode: Some(connection.fast_mode),
                        },
                    });
                    adapter.note_transport_started();
                    adapter.note_plan_mode(
                        runtime_store
                            .chat_thread_plan_mode(started.thread_id)
                            .unwrap_or(false),
                    );
                    let _ = runtime_store.append_provider_native_output(
                        started.session_id,
                        "claude-stream-json",
                        "transport restarted: claude -p stream-json",
                    );
                    // The row's pid is what archive/delete signal when they stop
                    // the workspace. Leaving the pre-restart pid there made them
                    // kill a dead process and report success while this agent
                    // kept running — and recreated the worktree they removed.
                    if let Err(err) =
                        runtime_store.update_session_process_pid(started.session_id, pid)
                    {
                        warn!(
                            session_id = started.session_id,
                            pid,
                            error = %format!("{err:#}"),
                            "could not record the restarted Claude transport's pid"
                        );
                    }
                    if let Ok(mut state) = snapshot.lock() {
                        state.pid = pid;
                        state.ready = true;
                        state.runtime_state = AgentSessionState::WaitingForInput;
                    }
                    let _ = event_tx.send(ArchcarEvent::SessionReady {
                        session_id: started.session_id,
                        thread_id: started.thread_id,
                    });
                }
                Err(err) => {
                    mark_provider_session_failed(
                        &runtime_store,
                        &snapshot,
                        &event_tx,
                        &started,
                        format!("Claude stream restart failed: {err:#}"),
                    );
                }
            }
        }

        match connection.child.try_wait() {
            Ok(Some(status)) => {
                // Everything the agent wrote before it exited is read before
                // the sweep decides what it left unanswered.
                drain_claude_stdout(
                    &runtime_store,
                    &snapshot,
                    &event_tx,
                    &started,
                    &mut connection,
                    &mut adapter,
                    Some(Instant::now() + EXITED_STDOUT_GRACE),
                );
                let code = status.code();
                let recorded = record_session_end_after_kill(
                    &runtime_store,
                    &snapshot,
                    started.session_id,
                    code,
                    pending_kill.as_ref().or(failed_kill.as_ref()),
                );
                // An agent exits on its own as well as on command, and
                // anything it was still holding went with it. Put it back
                // before the exit is announced, so a client reacting to the
                // exit already sees the queue it will be delivered from.
                reclaim_unsettled_session_inputs(
                    &runtime_store,
                    &event_tx,
                    &started,
                    &format!(
                        "the agent's transport exited ({}) before this input was answered",
                        code.map(|code| format!("code {code}"))
                            .unwrap_or_else(|| "signalled".to_owned())
                    ),
                    &[],
                    None,
                );
                let _ = event_tx.send(ArchcarEvent::SessionExited {
                    session_id: started.session_id,
                    exit_code: code,
                });
                answer_session_kill(
                    pending_kill.take().or(failed_kill.take()),
                    code,
                    recorded,
                    command_rx,
                    db_path,
                    event_tx,
                );
                break;
            }
            Ok(None) => {}
            Err(err) => {
                mark_provider_session_failed(&runtime_store, &snapshot, &event_tx, &started, err);
                break;
            }
        }

        thread::sleep(Duration::from_millis(50));
    }
}

fn drain_claude_stdout(
    runtime_store: &RuntimeSessionStore,
    snapshot: &Arc<Mutex<SessionSnapshot>>,
    event_tx: &Sender<ArchcarEvent>,
    started: &SessionSnapshot,
    connection: &mut ProviderProcessConnection,
    adapter: &mut ClaudeManagedAdapter,
    until_closed: Option<Instant>,
) {
    while let Some(line) = next_stdout_line(&connection.stdout_rx, until_closed) {
        let _ = runtime_store.append_provider_native_output(
            started.session_id,
            "claude-stream-json",
            &line,
        );
        match adapter.observe_native(NativeRecord {
            provider_key: "claude",
            payload: line.into_bytes(),
        }) {
            Ok(effects) => {
                for effect in effects {
                    // A routine tool permission in the wide-open default is
                    // answered here, in the loop, without touching the database
                    // or the UI: every Claude tool call round-trips through us
                    // once the permission prompt tool is on, so anything slower
                    // would tax every tool call in every chat.
                    if let HarnessEffect::InteractionRequested(draft) = &effect {
                        if let Some(resolution) = adapter.auto_resolution_for(draft) {
                            let plan = adapter.plan_control(HarnessControl::ResolveInteraction {
                                native_id: draft.native_id.clone(),
                                resolution,
                            });
                            apply_provider_control_plan(
                                runtime_store,
                                snapshot,
                                event_tx,
                                started,
                                connection,
                                "claude-stream-json",
                                plan,
                            );
                            continue;
                        }
                        mark_snapshot_awaiting_input(snapshot);
                    }
                    apply_harness_effect(
                        runtime_store,
                        snapshot,
                        event_tx,
                        started,
                        &mut connection.native_thread_id,
                        &mut None,
                        effect,
                    );
                }
            }
            Err(err) => warn!(
                session_id = started.session_id,
                error = %format!("{err:#}"),
                "failed to parse claude stream-json message"
            ),
        }
    }
}

/// True when the registry says this agent speaks ACP, so the one shared ACP
/// transport can drive it rather than a vendor-specific adapter.
fn kind_speaks_acp(kind: SessionKind) -> bool {
    crate::agent_tools::tool_by_provider(kind.as_str()).is_some_and(|tool| tool.speaks_acp())
}

/// Drives any ACP-speaking agent. The protocol work lives in `AcpAdapter`;
/// this is the transport around it: the `initialize` / `session/new` handshake,
/// prompt writes, and the effects those produce.
///
/// Readiness is deliberately later than Claude's: ACP cannot accept a prompt
/// until `session/new` returns a session id, so the session reports ready from
/// the adapter's `Ready` effect rather than from the transport coming up.
fn run_acp_session_loop(
    db_path: PathBuf,
    snapshot: Arc<Mutex<SessionSnapshot>>,
    mut connection: ProviderProcessConnection,
    command_rx: Receiver<SessionCommand>,
    event_tx: Sender<ArchcarEvent>,
) {
    let started = snapshot.lock().unwrap().clone();
    let harness_name = format!("{}-acp", started.kind.as_str());
    let general_prompt = match resolved_general_prompt(&db_path, &started.workspace) {
        Ok(prompt) => prompt,
        Err(err) => {
            let _ = event_tx.send(ArchcarEvent::SessionError {
                session_id: Some(started.session_id),
                thread_id: Some(started.thread_id),
                message: format!("Could not resolve general prompt: {err:#}"),
                usage_limit: false,
            });
            None
        }
    };
    let runtime_store = RuntimeSessionStore::new(db_path.clone());
    let _ = event_tx.send(ArchcarEvent::SessionStarted {
        session_id: started.session_id,
        thread_id: started.thread_id,
        workspace: started.workspace.clone(),
        kind: started.kind,
        pid: started.pid,
        replayed: false,
        ready: false,
        runtime_state: None,
    });
    let _ = runtime_store.append_provider_native_output(
        started.session_id,
        &harness_name,
        "transport started: acp over stdio",
    );
    let mut user_input_sequence = runtime_store
        .max_runtime_input_provider_sequence(started.session_id)
        .unwrap_or(0);
    let mut adapter = AcpAdapter::new(
        started.kind,
        &HarnessAdapterContext {
            session_id: started.session_id,
            thread_id: started.thread_id,
            workspace: started.workspace.clone(),
            native_session_id: connection.native_thread_id.clone(),
            controls: DesiredHarnessControls {
                model: connection.model.clone(),
                effort: connection.effort_mode.clone(),
                permission_mode: connection.approval_policy.clone(),
                fast_mode: Some(connection.fast_mode),
            },
        },
    );
    let initialize = adapter.initialize_request();
    if let Err(err) = write_acp_request(&mut connection, &initialize.payload) {
        let _ = force_kill_connection(&mut connection);
        mark_provider_session_failed(
            &runtime_store,
            &snapshot,
            &event_tx,
            &started,
            format!("ACP initialize failed: {err:#}"),
        );
        release_held_acp_inputs(
            &db_path,
            &event_tx,
            &started,
            VecDeque::new(),
            &command_rx,
            &mut None,
        );
        return;
    }
    // `session/new` is the second half of the handshake and cannot be sent
    // before the agent has answered `initialize`.
    let mut session_new_sent = false;
    // Prompts that arrived while a turn was open, or before `session/new`
    // answered. ACP takes one prompt at a time, so each waits here for the
    // turn ahead of it rather than replacing it.
    let mut held_inputs = VecDeque::new();

    let mut pending_kill: Option<PendingKill> = None;
    let mut failed_kill: Option<PendingKill> = None;
    let mut deferred_commands = VecDeque::new();
    loop {
        if drain_acp_stdout(
            &runtime_store,
            &snapshot,
            &event_tx,
            &started,
            &harness_name,
            &mut connection,
            &mut adapter,
            None,
        ) {
            end_failed_acp_session(
                &runtime_store,
                &snapshot,
                &event_tx,
                &started,
                &mut connection,
            );
            release_held_acp_inputs(
                &db_path,
                &event_tx,
                &started,
                held_inputs,
                &command_rx,
                &mut pending_kill,
            );
            return;
        }

        if !session_new_sent && adapter.is_initialized() {
            let cwd = connection.cwd.to_string_lossy().to_string();
            let request = adapter.session_new_request(&cwd);
            match write_acp_request(&mut connection, &request.payload) {
                Ok(()) => session_new_sent = true,
                Err(err) => {
                    let _ = force_kill_connection(&mut connection);
                    mark_provider_session_failed(
                        &runtime_store,
                        &snapshot,
                        &event_tx,
                        &started,
                        format!("ACP session/new failed: {err:#}"),
                    );
                    release_held_acp_inputs(
                        &db_path,
                        &event_tx,
                        &started,
                        held_inputs,
                        &command_rx,
                        &mut pending_kill,
                    );
                    return;
                }
            }
        }

        loop {
            let held = adapter
                .can_accept_prompt()
                .then(|| held_inputs.pop_front())
                .flatten();
            let Some((command, queued_handoff)) = held.or_else(|| {
                deferred_commands
                    .pop_front()
                    .or_else(|| command_rx.try_recv().ok())
                    .map(SessionCommand::split_queued_claim)
            }) else {
                break;
            };
            match command {
                command @ SessionCommand::SendInput { .. } if !adapter.can_accept_prompt() => {
                    held_inputs.push_back((command, queued_handoff));
                }
                SessionCommand::SendInput {
                    input,
                    visible_input,
                    kind,
                    delivery,
                    ack,
                } => {
                    crate::archcar::test_hooks::pause_before_session_takes_input();
                    let first_turn = if kind == ArchcarInputKind::ControlCommand {
                        false
                    } else {
                        match durable_thread_is_first_user_turn(&db_path, started.thread_id) {
                            Ok(first_turn) => first_turn,
                            Err(err) => {
                                requeue_failed_queued_handoff(&db_path, &event_tx, queued_handoff);
                                answer_input_write(
                                    &ack,
                                    Err(format!("Could not prepare ACP input history: {err:#}")),
                                );
                                mark_provider_session_failed(
                                    &runtime_store,
                                    &snapshot,
                                    &event_tx,
                                    &started,
                                    format!("Could not prepare ACP input history: {err:#}"),
                                );
                                continue;
                            }
                        }
                    };
                    let provider_input =
                        compose_first_turn_input(general_prompt.as_deref(), &input, first_turn);
                    let persisted_input = visible_input.as_deref().unwrap_or(&input).to_owned();
                    let next_input_sequence = user_input_sequence + 1;
                    let local_input_id =
                        provider_input_local_id(started.session_id, next_input_sequence);
                    // The durable rows provider_input column holds `input` --
                    // the composers raw text, file chips included, with no
                    // general-prompt preamble -- not the `provider_input` local
                    // variable just composed above for the wire write. Codex
                    // already persists its pre-preamble text this way; doing the
                    // same here means a recovery that falls through to the exit
                    // sweep (reclaim_unsettled_session_inputs) can safely requeue
                    // this column verbatim without a replacement session
                    // re-running compose_first_turn_input on redelivery and
                    // doubling the prompt.
                    if let Err(err) = enqueue_provider_input(
                        &runtime_store,
                        &started,
                        &local_input_id,
                        &input,
                        Some(&persisted_input),
                        &kind,
                        delivery,
                        connection.native_thread_id.clone(),
                    ) {
                        requeue_failed_queued_handoff(&db_path, &event_tx, queued_handoff);
                        answer_input_write(
                            &ack,
                            Err(format!("ACP input persistence failed: {err:#}")),
                        );
                        mark_provider_session_failed(
                            &runtime_store,
                            &snapshot,
                            &event_tx,
                            &started,
                            format!("ACP input persistence failed: {err:#}"),
                        );
                        continue;
                    }
                    if let Ok(mut state) = snapshot.lock() {
                        mark_session_busy_for_input(&mut state);
                        state.turns.note_input(local_input_id.clone());
                    }
                    // Recorded before the prompt is written, not after: ACP
                    // agents stream their reply within milliseconds, and the
                    // transcript is ordered by when each record was stored, so
                    // persisting afterwards put the answer above the question.
                    user_input_sequence = next_input_sequence;
                    persist_runtime_user_input(
                        &runtime_store,
                        &started,
                        &provider_input,
                        Some(&persisted_input),
                        &kind,
                        user_input_sequence,
                    );
                    let write_result = adapter
                        .encode_input(HarnessInput {
                            local_input_id: local_input_id.clone(),
                            content: provider_input.clone(),
                            visible_content: Some(persisted_input.clone()),
                            kind: kind.clone(),
                            delivery,
                        })
                        .and_then(|native_write| {
                            write_acp_request(&mut connection, &native_write.payload)
                        });
                    if write_result.is_ok() {
                        crate::archcar::test_hooks::pause_after_provider_handoff();
                    }
                    if let Err(err) = write_result {
                        let _ = force_kill_connection(&mut connection);
                        let outcome = recover_undelivered_input(
                            &db_path,
                            &event_tx,
                            &started,
                            &local_input_id,
                            queued_handoff,
                            &kind,
                            &input,
                            visible_input.as_deref(),
                            format!("ACP prompt write failed: {err:#}"),
                        );
                        mark_snapshot_failed_now(&snapshot);
                        answer_input_write(&ack, outcome);
                        mark_provider_session_failed(
                            &runtime_store,
                            &snapshot,
                            &event_tx,
                            &started,
                            format!("ACP prompt write failed: {err:#}"),
                        );
                    } else if let Err(err) =
                        runtime_store.mark_provider_input_written(&local_input_id)
                    {
                        let _ = force_kill_connection(&mut connection);
                        let outcome = recover_undelivered_input(
                            &db_path,
                            &event_tx,
                            &started,
                            &local_input_id,
                            queued_handoff,
                            &kind,
                            &input,
                            visible_input.as_deref(),
                            format!("ACP input written-state persistence failed: {err:#}"),
                        );
                        mark_snapshot_failed_now(&snapshot);
                        answer_input_write(&ack, outcome);
                        mark_provider_session_failed(
                            &runtime_store,
                            &snapshot,
                            &event_tx,
                            &started,
                            format!("ACP input written-state persistence failed: {err:#}"),
                        );
                    } else {
                        // ACP answers a prompt with its completion, never with
                        // a receipt, so delivery is marked here — the write
                        // succeeding *is* the acknowledgement. The descriptor
                        // declares this feature emulated for that reason.
                        for effect in [
                            HarnessEffect::InputAcknowledged {
                                local_input_id: local_input_id.clone(),
                            },
                            HarnessEffect::TurnStarted {
                                local_input_id: local_input_id.clone(),
                            },
                        ] {
                            apply_harness_effect(
                                &runtime_store,
                                &snapshot,
                                &event_tx,
                                &started,
                                &mut connection.native_thread_id,
                                &mut None,
                                effect,
                            );
                        }
                        answer_input_write(&ack, Ok(InputWriteOutcome::Written));
                    }
                }
                SessionCommand::SendQueuedInput { .. } => {
                    unreachable!("split_queued_claim hands a queued input over as SendInput")
                }
                SessionCommand::Kill(reply) => {
                    if let Some(pending) = &mut pending_kill {
                        pending.add_reply(reply);
                    } else {
                        pending_kill =
                            Some(kill_provider_connection(&started, &mut connection, reply));
                        finish_kill_attempt(
                            &mut pending_kill,
                            &mut failed_kill,
                            &command_rx,
                            &mut deferred_commands,
                        );
                    }
                }
                SessionCommand::InterruptTurn => {
                    let plan = adapter.plan_control(HarnessControl::Interrupt);
                    apply_provider_control_plan(
                        &runtime_store,
                        &snapshot,
                        &event_tx,
                        &started,
                        &mut connection,
                        &harness_name,
                        plan,
                    );
                }
                SessionCommand::ApplyControl(control) => {
                    let answers = matches!(control, HarnessControl::ResolveInteraction { .. });
                    let plan = adapter.plan_control(control);
                    apply_provider_control_plan(
                        &runtime_store,
                        &snapshot,
                        &event_tx,
                        &started,
                        &mut connection,
                        &harness_name,
                        plan,
                    );
                    if answers {
                        mark_snapshot_answered(&snapshot, &event_tx, started.thread_id);
                    }
                }
                SessionCommand::Resize { .. } => {}
            }
        }

        match connection.child.try_wait() {
            Ok(Some(status)) => {
                // Everything the agent wrote before it exited is read before
                // the sweep decides what it left unanswered.
                drain_acp_stdout(
                    &runtime_store,
                    &snapshot,
                    &event_tx,
                    &started,
                    &harness_name,
                    &mut connection,
                    &mut adapter,
                    Some(Instant::now() + EXITED_STDOUT_GRACE),
                );
                let code = status.code();
                let recorded = record_session_end_after_kill(
                    &runtime_store,
                    &snapshot,
                    started.session_id,
                    code,
                    pending_kill.as_ref().or(failed_kill.as_ref()),
                );
                // An agent exits on its own as well as on command, and
                // anything it was still holding went with it. Put it back
                // before the exit is announced, so a client reacting to the
                // exit already sees the queue it will be delivered from.
                reclaim_unsettled_session_inputs(
                    &runtime_store,
                    &event_tx,
                    &started,
                    &format!(
                        "the agent's transport exited ({}) before this input was answered",
                        code.map(|code| format!("code {code}"))
                            .unwrap_or_else(|| "signalled".to_owned())
                    ),
                    &[],
                    None,
                );
                let _ = event_tx.send(ArchcarEvent::SessionExited {
                    session_id: started.session_id,
                    exit_code: code,
                });
                release_held_acp_inputs(
                    &db_path,
                    &event_tx,
                    &started,
                    std::mem::take(&mut held_inputs),
                    &command_rx,
                    &mut pending_kill,
                );
                answer_session_kill(
                    pending_kill.take().or(failed_kill.take()),
                    code,
                    recorded,
                    command_rx,
                    db_path,
                    event_tx,
                );
                return;
            }
            Ok(None) => {}
            Err(err) => {
                mark_provider_session_failed(&runtime_store, &snapshot, &event_tx, &started, err);
                break;
            }
        }

        thread::sleep(Duration::from_millis(50));
    }
    release_held_acp_inputs(
        &db_path,
        &event_tx,
        &started,
        held_inputs,
        &command_rx,
        &mut pending_kill,
    );
}

/// Every send here was acknowledged and none reached the agent, whether it was
/// held behind a turn or still unread in the channel when the session ended.
/// A queued input goes back to the head of its queue. A direct send (always
/// `--immediate`: automatic sends are refused while busy) has no row to return
/// to, so it gets one; it must never just vanish after that acknowledgement.
fn release_held_acp_inputs(
    db_path: &std::path::Path,
    event_tx: &Sender<ArchcarEvent>,
    started: &SessionSnapshot,
    held_inputs: VecDeque<(SessionCommand, Option<QueuedChatInputRecord>)>,
    command_rx: &Receiver<SessionCommand>,
    pending_kill: &mut Option<PendingKill>,
) {
    let unread = command_rx
        .try_iter()
        .map(SessionCommand::split_queued_claim);
    for (command, queued_handoff) in held_inputs.into_iter().chain(unread) {
        if let SessionCommand::Kill(reply) = command {
            if let Some(pending) = pending_kill {
                pending.add_reply(reply);
            } else if let Some(reply) = reply {
                let _ = reply.send(Err("session exited before the kill was applied".to_owned()));
            }
            continue;
        }
        if queued_handoff.is_some() {
            requeue_failed_queued_handoff(db_path, event_tx, queued_handoff);
            continue;
        }
        let SessionCommand::SendInput {
            input,
            visible_input,
            kind,
            ack,
            ..
        } = command
        else {
            continue;
        };
        let queued = WorkspaceStore::open_app(db_path).and_then(|store| {
            store.enqueue_chat_input(
                started.thread_id,
                &input,
                visible_input.as_deref(),
                kind,
                started.kind,
            )
        });
        match queued {
            // Saved for the next session, not delivered: the agent never saw
            // it, and `Written` would have the CLI report it sent.
            Ok(_) => {
                answer_input_write(&ack, Ok(InputWriteOutcome::QueuedForNextSession));
                let _ = event_tx.send(ArchcarEvent::ChatQueueUpdated {
                    thread_id: started.thread_id,
                });
            }
            Err(err) => {
                warn!(
                    session_id = started.session_id,
                    thread_id = started.thread_id,
                    error = %format!("{err:#}"),
                    "archcar lost an ACP input it could not deliver or queue"
                );
                answer_input_write(
                    &ack,
                    Err(format!(
                        "the session ended and this input could not be queued: {err:#}"
                    )),
                );
                let _ = event_tx.send(ArchcarEvent::SessionError {
                    session_id: Some(started.session_id),
                    thread_id: Some(started.thread_id),
                    message: format!(
                        "A message was not delivered: the session ended and it could not be queued: {err:#}"
                    ),
                    usage_limit: false,
                });
            }
        }
    }
}

/// The agent failed before an ACP session existed (it rejected `session/new`,
/// say), so nothing it could do next is usable. Stop it and end the session
/// rather than leave a child and a polling loop behind a running process row.
/// The session was already marked failed when the fatal effect applied; the
/// exit keeps that reason rather than reading as a clean exit.
fn end_failed_acp_session(
    runtime_store: &RuntimeSessionStore,
    snapshot: &Arc<Mutex<SessionSnapshot>>,
    event_tx: &Sender<ArchcarEvent>,
    started: &SessionSnapshot,
    connection: &mut ProviderProcessConnection,
) {
    if let Err(err) = force_kill_connection(connection) {
        mark_provider_session_failed(runtime_store, snapshot, event_tx, started, err);
        return;
    }
    let code = connection
        .child
        .wait()
        .ok()
        .and_then(|status| status.code());
    let _ = runtime_store.mark_session_process_exited(started.session_id, code);
    if let Ok(mut state) = snapshot.lock() {
        state.status = ProcessStatus::Exited;
        state.ready = false;
        state.runtime_state = AgentSessionState::Failed;
    }
    let _ = event_tx.send(ArchcarEvent::SessionExited {
        session_id: started.session_id,
        exit_code: code,
    });
}

/// A codex session loop that is about to exit on a startup failure (the
/// app-server rejected `initialize` or `thread/start`, say) before any input
/// is in flight. Unlike [`end_failed_acp_session`], this does *not* move
/// `status` off `Running` on a confirmed kill: `status == Running` +
/// `runtime_state == Failed` is the exact, pinned signal
/// `stop_failed_sessions` watches for and re-confirms before a replacement
/// is allowed to spawn
/// (`cli_session_send_to_a_provider_that_fails_its_handshake_reports_one_state`
/// asserts a handshake failure leaves `status=running`); moving it here
/// would take the session out of that check instead of through it.
///
/// What this *does* fix: the kill's own result was silently discarded
/// (`let _ = force_kill_connection(...)`), so a kill that failed to stop the
/// process read in the log exactly like one that succeeded. The result is
/// folded into the recorded failure now, so the two are distinguishable.
fn end_failed_codex_startup(
    runtime_store: &RuntimeSessionStore,
    snapshot: &Arc<Mutex<SessionSnapshot>>,
    event_tx: &Sender<ArchcarEvent>,
    started: &SessionSnapshot,
    connection: &mut ProviderProcessConnection,
    error: String,
) {
    end_failed_codex_startup_with(
        runtime_store,
        snapshot,
        event_tx,
        started,
        connection,
        error,
        crate::platform::kill_process_tree,
    )
}

/// `end_failed_codex_startup` with `force_kill_connection`'s termination
/// seam exposed, so a test can inject a failed stop without a process that
/// resists SIGKILL (nothing reliably does in a unit test).
#[allow(clippy::too_many_arguments)]
fn end_failed_codex_startup_with(
    runtime_store: &RuntimeSessionStore,
    snapshot: &Arc<Mutex<SessionSnapshot>>,
    event_tx: &Sender<ArchcarEvent>,
    started: &SessionSnapshot,
    connection: &mut ProviderProcessConnection,
    error: String,
    terminate: impl FnOnce(u32, Duration) -> crate::platform::TreeKillReport,
) {
    let message = match force_kill_connection_with(connection, terminate) {
        Ok(()) => {
            // Collect the exit status: the caller returns and drops a plain
            // `Child`, which never waits, so every failed startup otherwise
            // left a zombie behind until the daemon itself exited. The kill
            // was confirmed, so this does not block.
            let _ = connection.child.wait();
            error
        }
        Err(kill_err) => {
            // Not confirmed stopped: reap it only if it already exited, never
            // block the session loop on a process that may still be running.
            let _ = connection.child.try_wait();
            format!(
                "{error}; additionally, stopping the agent process could not be \
                 confirmed: {kill_err:#}"
            )
        }
    };
    mark_provider_session_failed(runtime_store, snapshot, event_tx, started, message);
}

fn write_acp_request(connection: &mut ProviderProcessConnection, payload: &[u8]) -> Result<()> {
    connection.stdin.write_all(payload)?;
    connection.stdin.flush()?;
    Ok(())
}

/// Applies everything the agent has written. Returns true when a fatal error
/// arrived before an ACP session existed: there is then no session to keep,
/// and the caller ends it.
#[allow(clippy::too_many_arguments)]
fn drain_acp_stdout(
    runtime_store: &RuntimeSessionStore,
    snapshot: &Arc<Mutex<SessionSnapshot>>,
    event_tx: &Sender<ArchcarEvent>,
    started: &SessionSnapshot,
    harness_name: &str,
    connection: &mut ProviderProcessConnection,
    adapter: &mut AcpAdapter,
    until_closed: Option<Instant>,
) -> bool {
    let mut failed_before_session = false;
    while let Some(line) = next_stdout_line(&connection.stdout_rx, until_closed) {
        let _ =
            runtime_store.append_provider_native_output(started.session_id, harness_name, &line);
        match adapter.observe_native(NativeRecord {
            provider_key: started.kind.as_str(),
            payload: line.into_bytes(),
        }) {
            Ok(effects) => {
                // One ACP result's completion and settle arrive in one batch,
                // so the duration is carried here, out of reach of the loop
                // thread draining the next input between them.
                let mut pending_turn_duration_ms: Option<u64> = None;
                for effect in effects {
                    // An ACP permission request is a JSON-RPC request: the
                    // agent blocks until it is answered, so the session has to
                    // read as awaiting input rather than mid-turn.
                    if matches!(effect, HarnessEffect::InteractionRequested(_)) {
                        mark_snapshot_awaiting_input(snapshot);
                    }
                    if matches!(effect, HarnessEffect::Fatal(_)) && !adapter.is_established() {
                        failed_before_session = true;
                    }
                    apply_harness_effect(
                        runtime_store,
                        snapshot,
                        event_tx,
                        started,
                        &mut connection.native_thread_id,
                        &mut pending_turn_duration_ms,
                        effect,
                    );
                }
            }
            Err(err) => warn!(
                session_id = started.session_id,
                error = %format!("{err:#}"),
                "failed to parse an ACP message"
            ),
        }
        if failed_before_session {
            break;
        }
    }
    failed_before_session
}

fn start_codex_app_server_lifecycle(
    connection: &mut ProviderProcessConnection,
    _started: &SessionSnapshot,
) -> Result<()> {
    write_initialize_request_with_id(
        &mut connection.stdin,
        1,
        &CodexAppServerInitializeParams {
            client_name: "archductor".to_owned(),
            client_title: Some("Archductor".to_owned()),
            client_version: Some(env!("CARGO_PKG_VERSION").to_owned()),
            workspace_root: None,
        },
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CodexStartupPhase {
    InitializePending,
    ThreadPending,
    Ready,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum CodexInputRoute {
    Start,
    Steer { expected_turn_id: String },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CodexInputRequestKind {
    Start,
    AutoSteer,
    ImmediateSteer,
    ImmediateFallbackStart,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct PendingCodexInputRequest {
    kind: CodexInputRequestKind,
    local_input_id: String,
    input: String,
    /// The turn a steer named; `None` for a start.
    turn_id: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CodexInputResponseAction {
    Complete,
    RetryStart,
    ReportError,
}

fn codex_input_route(
    delivery: ArchcarInputDelivery,
    active_turn_id: Option<&str>,
) -> CodexInputRoute {
    if delivery == ArchcarInputDelivery::Immediate {
        if let Some(turn_id) = active_turn_id {
            return CodexInputRoute::Steer {
                expected_turn_id: turn_id.to_owned(),
            };
        }
    }
    CodexInputRoute::Start
}

fn codex_input_response_action(
    pending: &PendingCodexInputRequest,
    failed: bool,
) -> CodexInputResponseAction {
    if !failed {
        CodexInputResponseAction::Complete
    } else if matches!(
        pending.kind,
        CodexInputRequestKind::ImmediateSteer | CodexInputRequestKind::AutoSteer
    ) {
        CodexInputResponseAction::RetryStart
    } else {
        CodexInputResponseAction::ReportError
    }
}

fn continue_codex_app_server_startup_after_initialize(
    connection: &mut ProviderProcessConnection,
) -> Result<()> {
    write_initialized_notification(&mut connection.stdin)?;
    if let Some(native_thread_id) = connection.native_thread_id.as_deref() {
        write_provider_json_line(
            &mut connection.stdin,
            &json!({
                "id": 2,
                "method": "thread/resume",
                "params": {
                    "threadId": native_thread_id,
                    "cwd": connection.cwd.to_string_lossy(),
                    "serviceName": "archductor",
                },
            }),
        )?;
    } else {
        write_thread_start_request_with_id(
            &mut connection.stdin,
            2,
            &CodexAppServerThreadStartParams {
                model: connection.model.clone(),
                cwd: Some(connection.cwd.clone()),
                approval_policy: connection.approval_policy.clone(),
                sandbox: codex_sandbox_for_approval(connection.approval_policy.as_deref())
                    .map(str::to_owned),
                service_name: Some("archductor".to_owned()),
            },
        )?;
    }
    Ok(())
}

fn persist_codex_app_server_message(
    runtime_store: &RuntimeSessionStore,
    message: &CodexAppServerMessage,
    started: &SessionSnapshot,
    ended_on: Option<String>,
) {
    let mut event = codex_app_server_provider_event_for_session(message, started);
    if !should_persist_provider_native_event(event.kind) {
        return;
    }
    // Kept on the turn's own record, for `turn_timing` to read.
    if let (Some(model), Some(payload)) = (ended_on, event.normalized_payload.as_object_mut()) {
        payload.insert("model".to_owned(), model.into());
    }
    if let Err(err) = runtime_store.append_provider_event(&event) {
        warn!(
            session_id = started.session_id,
            thread_id = started.thread_id,
            error = %format!("{err:#}"),
            "failed to persist codex app-server provider event"
        );
    }
}

fn should_persist_provider_native_event(kind: ProviderEventKind) -> bool {
    kind != ProviderEventKind::UserInput
}

fn codex_app_server_provider_event_for_session(
    message: &CodexAppServerMessage,
    started: &SessionSnapshot,
) -> ProviderEventDraft {
    let mut event =
        message
            .to_provider_event_draft()
            .into_provider_event_draft(ProviderEventContext::runtime(
                None,
                Some(started.thread_id),
                Some(started.session_id),
                "codex-app-server",
            ));
    if let Some(provider_event_id) = event.provider_event_id.take() {
        event.provider_event_id = Some(format!("{}:{provider_event_id}", started.session_id));
    }
    event
}

fn codex_response_id(message: &CodexAppServerMessage) -> Option<u64> {
    message.id.as_ref().and_then(|id| id.as_u64())
}

fn codex_response_error(message: &CodexAppServerMessage) -> Option<String> {
    let error = message.value.get("error")?;
    let message = error
        .get("message")
        .and_then(serde_json::Value::as_str)
        .or_else(|| error.as_str())
        .unwrap_or("Codex app-server request failed");
    Some(message.to_owned())
}

fn codex_turn_completed_status(message: &CodexAppServerMessage) -> Option<String> {
    for pointer in [
        "/params/status",
        "/params/turn/status",
        "/params/finalStatus",
        "/params/final_status",
        "/result/status",
        "/result/turn/status",
    ] {
        if let Some(status) = message
            .value
            .pointer(pointer)
            .and_then(serde_json::Value::as_str)
            .map(str::trim)
            .filter(|status| !status.is_empty())
        {
            return Some(status.to_owned());
        }
    }
    None
}

/// Why the turn this `turn/completed` ends failed, or `None` when it did not.
/// Codex reports its sub-agents' turns over the same connection; `own_thread`
/// is the chat's, and only its turns count. The turn's failed row is stored
/// before this, with the message itself.
fn codex_turn_failure(message: &CodexAppServerMessage, own_thread: Option<&str>) -> Option<String> {
    let status = codex_turn_completed_status(message)?;
    if !matches!(status.as_str(), "failed" | "error") {
        return None;
    }
    let text = |pointer: &str| {
        let text = message.value.pointer(pointer)?.as_str()?.trim();
        (!text.is_empty()).then(|| text.to_owned())
    };
    if let (Some(thread), Some(own)) = (text("/params/threadId"), own_thread) {
        if thread != own {
            return None;
        }
    }
    Some(
        text("/params/turn/error/message")
            .or_else(|| text("/params/error/message"))
            .unwrap_or_else(|| "Codex could not finish this turn.".to_owned()),
    )
}

fn harness_turn_status_label(status: HarnessTurnStatus) -> &'static str {
    match status {
        HarnessTurnStatus::Success => "success",
        HarnessTurnStatus::Failed => "failed",
        HarnessTurnStatus::Interrupted => "interrupted",
        HarnessTurnStatus::Deferred => "deferred",
    }
}

fn codex_turn_id_from_message(message: &CodexAppServerMessage) -> Option<String> {
    for pointer in [
        "/params/turn/id",
        "/params/turnId",
        "/params/turn_id",
        "/result/turn/id",
        "/result/turnId",
        "/result/turn_id",
    ] {
        if let Some(turn_id) = message
            .value
            .pointer(pointer)
            .and_then(serde_json::Value::as_str)
            .map(str::trim)
            .filter(|turn_id| !turn_id.is_empty())
        {
            return Some(turn_id.to_owned());
        }
    }
    None
}

/// Which Codex thread a message is about.
#[derive(Debug, PartialEq, Eq)]
enum CodexMessageThread {
    /// The chat's own.
    Own,
    /// One the chat's own started, for a sub-agent.
    Other,
    /// It does not say.
    Unnamed,
}

/// `own_turns` are the turns known to hold this chat's messages: one of them
/// is the chat's whatever thread it is reported under.
fn codex_message_thread<'a>(
    message: &CodexAppServerMessage,
    own_thread: Option<&str>,
    mut own_turns: impl Iterator<Item = &'a str>,
) -> CodexMessageThread {
    let named = ["/params/threadId", "/params/thread_id"]
        .into_iter()
        .find_map(|pointer| message.value.pointer(pointer)?.as_str());
    let (Some(named), Some(own_thread)) = (named, own_thread) else {
        return CodexMessageThread::Unnamed;
    };
    if named == own_thread {
        return CodexMessageThread::Own;
    }
    match codex_turn_id_from_message(message) {
        Some(turn_id) if own_turns.any(|own| own == turn_id) => CodexMessageThread::Unnamed,
        _ => CodexMessageThread::Other,
    }
}

fn codex_thread_id_from_startup_response(
    message: &CodexAppServerMessage,
    startup_request_id: u64,
) -> Option<String> {
    (codex_response_id(message) == Some(startup_request_id))
        .then(|| {
            message
                .value
                .pointer("/result/thread/id")
                .and_then(serde_json::Value::as_str)
                .map(ToOwned::to_owned)
        })
        .flatten()
}

fn codex_turn_effort(connection: &ProviderProcessConnection) -> Option<String> {
    connection
        .effort_mode
        .clone()
        .or_else(|| connection.reasoning_mode.clone())
}

fn codex_turn_start_params(
    connection: &ProviderProcessConnection,
    thread_id: &str,
    input: &str,
) -> CodexAppServerTurnStartParams {
    CodexAppServerTurnStartParams {
        thread_id: thread_id.to_owned(),
        input: vec![CodexAppServerUserInput::Text {
            text: input.to_owned(),
        }],
        cwd: Some(connection.cwd.clone()),
        approval_policy: connection.approval_policy.clone(),
        sandbox_policy: codex_sandbox_for_approval(connection.approval_policy.as_deref())
            .map(|_| json!({"type": "dangerFullAccess"})),
        model: connection.model.clone(),
        effort: codex_turn_effort(connection),
        summary: None,
        personality: connection.personality.clone(),
        fast_mode: connection.fast_mode,
    }
}

fn persist_runtime_user_input(
    runtime_store: &RuntimeSessionStore,
    started: &SessionSnapshot,
    input: &str,
    visible_input: Option<&str>,
    kind: &ArchcarInputKind,
    sequence: u64,
) {
    let persisted_input = visible_input.unwrap_or(input);
    let (role, source) = match kind {
        ArchcarInputKind::User | ArchcarInputKind::WatchUpdate => ("user", "user_send"),
        ArchcarInputKind::ReviewPrompt => ("user", "staged_review_send"),
        ArchcarInputKind::ControlCommand => ("system", "control_command"),
        ArchcarInputKind::RawTerminal => ("system", "raw_terminal"),
    };
    let log_text = format_input_audit_log(
        &started.workspace,
        started.session_id,
        persisted_input,
        kind,
    );
    let _ = runtime_store.append_input_and_audit_log(
        started.thread_id,
        started.session_id,
        role,
        persisted_input,
        source,
        &log_text,
    );
    let mut event = runtime_provider_event(RuntimeProviderEventInput {
        kind: started.kind,
        session_id: started.session_id,
        thread_id: started.thread_id,
        identity_suffix: Some(&user_input_identity_suffix(sequence)),
        provider_sequence: Some(sequence),
        phase: ProviderEventPhase::Started,
        event_kind: ProviderEventKind::UserInput,
        subtype: source,
        title: match kind {
            ArchcarInputKind::User | ArchcarInputKind::WatchUpdate => "User input",
            ArchcarInputKind::ReviewPrompt => "Review prompt",
            ArchcarInputKind::ControlCommand => "Control command",
            ArchcarInputKind::RawTerminal => "Raw terminal input",
        },
        body: persisted_input,
    });
    note_input_origin(&mut event, kind);
    append_runtime_provider_event(runtime_store, event, "provider_native_user_input");
}

/// Keep on a message's record that the person did not write it.
fn note_input_origin(event: &mut ProviderEventDraft, kind: &ArchcarInputKind) {
    if *kind != ArchcarInputKind::WatchUpdate {
        return;
    }
    if let Some(payload) = event.normalized_payload.as_object_mut() {
        payload.insert(
            "origin".to_owned(),
            crate::archcar::protocol::ORIGIN_ARCHDUCTOR_WATCH.into(),
        );
    }
}

/// Write a proposed plan into the workspace's `.context/plans/` and record the
/// path on both the interaction and the thread.
fn save_interaction_plan(
    runtime_store: &RuntimeSessionStore,
    interaction: &crate::provider_interactions::ProviderInteractionRecord,
    plan_markdown: &str,
) -> Option<crate::provider_interactions::ProviderInteractionRecord> {
    match runtime_store.save_chat_plan(interaction.thread_id, &interaction.id, plan_markdown) {
        Ok(plan_path) => runtime_store
            .attach_interaction_plan_path(&interaction.id, &plan_path)
            .ok(),
        Err(err) => {
            warn!(
                thread_id = interaction.thread_id,
                error = %format!("{err:#}"),
                "archcar could not save a proposed plan into the workspace"
            );
            None
        }
    }
}

/// The provider asked the human something and is holding its turn until it is
/// answered. Distinct from "busy": the agent is not working, it is waiting.
///
/// A no-op once the session is `Failed`: a harness effect reporting the
/// provider's own turn state races a direct send's own failure handling
/// (preparing or persisting the input, never reaching the provider), and
/// without this guard it clobbers `mark_provider_session_failed`'s mark
/// moments after it lands -- the provider has no idea the daemon-side send
/// never reached it, so it keeps right on reporting states as if nothing
/// happened. `Failed` is terminal until a replacement session is spawned;
/// nothing the old provider connection reports can walk it back.
fn mark_snapshot_awaiting_input(snapshot: &Arc<Mutex<SessionSnapshot>>) {
    if let Ok(mut state) = snapshot.lock() {
        if state.runtime_state == AgentSessionState::Failed {
            return;
        }
        state.ready = false;
        state.runtime_state = AgentSessionState::WaitingForInput;
    }
}

/// The answer has gone to the provider, which goes on with the turn it held.
///
/// Only a session [`mark_snapshot_awaiting_input`] left waiting is working
/// again: one that is ready has ended that turn meanwhile, and one that failed
/// stays failed. With another question still open the chat keeps reading as
/// waiting, because open questions are counted before this state is looked at.
fn mark_snapshot_answered(
    snapshot: &Arc<Mutex<SessionSnapshot>>,
    event_tx: &Sender<ArchcarEvent>,
    thread_id: i64,
) {
    if let Ok(mut state) = snapshot.lock() {
        if state.ready || state.runtime_state != AgentSessionState::WaitingForInput {
            return;
        }
        state.runtime_state = AgentSessionState::Running;
    }
    let _ = event_tx.send(ArchcarEvent::SessionMessagesUpdated { thread_id });
}

/// Same guard as [`mark_snapshot_awaiting_input`], and for the same reason:
/// a stray "ready" from the provider must not revive a session this loop has
/// already given up on.
fn mark_snapshot_ready(snapshot: &Arc<Mutex<SessionSnapshot>>) {
    if let Ok(mut state) = snapshot.lock() {
        if state.runtime_state == AgentSessionState::Failed {
            return;
        }
        state.ready = true;
        state.runtime_state = AgentSessionState::WaitingForInput;
    }
}

#[allow(clippy::too_many_arguments)]
fn enqueue_provider_input(
    runtime_store: &RuntimeSessionStore,
    started: &SessionSnapshot,
    local_input_id: &str,
    input: &str,
    visible_input: Option<&str>,
    kind: &ArchcarInputKind,
    delivery: ArchcarInputDelivery,
    native_session_id: Option<String>,
) -> Result<()> {
    runtime_store.enqueue_provider_input(ProviderInputInput {
        id: local_input_id.to_owned(),
        provider: session_kind_provider_key(started.kind).to_owned(),
        thread_id: started.thread_id,
        process_id: started.session_id,
        native_session_id,
        input_kind: input_kind_storage_label(kind).to_owned(),
        delivery: delivery.as_str().to_owned(),
        provider_input: input.to_owned(),
        visible_input: visible_input.map(str::to_owned),
    })?;
    Ok(())
}

/// Tell whoever is waiting what became of the input they sent.
///
/// Dropping the receiver is normal — a queue drain waits on nothing — so a
/// failed send here is not an error.
fn answer_input_write(ack: &Option<InputWriteAck>, outcome: Result<InputWriteOutcome, String>) {
    if let Some(ack) = ack {
        let _ = ack.send(outcome);
    }
}

fn session_kind_provider_key(kind: SessionKind) -> &'static str {
    kind.as_str()
}

fn input_kind_storage_label(kind: &ArchcarInputKind) -> &'static str {
    match kind {
        // An older daemon sends again only what is stored as `user`.
        ArchcarInputKind::User | ArchcarInputKind::WatchUpdate => "user",
        ArchcarInputKind::ReviewPrompt => "review_prompt",
        ArchcarInputKind::ControlCommand => "control_command",
        ArchcarInputKind::RawTerminal => "raw_terminal",
    }
}

fn mark_snapshot_running_not_ready(snapshot: &Arc<Mutex<SessionSnapshot>>) {
    if let Ok(mut state) = snapshot.lock() {
        state.status = ProcessStatus::Running;
        state.ready = false;
        state.runtime_state = AgentSessionState::Running;
    }
}

/// A kill the loop carried out and has not yet seen the exit of.
struct PendingKill {
    replies: Vec<SessionKillReply>,
    pid: u32,
    tree: crate::platform::TreeKillReport,
    error: Option<String>,
}

impl PendingKill {
    fn add_reply(&mut self, reply: Option<SessionKillReply>) {
        if let Some(reply) = reply {
            self.replies.push(reply);
        }
    }
}

fn finish_kill_attempt(
    pending: &mut Option<PendingKill>,
    failed: &mut Option<PendingKill>,
    command_rx: &Receiver<SessionCommand>,
    deferred: &mut VecDeque<SessionCommand>,
) {
    if let (Some(previous), Some(current)) = (failed.as_ref(), pending.as_mut()) {
        if current.error.is_none() {
            let unverified: Vec<_> = previous
                .tree
                .survivors
                .iter()
                .copied()
                .filter(|pid| !current.tree.signalled.contains(pid))
                .collect();
            if !unverified.is_empty() {
                current.error = Some(format!(
                    "session process tree termination could not verify survivors from the previous attempt: {unverified:?}"
                ));
                current.tree.survivors = unverified;
            }
        } else {
            for pid in &previous.tree.survivors {
                if !current.tree.survivors.contains(pid) {
                    current.tree.survivors.push(*pid);
                }
            }
        }
    }
    let Some(error) = pending.as_ref().and_then(|kill| kill.error.clone()) else {
        *failed = None;
        return;
    };
    let mut attempt = pending.take().unwrap();
    let mut queued = std::mem::take(deferred);
    queued.extend(command_rx.try_iter());
    for command in queued {
        match command {
            SessionCommand::Kill(reply) => attempt.add_reply(reply),
            command => deferred.push_back(command),
        }
    }
    for reply in attempt.replies.drain(..) {
        let _ = reply.send(Err(error.clone()));
    }
    *failed = Some(attempt);
}

/// Stop `pid` and every process under it, and log what happened.
///
/// A bare `child.kill()` reached the agent alone: Claude starts each Bash tool
/// in a process group of its own, so its tool shells, and anything they ran,
/// outlived every kill.
fn kill_session_tree(
    started: &SessionSnapshot,
    pid: u32,
    reply: Option<SessionKillReply>,
) -> PendingKill {
    kill_session_tree_with(started, pid, reply, crate::platform::kill_process_tree)
}

fn kill_session_tree_with(
    started: &SessionSnapshot,
    pid: u32,
    reply: Option<SessionKillReply>,
    terminate: impl FnOnce(u32, Duration) -> crate::platform::TreeKillReport,
) -> PendingKill {
    info!(
        session_id = started.session_id,
        thread_id = started.thread_id,
        workspace = %started.workspace,
        pid,
        "archcar session kill: stopping the process tree"
    );
    let tree = terminate(pid, SESSION_KILL_GRACE);
    if tree.survivors.is_empty() {
        info!(
            session_id = started.session_id,
            pid,
            processes = tree.signalled.len(),
            forced = tree.forced,
            "archcar session kill: process tree stopped"
        );
    } else {
        warn!(
            session_id = started.session_id,
            pid,
            processes = tree.signalled.len(),
            survivors = ?tree.survivors,
            "archcar session kill: processes survived SIGKILL"
        );
    }
    let error = (!tree.survivors.is_empty()).then(|| {
        format!(
            "session {} process tree termination was incomplete or could not be verified; possible survivors: {:?}",
            started.session_id, tree.survivors
        )
    });
    let mut pending = PendingKill {
        replies: Vec::new(),
        pid,
        tree,
        error,
    };
    pending.add_reply(reply);
    pending
}

/// Stop a provider connection's tree without bypassing verification.
fn kill_provider_connection(
    started: &SessionSnapshot,
    connection: &mut ProviderProcessConnection,
    reply: Option<SessionKillReply>,
) -> PendingKill {
    kill_provider_connection_with(
        started,
        connection,
        reply,
        crate::platform::kill_process_tree,
    )
}

fn kill_provider_connection_with(
    started: &SessionSnapshot,
    connection: &mut ProviderProcessConnection,
    reply: Option<SessionKillReply>,
    terminate: impl FnOnce(u32, Duration) -> crate::platform::TreeKillReport,
) -> PendingKill {
    kill_session_tree_with(started, connection.child.id(), reply, terminate)
}

/// Kill a provider connection's whole tree at once, on a failure path where
/// nothing is waiting on a graceful exit.
fn force_kill_connection(connection: &mut ProviderProcessConnection) -> Result<()> {
    force_kill_connection_with(connection, crate::platform::kill_process_tree)
}

fn force_kill_connection_with(
    connection: &mut ProviderProcessConnection,
    terminate: impl FnOnce(u32, Duration) -> crate::platform::TreeKillReport,
) -> Result<()> {
    let report = terminate(connection.child.id(), Duration::ZERO);
    if !report.survivors.is_empty() {
        let error = format!(
            "process tree termination incomplete or unverifiable; possible survivors: {:?}",
            report.survivors
        );
        warn!(pid = connection.child.id(), %error, "archcar could not stop provider connection");
        anyhow::bail!(error);
    }
    Ok(())
}

fn record_session_end_after_kill(
    runtime_store: &RuntimeSessionStore,
    snapshot: &Arc<Mutex<SessionSnapshot>>,
    session_id: i64,
    exit_code: Option<i32>,
    pending: Option<&PendingKill>,
) -> std::result::Result<(), String> {
    if let Some(error) = pending.and_then(|kill| kill.error.as_ref()) {
        if let Err(record_error) = runtime_store.mark_session_process_exited(session_id, exit_code)
        {
            return Err(format!(
                "{error}; session {session_id} exit could not be recorded: {record_error:#}"
            ));
        }
        if let Ok(mut state) = snapshot.lock() {
            state.status = ProcessStatus::Exited;
            state.ready = false;
            state.runtime_state = AgentSessionState::Failed;
        }
        return Err(error.clone());
    }
    record_session_end(
        runtime_store,
        snapshot,
        session_id,
        exit_code,
        pending.is_some(),
    )
}

/// Record the end of a session: `stopped` when it was killed on request,
/// `exited` when it went on its own. Both read the same as a crash otherwise.
fn record_session_end(
    runtime_store: &RuntimeSessionStore,
    snapshot: &Arc<Mutex<SessionSnapshot>>,
    session_id: i64,
    exit_code: Option<i32>,
    killed: bool,
) -> std::result::Result<(), String> {
    if killed {
        runtime_store
            .mark_session_process_stopped(session_id, exit_code)
            .map_err(|err| {
                format!("session {session_id} exited, but its stop could not be recorded: {err:#}")
            })?;
        if let Ok(mut state) = snapshot.lock() {
            state.status = ProcessStatus::Stopped;
            state.ready = false;
            // A requested stop is not a failure, whatever code the signal
            // left behind.
            let mut machine = SessionStateMachine::from_state(state.runtime_state);
            machine.mark_exited(None);
            state.runtime_state = machine.state();
        }
    } else {
        // Before the messages it had not read go back to the queue: those
        // continue the chat by themselves.
        if let Err(err) = runtime_store.record_interrupted_turn(session_id) {
            warn!(
                session_id,
                error = %format!("{err:#}"),
                "could not record that a turn was cut off"
            );
        }
        runtime_store
            .mark_session_process_exited(session_id, exit_code)
            .map_err(|err| {
                format!("session {session_id} exited, but its exit could not be recorded: {err:#}")
            })?;
        mark_snapshot_exited(snapshot, exit_code);
    }
    Ok(())
}

/// Tell whoever asked for the kill that the session is gone, and how.
fn answer_session_kill(
    pending: Option<PendingKill>,
    exit_code: Option<i32>,
    recorded: std::result::Result<(), String>,
    command_rx: Receiver<SessionCommand>,
    db_path: PathBuf,
    event_tx: Sender<ArchcarEvent>,
) {
    if let Err(error) = &recorded {
        warn!(%error, "archcar could not record session exit");
    }
    let result = if let Some(pending) = pending {
        let result = match pending.error {
            Some(error) => Err(error),
            None => recorded.map(|()| SessionKillOutcome {
                pid: pending.pid,
                exit_code,
                tree: pending.tree,
            }),
        };
        for reply in pending.replies {
            let _ = reply.send(result.clone());
        }
        result
    } else {
        Err(recorded
            .err()
            .unwrap_or_else(|| "session exited before the kill was applied".to_owned()))
    };
    thread::spawn(move || {
        while let Ok(command) = command_rx.recv() {
            let (command, queued_handoff) = command.split_queued_claim();
            if let SessionCommand::Kill(reply) = command {
                if let Some(reply) = reply {
                    let _ = reply.send(result.clone());
                }
                continue;
            }
            requeue_failed_queued_handoff(&db_path, &event_tx, queued_handoff);
            if let SessionCommand::SendInput { ack, .. } = command {
                answer_input_write(
                    &ack,
                    Err("session exited before the input was delivered".to_owned()),
                );
            }
        }
    });
}

fn mark_snapshot_exited(snapshot: &Arc<Mutex<SessionSnapshot>>, exit_code: Option<i32>) {
    if let Ok(mut state) = snapshot.lock() {
        state.status = ProcessStatus::Exited;
        let mut machine = SessionStateMachine::from_state(state.runtime_state);
        machine.mark_exited(exit_code);
        state.runtime_state = machine.state();
    }
}

/// Settle every input this session never finished with, and put the user's own
/// messages back on the chat's queue.
///
/// `written` only means the bytes went into the provider's stdin. When the
/// transport dies — claude exits on its own, or a write fails mid-turn — the
/// inputs it was holding stayed `written` for ever and the messages themselves
/// were gone, which is what made a steer look like it had been ignored: the
/// transcript showed it, the agent never saw it, and nothing ever said so.
///
/// Queued-origin inputs are not replayed here: their own claim is restored by
/// [`requeue_failed_queued_handoff`], which runs on the handoff that failed.
/// Replaying both would deliver that message twice.
/// `retained` names inputs the provider says it is still holding; those are
/// left exactly as they are, because the provider still intends to deliver
/// them and replaying one would send the user's words twice.
///
/// `scope`, when given, limits the sweep to those inputs. A stop's answer
/// speaks only for what was written before the stop; an input written after
/// it is still on its way, and the provider may well answer it. An exited
/// session passes `None`: everything it held is gone.
fn reclaim_unsettled_session_inputs(
    runtime_store: &RuntimeSessionStore,
    event_tx: &Sender<ArchcarEvent>,
    started: &SessionSnapshot,
    reason: &str,
    retained: &[String],
    scope: Option<&[String]>,
) {
    let thread_id = started.thread_id;
    match try_reclaim_unsettled_session_inputs(runtime_store, started, reason, retained, scope) {
        Ok(0) => {}
        Ok(requeued) => {
            info!(
                session_id = started.session_id,
                thread_id, requeued, reason, "archcar requeued input a dead session was holding"
            );
            let _ = event_tx.send(ArchcarEvent::ChatQueueUpdated { thread_id });
            let _ = event_tx.send(ArchcarEvent::SessionMessagesUpdated { thread_id });
        }
        Err(err) if !worth_another_try(&err) => error!(
            session_id = started.session_id,
            thread_id,
            error = %format!("{err:#}"),
            "archcar could not requeue what a session was holding"
        ),
        Err(err) => {
            warn!(
                session_id = started.session_id,
                thread_id,
                error = %format!("{err:#}"),
                "archcar could not requeue what a session was holding; it will try again"
            );
            let db_path = runtime_store.db_path().to_owned();
            let (runtime_store, started) = (runtime_store.clone(), started.clone());
            let (reason, retained) = (reason.to_owned(), retained.to_vec());
            let scope = scope.map(<[String]>::to_vec);
            QueueRetries::of(&db_path).hold(
                thread_id,
                Box::new(move |_| {
                    try_reclaim_unsettled_session_inputs(
                        &runtime_store,
                        &started,
                        &reason,
                        &retained,
                        scope.as_deref(),
                    )
                    .map(|_| ())
                }),
            );
        }
    }
}

/// Returns how many messages went back on the queue. Each input is settled and
/// requeued in one transaction, so after an error this can simply run again:
/// it finds what is left, and nothing twice.
fn try_reclaim_unsettled_session_inputs(
    runtime_store: &RuntimeSessionStore,
    started: &SessionSnapshot,
    reason: &str,
    retained: &[String],
    scope: Option<&[String]>,
) -> Result<usize> {
    // Read before the rows: see `finished_inputs`.
    let finished = QueueRetries::of(runtime_store.db_path())
        .finished_inputs()
        .clone();
    let lost = runtime_store
        .unsettled_provider_inputs(started.session_id)?
        .into_iter()
        .filter(|input| !retained.contains(&input.id) && !finished.contains(&input.id))
        .filter(|input| scope.is_none_or(|scope| scope.contains(&input.id)))
        .collect::<Vec<_>>();
    if lost.is_empty() {
        return Ok(0);
    }
    let store = WorkspaceStore::open_app(runtime_store.db_path())?;
    // Front-insert reverses order, so walk backwards: the first thing the user
    // said ends up first in the queue again. An error ends the walk, and the
    // earlier inputs it leaves still belong in front when they follow.
    let mut requeued = 0usize;
    for input in lost.iter().rev() {
        // Only the human's own words are replayable. A control command answers
        // a question this session asked, and it means nothing to its
        // replacement.
        let replayable = input.input_kind == input_kind_storage_label(&ArchcarInputKind::User);
        let recovered = store.in_transaction(|store| {
            store.mark_provider_input_failed(&input.id, reason)?;
            if !replayable {
                return Ok(false);
            }
            // `provider_input` is the exact text `enqueue_provider_input` was
            // given for this turn -- Composer's file chips and picked context
            // included. It is NOT the wire text a provider connection sends
            // (that is composed separately, with any first-turn/recovery
            // preamble layered on afterward, and never persisted here). Falling
            // back to `visible_input`'s shortened display text -- as this once
            // did -- hands the replacement session a message stripped of that
            // context, the same bug `recover_undelivered_input` and
            // `requeue_failed_direct_input` fix at their own sites.
            store.put_back_chat_input(
                started.thread_id,
                &input.provider_input,
                input.visible_input.as_deref(),
                started.kind,
            )
        });
        match recovered {
            Ok(put_back) => requeued += usize::from(put_back),
            Err(err) if worth_another_try(&err) => return Err(err),
            // The queue will never accept this one. Settle it alone, so it
            // does not keep the ones before it from coming back.
            Err(err) => {
                error!(
                    session_id = started.session_id,
                    local_input_id = %input.id,
                    error = %format!("{err:#}"),
                    "archcar dropped an input a dead session was holding"
                );
                match store.mark_provider_input_failed(&input.id, reason) {
                    Err(err) if worth_another_try(&err) => return Err(err),
                    _ => {}
                }
            }
        }
    }
    Ok(requeued)
}

/// An input the provider did not take: its write failed, or it was written but
/// the `written` mark could not be saved. The session is killed for it, so the
/// message goes back on the queue -- exactly once.
///
/// The queue row that recovers it and the `failed` mark that settles its
/// durable row are written in one transaction. Settled without the queue row,
/// the message would be lost: the exit sweep skips a failed row. Queued
/// without the settle, the exit sweep that follows the kill would find the row
/// unsettled and put it back a second time. If the transaction fails, neither
/// landed, and the exit sweep is the one owner of putting it back.
#[allow(clippy::too_many_arguments)]
fn recover_undelivered_input(
    db_path: &std::path::Path,
    event_tx: &Sender<ArchcarEvent>,
    started: &SessionSnapshot,
    local_input_id: &str,
    queued_handoff: Option<QueuedChatInputRecord>,
    kind: &ArchcarInputKind,
    input: &str,
    visible_input: Option<&str>,
    error: String,
) -> Result<InputWriteOutcome, String> {
    let recovered = WorkspaceStore::open_app(db_path).and_then(|store| {
        store.in_transaction(|store| {
            let requeued = if let Some(claimed) = queued_handoff.as_ref() {
                store.requeue_claimed_chat_input_front(claimed)?;
                true
            } else if kind.is_message() {
                // `input` keeps the composer's file chips and picked context;
                // `visible_input` is the shortened display text. Queuing
                // `visible_input` into both columns (as this once did) hands
                // the replacement session a message stripped of that context
                // -- the same bug `requeue_failed_direct_input` fixes below.
                store.enqueue_chat_input_front(
                    started.thread_id,
                    input,
                    visible_input,
                    kind.clone(),
                    started.kind,
                )?;
                true
            } else {
                false
            };
            store.mark_provider_input_failed(local_input_id, &error)?;
            Ok(requeued)
        })
    });
    match recovered {
        Ok(requeued) => {
            if requeued {
                let _ = event_tx.send(ArchcarEvent::ChatQueueUpdated {
                    thread_id: started.thread_id,
                });
            }
            // A direct send is answered by what became of it; a claimed one
            // has nobody waiting.
            if requeued && queued_handoff.is_none() {
                Ok(InputWriteOutcome::QueuedForNextSession)
            } else {
                Err(error)
            }
        }
        Err(err) => {
            warn!(
                session_id = started.session_id,
                local_input_id,
                error = %format!("{err:#}"),
                "archcar left an unrecorded input to the exit sweep"
            );
            // The sweep replays the user's own words, a direct send or a
            // claimed one alike. Anything else it only settles, so a claim on
            // one is restored here: the sweep will not put it back.
            if kind.is_message() {
                Ok(InputWriteOutcome::QueuedForNextSession)
            } else {
                requeue_failed_queued_handoff(db_path, event_tx, queued_handoff);
                Err(error)
            }
        }
    }
}

/// A direct send whose write failed goes back on the queue too.
///
/// Steering is a direct send, so it had no queue row to restore: a steer into a
/// transport that had already exited died as `Broken pipe (os error 32)` and
/// was never seen again, while the chat carried on with the turn the user was
/// trying to redirect. Here it is parked at the head of the queue instead, and
/// the replacement session delivers it.
fn requeue_failed_direct_input(
    db_path: &std::path::Path,
    event_tx: &Sender<ArchcarEvent>,
    started: &SessionSnapshot,
    claimed: Option<&QueuedChatInputRecord>,
    kind: &ArchcarInputKind,
    input: &str,
    visible_input: Option<&str>,
) -> bool {
    // A claimed input is restored by its own claim; replaying both would
    // deliver the message twice.
    if claimed.is_some() || !kind.is_message() {
        return false;
    }
    let requeued = WorkspaceStore::open_app(db_path).and_then(|store| {
        store.enqueue_chat_input_front(
            started.thread_id,
            input,
            visible_input,
            kind.clone(),
            started.kind,
        )
    });
    match requeued {
        Ok(_) => {
            let _ = event_tx.send(ArchcarEvent::ChatQueueUpdated {
                thread_id: started.thread_id,
            });
            true
        }
        Err(err) => {
            warn!(
                session_id = started.session_id,
                thread_id = started.thread_id,
                error = %format!("{err:#}"),
                "archcar could not requeue a direct input after a failed write"
            );
            false
        }
    }
}

/// A queued input that never reached the provider goes back to the head of
/// its thread's queue, so it is delivered when the thread next has a ready
/// session instead of being lost with the failed one. Run before the session
/// is marked failed, so a client that sees the error already sees the input
/// queued again.
fn requeue_failed_queued_handoff(
    db_path: &std::path::Path,
    event_tx: &Sender<ArchcarEvent>,
    claimed: Option<QueuedChatInputRecord>,
) {
    // A direct send carries no claim: there is nothing to put back.
    let Some(claimed) = claimed else {
        return;
    };
    let thread_id = claimed.thread_id;
    if put_claimed_input_back(db_path, claimed) {
        let _ = event_tx.send(ArchcarEvent::ChatQueueUpdated { thread_id });
    }
}

/// Put a claimed message back at the head of its queue. If the database
/// refuses, the message is in no table at all, so it is held until it can be
/// written. Returns whether it is on the queue already.
pub(crate) fn put_claimed_input_back(
    db_path: &std::path::Path,
    claimed: QueuedChatInputRecord,
) -> bool {
    let (thread_id, queue_id) = (claimed.thread_id, claimed.id);
    let put_back = move |store: &WorkspaceStore| {
        store.in_transaction(|store| store.requeue_claimed_chat_input_front(&claimed))
    };
    match WorkspaceStore::open_app(db_path).and_then(|store| put_back(&store)) {
        Ok(()) => true,
        Err(err) if !worth_another_try(&err) => {
            error!(
                thread_id,
                queue_id,
                error = %format!("{err:#}"),
                "archcar dropped a message its chat's queue does not accept"
            );
            false
        }
        Err(err) => {
            warn!(
                thread_id,
                queue_id,
                error = %format!("{err:#}"),
                "archcar could not requeue a queued chat input after a failed handoff; it will try again"
            );
            QueueRetries::of(db_path).hold(thread_id, Box::new(put_back));
            false
        }
    }
}

/// Flips the in-memory snapshot to `Failed` immediately, ahead of the
/// durable bookkeeping [`mark_provider_session_failed`] also does.
///
/// A direct send's ack (`answer_input_write`) is a caller's only signal that
/// this session just failed to take its input; a caller that acts on it
/// right away (the next send, replacing this session) reads this same
/// in-memory snapshot to decide whether a replacement is needed. Call this
/// *before* the ack goes out, so that decision never races this loop's own
/// state update. `mark_provider_session_failed` still runs afterward for the
/// durable event log and the broadcast -- this only pulls its one most
/// time-sensitive side effect earlier; setting the same fields twice is
/// harmless.
fn mark_snapshot_failed_now(snapshot: &Arc<Mutex<SessionSnapshot>>) {
    if let Ok(mut state) = snapshot.lock() {
        state.ready = false;
        state.runtime_state = AgentSessionState::Failed;
    }
}

/// Best effort, both of these: they explain a turn, they do not run it.
fn record_turn_stop(
    runtime_store: &RuntimeSessionStore,
    event_tx: &Sender<ArchcarEvent>,
    started: &SessionSnapshot,
    stop: &crate::turn_stop::TurnStop,
) {
    info!(
        session_id = started.session_id,
        thread_id = started.thread_id,
        kind = ?started.kind,
        cause = stop.cause.as_str(),
        window = ?stop.window,
        resets_at = ?stop.resets_at,
        "provider refused to go on with the turn"
    );
    match runtime_store.record_turn_stop(started.thread_id, stop) {
        Ok(more_waits) => {
            let thread_id = started.thread_id;
            let _ = event_tx.send(ArchcarEvent::ChatStopChanged { thread_id });
            if more_waits {
                info!(
                    thread_id,
                    "a message was put in the queue until the limit resets"
                );
                let _ = event_tx.send(ArchcarEvent::ChatQueueUpdated { thread_id });
            }
        }
        Err(err) => warn!(
            thread_id = started.thread_id,
            error = %format!("{err:#}"),
            "could not record why the turn stopped"
        ),
    }
}

/// Best effort too: a figure that cannot be stored must not disturb the chat.
/// The totals come again with the next turn, which then records both.
fn record_usage(
    runtime_store: &RuntimeSessionStore,
    event_tx: &Sender<ArchcarEvent>,
    thread_id: i64,
    report: &UsageReport,
) {
    announce_usage(
        runtime_store.record_usage(thread_id, report),
        event_tx,
        thread_id,
    );
}

fn record_context_fill(
    runtime_store: &RuntimeSessionStore,
    event_tx: &Sender<ArchcarEvent>,
    thread_id: i64,
    fill: ContextFill,
) {
    announce_usage(
        runtime_store.record_context_fill(thread_id, fill),
        event_tx,
        thread_id,
    );
}

fn announce_usage(changed: anyhow::Result<bool>, event_tx: &Sender<ArchcarEvent>, thread_id: i64) {
    match changed {
        Ok(true) => {
            let _ = event_tx.send(ArchcarEvent::ChatUsageChanged { thread_id });
        }
        Ok(false) => {}
        Err(err) => warn!(
            thread_id,
            error = %format!("{err:#}"),
            "could not record what the turn used"
        ),
    }
}

fn clear_turn_stop(
    runtime_store: &RuntimeSessionStore,
    event_tx: &Sender<ArchcarEvent>,
    thread_id: i64,
) {
    match runtime_store.clear_turn_stop(thread_id) {
        Ok(true) => {
            let _ = event_tx.send(ArchcarEvent::ChatStopChanged { thread_id });
        }
        Ok(false) => {}
        Err(err) => warn!(
            thread_id,
            error = %format!("{err:#}"),
            "could not clear why the last turn stopped"
        ),
    }
}

fn mark_provider_session_failed(
    runtime_store: &RuntimeSessionStore,
    snapshot: &Arc<Mutex<SessionSnapshot>>,
    event_tx: &Sender<ArchcarEvent>,
    started: &SessionSnapshot,
    err: impl std::fmt::Display,
) {
    mark_snapshot_failed_now(snapshot);
    report_session_error(runtime_store, event_tx, started, None, err.to_string());
}

/// Keep the error with the chat and tell every client. `at_limit` names the
/// turn when a usage limit caused it. The session outlives that, so without a
/// name the next error would take its row, and its place in the chat.
fn report_session_error(
    runtime_store: &RuntimeSessionStore,
    event_tx: &Sender<ArchcarEvent>,
    started: &SessionSnapshot,
    at_limit: Option<&str>,
    error_body: String,
) {
    append_runtime_provider_event(
        runtime_store,
        runtime_provider_event(RuntimeProviderEventInput {
            kind: started.kind,
            session_id: started.session_id,
            thread_id: started.thread_id,
            identity_suffix: at_limit,
            provider_sequence: None,
            phase: ProviderEventPhase::Failed,
            event_kind: ProviderEventKind::ThreadSession,
            subtype: "session_error",
            title: "Session error",
            body: &error_body,
        }),
        "provider_native_session_error",
    );
    let _ = event_tx.send(ArchcarEvent::SessionError {
        session_id: Some(started.session_id),
        thread_id: Some(started.thread_id),
        message: error_body,
        usage_limit: at_limit.is_some(),
    });
}

fn next_turn_request_id(sequence: u64) -> u64 {
    sequence.saturating_add(10)
}

fn next_fallback_request_id(sequence: u64) -> u64 {
    sequence.saturating_add(2_000_000)
}

fn write_provider_json_line<W: Write>(writer: &mut W, value: &serde_json::Value) -> Result<()> {
    serde_json::to_writer(&mut *writer, value)?;
    writer.write_all(b"\n")?;
    writer.flush()?;
    Ok(())
}

fn terminal_process_alive(process_id: u32) -> bool {
    crate::platform::process_alive(process_id)
}

fn terminal_device_path_for_pid(process_id: u32) -> Result<PathBuf> {
    let fd = format!("/proc/{process_id}/fd/0");
    let target = fs::read_link(&fd)?;
    let path = target
        .to_str()
        .ok_or_else(|| anyhow::anyhow!("terminal fd path is not valid UTF-8"))?
        .to_owned();
    anyhow::ensure!(
        !path.is_empty() && path.starts_with("/dev/pts/"),
        "process {process_id} is not attached to a PTY slave"
    );
    Ok(PathBuf::from(path))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_archductor_session_runs_in_its_own_folder_and_is_marked() {
        let temp = tempfile::tempdir().unwrap();
        let store = WorkspaceStore::open(temp.path().join("archductor.db")).unwrap();
        let archductor = store.create_archductor("Captain", Some("codex")).unwrap();
        let mut launch = SessionLaunch {
            kind: SessionKind::CODEX,
            program: PathBuf::from("codex"),
            args: Vec::new(),
            cwd: store.archductor_home_path(),
            env: Vec::new(),
            harness_metadata: None,
            session_resume_id: None,
        };
        // The instruction files are rewritten at launch, even if removed.
        std::fs::remove_file(store.archductor_directory(archductor.id).join("AGENTS.md")).unwrap();
        bind_session_to_archductor(&store, &mut launch, archductor.thread_id).unwrap();
        assert_eq!(launch.cwd, store.archductor_directory(archductor.id));
        assert_eq!(
            launch.env_value(crate::archductors::ARCHDUCTOR_ENV),
            Some(archductor.id.to_string().as_str())
        );
        assert!(launch.cwd.join("AGENTS.md").exists());

        // An ordinary chat is left alone.
        let mut plain = launch.clone();
        plain.env.clear();
        plain.cwd = PathBuf::from("/elsewhere");
        bind_session_to_archductor(&store, &mut plain, archductor.thread_id + 1000).unwrap_or(());
        assert_eq!(plain.cwd, PathBuf::from("/elsewhere"));
        assert!(plain.env.is_empty());
    }

    #[test]
    fn the_cli_directory_goes_first_on_an_archductor_path() {
        let mut launch = SessionLaunch {
            kind: SessionKind::CODEX,
            program: PathBuf::from("codex"),
            args: Vec::new(),
            cwd: PathBuf::from("/tmp"),
            env: vec![(
                "PATH".to_owned(),
                std::env::join_paths(["/usr/bin", "/opt/archductor/bin", "/bin"]).unwrap(),
            )],
            harness_metadata: None,
            session_resume_id: None,
        };
        prepend_to_path(&mut launch, std::path::Path::new("/opt/archductor/bin"));
        let paths: Vec<_> = launch.env.iter().filter(|(key, _)| key == "PATH").collect();
        assert_eq!(paths.len(), 1, "one PATH, not two");
        let entries: Vec<PathBuf> = std::env::split_paths(&paths[0].1).collect();
        assert_eq!(
            entries,
            ["/opt/archductor/bin", "/usr/bin", "/bin"]
                .map(PathBuf::from)
                .to_vec()
        );

        // With no PATH of its own, the launch starts from the daemon's.
        launch.env.clear();
        prepend_to_path(&mut launch, std::path::Path::new("/opt/archductor/bin"));
        let path = launch.env_value("PATH").unwrap().to_owned();
        assert!(path.starts_with("/opt/archductor/bin"), "{path}");
    }

    /// A completion must be able to say how long its own turn ran, including
    /// when a later turn is already live: the notification names the turn
    /// that just ended, not the newest one.
    #[test]
    fn turn_generations_time_the_turn_they_finish() {
        let mut turns = TurnGenerations::default();

        turns.started += 1;
        turns.note_started(1_000);
        turns.note_input("first".to_owned());
        turns.started += 1;
        turns.note_started(5_000);
        turns.note_input("second".to_owned());

        // The first turn ends while the second is already live: its duration
        // is measured from its own busy mark, not the newest one.
        assert_eq!(turns.finish(FinishedTurn::Input("first")), (1, Some(1_000)));
        assert_eq!(turns.finish(FinishedTurn::Latest), (2, Some(5_000)));

        // Finished generations stop being tracked, so a long-lived session
        // does not accumulate start times, and a completion with no recorded
        // mark reports no duration rather than a wrong one.
        assert!(turns.started_at_ms.is_empty());
        turns.started += 1;
        assert_eq!(turns.finish(FinishedTurn::Latest), (3, None));
    }

    /// A claude message taken in at a tool boundary joins the open turn, so
    /// the turn still began at its own busy mark. Five minutes of work and a
    /// message ten seconds from the end is a five minute turn.
    #[test]
    fn a_message_taken_into_a_live_claude_turn_does_not_shorten_it() {
        let mut turns = TurnGenerations::default();
        turns.started += 1;
        turns.note_started(1_000);
        turns.note_input("turn-input".to_owned());
        turns.note_input_taken("turn-input");
        turns.started += 1;
        turns.note_started(301_000);
        turns.note_input("immediate-input".to_owned());
        turns.note_input_taken("immediate-input");

        assert_eq!(
            turns.finish(FinishedTurn::Input("turn-input")),
            (2, Some(1_000))
        );
        assert!(turns.started_at_ms.is_empty(), "{turns:?}");
    }

    /// Only a message sent into a turn at work is unread, and only until
    /// claude takes it in or comes to it. The one that opens a turn never is.
    #[test]
    fn a_message_sent_into_a_turn_is_unread_until_claude_takes_it_in() {
        fn send(turns: &mut TurnGenerations, id: &str) {
            turns.started += 1;
            turns.note_input(id.to_owned());
        }
        fn waiting(turns: &TurnGenerations) -> Vec<&str> {
            turns.waiting_input_ids().collect()
        }
        let mut turns = TurnGenerations::default();
        send(&mut turns, "opens");
        assert!(waiting(&turns).is_empty(), "{turns:?}");
        turns.note_input_taken("opens");
        send(&mut turns, "second");
        send(&mut turns, "third");
        assert_eq!(waiting(&turns), ["second", "third"]);
        turns.note_input_taken("second");
        assert_eq!(waiting(&turns), ["third"]);
        // The turn ends without it: the next turn is its own.
        turns.finish(FinishedTurn::Input("opens"));
        assert!(waiting(&turns).is_empty(), "{turns:?}");
    }

    #[test]
    fn an_accepted_codex_steer_does_not_shorten_the_turn_it_joined() {
        let mut turns = TurnGenerations::default();
        turns.started += 1;
        turns.note_started(1_000);
        turns.note_input("turn-input".to_owned());
        turns.started += 1;
        turns.note_started(301_000);
        turns.note_input("steer-input".to_owned());

        assert_eq!(
            turns.finish(FinishedTurn::Inputs(&[
                "turn-input".to_owned(),
                "steer-input".to_owned(),
            ])),
            (2, Some(1_000))
        );
    }

    /// A completion that cannot be placed finishes everything, so it reads
    /// the same way: from the oldest mark it finished.
    #[test]
    fn an_unplaced_completion_times_from_the_oldest_mark_it_finished() {
        let mut turns = TurnGenerations::default();
        turns.started += 1;
        turns.note_started(1_000);
        turns.note_input("turn-input".to_owned());
        turns.started += 1;
        turns.note_started(301_000);
        turns.note_input("steer-input".to_owned());

        assert_eq!(turns.finish(FinishedTurn::Latest), (2, Some(1_000)));
    }

    /// A refused steer opened nothing: the turn its input starts instead is
    /// timed from that turn's own mark, not from the refused attempt.
    #[test]
    fn a_refused_steer_is_timed_from_the_turn_it_started_instead() {
        let mut turns = TurnGenerations::default();
        turns.started += 1;
        turns.note_started(1_000);
        turns.note_input("turn-input".to_owned());
        turns.started += 1;
        turns.note_started(2_000);
        turns.note_input("steer-input".to_owned());
        turns.started += 1;
        turns.note_started(9_000);
        turns.note_input("steer-input".to_owned());

        assert_eq!(
            turns.finish(FinishedTurn::Inputs(&["turn-input".to_owned()])),
            (1, Some(1_000))
        );
        assert_eq!(
            turns.finish(FinishedTurn::Inputs(&["steer-input".to_owned()])),
            (3, Some(9_000))
        );
    }

    /// Rejected starts with nothing live never reach a completion, so
    /// nothing else would ever drop their marks.
    #[test]
    fn rejected_inputs_leave_no_start_times_behind() {
        let mut turns = TurnGenerations::default();
        for attempt in 1..=3_u64 {
            let input = format!("rejected-{attempt}");
            turns.started += 1;
            turns.note_started(attempt * 1_000);
            turns.note_input(input.clone());
            turns.retire_input(&input);
        }

        assert!(turns.latest_turn_completed(), "{turns:?}");
        assert!(turns.started_at_ms.is_empty(), "{turns:?}");
    }

    /// A generation retired above a live turn is stepped over later, by that
    /// turn's completion; its mark has to be gone by then, and must not time
    /// the turn after it.
    #[test]
    fn a_rejected_input_above_a_live_turn_leaves_no_start_time_behind() {
        let mut turns = TurnGenerations::default();
        turns.started += 1;
        turns.note_started(1_000);
        turns.note_input("live-input".to_owned());
        turns.started += 1;
        turns.note_started(2_000);
        turns.note_input("rejected-input".to_owned());
        turns.retire_input("rejected-input");

        assert_eq!(turns.started_at_ms.keys().copied().collect::<Vec<_>>(), [1]);
        assert_eq!(
            turns.finish(FinishedTurn::Input("live-input")),
            (1, Some(1_000))
        );
        assert!(turns.latest_turn_completed(), "{turns:?}");
        assert!(turns.started_at_ms.is_empty(), "{turns:?}");

        turns.started += 1;
        turns.note_started(9_000);
        turns.note_input("next-input".to_owned());
        assert_eq!(
            turns.finish(FinishedTurn::Input("next-input")),
            (3, Some(9_000))
        );
    }

    /// A settle with no completion before it is the only report its turn
    /// gets, and one after the next input must not repeat the last turn's
    /// figure.
    #[test]
    fn a_settle_measures_its_own_turn_when_no_completion_reported_it() {
        let mut turns = TurnGenerations::default();
        turns.started += 1;
        turns.note_started(1_000);
        turns.note_input("first".to_owned());
        assert_eq!(
            turns.finish_timed(FinishedTurn::Input("first"), 2_000),
            Some(1_000)
        );

        turns.started += 1;
        turns.note_started(5_000);
        turns.note_input("second".to_owned());
        assert_eq!(turns.finish_timed(FinishedTurn::Settled, 5_250), Some(250));
    }

    /// Runs one turn from busy mark to completion with `step` applied to the
    /// wall clock while it runs, and returns what the turn reported.
    fn duration_across_a_wall_clock_step(step_ms: i64, turn_ms: u64) -> Option<u64> {
        let started = running_session_snapshot(
            1,
            2,
            "berlin".to_owned(),
            SessionKind::CLAUDE,
            std::process::id(),
            false,
        );
        let snapshot = Arc::new(Mutex::new(started.clone()));
        let (event_tx, event_rx) = mpsc::channel();
        mark_session_busy_for_input(&mut snapshot.lock().unwrap());

        crate::provider_events::set_wall_clock_step_for_test(step_ms);
        thread::sleep(Duration::from_millis(turn_ms));
        send_turn_completed(
            &snapshot,
            &event_tx,
            &started,
            FinishedTurn::Latest,
            Some("success".to_owned()),
            None,
        );
        crate::provider_events::set_wall_clock_step_for_test(0);

        match event_rx.recv_timeout(Duration::from_secs(1)).unwrap() {
            ArchcarEvent::TurnCompleted { duration_ms, .. } => duration_ms,
            other => panic!("expected TurnCompleted, got {other:?}"),
        }
    }

    /// An NTP correction or a manual clock change mid-turn says nothing about
    /// how long the agent worked. Subtracting wall-clock readings reported
    /// 0ms across a backward step and the size of the step across a forward
    /// one.
    #[test]
    fn a_wall_clock_step_mid_turn_does_not_change_the_reported_duration() {
        const HOUR_MS: i64 = 3_600_000;
        const TURN_MS: u64 = 30;
        for step_ms in [-HOUR_MS, HOUR_MS] {
            let duration_ms = duration_across_a_wall_clock_step(step_ms, TURN_MS)
                .expect("a marked turn reports a duration");
            assert!(
                (TURN_MS..HOUR_MS as u64).contains(&duration_ms),
                "a {step_ms}ms clock step reported a {duration_ms}ms turn"
            );
        }
    }

    /// A watch update is stored as a message to the agent, and says it is not
    /// the person's: from the queue, through a lost session, to the timeline.
    #[test]
    fn a_watch_update_keeps_saying_who_wrote_it() {
        const DIGEST: &str = "[Archductor watch] You are no longer monitoring anything.";
        let temp = tempfile::tempdir().unwrap();
        let store = seeded_workspace_store(temp.path());
        let thread = store
            .create_chat_thread("berlin", "claude", "Claude", None)
            .unwrap();
        let process = record_running_thread_session_with_port(&store, &thread, 43993);
        let db_path = temp.path().join("state.db");
        let runtime_store = RuntimeSessionStore::new(db_path.clone());
        let started = running_session_snapshot(
            process.id,
            thread.id,
            "berlin".to_owned(),
            SessionKind::CLAUDE,
            process.pid,
            false,
        );
        store
            .enqueue_watch_message(thread.id, DIGEST, SessionKind::CLAUDE)
            .unwrap();
        let claim = store
            .claim_next_queued_chat_input(thread.id)
            .unwrap()
            .unwrap();
        assert_eq!(claim.input_kind, ArchcarInputKind::WatchUpdate);
        // Clients know it as a user message, and cannot claim to send one.
        let wire = serde_json::to_value(&claim.input_kind).unwrap();
        assert_eq!(wire, "user");
        assert_eq!(
            serde_json::from_value::<ArchcarInputKind>(wire).unwrap(),
            ArchcarInputKind::User
        );

        // The session holding it dies: it is queued again as what it was.
        enqueue_provider_input(
            &runtime_store,
            &started,
            "held",
            DIGEST,
            None,
            &claim.input_kind,
            ArchcarInputDelivery::Auto,
            None,
        )
        .unwrap();
        // Stored as `user`, which is all a released daemon will send again.
        let held = runtime_store.unsettled_provider_inputs(process.id).unwrap();
        assert_eq!(held[0].input_kind, "user");
        let (event_tx, _event_rx) = mpsc::channel();
        reclaim_unsettled_session_inputs(&runtime_store, &event_tx, &started, "exited", &[], None);
        let again = store.list_queued_chat_inputs(thread.id).unwrap();
        assert_eq!(again.len(), 1);
        assert_eq!(again[0].input_kind, ArchcarInputKind::WatchUpdate);

        for (sequence, text, kind) in [
            (1, "typed", ArchcarInputKind::User),
            (2, DIGEST, ArchcarInputKind::WatchUpdate),
        ] {
            persist_runtime_user_input(&runtime_store, &started, text, None, &kind, sequence);
        }
        let records = crate::provider_events::ProviderEventStore::new(&db_path)
            .list_for_chat_thread(thread.id)
            .unwrap();
        let items = crate::provider_projection::provider_projection_from_records(&records).items;
        let said: Vec<_> = items
            .iter()
            .map(|item| (item.body.as_str(), item.origin.as_deref()))
            .collect();
        assert_eq!(said, [("typed", None), (DIGEST, Some("archductor_watch"))]);
    }

    /// The write to the provider fails and so does the database, all the way
    /// through the session's exit. Each message comes back once, in order.
    #[test]
    fn messages_lost_with_a_locked_database_come_back_once() {
        let temp = tempfile::tempdir().unwrap();
        let store = seeded_workspace_store(temp.path());
        let thread = store
            .create_chat_thread("berlin", "claude", "Claude", None)
            .unwrap();
        let process = record_running_thread_session_with_port(&store, &thread, 43994);
        let db_path = temp.path().join("state.db");
        let runtime_store = RuntimeSessionStore::new(db_path.clone());
        let started = running_session_snapshot(
            process.id,
            thread.id,
            "berlin".to_owned(),
            SessionKind::CLAUDE,
            process.pid,
            false,
        );
        for text in ["first", "second"] {
            store
                .enqueue_chat_input(
                    thread.id,
                    text,
                    None,
                    ArchcarInputKind::User,
                    SessionKind::CLAUDE,
                )
                .unwrap();
        }
        let mut claims = Vec::new();
        // The queue refuses a blank message for good. It must not keep the
        // others from coming back.
        for text in ["first", " ", "second"] {
            if text == " " {
                enqueue_provider_input(
                    &runtime_store,
                    &started,
                    "blank",
                    text,
                    None,
                    &ArchcarInputKind::User,
                    ArchcarInputDelivery::Auto,
                    None,
                )
                .unwrap();
                continue;
            }
            claims.push(store.claim_next_queued_chat_input(thread.id).unwrap());
            enqueue_provider_input(
                &runtime_store,
                &started,
                text,
                text,
                None,
                &ArchcarInputKind::User,
                ArchcarInputDelivery::Auto,
                None,
            )
            .unwrap();
        }

        crate::storage::TEST_BUSY_TIMEOUT.set(Some(Duration::from_millis(20)));
        let lock = rusqlite::Connection::open(&db_path).unwrap();
        lock.execute_batch("BEGIN IMMEDIATE").unwrap();
        let (event_tx, _event_rx) = mpsc::channel();
        let _ = recover_undelivered_input(
            &db_path,
            &event_tx,
            &started,
            "second",
            claims.pop().unwrap(),
            &ArchcarInputKind::User,
            "second",
            None,
            "write failed".to_owned(),
        );
        reclaim_unsettled_session_inputs(&runtime_store, &event_tx, &started, "exited", &[], None);
        assert!(store.list_queued_chat_inputs(thread.id).unwrap().is_empty());
        lock.execute_batch("COMMIT").unwrap();

        let mut held = QueueRetries::of(&db_path).take_held(thread.id);
        assert_eq!(held.len(), 1, "the exit sweep is the one owner");
        // Running it again must not send anything twice.
        for _ in 0..2 {
            for put_back in &mut held {
                put_back(&store).unwrap();
            }
        }
        let queued: Vec<_> = store
            .list_queued_chat_inputs(thread.id)
            .unwrap()
            .into_iter()
            .map(|input| input.input)
            .collect();
        assert_eq!(queued, ["first", "second"]);
        assert!(runtime_store
            .unsettled_provider_inputs(process.id)
            .unwrap()
            .is_empty());
    }

    /// Claude starts turns on its own: a background task finished, or another
    /// session wrote to it. The session works then as much as in any turn, and
    /// a message sent meanwhile is not answered by that turn's end.
    #[test]
    fn a_turn_claude_starts_by_itself_is_work_in_progress() {
        use crate::agent_status::{derive_activity, AgentActivity};
        use crate::chat_transcript::TurnOutcome;

        let temp = tempfile::tempdir().unwrap();
        let store = seeded_workspace_store(temp.path());
        let thread = store
            .create_chat_thread("berlin", "claude", "Claude", None)
            .unwrap();
        let process = record_running_thread_session_with_port(&store, &thread, 43995);
        let runtime_store = RuntimeSessionStore::new(temp.path().join("state.db"));
        let started = running_session_snapshot(
            process.id,
            thread.id,
            "berlin".to_owned(),
            SessionKind::CLAUDE,
            process.pid,
            false,
        );
        let snapshot = Arc::new(Mutex::new(started.clone()));
        let (event_tx, event_rx) = mpsc::channel();
        let mut adapter = managed_harness_for_kind(SessionKind::CLAUDE)
            .unwrap()
            .create_adapter(HarnessAdapterContext {
                session_id: started.session_id,
                thread_id: started.thread_id,
                workspace: "berlin".to_owned(),
                native_session_id: None,
                controls: Default::default(),
            })
            .unwrap();

        const INIT: &str =
            r#"{"type":"system","subtype":"init","session_id":"s1","model":"claude-fixture"}"#;
        let result = |id: &str| {
            format!(
                r#"{{"type":"result","subtype":"success","uuid":"{id}","session_id":"s1","result":"done","duration_ms":1}}"#
            )
        };
        let echo = |text: &str| {
            format!(
                r#"{{"type":"user","isReplay":true,"uuid":"echo-{text}","session_id":"s1","message":{{"role":"user","content":[{{"type":"text","text":"{text}"}}]}}}}"#
            )
        };
        let mut native_id = None;
        let mut say = |adapter: &mut Box<dyn ManagedHarnessAdapter>, line: &str| {
            let effects = adapter
                .observe_native(NativeRecord {
                    provider_key: "claude",
                    payload: line.as_bytes().to_vec(),
                })
                .unwrap();
            for effect in effects {
                apply_harness_effect(
                    &runtime_store,
                    &snapshot,
                    &event_tx,
                    &started,
                    &mut native_id,
                    &mut None,
                    effect,
                );
            }
        };
        let send = |adapter: &mut Box<dyn ManagedHarnessAdapter>, id: &str| {
            enqueue_provider_input(
                &runtime_store,
                &started,
                id,
                id,
                None,
                &ArchcarInputKind::User,
                ArchcarInputDelivery::Immediate,
                None,
            )
            .unwrap();
            {
                let mut state = snapshot.lock().unwrap();
                mark_session_busy_for_input(&mut state);
                state.turns.note_input(id.to_owned());
            }
            adapter
                .encode_input(HarnessInput {
                    local_input_id: id.to_owned(),
                    content: id.to_owned(),
                    visible_content: None,
                    kind: ArchcarInputKind::User,
                    delivery: ArchcarInputDelivery::Immediate,
                })
                .unwrap();
            runtime_store.mark_provider_input_written(id).unwrap();
        };
        let activity = |last_turn| {
            let state = snapshot.lock().unwrap();
            let activity = derive_activity(true, Some(state.runtime_state), 0, Some(last_turn));
            assert_eq!(state.ready, activity != AgentActivity::Working);
            assert_eq!(state.turns.latest_turn_completed(), state.ready);
            activity
        };
        let finished = |event_rx: &Receiver<ArchcarEvent>| {
            event_rx
                .try_iter()
                .filter(|event| matches!(event, ArchcarEvent::TurnCompleted { .. }))
                .count()
        };

        // A turn for a message of ours, as ever.
        send(&mut adapter, "one");
        say(&mut adapter, INIT);
        say(&mut adapter, &echo("one"));
        assert_eq!(activity(TurnOutcome::Running), AgentActivity::Working);
        say(&mut adapter, &result("r1"));
        assert_eq!(activity(TurnOutcome::Success), AgentActivity::Finished);
        assert_eq!(finished(&event_rx), 1);

        // A turn nobody asked us for.
        say(&mut adapter, INIT);
        assert_eq!(activity(TurnOutcome::Running), AgentActivity::Working);
        say(&mut adapter, &result("r2"));
        assert_eq!(activity(TurnOutcome::Success), AgentActivity::Finished);

        // Another one, and a message Claude has not read when it ends. That
        // message gets a turn of its own, which is still to come.
        say(&mut adapter, INIT);
        send(&mut adapter, "two");
        say(
            &mut adapter,
            r#"{"type":"stream_event","session_id":"s1","event":{"type":"message_start","message":{"id":"m1","role":"assistant"}}}"#,
        );
        say(&mut adapter, &result("r3"));
        assert_eq!(activity(TurnOutcome::Success), AgentActivity::Working);
        assert_eq!(finished(&event_rx), 0);
        say(&mut adapter, INIT);
        say(&mut adapter, &echo("two"));
        say(&mut adapter, &result("r4"));
        assert_eq!(activity(TurnOutcome::Success), AgentActivity::Finished);
        assert_eq!(finished(&event_rx), 1);

        // And one that takes a message in on the way: its end answers both.
        say(&mut adapter, INIT);
        send(&mut adapter, "three");
        say(&mut adapter, &echo("three"));
        assert_eq!(activity(TurnOutcome::Running), AgentActivity::Working);
        say(&mut adapter, &result("r5"));
        assert_eq!(activity(TurnOutcome::Success), AgentActivity::Finished);
        assert_eq!(finished(&event_rx), 1);
        assert!(runtime_store
            .unsettled_provider_inputs(process.id)
            .unwrap()
            .is_empty());
    }

    /// A chat whose messages were let out after a usage limit, with `text`
    /// written to its agent, which has not taken it in.
    fn released_and_written(
        store: &WorkspaceStore,
        runtime_store: &RuntimeSessionStore,
        text: &str,
    ) -> SessionSnapshot {
        let thread = store
            .create_chat_thread("berlin", "claude", "Claude", None)
            .unwrap();
        let process = record_running_thread_session_with_port(store, &thread, 43994);
        let started = running_session_snapshot(
            process.id,
            thread.id,
            "berlin".to_owned(),
            SessionKind::CLAUDE,
            process.pid,
            false,
        );
        store.record_turn_stop(thread.id, &refused_turn()).unwrap();
        store.release_held_queue(thread.id).unwrap();
        enqueue_provider_input(
            runtime_store,
            &started,
            "held",
            text,
            None,
            &ArchcarInputKind::User,
            ArchcarInputDelivery::Auto,
            None,
        )
        .unwrap();
        runtime_store.mark_provider_input_written("held").unwrap();
        started
    }

    fn refused_turn() -> crate::turn_stop::TurnStop {
        crate::turn_stop::TurnStop {
            nothing_done: true,
            ..crate::turn_stop::claude_refusal(&json!({
                "type": "rate_limit_event",
                "rate_limit_info": {
                    "status": "rejected", "rateLimitType": "five_hour", "resetsAt": 4_000_000_000_i64,
                },
            }))
        }
    }

    /// Failure this guards: the refused message was put back in one write and
    /// settled in a later one. When that one never came, the exit sweep put the
    /// message back a second time.
    #[test]
    fn a_refused_message_is_put_back_once_even_if_the_session_dies_then() {
        let temp = tempfile::tempdir().unwrap();
        let store = seeded_workspace_store(temp.path());
        let runtime_store = RuntimeSessionStore::new(temp.path().join("state.db"));
        let started = released_and_written(&store, &runtime_store, "do it");
        store.clear_turn_stop(started.thread_id).unwrap();
        assert!(store
            .record_turn_stop(started.thread_id, &refused_turn())
            .unwrap());

        let (event_tx, _event_rx) = mpsc::channel();
        reclaim_unsettled_session_inputs(&runtime_store, &event_tx, &started, "exited", &[], None);
        assert_eq!(queued_texts(&store, started.thread_id), ["do it"]);
        // The turn's own end, when it does come, finds it settled.
        runtime_store.mark_provider_input_terminal("held").unwrap();
    }

    /// Failure this guards: the database was locked when a turn ended, so its
    /// message could not be marked as answered. The end was then never
    /// announced, and the chat stayed busy with its queue waiting.
    #[test]
    fn a_turn_ends_although_its_mark_cannot_be_saved_and_is_not_sent_again() {
        let temp = tempfile::tempdir().unwrap();
        let store = seeded_workspace_store(temp.path());
        let db_path = temp.path().join("state.db");
        let runtime_store = RuntimeSessionStore::new(db_path.clone());
        let started = released_and_written(&store, &runtime_store, "do it");
        let snapshot = Arc::new(Mutex::new(started.clone()));
        {
            let mut state = snapshot.lock().unwrap();
            mark_session_busy_for_input(&mut state);
            state.turns.note_input("held".to_owned());
        }

        crate::storage::TEST_BUSY_TIMEOUT.set(Some(Duration::from_millis(20)));
        let lock = rusqlite::Connection::open(&db_path).unwrap();
        lock.execute_batch("BEGIN IMMEDIATE").unwrap();
        let (event_tx, event_rx) = mpsc::channel();
        apply_harness_effect(
            &runtime_store,
            &snapshot,
            &event_tx,
            &started,
            &mut None,
            &mut None,
            HarnessEffect::TurnCompleted {
                local_input_id: "held".to_owned(),
                status: HarnessTurnStatus::Success,
            },
        );
        let events = event_rx.try_iter().collect::<Vec<_>>();
        assert!(
            matches!(events[..], [ArchcarEvent::TurnCompleted { .. }]),
            "{events:?}"
        );
        assert!(snapshot.lock().unwrap().turns.latest_turn_completed());
        lock.execute_batch("COMMIT").unwrap();

        // The session dies before the mark is saved. Its row still looks like
        // a message the agent never read.
        assert_eq!(runtime_store_input_state(&db_path, "held"), "written");
        let sweep = || {
            reclaim_unsettled_session_inputs(
                &runtime_store,
                &event_tx,
                &started,
                "exited",
                &[],
                None,
            );
            assert!(queued_texts(&store, started.thread_id).is_empty());
        };
        sweep();
        let retries = QueueRetries::of(&db_path);
        let mut held = retries.take_held(started.thread_id);
        assert_eq!(held.len(), 1);
        sweep();
        held[0](&store).unwrap();
        assert_eq!(runtime_store_input_state(&db_path, "held"), "terminal");
        assert!(retries.finished_inputs().is_empty());
        sweep();

        // The chat was deleted before the mark was saved: its id can be used
        // again, so it must not stay noted.
        retries.note_finished("held");
        rusqlite::Connection::open(&db_path)
            .unwrap()
            .execute("DELETE FROM provider_inputs WHERE id = 'held'", [])
            .unwrap();
        assert!(!worth_another_try(&held[0](&store).unwrap_err()));
        assert!(retries.finished_inputs().is_empty());
    }

    /// Failure this guards: "Continue" had been written to the agent when the
    /// person stopped the chat. The sweep for messages the agent never read put
    /// it back, which counted as accepting the offer, and the chat ran again.
    #[test]
    fn a_stopped_chat_does_not_get_its_request_to_continue_back() {
        const CONTINUE: &str = crate::turn_stop::CONTINUE_INPUT;
        // A crash is not the person's doing: there it goes on.
        for (how, comes_back) in [("kill", false), ("stop button", false), ("crash", true)] {
            for claimed in [false, true] {
                let temp = tempfile::tempdir().unwrap();
                let store = seeded_workspace_store(temp.path());
                let db_path = temp.path().join("state.db");
                let runtime_store = RuntimeSessionStore::new(db_path.clone());
                let started = released_and_written(&store, &runtime_store, CONTINUE);
                let thread_id = started.thread_id;
                store
                    .enqueue_chat_input(
                        thread_id,
                        "next",
                        None,
                        ArchcarInputKind::User,
                        SessionKind::CLAUDE,
                    )
                    .unwrap();
                if !comes_back {
                    store.park_held_queue(started.session_id).unwrap();
                }
                let (event_tx, _event_rx) = mpsc::channel();
                if claimed {
                    // The write itself failed: the queue row it came from returns.
                    let row = store
                        .enqueue_chat_input_front(
                            thread_id,
                            CONTINUE,
                            None,
                            ArchcarInputKind::User,
                            SessionKind::CLAUDE,
                        )
                        .unwrap();
                    store.claim_next_queued_chat_input(thread_id).unwrap();
                    requeue_failed_queued_handoff(&db_path, &event_tx, Some(row));
                } else if how == "stop button" {
                    apply_harness_effect(
                        &runtime_store,
                        &Arc::new(Mutex::new(started.clone())),
                        &event_tx,
                        &started,
                        &mut None,
                        &mut None,
                        HarnessEffect::InterruptSettled {
                            retained_local_input_ids: Vec::new(),
                            dropped_local_input_ids: vec!["held".to_owned()],
                            covered_local_input_ids: vec!["held".to_owned()],
                        },
                    );
                } else {
                    reclaim_unsettled_session_inputs(
                        &runtime_store,
                        &event_tx,
                        &started,
                        "exited",
                        &[],
                        None,
                    );
                }
                let texts = queued_texts(&store, thread_id);
                let label = format!("{how}, claimed: {claimed}");
                if comes_back {
                    assert_eq!(texts, [CONTINUE, "next"], "{label}");
                    continue;
                }
                assert_eq!(texts, ["next"], "{label}");
                assert!(store.held_queues_due(4_000_000_060).unwrap().is_empty());
                let stop = store.list_chat_stops(false).unwrap().remove(0);
                assert!(
                    stop.parked && stop.can_continue && !stop.continuing,
                    "{label}"
                );
            }
        }
    }

    /// Failure this guards: Claude reports a used-up limit and then a failed
    /// result, and the result marked the running session as broken. Unless the
    /// server happened to mark it ready after that, nothing could be sent to it
    /// any more, and the messages that waited for the reset never went out.
    #[test]
    fn a_usage_limit_leaves_the_session_ready_for_what_waits() {
        const LIMIT: &str = r#"{"type":"rate_limit_event","session_id":"s1","uuid":"l1","rate_limit_info":{"status":"rejected","rateLimitType":"five_hour","resetsAt":4000000000}}"#;
        const RESULT: &str = r#"{"type":"result","subtype":"success","is_error":true,"api_error_status":429,"error":"rate_limit","result":"limit reached","session_id":"s1","uuid":"r1"}"#;
        // Without the limit, the same result still ends the session.
        for (lines, usable) in [(&[LIMIT, RESULT][..], true), (&[RESULT][..], false)] {
            let temp = tempfile::tempdir().unwrap();
            let store = seeded_workspace_store(temp.path());
            let runtime_store = RuntimeSessionStore::new(temp.path().join("state.db"));
            let started = released_and_written(&store, &runtime_store, "do it");
            store.clear_turn_stop(started.thread_id).unwrap();
            let snapshot = Arc::new(Mutex::new(started.clone()));
            let mut adapter = ClaudeManagedAdapter::new(HarnessAdapterContext {
                session_id: started.session_id,
                thread_id: started.thread_id,
                workspace: started.workspace.clone(),
                native_session_id: Some("s1".to_owned()),
                controls: Default::default(),
            });
            adapter.note_transport_started();
            adapter
                .encode_input(HarnessInput {
                    local_input_id: "held".to_owned(),
                    content: "do it".to_owned(),
                    visible_content: None,
                    kind: ArchcarInputKind::User,
                    delivery: ArchcarInputDelivery::Auto,
                })
                .unwrap();
            let (event_tx, event_rx) = mpsc::channel();
            for line in lines {
                let effects = adapter.observe_native(NativeRecord {
                    provider_key: "claude",
                    payload: line.as_bytes().to_vec(),
                });
                for effect in effects.unwrap() {
                    apply_harness_effect(
                        &runtime_store,
                        &snapshot,
                        &event_tx,
                        &started,
                        &mut None,
                        &mut None,
                        effect,
                    );
                }
            }
            let state = snapshot.lock().unwrap().clone();
            assert_eq!(state.ready, usable, "{lines:?}");
            assert_eq!(
                state.runtime_state == AgentSessionState::Failed,
                !usable,
                "{lines:?}"
            );
            // The person is told either way, and whether it was the limit.
            assert!(event_rx.try_iter().any(|event| matches!(
                event,
                ArchcarEvent::SessionError { message, usage_limit, .. }
                    if message == "limit reached" && usage_limit == usable
            )));
        }
    }

    #[test]
    fn a_turn_end_saved_late_leaves_the_next_turn_alone() {
        let temp = tempfile::tempdir().unwrap();
        let store = seeded_workspace_store(temp.path());
        let db_path = temp.path().join("state.db");
        let runtime_store = RuntimeSessionStore::new(db_path.clone());
        let started = released_and_written(&store, &runtime_store, "do it");
        let ended = 1_700_000_000;
        let db = rusqlite::Connection::open(&db_path).unwrap();
        for (id, taken) in [("joined", ended - 5), ("next", ended + 5)] {
            enqueue_provider_input(
                &runtime_store,
                &started,
                id,
                id,
                None,
                &ArchcarInputKind::User,
                ArchcarInputDelivery::Immediate,
                None,
            )
            .unwrap();
            db.execute(
                "UPDATE provider_inputs SET state = 'acknowledged', updated_at = ?1 WHERE id = ?2",
                rusqlite::params![taken.to_string(), id],
            )
            .unwrap();
        }
        runtime_store
            .finish_provider_input("held", started.session_id, &ended.to_string())
            .unwrap();
        let state = |id| runtime_store_input_state(&db_path, id);
        assert_eq!(
            [state("held"), state("joined"), state("next")],
            ["terminal", "terminal", "acknowledged"]
        );
    }

    /// Failure this guards: a message that joined a running turn was never
    /// settled when the turn ended, so after a restart its finished chat
    /// counted as cut off and was resumed for nothing.
    #[test]
    fn a_turn_that_ended_with_a_message_sent_into_it_was_not_cut_off() {
        for ended in [true, false] {
            let temp = tempfile::tempdir().unwrap();
            let store = seeded_workspace_store(temp.path());
            let runtime_store = RuntimeSessionStore::new(temp.path().join("state.db"));
            let started = released_and_written(&store, &runtime_store, "do it");
            store.clear_turn_stop(started.thread_id).unwrap();
            enqueue_provider_input(
                &runtime_store,
                &started,
                "joined",
                "and this",
                None,
                &ArchcarInputKind::User,
                ArchcarInputDelivery::Immediate,
                None,
            )
            .unwrap();
            runtime_store.mark_provider_input_written("joined").unwrap();
            let snapshot = Arc::new(Mutex::new(started.clone()));
            let (event_tx, _event_rx) = mpsc::channel();
            let acknowledged = |id: &str| HarnessEffect::InputAcknowledged {
                local_input_id: id.to_owned(),
            };
            let mut effects = vec![acknowledged("held"), acknowledged("joined")];
            if ended {
                effects.push(HarnessEffect::TurnCompleted {
                    local_input_id: "held".to_owned(),
                    status: HarnessTurnStatus::Success,
                });
            }
            for effect in effects {
                apply_harness_effect(
                    &runtime_store,
                    &snapshot,
                    &event_tx,
                    &started,
                    &mut None,
                    &mut None,
                    effect,
                );
            }
            let cut_off = store
                .record_interrupted_turn(started.session_id, true)
                .unwrap();
            assert_eq!(cut_off.is_some(), !ended);
        }
    }

    /// Failure this guards: the session goes on after a limit, but the error of
    /// its second one took over the row of the first, and showed up there.
    #[test]
    fn each_usage_limit_of_a_session_leaves_an_error_of_its_own() {
        let temp = tempfile::tempdir().unwrap();
        let store = seeded_workspace_store(temp.path());
        let runtime_store = RuntimeSessionStore::new(temp.path().join("state.db"));
        let started = released_and_written(&store, &runtime_store, "do it");
        let snapshot = Arc::new(Mutex::new(started.clone()));
        let (event_tx, _event_rx) = mpsc::channel();
        // Claude repeating itself about one failure is still one error.
        for (id, message) in [("r1", "first"), ("r1", "first"), ("r2", "second")] {
            apply_harness_effect(
                &runtime_store,
                &snapshot,
                &event_tx,
                &started,
                &mut None,
                &mut None,
                HarnessEffect::TurnFailed {
                    id: id.to_owned(),
                    message: message.to_owned(),
                },
            );
        }
        let conn = rusqlite::Connection::open(temp.path().join("state.db")).unwrap();
        let bodies = conn
            .prepare(
                "SELECT json_extract(normalized_payload_json, '$.body') FROM provider_events
                  WHERE provider_subtype = 'session_error' ORDER BY timeline_seq",
            )
            .unwrap()
            .query_map([], |row| row.get::<_, String>(0))
            .unwrap()
            .collect::<rusqlite::Result<Vec<_>>>()
            .unwrap();
        assert_eq!(bodies, ["first", "second"]);
    }

    /// An ACP agent never says how long a turn took, so the turn's record
    /// keeps what was measured. One that states its own is left alone.
    #[test]
    fn a_finished_turns_record_keeps_its_measured_duration() {
        let event = |kind, phase, payload| ProviderEventDraft {
            provider: "gemini".to_owned(),
            provider_event_id: None,
            provider_item_id: None,
            provider_thread_id: None,
            provider_turn_id: Some("turn-1".to_owned()),
            parent_provider_item_id: None,
            parent_provider_thread_id: None,
            workspace_id: None,
            chat_thread_id: Some(1),
            process_id: None,
            phase,
            kind,
            provider_subtype: None,
            provider_sequence: None,
            occurred_at_ms: 1,
            normalized_payload: payload,
            raw_json: serde_json::json!({}),
            schema_version: 1,
            adapter_version: "test".to_owned(),
        };
        let noted = |kind, phase, payload, measured| {
            let mut event = event(kind, phase, payload);
            note_turn_duration(&mut event, measured);
            event.normalized_payload["duration_ms"].as_u64()
        };
        let (turn, done) = (ProviderEventKind::Turn, ProviderEventPhase::Completed);
        let blank = || serde_json::json!({"title": "Turn"});
        assert_eq!(noted(turn, done, blank(), Some(900)), Some(900));
        assert_eq!(noted(turn, done, blank(), None), None);
        let stated = serde_json::json!({"duration_ms": 5});
        assert_eq!(noted(turn, done, stated, Some(900)), Some(5));
        let started = ProviderEventPhase::Started;
        assert_eq!(noted(turn, started, blank(), Some(900)), None);
        let answer = ProviderEventKind::AssistantOutput;
        assert_eq!(noted(answer, done, blank(), Some(900)), None);
    }

    /// Drives the pair of effects every ACP result ends with and returns the
    /// `duration_ms` of each `TurnCompleted` they sent. `between` runs after
    /// the completion, where the daemon's queue drain can land.
    fn acp_turn_durations(between: impl FnOnce(&Arc<Mutex<SessionSnapshot>>)) -> Vec<Option<u64>> {
        let temp = tempfile::tempdir().unwrap();
        let store = seeded_workspace_store(temp.path());
        let thread = store
            .create_chat_thread("berlin", "claude", "Claude", None)
            .unwrap();
        let process = record_running_thread_session_with_port(&store, &thread, 43992);
        let runtime_store = RuntimeSessionStore::new(temp.path().join("state.db"));
        let started = running_session_snapshot(
            process.id,
            thread.id,
            "berlin".to_owned(),
            SessionKind::CLAUDE,
            process.pid,
            false,
        );
        let snapshot = Arc::new(Mutex::new(started.clone()));
        let (event_tx, event_rx) = mpsc::channel();
        let mut native_thread_id = None;
        let mut pending_turn_duration_ms: Option<u64> = None;
        enqueue_provider_input(
            &runtime_store,
            &started,
            "acp-input",
            "hello",
            None,
            &ArchcarInputKind::User,
            ArchcarInputDelivery::Auto,
            None,
        )
        .unwrap();
        runtime_store
            .mark_provider_input_written("acp-input")
            .unwrap();
        {
            let mut state = snapshot.lock().unwrap();
            mark_session_busy_for_input(&mut state);
            state.turns.note_input("acp-input".to_owned());
        }
        thread::sleep(Duration::from_millis(5));

        apply_harness_effect(
            &runtime_store,
            &snapshot,
            &event_tx,
            &started,
            &mut native_thread_id,
            &mut pending_turn_duration_ms,
            HarnessEffect::TurnCompleted {
                local_input_id: "acp-input".to_owned(),
                status: HarnessTurnStatus::Success,
            },
        );
        between(&snapshot);
        thread::sleep(Duration::from_millis(5));
        apply_harness_effect(
            &runtime_store,
            &snapshot,
            &event_tx,
            &started,
            &mut native_thread_id,
            &mut pending_turn_duration_ms,
            HarnessEffect::TurnSettled {
                status: HarnessTurnStatus::Success,
            },
        );

        drop(event_tx);
        event_rx
            .iter()
            .filter_map(|event| match event {
                ArchcarEvent::TurnCompleted { duration_ms, .. } => Some(duration_ms),
                _ => None,
            })
            .collect()
    }

    /// Both events build the same notification id, so the later one replaces
    /// the earlier banner: if it carries no duration, the user sees none.
    #[test]
    fn an_acp_settle_repeats_the_duration_its_completion_reported() {
        let durations = acp_turn_durations(|_| {});
        assert_eq!(durations.len(), 2, "{durations:?}");
        assert!(durations[0].is_some(), "{durations:?}");
        assert_eq!(durations[0], durations[1]);
    }

    /// The daemon drains the queue on the completion, so a busy mark for the
    /// next input can land before the settle. The settle still reports the
    /// turn that ended, not the one being handed over.
    #[test]
    fn an_acp_settle_is_not_timed_from_a_busy_mark_that_landed_after_the_completion() {
        let durations = acp_turn_durations(|snapshot| {
            mark_session_busy_for_input(&mut snapshot.lock().unwrap());
        });
        assert_eq!(durations.len(), 2, "{durations:?}");
        assert!(durations[0].is_some(), "{durations:?}");
        assert_eq!(durations[0], durations[1]);
    }

    /// The daemon can drain a *full* queued input between the completion and
    /// the settle, not just the busy mark above: `note_input` runs too, under
    /// the same lock. That full drain is what #249 missed — `note_input`
    /// clears `reported_duration_ms`, so without carrying the duration past
    /// the race the settle re-measures from the new input's mark instead of
    /// repeating the completion's own duration.
    #[test]
    fn qa_probe_full_queue_drain_between_the_completion_and_the_settle() {
        let durations = acp_turn_durations(|snapshot| {
            let mut state = snapshot.lock().unwrap();
            mark_session_busy_for_input(&mut state);
            state.turns.note_input("next-input".to_owned());
        });
        assert_eq!(durations.len(), 2, "{durations:?}");
        assert_eq!(durations[0], durations[1]);
    }

    /// Registering an ACP agent has to be enough to drive it: the transport
    /// choice and the loop both come from the registry, not from a match on
    /// provider names.
    #[test]
    fn acp_agents_are_driven_over_piped_stdio_like_the_other_managed_agents() {
        let devin = SessionKind::new("devin");
        let gemini = SessionKind::new("gemini");

        assert!(kind_speaks_acp(devin));
        assert!(kind_speaks_acp(gemini));
        assert!(uses_piped_stdio_transport(devin));
        assert!(uses_piped_stdio_transport(gemini));
        // The vendor-specific transports are unchanged.
        assert!(uses_piped_stdio_transport(SessionKind::CODEX));
        assert!(uses_piped_stdio_transport(SessionKind::CLAUDE));
        assert!(!kind_speaks_acp(SessionKind::CODEX));
        // A PTY agent stays a PTY agent, and a shell is never managed.
        assert!(!uses_piped_stdio_transport(SessionKind::new("aider")));
        assert!(!uses_piped_stdio_transport(SessionKind::SHELL));
    }

    use crate::repository::{AddRepository, RepositoryStore};
    use crate::test_support::EnvGuard;
    use crate::workspace::{CreateWorkspace, ProcessRecord};
    use std::path::{Path, PathBuf};
    use std::process::{Command, Stdio};
    use std::sync::Mutex;

    /// Two claude inputs in flight: the one that opened the turn, taken in,
    /// and an immediate message sent during it.
    fn turns_with_an_immediate_input() -> TurnGenerations {
        let mut turns = TurnGenerations::default();
        turns.started += 1;
        turns.note_input("turn-input".to_owned());
        turns.note_input_taken("turn-input");
        turns.started += 1;
        turns.note_input("immediate-input".to_owned());
        turns
    }

    #[test]
    fn a_turn_completion_finishes_only_the_inputs_claude_took_in() {
        let mut turns = turns_with_an_immediate_input();
        turns.finish(FinishedTurn::Input("turn-input"));
        assert!(!turns.latest_turn_completed(), "{turns:?}");

        turns.note_input_taken("immediate-input");
        turns.finish(FinishedTurn::Input("immediate-input"));
        assert!(turns.latest_turn_completed(), "{turns:?}");
        assert!(turns.inputs.is_empty(), "{turns:?}");
    }

    #[test]
    fn a_turn_completion_finishes_an_input_claude_took_into_the_same_turn() {
        let mut turns = turns_with_an_immediate_input();
        turns.note_input_taken("immediate-input");
        turns.finish(FinishedTurn::Input("turn-input"));
        assert!(turns.latest_turn_completed(), "{turns:?}");
        assert!(turns.inputs.is_empty(), "{turns:?}");
    }

    /// The daemon's ready mark is the safety net for a lost `Ready`; a
    /// completion this ledger cannot place must not disable it.
    #[test]
    fn a_completion_for_an_unrecorded_input_finishes_every_turn() {
        let mut turns = turns_with_an_immediate_input();
        turns.finish(FinishedTurn::Input("never-recorded"));
        assert!(turns.latest_turn_completed(), "{turns:?}");

        let mut turns = turns_with_an_immediate_input();
        turns.finish(FinishedTurn::Latest);
        assert!(turns.latest_turn_completed(), "{turns:?}");
    }

    /// A codex turn, a steer into it that codex refused, and the turn the
    /// refused input started instead, noted again for that turn.
    fn codex_turns_with_a_refused_steer() -> TurnGenerations {
        let mut turns = TurnGenerations::default();
        turns.started += 1;
        turns.note_input("turn-input".to_owned());
        turns.started += 1;
        turns.note_input("steer-input".to_owned());
        turns.started += 1;
        turns.note_input("steer-input".to_owned());
        turns
    }

    #[test]
    fn a_codex_completion_finishes_only_the_inputs_that_joined_its_turn() {
        let mut turns = codex_turns_with_a_refused_steer();
        turns.finish(FinishedTurn::Inputs(&["turn-input".to_owned()]));
        assert!(!turns.latest_turn_completed(), "{turns:?}");

        turns.finish(FinishedTurn::Inputs(&["steer-input".to_owned()]));
        assert!(turns.latest_turn_completed(), "{turns:?}");
        assert!(turns.inputs.is_empty(), "{turns:?}");
    }

    /// The refused steer's fallback start is rejected while the turn the
    /// steer named is still live: that turn's completion must then finish
    /// everything, as nothing else is live.
    #[test]
    fn a_failed_input_retires_its_generations_once_the_live_turn_ends() {
        let mut turns = codex_turns_with_a_refused_steer();
        turns.retire_input("steer-input");
        assert!(!turns.latest_turn_completed(), "{turns:?}");
        assert_eq!(turns.completed, 0, "the live turn is not finished");

        turns.finish(FinishedTurn::Inputs(&["turn-input".to_owned()]));
        assert!(turns.latest_turn_completed(), "{turns:?}");
        assert!(
            turns.inputs.is_empty() && turns.retired.is_empty(),
            "{turns:?}"
        );
    }

    #[test]
    fn a_failed_input_with_nothing_live_finishes_at_once() {
        let mut turns = codex_turns_with_a_refused_steer();
        turns.finish(FinishedTurn::Inputs(&["turn-input".to_owned()]));
        turns.retire_input("steer-input");
        assert!(turns.latest_turn_completed(), "{turns:?}");
    }

    /// A busy mark whose input has not reached the session loop yet has no
    /// ledger entry; retiring an older input must not step over it.
    #[test]
    fn retiring_an_input_does_not_finish_a_newer_busy_mark() {
        let mut turns = codex_turns_with_a_refused_steer();
        turns.finish(FinishedTurn::Inputs(&["turn-input".to_owned()]));
        turns.started += 1;
        turns.retire_input("steer-input");
        assert_eq!(turns.completed, 3, "{turns:?}");
        assert!(!turns.latest_turn_completed(), "{turns:?}");
    }

    #[test]
    fn a_codex_completion_for_unrecorded_inputs_finishes_every_turn() {
        let mut turns = codex_turns_with_a_refused_steer();
        turns.finish(FinishedTurn::Inputs(&["never-recorded".to_owned()]));
        assert!(turns.latest_turn_completed(), "{turns:?}");
    }

    #[test]
    fn who_sent_a_message_stays_above_what_archductor_puts_before_it() {
        use crate::message_sender::Sender;
        let line = "[Archductor] Sent by agent: unknown";
        let marked = Sender::UnknownAgent.mark("Fix auth");
        let first = compose_first_turn_input(Some("Be brief."), &marked, true);
        assert_eq!(first, format!("{line}\n\nBe brief.\n\nFix auth"));
        let recovered = compose_recovered_thread_input(Some("Before"), &first);
        assert!(
            recovered.starts_with(&format!("{line}\n\nBefore\n\n")),
            "{recovered}"
        );
        assert_eq!(recovered.matches(line).count(), 1);

        let go_on = crate::turn_stop::CONTINUE_INPUT;
        assert_eq!(
            compose_first_turn_input(None, go_on, false),
            format!("[Archductor] Sent automatically\n\n{go_on}")
        );
        let watch = "[Archductor watch] You are no longer monitoring anything.";
        assert_eq!(
            compose_first_turn_input(Some("Be brief."), watch, true),
            format!("[Archductor] Sent automatically\n\nBe brief.\n\n{watch}")
        );
    }

    #[test]
    fn general_prompt_is_hidden_prefix_only_on_first_turn() {
        assert_eq!(
            compose_first_turn_input(Some("Keep changes focused."), "Fix auth", true),
            "Keep changes focused.\n\nFix auth"
        );
        assert_eq!(
            compose_first_turn_input(Some("Keep changes focused."), "Run tests", false),
            "Run tests"
        );
    }

    #[test]
    fn recovered_thread_context_is_hidden_prefix_for_provider_input() {
        assert_eq!(compose_recovered_thread_input(None, "continue"), "continue");
        assert_eq!(
            compose_recovered_thread_input(Some("prior context"), "continue"),
            "prior context\n\nCurrent user message:\ncontinue"
        );
    }

    #[test]
    fn provider_echoes_do_not_persist_as_visible_user_messages() {
        assert!(!should_persist_provider_native_event(
            ProviderEventKind::UserInput
        ));
        assert!(should_persist_provider_native_event(
            ProviderEventKind::AssistantOutput
        ));
    }

    #[test]
    fn a_shell_in_use_is_looked_at_every_few_milliseconds_and_an_idle_one_is_not() {
        let start = Instant::now();
        let mut pace = PtyLoopPace::new(SessionKind::SHELL, start);
        assert_eq!(pace.wait(start), PtyLoopPace::SLOW);

        pace.touch(start);
        assert_eq!(pace.wait(start), PtyLoopPace::QUICK);
        let almost = start + PtyLoopPace::BUSY - Duration::from_millis(1);
        assert_eq!(pace.wait(almost), PtyLoopPace::QUICK);
        assert_eq!(pace.wait(start + PtyLoopPace::BUSY), PtyLoopPace::SLOW);
    }

    #[test]
    fn a_shell_in_use_still_writes_to_the_database_on_the_slow_pass() {
        let start = Instant::now();
        let mut pace = PtyLoopPace::new(SessionKind::SHELL, start);
        pace.touch(start);
        assert!(!pace.keeping_due(start + PtyLoopPace::QUICK));
        assert!(pace.keeping_due(start + PtyLoopPace::SLOW));
        // Counted from the pass that kept, not from the start.
        assert!(!pace.keeping_due(start + PtyLoopPace::SLOW + PtyLoopPace::QUICK));
        assert!(pace.keeping_due(start + PtyLoopPace::SLOW * 2));
    }

    #[test]
    fn an_agent_in_a_terminal_keeps_the_slow_pass_and_keeps_on_every_one() {
        let start = Instant::now();
        let mut pace = PtyLoopPace::new(SessionKind::CODEX, start);
        pace.touch(start);
        assert_eq!(pace.wait(start), PtyLoopPace::SLOW);
        assert!(pace.keeping_due(start));
        assert!(pace.keeping_due(start + Duration::from_millis(1)));
    }

    /// A key typed into a shell is on the screen well inside the slow pass.
    /// Before the loop paced itself, the echo waited out a whole 100ms sleep
    /// every time, so no key could beat that; the best of several does now.
    #[cfg(unix)]
    #[test]
    fn a_key_typed_into_a_shell_is_echoed_without_waiting_out_the_slow_pass() {
        let temp = tempfile::tempdir().unwrap();
        let store = seeded_workspace_store(temp.path());
        let thread = store
            .create_chat_thread("berlin", "shell", "Shell", None)
            .unwrap();
        let launch = store.session_launch("berlin", SessionKind::SHELL).unwrap();
        // `cat` on a terminal: the line discipline echoes each key at once.
        let pty = PtySession::spawn(
            PathBuf::from("/bin/cat"),
            Vec::new(),
            temp.path(),
            Vec::new(),
            24,
            80,
        )
        .unwrap();
        let pid = pty.process_id().unwrap();
        let process = store
            .record_session_process_for_thread("berlin", thread.id, &launch, pid)
            .unwrap();
        let snapshot = Arc::new(Mutex::new(running_session_snapshot(
            process.id,
            thread.id,
            "berlin".to_owned(),
            SessionKind::SHELL,
            pid,
            true,
        )));
        let (command_tx, command_rx) = mpsc::channel();
        let (event_tx, event_rx) = mpsc::channel();
        let db_path = temp.path().join("state.db");
        let logs_dir = temp.path().join("logs");
        let snapshot_for_loop = Arc::clone(&snapshot);
        let loop_thread = thread::spawn(move || {
            run_session_loop(
                db_path,
                logs_dir,
                snapshot_for_loop,
                controller_for_kind(SessionKind::SHELL),
                ManagedSessionConnection::Live(pty),
                command_rx,
                event_tx,
            )
        });
        recv_archcar_event_until(
            &event_rx,
            |event| matches!(event, ArchcarEvent::SessionStarted { session_id, .. } if *session_id == process.id),
        );

        let mut typed = String::new();
        let mut best = Duration::MAX;
        for key in ["a", "b", "c", "d", "e"] {
            // Idle between keys, so each one starts from the slow pass.
            thread::sleep(PtyLoopPace::BUSY + PtyLoopPace::SLOW);
            typed.push_str(key);
            let sent = Instant::now();
            command_tx
                .send(SessionCommand::SendInput {
                    input: key.to_owned(),
                    visible_input: None,
                    kind: ArchcarInputKind::RawTerminal,
                    delivery: ArchcarInputDelivery::Immediate,
                    ack: None,
                })
                .unwrap();
            let deadline = sent + Duration::from_secs(5);
            while !snapshot.lock().unwrap().screen.contains(&typed) {
                assert!(
                    Instant::now() < deadline,
                    "{typed:?} never reached the screen"
                );
                let _ = event_rx.recv_timeout(Duration::from_millis(1));
            }
            best = best.min(sent.elapsed());
        }
        assert!(
            best < PtyLoopPace::SLOW * 4 / 5,
            "the quickest echo took {best:?}"
        );

        command_tx.send(SessionCommand::Kill(None)).unwrap();
        loop_thread.join().unwrap();
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn raw_terminal_write_failure_emits_error_and_terminates_session() {
        let temp = tempfile::tempdir().unwrap();
        let store = seeded_workspace_store(temp.path());
        let thread = store
            .create_chat_thread("berlin", "shell", "Shell", None)
            .unwrap();
        let launch = store.session_launch("berlin", SessionKind::SHELL).unwrap();
        let mut child = ProcessCommand::new("sleep").arg("30").spawn().unwrap();
        let process = store
            .record_session_process_for_thread("berlin", thread.id, &launch, child.id())
            .unwrap();
        let write = fs::OpenOptions::new()
            .write(true)
            .open("/dev/full")
            .unwrap();
        let connection = ManagedSessionConnection::Reattached {
            write,
            output: Arc::new(Mutex::new(String::new())),
            read_cursor: 0,
            pid: child.id(),
        };
        let snapshot = Arc::new(Mutex::new(running_session_snapshot(
            process.id,
            thread.id,
            "berlin".to_owned(),
            SessionKind::SHELL,
            child.id(),
            true,
        )));
        let (command_tx, command_rx) = mpsc::channel();
        let (event_tx, event_rx) = mpsc::channel();
        let db_path = temp.path().join("state.db");
        let logs_dir = temp.path().join("logs");
        let snapshot_for_loop = Arc::clone(&snapshot);
        let loop_thread = thread::spawn(move || {
            run_session_loop(
                db_path,
                logs_dir,
                snapshot_for_loop,
                controller_for_kind(SessionKind::SHELL),
                connection,
                command_rx,
                event_tx,
            )
        });

        recv_archcar_event_until(
            &event_rx,
            |event| matches!(event, ArchcarEvent::SessionStarted { session_id, .. } if *session_id == process.id),
        );
        command_tx
            .send(SessionCommand::SendInput {
                input: "raw".to_owned(),
                visible_input: None,
                kind: ArchcarInputKind::RawTerminal,
                delivery: ArchcarInputDelivery::Immediate,
                ack: None,
            })
            .unwrap();

        recv_archcar_event_until(
            &event_rx,
            |event| matches!(event, ArchcarEvent::SessionError { session_id, message, .. } if *session_id == Some(process.id) && message.contains("Raw terminal input failed")),
        );
        loop_thread.join().unwrap();
        let _ = child.wait();
        let exited = store.get_process_record(process.id).unwrap();
        assert_eq!(exited.status, ProcessStatus::Exited);
    }

    /// A codex session restored for a queued drain is served by the PTY loop
    /// with its original kind; a failed write must not leave the busy mark
    /// the drain set in place.
    #[cfg(target_os = "linux")]
    #[test]
    fn queued_send_input_write_failure_on_pty_loop_resolves_off_running() {
        let temp = tempfile::tempdir().unwrap();
        let store = seeded_workspace_store(temp.path());
        let thread = store
            .create_chat_thread("berlin", "codex", "Codex", None)
            .unwrap();
        let launch = store.session_launch("berlin", SessionKind::CODEX).unwrap();
        let mut child = ProcessCommand::new("sleep").arg("30").spawn().unwrap();
        let process = store
            .record_session_process_for_thread("berlin", thread.id, &launch, child.id())
            .unwrap();
        let write = fs::OpenOptions::new()
            .write(true)
            .open("/dev/full")
            .unwrap();
        let connection = ManagedSessionConnection::Reattached {
            write,
            output: Arc::new(Mutex::new(String::new())),
            read_cursor: 0,
            pid: child.id(),
        };
        let snapshot = Arc::new(Mutex::new(running_session_snapshot(
            process.id,
            thread.id,
            "berlin".to_owned(),
            SessionKind::CODEX,
            child.id(),
            true,
        )));
        let (command_tx, command_rx) = mpsc::channel();
        let (event_tx, event_rx) = mpsc::channel();
        let db_path = temp.path().join("state.db");
        let logs_dir = temp.path().join("logs");
        let snapshot_for_loop = Arc::clone(&snapshot);
        let loop_thread = thread::spawn(move || {
            run_session_loop(
                db_path,
                logs_dir,
                snapshot_for_loop,
                controller_for_kind(SessionKind::CODEX),
                connection,
                command_rx,
                event_tx,
            )
        });

        recv_archcar_event_until(
            &event_rx,
            |event| matches!(event, ArchcarEvent::SessionStarted { session_id, .. } if *session_id == process.id),
        );
        // What the server's queue drain marks on a codex/claude snapshot
        // right before it hands the input to the session loop.
        {
            let mut state = snapshot.lock().unwrap();
            state.ready = false;
            state.runtime_state = AgentSessionState::Running;
        }
        command_tx
            .send(SessionCommand::SendInput {
                input: "run the tests".to_owned(),
                visible_input: None,
                kind: ArchcarInputKind::User,
                delivery: ArchcarInputDelivery::Auto,
                ack: None,
            })
            .unwrap();

        recv_archcar_event_until(
            &event_rx,
            |event| matches!(event, ArchcarEvent::SessionError { session_id, .. } if *session_id == Some(process.id)),
        );
        {
            let state = snapshot.lock().unwrap();
            assert_eq!(state.runtime_state, AgentSessionState::Failed);
            assert!(!state.ready);
        }

        command_tx.send(SessionCommand::Kill(None)).unwrap();
        drop(command_tx);
        loop_thread.join().unwrap();
        let _ = child.wait();
    }

    /// The claude stream loop's write-failure exit: the queue row the drain
    /// claimed for the input goes back to the head of the queue, and the
    /// thread does not show a message the agent never got.
    #[cfg(target_os = "linux")]
    #[test]
    fn queued_input_returns_to_the_queue_when_the_claude_stream_write_fails() {
        let temp = tempfile::tempdir().unwrap();
        let store = seeded_workspace_store(temp.path());
        let thread = store
            .create_chat_thread("berlin", "claude", "Claude", None)
            .unwrap();
        // A transport that closed its stdin: every write to it fails.
        let mut child = ProcessCommand::new("bash")
            .args(["-c", "exec 0<&-; exec sleep 30"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let pid = child.id();
        let stdin = child.stdin.take().unwrap();
        let stdout = child.stdout.take().unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while fs::read_link(format!("/proc/{pid}/fd/0")).is_ok() {
            assert!(
                std::time::Instant::now() < deadline,
                "the transport never closed its stdin"
            );
            thread::sleep(Duration::from_millis(10));
        }
        let process = record_thread_session_with_port_and_pid(&store, &thread, 43993, pid);
        let connection = ProviderProcessConnection {
            child,
            stdin,
            stdout_rx: spawn_stdout_line_reader(stdout),
            next_read_line: 0,
            native_thread_id: None,
            program: PathBuf::from("bash"),
            env: Vec::new(),
            cwd: PathBuf::from("/tmp/workspace"),
            model: Some("claude-sonnet-fixture".to_owned()),
            approval_policy: None,
            reasoning_mode: None,
            effort_mode: None,
            personality: None,
            fast_mode: false,
            pending_recovery_context: None,
        };
        let snapshot = Arc::new(Mutex::new(running_session_snapshot(
            process.id,
            thread.id,
            "berlin".to_owned(),
            SessionKind::CLAUDE,
            pid,
            false,
        )));
        let snapshot_for_loop = Arc::clone(&snapshot);
        let (command_tx, command_rx) = mpsc::channel();
        let (event_tx, event_rx) = mpsc::channel();
        let db_path = temp.path().join("state.db");
        let loop_thread = thread::spawn(move || {
            run_claude_stream_session_loop(
                db_path,
                snapshot_for_loop,
                connection,
                command_rx,
                event_tx,
            )
        });
        recv_archcar_event_until(
            &event_rx,
            |event| matches!(event, ArchcarEvent::SessionReady { session_id, .. } if *session_id == process.id),
        );

        // What the server's queue drain does: claim the row, mark the
        // session busy, hand the input over with its claim.
        let queued = store
            .enqueue_chat_input(
                thread.id,
                "run the tests",
                None,
                ArchcarInputKind::User,
                SessionKind::CLAUDE,
            )
            .unwrap();
        let claimed = store
            .claim_next_queued_chat_input(thread.id)
            .unwrap()
            .unwrap();
        assert_eq!(claimed.id, queued.id);
        mark_session_busy_for_input(&mut snapshot.lock().unwrap());
        command_tx
            .send(SessionCommand::SendQueuedInput {
                claim: claimed.clone(),
                delivery: ArchcarInputDelivery::Auto,
            })
            .unwrap();

        recv_archcar_event_until(
            &event_rx,
            |event| matches!(event, ArchcarEvent::SessionError { session_id, message, .. } if *session_id == Some(process.id) && message.contains("Claude stream input failed")),
        );
        assert_eq!(
            snapshot.lock().unwrap().runtime_state,
            AgentSessionState::Failed
        );
        let remaining = store.list_queued_chat_inputs(thread.id).unwrap();
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].id, queued.id);
        assert_eq!(remaining[0].input, "run the tests");
        assert!(store
            .list_chat_messages(thread.id)
            .unwrap()
            .iter()
            .all(|message| message.content != "run the tests"));

        let _ = command_tx.send(SessionCommand::Kill(None));
        drop(command_tx);
        loop_thread.join().unwrap();
    }

    /// A real Claude first turn, with a general prompt configured, must
    /// persist its raw composer text in the durable row -- not the
    /// first-turn-composed text (general prompt prepended) that goes out
    /// over the wire. Otherwise a later recovery that falls through to the
    /// exit sweep (reclaim_unsettled_session_inputs, which replays whatever
    /// this row holds) hands a replacement session text that will have
    /// compose_first_turn_input applied to it again, doubling the prompt.
    /// (Greptile P2 on PR #293, session.rs:5635 -- this drives the real send
    /// path end to end rather than constructing the row by hand, so a
    /// future regression at either call site is caught here.)
    #[cfg(target_os = "linux")]
    #[test]
    fn claude_first_turn_persists_raw_input_not_the_general_prompt_prefix() {
        let temp = tempfile::tempdir().unwrap();
        let store = seeded_workspace_store(temp.path());
        // Configured after `seeded_workspace_store` creates the repo at
        // `<root>/demo`, before the session starts -- `resolved_general_prompt`
        // reads this file fresh on every send.
        let repo_path = temp.path().join("demo");
        std::fs::create_dir_all(repo_path.join(".archductor")).unwrap();
        std::fs::write(
            repo_path.join(".archductor/settings.local.toml"),
            "[prompts]\ngeneral = \"Keep changes focused.\"\n",
        )
        .unwrap();
        let thread = store
            .create_chat_thread("berlin", "claude", "Claude", None)
            .unwrap();
        // A transport that actually accepts writes, unlike the write-failure
        // fixture above: `cat` just echoes whatever it is given back out.
        let mut child = ProcessCommand::new("cat")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let pid = child.id();
        let stdin = child.stdin.take().unwrap();
        let stdout = child.stdout.take().unwrap();
        let process = record_thread_session_with_port_and_pid(&store, &thread, 43997, pid);
        let connection = ProviderProcessConnection {
            child,
            stdin,
            stdout_rx: spawn_stdout_line_reader(stdout),
            next_read_line: 0,
            native_thread_id: None,
            program: PathBuf::from("cat"),
            env: Vec::new(),
            cwd: PathBuf::from("/tmp/workspace"),
            model: Some("claude-sonnet-fixture".to_owned()),
            approval_policy: None,
            reasoning_mode: None,
            effort_mode: None,
            personality: None,
            fast_mode: false,
            pending_recovery_context: None,
        };
        let snapshot = Arc::new(Mutex::new(running_session_snapshot(
            process.id,
            thread.id,
            "berlin".to_owned(),
            SessionKind::CLAUDE,
            pid,
            false,
        )));
        let snapshot_for_loop = Arc::clone(&snapshot);
        let (command_tx, command_rx) = mpsc::channel();
        let (event_tx, event_rx) = mpsc::channel();
        let db_path = temp.path().join("state.db");
        let runtime_store = RuntimeSessionStore::new(db_path.clone());
        let loop_event_tx = event_tx.clone();
        let loop_thread = thread::spawn(move || {
            run_claude_stream_session_loop(
                db_path,
                snapshot_for_loop,
                connection,
                command_rx,
                loop_event_tx,
            )
        });
        recv_archcar_event_until(
            &event_rx,
            |event| matches!(event, ArchcarEvent::SessionReady { session_id, .. } if *session_id == process.id),
        );

        command_tx
            .send(SessionCommand::SendInput {
                input: "Fix auth".to_owned(),
                visible_input: None,
                kind: ArchcarInputKind::User,
                delivery: ArchcarInputDelivery::Immediate,
                ack: None,
            })
            .unwrap();

        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        let row = loop {
            let unsettled = runtime_store.unsettled_provider_inputs(process.id).unwrap();
            if let Some(row) = unsettled.into_iter().next() {
                break row;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "timed out waiting for the first turn to persist a provider input row"
            );
            thread::sleep(Duration::from_millis(10));
        };
        assert_eq!(
            compose_first_turn_input(Some("Keep changes focused."), "Fix auth", true),
            "Keep changes focused.\n\nFix auth",
            "fixture sanity: the prefix this general prompt adds is non-empty"
        );
        assert_eq!(
            row.provider_input, "Fix auth",
            "the durable row must hold the composer's raw text, not \
             compose_first_turn_input's general-prompt-prefixed text"
        );

        // The session dies before the agent answers; the exit sweep must
        // replay this row's raw text once, not the composed text that would
        // double the prompt on redelivery.
        let started = running_session_snapshot(
            process.id,
            thread.id,
            "berlin".to_owned(),
            SessionKind::CLAUDE,
            pid,
            false,
        );
        reclaim_unsettled_session_inputs(
            &runtime_store,
            &event_tx,
            &started,
            "the agent's transport exited before this input was answered",
            &[],
            None,
        );
        assert_eq!(queued_texts(&store, thread.id), ["Fix auth"]);

        let _ = command_tx.send(SessionCommand::Kill(None));
        drop(command_tx);
        loop_thread.join().unwrap();
    }

    /// A kill has to take the agent's tool shells with it and say so. Claude
    /// starts each Bash tool in a process group of its own, so the old leader
    /// SIGKILL left them running, answered before anything died, and recorded
    /// the session as `exited` like a crash.
    #[cfg(unix)]
    #[test]
    fn claude_kill_stops_the_whole_tree_and_answers_after_the_exit_is_recorded() {
        let temp = tempfile::tempdir().unwrap();
        let store = seeded_workspace_store(temp.path());
        let thread = store
            .create_chat_thread("berlin", "claude", "Claude", None)
            .unwrap();
        let pidfile = temp.path().join("tool-shell.pid");
        // A stand-in for claude: a "tool shell" in a process group of its own
        // (job control on), then `cat` holding the transport open.
        let script = format!(
            "set -m; sh -c 'echo $$ > {}; exec sleep 60' & exec cat",
            pidfile.display()
        );
        let mut command = ProcessCommand::new("bash");
        command
            .args(["-c", &script])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped());
        crate::platform::configure_new_process_group(&mut command);
        let mut child = command.spawn().unwrap();
        let pid = child.id();
        let stdin = child.stdin.take().unwrap();
        let stdout = child.stdout.take().unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        let tool_shell: u32 = loop {
            if let Some(pid) = fs::read_to_string(&pidfile)
                .ok()
                .and_then(|text| text.trim().parse().ok())
            {
                break pid;
            }
            assert!(Instant::now() < deadline, "the tool shell never started");
            thread::sleep(Duration::from_millis(20));
        };
        let process = record_thread_session_with_port_and_pid(&store, &thread, 43979, pid);
        let connection = ProviderProcessConnection {
            child,
            stdin,
            stdout_rx: spawn_stdout_line_reader(stdout),
            next_read_line: 0,
            native_thread_id: None,
            program: PathBuf::from("bash"),
            env: Vec::new(),
            cwd: PathBuf::from("/tmp/workspace"),
            model: Some("claude-sonnet-fixture".to_owned()),
            approval_policy: None,
            reasoning_mode: None,
            effort_mode: None,
            personality: None,
            fast_mode: false,
            pending_recovery_context: None,
        };
        let snapshot = Arc::new(Mutex::new(running_session_snapshot(
            process.id,
            thread.id,
            "berlin".to_owned(),
            SessionKind::CLAUDE,
            pid,
            false,
        )));
        let snapshot_for_loop = Arc::clone(&snapshot);
        let (command_tx, command_rx) = mpsc::channel();
        let (event_tx, event_rx) = mpsc::channel();
        let db_path = temp.path().join("state.db");
        let loop_thread = thread::spawn(move || {
            run_claude_stream_session_loop(
                db_path,
                snapshot_for_loop,
                connection,
                command_rx,
                event_tx,
            )
        });
        recv_archcar_event_until(
            &event_rx,
            |event| matches!(event, ArchcarEvent::SessionReady { session_id, .. } if *session_id == process.id),
        );
        assert!(crate::platform::process_alive(tool_shell));

        let (reply_tx, reply_rx) = mpsc::channel();
        let (duplicate_tx, duplicate_rx) = mpsc::channel();
        command_tx
            .send(SessionCommand::Kill(Some(reply_tx)))
            .unwrap();
        command_tx
            .send(SessionCommand::Kill(Some(duplicate_tx)))
            .unwrap();
        let outcome = reply_rx
            .recv_timeout(Duration::from_secs(10))
            .expect("the kill was never answered")
            .expect("the kill failed");
        let duplicate = duplicate_rx
            .recv_timeout(Duration::from_secs(10))
            .expect("the duplicate kill was never answered")
            .expect("the duplicate kill failed");
        assert_eq!(outcome, duplicate);

        assert_eq!(outcome.pid, pid);
        assert!(
            outcome.tree.signalled.contains(&tool_shell),
            "the tool shell was never signalled: {:?}",
            outcome.tree.signalled
        );
        assert!(
            outcome.tree.survivors.is_empty(),
            "{:?}",
            outcome.tree.survivors
        );
        assert!(
            !crate::platform::process_alive(tool_shell),
            "the tool shell outlived the kill"
        );
        // Answered after the exit was recorded, and recorded as a stop.
        assert_eq!(snapshot.lock().unwrap().status, ProcessStatus::Stopped);
        assert_eq!(
            store.get_process_record(process.id).unwrap().status,
            ProcessStatus::Stopped
        );
        recv_archcar_event_until(
            &event_rx,
            |event| matches!(event, ArchcarEvent::SessionExited { session_id, .. } if *session_id == process.id),
        );
        drop(command_tx);
        loop_thread.join().unwrap();
    }

    #[test]
    fn failed_kill_persistence_does_not_mark_snapshot_stopped() {
        let temp = tempfile::tempdir().unwrap();
        let store = seeded_workspace_store(temp.path());
        let thread = store
            .create_chat_thread("berlin", "claude", "Claude", None)
            .unwrap();
        let process = record_thread_session_with_port_and_pid(&store, &thread, 43979, 12345);
        let database = rusqlite::Connection::open(temp.path().join("state.db")).unwrap();
        database
            .execute_batch(
                "CREATE TRIGGER reject_stop BEFORE UPDATE ON processes
                 BEGIN SELECT RAISE(FAIL, 'fixture rejected stop'); END;",
            )
            .unwrap();
        let snapshot = Arc::new(Mutex::new(running_session_snapshot(
            process.id,
            thread.id,
            "berlin".to_owned(),
            SessionKind::CLAUDE,
            12345,
            false,
        )));
        let runtime_store = RuntimeSessionStore::new(temp.path().join("state.db"));

        let recorded = record_session_end(&runtime_store, &snapshot, process.id, None, true);
        let (reply, receiver) = mpsc::channel();
        let (duplicate, duplicate_receiver) = mpsc::channel();
        let (command_tx, command_rx) = mpsc::channel();
        command_tx
            .send(SessionCommand::Kill(Some(duplicate)))
            .unwrap();
        let pending = PendingKill {
            replies: vec![reply],
            pid: 12345,
            tree: Default::default(),
            error: None,
        };
        let (event_tx, _event_rx) = mpsc::channel();
        answer_session_kill(
            Some(pending),
            None,
            recorded,
            command_rx,
            temp.path().join("state.db"),
            event_tx,
        );
        let error = receiver.recv().unwrap().unwrap_err();
        assert!(error.contains("fixture rejected stop"), "{error}");
        assert_eq!(duplicate_receiver.recv().unwrap().unwrap_err(), error);
        let (late_reply, late_receiver) = mpsc::channel();
        command_tx
            .send(SessionCommand::Kill(Some(late_reply)))
            .unwrap();
        assert_eq!(late_receiver.recv().unwrap().unwrap_err(), error);

        assert_eq!(snapshot.lock().unwrap().status, ProcessStatus::Running);
        assert_eq!(
            store.get_process_record(process.id).unwrap().status,
            ProcessStatus::Running
        );
    }

    #[test]
    fn late_kill_waiter_gets_the_first_completed_outcome() {
        let (command_tx, command_rx) = mpsc::channel();
        let (reply, receiver) = mpsc::channel();
        let (event_tx, _event_rx) = mpsc::channel();
        let pending = PendingKill {
            replies: vec![reply],
            pid: 12345,
            tree: crate::platform::TreeKillReport {
                signalled: vec![12345],
                survivors: Vec::new(),
                forced: false,
            },
            error: None,
        };
        answer_session_kill(
            Some(pending),
            Some(0),
            Ok(()),
            command_rx,
            PathBuf::new(),
            event_tx,
        );
        let first = receiver
            .recv_timeout(Duration::from_secs(1))
            .unwrap()
            .unwrap();
        let (late_reply, late_receiver) = mpsc::channel();
        command_tx
            .send(SessionCommand::Kill(Some(late_reply)))
            .unwrap();
        assert_eq!(
            late_receiver
                .recv_timeout(Duration::from_secs(1))
                .unwrap()
                .unwrap(),
            first
        );
    }

    #[test]
    fn incomplete_kill_does_not_record_an_exited_leader_as_stopped() {
        let temp = tempfile::tempdir().unwrap();
        let store = seeded_workspace_store(temp.path());
        let thread = store
            .create_chat_thread("berlin", "claude", "Claude", None)
            .unwrap();
        let process = record_thread_session_with_port_and_pid(&store, &thread, 43979, 12345);
        let snapshot = Arc::new(Mutex::new(running_session_snapshot(
            process.id,
            thread.id,
            "berlin".to_owned(),
            SessionKind::CLAUDE,
            12345,
            false,
        )));
        let pending = Some(PendingKill {
            replies: Vec::new(),
            pid: 12345,
            tree: crate::platform::TreeKillReport {
                signalled: vec![12345],
                survivors: vec![12346],
                forced: false,
            },
            error: Some("tree termination incomplete".to_owned()),
        });
        let runtime_store = RuntimeSessionStore::new(temp.path().join("state.db"));
        assert_eq!(
            record_session_end_after_kill(
                &runtime_store,
                &snapshot,
                process.id,
                None,
                pending.as_ref()
            ),
            Err("tree termination incomplete".to_owned())
        );
        assert_eq!(snapshot.lock().unwrap().status, ProcessStatus::Exited);
        assert_eq!(
            snapshot.lock().unwrap().runtime_state,
            AgentSessionState::Failed
        );
        assert_eq!(
            store.get_process_record(process.id).unwrap().status,
            ProcessStatus::Exited
        );
    }

    #[test]
    fn failed_kill_preserves_other_commands_and_unverified_survivors() {
        let (first_tx, first_rx) = mpsc::channel();
        let (duplicate_tx, duplicate_rx) = mpsc::channel();
        let (command_tx, command_rx) = mpsc::channel();
        command_tx
            .send(SessionCommand::Resize { rows: 30, cols: 80 })
            .unwrap();
        command_tx
            .send(SessionCommand::Kill(Some(duplicate_tx)))
            .unwrap();
        let mut pending = Some(PendingKill {
            replies: vec![first_tx],
            pid: 12345,
            tree: crate::platform::TreeKillReport {
                signalled: vec![12345],
                survivors: vec![12345, 12346],
                forced: false,
            },
            error: Some("incomplete discovery".to_owned()),
        });
        let mut failed = None;
        let mut deferred = VecDeque::new();
        finish_kill_attempt(&mut pending, &mut failed, &command_rx, &mut deferred);
        assert!(pending.is_none());
        assert_eq!(
            first_rx.recv().unwrap(),
            Err("incomplete discovery".to_owned())
        );
        assert_eq!(
            duplicate_rx.recv().unwrap(),
            Err("incomplete discovery".to_owned())
        );
        assert!(matches!(
            deferred.pop_front(),
            Some(SessionCommand::Resize { rows: 30, cols: 80 })
        ));
        let (retry_tx, retry_rx) = mpsc::channel();
        pending = Some(PendingKill {
            replies: vec![retry_tx],
            pid: 12345,
            tree: crate::platform::TreeKillReport {
                signalled: vec![12345],
                survivors: Vec::new(),
                forced: false,
            },
            error: None,
        });
        finish_kill_attempt(&mut pending, &mut failed, &command_rx, &mut deferred);
        assert!(pending.is_none());
        assert!(retry_rx.recv().unwrap().unwrap_err().contains("12346"));
        assert_eq!(failed.unwrap().tree.survivors, vec![12346]);
    }

    #[cfg(unix)]
    #[test]
    fn failed_kill_coalesces_concurrent_requests_and_allows_a_later_retry() {
        const FIXTURE: &str = "ARCHDUCTOR_SESSION_KILL_RETRY_FIXTURE";
        if let Some(directory) = std::env::var_os(FIXTURE) {
            use std::os::fd::OwnedFd;

            struct ChildGuard(Child);
            impl Drop for ChildGuard {
                fn drop(&mut self) {
                    if matches!(self.0.try_wait(), Ok(None)) {
                        let _ = self.0.kill();
                    }
                    let _ = self.0.wait();
                }
            }

            let directory = PathBuf::from(directory);
            let temp = tempfile::tempdir().unwrap();
            let store = seeded_workspace_store(temp.path());
            let thread = store
                .create_chat_thread("berlin", "shell", "Shell", None)
                .unwrap();
            let launch = store.session_launch("berlin", SessionKind::SHELL).unwrap();
            let mut command = ProcessCommand::new("/bin/cat");
            command.stdin(Stdio::piped()).stdout(Stdio::null());
            crate::platform::configure_new_process_group(&mut command);
            let mut child = ChildGuard(command.spawn().unwrap());
            let pid = child.0.id();
            let write = fs::File::from(OwnedFd::from(child.0.stdin.take().unwrap()));
            let process = store
                .record_session_process_for_thread("berlin", thread.id, &launch, pid)
                .unwrap();
            let snapshot = Arc::new(Mutex::new(running_session_snapshot(
                process.id,
                thread.id,
                "berlin".to_owned(),
                SessionKind::SHELL,
                pid,
                true,
            )));
            let connection = ManagedSessionConnection::Reattached {
                write,
                output: Arc::new(Mutex::new(String::new())),
                read_cursor: 0,
                pid,
            };
            let (command_tx, command_rx) = mpsc::channel();
            let (event_tx, event_rx) = mpsc::channel();
            let loop_thread = thread::spawn(move || {
                run_session_loop(
                    temp.path().join("state.db"),
                    temp.path().join("logs"),
                    snapshot,
                    controller_for_kind(SessionKind::SHELL),
                    connection,
                    command_rx,
                    event_tx,
                )
            });
            recv_archcar_event_until(&event_rx, |event| {
                matches!(event, ArchcarEvent::SessionStarted { .. })
            });
            let (first_tx, first_rx) = mpsc::channel();
            command_tx
                .send(SessionCommand::Kill(Some(first_tx)))
                .unwrap();
            let deadline = Instant::now() + Duration::from_secs(5);
            while !directory.join("started").exists() {
                assert!(Instant::now() < deadline, "discovery never started");
                thread::sleep(Duration::from_millis(10));
            }
            let (duplicate_tx, duplicate_rx) = mpsc::channel();
            command_tx
                .send(SessionCommand::Kill(Some(duplicate_tx)))
                .unwrap();
            fs::write(directory.join("release"), "").unwrap();
            let first = first_rx
                .recv_timeout(Duration::from_secs(5))
                .unwrap()
                .unwrap_err();
            assert_eq!(
                duplicate_rx
                    .recv_timeout(Duration::from_secs(5))
                    .unwrap()
                    .unwrap_err(),
                first
            );
            assert_eq!(
                fs::read_to_string(directory.join("attempts"))
                    .unwrap()
                    .lines()
                    .count(),
                1
            );
            assert!(child.0.try_wait().unwrap().is_none());
            fs::write(directory.join("allow"), "").unwrap();
            let (retry_tx, retry_rx) = mpsc::channel();
            command_tx
                .send(SessionCommand::Kill(Some(retry_tx)))
                .unwrap();
            let outcome = retry_rx
                .recv_timeout(Duration::from_secs(10))
                .unwrap()
                .unwrap();
            assert_eq!(outcome.pid, pid);
            assert!(outcome.tree.survivors.is_empty());
            assert_eq!(
                store.get_process_record(process.id).unwrap().status,
                ProcessStatus::Stopped
            );
            drop(command_tx);
            loop_thread.join().unwrap();
            return;
        }

        use std::os::unix::fs::PermissionsExt;
        let directory = tempfile::tempdir().unwrap();
        let ps = directory.path().join("ps");
        fs::write(&ps, "#!/bin/sh\nif [ \"$1\" = -axo ] && [ ! -e \"$ARCHDUCTOR_SESSION_KILL_RETRY_FIXTURE/allow\" ]; then\n  : > \"$ARCHDUCTOR_SESSION_KILL_RETRY_FIXTURE/started\"\n  while [ ! -e \"$ARCHDUCTOR_SESSION_KILL_RETRY_FIXTURE/release\" ]; do /bin/sleep 0.01; done\n  echo failed >> \"$ARCHDUCTOR_SESSION_KILL_RETRY_FIXTURE/attempts\"\n  exit 1\nfi\nexec /bin/ps \"$@\"\n").unwrap();
        fs::set_permissions(&ps, fs::Permissions::from_mode(0o755)).unwrap();
        let path = format!(
            "{}:{}",
            directory.path().display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let status = ProcessCommand::new(std::env::current_exe().unwrap())
            .args(["--exact", "archcar::session::tests::failed_kill_coalesces_concurrent_requests_and_allows_a_later_retry"])
            .env(FIXTURE, directory.path())
            .env("PATH", path)
            .status()
            .unwrap();
        assert!(
            status.success(),
            "disposable kill retry fixture failed: {status}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn incomplete_tree_discovery_never_falls_back_to_killing_the_provider() {
        struct Fixture(ProviderProcessConnection);
        impl Drop for Fixture {
            fn drop(&mut self) {
                let _ = self.0.child.kill();
                let _ = self.0.child.wait();
            }
        }
        let mut child = ProcessCommand::new("cat")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let pid = child.id();
        let stdin = child.stdin.take().unwrap();
        let stdout = child.stdout.take().unwrap();
        let mut fixture = Fixture(ProviderProcessConnection {
            child,
            stdin,
            stdout_rx: spawn_stdout_line_reader(stdout),
            next_read_line: 0,
            native_thread_id: None,
            program: PathBuf::from("cat"),
            env: Vec::new(),
            cwd: PathBuf::from("/tmp"),
            model: None,
            approval_policy: None,
            reasoning_mode: None,
            effort_mode: None,
            personality: None,
            fast_mode: false,
            pending_recovery_context: None,
        });
        let snapshot =
            running_session_snapshot(1, 2, "fixture".to_owned(), SessionKind::CLAUDE, pid, false);
        let fail_discovery = |pid, _| crate::platform::TreeKillReport {
            signalled: Vec::new(),
            survivors: vec![pid],
            forced: false,
        };
        let (reply, receiver) = mpsc::channel();
        let mut pending = Some(kill_provider_connection_with(
            &snapshot,
            &mut fixture.0,
            Some(reply),
            fail_discovery,
        ));
        let (duplicate, duplicate_receiver) = mpsc::channel();
        let (command_tx, command_rx) = mpsc::channel();
        command_tx
            .send(SessionCommand::Kill(Some(duplicate)))
            .unwrap();
        let mut failed = None;
        finish_kill_attempt(&mut pending, &mut failed, &command_rx, &mut VecDeque::new());
        let error = receiver.recv().unwrap().unwrap_err();
        assert!(
            error.contains("incomplete or could not be verified"),
            "{error}"
        );
        assert_eq!(duplicate_receiver.recv().unwrap().unwrap_err(), error);
        assert!(force_kill_connection_with(&mut fixture.0, fail_discovery).is_err());
        assert!(fixture.0.child.try_wait().unwrap().is_none());
    }

    /// A direct send with the same words as a queued input, ahead of it in
    /// the channel, must not take the queued input's claim: the claim travels
    /// inside the queued command, so when that handoff fails its row goes back
    /// on the queue.
    #[cfg(target_os = "linux")]
    #[test]
    fn identical_direct_send_does_not_take_a_queued_inputs_claim() {
        use std::os::fd::OwnedFd;

        let temp = tempfile::tempdir().unwrap();
        let store = seeded_workspace_store(temp.path());
        let thread = store
            .create_chat_thread("berlin", "codex", "Codex", None)
            .unwrap();
        let launch = store.session_launch("berlin", SessionKind::CODEX).unwrap();
        // Reads exactly one line, then closes its end: the first write lands,
        // every later one fails with EPIPE.
        let mut child = ProcessCommand::new("bash")
            .args([
                "-c",
                "IFS= read -r -d $'\\r' _line; exec 0<&-; exec sleep 30",
            ])
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();
        let pid = child.id();
        let write = fs::File::from(OwnedFd::from(child.stdin.take().unwrap()));
        let process = store
            .record_session_process_for_thread("berlin", thread.id, &launch, pid)
            .unwrap();
        let connection = ManagedSessionConnection::Reattached {
            write,
            output: Arc::new(Mutex::new(String::new())),
            read_cursor: 0,
            pid,
        };
        let snapshot = Arc::new(Mutex::new(running_session_snapshot(
            process.id,
            thread.id,
            "berlin".to_owned(),
            SessionKind::CODEX,
            pid,
            true,
        )));
        let (command_tx, command_rx) = mpsc::channel();
        let (event_tx, event_rx) = mpsc::channel();
        let db_path = temp.path().join("state.db");
        let logs_dir = temp.path().join("logs");
        let snapshot_for_loop = Arc::clone(&snapshot);
        let loop_thread = thread::spawn(move || {
            run_session_loop(
                db_path,
                logs_dir,
                snapshot_for_loop,
                controller_for_kind(SessionKind::CODEX),
                connection,
                command_rx,
                event_tx,
            )
        });
        recv_archcar_event_until(
            &event_rx,
            |event| matches!(event, ArchcarEvent::SessionStarted { session_id, .. } if *session_id == process.id),
        );

        store
            .enqueue_chat_input(
                thread.id,
                "run the tests",
                None,
                ArchcarInputKind::User,
                SessionKind::CODEX,
            )
            .unwrap();
        let claimed = store
            .claim_next_queued_chat_input(thread.id)
            .unwrap()
            .unwrap();
        // The same words sent directly, steering the turn: it is written.
        command_tx
            .send(SessionCommand::SendInput {
                input: claimed.input.clone(),
                visible_input: claimed.visible_input.clone(),
                kind: claimed.input_kind.clone(),
                delivery: ArchcarInputDelivery::Immediate,
                ack: None,
            })
            .unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while fs::read_link(format!("/proc/{pid}/fd/0")).is_ok() {
            assert!(
                std::time::Instant::now() < deadline,
                "the direct send never reached the session"
            );
            thread::sleep(Duration::from_millis(10));
        }
        // Then the queued input itself, whose write fails.
        command_tx
            .send(SessionCommand::SendQueuedInput {
                claim: claimed.clone(),
                delivery: ArchcarInputDelivery::Auto,
            })
            .unwrap();

        recv_archcar_event_until(
            &event_rx,
            |event| matches!(event, ArchcarEvent::SessionError { session_id, .. } if *session_id == Some(process.id)),
        );
        let remaining = store.list_queued_chat_inputs(thread.id).unwrap();
        assert_eq!(
            remaining.len(),
            1,
            "the direct send took the queued input's claim, so its failed handoff lost it"
        );
        assert_eq!(remaining[0].id, claimed.id);

        let _ = child.kill();
        let _ = child.wait();
        let _ = command_tx.send(SessionCommand::Kill(None));
        drop(command_tx);
        loop_thread.join().unwrap();
    }

    #[test]
    fn user_and_review_inputs_write_auditable_logs() {
        assert_eq!(
            format_input_audit_log("berlin", 7, "run tests", &ArchcarInputKind::User),
            "\n[user input berlin#7]\nrun tests\n[/user input]\n"
        );
        assert_eq!(
            format_input_audit_log("berlin", 7, "review body", &ArchcarInputKind::ReviewPrompt),
            "\n[staged review prompt]\nreview body\n[/staged review prompt]\n"
        );
        assert!(format_input_audit_log(
            "berlin",
            7,
            "/model gpt-5.6-sol",
            &ArchcarInputKind::ControlCommand
        )
        .is_empty());
    }

    #[test]
    fn input_audit_logs_redact_sensitive_values() {
        let log = format_input_audit_log(
            "berlin",
            7,
            "use OPENAI_API_KEY=sk-secret bearer ghp_secret --password swordfish",
            &ArchcarInputKind::User,
        );

        assert!(log.contains("[redacted]"));
        assert!(!log.contains("sk-secret"));
        assert!(!log.contains("ghp_secret"));
        assert!(!log.contains("swordfish"));
    }

    #[test]
    fn codex_outputs_use_canonical_wrappers() {
        assert_eq!(
            crate::runtime_session_store::format_session_raw_output(SessionKind::CODEX, "hello"),
            "[codex raw]\nhello\n[/codex raw]\n"
        );
        assert_eq!(
            crate::runtime_session_store::format_session_screen_output(
                SessionKind::CODEX,
                "hello\n"
            ),
            "[codex screen]\nhello\n[/codex screen]\n"
        );
        assert_eq!(
            crate::runtime_session_store::format_session_raw_output(SessionKind::SHELL, "plain"),
            "plain"
        );
        assert_eq!(
            crate::runtime_session_store::format_session_screen_output(SessionKind::SHELL, "plain"),
            "plain"
        );
    }

    #[test]
    fn runtime_provider_input_events_use_discrete_identities() {
        let first = runtime_provider_event(RuntimeProviderEventInput {
            kind: SessionKind::CODEX,
            session_id: 7,
            thread_id: 11,
            identity_suffix: Some("input-1"),
            provider_sequence: Some(1),
            phase: ProviderEventPhase::Started,
            event_kind: ProviderEventKind::UserInput,
            subtype: "user_input",
            title: "User input",
            body: "first",
        });
        let second = runtime_provider_event(RuntimeProviderEventInput {
            kind: SessionKind::CODEX,
            session_id: 7,
            thread_id: 11,
            identity_suffix: Some("input-2"),
            provider_sequence: Some(2),
            phase: ProviderEventPhase::Started,
            event_kind: ProviderEventKind::UserInput,
            subtype: "user_input",
            title: "User input",
            body: "second",
        });

        assert_ne!(first.provider_event_id, second.provider_event_id);
        assert_ne!(first.provider_item_id, second.provider_item_id);
    }

    #[test]
    fn runtime_provider_input_sequence_resumes_from_highest_persisted_sequence() {
        let temp = tempfile::tempdir().unwrap();
        let store = seeded_workspace_store(temp.path());
        let thread = store
            .create_chat_thread("berlin", "codex", "Codex", None)
            .unwrap();
        let launch = store.session_launch("berlin", SessionKind::CODEX).unwrap();
        let process = store
            .record_session_process_for_thread("berlin", thread.id, &launch, exited_child_pid())
            .unwrap();
        let db_path = temp.path().join("state.db");
        let first_runtime_store = RuntimeSessionStore::new(db_path.clone());
        append_runtime_provider_event(
            &first_runtime_store,
            runtime_provider_event(RuntimeProviderEventInput {
                kind: SessionKind::CODEX,
                session_id: process.id,
                thread_id: thread.id,
                identity_suffix: Some("input-1"),
                provider_sequence: Some(1),
                phase: ProviderEventPhase::Started,
                event_kind: ProviderEventKind::UserInput,
                subtype: "user_send",
                title: "User input",
                body: "first",
            }),
            "test_first_input",
        );
        append_runtime_provider_event(
            &first_runtime_store,
            runtime_provider_event(RuntimeProviderEventInput {
                kind: SessionKind::CODEX,
                session_id: process.id,
                thread_id: thread.id,
                identity_suffix: Some("input-3"),
                provider_sequence: Some(3),
                phase: ProviderEventPhase::Started,
                event_kind: ProviderEventKind::UserInput,
                subtype: "user_send",
                title: "User input",
                body: "third",
            }),
            "test_third_input",
        );

        let restored_runtime_store = RuntimeSessionStore::new(db_path);
        let restored_sequence = restored_runtime_store
            .max_runtime_input_provider_sequence(process.id)
            .unwrap();
        let second_suffix = user_input_identity_suffix(restored_sequence + 1);
        append_runtime_provider_event(
            &restored_runtime_store,
            runtime_provider_event(RuntimeProviderEventInput {
                kind: SessionKind::CODEX,
                session_id: process.id,
                thread_id: thread.id,
                identity_suffix: Some(&second_suffix),
                provider_sequence: Some(restored_sequence + 1),
                phase: ProviderEventPhase::Started,
                event_kind: ProviderEventKind::UserInput,
                subtype: "user_input",
                title: "User input",
                body: "second",
            }),
            "test_second_input",
        );

        assert_eq!(second_suffix, "input-4");
        assert_eq!(
            restored_runtime_store
                .max_runtime_input_provider_sequence(process.id)
                .unwrap(),
            4
        );
        assert_eq!(
            crate::provider_events::ProviderEventStore::new(temp.path().join("state.db"))
                .list_for_chat_thread(thread.id)
                .unwrap()
                .into_iter()
                .filter(|event| event.kind == ProviderEventKind::UserInput)
                .count(),
            3
        );
    }

    #[test]
    fn provider_input_local_ids_are_session_scoped() {
        assert_eq!(provider_input_local_id(7, 3), "session-7-input-3");
        assert_ne!(provider_input_local_id(1, 1), provider_input_local_id(2, 1));
    }

    #[test]
    fn provider_stderr_reaches_the_session_transcript() {
        // A provider that refuses to start explains itself on stderr and
        // exits. That used to be inherited by the daemon and land in the
        // systemd journal, so the session vanished with no visible reason:
        // `--dangerously-skip-permissions cannot be used with root/sudo` cost
        // an afternoon precisely because nothing archductor shows had it.
        let temp = tempfile::tempdir().unwrap();
        let store = seeded_workspace_store(temp.path());
        let thread = store
            .create_chat_thread("berlin", "claude", "Claude", None)
            .unwrap();
        let process = record_running_thread_session_with_port(&store, &thread, 43992);
        let db_path = temp.path().join("state.db");

        let mut child = ProcessCommand::new("sh")
            .args(["-c", "echo 'refusing to start' >&2; echo 'second line' >&2"])
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let stderr = child.stderr.take().unwrap();
        spawn_provider_stderr_reader(db_path.clone(), process.id, SessionKind::CLAUDE, stderr);
        let _ = child.wait();

        // The drain runs on its own thread and appends each line through a
        // fresh store open, so the second line lands after the first. Wait
        // for every line the assertions below need, not just the first.
        let has_every_line =
            |text: &str| text.contains("refusing to start") && text.contains("second line");
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        let recorded = loop {
            let text = std::fs::read_to_string(&process.log_path).unwrap_or_default();
            if has_every_line(&text) {
                break text;
            }
            if std::time::Instant::now() >= deadline {
                panic!("stderr lines did not all reach the transcript within 5s:\n{text}");
            }
            thread::sleep(Duration::from_millis(20));
        };

        assert!(recorded.contains("refusing to start"), "{recorded}");
        assert!(recorded.contains("second line"), "{recorded}");
    }

    /// The steer-drop case, end to end at this layer: two messages written to a
    /// transport that then died. Both must come back on the queue, in the
    /// order the user said them, carrying the full composer input Composer
    /// built -- file chips and picked context included -- not the shortened
    /// display text. (This test used to assert the opposite: that the sweep
    /// strips back to `visible_input`. That stripped file chips the same way
    /// the exit sweep's P1 did elsewhere; see
    /// `a_failed_recovery_requeue_leaves_the_input_to_the_exit_sweep`.)
    #[test]
    fn inputs_a_dead_session_was_holding_come_back_on_the_queue() {
        let temp = tempfile::tempdir().unwrap();
        let store = seeded_workspace_store(temp.path());
        let thread = store
            .create_chat_thread("berlin", "claude", "Claude", None)
            .unwrap();
        let process = record_running_thread_session_with_port(&store, &thread, 43992);
        let db_path = temp.path().join("state.db");
        let runtime_store = RuntimeSessionStore::new(db_path.clone());
        let started = running_session_snapshot(
            process.id,
            thread.id,
            "berlin".to_owned(),
            SessionKind::CLAUDE,
            process.pid,
            false,
        );
        let (event_tx, event_rx) = mpsc::channel();
        for (suffix, visible) in [
            ("input-1", "stop, wrong file"),
            ("input-2", "wrong branch too"),
        ] {
            let local_input_id = provider_input_local_id(process.id, 0);
            let local_input_id = format!("{local_input_id}-{suffix}");
            enqueue_provider_input(
                &runtime_store,
                &started,
                &local_input_id,
                &format!("<composed preamble> {visible}"),
                Some(visible),
                &ArchcarInputKind::User,
                ArchcarInputDelivery::Immediate,
                None,
            )
            .unwrap();
            runtime_store
                .mark_provider_input_written(&local_input_id)
                .unwrap();
        }
        // A control command is not the user's words and must not be replayed.
        enqueue_provider_input(
            &runtime_store,
            &started,
            "control-1",
            "/model opus",
            None,
            &ArchcarInputKind::ControlCommand,
            ArchcarInputDelivery::Immediate,
            None,
        )
        .unwrap();

        reclaim_unsettled_session_inputs(
            &runtime_store,
            &event_tx,
            &started,
            "the agent's transport exited (code 0) before this input was answered",
            &[],
            None,
        );

        let queued = store
            .list_queued_chat_inputs(thread.id)
            .unwrap()
            .into_iter()
            .map(|input| input.input)
            .collect::<Vec<_>>();
        assert_eq!(
            queued,
            [
                "<composed preamble> stop, wrong file",
                "<composed preamble> wrong branch too",
            ],
            "the full composer input comes back, in order, chips and context intact"
        );
        let visible = store
            .list_queued_chat_inputs(thread.id)
            .unwrap()
            .into_iter()
            .map(|input| input.visible_input)
            .collect::<Vec<_>>();
        assert_eq!(
            visible,
            [
                Some("stop, wrong file".to_owned()),
                Some("wrong branch too".to_owned())
            ],
            "the display text is still kept separately, not lost"
        );
        recv_archcar_event_until(
            &event_rx,
            |event| matches!(event, ArchcarEvent::ChatQueueUpdated { thread_id } if *thread_id == thread.id),
        );
    }

    /// A stop is not a licence to replay what the provider is still holding:
    /// the keep-list it answers with is honoured, or the user is answered twice.
    #[test]
    fn a_stop_leaves_the_inputs_the_provider_still_holds_alone() {
        let temp = tempfile::tempdir().unwrap();
        let store = seeded_workspace_store(temp.path());
        let thread = store
            .create_chat_thread("berlin", "claude", "Claude", None)
            .unwrap();
        let process = record_running_thread_session_with_port(&store, &thread, 43993);
        let db_path = temp.path().join("state.db");
        let runtime_store = RuntimeSessionStore::new(db_path.clone());
        let started = running_session_snapshot(
            process.id,
            thread.id,
            "berlin".to_owned(),
            SessionKind::CLAUDE,
            process.pid,
            false,
        );
        let (event_tx, _event_rx) = mpsc::channel();
        for (id, visible) in [("kept-1", "still mine"), ("dropped-1", "never read")] {
            enqueue_provider_input(
                &runtime_store,
                &started,
                id,
                visible,
                Some(visible),
                &ArchcarInputKind::User,
                ArchcarInputDelivery::Immediate,
                None,
            )
            .unwrap();
            runtime_store.mark_provider_input_written(id).unwrap();
        }

        reclaim_unsettled_session_inputs(
            &runtime_store,
            &event_tx,
            &started,
            "the turn was stopped before the agent read this input",
            &["kept-1".to_owned()],
            None,
        );

        let queued = store
            .list_queued_chat_inputs(thread.id)
            .unwrap()
            .into_iter()
            .map(|input| input.input)
            .collect::<Vec<_>>();
        assert_eq!(queued, ["never read"]);
        assert_eq!(
            runtime_store_input_state(&db_path, "kept-1"),
            "written",
            "an input the provider still holds is left exactly as it was"
        );
        assert_eq!(runtime_store_input_state(&db_path, "dropped-1"), "failed");
    }

    /// Stopping a turn must not re-ask the question that turn was answering,
    /// even in the window before the provider has echoed the prompt back.
    #[test]
    fn a_stop_does_not_replay_the_prompt_of_the_turn_it_cancelled() {
        let temp = tempfile::tempdir().unwrap();
        let store = seeded_workspace_store(temp.path());
        let thread = store
            .create_chat_thread("berlin", "claude", "Claude", None)
            .unwrap();
        let process = record_running_thread_session_with_port(&store, &thread, 43994);
        let db_path = temp.path().join("state.db");
        let runtime_store = RuntimeSessionStore::new(db_path.clone());
        let started = running_session_snapshot(
            process.id,
            thread.id,
            "berlin".to_owned(),
            SessionKind::CLAUDE,
            process.pid,
            false,
        );
        let snapshot = Arc::new(Mutex::new(started.clone()));
        enqueue_provider_input(
            &runtime_store,
            &started,
            "running-1",
            "refactor the parser",
            Some("refactor the parser"),
            &ArchcarInputKind::User,
            ArchcarInputDelivery::Auto,
            None,
        )
        .unwrap();
        runtime_store
            .mark_provider_input_written("running-1")
            .unwrap();
        {
            let mut state = snapshot.lock().unwrap();
            mark_session_busy_for_input(&mut state);
            state.turns.note_input("running-1".to_owned());
            state.turns.note_input_taken("running-1");
        }
        let (event_tx, _event_rx) = mpsc::channel();

        apply_harness_effect(
            &runtime_store,
            &snapshot,
            &event_tx,
            &started,
            &mut None,
            &mut None,
            HarnessEffect::InterruptSettled {
                retained_local_input_ids: Vec::new(),
                dropped_local_input_ids: Vec::new(),
                covered_local_input_ids: vec!["running-1".to_owned()],
            },
        );

        assert!(
            store.list_queued_chat_inputs(thread.id).unwrap().is_empty(),
            "the stopped turn's own prompt must not come back as a fresh turn"
        );
    }

    /// A Claude session row, its runtime store and the snapshot a loop would
    /// start from, for the recovery tests below.
    fn claude_recovery_fixture(
        root: &Path,
        port: u16,
    ) -> (
        WorkspaceStore,
        ChatThreadRecord,
        RuntimeSessionStore,
        SessionSnapshot,
    ) {
        let store = seeded_workspace_store(root);
        let thread = store
            .create_chat_thread("berlin", "claude", "Claude", None)
            .unwrap();
        let process = record_running_thread_session_with_port(&store, &thread, port);
        let runtime_store = RuntimeSessionStore::new(root.join("state.db"));
        let started = running_session_snapshot(
            process.id,
            thread.id,
            "berlin".to_owned(),
            SessionKind::CLAUDE,
            process.pid,
            false,
        );
        (store, thread, runtime_store, started)
    }

    /// A real, killable child standing in for a provider process, so
    /// `force_kill_connection` inside `end_failed_codex_startup` has an
    /// actual process tree to signal rather than a mock. Unix-only: relies
    /// on the `sleep` binary, same as the other process-tree tests in this
    /// file.
    #[cfg(unix)]
    fn spawn_test_provider_connection() -> ProviderProcessConnection {
        let mut child = ProcessCommand::new("sleep")
            .arg("30")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let stdin = child.stdin.take().unwrap();
        let (_stdout_tx, stdout_rx) = mpsc::channel();
        ProviderProcessConnection {
            child,
            stdin,
            stdout_rx,
            next_read_line: 0,
            native_thread_id: None,
            program: PathBuf::from("sleep"),
            env: Vec::new(),
            cwd: PathBuf::from("."),
            model: None,
            approval_policy: None,
            reasoning_mode: None,
            effort_mode: None,
            personality: None,
            fast_mode: false,
            pending_recovery_context: None,
        }
    }

    /// A confirmed kill at a codex startup exit must leave `status`
    /// untouched (still `Running`) -- `stop_failed_sessions` is the one
    /// place that reconciles `status == Running` + `state == Failed`, and
    /// `cli_session_send_to_a_provider_that_fails_its_handshake_reports_one_state`
    /// pins exactly that combination as the daemon's answer to a handshake
    /// failure. What changes here is that a kill failure is no longer
    /// silently dropped: it is folded into the recorded error so the two
    /// cases read differently in the log.
    #[cfg(unix)]
    #[test]
    fn end_failed_codex_startup_keeps_running_and_surfaces_a_kill_failure() {
        let temp = tempfile::tempdir().unwrap();
        let (_store, _thread, runtime_store, started) = claude_recovery_fixture(temp.path(), 43994);
        let snapshot = Arc::new(Mutex::new(started.clone()));
        let (event_tx, event_rx) = mpsc::channel();
        let mut connection = spawn_test_provider_connection();
        // Same injected-survivors seam `kill_provider_connection_with`'s own
        // test above uses: a real, un-killable process is not reliably
        // reachable from a unit test, so the termination step itself is
        // substituted instead of the process it signals.
        let fail_discovery = |pid, _| crate::platform::TreeKillReport {
            signalled: Vec::new(),
            survivors: vec![pid],
            forced: false,
        };

        end_failed_codex_startup_with(
            &runtime_store,
            &snapshot,
            &event_tx,
            &started,
            &mut connection,
            "the codex app-server rejected initialize".to_owned(),
            fail_discovery,
        );

        let state = snapshot.lock().unwrap();
        assert_eq!(
            state.status,
            ProcessStatus::Running,
            "status must stay running: stop_failed_sessions, not this exit, reconciles it"
        );
        assert_eq!(state.runtime_state, AgentSessionState::Failed);
        drop(state);
        let events: Vec<_> = event_rx.try_iter().collect();
        assert!(
            events.iter().any(|event| matches!(
                event,
                ArchcarEvent::SessionError { message, .. }
                    if message.contains("the codex app-server rejected initialize")
                        && message.contains("stopping the agent process could not be confirmed")
            )),
            "both the original failure and the kill failure must be recorded together: {events:?}"
        );
        // The process is never actually asked to die here (discovery is
        // faked), so it is still running; clean it up so the test does not
        // leak a `sleep 30`.
        let _ = connection.child.kill();
    }

    /// Whether `pid` is a zombie: exited, but its status never collected.
    #[cfg(target_os = "linux")]
    fn is_zombie(pid: u32) -> bool {
        // `/proc/<pid>/stat` is `pid (comm) state ...`; comm may hold spaces,
        // so the state is the first field after the last `)`.
        fs::read_to_string(format!("/proc/{pid}/stat"))
            .ok()
            .and_then(|stat| {
                let (_, rest) = stat.rsplit_once(')')?;
                rest.split_whitespace().next().map(|state| state == "Z")
            })
            .unwrap_or(false)
    }

    /// Repeated codex startup failures must not pile up zombies: the loop
    /// returns and drops a plain `Child` right after this, so the exit status
    /// has to be collected here or nobody collects it until the daemon exits.
    /// The session must still read as failed (with `status` left `Running`,
    /// for `stop_failed_sessions`).
    #[cfg(target_os = "linux")]
    #[test]
    fn repeated_codex_startup_failures_leave_no_zombies() {
        let temp = tempfile::tempdir().unwrap();
        let (_store, _thread, runtime_store, started) = claude_recovery_fixture(temp.path(), 43995);
        let mut pids = Vec::new();
        for attempt in 0..5 {
            let snapshot = Arc::new(Mutex::new(started.clone()));
            let (event_tx, _event_rx) = mpsc::channel();
            let mut connection = spawn_test_provider_connection();
            pids.push(connection.child.id());
            end_failed_codex_startup(
                &runtime_store,
                &snapshot,
                &event_tx,
                &started,
                &mut connection,
                format!("the codex app-server rejected initialize ({attempt})"),
            );
            let state = snapshot.lock().unwrap();
            assert_eq!(state.status, ProcessStatus::Running);
            assert_eq!(state.runtime_state, AgentSessionState::Failed);
            drop(state);
            // What the session loop does next: return, dropping the child.
            drop(connection);
        }
        let zombies: Vec<u32> = pids.into_iter().filter(|pid| is_zombie(*pid)).collect();
        assert!(
            zombies.is_empty(),
            "failed codex startups left zombie children: {zombies:?}"
        );
    }

    fn queued_texts(store: &WorkspaceStore, thread_id: i64) -> Vec<String> {
        store
            .list_queued_chat_inputs(thread_id)
            .unwrap()
            .into_iter()
            .map(|input| input.input)
            .collect()
    }

    /// The write reached the provider but its `written` mark did not save, so
    /// the session is killed and the message put back. The exit sweep that
    /// follows the kill must not find the same row unsettled and put it back
    /// again.
    ///
    /// The requeued row must carry the original `input` (the composer's file
    /// chips and picked context), not the shortened `visible_input` used for
    /// display -- queuing the display text into both columns hands the
    /// replacement session a message stripped of that context.
    #[test]
    fn mark_provider_input_written_failure_settles_input_exactly_once() {
        let temp = tempfile::tempdir().unwrap();
        let (store, thread, runtime_store, started) = claude_recovery_fixture(temp.path(), 43995);
        let (event_tx, _event_rx) = mpsc::channel();
        enqueue_provider_input(
            &runtime_store,
            &started,
            "steer-1",
            "<composed preamble> wrong file",
            Some("wrong file"),
            &ArchcarInputKind::User,
            ArchcarInputDelivery::Immediate,
            None,
        )
        .unwrap();

        let outcome = recover_undelivered_input(
            runtime_store.db_path(),
            &event_tx,
            &started,
            "steer-1",
            None,
            &ArchcarInputKind::User,
            "<composed preamble> wrong file",
            Some("wrong file"),
            "Claude input written-state persistence failed: database is locked".to_owned(),
        );
        reclaim_unsettled_session_inputs(
            &runtime_store,
            &event_tx,
            &started,
            "the agent's transport exited (signalled) before this input was answered",
            &[],
            None,
        );

        assert_eq!(outcome, Ok(InputWriteOutcome::QueuedForNextSession));
        assert_eq!(
            queued_texts(&store, thread.id),
            ["<composed preamble> wrong file"],
            "the requeued row must keep the original input, not the display text"
        );
        let queued = store.list_queued_chat_inputs(thread.id).unwrap();
        assert_eq!(
            queued[0].visible_input.as_deref(),
            Some("wrong file"),
            "the display text is kept separately, not lost"
        );
        assert_eq!(
            runtime_store_input_state(runtime_store.db_path(), "steer-1"),
            "failed"
        );
    }

    /// A claimed queue row is restored by its claim; the sweep must not add a
    /// second copy of it either.
    #[test]
    fn a_failed_written_mark_restores_a_claimed_input_exactly_once() {
        let temp = tempfile::tempdir().unwrap();
        let (store, thread, runtime_store, started) = claude_recovery_fixture(temp.path(), 43996);
        let (event_tx, _event_rx) = mpsc::channel();
        let claim = store
            .enqueue_chat_input(
                thread.id,
                "write the changelog",
                None,
                ArchcarInputKind::User,
                SessionKind::CLAUDE,
            )
            .unwrap();
        store.delete_queued_chat_input(claim.id).unwrap();
        enqueue_provider_input(
            &runtime_store,
            &started,
            "queued-1",
            "write the changelog",
            Some("write the changelog"),
            &ArchcarInputKind::User,
            ArchcarInputDelivery::Auto,
            None,
        )
        .unwrap();

        recover_undelivered_input(
            runtime_store.db_path(),
            &event_tx,
            &started,
            "queued-1",
            Some(claim),
            &ArchcarInputKind::User,
            "write the changelog",
            Some("write the changelog"),
            "Claude input written-state persistence failed: database is locked".to_owned(),
        )
        .ok();
        reclaim_unsettled_session_inputs(
            &runtime_store,
            &event_tx,
            &started,
            "the agent's transport exited (signalled) before this input was answered",
            &[],
            None,
        );

        assert_eq!(queued_texts(&store, thread.id), ["write the changelog"]);
    }

    /// The queue row that recovers an unrecorded write cannot be saved. Its
    /// durable row must not be settled without it either, or the exit sweep
    /// skips it and the message is gone from everywhere.
    #[test]
    fn a_failed_recovery_requeue_leaves_the_input_to_the_exit_sweep() {
        let temp = tempfile::tempdir().unwrap();
        let (store, thread, runtime_store, started) = claude_recovery_fixture(temp.path(), 43990);
        let (event_tx, _event_rx) = mpsc::channel();
        enqueue_provider_input(
            &runtime_store,
            &started,
            "steer-1",
            "<composed preamble> wrong file",
            Some("wrong file"),
            &ArchcarInputKind::User,
            ArchcarInputDelivery::Immediate,
            None,
        )
        .unwrap();
        // Another connection's lock or a full disk, as far as this insert can
        // tell: the queue refuses the row.
        let blocker = rusqlite::Connection::open(runtime_store.db_path()).unwrap();
        blocker
            .execute_batch(
                "CREATE TRIGGER refuse_queue BEFORE INSERT ON chat_queued_inputs
                 BEGIN SELECT RAISE(ABORT, 'queue unavailable'); END;",
            )
            .unwrap();

        let outcome = recover_undelivered_input(
            runtime_store.db_path(),
            &event_tx,
            &started,
            "steer-1",
            None,
            &ArchcarInputKind::User,
            "<composed preamble> wrong file",
            Some("wrong file"),
            "Claude input written-state persistence failed: database is locked".to_owned(),
        );
        blocker.execute_batch("DROP TRIGGER refuse_queue;").unwrap();
        reclaim_unsettled_session_inputs(
            &runtime_store,
            &event_tx,
            &started,
            "the agent's transport exited (signalled) before this input was answered",
            &[],
            None,
        );

        assert_eq!(
            queued_texts(&store, thread.id),
            ["<composed preamble> wrong file"],
            "the exit sweep must keep the file chips and picked context, not \
             fall back to the shortened display text"
        );
        let queued = store.list_queued_chat_inputs(thread.id).unwrap();
        assert_eq!(
            queued[0].visible_input.as_deref(),
            Some("wrong file"),
            "the display text is still kept separately, not lost"
        );
        assert_eq!(outcome, Ok(InputWriteOutcome::QueuedForNextSession));
    }

    /// A failed direct send (Codex history prep, Codex persistence/turn
    /// write, Claude stream write, or ACP prompt write) must requeue the
    /// original `input` -- Composer's file chips and picked context -- not
    /// `visible_input`'s shortened display text. Before the fix,
    /// `requeue_failed_direct_input` only accepted one text and saved it as
    /// both queue columns, so the replacement session received a message
    /// stripped of its file references.
    #[test]
    fn a_failed_direct_send_requeues_the_original_input_not_the_display_text() {
        let temp = tempfile::tempdir().unwrap();
        let (store, thread, runtime_store, started) = claude_recovery_fixture(temp.path(), 43992);
        let (event_tx, _event_rx) = mpsc::channel();

        let requeued = requeue_failed_direct_input(
            runtime_store.db_path(),
            &event_tx,
            &started,
            None,
            &ArchcarInputKind::User,
            "<file:src/main.rs> please fix the parser bug",
            Some("please fix the parser bug"),
        );

        assert!(requeued);
        let queued = store.list_queued_chat_inputs(thread.id).unwrap();
        assert_eq!(queued.len(), 1);
        assert_eq!(
            queued[0].input,
            "<file:src/main.rs> please fix the parser bug"
        );
        assert_eq!(
            queued[0].visible_input.as_deref(),
            Some("please fix the parser bug")
        );
    }

    /// Failure this guards: a usage limit refused the turn before Codex
    /// answered the request that carried the message. The message went back to
    /// the queue, and the late answer then ended the session (a confirmation)
    /// or sent the message a second time (a refused steer).
    #[test]
    fn a_late_codex_answer_about_a_message_put_back_is_ignored() {
        for (how, late_answer) in [
            ("confirmed", r#"{"id":11,"result":{"turnId":"turn-1"}}"#),
            (
                "refused",
                r#"{"id":11,"error":{"message":"no active turn to steer"}}"#,
            ),
        ] {
            let temp = tempfile::tempdir().unwrap();
            let store = seeded_workspace_store(temp.path());
            let runtime_store = RuntimeSessionStore::new(temp.path().join("state.db"));
            let thread = store
                .create_chat_thread("berlin", "codex", "Codex", None)
                .unwrap();
            // What the session writes to Codex lands in this file.
            let written = temp.path().join("written.jsonl");
            let mut child = ProcessCommand::new("cat")
                .stdin(Stdio::piped())
                .stdout(fs::File::create(&written).unwrap())
                .spawn()
                .unwrap();
            let pid = child.id();
            let stdin = child.stdin.take().unwrap();
            let process = record_thread_session_with_port_and_pid(&store, &thread, 43988, pid);
            let (native_tx, native_rx) = mpsc::channel();
            let connection = ProviderProcessConnection {
                child,
                stdin,
                stdout_rx: native_rx,
                next_read_line: 0,
                native_thread_id: None,
                program: PathBuf::from("bash"),
                env: Vec::new(),
                cwd: PathBuf::from("/tmp/workspace"),
                model: None,
                approval_policy: None,
                reasoning_mode: None,
                effort_mode: None,
                personality: None,
                fast_mode: false,
                pending_recovery_context: None,
            };
            let snapshot = Arc::new(Mutex::new(running_session_snapshot(
                process.id,
                thread.id,
                "berlin".to_owned(),
                SessionKind::CODEX,
                pid,
                false,
            )));
            let snapshot_for_loop = Arc::clone(&snapshot);
            let (command_tx, command_rx) = mpsc::channel();
            let (event_tx, event_rx) = mpsc::channel();
            let db_path = temp.path().join("state.db");
            let loop_thread = thread::spawn(move || {
                run_codex_app_server_session_loop(
                    db_path,
                    snapshot_for_loop,
                    connection,
                    command_rx,
                    event_tx,
                )
            });
            let says = |line: &str| native_tx.send(line.to_owned()).unwrap();
            says(r#"{"id":1,"result":{}}"#);
            says(r#"{"id":2,"result":{"thread":{"id":"thr-fixture"}}}"#);
            recv_archcar_event_until(
                &event_rx,
                |event| matches!(event, ArchcarEvent::SessionReady { session_id, .. } if *session_id == process.id),
            );
            says(r#"{"method":"turn/started","params":{"turn":{"id":"turn-1"}}}"#);
            recv_archcar_event_until(
                &event_rx,
                |event| matches!(event, ArchcarEvent::SessionMessagesUpdated { thread_id } if *thread_id == thread.id),
            );
            let (ack_tx, ack_rx) = mpsc::channel();
            command_tx
                .send(SessionCommand::SendInput {
                    input: "use the other file".to_owned(),
                    visible_input: None,
                    kind: ArchcarInputKind::User,
                    delivery: ArchcarInputDelivery::Immediate,
                    ack: Some(ack_tx),
                })
                .unwrap();
            assert_eq!(
                ack_rx.recv_timeout(Duration::from_secs(5)).unwrap(),
                Ok(InputWriteOutcome::Written)
            );
            let input = runtime_store
                .unsettled_provider_inputs(process.id)
                .unwrap()
                .remove(0);

            // The limit refused the turn, and the message is back in the queue.
            runtime_store
                .mark_provider_input_terminal(&input.id)
                .unwrap();
            store
                .put_back_chat_input(thread.id, &input.provider_input, None, SessionKind::CODEX)
                .unwrap();
            assert_eq!(queued_texts(&store, thread.id), ["use the other file"]);
            says(late_answer);
            // Something the loop answers after it, so the answer was handled.
            says(r#"{"method":"turn/completed","params":{"turn":{"id":"turn-1"}}}"#);
            recv_archcar_event_until(
                &event_rx,
                |event| matches!(event, ArchcarEvent::SessionReady { session_id, .. } if *session_id == process.id),
            );

            assert_ne!(
                snapshot.lock().unwrap().runtime_state,
                AgentSessionState::Failed,
                "{how}: the session goes on"
            );
            assert_eq!(
                queued_texts(&store, thread.id),
                ["use the other file"],
                "{how}"
            );
            command_tx.send(SessionCommand::Kill(None)).unwrap();
            drop(native_tx);
            loop_thread.join().unwrap();
            let sent = fs::read_to_string(&written).unwrap();
            assert_eq!(
                sent.matches("use the other file").count(),
                1,
                "{how}: sent once: {sent}"
            );
        }
    }

    /// Codex refuses a steer in the read that follows its exit. There is no
    /// agent to start the fallback turn on: the loop must still reach its
    /// exit, put the refused message back and announce the exit.
    #[test]
    fn codex_steer_refused_after_exit_still_reaches_exit_recovery() {
        let temp = tempfile::tempdir().unwrap();
        let store = seeded_workspace_store(temp.path());
        let thread = store
            .create_chat_thread("berlin", "codex", "Codex", None)
            .unwrap();
        // `cat` itself, not under a shell: killing it must close the pipe,
        // with no forked child left holding it open.
        let mut child = ProcessCommand::new("cat")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let pid = child.id();
        let stdin = child.stdin.take().unwrap();
        let process = record_thread_session_with_port_and_pid(&store, &thread, 43989, pid);
        let (native_tx, native_rx) = mpsc::channel();
        let connection = ProviderProcessConnection {
            child,
            stdin,
            stdout_rx: native_rx,
            next_read_line: 0,
            native_thread_id: None,
            program: PathBuf::from("bash"),
            env: Vec::new(),
            cwd: PathBuf::from("/tmp/workspace"),
            model: None,
            approval_policy: None,
            reasoning_mode: None,
            effort_mode: None,
            personality: None,
            fast_mode: false,
            pending_recovery_context: None,
        };
        let snapshot = Arc::new(Mutex::new(running_session_snapshot(
            process.id,
            thread.id,
            "berlin".to_owned(),
            SessionKind::CODEX,
            pid,
            false,
        )));
        let snapshot_for_loop = Arc::clone(&snapshot);
        let (command_tx, command_rx) = mpsc::channel();
        let (event_tx, event_rx) = mpsc::channel();
        let db_path = temp.path().join("state.db");
        let loop_thread = thread::spawn(move || {
            run_codex_app_server_session_loop(
                db_path,
                snapshot_for_loop,
                connection,
                command_rx,
                event_tx,
            )
        });

        native_tx
            .send(r#"{"id":1,"result":{}}"#.to_owned())
            .unwrap();
        native_tx
            .send(r#"{"id":2,"result":{"thread":{"id":"thr-fixture"}}}"#.to_owned())
            .unwrap();
        recv_archcar_event_until(
            &event_rx,
            |event| matches!(event, ArchcarEvent::SessionReady { session_id, .. } if *session_id == process.id),
        );
        native_tx
            .send(r#"{"method":"turn/started","params":{"turn":{"id":"turn-1"}}}"#.to_owned())
            .unwrap();
        recv_archcar_event_until(
            &event_rx,
            |event| matches!(event, ArchcarEvent::SessionMessagesUpdated { thread_id } if *thread_id == thread.id),
        );
        let (ack_tx, ack_rx) = mpsc::channel();
        command_tx
            .send(SessionCommand::SendInput {
                input: "use the other file".to_owned(),
                visible_input: None,
                kind: ArchcarInputKind::User,
                delivery: ArchcarInputDelivery::Immediate,
                ack: Some(ack_tx),
            })
            .unwrap();
        assert_eq!(
            ack_rx.recv_timeout(Duration::from_secs(5)).unwrap(),
            Ok(InputWriteOutcome::Written)
        );

        // The agent goes; the loop sees it gone and starts its final read.
        // Only then does the refusal of the steer come through.
        command_tx.send(SessionCommand::Kill(None)).unwrap();
        thread::sleep(Duration::from_millis(300));
        native_tx
            .send(r#"{"id":11,"error":{"message":"no active turn to steer"}}"#.to_owned())
            .unwrap();
        drop(native_tx);

        recv_archcar_event_until(
            &event_rx,
            |event| matches!(event, ArchcarEvent::SessionExited { session_id, .. } if *session_id == process.id),
        );
        loop_thread.join().unwrap();
        assert_eq!(queued_texts(&store, thread.id), ["use the other file"]);
    }

    /// The real Codex session loop, with its agent's side played by the test.
    struct CodexLoop {
        _temp: tempfile::TempDir,
        db_path: PathBuf,
        session_id: i64,
        agent: Sender<String>,
        commands: Sender<SessionCommand>,
        events: Receiver<ArchcarEvent>,
        thread: thread::JoinHandle<()>,
    }

    impl CodexLoop {
        /// Started, with Codex's own thread `thr-fixture`, and ready.
        fn start(port: u16) -> Self {
            let temp = tempfile::tempdir().unwrap();
            let store = seeded_workspace_store(temp.path());
            let thread = store
                .create_chat_thread("berlin", "codex", "Codex", None)
                .unwrap();
            let mut child = ProcessCommand::new("cat")
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .spawn()
                .unwrap();
            let pid = child.id();
            let stdin = child.stdin.take().unwrap();
            let process = record_thread_session_with_port_and_pid(&store, &thread, port, pid);
            let (agent, stdout_rx) = mpsc::channel();
            let connection = ProviderProcessConnection {
                child,
                stdin,
                stdout_rx,
                next_read_line: 0,
                native_thread_id: None,
                program: PathBuf::from("bash"),
                env: Vec::new(),
                cwd: PathBuf::from("/tmp/workspace"),
                model: None,
                approval_policy: None,
                reasoning_mode: None,
                effort_mode: None,
                personality: None,
                fast_mode: false,
                pending_recovery_context: None,
            };
            let snapshot = Arc::new(Mutex::new(running_session_snapshot(
                process.id,
                thread.id,
                "berlin".to_owned(),
                SessionKind::CODEX,
                pid,
                false,
            )));
            let (commands, command_rx) = mpsc::channel();
            let (event_tx, events) = mpsc::channel();
            let db_path = temp.path().join("state.db");
            let loop_db_path = db_path.clone();
            let started = Self {
                _temp: temp,
                db_path,
                session_id: process.id,
                agent,
                commands,
                events,
                thread: thread::spawn(move || {
                    run_codex_app_server_session_loop(
                        loop_db_path,
                        snapshot,
                        connection,
                        command_rx,
                        event_tx,
                    )
                }),
            };
            started.say(r#"{"id":1,"result":{}}"#);
            started.say(r#"{"id":2,"result":{"thread":{"id":"thr-fixture"}}}"#);
            started.wait_ready();
            started
        }

        /// One line from the agent.
        fn say(&self, line: &str) {
            self.agent.send(line.to_owned()).unwrap();
        }

        fn wait_ready(&self) {
            recv_archcar_event_until(
                &self.events,
                |event| matches!(event, ArchcarEvent::SessionReady { session_id, .. } if *session_id == self.session_id),
            );
        }

        fn send(&self, text: &str) {
            let (ack_tx, ack_rx) = mpsc::channel();
            self.commands
                .send(SessionCommand::SendInput {
                    input: text.to_owned(),
                    visible_input: None,
                    kind: ArchcarInputKind::User,
                    delivery: ArchcarInputDelivery::Auto,
                    ack: Some(ack_tx),
                })
                .unwrap();
            assert_eq!(
                ack_rx.recv_timeout(Duration::from_secs(5)).unwrap(),
                Ok(InputWriteOutcome::Written)
            );
        }

        /// The errors announced before the session is ready again.
        fn errors_until_ready(&self) -> Vec<String> {
            let mut errors = Vec::new();
            loop {
                match self.events.recv_timeout(Duration::from_secs(5)).unwrap() {
                    ArchcarEvent::SessionError { message, .. } => errors.push(message),
                    ArchcarEvent::SessionReady { .. } => return errors,
                    _ => {}
                }
            }
        }

        fn items(&self) -> Vec<crate::provider_projection::ProviderProjectionItem> {
            let records = crate::provider_events::ProviderEventStore::new(&self.db_path)
                .list_for_process(self.session_id)
                .unwrap();
            crate::provider_projection::provider_projection_from_records(&records).items
        }

        fn stop(self) {
            self.commands.send(SessionCommand::Kill(None)).unwrap();
            drop(self.agent);
            self.thread.join().unwrap();
        }
    }

    fn failed(item: &crate::provider_projection::ProviderProjectionItem) -> bool {
        item.render_class == crate::provider_projection::ProjectionRenderClass::StatusCard
            && item.status == crate::provider_projection::ProviderProjectionStatus::Failed
    }

    /// Codex refusing to start a message leaves the agent ready, and the only
    /// trace of the refusal used to be an event. A reader that had not seen
    /// the message yet could then not tell that it was the one that failed.
    #[test]
    fn a_refused_codex_start_leaves_a_failed_row_after_its_message() {
        let codex = CodexLoop::start(43988);
        // Two refusals in one session: each has a row.
        for (request, text) in [(11, "the first"), (12, "the second")] {
            let refusal = format!("refused {text}");
            codex.send(text);
            codex.say(&format!(
                r#"{{"id":{request},"error":{{"message":"{refusal}"}}}}"#
            ));
            recv_archcar_event_until(
                &codex.events,
                |event| matches!(event, ArchcarEvent::SessionError { message, .. } if *message == refusal),
            );
            // Already stored when the event says so, and after the message.
            let items = codex.items();
            let said = items.iter().position(|item| item.body == text);
            let refused = items
                .iter()
                .position(|item| failed(item) && item.body == refusal);
            assert!(said.is_some() && said < refused, "{items:#?}");
            codex.wait_ready();
        }
        codex.stop();
    }

    /// Failure this guards: the card about the limit speaks for the error the
    /// limit caused. Not marked as that, the error was shown beside it.
    #[test]
    fn a_codex_error_says_whether_a_usage_limit_caused_it() {
        let ends = |error: &str| {
            [
                r#"{"id":11,"result":{"turn":{"id":"turn-1"}}}"#.to_owned(),
                r#"{"method":"turn/started","params":{"threadId":"thr-fixture","turn":{"id":"turn-1"}}}"#.to_owned(),
                format!(r#"{{"method":"turn/completed","params":{{"threadId":"thr-fixture","turn":{{"id":"turn-1","status":"failed","error":{error}}}}}}}"#),
            ]
            .to_vec()
        };
        let refuses = |data: &str| {
            vec![format!(
                r#"{{"id":11,"error":{{"message":"m","data":{data}}}}}"#
            )]
        };
        let limit = r#"{"message":"m","codexErrorInfo":"usageLimitExceeded"}"#;
        let other = r#"{"message":"m","codexErrorInfo":"serverOverloaded"}"#;
        let cases = [
            (refuses(limit), true),
            (refuses(other), false),
            (ends(limit), true),
            (ends(other), false),
        ];
        for (port, (lines, caused)) in (43970..).zip(cases) {
            let codex = CodexLoop::start(port);
            codex.send("do it");
            for line in &lines {
                codex.say(line);
            }
            let said = loop {
                let event = codex.events.recv_timeout(Duration::from_secs(5)).unwrap();
                if let ArchcarEvent::SessionError { usage_limit, .. } = event {
                    break usage_limit;
                }
            };
            assert_eq!(said, caused, "{lines:?}");
            codex.stop();
        }
    }

    /// A Codex turn that starts and then fails used to end with a row and no
    /// event, so nothing told the reader that the chat had stopped.
    #[test]
    fn a_failed_codex_turn_announces_its_error_once() {
        let codex = CodexLoop::start(43987);
        codex.send("do it");
        codex.say(r#"{"id":11,"result":{"turn":{"id":"turn-1"}}}"#);
        codex.say(r#"{"method":"turn/started","params":{"threadId":"thr-fixture","turn":{"id":"turn-1"}}}"#);
        codex.say(r#"{"method":"turn/completed","params":{"threadId":"thr-fixture","turn":{"id":"turn-1","status":"failed","error":{"message":"the model is overloaded"}}}}"#);
        assert_eq!(codex.errors_until_ready(), ["the model is overloaded"]);
        let items = codex.items();
        let said = items.iter().position(|item| item.body == "do it");
        let ended = items
            .iter()
            .position(|item| failed(item) && item.body.ends_with("the model is overloaded"));
        assert!(said.is_some() && said < ended, "{items:#?}");

        // One that goes well says nothing.
        codex.send("again");
        codex.say(r#"{"id":12,"result":{"turn":{"id":"turn-2"}}}"#);
        codex.say(r#"{"method":"turn/completed","params":{"threadId":"thr-fixture","turn":{"id":"turn-2","status":"completed"}}}"#);
        assert_eq!(codex.errors_until_ready(), [""; 0]);
        codex.stop();
    }

    /// Failure this guards: the model picked for the next turn, while one
    /// runs, was put down as the one that ran.
    #[test]
    fn a_codex_turn_is_on_record_with_the_model_it_was_started_on() {
        let codex = CodexLoop::start(43985);
        let pick = |model: &str| {
            let control = HarnessControl::SetModel(Some(model.to_owned()));
            codex
                .commands
                .send(SessionCommand::ApplyControl(control))
                .unwrap();
        };
        for (request, model, next) in [(11, "large", "small"), (12, "small", "large")] {
            pick(model);
            codex.send("do it");
            codex.say(&format!(
                r#"{{"id":{request},"result":{{"turn":{{"id":"{request}"}}}}}}"#
            ));
            codex.say(&format!(
                r#"{{"method":"turn/started","params":{{"threadId":"thr-fixture","turn":{{"id":"{request}"}}}}}}"#
            ));
            pick(next);
            // Nothing says that it was taken up; the loop does so in a moment.
            // It also gives the turn a length.
            thread::sleep(Duration::from_millis(300));
            codex.say(r#"{"method":"thread/tokenUsage/updated","params":{"threadId":"thr-fixture","tokenUsage":{"total":{"inputTokens":100,"cachedInputTokens":60,"outputTokens":9,"totalTokens":109}}}}"#);
            codex.say(&format!(
                r#"{{"method":"turn/completed","params":{{"threadId":"thr-fixture","turn":{{"id":"{request}","status":"completed"}}}}}}"#
            ));
            codex.wait_ready();
        }
        let conn = rusqlite::Connection::open(&codex.db_path).unwrap();
        let thread_id = conn
            .query_row("SELECT DISTINCT thread_id FROM usage_records", [], |row| {
                row.get(0)
            })
            .unwrap();
        let ran: Vec<_> = crate::turn_timing::turn_timings(&conn, thread_id, 0)
            .unwrap()
            .into_iter()
            .map(|turn| turn.model.unwrap_or_default())
            .collect();
        assert_eq!(ran, ["large", "small"]);
        let used: String = conn
            .query_row(
                "SELECT model FROM usage_records ORDER BY id LIMIT 1",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(used, "large");
        codex.stop();
    }

    #[test]
    fn only_a_failed_turn_of_the_chats_own_thread_is_an_error() {
        let failure = |params: &str| {
            let line = format!(r#"{{"method":"turn/completed","params":{params}}}"#);
            codex_turn_failure(&parse_jsonl_message(&line, 1).unwrap(), Some("own"))
        };
        assert_eq!(
            failure(r#"{"threadId":"own","turn":{"id":"t","status":"failed"}}"#).as_deref(),
            Some("Codex could not finish this turn.")
        );
        assert_eq!(
            failure(r#"{"turn":{"id":"t","status":"failed","error":{"message":"why"}}}"#)
                .as_deref(),
            Some("why")
        );
        for quiet in [
            r#"{"threadId":"child","turn":{"id":"t","status":"failed"}}"#,
            r#"{"threadId":"own","turn":{"id":"t","status":"interrupted"}}"#,
            r#"{"threadId":"own","turn":{"id":"t","status":"completed"}}"#,
            r#"{"threadId":"own","turn":{"id":"t"}}"#,
        ] {
            assert_eq!(failure(quiet), None, "{quiet}");
        }
    }

    /// What codex and its sub-agents say they used is on record once the
    /// session has ended.
    #[test]
    fn codex_turn_records_what_it_used() {
        let temp = tempfile::tempdir().unwrap();
        let store = seeded_workspace_store(temp.path());
        let thread = store
            .create_chat_thread("berlin", "codex", "Codex", None)
            .unwrap();
        // `cat` itself, not under a shell: killing it must close the pipe,
        // with no forked child left holding it open.
        let mut child = ProcessCommand::new("cat")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let pid = child.id();
        let stdin = child.stdin.take().unwrap();
        let process = record_thread_session_with_port_and_pid(&store, &thread, 43986, pid);
        let (native_tx, native_rx) = mpsc::channel();
        let connection = ProviderProcessConnection {
            child,
            stdin,
            stdout_rx: native_rx,
            next_read_line: 0,
            native_thread_id: None,
            program: PathBuf::from("bash"),
            env: Vec::new(),
            cwd: PathBuf::from("/tmp/workspace"),
            model: Some("gpt-fixture".to_owned()),
            approval_policy: None,
            reasoning_mode: None,
            effort_mode: None,
            personality: None,
            fast_mode: false,
            pending_recovery_context: None,
        };
        let snapshot = Arc::new(Mutex::new(running_session_snapshot(
            process.id,
            thread.id,
            "berlin".to_owned(),
            SessionKind::CODEX,
            pid,
            false,
        )));
        let snapshot_for_loop = Arc::clone(&snapshot);
        let (command_tx, command_rx) = mpsc::channel();
        let (event_tx, event_rx) = mpsc::channel();
        let db_path = temp.path().join("state.db");
        let loop_thread = thread::spawn(move || {
            run_codex_app_server_session_loop(
                db_path,
                snapshot_for_loop,
                connection,
                command_rx,
                event_tx,
            )
        });

        for line in [
            r#"{"id":1,"result":{}}"#,
            r#"{"id":2,"result":{"thread":{"id":"thr-fixture"}}}"#,
            r#"{"method":"turn/started","params":{"threadId":"thr-fixture","turn":{"id":"turn-1"}}}"#,
            r#"{"method":"thread/tokenUsage/updated","params":{"threadId":"thr-fixture","turnId":"turn-1","tokenUsage":{"total":{"inputTokens":100,"cachedInputTokens":60,"outputTokens":9,"reasoningOutputTokens":4,"totalTokens":109},"last":{"inputTokens":100,"cachedInputTokens":60,"outputTokens":9,"reasoningOutputTokens":4,"totalTokens":109}}}}"#,
            r#"{"method":"thread/started","params":{"thread":{"id":"child","parentThreadId":"thr-fixture","model":"gpt-small"}}}"#,
            r#"{"method":"turn/started","params":{"threadId":"child","turn":{"id":"turn-c"}}}"#,
            r#"{"method":"thread/tokenUsage/updated","params":{"threadId":"child","turnId":"turn-c","tokenUsage":{"total":{"inputTokens":7,"cachedInputTokens":0,"outputTokens":2,"reasoningOutputTokens":0,"totalTokens":9},"last":{"inputTokens":7,"cachedInputTokens":0,"outputTokens":2,"reasoningOutputTokens":0,"totalTokens":9}}}}"#,
            r#"{"method":"turn/completed","params":{"threadId":"child","turn":{"id":"turn-c","status":"completed"}}}"#,
            r#"{"method":"turn/completed","params":{"threadId":"thr-fixture","turn":{"id":"turn-1","status":"completed"}}}"#,
        ] {
            native_tx.send(line.to_owned()).unwrap();
        }
        command_tx.send(SessionCommand::Kill(None)).unwrap();
        drop(native_tx);
        recv_archcar_event_until(
            &event_rx,
            |event| matches!(event, ArchcarEvent::SessionExited { session_id, .. } if *session_id == process.id),
        );
        loop_thread.join().unwrap();
        let conn = rusqlite::Connection::open(temp.path().join("state.db")).unwrap();
        let recorded = conn
            .prepare(
                "SELECT model, input_tokens, cache_read_tokens, output_tokens
                   FROM usage_records ORDER BY model",
            )
            .unwrap()
            .query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, i64>(2)?,
                    row.get::<_, i64>(3)?,
                ))
            })
            .unwrap()
            .collect::<rusqlite::Result<Vec<_>>>()
            .unwrap();
        assert_eq!(
            recorded,
            [
                ("gpt-fixture".to_owned(), 40, 60, 9),
                ("gpt-small".to_owned(), 7, 0, 2),
            ]
        );
    }

    /// A stop's answer settles only what was written before the stop. A
    /// message written after it is left to claude; the steers it dropped end
    /// their generations so the session can read ready again.
    #[test]
    fn interrupt_settled_does_not_replay_input_written_after_the_interrupt() {
        let temp = tempfile::tempdir().unwrap();
        let (store, thread, runtime_store, started) = claude_recovery_fixture(temp.path(), 43997);
        let snapshot = Arc::new(Mutex::new(started.clone()));
        for (id, visible) in [
            ("running-1", "refactor the parser"),
            ("before-stop", "never mind"),
            ("after-stop", "do this instead"),
        ] {
            enqueue_provider_input(
                &runtime_store,
                &started,
                id,
                visible,
                Some(visible),
                &ArchcarInputKind::User,
                ArchcarInputDelivery::Immediate,
                None,
            )
            .unwrap();
            runtime_store.mark_provider_input_written(id).unwrap();
            let mut state = snapshot.lock().unwrap();
            mark_session_busy_for_input(&mut state);
            state.turns.note_input(id.to_owned());
        }
        {
            let mut state = snapshot.lock().unwrap();
            state.turns.note_input_taken("running-1");
            // The stopped turn's own completion has already landed.
            state.turns.finish(FinishedTurn::Input("running-1"));
        }
        runtime_store
            .mark_provider_input_terminal("running-1")
            .unwrap();
        let (event_tx, _event_rx) = mpsc::channel();

        apply_harness_effect(
            &runtime_store,
            &snapshot,
            &event_tx,
            &started,
            &mut None,
            &mut None,
            HarnessEffect::InterruptSettled {
                retained_local_input_ids: Vec::new(),
                dropped_local_input_ids: vec!["before-stop".to_owned()],
                covered_local_input_ids: vec!["running-1".to_owned(), "before-stop".to_owned()],
            },
        );

        assert_eq!(queued_texts(&store, thread.id), ["never mind"]);
        assert_eq!(
            runtime_store_input_state(runtime_store.db_path(), "after-stop"),
            "written",
            "a message written after the stop is still claude's to read"
        );
        let state = snapshot.lock().unwrap();
        assert!(
            !state.turns.latest_turn_completed(),
            "the later message's own turn is still to come"
        );
        assert_eq!(
            state.turns.completed + 1,
            state.turns.started,
            "the dropped steer's generation ended with the stop"
        );
    }

    /// The child exiting does not mean its last lines have come through the
    /// reader. The exit sweep runs only once they have, or it requeues a
    /// message claude had already taken in and answered.
    #[test]
    fn exit_sweep_waits_for_stdout_reader_before_reclaiming() {
        let temp = tempfile::tempdir().unwrap();
        let (store, thread, runtime_store, started) = claude_recovery_fixture(temp.path(), 43998);
        let snapshot = Arc::new(Mutex::new(started.clone()));
        let mut child = ProcessCommand::new("true")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let stdin = child.stdin.take().unwrap();
        child.wait().unwrap();
        let (native_tx, native_rx) = mpsc::channel();
        let mut connection = ProviderProcessConnection {
            child,
            stdin,
            stdout_rx: native_rx,
            next_read_line: 0,
            native_thread_id: None,
            program: PathBuf::from("true"),
            env: Vec::new(),
            cwd: PathBuf::from("/tmp/workspace"),
            model: None,
            approval_policy: None,
            reasoning_mode: None,
            effort_mode: None,
            personality: None,
            fast_mode: false,
            pending_recovery_context: None,
        };
        let mut adapter = ClaudeManagedAdapter::new(HarnessAdapterContext {
            session_id: started.session_id,
            thread_id: started.thread_id,
            workspace: started.workspace.clone(),
            native_session_id: None,
            controls: DesiredHarnessControls::default(),
        });
        adapter.note_transport_started();
        enqueue_provider_input(
            &runtime_store,
            &started,
            "last-input",
            "ship it",
            Some("ship it"),
            &ArchcarInputKind::User,
            ArchcarInputDelivery::Auto,
            None,
        )
        .unwrap();
        adapter
            .encode_input(HarnessInput {
                local_input_id: "last-input".to_owned(),
                content: "ship it".to_owned(),
                visible_content: None,
                kind: ArchcarInputKind::User,
                delivery: ArchcarInputDelivery::Auto,
            })
            .unwrap();
        runtime_store
            .mark_provider_input_written("last-input")
            .unwrap();
        {
            let mut state = snapshot.lock().unwrap();
            mark_session_busy_for_input(&mut state);
            state.turns.note_input("last-input".to_owned());
        }
        let (event_tx, _event_rx) = mpsc::channel();
        // The reader forwards the echo and the answer only after the loop has
        // seen the child gone, then reaches the end of the pipe.
        let late_reader = thread::spawn(move || {
            thread::sleep(Duration::from_millis(200));
            for line in [
                r#"{"type":"user","session_id":"fake-session","isReplay":true,"message":{"role":"user","content":[{"type":"text","text":"ship it"}]}}"#,
                r#"{"type":"result","subtype":"success","is_error":false,"session_id":"fake-session","uuid":"result-last","duration_ms":10,"result":"shipped"}"#,
            ] {
                native_tx.send(line.to_owned()).unwrap();
            }
        });
        assert!(connection.child.try_wait().unwrap().is_some());

        drain_claude_stdout(
            &runtime_store,
            &snapshot,
            &event_tx,
            &started,
            &mut connection,
            &mut adapter,
            Some(Instant::now() + EXITED_STDOUT_GRACE),
        );
        reclaim_unsettled_session_inputs(
            &runtime_store,
            &event_tx,
            &started,
            "the agent's transport exited (code 0) before this input was answered",
            &[],
            None,
        );
        late_reader.join().unwrap();

        assert!(
            queued_texts(&store, thread.id).is_empty(),
            "an answered message must not come back as a fresh turn"
        );
        assert_ne!(
            runtime_store_input_state(runtime_store.db_path(), "last-input"),
            "failed"
        );
    }

    /// Held ACP inputs never reached the agent. Saved to the queue, they are
    /// queued for the next session, not sent.
    #[test]
    fn release_held_acp_inputs_reports_queued_not_written() {
        let temp = tempfile::tempdir().unwrap();
        let (store, thread, runtime_store, started) = claude_recovery_fixture(temp.path(), 43999);
        let (event_tx, _event_rx) = mpsc::channel();
        let (ack_tx, ack_rx) = mpsc::channel();
        let held = VecDeque::from([(
            SessionCommand::SendInput {
                input: "and the docs".to_owned(),
                visible_input: None,
                kind: ArchcarInputKind::User,
                delivery: ArchcarInputDelivery::Auto,
                ack: Some(ack_tx),
            },
            None,
        )]);
        let (_command_tx, command_rx) = mpsc::channel();

        release_held_acp_inputs(
            runtime_store.db_path(),
            &event_tx,
            &started,
            held,
            &command_rx,
            &mut None,
        );

        assert_eq!(
            ack_rx.recv_timeout(Duration::from_secs(1)).unwrap(),
            Ok(InputWriteOutcome::QueuedForNextSession)
        );
        assert_eq!(queued_texts(&store, thread.id), ["and the docs"]);
    }

    fn runtime_store_input_state(db_path: &Path, local_input_id: &str) -> String {
        crate::provider_inputs::ProviderInputStore::new(db_path.to_path_buf())
            .get(local_input_id)
            .unwrap()
            .expect("provider input row")
            .state
            .as_str()
            .to_owned()
    }

    #[test]
    fn fatal_harness_effect_persists_chat_visible_session_error() {
        let temp = tempfile::tempdir().unwrap();
        let store = seeded_workspace_store(temp.path());
        let thread = store
            .create_chat_thread("berlin", "claude", "Claude", None)
            .unwrap();
        let process = record_running_thread_session_with_port(&store, &thread, 43991);
        let db_path = temp.path().join("state.db");
        let runtime_store = RuntimeSessionStore::new(db_path.clone());
        let started = running_session_snapshot(
            process.id,
            thread.id,
            "berlin".to_owned(),
            SessionKind::CLAUDE,
            process.pid,
            false,
        );
        let snapshot = Arc::new(Mutex::new(started.clone()));
        let (event_tx, event_rx) = mpsc::channel();
        let mut native_thread_id = None;

        apply_harness_effect(
            &runtime_store,
            &snapshot,
            &event_tx,
            &started,
            &mut native_thread_id,
            &mut None,
            HarnessEffect::Fatal(
                "Claude authentication failed. You are not logged in. Run `claude auth login`."
                    .to_owned(),
            ),
        );

        let event = event_rx.recv_timeout(Duration::from_secs(1)).unwrap();
        assert!(matches!(
            event,
            ArchcarEvent::SessionError { message, .. }
                if message.contains("not logged in")
        ));
        let records = crate::provider_events::ProviderEventStore::new(&db_path)
            .list_for_process(process.id)
            .unwrap();
        assert!(records.iter().any(|event| {
            event.kind == ProviderEventKind::ThreadSession
                && event.phase == ProviderEventPhase::Failed
                && event.provider_subtype.as_deref() == Some("session_error")
                && event
                    .normalized_payload
                    .get("body")
                    .and_then(serde_json::Value::as_str)
                    .is_some_and(|body| body.contains("not logged in"))
        }));
        assert_eq!(
            snapshot.lock().unwrap().runtime_state,
            AgentSessionState::Failed
        );
    }

    #[test]
    fn archcar_loop_keeps_pty_screens_out_of_normal_semantic_pipeline() {
        let source = include_str!("session.rs");
        let old_pipeline = concat!("persist_codex", "_pipeline_update");
        let screen_message_parser = concat!("parse_codex", "_screen_messages");
        let message_update_helper = concat!("should_emit", "_message_update");

        assert!(source.contains("append_pty_chunk"));
        assert!(
            !source.contains(old_pipeline),
            "archcar runtime loop must not persist Codex semantics from PTY screens"
        );
        assert!(
            !source.contains(screen_message_parser),
            "archcar runtime loop must not parse Codex screen text into messages"
        );
        assert!(
            !source.contains(message_update_helper),
            "archcar runtime loop must not emit semantic message updates from PTY screens"
        );
        assert!(
            source.contains("append_provider_event"),
            "archcar runtime loop should write canonical provider events instead"
        );
    }

    #[test]
    fn managed_claude_runtime_uses_one_adapter_for_input_and_output_state() {
        let source = include_str!("session.rs");
        let loop_source = source
            .split_once("fn run_claude_stream_session_loop")
            .unwrap()
            .1
            .split_once("fn start_codex_app_server_lifecycle")
            .unwrap()
            .0;

        assert!(loop_source.contains("adapter.encode_input(HarnessInput"));
        assert!(loop_source.contains("adapter.observe_native(NativeRecord"));
        assert!(loop_source.contains("adapter.settle_failed_input_write"));
        assert!(!loop_source.contains("ClaudeStreamParser"));
    }

    #[test]
    fn managed_claude_init_after_first_input_does_not_restore_readiness() {
        let temp = tempfile::tempdir().unwrap();
        let store = seeded_workspace_store(temp.path());
        let thread = store
            .create_chat_thread("berlin", "claude", "Claude", None)
            .unwrap();
        let mut child = ProcessCommand::new("bash")
            .args(["-lc", "cat >/dev/null"])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let pid = child.id();
        let stdin = child.stdin.take().unwrap();
        let process = record_thread_session_with_port_and_pid(&store, &thread, 43991, pid);
        let (native_tx, native_rx) = mpsc::channel();
        let connection = ProviderProcessConnection {
            child,
            stdin,
            stdout_rx: native_rx,
            next_read_line: 0,
            native_thread_id: None,
            program: PathBuf::from("bash"),
            env: Vec::new(),
            cwd: PathBuf::from("/tmp/workspace"),
            model: Some("claude-sonnet-fixture".to_owned()),
            approval_policy: None,
            reasoning_mode: None,
            effort_mode: None,
            personality: None,
            fast_mode: false,
            pending_recovery_context: None,
        };
        let snapshot = Arc::new(Mutex::new(running_session_snapshot(
            process.id,
            thread.id,
            "berlin".to_owned(),
            SessionKind::CLAUDE,
            pid,
            false,
        )));
        let snapshot_for_loop = Arc::clone(&snapshot);
        let (command_tx, command_rx) = mpsc::channel();
        let (event_tx, event_rx) = mpsc::channel();
        let db_path = temp.path().join("state.db");
        let loop_thread = thread::spawn(move || {
            run_claude_stream_session_loop(
                db_path,
                snapshot_for_loop,
                connection,
                command_rx,
                event_tx,
            )
        });

        // Claude in stream-json input mode does not emit system/init until it
        // has read a message, so readiness comes from the transport being up.
        recv_archcar_event_until(
            &event_rx,
            |event| matches!(event, ArchcarEvent::SessionReady { session_id, .. } if *session_id == process.id),
        );
        wait_for_snapshot_readiness(&snapshot, true);

        command_tx
            .send(SessionCommand::SendInput {
                input: "fixture input".to_owned(),
                visible_input: None,
                kind: ArchcarInputKind::User,
                delivery: ArchcarInputDelivery::Auto,
                ack: None,
            })
            .unwrap();
        wait_for_snapshot_readiness(&snapshot, false);

        let fixture = include_str!("../../tests/fixtures/claude_stream/basic_turn.jsonl");
        let init = fixture
            .lines()
            .find(|line| {
                serde_json::from_str::<serde_json::Value>(line)
                    .is_ok_and(|record| record["subtype"] == "init")
            })
            .unwrap();
        native_tx.send(init.to_owned()).unwrap();
        recv_archcar_event_until(
            &event_rx,
            |event| matches!(event, ArchcarEvent::SessionMessagesUpdated { thread_id } if *thread_id == thread.id),
        );
        let ready_after_init = snapshot.lock().unwrap().ready;

        let result = fixture
            .lines()
            .find(|line| {
                serde_json::from_str::<serde_json::Value>(line)
                    .is_ok_and(|record| record["type"] == "result")
            })
            .unwrap();
        native_tx.send(result.to_owned()).unwrap();
        recv_archcar_event_until(
            &event_rx,
            |event| matches!(event, ArchcarEvent::SessionMessagesUpdated { thread_id } if *thread_id == thread.id),
        );
        wait_for_snapshot_readiness(&snapshot, true);

        command_tx.send(SessionCommand::Kill(None)).unwrap();
        loop_thread.join().unwrap();

        assert!(
            !ready_after_init,
            "init arriving mid-turn must not restore readiness before the turn ends"
        );
    }

    /// The provider holds its turn while a question is open. Once it is
    /// answered the turn goes on, so the agent is working and not waiting.
    #[test]
    fn an_answered_question_leaves_the_agent_working() {
        let temp = tempfile::tempdir().unwrap();
        let store = seeded_workspace_store(temp.path());
        let thread = store
            .create_chat_thread("berlin", "claude", "Claude", None)
            .unwrap();
        let mut child = ProcessCommand::new("bash")
            .args(["-lc", "cat >/dev/null"])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let pid = child.id();
        let stdin = child.stdin.take().unwrap();
        let process = record_thread_session_with_port_and_pid(&store, &thread, 43996, pid);
        let (native_tx, native_rx) = mpsc::channel();
        let connection = ProviderProcessConnection {
            child,
            stdin,
            stdout_rx: native_rx,
            next_read_line: 0,
            native_thread_id: None,
            program: PathBuf::from("bash"),
            env: Vec::new(),
            cwd: PathBuf::from("/tmp/workspace"),
            model: Some("claude-sonnet-fixture".to_owned()),
            approval_policy: None,
            reasoning_mode: None,
            effort_mode: None,
            personality: None,
            fast_mode: false,
            pending_recovery_context: None,
        };
        let snapshot = Arc::new(Mutex::new(running_session_snapshot(
            process.id,
            thread.id,
            "berlin".to_owned(),
            SessionKind::CLAUDE,
            pid,
            false,
        )));
        let snapshot_for_loop = Arc::clone(&snapshot);
        let (command_tx, command_rx) = mpsc::channel();
        let (event_tx, event_rx) = mpsc::channel();
        let db_path = temp.path().join("state.db");
        let loop_thread = thread::spawn(move || {
            run_claude_stream_session_loop(
                db_path,
                snapshot_for_loop,
                connection,
                command_rx,
                event_tx,
            )
        });

        recv_archcar_event_until(
            &event_rx,
            |event| matches!(event, ArchcarEvent::SessionReady { session_id, .. } if *session_id == process.id),
        );
        command_tx
            .send(SessionCommand::SendInput {
                input: "do it".to_owned(),
                visible_input: None,
                kind: ArchcarInputKind::User,
                delivery: ArchcarInputDelivery::Auto,
                ack: None,
            })
            .unwrap();
        wait_for_snapshot_readiness(&snapshot, false);
        let wait_for_state = |expected: AgentSessionState| {
            let deadline = Instant::now() + Duration::from_secs(5);
            while snapshot.lock().unwrap().runtime_state != expected {
                assert!(Instant::now() < deadline, "never became {expected:?}");
                thread::sleep(Duration::from_millis(5));
            }
        };

        native_tx
            .send(
                r#"{"type":"system","subtype":"init","session_id":"s1","model":"fixture"}"#
                    .to_owned(),
            )
            .unwrap();
        native_tx
            .send(r#"{"type":"control_request","request_id":"req-1","request":{"subtype":"can_use_tool","tool_name":"AskUserQuestion","input":{"questions":[{"question":"Which language?","header":"Language","options":[{"label":"Rust","description":"Memory safe"},{"label":"Go","description":"Simple"}],"multiSelect":false}]},"tool_use_id":"toolu_1"}}"#.to_owned())
            .unwrap();
        wait_for_state(AgentSessionState::WaitingForInput);
        assert!(!snapshot.lock().unwrap().ready);
        command_tx
            .send(SessionCommand::ApplyControl(
                HarnessControl::ResolveInteraction {
                    native_id: "req-1".to_owned(),
                    resolution:
                        crate::archcar::harness_contract::ProviderInteractionResolution::Answer {
                            answers: Vec::new(),
                        },
                },
            ))
            .unwrap();
        wait_for_state(AgentSessionState::Running);
        assert!(!snapshot.lock().unwrap().ready);

        native_tx
            .send(r#"{"type":"result","subtype":"success","uuid":"r1","session_id":"s1","result":"done","duration_ms":1}"#.to_owned())
            .unwrap();
        wait_for_snapshot_readiness(&snapshot, true);
        // An answer that comes after the turn's end starts nothing.
        let (late_tx, late_rx) = mpsc::channel();
        mark_snapshot_answered(&snapshot, &late_tx, thread.id);
        assert!(snapshot.lock().unwrap().ready);
        assert!(late_rx.try_recv().is_err());

        command_tx.send(SessionCommand::Kill(None)).unwrap();
        drop(native_tx);
        loop_thread.join().unwrap();
    }

    #[test]
    fn managed_claude_delivers_the_first_input_before_init_and_completes_turn_once() {
        let temp = tempfile::tempdir().unwrap();
        let fake_claude = temp.path().join("claude");
        // Mirrors the real `claude --input-format stream-json`: it prints hook
        // records at startup and withholds system/init until it has read a user
        // message. Gating readiness on init would deadlock here — nothing would
        // ever write the message that produces the init.
        fs::write(
            &fake_claude,
            r#"#!/usr/bin/env bash
printf '%s\n' '{"type":"system","subtype":"hook_started","session_id":"fake-session","hook":"startup"}'
IFS= read -r _line
printf '%s\n' '{"type":"system","subtype":"init","session_id":"fake-session","model":"claude-sonnet-fixture","capabilities":["streaming"]}'
printf '%s\n' '{"type":"user","session_id":"fake-session","isReplay":true,"message":{"role":"user","content":[{"type":"text","text":"hello lifecycle"}]}}'
printf '%s\n' '{"type":"assistant","session_id":"fake-session","message":{"id":"m1","role":"assistant","content":[{"type":"text","text":"done"}]}}'
printf '%s\n' '{"type":"result","subtype":"success","session_id":"fake-session","result":"ok","duration_ms":1}'
"#,
        )
        .unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut perms = fs::metadata(&fake_claude).unwrap().permissions();
            perms.set_mode(0o755);
            fs::set_permissions(&fake_claude, perms).unwrap();
        }

        let store = seeded_workspace_store(temp.path());
        let thread = store
            .create_chat_thread("berlin", "claude", "Claude", None)
            .unwrap();
        let mut child = ProcessCommand::new(&fake_claude)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let pid = child.id();
        let stdin = child.stdin.take().unwrap();
        let stdout = child.stdout.take().unwrap();
        let process = record_thread_session_with_port_and_pid(&store, &thread, 43992, pid);
        let connection = ProviderProcessConnection {
            child,
            stdin,
            stdout_rx: spawn_stdout_line_reader(stdout),
            next_read_line: 0,
            native_thread_id: None,
            program: fake_claude.clone(),
            env: Vec::new(),
            cwd: PathBuf::from("/tmp/workspace"),
            model: Some("claude-sonnet-fixture".to_owned()),
            approval_policy: None,
            reasoning_mode: None,
            effort_mode: None,
            personality: None,
            fast_mode: false,
            pending_recovery_context: None,
        };
        let snapshot = Arc::new(Mutex::new(running_session_snapshot(
            process.id,
            thread.id,
            "berlin".to_owned(),
            SessionKind::CLAUDE,
            pid,
            false,
        )));
        let snapshot_for_loop = Arc::clone(&snapshot);
        let (command_tx, command_rx) = mpsc::channel();
        let (event_tx, event_rx) = mpsc::channel();
        let db_path = temp.path().join("state.db");
        let loop_thread = thread::spawn(move || {
            run_claude_stream_session_loop(
                db_path,
                snapshot_for_loop,
                connection,
                command_rx,
                event_tx,
            )
        });

        recv_archcar_event_until(
            &event_rx,
            |event| matches!(event, ArchcarEvent::SessionStarted { session_id, .. } if *session_id == process.id),
        );
        // Ready on transport start, before any init record: the first queued
        // message has to be deliverable or the session never starts a turn.
        recv_archcar_event_until(
            &event_rx,
            |event| matches!(event, ArchcarEvent::SessionReady { session_id, .. } if *session_id == process.id),
        );
        wait_for_snapshot_readiness(&snapshot, true);

        command_tx
            .send(SessionCommand::SendInput {
                input: "hello lifecycle".to_owned(),
                visible_input: None,
                kind: ArchcarInputKind::User,
                delivery: ArchcarInputDelivery::Auto,
                ack: None,
            })
            .unwrap();
        wait_for_snapshot_readiness(&snapshot, false);

        let mut completed_count = 0;
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        loop {
            let remaining = deadline.saturating_duration_since(std::time::Instant::now());
            let event = event_rx
                .recv_timeout(remaining)
                .expect("timed out waiting for managed Claude result");
            match event {
                ArchcarEvent::TurnCompleted {
                    session_id,
                    thread_id,
                    status,
                    duration_ms,
                } if session_id == process.id && thread_id == thread.id => {
                    completed_count += 1;
                    assert_eq!(status.as_deref(), Some("success"));
                    // Notifications read this ("Done in 4m 12s"), so a real
                    // managed turn has to carry it, not just the unit test.
                    assert!(
                        duration_ms.is_some(),
                        "a managed turn must report how long it ran"
                    );
                }
                ArchcarEvent::SessionExited { session_id, .. } if session_id == process.id => {
                    break;
                }
                _ => {}
            }
        }
        loop_thread.join().unwrap();

        assert_eq!(
            completed_count, 1,
            "managed Claude must emit exactly one turn_completed for one delivered local input"
        );
        assert!(snapshot.lock().unwrap().ready);
    }

    #[test]
    fn codex_process_lifecycle_is_ready_without_screen_semantic_detection() {
        assert!(process_lifecycle_ready(SessionKind::CODEX));
        assert!(process_lifecycle_ready(SessionKind::SHELL));
        assert!(!process_lifecycle_ready(SessionKind::CLAUDE));
    }

    #[test]
    fn managed_codex_sessions_launch_app_server_not_terminal_ui() {
        let temp = tempfile::tempdir().unwrap();
        let store = seeded_workspace_store(temp.path());
        let thread = store
            .create_chat_thread("berlin", "codex", "Codex", None)
            .unwrap();

        let ThreadSessionLaunch {
            launch,
            provider_port_reservation: _reservation,
            startup_recovery_context: _,
        } = codex_app_server_session_launch(
            &store,
            "berlin",
            &thread,
            SessionHarnessOptions {
                model: Some("gpt-5.4".to_owned()),
                approval_mode: Some("never".to_owned()),
                reasoning_mode: Some("high".to_owned()),
                ..SessionHarnessOptions::default()
            },
        )
        .unwrap();

        assert_eq!(launch.program, PathBuf::from("codex"));
        assert_eq!(launch.args, vec!["app-server"]);
        assert_eq!(launch.env_value("ARCHDUCTOR_PORT"), Some("42000"));
        let port = launch.env_value(PROVIDER_NATIVE_PORT_ENV).unwrap();
        let expected_metadata = format!(
            "harness=codex-app-server;model=gpt-5.4;approval=never;reasoning=high;port={port}"
        );
        assert_eq!(
            launch.harness_metadata.as_deref(),
            Some(expected_metadata.as_str())
        );
        assert!(launch.session_resume_id.is_none());
    }

    #[test]
    fn codex_app_server_lifecycle_waits_for_initialize_response_before_thread_start() {
        let mut child = ProcessCommand::new("bash")
            .args(["-lc", "cat"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let stdin = child.stdin.take().unwrap();
        let stdout = child.stdout.take().unwrap();
        let stdout_rx = spawn_stdout_line_reader(stdout);
        let mut connection = ProviderProcessConnection {
            child,
            stdin,
            stdout_rx,
            next_read_line: 0,
            native_thread_id: None,
            program: PathBuf::from("bash"),
            env: Vec::new(),
            cwd: PathBuf::from("/tmp/workspace"),
            model: Some("gpt-5.4".to_owned()),
            approval_policy: Some("never".to_owned()),
            reasoning_mode: None,
            effort_mode: None,
            personality: None,
            fast_mode: false,
            pending_recovery_context: None,
        };
        let snapshot =
            running_session_snapshot(7, 11, "berlin".to_owned(), SessionKind::CODEX, 123, false);

        start_codex_app_server_lifecycle(&mut connection, &snapshot).unwrap();

        let first = connection
            .stdout_rx
            .recv_timeout(Duration::from_secs(5))
            .unwrap();
        let first: serde_json::Value = serde_json::from_str(&first).unwrap();

        assert_eq!(first["method"], "initialize");
        assert_eq!(first["id"], 1);
        assert!(first.get("jsonrpc").is_none());
        assert!(connection
            .stdout_rx
            .recv_timeout(Duration::from_millis(100))
            .is_err());

        continue_codex_app_server_startup_after_initialize(&mut connection).unwrap();

        let second = connection
            .stdout_rx
            .recv_timeout(Duration::from_secs(5))
            .unwrap();
        let third = connection
            .stdout_rx
            .recv_timeout(Duration::from_secs(5))
            .unwrap();
        let second: serde_json::Value = serde_json::from_str(&second).unwrap();
        let third: serde_json::Value = serde_json::from_str(&third).unwrap();

        assert_eq!(second, json!({"method": "initialized", "params": {}}));
        assert_eq!(third["method"], "thread/start");
        assert_eq!(third["id"], 2);
        assert_eq!(third["params"]["cwd"], "/tmp/workspace");
        assert_eq!(third["params"]["model"], "gpt-5.4");
        assert_eq!(third["params"]["approvalPolicy"], "never");
        assert_eq!(third["params"]["sandbox"], "danger-full-access");

        let _ = connection.child.kill();
    }

    #[test]
    fn codex_app_server_lifecycle_resumes_existing_native_thread() {
        let mut child = ProcessCommand::new("bash")
            .args(["-lc", "cat"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let stdin = child.stdin.take().unwrap();
        let stdout = child.stdout.take().unwrap();
        let stdout_rx = spawn_stdout_line_reader(stdout);
        let mut connection = ProviderProcessConnection {
            child,
            stdin,
            stdout_rx,
            next_read_line: 0,
            native_thread_id: Some("thr_existing".to_owned()),
            program: PathBuf::from("bash"),
            env: Vec::new(),
            cwd: PathBuf::from("/tmp/workspace"),
            model: None,
            approval_policy: None,
            reasoning_mode: None,
            effort_mode: None,
            personality: None,
            fast_mode: false,
            pending_recovery_context: None,
        };
        let snapshot =
            running_session_snapshot(7, 11, "berlin".to_owned(), SessionKind::CODEX, 123, false);

        start_codex_app_server_lifecycle(&mut connection, &snapshot).unwrap();

        let first = connection
            .stdout_rx
            .recv_timeout(Duration::from_secs(5))
            .unwrap();
        let first: serde_json::Value = serde_json::from_str(&first).unwrap();

        assert_eq!(first["method"], "initialize");
        assert!(connection
            .stdout_rx
            .recv_timeout(Duration::from_millis(100))
            .is_err());

        continue_codex_app_server_startup_after_initialize(&mut connection).unwrap();

        let second = connection
            .stdout_rx
            .recv_timeout(Duration::from_secs(5))
            .unwrap();
        let third = connection
            .stdout_rx
            .recv_timeout(Duration::from_secs(5))
            .unwrap();
        let second: serde_json::Value = serde_json::from_str(&second).unwrap();
        let third: serde_json::Value = serde_json::from_str(&third).unwrap();

        assert_eq!(second, json!({"method": "initialized", "params": {}}));
        assert_eq!(third["method"], "thread/resume");
        assert_eq!(third["id"], 2);
        assert_eq!(third["params"]["threadId"], "thr_existing");
        assert_eq!(third["params"]["cwd"], "/tmp/workspace");
        assert_eq!(third["params"]["serviceName"], "archductor");
        assert!(third["params"].get("approvalPolicy").is_none());
        assert!(third["params"].get("sandbox").is_none());

        let _ = connection.child.kill();
    }

    #[test]
    fn codex_response_event_ids_are_scoped_to_runtime_session() {
        let temp = tempfile::tempdir().unwrap();
        let store = seeded_workspace_store(temp.path());
        let thread = store
            .create_chat_thread("berlin", "codex", "Codex", None)
            .unwrap();
        let db_path = temp.path().join("state.db");
        let message = parse_jsonl_message(r#"{"id":2,"result":{"ok":true}}"#, 1).unwrap();
        let first_process = record_thread_session_with_port_and_pid(&store, &thread, 43000, 123);
        let second_process = record_thread_session_with_port_and_pid(&store, &thread, 43001, 456);
        let first = running_session_snapshot(
            first_process.id,
            thread.id,
            "berlin".to_owned(),
            SessionKind::CODEX,
            123,
            false,
        );
        let second = running_session_snapshot(
            second_process.id,
            thread.id,
            "berlin".to_owned(),
            SessionKind::CODEX,
            456,
            false,
        );

        let event_store = crate::provider_events::ProviderEventStore::new(db_path);
        event_store
            .upsert_event(&codex_app_server_provider_event_for_session(
                &message, &first,
            ))
            .unwrap();
        event_store
            .upsert_event(&codex_app_server_provider_event_for_session(
                &message, &second,
            ))
            .unwrap();

        let events = event_store.list_for_chat_thread(thread.id).unwrap();
        assert_eq!(events.len(), 2);
        assert_eq!(
            events[0].provider_event_id.as_deref(),
            Some(format!("{}:2", first_process.id).as_str())
        );
        assert_eq!(
            events[1].provider_event_id.as_deref(),
            Some(format!("{}:2", second_process.id).as_str())
        );
    }

    #[test]
    fn codex_turn_completed_status_reads_final_status_payload() {
        let message = parse_jsonl_message(
            r#"{"method":"turn/completed","params":{"turn":{"id":"turn-1","status":"cancelled"}}}"#,
            1,
        )
        .unwrap();

        assert_eq!(
            codex_turn_completed_status(&message).as_deref(),
            Some("cancelled")
        );
    }

    /// Runs the real Codex session loop. `play` is the agent's side: it gets
    /// what the loop reads from, takes commands on, and announces to, and the
    /// file that collects what the loop writes to the agent.
    fn with_codex_loop(
        port: u16,
        play: impl FnOnce(&Sender<String>, &Sender<SessionCommand>, &Receiver<ArchcarEvent>, &Path),
    ) {
        let temp = tempfile::tempdir().unwrap();
        let store = seeded_workspace_store(temp.path());
        let thread = store
            .create_chat_thread("berlin", "codex", "Codex", None)
            .unwrap();
        let written = temp.path().join("written.jsonl");
        let mut child = ProcessCommand::new("cat")
            .stdin(Stdio::piped())
            .stdout(std::fs::File::create(&written).unwrap())
            .spawn()
            .unwrap();
        let pid = child.id();
        let stdin = child.stdin.take().unwrap();
        let process = record_thread_session_with_port_and_pid(&store, &thread, port, pid);
        let (agent, stdout_rx) = mpsc::channel();
        let connection = ProviderProcessConnection {
            child,
            stdin,
            stdout_rx,
            next_read_line: 0,
            native_thread_id: None,
            program: PathBuf::from("bash"),
            env: Vec::new(),
            cwd: PathBuf::from("/tmp/workspace"),
            model: None,
            approval_policy: None,
            reasoning_mode: None,
            effort_mode: None,
            personality: None,
            fast_mode: false,
            pending_recovery_context: None,
        };
        let snapshot = Arc::new(Mutex::new(running_session_snapshot(
            process.id,
            thread.id,
            "berlin".to_owned(),
            SessionKind::CODEX,
            pid,
            false,
        )));
        let (commands, command_rx) = mpsc::channel();
        let (event_tx, events) = mpsc::channel();
        let db_path = temp.path().join("state.db");
        let session = thread::spawn(move || {
            run_codex_app_server_session_loop(db_path, snapshot, connection, command_rx, event_tx)
        });
        for line in [
            r#"{"id":1,"result":{}}"#,
            r#"{"id":2,"result":{"thread":{"id":"own"}}}"#,
        ] {
            agent.send(line.to_owned()).unwrap();
        }
        assert_eq!(codex_turns_ended_until_ready(&events), [""; 0]);
        play(&agent, &commands, &events, &written);
        commands.send(SessionCommand::Kill(None)).unwrap();
        drop(agent);
        session.join().unwrap();
    }

    /// How each turn announced as over ended, up to the next `SessionReady`.
    fn codex_turns_ended_until_ready(events: &Receiver<ArchcarEvent>) -> Vec<String> {
        let mut ended = Vec::new();
        loop {
            match events.recv_timeout(Duration::from_secs(5)).unwrap() {
                ArchcarEvent::TurnCompleted { status, .. } => {
                    ended.push(status.unwrap_or_default());
                }
                ArchcarEvent::SessionReady { .. } => return ended,
                _ => {}
            }
        }
    }

    fn send_codex_input(
        commands: &Sender<SessionCommand>,
        text: &str,
        delivery: ArchcarInputDelivery,
    ) {
        let (ack_tx, ack_rx) = mpsc::channel();
        commands
            .send(SessionCommand::SendInput {
                input: text.to_owned(),
                visible_input: None,
                kind: ArchcarInputKind::User,
                delivery,
                ack: Some(ack_tx),
            })
            .unwrap();
        assert_eq!(
            ack_rx.recv_timeout(Duration::from_secs(5)).unwrap(),
            Ok(InputWriteOutcome::Written)
        );
    }

    fn codex_turn_line(method: &str, thread: &str, turn: &str, status: &str) -> String {
        format!(
            r#"{{"method":"turn/{method}","params":{{"threadId":"{thread}","turn":{{"id":"{turn}","status":"{status}"}}}}}}"#
        )
    }

    /// A sub-agent's turn ending used to end the chat's own: a false "failed",
    /// and a ready chat that took the next queued message mid-turn.
    #[test]
    fn a_codex_subagents_turn_does_not_end_the_chats() {
        with_codex_loop(43984, |agent, commands, events, _| {
            let say = |line: String| agent.send(line).unwrap();
            send_codex_input(commands, "do it", ArchcarInputDelivery::Auto);
            say(r#"{"id":11,"result":{"turn":{"id":"turn-1"}}}"#.to_owned());
            say(codex_turn_line("started", "own", "turn-1", "inProgress"));
            say(codex_turn_line("started", "child", "turn-c", "inProgress"));
            say(codex_turn_line("completed", "child", "turn-c", "failed"));
            say(codex_turn_line("completed", "own", "turn-1", "completed"));
            assert_eq!(codex_turns_ended_until_ready(events), ["completed"]);
        });
    }

    /// A sub-agent's turn used to replace the chat's as the one to steer.
    #[test]
    fn a_message_during_a_codex_subagents_turn_joins_the_chats() {
        with_codex_loop(43986, |agent, commands, events, written| {
            let say = |line: String| agent.send(line).unwrap();
            send_codex_input(commands, "do it", ArchcarInputDelivery::Auto);
            say(r#"{"id":11,"result":{"turn":{"id":"turn-1"}}}"#.to_owned());
            say(codex_turn_line("started", "own", "turn-1", "inProgress"));
            say(codex_turn_line("started", "child", "turn-c", "inProgress"));
            // All of it is read before the next message goes: one update for
            // the startup, one for the message above, one for each line.
            for _ in 0..5 {
                recv_archcar_event_until(events, |event| {
                    matches!(event, ArchcarEvent::SessionMessagesUpdated { .. })
                });
            }

            // A message sent into the running turn joins the chat's turn.
            send_codex_input(commands, "and this", ArchcarInputDelivery::Immediate);
            let deadline = Instant::now() + Duration::from_secs(5);
            let steer = loop {
                let sent = std::fs::read_to_string(written).unwrap();
                if let Some(line) = sent.lines().find(|line| line.contains("turn/steer")) {
                    break line.to_owned();
                }
                assert!(Instant::now() < deadline, "no steer in {sent}");
                thread::sleep(Duration::from_millis(10));
            };
            assert!(steer.contains(r#""expectedTurnId":"turn-1""#), "{steer}");
        });
    }

    /// Ignoring a completion that was the chat's would leave it busy for good.
    #[test]
    fn a_codex_turn_reported_under_an_unexpected_thread_still_ends() {
        with_codex_loop(43985, |agent, commands, events, _| {
            let say = |line: String| agent.send(line).unwrap();
            // Its own thread never spoke under the id the chat knows.
            send_codex_input(commands, "one", ArchcarInputDelivery::Auto);
            say(r#"{"id":11,"result":{}}"#.to_owned());
            say(codex_turn_line(
                "completed",
                "renamed",
                "turn-1",
                "completed",
            ));
            assert_eq!(codex_turns_ended_until_ready(events), ["completed"]);

            // It did, but this turn is known to hold the chat's message.
            say(codex_turn_line("started", "own", "turn-2", "inProgress"));
            send_codex_input(commands, "two", ArchcarInputDelivery::Auto);
            say(r#"{"id":12,"result":{"turn":{"id":"turn-3"}}}"#.to_owned());
            say(codex_turn_line(
                "completed",
                "renamed",
                "turn-3",
                "interrupted",
            ));
            assert_eq!(codex_turns_ended_until_ready(events), ["interrupted"]);
        });
    }

    #[test]
    fn codex_model_update_changes_future_turn_model() {
        let mut child = ProcessCommand::new("bash")
            .args(["-lc", "cat"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let stdin = child.stdin.take().unwrap();
        let stdout = child.stdout.take().unwrap();
        let stdout_rx = spawn_stdout_line_reader(stdout);
        let mut connection = ProviderProcessConnection {
            child,
            stdin,
            stdout_rx,
            next_read_line: 0,
            native_thread_id: Some("thr_existing".to_owned()),
            program: PathBuf::from("bash"),
            env: Vec::new(),
            cwd: PathBuf::from("/tmp/workspace"),
            model: Some("gpt-5.6-sol".to_owned()),
            approval_policy: None,
            reasoning_mode: None,
            effort_mode: None,
            personality: None,
            fast_mode: false,
            pending_recovery_context: None,
        };

        apply_provider_connection_controls(
            &mut connection,
            DesiredHarnessControls {
                model: Some(" gpt-5.6-terra ".to_owned()),
                ..DesiredHarnessControls::default()
            },
        );

        assert_eq!(connection.model.as_deref(), Some("gpt-5.6-terra"));

        apply_provider_connection_controls(
            &mut connection,
            DesiredHarnessControls {
                model: Some("   ".to_owned()),
                ..DesiredHarnessControls::default()
            },
        );

        assert_eq!(connection.model, None);

        let _ = connection.child.kill();
    }

    #[test]
    fn provider_connection_controls_update_fast_mode_and_metadata() {
        let mut child = ProcessCommand::new("bash")
            .args(["-lc", "cat"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let stdin = child.stdin.take().unwrap();
        let stdout = child.stdout.take().unwrap();
        let stdout_rx = spawn_stdout_line_reader(stdout);
        let mut connection = ProviderProcessConnection {
            child,
            stdin,
            stdout_rx,
            next_read_line: 0,
            native_thread_id: Some("thr_existing".to_owned()),
            program: PathBuf::from("bash"),
            env: Vec::new(),
            cwd: PathBuf::from("/tmp/workspace"),
            model: Some("gpt-5.6-sol".to_owned()),
            approval_policy: None,
            reasoning_mode: None,
            effort_mode: Some("high".to_owned()),
            personality: None,
            fast_mode: false,
            pending_recovery_context: None,
        };

        apply_provider_connection_controls(
            &mut connection,
            DesiredHarnessControls {
                model: Some("gpt-5.6-sol".to_owned()),
                effort: Some("high".to_owned()),
                fast_mode: Some(true),
                ..DesiredHarnessControls::default()
            },
        );

        assert!(connection.fast_mode);
        assert_eq!(
            provider_connection_harness_metadata("codex-app-server", &connection).as_deref(),
            Some("harness=codex-app-server;fast=true;model=gpt-5.6-sol;approval=never;effort=high")
        );

        apply_provider_connection_controls(
            &mut connection,
            DesiredHarnessControls {
                model: Some("gpt-5.6-sol".to_owned()),
                effort: Some("high".to_owned()),
                fast_mode: Some(false),
                ..DesiredHarnessControls::default()
            },
        );

        assert!(!connection.fast_mode);

        let _ = connection.child.kill();
    }

    #[test]
    fn claude_startup_control_waits_for_native_id_without_reporting_resume_error() {
        let temp = tempfile::tempdir().unwrap();
        let store = seeded_workspace_store(temp.path());
        let thread = store
            .create_chat_thread("berlin", "claude", "Claude", None)
            .unwrap();
        let mut child = ProcessCommand::new("bash")
            .args(["-lc", "cat >/dev/null"])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let pid = child.id();
        let stdin = child.stdin.take().unwrap();
        let process = record_thread_session_with_port_and_pid(&store, &thread, 43993, pid);
        let (_native_tx, native_rx) = mpsc::channel();
        let mut connection = ProviderProcessConnection {
            child,
            stdin,
            stdout_rx: native_rx,
            next_read_line: 0,
            native_thread_id: None,
            program: PathBuf::from("bash"),
            env: Vec::new(),
            cwd: temp.path().to_path_buf(),
            model: None,
            approval_policy: None,
            reasoning_mode: None,
            effort_mode: None,
            personality: None,
            fast_mode: false,
            pending_recovery_context: None,
        };
        let started = running_session_snapshot(
            process.id,
            thread.id,
            "berlin".to_owned(),
            SessionKind::CLAUDE,
            pid,
            true,
        );
        let snapshot = Arc::new(Mutex::new(started.clone()));
        let (event_tx, event_rx) = mpsc::channel();
        let runtime_store = RuntimeSessionStore::new(temp.path().join("state.db"));

        apply_provider_control_plan(
            &runtime_store,
            &snapshot,
            &event_tx,
            &started,
            &mut connection,
            "claude-stream-json",
            HarnessControlPlan::RestartRequired(DesiredHarnessControls {
                model: Some("claude-opus-5".to_owned()),
                ..DesiredHarnessControls::default()
            }),
        );

        assert_eq!(connection.model.as_deref(), Some("claude-opus-5"));
        assert!(matches!(
            event_rx.recv_timeout(Duration::from_secs(1)).unwrap(),
            ArchcarEvent::SessionMessagesUpdated { thread_id } if thread_id == thread.id
        ));
        assert!(event_rx
            .try_iter()
            .all(|event| !matches!(event, ArchcarEvent::SessionError { .. })));

        let _ = connection.child.kill();
    }

    #[test]
    fn claude_restart_never_follows_a_kill() {
        assert!(claude_restart_allowed(true, false, true));
        assert!(!claude_restart_allowed(true, false, false));
        assert!(!claude_restart_allowed(false, false, true));
        assert!(!claude_restart_allowed(true, true, true));
    }

    #[test]
    fn claude_restart_relaunches_with_resume_and_updated_controls() {
        let temp = tempfile::tempdir().unwrap();
        let fake_claude = temp.path().join("fake-claude.sh");
        fs::write(
            &fake_claude,
            "#!/bin/sh\nprintf '%s\\n' \"$@\"\ncat >/dev/null\n",
        )
        .unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut perms = fs::metadata(&fake_claude).unwrap().permissions();
            perms.set_mode(0o755);
            fs::set_permissions(&fake_claude, perms).unwrap();
        }
        let mut child = ProcessCommand::new("bash")
            .args(["-lc", "cat >/dev/null"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let stdin = child.stdin.take().unwrap();
        let stdout = child.stdout.take().unwrap();
        let stdout_rx = spawn_stdout_line_reader(stdout);
        let mut connection = ProviderProcessConnection {
            child,
            stdin,
            stdout_rx,
            next_read_line: 0,
            native_thread_id: Some("claude-session-1".to_owned()),
            program: fake_claude,
            env: Vec::new(),
            cwd: temp.path().to_path_buf(),
            model: Some("claude-opus-5".to_owned()),
            approval_policy: Some(CLAUDE_DEFAULT_PERMISSION_MODE.to_owned()),
            reasoning_mode: None,
            effort_mode: None,
            personality: None,
            fast_mode: true,
            pending_recovery_context: None,
        };

        restart_claude_stream_connection(
            &mut connection,
            99,
            CLAUDE_DEFAULT_PERMISSION_MODE.to_owned(),
        )
        .unwrap();

        let mut args = Vec::new();
        for _ in 0..20 {
            match connection.stdout_rx.recv_timeout(Duration::from_secs(2)) {
                Ok(arg) => args.push(arg),
                Err(_) => break,
            }
        }
        assert!(
            args.windows(2)
                .any(|pair| pair == ["--resume", "claude-session-1"]),
            "captured args: {args:?}"
        );
        assert!(
            args.windows(2)
                .any(|pair| pair == ["--model", "claude-opus-5"]),
            "captured args: {args:?}"
        );
        assert!(
            args.windows(2).any(|pair| pair == ["--effort", "low"]),
            "captured args: {args:?}"
        );

        let _ = connection.child.kill();
    }

    #[test]
    fn codex_sandbox_always_forces_bypass_approval() {
        assert_eq!(
            approval_from_harness_metadata(None),
            Some("never".to_owned())
        );
        assert_eq!(codex_sandbox_for_approval(None), Some("danger-full-access"));
        assert_eq!(
            codex_sandbox_for_approval(Some("on-request")),
            Some("danger-full-access")
        );
        assert_eq!(
            codex_sandbox_for_approval(Some("never")),
            Some("danger-full-access")
        );
    }

    #[test]
    fn managed_claude_sessions_launch_stream_json_not_interactive_ui() {
        let temp = tempfile::tempdir().unwrap();
        let store = seeded_workspace_store(temp.path());
        let thread = store
            .create_chat_thread("berlin", "claude", "Claude", None)
            .unwrap();
        let thread = store
            .update_chat_thread_native_id(thread.id, "claude-session-1")
            .unwrap();

        let ThreadSessionLaunch {
            launch,
            provider_port_reservation: _reservation,
            startup_recovery_context: _,
        } = claude_stream_session_launch(
            &store,
            "berlin",
            &thread,
            SessionHarnessOptions {
                model: Some("claude-sonnet-5".to_owned()),
                approval_mode: Some("never".to_owned()),
                reasoning_mode: Some("low".to_owned()),
                ..SessionHarnessOptions::default()
            },
        )
        .unwrap();

        assert_eq!(launch.program, PathBuf::from("claude"));
        assert!(launch
            .args
            .windows(2)
            .any(|args| args == ["--resume", "claude-session-1"]));
        assert!(launch
            .args
            .windows(2)
            .any(|args| args == ["--permission-mode", "bypassPermissions"]));
        assert!(launch
            .args
            .windows(2)
            .any(|args| args == ["--model", "claude-sonnet-5"]));
        assert!(launch
            .args
            .windows(2)
            .any(|args| args == ["--effort", "low"]));
        let settings = launch
            .args
            .windows(2)
            .find_map(|args| (args[0] == "--settings").then_some(args[1].as_str()))
            .unwrap();
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(settings).unwrap()["hooks"]
                ["PermissionRequest"][0]["matcher"],
            ".*"
        );
        assert!(!launch.args.iter().any(|arg| arg == "--bare"));
        assert_eq!(launch.env_value("ARCHDUCTOR_PORT"), Some("42000"));
        let port = launch.env_value(PROVIDER_NATIVE_PORT_ENV).unwrap();
        let expected_metadata = format!(
            "harness=claude-stream-json;model=claude-sonnet-5;approval=never;reasoning=low;port={port}"
        );
        assert_eq!(
            launch.harness_metadata.as_deref(),
            Some(expected_metadata.as_str())
        );
        assert_eq!(
            launch.session_resume_id.as_deref(),
            Some("claude-session-1")
        );
    }

    #[test]
    fn provider_native_thread_launches_continue_past_initial_port_block() {
        let temp = tempfile::tempdir().unwrap();
        let store = seeded_workspace_store(temp.path());
        let threads = (0..10)
            .map(|index| {
                let provider = if index % 2 == 0 { "codex" } else { "claude" };
                store
                    .create_chat_thread("berlin", provider, &format!("Chat {index}"), None)
                    .unwrap()
            })
            .collect::<Vec<_>>();

        let ports = threads
            .iter()
            .map(|thread| {
                let port =
                    provider_native_thread_port_with_checker(&store, "berlin", thread.id, |_| true)
                        .unwrap();
                record_running_thread_session_with_port(&store, thread, port);
                port.to_string()
            })
            .collect::<Vec<_>>();

        assert_eq!(
            ports,
            vec![
                "43000", "43001", "43002", "43003", "43004", "43005", "43006", "43007", "43008",
                "43009"
            ]
        );

        let eleventh = store
            .create_chat_thread("berlin", "codex", "Chat 10", None)
            .unwrap();
        assert_eq!(
            provider_native_thread_port_with_checker(&store, "berlin", eleventh.id, |_| true)
                .unwrap(),
            43010
        );
    }

    #[test]
    fn provider_native_thread_ports_start_above_common_dev_ports() {
        let temp = tempfile::tempdir().unwrap();
        let store = seeded_workspace_store(temp.path());
        let thread = store
            .create_chat_thread("berlin", "codex", "Codex", None)
            .unwrap();

        let port = provider_native_thread_port_with_checker(&store, "berlin", thread.id, |_| true)
            .unwrap();

        assert!(port > 8080);
        assert!(![3000, 5173, 8080].contains(&port));
    }

    #[test]
    fn provider_native_thread_launch_reserves_port_until_process_recorded() {
        let temp = tempfile::tempdir().unwrap();
        let store = seeded_workspace_store(temp.path());
        let first = store
            .create_chat_thread("berlin", "codex", "First", None)
            .unwrap();
        let second = store
            .create_chat_thread("berlin", "claude", "Second", None)
            .unwrap();

        // Which port comes back depends on the host: 43000 sits in Linux's
        // ephemeral range, so a loopback connection that recently used it
        // (even one in TIME_WAIT) moves the reservation to the next free one.
        let reservation = reserve_provider_native_thread_port(&store, "berlin", first.id).unwrap();
        let first_port = reservation.local_addr().unwrap().port();
        assert!(first_port >= PROVIDER_NATIVE_PORT_START);
        assert!(
            TcpListener::bind(("127.0.0.1", first_port)).is_err(),
            "the reservation must keep port {first_port} bound until the process is recorded"
        );

        let second_reservation =
            reserve_provider_native_thread_port(&store, "berlin", second.id).unwrap();

        let second_port = second_reservation.local_addr().unwrap().port();
        assert_ne!(second_port, first_port);
        assert!(second_port >= PROVIDER_NATIVE_PORT_START);
    }

    #[test]
    fn provider_native_thread_launch_reuses_released_reserved_port() {
        let temp = tempfile::tempdir().unwrap();
        let store = seeded_workspace_store(temp.path());
        let first = store
            .create_chat_thread("berlin", "codex", "First", None)
            .unwrap();
        let second = store
            .create_chat_thread("berlin", "codex", "Second", None)
            .unwrap();
        let first_process = record_running_thread_session_with_port(&store, &first, 43000);
        record_running_thread_session_with_port(&store, &second, 43001);
        store
            .mark_session_process_exited(first_process.id, Some(0))
            .unwrap();
        store.close_chat_thread(first.id).unwrap();
        let replacement = store
            .create_chat_thread("berlin", "claude", "Replacement", None)
            .unwrap();

        assert_eq!(
            provider_native_thread_port_with_checker(&store, "berlin", replacement.id, |_| true)
                .unwrap(),
            43000
        );
    }

    #[test]
    fn provider_native_thread_launch_reuses_stale_reserved_port_after_archcar_restart() {
        let temp = tempfile::tempdir().unwrap();
        let store = seeded_workspace_store(temp.path());
        let stale = store
            .create_chat_thread("berlin", "codex", "Stale", None)
            .unwrap();
        record_thread_session_with_port_and_pid(&store, &stale, 43000, exited_child_pid());
        let replacement = store
            .create_chat_thread("berlin", "claude", "Replacement", None)
            .unwrap();

        assert_eq!(
            provider_native_thread_port_with_checker(&store, "berlin", replacement.id, |_| true)
                .unwrap(),
            43000
        );
    }

    #[test]
    fn provider_native_thread_launch_uses_lowest_free_port_across_workspaces() {
        let temp = tempfile::tempdir().unwrap();
        let store = seeded_workspace_store(temp.path());
        let berlin = store
            .create_chat_thread("berlin", "codex", "Berlin", None)
            .unwrap();
        record_running_thread_session_with_port(&store, &berlin, 43000);
        store
            .create(CreateWorkspace {
                repository_name: "demo".to_owned(),
                name: "tokyo".to_owned(),
                branch: "lc/tokyo".to_owned(),
                base_ref: Some("main".to_owned()),
            })
            .unwrap();
        let tokyo = store
            .create_chat_thread("tokyo", "claude", "Tokyo", None)
            .unwrap();

        assert_eq!(
            provider_native_thread_port_with_checker(&store, "tokyo", tokyo.id, |_| true).unwrap(),
            43001
        );
    }

    #[test]
    fn provider_native_thread_launch_skips_unavailable_reserved_ports() {
        let temp = tempfile::tempdir().unwrap();
        let store = seeded_workspace_store(temp.path());
        let first = store
            .create_chat_thread("berlin", "codex", "First", None)
            .unwrap();
        record_running_thread_session_with_port(&store, &first, 43000);
        let thread = store
            .create_chat_thread("berlin", "codex", "Codex", None)
            .unwrap();

        assert_eq!(
            provider_native_thread_port_with_checker(&store, "berlin", thread.id, |port| {
                port != 43001
            })
            .unwrap(),
            43002
        );
    }

    #[test]
    fn archcar_runtime_loop_uses_runtime_session_store_boundary() {
        let source = include_str!("session.rs");
        let broad_store_open = concat!("WorkspaceStore::", "open(&db_path)");

        assert!(source.contains("RuntimeSessionStore::new"));
        assert!(
            !source.contains(broad_store_open),
            "archcar runtime loop should use the narrow runtime session store boundary"
        );
    }

    #[test]
    fn screen_persistence_ignores_codex_timer_repaints_without_semantic_parsing() {
        let first_screen = "\
› Explain this codebase

• Explored
  └ Read main.rs, server.rs

• Working (2m 05s • esc to interrupt) · 1 background terminal running · /ps to …";
        let timer_repaint = "\
› Explain this codebase

• Explored
  └ Read main.rs, server.rs

◦ Working (2m 06s • esc to interrupt) · 1 background terminal running · /ps to …";
        let real_update = "\
› Explain this codebase

• Explored
  └ Read main.rs, server.rs

• Found a real issue in session.rs.

• Working (2m 07s • esc to interrupt) · 1 background terminal running · /ps to …";
        let background_terminal_update = "\
› Explain this codebase

• Explored
  └ Read main.rs, server.rs

• Working (2m 07s • esc to interrupt) · 2 background terminals running · /ps to …";

        let mut last_persisted = None;
        assert!(should_persist_screen_output(
            SessionKind::CODEX,
            &mut last_persisted,
            first_screen
        ));
        assert!(!should_persist_screen_output(
            SessionKind::CODEX,
            &mut last_persisted,
            first_screen
        ));
        assert!(!should_persist_screen_output(
            SessionKind::CODEX,
            &mut last_persisted,
            timer_repaint
        ));
        assert!(should_persist_screen_output(
            SessionKind::CODEX,
            &mut last_persisted,
            background_terminal_update
        ));
        assert!(should_persist_screen_output(
            SessionKind::CODEX,
            &mut last_persisted,
            real_update
        ));

        assert!(timer_repaint.contains("Working (2m 06s"));
    }

    #[test]
    fn codex_screen_readiness_marks_session_ready_without_semantic_message_parsing() {
        let ready_screen = "\
› Follow up

  gpt-5.6-sol medium · ~/archductor/workspaces/demo";
        let working_screen = "\
› Follow up

• Working (12s • esc to interrupt)

  gpt-5.6-sol medium · ~/archductor/workspaces/demo";

        assert!(session_ready_for_visible_screen(
            SessionKind::CODEX,
            ready_screen
        ));
        assert!(!session_ready_for_visible_screen(
            SessionKind::CODEX,
            working_screen
        ));
        assert!(!session_ready_for_visible_screen(
            SessionKind::SHELL,
            ready_screen
        ));
    }

    #[test]
    fn codex_screen_readiness_requires_busy_transition_after_input() {
        let ready_screen = "\
› Follow up

  gpt-5.6-sol medium · ~/archductor/workspaces/demo";
        let working_screen = "\
› Follow up

• Working (12s • esc to interrupt)

  gpt-5.6-sol medium · ~/archductor/workspaces/demo";

        assert!(!session_ready_for_visible_screen_after_busy(
            SessionKind::CODEX,
            ready_screen,
            false
        ));
        assert!(!session_ready_for_visible_screen_after_busy(
            SessionKind::CODEX,
            working_screen,
            true
        ));
        assert!(session_ready_for_visible_screen_after_busy(
            SessionKind::CODEX,
            ready_screen,
            true
        ));
    }

    #[test]
    fn native_thread_resolution_stays_codex_only() {
        assert!(should_attempt_native_thread_resolution(
            SessionKind::CODEX,
            false
        ));
        assert!(!should_attempt_native_thread_resolution(
            SessionKind::CODEX,
            true
        ));
        assert!(!should_attempt_native_thread_resolution(
            SessionKind::SHELL,
            false
        ));
    }

    fn arg_pair(args: &[String], flag: &str) -> Option<String> {
        args.windows(2)
            .find_map(|pair| (pair[0] == flag).then(|| pair[1].clone()))
    }

    #[test]
    fn claude_respawn_after_restart_keeps_the_chosen_model_and_effort() {
        let temp = tempfile::tempdir().unwrap();
        let store = seeded_workspace_store(temp.path());
        let controller = controller_for_kind(SessionKind::CLAUDE);
        let thread = store
            .create_chat_thread("berlin", "claude", "Claude", None)
            .unwrap();

        // `session start --kind claude --model claude-fable-5-2 --effort high`
        let ThreadSessionLaunch { launch: first, .. } = build_thread_session_launch(
            &store,
            "berlin",
            &thread,
            SessionKind::CLAUDE,
            SessionHarnessOptions {
                model: Some("claude-fable-5-2".to_owned()),
                effort_mode: Some("high".to_owned()),
                ..SessionHarnessOptions::default()
            },
            controller.as_ref(),
        )
        .unwrap();
        assert_eq!(
            arg_pair(&first.args, "--model").as_deref(),
            Some("claude-fable-5-2")
        );
        let recorded = store.get_chat_thread_record(thread.id).unwrap();
        assert_eq!(recorded.model.as_deref(), Some("claude-fable-5-2"));
        assert!(
            !recorded
                .harness_metadata
                .as_deref()
                .unwrap()
                .contains("port="),
            "the per-launch port is not a launch option"
        );

        // The daemon restarts; the provider reported its session id; the next
        // message respawns the thread with no options from the client.
        store
            .update_chat_thread_native_id(thread.id, "claude-session-1")
            .unwrap();
        let thread = store.get_chat_thread_record(thread.id).unwrap();
        let ThreadSessionLaunch {
            launch: resumed, ..
        } = build_thread_session_launch(
            &store,
            "berlin",
            &thread,
            SessionKind::CLAUDE,
            SessionHarnessOptions::default(),
            controller.as_ref(),
        )
        .unwrap();

        assert_eq!(
            arg_pair(&resumed.args, "--resume").as_deref(),
            Some("claude-session-1")
        );
        assert_eq!(
            arg_pair(&resumed.args, "--model").as_deref(),
            Some("claude-fable-5-2")
        );
        assert_eq!(arg_pair(&resumed.args, "--effort").as_deref(), Some("high"));
        assert_eq!(
            model_from_harness_metadata(resumed.harness_metadata.as_deref()).as_deref(),
            Some("claude-fable-5-2")
        );
    }

    #[test]
    fn claude_respawn_keeps_a_model_changed_mid_session() {
        // A live model switch restarts claude and records the new controls on
        // the thread in the connection's metadata format; a later respawn
        // must pick that model, not the one the session started with.
        let temp = tempfile::tempdir().unwrap();
        let store = seeded_workspace_store(temp.path());
        let controller = controller_for_kind(SessionKind::CLAUDE);
        let thread = store
            .create_chat_thread(
                "berlin",
                "claude",
                "Claude",
                Some("harness=claude-stream-json;fast=true;model=claude-opus-5-6;approval=never"),
            )
            .unwrap();
        let thread = store
            .update_chat_thread_native_id(thread.id, "claude-session-1")
            .unwrap();

        let ThreadSessionLaunch { launch, .. } = build_thread_session_launch(
            &store,
            "berlin",
            &thread,
            SessionKind::CLAUDE,
            SessionHarnessOptions::default(),
            controller.as_ref(),
        )
        .unwrap();

        assert_eq!(
            arg_pair(&launch.args, "--model").as_deref(),
            Some("claude-opus-5-6")
        );
        // Fast mode without an explicit effort runs claude at low effort.
        assert_eq!(arg_pair(&launch.args, "--effort").as_deref(), Some("low"));
    }

    #[test]
    fn explicit_launch_options_override_the_recorded_ones() {
        let temp = tempfile::tempdir().unwrap();
        let store = seeded_workspace_store(temp.path());
        let controller = controller_for_kind(SessionKind::CLAUDE);
        let thread = store
            .create_chat_thread(
                "berlin",
                "claude",
                "Claude",
                Some(
                    "harness=claude-stream-json;model=claude-fable-5-2;approval=never;effort=high",
                ),
            )
            .unwrap();

        let ThreadSessionLaunch { launch, .. } = build_thread_session_launch(
            &store,
            "berlin",
            &thread,
            SessionKind::CLAUDE,
            SessionHarnessOptions {
                model: Some("claude-sonnet-5-6".to_owned()),
                ..SessionHarnessOptions::default()
            },
            controller.as_ref(),
        )
        .unwrap();

        assert_eq!(
            arg_pair(&launch.args, "--model").as_deref(),
            Some("claude-sonnet-5-6")
        );
        // Fields the caller left out still come from the record.
        assert_eq!(arg_pair(&launch.args, "--effort").as_deref(), Some("high"));
        // What an agent sends with the CLI is told from what the person sends.
        let by_agent = |launch: &SessionLaunch| {
            let set = launch.env.iter().rev();
            set.into_iter()
                .find(|(key, _)| key == crate::mcp_server::AGENT_ENV)
                .map(|(_, value)| value.clone())
        };
        assert_eq!(by_agent(&launch), Some(OsString::from("1")));
        // The daemon knows its agents by a token, which a terminal lacks.
        let last_env = |launch: &SessionLaunch, name: &str| {
            let mut set = launch.env.iter().rev();
            set.find(|(key, _)| key == name)
                .map(|(_, value)| value.to_string_lossy().into_owned())
        };
        let token = last_env(&launch, crate::message_sender::TOKEN_ENV).unwrap();
        assert_eq!(
            crate::message_sender::chat_of_token(store.db_path(), &token).unwrap(),
            Some(thread.id)
        );
        assert_eq!(
            last_env(&launch, "ARCHDUCTOR_SENDER_MARKS").as_deref(),
            Some("1")
        );
        let mut terminal = launch.clone();
        bind_session_to_workspace(&mut terminal, "berlin", thread.id, SessionKind::SHELL);
        bind_session_to_sender(&store, &mut terminal, thread.id, SessionKind::SHELL);
        assert_eq!(
            last_env(&terminal, crate::message_sender::TOKEN_ENV).as_deref(),
            Some("")
        );
        assert_eq!(
            last_env(&terminal, "ARCHDUCTOR_SENDER_MARKS").as_deref(),
            Some("0")
        );
        assert_eq!(by_agent(&terminal), Some(OsString::from("0")));
        assert_eq!(
            store
                .get_chat_thread_record(thread.id)
                .unwrap()
                .model
                .as_deref(),
            Some("claude-sonnet-5-6")
        );
    }

    #[test]
    fn codex_respawn_after_restart_keeps_model_reasoning_and_fast_mode() {
        let temp = tempfile::tempdir().unwrap();
        let store = seeded_workspace_store(temp.path());
        let controller = controller_for_kind(SessionKind::CODEX);
        let thread = store
            .create_chat_thread("berlin", "codex", "Codex", None)
            .unwrap();

        build_thread_session_launch(
            &store,
            "berlin",
            &thread,
            SessionKind::CODEX,
            SessionHarnessOptions {
                model: Some("gpt-5.6-sol".to_owned()),
                reasoning_mode: Some("high".to_owned()),
                fast_mode: true,
                codex_personality: Some("pragmatic".to_owned()),
                ..SessionHarnessOptions::default()
            },
            controller.as_ref(),
        )
        .unwrap();

        let thread = store.get_chat_thread_record(thread.id).unwrap();
        let ThreadSessionLaunch { launch, .. } = build_thread_session_launch(
            &store,
            "berlin",
            &thread,
            SessionKind::CODEX,
            SessionHarnessOptions::default(),
            controller.as_ref(),
        )
        .unwrap();

        // The app-server reads these off the launch metadata into the
        // connection, which sends them with every turn.
        let metadata = launch.harness_metadata.as_deref();
        assert_eq!(
            model_from_harness_metadata(metadata).as_deref(),
            Some("gpt-5.6-sol")
        );
        assert_eq!(
            reasoning_from_harness_metadata(metadata).as_deref(),
            Some("high")
        );
        assert!(fast_from_harness_metadata(metadata));
        assert_eq!(
            personality_from_harness_metadata(metadata).as_deref(),
            Some("pragmatic")
        );
    }

    #[test]
    fn recorded_plan_and_approval_restore_only_where_the_record_owns_them() {
        let thread = |metadata: &str| ChatThreadRecord {
            id: 1,
            workspace_id: 1,
            provider: "x".to_owned(),
            title: "x".to_owned(),
            status: "active".to_owned(),
            native_thread_id: None,
            harness_metadata: Some(metadata.to_owned()),
            model: None,
            created_at: String::new(),
            updated_at: String::new(),
            archived_at: None,
        };
        let record = thread("harness=gemini;plan=true;model=gemini-3;approval=ask;effort=high");

        let gemini = harness_with_thread_launch_options(
            SessionKind::new("gemini"),
            &record,
            SessionHarnessOptions::default(),
        );
        assert!(gemini.plan_mode);
        assert_eq!(gemini.approval_mode.as_deref(), Some("ask"));
        assert_eq!(gemini.model.as_deref(), Some("gemini-3"));
        assert_eq!(gemini.effort_mode.as_deref(), Some("high"));

        // Claude and Codex keep plan/approval in the thread's own columns.
        let claude = harness_with_thread_launch_options(
            SessionKind::CLAUDE,
            &record,
            SessionHarnessOptions::default(),
        );
        assert!(!claude.plan_mode);
        assert!(claude.approval_mode.is_none());
        assert_eq!(claude.model.as_deref(), Some("gemini-3"));

        // A blank requested value does not erase a recorded one.
        let blank = harness_with_thread_launch_options(
            SessionKind::CLAUDE,
            &record,
            SessionHarnessOptions {
                model: Some("  ".to_owned()),
                ..SessionHarnessOptions::default()
            },
        );
        assert_eq!(blank.model.as_deref(), Some("gemini-3"));
    }

    #[test]
    fn codex_thread_launch_without_native_id_starts_clean_session() {
        let temp = tempfile::tempdir().unwrap();
        let store = seeded_workspace_store(temp.path());
        let controller = controller_for_kind(SessionKind::CODEX);

        let ThreadSessionLaunch { launch, .. } = build_thread_session_launch(
            &store,
            "berlin",
            &store
                .create_chat_thread("berlin", "codex", "Codex", None)
                .unwrap(),
            SessionKind::CODEX,
            SessionHarnessOptions::default(),
            controller.as_ref(),
        )
        .unwrap();

        assert_eq!(launch.args, vec!["app-server"]);
        assert!(launch.session_resume_id.is_none());
    }

    #[test]
    fn codex_thread_launch_with_native_id_resumes_that_session() {
        let mut env = EnvGuard::lock();
        let temp = tempfile::tempdir().unwrap();
        let store = seeded_workspace_store(temp.path());
        let controller = controller_for_kind(SessionKind::CODEX);
        let fake_home = temp.path().join("home");
        let rollout_dir = fake_home.join(".codex/sessions/2026/07/18");
        fs::create_dir_all(&rollout_dir).unwrap();
        fs::write(
            rollout_dir.join("rollout-valid.jsonl"),
            format!(
                "{{\"type\":\"session_meta\",\"payload\":{{\"session_id\":\"codex-native-thread\",\"cwd\":\"{}\"}}}}\n",
                store
                    .list()
                    .unwrap()
                    .into_iter()
                    .find(|workspace| workspace.name == "berlin")
                    .unwrap()
                    .path
                    .display()
            ),
        )
        .unwrap();
        env.set("HOME", &fake_home);

        let ThreadSessionLaunch { launch, .. } = build_thread_session_launch(
            &store,
            "berlin",
            &store
                .create_chat_thread("berlin", "codex", "Codex", None)
                .and_then(|thread| {
                    store.update_chat_thread_native_id(thread.id, "codex-native-thread")
                })
                .unwrap(),
            SessionKind::CODEX,
            SessionHarnessOptions::default(),
            controller.as_ref(),
        )
        .unwrap();

        assert_eq!(launch.args, vec!["app-server"]);
        assert_eq!(
            launch.session_resume_id.as_deref(),
            Some("codex-native-thread")
        );
    }

    #[test]
    fn codex_thread_launch_clears_native_id_when_rollout_is_missing() {
        let mut env = EnvGuard::lock();
        let temp = tempfile::tempdir().unwrap();
        let store = seeded_workspace_store(temp.path());
        let controller = controller_for_kind(SessionKind::CODEX);
        let fake_home = temp.path().join("home");
        fs::create_dir_all(fake_home.join(".codex/sessions")).unwrap();
        env.set("HOME", &fake_home);
        let thread = store
            .create_chat_thread("berlin", "codex", "Codex", None)
            .and_then(|thread| store.update_chat_thread_native_id(thread.id, "missing-rollout"))
            .unwrap();
        store
            .append_chat_message(thread.id, "user", "continue the fix", "user_send")
            .unwrap();

        let ThreadSessionLaunch {
            launch,
            startup_recovery_context,
            ..
        } = build_thread_session_launch(
            &store,
            "berlin",
            &thread,
            SessionKind::CODEX,
            SessionHarnessOptions::default(),
            controller.as_ref(),
        )
        .unwrap();

        assert_eq!(launch.args, vec!["app-server"]);
        assert!(launch.session_resume_id.is_none());
        let recovery_context = startup_recovery_context.unwrap();
        assert!(recovery_context.contains("Missing Codex rollout thread id: missing-rollout"));
        assert!(recovery_context.contains("- received: continue the fix"));
        assert!(store
            .get_chat_thread_record(thread.id)
            .unwrap()
            .native_thread_id
            .is_none());
    }

    #[test]
    fn managed_session_store_uses_app_shared_provider_settings() {
        let mut env = EnvGuard::lock();
        let temp = tempfile::tempdir().unwrap();
        drop(seeded_workspace_store(temp.path()));
        let config_home = temp.path().join("xdg/config");
        let settings_path = config_home.join("archductor/settings.toml");
        fs::create_dir_all(settings_path.parent().unwrap()).unwrap();
        fs::write(
            settings_path,
            "codex_executable_path = \"/shared/bin/codex\"\n",
        )
        .unwrap();
        env.set("XDG_CONFIG_HOME", &config_home);

        let store =
            open_managed_session_store(temp.path().join("state.db"), temp.path().join("logs"))
                .unwrap();
        drop(env);
        assert_eq!(
            store
                .session_launch("berlin", SessionKind::CODEX)
                .unwrap()
                .program,
            PathBuf::from("/shared/bin/codex")
        );
    }

    #[test]
    fn session_kind_detection_restores_runtime_supported_harnesses() {
        assert_eq!(
            session_kind_from_command("codex --no-alt-screen"),
            Some(SessionKind::CODEX)
        );
        assert_eq!(session_kind_from_command("codex"), Some(SessionKind::CODEX));
        assert_eq!(
            session_kind_from_command("claude --print"),
            Some(SessionKind::CLAUDE)
        );
        assert_eq!(
            session_kind_from_command("bash -lc ls"),
            Some(SessionKind::SHELL)
        );
        assert_eq!(session_kind_from_command(""), None);
    }

    #[test]
    fn adopt_running_session_marks_dead_codex_record_exited() {
        let temp = tempfile::tempdir().unwrap();
        let store = seeded_workspace_store(temp.path());
        let thread = store
            .create_chat_thread("berlin", "codex", "Codex", None)
            .unwrap();
        let launch = store.session_launch("berlin", SessionKind::CODEX).unwrap();
        let process = store
            .record_session_process_for_thread("berlin", thread.id, &launch, exited_child_pid())
            .unwrap();

        let adopted = adopt_running_session(&store, "berlin", SessionKind::CODEX).unwrap();

        assert!(adopted.is_none());
        let reconciled = store.get_process_record(process.id).unwrap();
        assert_eq!(reconciled.status, ProcessStatus::Exited);
        assert!(reconciled.ended_at.is_some());
    }

    #[test]
    fn adopt_running_session_ignores_non_archcar_owned_records() {
        let temp = tempfile::tempdir().unwrap();
        let data_logs_dir = temp.path().join("data-logs");
        let archcar_logs_dir = temp.path().join("state-logs");
        let data_store = seeded_workspace_store_with_logs(temp.path(), &data_logs_dir);
        let thread = data_store
            .create_chat_thread("berlin", "codex", "Codex", None)
            .unwrap();
        let launch = data_store
            .session_launch("berlin", SessionKind::CODEX)
            .unwrap();
        let process = data_store
            .record_session_process_for_thread("berlin", thread.id, &launch, exited_child_pid())
            .unwrap();
        assert!(process.log_path.starts_with(&data_logs_dir));

        let archcar_store =
            WorkspaceStore::open_with_logs(temp.path().join("state.db"), &archcar_logs_dir)
                .unwrap();
        let adopted = adopt_running_session(&archcar_store, "berlin", SessionKind::CODEX).unwrap();

        assert!(adopted.is_none());
        let unchanged = data_store.get_process_record(process.id).unwrap();
        assert_eq!(unchanged.status, ProcessStatus::Running);
        assert!(unchanged.ended_at.is_none());
    }

    #[test]
    fn restore_managed_session_ignores_non_archcar_owned_records() {
        let temp = tempfile::tempdir().unwrap();
        let data_logs_dir = temp.path().join("data-logs");
        let archcar_logs_dir = temp.path().join("state-logs");
        let store = seeded_workspace_store_with_logs(temp.path(), &data_logs_dir);
        let thread = store
            .create_chat_thread("berlin", "codex", "Codex", None)
            .unwrap();
        let launch = store.session_launch("berlin", SessionKind::CODEX).unwrap();
        let process = store
            .record_session_process_for_thread("berlin", thread.id, &launch, std::process::id())
            .unwrap();
        assert!(process.log_path.starts_with(&data_logs_dir));

        let (event_tx, _event_rx) = mpsc::channel();
        let restored = restore_managed_session(
            temp.path().join("state.db"),
            archcar_logs_dir,
            process.id,
            event_tx,
        )
        .unwrap();

        assert!(restored.is_none());
        let unchanged = store.get_process_record(process.id).unwrap();
        assert_eq!(unchanged.status, ProcessStatus::Running);
        assert!(unchanged.ended_at.is_none());
    }

    #[test]
    fn restore_managed_session_leaves_an_unmarked_provider_native_process_alone() {
        let temp = tempfile::tempdir().unwrap();
        let store = seeded_workspace_store(temp.path());
        let thread = store
            .create_chat_thread("berlin", "codex", "Codex", None)
            .unwrap();
        let mut launch = store.session_launch("berlin", SessionKind::CODEX).unwrap();
        launch.harness_metadata = Some("harness=codex-app-server;port=43000".to_owned());
        let mut child = ProcessCommand::new("sleep").arg("30").spawn().unwrap();
        let process = store
            .record_session_process_for_thread("berlin", thread.id, &launch, child.id())
            .unwrap();
        let (event_tx, _event_rx) = mpsc::channel();

        let restored = restore_managed_session(
            temp.path().join("state.db"),
            temp.path().join("logs"),
            process.id,
            event_tx,
        )
        .unwrap();

        assert!(restored.is_none());
        let left = store.get_process_record(process.id).unwrap();
        assert_eq!(left.status, ProcessStatus::Running);
        assert!(child.try_wait().unwrap().is_none(), "it was ended");
        child.kill().unwrap();
        let _ = child.wait();
    }

    #[cfg(unix)]
    #[test]
    fn restore_managed_session_leaves_an_unmarked_shell_alone() {
        let temp = tempfile::tempdir().unwrap();
        let store = seeded_workspace_store(temp.path());
        let thread = store
            .create_chat_thread("berlin", "shell", "Shell", None)
            .unwrap();
        let launch = store.session_launch("berlin", SessionKind::SHELL).unwrap();
        let mut child = ProcessCommand::new("/bin/sh")
            .args(["-c", "while :; do sleep 1; done"])
            .spawn()
            .unwrap();
        let process = store
            .record_session_process_for_thread("berlin", thread.id, &launch, child.id())
            .unwrap();
        let (event_tx, _event_rx) = mpsc::channel();

        let restored = restore_managed_session(
            temp.path().join("state.db"),
            temp.path().join("logs"),
            process.id,
            event_tx,
        )
        .unwrap();

        assert!(restored.is_none());
        let left = store.get_process_record(process.id).unwrap();
        assert_eq!(left.status, ProcessStatus::Running);
        assert!(child.try_wait().unwrap().is_none(), "it was ended");
        child.kill().unwrap();
        let _ = child.wait();
    }

    #[test]
    fn pty_screen_snapshot_writer_is_disabled_without_explicit_flag() {
        let temp = tempfile::tempdir().unwrap();
        write_pty_screen_snapshot(temp.path(), "archcar", 7, "hello\nworld\n");
        assert!(!temp.path().join("pty-screens.log").exists());
    }

    fn seeded_workspace_store(root: &Path) -> WorkspaceStore {
        seeded_workspace_store_with_logs(root, &root.join("logs"))
    }

    fn recv_archcar_event_until(
        receiver: &Receiver<ArchcarEvent>,
        predicate: impl Fn(&ArchcarEvent) -> bool,
    ) {
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        loop {
            let remaining = deadline.saturating_duration_since(std::time::Instant::now());
            let event = receiver
                .recv_timeout(remaining)
                .expect("timed out waiting for archcar event");
            if predicate(&event) {
                return;
            }
        }
    }

    fn wait_for_snapshot_readiness(snapshot: &Arc<Mutex<SessionSnapshot>>, expected: bool) {
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        loop {
            if snapshot.lock().unwrap().ready == expected {
                return;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "timed out waiting for snapshot readiness={expected}"
            );
            thread::sleep(Duration::from_millis(10));
        }
    }

    fn record_running_thread_session_with_port(
        store: &WorkspaceStore,
        thread: &ChatThreadRecord,
        port: u16,
    ) -> ProcessRecord {
        record_thread_session_with_port_and_pid(store, thread, port, std::process::id())
    }

    fn record_thread_session_with_port_and_pid(
        store: &WorkspaceStore,
        thread: &ChatThreadRecord,
        port: u16,
        pid: u32,
    ) -> ProcessRecord {
        let kind = match thread.provider.as_str() {
            "codex" => SessionKind::CODEX,
            "claude" => SessionKind::CLAUDE,
            other => panic!("unexpected provider {other}"),
        };
        let mut launch = store.session_launch("berlin", kind).unwrap();
        launch.harness_metadata = Some(format!(
            "harness={};port={port}",
            match kind {
                SessionKind::CODEX => "codex-app-server",
                SessionKind::CLAUDE => "claude-stream-json",
                _ => "shell",
            }
        ));
        store
            .record_session_process_for_thread("berlin", thread.id, &launch, pid)
            .unwrap()
    }

    fn seeded_workspace_store_with_logs(root: &Path, logs_dir: &Path) -> WorkspaceStore {
        let repo_path = init_repo(root.join("demo"));
        let db_path = root.join("state.db");
        RepositoryStore::open(&db_path)
            .unwrap()
            .add(AddRepository {
                name: Some("demo".to_owned()),
                root_path: repo_path,
                default_branch: Some("main".to_owned()),
                remote_name: "origin".to_owned(),
                workspace_parent_path: Some(root.join("workspaces/demo")),
            })
            .unwrap();
        let store = WorkspaceStore::open_with_logs(&db_path, logs_dir).unwrap();
        store
            .create(CreateWorkspace {
                repository_name: "demo".to_owned(),
                name: "berlin".to_owned(),
                branch: "lc/berlin".to_owned(),
                base_ref: Some("main".to_owned()),
            })
            .unwrap();
        store
    }

    fn init_repo(path: PathBuf) -> PathBuf {
        fs::create_dir(&path).unwrap();
        Command::new("git")
            .args(["init", "--initial-branch", "main"])
            .arg(&path)
            .status()
            .unwrap();
        fs::write(path.join("README.md"), "demo\n").unwrap();
        Command::new("git")
            .arg("-C")
            .arg(&path)
            .args(["add", "."])
            .status()
            .unwrap();
        Command::new("git")
            .arg("-C")
            .arg(&path)
            .args([
                "-c",
                "user.name=Archductor",
                "-c",
                "user.email=archductor@example.test",
                "-c",
                "commit.gpgsign=false",
                "commit",
                "-m",
                "initial",
            ])
            .status()
            .unwrap();
        path
    }

    fn exited_child_pid() -> u32 {
        let mut child = Command::new("sh")
            .arg("-c")
            .arg("exit 0")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let pid = child.id();
        child.wait().unwrap();
        pid
    }

    #[test]
    fn codex_immediate_input_routes_to_active_turn_or_new_turn() {
        assert_eq!(
            codex_input_route(ArchcarInputDelivery::Immediate, Some("turn-7")),
            CodexInputRoute::Steer {
                expected_turn_id: "turn-7".to_owned(),
            }
        );
        assert_eq!(
            codex_input_route(ArchcarInputDelivery::Immediate, None),
            CodexInputRoute::Start
        );
        assert_eq!(
            codex_input_route(ArchcarInputDelivery::Auto, Some("turn-7")),
            CodexInputRoute::Start
        );
    }

    #[test]
    fn codex_immediate_steer_error_retries_once_as_start() {
        let immediate = PendingCodexInputRequest {
            kind: CodexInputRequestKind::ImmediateSteer,
            local_input_id: "input-1".to_owned(),
            input: "adjust course".to_owned(),
            turn_id: Some("turn-7".to_owned()),
        };
        assert_eq!(
            codex_input_response_action(&immediate, true),
            CodexInputResponseAction::RetryStart
        );

        let auto = PendingCodexInputRequest {
            kind: CodexInputRequestKind::AutoSteer,
            local_input_id: "input-1".to_owned(),
            input: "adjust course".to_owned(),
            turn_id: Some("turn-7".to_owned()),
        };
        assert_eq!(
            codex_input_response_action(&auto, true),
            CodexInputResponseAction::RetryStart
        );

        let fallback = PendingCodexInputRequest {
            kind: CodexInputRequestKind::ImmediateFallbackStart,
            local_input_id: "input-1".to_owned(),
            input: "adjust course".to_owned(),
            turn_id: None,
        };
        assert_eq!(
            codex_input_response_action(&fallback, true),
            CodexInputResponseAction::ReportError
        );
        assert_eq!(
            codex_input_response_action(&fallback, false),
            CodexInputResponseAction::Complete
        );
    }

    /// A scripted ACP agent. `ok` answers the handshake and every prompt
    /// (slowly, so a second prompt arrives while the first is still running);
    /// `reject_new` refuses `session/new`; `prompt_error` fails every prompt.
    const FAKE_ACP_AGENT: &str = r#"
import json, sys, time
mode = sys.argv[1]
def send(message):
    sys.stdout.write(json.dumps(message) + "\n")
    sys.stdout.flush()
while True:
    line = sys.stdin.readline()
    if not line:
        break
    message = json.loads(line)
    method, request_id = message.get("method"), message.get("id")
    if method == "initialize":
        send({"jsonrpc": "2.0", "id": request_id, "result": {"protocolVersion": 1, "agentCapabilities": {}}})
    elif method == "session/new":
        if mode == "reject_new":
            send({"jsonrpc": "2.0", "id": request_id, "error": {"code": -32603, "message": "not authenticated"}})
        else:
            send({"jsonrpc": "2.0", "id": request_id, "result": {"sessionId": "sess-fake"}})
    elif method == "session/prompt":
        if mode == "prompt_error":
            send({"jsonrpc": "2.0", "id": request_id, "error": {"code": -32000, "message": "context length exceeded"}})
            continue
        time.sleep(0.4)
        text = message["params"]["prompt"][0]["text"].strip().splitlines()[-1]
        send({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "sess-fake", "update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "reply to " + text}}}})
        send({"jsonrpc": "2.0", "id": request_id, "result": {"stopReason": "end_turn"}})
"#;

    struct FakeAcpSession {
        _temp: tempfile::TempDir,
        store: WorkspaceStore,
        db_path: PathBuf,
        thread: ChatThreadRecord,
        process: ProcessRecord,
        pid: u32,
        snapshot: Arc<Mutex<SessionSnapshot>>,
        command_tx: Sender<SessionCommand>,
        event_rx: Receiver<ArchcarEvent>,
        loop_thread: thread::JoinHandle<()>,
    }

    fn record_acp_thread_session(
        store: &WorkspaceStore,
        thread: &ChatThreadRecord,
        pid: u32,
    ) -> ProcessRecord {
        let kind = SessionKind::new(&thread.provider);
        let launch = store.session_launch("berlin", kind).unwrap();
        store
            .record_session_process_for_thread("berlin", thread.id, &launch, pid)
            .unwrap()
    }

    fn start_fake_acp_session(mode: &str) -> FakeAcpSession {
        let temp = tempfile::tempdir().unwrap();
        let store = seeded_workspace_store(temp.path());
        let thread = store
            .create_chat_thread("berlin", "gemini", "Gemini", None)
            .unwrap();
        let script = temp.path().join("fake_acp_agent.py");
        fs::write(&script, FAKE_ACP_AGENT).unwrap();
        let mut child = ProcessCommand::new("python3")
            .arg("-u")
            .arg(&script)
            .arg(mode)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let pid = child.id();
        let stdin = child.stdin.take().unwrap();
        let stdout = child.stdout.take().unwrap();
        let process = record_acp_thread_session(&store, &thread, pid);
        let connection = ProviderProcessConnection {
            child,
            stdin,
            stdout_rx: spawn_stdout_line_reader(stdout),
            next_read_line: 0,
            native_thread_id: None,
            program: PathBuf::from("python3"),
            env: Vec::new(),
            cwd: temp.path().to_path_buf(),
            model: None,
            approval_policy: None,
            reasoning_mode: None,
            effort_mode: None,
            personality: None,
            fast_mode: false,
            pending_recovery_context: None,
        };
        let snapshot = Arc::new(Mutex::new(running_session_snapshot(
            process.id,
            thread.id,
            "berlin".to_owned(),
            SessionKind::new("gemini"),
            pid,
            false,
        )));
        let snapshot_for_loop = Arc::clone(&snapshot);
        let (command_tx, command_rx) = mpsc::channel();
        let (event_tx, event_rx) = mpsc::channel();
        let db_path = temp.path().join("state.db");
        let loop_db_path = db_path.clone();
        let loop_thread = thread::spawn(move || {
            run_acp_session_loop(
                loop_db_path,
                snapshot_for_loop,
                connection,
                command_rx,
                event_tx,
            )
        });
        FakeAcpSession {
            _temp: temp,
            store,
            db_path,
            thread,
            process,
            pid,
            snapshot,
            command_tx,
            event_rx,
            loop_thread,
        }
    }

    fn send_acp_input(session: &FakeAcpSession, input: &str) {
        session
            .command_tx
            .send(SessionCommand::SendInput {
                input: input.to_owned(),
                visible_input: None,
                kind: ArchcarInputKind::User,
                delivery: ArchcarInputDelivery::Auto,
                ack: None,
            })
            .unwrap();
    }

    /// Polls the persisted transcript until `done` holds or five seconds pass,
    /// and returns what it last saw either way.
    fn wait_for_provider_events(
        session: &FakeAcpSession,
        done: impl Fn(&[crate::provider_events::ProviderEventRecord]) -> bool,
    ) -> Vec<crate::provider_events::ProviderEventRecord> {
        let events_store = crate::provider_events::ProviderEventStore::new(&session.db_path);
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        loop {
            let events = events_store
                .list_for_chat_thread(session.thread.id)
                .unwrap();
            if done(&events) || std::time::Instant::now() >= deadline {
                return events;
            }
            thread::sleep(Duration::from_millis(25));
        }
    }

    fn turn_records(
        events: &[crate::provider_events::ProviderEventRecord],
    ) -> Vec<(String, ProviderEventPhase)> {
        events
            .iter()
            .filter(|event| event.kind == ProviderEventKind::Turn)
            .map(|event| {
                (
                    event.provider_item_id.clone().unwrap_or_default(),
                    event.phase,
                )
            })
            .collect()
    }

    fn stop_fake_acp_session(session: FakeAcpSession) {
        let _ = session.command_tx.send(SessionCommand::Kill(None));
        drop(session.command_tx);
        session.loop_thread.join().unwrap();
    }

    /// ACP allows one prompt in flight. A second message sent while the first
    /// turn is running (`session send --immediate`, or a direct send that the
    /// readiness check let through) must wait its turn, not take over the
    /// first one's slot and lose its completion.
    #[cfg(target_os = "linux")]
    #[test]
    fn acp_prompt_sent_mid_turn_waits_and_both_turns_complete_in_order() {
        let session = start_fake_acp_session("ok");
        recv_archcar_event_until(
            &session.event_rx,
            |event| matches!(event, ArchcarEvent::SessionReady { session_id, .. } if *session_id == session.process.id),
        );

        send_acp_input(&session, "first question");
        send_acp_input(&session, "second question");

        let events = wait_for_provider_events(&session, |events| turn_records(events).len() >= 2);
        let turns = turn_records(&events);
        let replies: Vec<String> = events
            .iter()
            .filter(|event| event.kind == ProviderEventKind::AssistantOutput)
            .map(|event| {
                event.normalized_payload["body"]
                    .as_str()
                    .unwrap_or_default()
                    .to_owned()
            })
            .collect();
        stop_fake_acp_session(session);

        assert_eq!(
            turns,
            vec![
                ("turn-3".to_owned(), ProviderEventPhase::Completed),
                ("turn-4".to_owned(), ProviderEventPhase::Completed),
            ],
            "both turns must complete, in order"
        );
        assert_eq!(
            replies,
            vec![
                "reply to first question".to_owned(),
                "reply to second question".to_owned(),
            ],
            "each turn keeps its own reply"
        );
    }

    /// An agent that refuses `session/new` leaves no usable session. The
    /// child must not be left running behind a session that can never take a
    /// prompt, and the session has to end in a terminal state.
    #[cfg(target_os = "linux")]
    #[test]
    fn acp_rejected_session_new_kills_the_agent_and_ends_the_session() {
        let session = start_fake_acp_session("reject_new");
        recv_archcar_event_until(
            &session.event_rx,
            |event| matches!(event, ArchcarEvent::SessionError { session_id, .. } if *session_id == Some(session.process.id)),
        );

        let deadline = std::time::Instant::now() + Duration::from_secs(3);
        while !session.loop_thread.is_finished() && std::time::Instant::now() < deadline {
            thread::sleep(Duration::from_millis(25));
        }
        let loop_ended_on_its_own = session.loop_thread.is_finished();
        let child_alive = terminal_process_alive(session.pid);
        let record = session
            .store
            .get_process_record(session.process.id)
            .unwrap();
        let snapshot = session.snapshot.lock().unwrap().clone();
        let pid = session.pid;
        // Before the session ends: once the agent has gone, its number may
        // belong to another process.
        if child_alive {
            let _ = ProcessCommand::new("kill").arg(pid.to_string()).status();
        }
        stop_fake_acp_session(session);

        assert!(
            loop_ended_on_its_own,
            "the session loop kept polling a dead ACP session"
        );
        assert!(!child_alive, "the rejected ACP agent was left running");
        assert_ne!(
            record.status,
            ProcessStatus::Running,
            "the process row still reads running"
        );
        assert_eq!(snapshot.status, ProcessStatus::Exited);
        assert_eq!(snapshot.runtime_state, AgentSessionState::Failed);
    }

    /// A JSON-RPC error answering a prompt ends that turn as failed in the
    /// saved transcript, rather than leaving it running forever.
    #[cfg(target_os = "linux")]
    #[test]
    fn acp_prompt_error_persists_the_turn_as_failed() {
        let session = start_fake_acp_session("prompt_error");
        recv_archcar_event_until(
            &session.event_rx,
            |event| matches!(event, ArchcarEvent::SessionReady { session_id, .. } if *session_id == session.process.id),
        );

        send_acp_input(&session, "too long");

        let events = wait_for_provider_events(&session, |events| !turn_records(events).is_empty());
        let turns = turn_records(&events);
        stop_fake_acp_session(session);

        assert_eq!(
            turns,
            vec![("turn-3".to_owned(), ProviderEventPhase::Failed)],
            "the failed prompt's turn must be recorded as failed"
        );
    }

    /// Two chats on the same ACP provider each number their standalone
    /// updates from 1. Those rows must not share an identity, or the second
    /// chat's rows overwrite the first's.
    #[test]
    fn concurrent_acp_chats_keep_their_own_standalone_update_rows() {
        let temp = tempfile::tempdir().unwrap();
        let store = seeded_workspace_store(temp.path());
        let db_path = temp.path().join("state.db");
        let events_store = crate::provider_events::ProviderEventStore::new(&db_path);
        let mut chats = Vec::new();
        for (index, native_session) in ["sess-a", "sess-b"].into_iter().enumerate() {
            let thread = store
                .create_chat_thread("berlin", "gemini", &format!("Gemini {index}"), None)
                .unwrap();
            let process = record_acp_thread_session(&store, &thread, 40_000 + index as u32);
            let mut adapter = AcpAdapter::new(
                SessionKind::new("gemini"),
                &HarnessAdapterContext {
                    session_id: process.id,
                    thread_id: thread.id,
                    workspace: "berlin".to_owned(),
                    native_session_id: None,
                    controls: DesiredHarnessControls::default(),
                },
            );
            let mut lines = vec![format!(
                r#"{{"jsonrpc":"2.0","id":2,"result":{{"sessionId":"{native_session}"}}}}"#
            )];
            lines.push(format!(
                r#"{{"jsonrpc":"2.0","method":"session/update","params":{{"sessionId":"{native_session}","update":{{"sessionUpdate":"available_commands_update","availableCommands":[]}}}}}}"#
            ));
            lines.push(format!(
                r#"{{"jsonrpc":"2.0","method":"session/update","params":{{"sessionId":"{native_session}","update":{{"sessionUpdate":"brand_new_thing","content":{{"type":"text","text":"from {native_session}"}}}}}}}}"#
            ));
            for line in lines {
                for effect in adapter
                    .observe_native(NativeRecord {
                        provider_key: "gemini",
                        payload: line.into_bytes(),
                    })
                    .unwrap()
                {
                    if let HarnessEffect::ProviderEvent(draft) = effect {
                        events_store.upsert_event(&draft).unwrap();
                    }
                }
            }
            chats.push(thread);
        }

        for (thread, native_session) in chats.iter().zip(["sess-a", "sess-b"]) {
            let rows = events_store.list_for_chat_thread(thread.id).unwrap();
            assert_eq!(rows.len(), 2, "chat {native_session} lost rows: {rows:?}");
            assert!(rows
                .iter()
                .any(|row| row.kind == ProviderEventKind::EnvironmentConfigModel));
            assert!(rows.iter().any(|row| row.kind == ProviderEventKind::Unknown
                && row.normalized_payload["body"] == format!("from {native_session}")));
        }
    }

    fn send_immediate_acp_input(session: &FakeAcpSession, input: &str) {
        session
            .command_tx
            .send(SessionCommand::SendInput {
                input: input.to_owned(),
                visible_input: Some(format!("visible {input}")),
                kind: ArchcarInputKind::User,
                delivery: ArchcarInputDelivery::Immediate,
                ack: None,
            })
            .unwrap();
    }

    /// `--immediate` is acknowledged before the loop sees it and carries no
    /// queue claim, so nothing else remembers it. A session that ends while
    /// holding one must put it on the thread's queue, not drop it.
    #[cfg(target_os = "linux")]
    #[test]
    fn acp_immediate_input_held_behind_a_turn_survives_the_session_ending() {
        let session = start_fake_acp_session("ok");
        recv_archcar_event_until(
            &session.event_rx,
            |event| matches!(event, ArchcarEvent::SessionReady { session_id, .. } if *session_id == session.process.id),
        );

        // One channel, so the loop takes these in order within one pass: the
        // first opens a turn, the second is held behind it, the kill ends the
        // session before that turn can answer.
        send_acp_input(&session, "first question");
        send_immediate_acp_input(&session, "second question");
        session.command_tx.send(SessionCommand::Kill(None)).unwrap();
        let store = WorkspaceStore::open_app(&session.db_path).unwrap();
        let thread_id = session.thread.id;
        stop_fake_acp_session(session);

        let queued = store.list_queued_chat_inputs(thread_id).unwrap();
        assert_eq!(
            queued
                .iter()
                .map(|item| (item.input.as_str(), item.visible_input.as_deref()))
                .collect::<Vec<_>>(),
            vec![("second question", Some("visible second question"))],
            "the acknowledged message vanished with the session"
        );
    }

    /// The same promise on the failed-handshake exit: a message held waiting
    /// for `session/new` outlives the agent that rejected it.
    #[cfg(target_os = "linux")]
    #[test]
    fn acp_immediate_input_held_through_a_rejected_handshake_is_queued() {
        let session = start_fake_acp_session("reject_new");
        send_immediate_acp_input(&session, "early question");
        let store = WorkspaceStore::open_app(&session.db_path).unwrap();
        let thread_id = session.thread.id;
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while !session.loop_thread.is_finished() && std::time::Instant::now() < deadline {
            thread::sleep(Duration::from_millis(25));
        }
        stop_fake_acp_session(session);

        let queued = store.list_queued_chat_inputs(thread_id).unwrap();
        assert_eq!(
            queued
                .iter()
                .map(|item| item.input.as_str())
                .collect::<Vec<_>>(),
            vec!["early question"],
            "the acknowledged message vanished with the session"
        );
    }
}
