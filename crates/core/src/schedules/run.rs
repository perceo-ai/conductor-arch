//! Takes the runs further. The daemon calls [`tick`] every few seconds.

use anyhow::Result;
use rusqlite::{params, OptionalExtension};

use super::times::Zone;
use super::{
    store, RunState, Schedule, ScheduleRun, Target, AT_ONCE, FAILURES_BEFORE_PAUSE,
    LATEST_START_SECONDS, LONGEST_WORK_SECONDS,
};
use crate::chat_transcript::{build_chat_transcript, EntryKind, TranscriptOptions};
use crate::message_sender::Sender;
use crate::provider_events::ProviderEventStore;
use crate::turn_stop::{epoch_now, ChatStop, TurnStopCause, CONTINUE_INPUT};
use crate::workspace::WorkspaceStore;

/// How long an agent must have had nothing to do before its turn counts as
/// over: it may still take the next message or go on by itself.
const SETTLED_SECONDS: i64 = 15;
/// The same where something may yet put it to work again, such as the restart
/// that cut it off.
const GIVEN_UP_SECONDS: i64 = 2 * 60;
/// How long to wait for what an agent left running, which may be a server that
/// never ends.
const BACKGROUND_SECONDS: i64 = 60 * 60;
/// How long an agent may take to start.
const START_SECONDS: i64 = 10 * 60;
/// How long after its reset a usage limit still counts as the reason to wait.
const LIMIT_SECONDS: i64 = 12 * 60 * 60;
/// How much of the last answer the history keeps.
const RESULT_CHARS: usize = 600;

/// What the agent of a chat does just now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Agent {
    Busy,
    /// Waits for the person's answer or permission.
    Asking,
    Idle,
    /// Has ended its turn, but something it started goes on and may wake it.
    Background,
    /// There is no session for the chat.
    Absent,
}

/// What only the daemon can do. Each may take a while.
pub trait Host {
    fn agent(&self, thread_id: i64) -> Result<Agent>;
    /// Makes a workspace from the repository's base branch and gives its name.
    fn create_workspace(&self, repository: &str, name: &str) -> Result<String>;
    fn create_chat(&self, workspace: &str, provider: &str, title: &str) -> Result<i64>;
    /// Puts `text` behind what the chat has waiting and sees to its agent.
    fn send(&self, chat: &ChatTarget, text: String, shown: &str) -> Result<()>;
    fn open_pull_request(&self, workspace: &str, title: &str) -> Result<()>;
    /// Ends the agent of a chat, with all it started.
    fn stop(&self, thread_id: i64) -> Result<()>;
    /// Ends the agents of a workspace and archives it; with `remove`, its
    /// folder and local branch go too. The chats stay either way.
    fn put_away(&self, workspace: &str, remove: bool) -> Result<()>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatTarget {
    pub workspace: String,
    pub thread_id: i64,
    pub provider: String,
    pub model: Option<String>,
}

/// What a look changed.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Ticked {
    pub changed: bool,
    /// Schedules that paused themselves just now.
    pub paused: Vec<Schedule>,
}

/// One look at everything. Runs begin only when `settled`: right after the
/// machine wakes there is no network yet.
pub fn tick(
    store: &WorkspaceStore,
    host: &impl Host,
    zone: &impl Zone,
    now: i64,
    settled: bool,
) -> Result<Ticked> {
    let mut ticked = Ticked::default();
    // What goes wrong with one schedule or run must not hold up the others.
    for schedule in store.schedules()?.schedules {
        match plan(store, &schedule, zone, now) {
            Ok(changed) => ticked.changed |= changed,
            Err(err) => {
                tracing::warn!(schedule = schedule.id, error = %format!("{err:#}"), "could not plan a schedule");
            }
        }
    }
    if !settled {
        return Ok(ticked);
    }
    let mut at_work = 0;
    let runs = store.open_schedule_runs()?;
    for run in runs.iter().filter(|run| run.state == RunState::Working) {
        // What it waits for a limit or the person is not its own time.
        let worked = store.run_worked(run.id, !run.held, now).unwrap_or(0);
        let too_long = worked >= LONGEST_WORK_SECONDS;
        let looked = look_after(store, host, run, too_long, now)
            .or_else(|err| match run.thread_id {
                Some(thread_id) if too_long => give_up(store, host, run, thread_id, now),
                _ => Err(err),
            })
            .unwrap_or_else(|err| {
                // Its agent may be at work all the same, so it keeps its place.
                let why = format!("It cannot be looked after just now: {err:#}");
                if store.note_run(run.id, &why, false).unwrap_or(true) {
                    tracing::warn!(run = run.id, error = %format!("{err:#}"), "could not look after a scheduled run");
                    ticked.changed = true;
                }
                Looked::AtWork
            });
        at_work += usize::from(looked == Looked::AtWork);
        ticked.changed |= looked != Looked::AtWork && looked != Looked::Held;
        if looked == Looked::Ended {
            after_the_end(store, host, run, now, &mut ticked);
        }
    }
    for run in runs.iter().filter(|run| run.state == RunState::Waiting) {
        if at_work >= AT_ONCE {
            break;
        }
        let begun = store.take_schedule_run(run.id, now).and_then(|taken| {
            ticked.changed |= taken;
            Ok(taken && begin(store, host, run, now, &mut ticked)?)
        });
        at_work += usize::from(begun.unwrap_or_else(|err| {
            tracing::warn!(run = run.id, error = %format!("{err:#}"), "could not begin a scheduled run");
            true
        }));
    }
    Ok(ticked)
}

/// Notes the times that have come and the next one. Returns whether any had.
/// `schedule` may be behind: a pause that came after it was read stands.
pub(super) fn plan(
    store: &WorkspaceStore,
    schedule: &Schedule,
    zone: &impl Zone,
    now: i64,
) -> Result<bool> {
    let when = &schedule.spec.when;
    let waiting = schedule
        .last_run
        .as_ref()
        .filter(|run| run.state == RunState::Waiting && !run.by_hand);
    let mut changed = false;
    if let Some(run) = waiting.filter(|run| run.due_at < now - LATEST_START_SECONDS) {
        changed |= store.miss_waiting_run(run.id, now)?;
    }
    let Some(next_at) = schedule.next_at else {
        return Ok(changed);
    };
    let next = store::next(when, now, zone)?;
    if next_at > now {
        // The same time, unless the clock here follows other rules by now.
        let moved = next != next_at && store.move_next_run(schedule.id, next_at, next)?;
        return Ok(changed || moved);
    }
    // Only the last time is made up for, and only if it is not too long ago.
    // The planned one counts even if the clock here follows other rules by now.
    let earliest = now - LATEST_START_SECONDS;
    let mut last = Some(next_at).filter(|at| *at >= earliest);
    let mut at = next_at.max(earliest - 1);
    while let Some(due) = when.next_after(at, zone).filter(|due| *due <= now) {
        last = Some(due);
        at = due;
    }
    let is_open = schedule
        .last_run
        .as_ref()
        .is_some_and(|run| run.state.is_open())
        && !changed;
    let (due, state, note) = match last {
        None => (
            next_at,
            RunState::Missed,
            "This computer slept or was off for more than 12 hours",
        ),
        Some(due) if is_open => (
            due,
            RunState::Skipped,
            "The run before it had not finished yet",
        ),
        Some(due) => (due, RunState::Waiting, "Waits for its turn"),
    };
    // Both or neither, so that no time is lost and none outlives a pause.
    let tx = store.conn.unchecked_transaction()?;
    if !store.move_next_run(schedule.id, next_at, next)? {
        return Ok(changed);
    }
    store.note_due(schedule.id, due, state, note, now)?;
    tx.commit()?;
    Ok(true)
}

/// Starts a run that was taken. Returns whether it is at work now.
fn begin(
    store: &WorkspaceStore,
    host: &impl Host,
    run: &ScheduleRun,
    now: i64,
    ticked: &mut Ticked,
) -> Result<bool> {
    let schedule = store.schedule(run.schedule_id)?;
    let gone = match &schedule.spec.target {
        Target::NewWorkspace { repository, .. } if repository.is_empty() => {
            Some("The repository was removed".to_owned())
        }
        Target::NewWorkspace { .. } => None,
        Target::Chat { thread_id } => store.chat_for_schedule(*thread_id)?.err(),
    };
    if let Some(why) = gone {
        store.end_schedule_run(run, RunState::Failed, &why, None, now)?;
        if !schedule.paused {
            store.pause_schedule_because(schedule.id, &why, now)?;
            ticked.paused.push(store.schedule(schedule.id)?);
        }
        return Ok(false);
    }
    match start(store, host, &schedule, run) {
        Ok(()) => Ok(true),
        Err(err) => {
            let why = format!("It did not start: {err:#}");
            store.end_schedule_run(run, RunState::Failed, &why, None, now)?;
            after_the_end(store, host, run, now, ticked);
            Ok(false)
        }
    }
}

fn start(
    store: &WorkspaceStore,
    host: &impl Host,
    schedule: &Schedule,
    run: &ScheduleRun,
) -> Result<()> {
    let spec = &schedule.spec;
    let chat = match &spec.target {
        Target::NewWorkspace {
            repository,
            provider,
            model,
            ..
        } => {
            let workspace = host.create_workspace(repository, &spec.name)?;
            store.set_run_workspace(run.id, &workspace)?;
            let thread_id = host.create_chat(&workspace, provider, &spec.name)?;
            ChatTarget {
                workspace,
                thread_id,
                provider: provider.clone(),
                model: model.clone(),
            }
        }
        Target::Chat { thread_id } => {
            let (workspace, provider) = store
                .chat_for_schedule(*thread_id)?
                .map_err(anyhow::Error::msg)?;
            ChatTarget {
                workspace,
                thread_id: *thread_id,
                provider,
                model: None,
            }
        }
    };
    store.set_run_chat(run.id, chat.thread_id)?;
    host.send(
        &chat,
        message(&spec.name, &spec.prompt, run.id),
        &spec.prompt,
    )?;
    store.set_run_sent(run.id)
}

/// Marks the message of a run, so that it is found again in a chat's queue.
fn mark(run: i64) -> String {
    format!("(Archductor schedule run {run})")
}

fn message(name: &str, prompt: &str, run: i64) -> String {
    let text = format!(
        "{prompt}\n\n---\nThis message was sent by the schedule \"{name}\", so the person may not \
         be reading along. Do as much as you can without asking back. Do not merge anything. End \
         with a short account of what you found and what you changed. {}",
        mark(run)
    );
    let schedule = Sender::Schedule {
        name: name.to_owned(),
    };
    schedule.mark(&text)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Looked {
    AtWork,
    /// Waits for a limit or the person, and leaves its place to others.
    Held,
    /// As one of the two before, but its note changed.
    Moved,
    Ended,
}

fn look_after(
    store: &WorkspaceStore,
    host: &impl Host,
    run: &ScheduleRun,
    too_long: bool,
    now: i64,
) -> Result<Looked> {
    let end = |state, note: &str, result: Option<&str>| {
        store.end_schedule_run(run, state, note, result, now)?;
        Ok(Looked::Ended)
    };
    let going_on = |note: &str, held: bool| {
        Ok(match (store.note_run(run.id, note, held)?, held) {
            (true, _) => Looked::Moved,
            (false, true) => Looked::Held,
            (false, false) => Looked::AtWork,
        })
    };
    let Some(thread_id) = run.thread_id else {
        return end(RunState::Stopped, "Its chat was deleted", None);
    };
    if let Err(why) = store.chat_for_schedule(thread_id)? {
        return end(RunState::Stopped, &why, None);
    }
    let agent = host.agent(thread_id)?;
    let idle_for =
        store.run_idle_for(run.id, !matches!(agent, Agent::Busy | Agent::Asking), now)?;
    let waiting = store.schedule_message(thread_id, &mark(run.id))?;
    match agent {
        Agent::Busy if too_long => return give_up(store, host, run, thread_id, now),
        Agent::Busy => return going_on("The agent is at work", false),
        Agent::Asking => return going_on("The agent has a question for you", true),
        Agent::Background if idle_for < BACKGROUND_SECONDS && !too_long => {
            return going_on("Something the agent started is still running", false);
        }
        Agent::Idle | Agent::Background | Agent::Absent => {}
    }
    let stop = store
        .list_chat_stops(false)?
        .into_iter()
        .find(|stop| stop.thread_id == thread_id);
    if let Some(stop) = stop {
        return match judge(&stop, idle_for, now) {
            Judged::Wait(note) => going_on(&note, true),
            Judged::Look if too_long => give_up(store, host, run, thread_id, now),
            Judged::Look => going_on("The agent is at work", false),
            Judged::End(state, note) => {
                if let Some(message) = waiting {
                    // Nobody would expect it to go out by itself later on.
                    store.delete_queued_chat_input(message)?;
                }
                end(state, &note, None)
            }
        };
    }
    if let Some(message) = waiting {
        if agent == Agent::Absent && idle_for >= START_SECONDS {
            store.delete_queued_chat_input(message)?;
            return end(RunState::Failed, "The agent did not start", None);
        }
        if too_long {
            return give_up(store, host, run, thread_id, now);
        }
        if agent != Agent::Absent {
            // Its turn has not begun, so it cannot be over either.
            store.run_idle_for(run.id, false, now)?;
        }
        return going_on("Waits for the chat to take the message", false);
    }
    if idle_for < SETTLED_SECONDS {
        return going_on("The agent is at work", false);
    }
    let since = run.started_at.unwrap_or(now);
    match store.last_turn_end(thread_id, since)?.as_deref() {
        Some("completed") => {
            // Only for the history: the run is done without it as well.
            let result = store.last_answer(thread_id, since).unwrap_or_default();
            let (state, note) = hand_in(store, host, run)?;
            end(state, &note, result.as_deref())
        }
        Some("interrupted") => end(RunState::Stopped, "You stopped the agent", None),
        Some(_) => end(
            RunState::Failed,
            "The agent could not finish its turn",
            None,
        ),
        None if idle_for < GIVEN_UP_SECONDS => going_on("The agent is at work", false),
        None => end(RunState::Failed, "The agent ended without an answer", None),
    }
}

/// Ends a run that has been at work for too long, and frees its place. Its
/// workspace stays as it is. An agent that is at work for the person by now is
/// left alone.
fn give_up(
    store: &WorkspaceStore,
    host: &impl Host,
    run: &ScheduleRun,
    thread_id: i64,
    now: i64,
) -> Result<Looked> {
    let hours = LONGEST_WORK_SECONDS / 3600;
    let mark = mark(run.id);
    let mut result = None;
    let (state, note) = if let Some(message) = store.schedule_message(thread_id, &mark)? {
        store.delete_queued_chat_input(message)?;
        let note = format!("The chat was busy for {hours} hours, so the run never began");
        (RunState::Missed, note)
    } else {
        match store.given_since_run(thread_id, &mark)? {
            None => {
                let note = "Its message never reached the agent".to_owned();
                (RunState::Missed, note)
            }
            Some(Given::AlsoByThePerson) => {
                (RunState::Stopped, "You went on in its chat".to_owned())
            }
            Some(Given::OnlyTheRun) => {
                let since = run.started_at.unwrap_or(now);
                result = store.last_answer(thread_id, since).unwrap_or_default();
                let end = match store.stop_run(host, thread_id, &mark)? {
                    Ok(()) => "so it was stopped. Its work is kept".to_owned(),
                    Err(err) => format!("and stopping it failed: {err:#}"),
                };
                let note = format!("The agent was still at work after {hours} hours, {end}");
                (RunState::Failed, note)
            }
        }
    };
    store.end_schedule_run(run, state, &note, result.as_deref(), now)?;
    Ok(Looked::Ended)
}

/// Whose messages an agent has had since it took the one of a run.
enum Given {
    OnlyTheRun,
    AlsoByThePerson,
}

enum Judged {
    Wait(String),
    /// Too early to say.
    Look,
    End(RunState, String),
}

fn judge(stop: &ChatStop, idle_for: i64, now: i64) -> Judged {
    let why = stop.describe(now);
    if stop.parked {
        return Judged::End(RunState::Stopped, "You stopped the chat".to_owned());
    }
    match stop.cause {
        TurnStopCause::UsageLimit | TurnStopCause::RateLimit => {
            if now > stop.resets_at.unwrap_or(stop.stopped_at) + LIMIT_SECONDS {
                return Judged::End(RunState::Failed, format!("{why}, and nobody continued it"));
            }
            let note = if stop.continuing || stop.sends_at.is_some() {
                format!("{why}. It goes on by itself")
            } else {
                format!("{why}. Continue it in its chat")
            };
            Judged::Wait(note)
        }
        TurnStopCause::Interrupted if stop.continuing => Judged::Look,
        TurnStopCause::Interrupted if idle_for < GIVEN_UP_SECONDS => Judged::Look,
        _ if idle_for < SETTLED_SECONDS => Judged::Look,
        _ => Judged::End(RunState::Failed, why),
    }
}

/// Opens the pull request a schedule asks for.
fn hand_in(
    store: &WorkspaceStore,
    host: &impl Host,
    run: &ScheduleRun,
) -> Result<(RunState, String)> {
    let schedule = store.schedule(run.schedule_id)?;
    let (Target::NewWorkspace { draft_pr: true, .. }, Some(workspace)) =
        (&schedule.spec.target, &run.workspace)
    else {
        return Ok((RunState::Done, "Finished".to_owned()));
    };
    Ok(match store.has_changes(workspace) {
        Ok(false) => (
            RunState::Done,
            "Finished. Nothing changed, so there is no pull request".to_owned(),
        ),
        Ok(true) => match host.open_pull_request(workspace, &schedule.spec.name) {
            Ok(()) => (
                RunState::Done,
                "Finished, with a draft pull request".to_owned(),
            ),
            Err(err) => (
                RunState::Failed,
                format!("The agent finished, but there is no pull request: {err:#}"),
            ),
        },
        Err(err) => (
            RunState::Failed,
            format!("The agent finished, but its changes cannot be read: {err:#}"),
        ),
    })
}

/// Pauses a schedule that keeps failing, and puts old workspaces away. The run
/// has ended whatever becomes of this.
fn after_the_end(
    store: &WorkspaceStore,
    host: &impl Host,
    run: &ScheduleRun,
    now: i64,
    ticked: &mut Ticked,
) {
    ticked.changed = true;
    let paused = store.schedule(run.schedule_id).and_then(|schedule| {
        if schedule.paused || store.schedule_failures(schedule.id)? < FAILURES_BEFORE_PAUSE {
            return Ok(None);
        }
        let why = format!("It failed {FAILURES_BEFORE_PAUSE} times in a row");
        store.pause_schedule_because(schedule.id, &why, now)?;
        store.schedule(schedule.id).map(Some)
    });
    match paused {
        Ok(schedule) => ticked.paused.extend(schedule),
        Err(err) => {
            tracing::warn!(run = run.id, error = %format!("{err:#}"), "could not look at a schedule after its run");
        }
    }
    if let Err(err) = super::tidy::tidy(store, host, run.schedule_id, now) {
        tracing::warn!(run = run.id, error = %format!("{err:#}"), "could not put away the workspaces of a schedule");
    }
}

impl WorkspaceStore {
    fn miss_waiting_run(&self, run: i64, now: i64) -> Result<bool> {
        Ok(self.conn.execute(
            "UPDATE schedule_runs SET state = 'missed', ended_at = ?2,
                    note = 'It could not begin within 12 hours'
              WHERE id = ?1 AND state = 'waiting'",
            params![run, now],
        )? == 1)
    }

    /// The message of a run, while the chat has not taken it.
    fn schedule_message(&self, thread_id: i64, mark: &str) -> Result<Option<i64>> {
        Ok(self
            .conn
            .query_row(
                "SELECT id FROM chat_queued_inputs WHERE thread_id = ?1 AND instr(input, ?2) > 0",
                params![thread_id, mark],
                |row| row.get(0),
            )
            .optional()?)
    }

    /// What the agent of a chat was given since it first took the message of a
    /// run; nothing while it has not. What the service sends by itself is not
    /// the person's: the run's message once more, a request to continue, or
    /// news of what the chat watches.
    fn given_since_run(&self, thread_id: i64, mark: &str) -> Result<Option<Given>> {
        let person: Option<bool> = self.conn.query_row(
            "SELECT MAX(input_kind IN ('user', 'review_prompt') AND provider_input != ?3
                        AND instr(provider_input, ?2) = 0 AND instr(provider_input, ?4) != 1)
               FROM provider_inputs
              WHERE thread_id = ?1 AND rowid >= (
                SELECT MIN(rowid) FROM provider_inputs
                 WHERE thread_id = ?1 AND instr(provider_input, ?2) > 0)",
            params![
                thread_id,
                mark,
                CONTINUE_INPUT,
                crate::archductors::WATCH_PREFIX
            ],
            |row| row.get(0),
        )?;
        Ok(person.map(|person| {
            if person {
                Given::AlsoByThePerson
            } else {
                Given::OnlyTheRun
            }
        }))
    }

    /// Stops the agent of a run for good. A message that an agent dies on
    /// without having answered goes back to the queue, and the next start of
    /// the service would send it again. So nothing more is expected for the
    /// run's message and for a request to continue it.
    fn stop_run(&self, host: &impl Host, thread_id: i64, mark: &str) -> Result<Result<()>> {
        self.conn.execute(
            "UPDATE provider_inputs
                SET state = 'failed', error = 'its scheduled run took too long', updated_at = ?4
              WHERE thread_id = ?1 AND (instr(provider_input, ?2) > 0 OR provider_input = ?3)
                AND state IN ('queued', 'written', 'acknowledged')",
            params![thread_id, mark, CONTINUE_INPUT, epoch_now().to_string()],
        )?;
        self.clear_turn_stop(thread_id)?;
        let stopped = host.stop(thread_id);
        self.conn.execute(
            "DELETE FROM chat_queued_inputs
              WHERE thread_id = ?1 AND (instr(input, ?2) > 0 OR input = ?3)",
            params![thread_id, mark, CONTINUE_INPUT],
        )?;
        Ok(stopped)
    }

    /// How the last turn of a chat ended, if one did since `since`. A turn of
    /// an agent's own helper does not count.
    fn last_turn_end(&self, thread_id: i64, since: i64) -> Result<Option<String>> {
        Ok(self
            .conn
            .query_row(
                "SELECT phase FROM provider_events
                  WHERE chat_thread_id = ?1 AND kind = 'turn' AND occurred_at_ms >= ?2 * 1000
                    AND phase IN ('completed', 'failed', 'declined', 'interrupted')
                    AND parent_provider_item_id IS NULL AND parent_provider_thread_id IS NULL
                  ORDER BY received_sequence DESC, id DESC LIMIT 1",
                params![thread_id, since],
                |row| row.get(0),
            )
            .optional()?)
    }

    /// The beginning of what the agent said last in its last turn since `since`.
    fn last_answer(&self, thread_id: i64, since: i64) -> Result<Option<String>> {
        let since_ms = u64::try_from(since).unwrap_or_default() * 1000;
        let mut events = ProviderEventStore::new(self.db_path()).list_for_chat_thread(thread_id)?;
        events.retain(|event| event.occurred_at_ms >= since_ms);
        let mut turns = build_chat_transcript(&events, &TranscriptOptions::default());
        let said = turns.pop().and_then(|turn| {
            turn.entries
                .into_iter()
                .rev()
                .find(|entry| entry.kind == EntryKind::Assistant && !entry.nested)
        });
        Ok(said
            .map(|entry| entry.text.trim().to_owned())
            .filter(|said| !said.is_empty())
            .map(|said| {
                let mut start: String = said.chars().take(RESULT_CHARS).collect();
                if start.len() < said.len() {
                    start.push('…');
                }
                start
            }))
    }
}
