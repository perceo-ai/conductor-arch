//! The saved schedules and their runs.

use anyhow::{Context, Result};
use rusqlite::{params, OptionalExtension, Row};

use super::times::{Here, Zone};
use super::{RunState, Schedule, ScheduleRun, ScheduleSpec, Schedules, Target, When, RUNS_KEPT};
use crate::workspace::WorkspaceStore;

const COLUMNS: &str = "s.id, s.name, s.prompt, s.when_json, s.kind, r.name, s.provider, s.model, \
     s.draft_pr, s.thread_id, s.paused, s.paused_because, s.next_at, t.title, w.name";
const JOINS: &str = "schedules s
     LEFT JOIN repositories r ON r.id = s.repository_id
     LEFT JOIN chat_threads t ON t.id = s.thread_id
     LEFT JOIN workspaces w ON w.id = t.workspace_id";
const RUN_COLUMNS: &str = "r.id, r.schedule_id, r.due_at, r.by_hand, r.state, r.note, \
     r.started_at, r.ended_at, w.name, r.thread_id, r.result, r.held";

fn row_to_schedule(row: &Row<'_>) -> rusqlite::Result<Schedule> {
    let when: String = row.get(3)?;
    let when: When = serde_json::from_str(&when).map_err(|err| {
        rusqlite::Error::FromSqlConversionFailure(3, rusqlite::types::Type::Text, Box::new(err))
    })?;
    let kind: String = row.get(4)?;
    let chat: Option<String> = row.get(13)?;
    let workspace: Option<String> = row.get(14)?;
    let (target, place) = if kind == "chat" {
        let place = match (chat, workspace) {
            (Some(chat), Some(workspace)) if crate::archductors::is_home_workspace(&workspace) => {
                chat
            }
            (Some(chat), Some(workspace)) => format!("{chat} in {workspace}"),
            _ => "A chat that was deleted".to_owned(),
        };
        let thread_id = row.get::<_, Option<i64>>(9)?.unwrap_or_default();
        (Target::Chat { thread_id }, place)
    } else {
        let repository: Option<String> = row.get(5)?;
        let place = repository
            .clone()
            .unwrap_or_else(|| "A repository that was removed".to_owned());
        let target = Target::NewWorkspace {
            repository: repository.unwrap_or_default(),
            provider: row.get::<_, Option<String>>(6)?.unwrap_or_default(),
            model: row.get(7)?,
            draft_pr: row.get(8)?,
        };
        (target, place)
    };
    Ok(Schedule {
        id: row.get(0)?,
        spec: ScheduleSpec {
            name: row.get(1)?,
            prompt: row.get(2)?,
            when,
            target,
        },
        place,
        paused: row.get(10)?,
        paused_because: row.get(11)?,
        next_at: row.get(12)?,
        last_run: None,
    })
}

fn row_to_run(row: &Row<'_>) -> rusqlite::Result<ScheduleRun> {
    Ok(ScheduleRun {
        id: row.get(0)?,
        schedule_id: row.get(1)?,
        due_at: row.get(2)?,
        by_hand: row.get(3)?,
        state: RunState::from_stored(&row.get::<_, String>(4)?),
        note: row.get(5)?,
        started_at: row.get(6)?,
        ended_at: row.get(7)?,
        workspace: row.get(8)?,
        thread_id: row.get(9)?,
        result: row.get(10)?,
        held: row.get(11)?,
    })
}

/// The columns a target fills: kind, repository, provider, model, draft, chat.
type TargetColumns<'a> = (
    &'static str,
    Option<i64>,
    Option<&'a str>,
    Option<&'a str>,
    bool,
    Option<i64>,
);

impl WorkspaceStore {
    pub fn schedules(&self) -> Result<Schedules> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {COLUMNS} FROM {JOINS} ORDER BY s.next_at IS NULL, s.next_at, s.name, s.id"
        ))?;
        let mut schedules = stmt
            .query_map([], row_to_schedule)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        for schedule in &mut schedules {
            schedule.last_run = self.last_schedule_run(schedule.id)?;
        }
        Ok(Schedules {
            schedules,
            all_paused_since: self.all_schedules_paused_since()?,
        })
    }

    pub fn schedule(&self, id: i64) -> Result<Schedule> {
        let mut schedule = self
            .conn
            .query_row(
                &format!("SELECT {COLUMNS} FROM {JOINS} WHERE s.id = ?1"),
                [id],
                row_to_schedule,
            )
            .optional()?
            .with_context(|| format!("There is no schedule {id}"))?;
        schedule.last_run = self.last_schedule_run(id)?;
        Ok(schedule)
    }

    /// The run at work or waiting, else the one that came last.
    fn last_schedule_run(&self, id: i64) -> Result<Option<ScheduleRun>> {
        Ok(self
            .conn
            .query_row(
                &format!(
                    "SELECT {RUN_COLUMNS} FROM schedule_runs r
                       LEFT JOIN workspaces w ON w.id = r.workspace_id
                      WHERE r.schedule_id = ?1
                      ORDER BY r.state IN ('waiting', 'working') DESC, r.id DESC LIMIT 1"
                ),
                [id],
                row_to_run,
            )
            .optional()?)
    }

    /// The newest `limit` runs of a schedule, the newest first.
    pub fn schedule_runs(&self, id: i64, limit: usize) -> Result<Vec<ScheduleRun>> {
        self.schedule(id)?;
        self.runs_where(
            "r.schedule_id = ?1 ORDER BY r.id DESC LIMIT ?2",
            params![id, i64::try_from(limit).unwrap_or(RUNS_KEPT)],
        )
    }

    /// Those waiting or at work, in the order they were due.
    pub(super) fn open_schedule_runs(&self) -> Result<Vec<ScheduleRun>> {
        self.runs_where(
            "r.state IN ('waiting', 'working') ORDER BY r.due_at, r.id",
            [],
        )
    }

    fn runs_where(&self, rest: &str, with: impl rusqlite::Params) -> Result<Vec<ScheduleRun>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {RUN_COLUMNS} FROM schedule_runs r
               LEFT JOIN workspaces w ON w.id = r.workspace_id WHERE {rest}"
        ))?;
        let runs = stmt
            .query_map(with, row_to_run)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(runs)
    }

    pub fn create_schedule(&self, spec: ScheduleSpec, now: i64) -> Result<Schedule> {
        let spec = spec.checked()?;
        let target = self.target_columns(&spec.target)?;
        self.conn.execute(
            "INSERT INTO schedules (name, prompt, when_json, kind, repository_id, provider, model,
                                    draft_pr, thread_id, next_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                spec.name,
                spec.prompt,
                serde_json::to_string(&spec.when)?,
                target.0,
                target.1,
                target.2,
                target.3,
                target.4,
                target.5,
                self.planned(&spec.when, now)?,
            ],
        )?;
        self.schedule(self.conn.last_insert_rowid())
    }

    /// Changes a schedule. It stays paused if it was, and a run at work goes on.
    pub fn edit_schedule(&self, id: i64, spec: ScheduleSpec, now: i64) -> Result<Schedule> {
        let spec = spec.checked()?;
        let target = self.target_columns(&spec.target)?;
        let next_at = self.planned(&spec.when, now)?;
        let changed = self.conn.execute(
            "UPDATE schedules SET name = ?2, prompt = ?3, when_json = ?4, kind = ?5,
                    repository_id = ?6, provider = ?7, model = ?8, draft_pr = ?9, thread_id = ?10,
                    next_at = CASE WHEN paused THEN NULL ELSE ?11 END, failures = 0
              WHERE id = ?1",
            params![
                id,
                spec.name,
                spec.prompt,
                serde_json::to_string(&spec.when)?,
                target.0,
                target.1,
                target.2,
                target.3,
                target.4,
                target.5,
                next_at,
            ],
        )?;
        anyhow::ensure!(changed == 1, "There is no schedule {id}");
        self.schedule(id)
    }

    fn target_columns<'a>(&self, target: &'a Target) -> Result<TargetColumns<'a>> {
        match target {
            Target::NewWorkspace {
                repository,
                provider,
                model,
                draft_pr,
            } => {
                let id = self
                    .conn
                    .query_row(
                        "SELECT id FROM repositories WHERE name = ?1",
                        [repository],
                        |row| row.get(0),
                    )
                    .optional()?
                    .with_context(|| format!("There is no repository `{repository}`"))?;
                Ok((
                    "new_workspace",
                    Some(id),
                    Some(provider),
                    model.as_deref(),
                    *draft_pr,
                    None,
                ))
            }
            Target::Chat { thread_id } => {
                self.chat_for_schedule(*thread_id)?
                    .map_err(anyhow::Error::msg)?;
                Ok(("chat", None, None, None, false, Some(*thread_id)))
            }
        }
    }

    /// The workspace and provider of a chat that can take a message, or why it
    /// cannot.
    pub(super) fn chat_for_schedule(
        &self,
        thread_id: i64,
    ) -> Result<std::result::Result<(String, String), String>> {
        let found: Option<(String, String, bool, bool)> = self
            .conn
            .query_row(
                "SELECT w.name, t.provider, t.status = 'closed' OR t.archived_at IS NOT NULL,
                        w.status = 'active'
                   FROM chat_threads t JOIN workspaces w ON w.id = t.workspace_id
                  WHERE t.id = ?1",
                [thread_id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .optional()?;
        Ok(match found {
            None => Err("The chat was deleted".to_owned()),
            Some((_, _, true, _)) => Err("The chat is closed".to_owned()),
            Some((_, _, _, false)) => Err("The workspace of the chat is archived".to_owned()),
            Some((_, provider, ..))
                if crate::archcar::harness::managed_harness_for_kind(
                    crate::workspace::SessionKind::new(&provider),
                )
                .is_none() =>
            {
                Err("The chat has no agent that takes messages".to_owned())
            }
            Some((workspace, provider, ..)) => Ok((workspace, provider)),
        })
    }

    /// Removes a schedule and its history. What its runs made stays, and an
    /// agent at work goes on.
    pub fn delete_schedule(&self, id: i64) -> Result<()> {
        let changed = self
            .conn
            .execute("DELETE FROM schedules WHERE id = ?1", [id])?;
        anyhow::ensure!(changed == 1, "There is no schedule {id}");
        Ok(())
    }

    /// Asks for a run now, also of a paused schedule. Its times stay as they are.
    pub fn run_schedule_now(&self, id: i64, now: i64) -> Result<Schedule> {
        self.schedule(id)?;
        let added = self.conn.execute(
            "INSERT OR IGNORE INTO schedule_runs (schedule_id, due_at, by_hand, state, note)
             VALUES (?1, ?2, 1, 'waiting', 'About to start')",
            params![id, now],
        )?;
        anyhow::ensure!(added == 1, "This schedule already has a run at work");
        self.schedule(id)
    }

    /// Pauses or resumes one schedule, or everything. A run at work goes on;
    /// one that waited for its turn is skipped. Resuming catches nothing up.
    pub fn set_schedule_paused(&self, id: Option<i64>, paused: bool, now: i64) -> Result<()> {
        // Takes the write lock first, so that a look at the schedules in between
        // cannot make this fail.
        let tx = rusqlite::Transaction::new_unchecked(
            &self.conn,
            rusqlite::TransactionBehavior::Immediate,
        )?;
        match id {
            Some(id) => self.pause_one(id, paused, None, now)?,
            None if paused => {
                tx.execute(
                    "INSERT OR IGNORE INTO schedule_pause (id, since) VALUES (1, ?1)",
                    [now],
                )?;
                tx.execute("UPDATE schedules SET next_at = NULL", [])?;
                self.skip_waiting_runs(None, now)?;
            }
            None => {
                tx.execute("DELETE FROM schedule_pause", [])?;
                for schedule in self.schedules()?.schedules {
                    if !schedule.paused {
                        self.set_next_run(schedule.id, self.planned(&schedule.spec.when, now)?)?;
                    }
                }
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// Pauses a schedule that cannot go on by itself, and says why.
    pub(super) fn pause_schedule_because(&self, id: i64, why: &str, now: i64) -> Result<()> {
        self.pause_one(id, true, Some(why), now)
    }

    fn pause_one(&self, id: i64, paused: bool, because: Option<&str>, now: i64) -> Result<()> {
        let schedule = self.schedule(id)?;
        let next_at = if paused {
            self.skip_waiting_runs(Some(id), now)?;
            None
        } else {
            self.planned(&schedule.spec.when, now)?
        };
        // Pausing again keeps the reason it had.
        self.conn.execute(
            "UPDATE schedules
                SET paused_because = CASE WHEN ?2 AND paused THEN paused_because ELSE ?3 END,
                    paused = ?2, next_at = ?4,
                    failures = CASE WHEN ?2 THEN failures ELSE 0 END
              WHERE id = ?1",
            params![id, paused, because, next_at],
        )?;
        Ok(())
    }

    fn skip_waiting_runs(&self, id: Option<i64>, now: i64) -> Result<()> {
        self.conn.execute(
            "UPDATE schedule_runs
                SET state = 'skipped', note = 'Paused before it began', ended_at = ?2
              WHERE state = 'waiting' AND by_hand = 0 AND (?1 IS NULL OR schedule_id = ?1)",
            params![id, now],
        )?;
        Ok(())
    }

    fn all_schedules_paused_since(&self) -> Result<Option<i64>> {
        Ok(self
            .conn
            .query_row("SELECT since FROM schedule_pause", [], |row| row.get(0))
            .optional()?)
    }

    /// The next time of `when`, or nothing while everything is paused.
    fn planned(&self, when: &When, now: i64) -> Result<Option<i64>> {
        if self.all_schedules_paused_since()?.is_some() {
            return Ok(None);
        }
        next(when, now, &Here::new()?).map(Some)
    }

    pub(super) fn set_next_run(&self, id: i64, next_at: Option<i64>) -> Result<()> {
        self.conn.execute(
            "UPDATE schedules SET next_at = ?2 WHERE id = ?1 AND next_at IS NOT ?2",
            params![id, next_at],
        )?;
        Ok(())
    }

    /// Goes from the planned time `from` on to `next_at`. Returns `false`, and
    /// changes nothing, when another time or none is planned by now: a person
    /// paused or edited the schedule after it was read.
    pub(super) fn move_next_run(&self, id: i64, from: i64, next_at: i64) -> Result<bool> {
        Ok(self.conn.execute(
            "UPDATE schedules SET next_at = ?3 WHERE id = ?1 AND next_at = ?2",
            params![id, from, next_at],
        )? == 1)
    }

    /// Notes what became of the time `due_at`: a run that waits, or one that
    /// never began. A time that is noted already stays as it is.
    pub(super) fn note_due(
        &self,
        id: i64,
        due_at: i64,
        state: RunState,
        note: &str,
        now: i64,
    ) -> Result<()> {
        self.conn.execute(
            "INSERT OR IGNORE INTO schedule_runs (schedule_id, due_at, state, note, ended_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                id,
                due_at,
                state.as_str(),
                note,
                (!state.is_open()).then_some(now)
            ],
        )?;
        self.conn.execute(
            "DELETE FROM schedule_runs WHERE schedule_id = ?1 AND state NOT IN ('waiting', 'working')
                AND id NOT IN (SELECT id FROM schedule_runs WHERE schedule_id = ?1
                                ORDER BY id DESC LIMIT ?2)",
            params![id, RUNS_KEPT],
        )?;
        Ok(())
    }

    /// Takes a waiting run. Returns whether it was still waiting.
    pub(super) fn take_schedule_run(&self, run: i64, now: i64) -> Result<bool> {
        Ok(self.conn.execute(
            "UPDATE schedule_runs SET state = 'working', note = 'Starting', started_at = ?2
              WHERE id = ?1 AND state = 'waiting'",
            params![run, now],
        )? == 1)
    }

    pub(super) fn set_run_workspace(&self, run: i64, workspace: &str) -> Result<()> {
        self.conn.execute(
            "UPDATE schedule_runs SET workspace_id = (SELECT id FROM workspaces WHERE name = ?2)
              WHERE id = ?1",
            params![run, workspace],
        )?;
        Ok(())
    }

    pub(super) fn set_run_chat(&self, run: i64, thread_id: i64) -> Result<()> {
        self.conn.execute(
            "UPDATE schedule_runs SET thread_id = ?2 WHERE id = ?1",
            params![run, thread_id],
        )?;
        Ok(())
    }

    pub(super) fn set_run_sent(&self, run: i64) -> Result<()> {
        self.conn.execute(
            "UPDATE schedule_runs SET sent = 1, note = 'The agent is at work' WHERE id = ?1",
            [run],
        )?;
        Ok(())
    }

    /// Notes where a run stands. Returns whether that is news.
    pub(super) fn note_run(&self, run: i64, note: &str, held: bool) -> Result<bool> {
        Ok(self.conn.execute(
            "UPDATE schedule_runs SET note = ?2, held = ?3
              WHERE id = ?1 AND state = 'working' AND (note <> ?2 OR held <> ?3)",
            params![run, note, held],
        )? == 1)
    }

    /// For how long the agent of a run has had nothing to do. Seeing it at
    /// work (`idle` false) starts that anew.
    pub(super) fn run_idle_for(&self, run: i64, idle: bool, now: i64) -> Result<i64> {
        self.conn.execute(
            "UPDATE schedule_runs
                SET idle_since = CASE WHEN ?2 THEN COALESCE(idle_since, ?3) END WHERE id = ?1",
            params![run, idle, now],
        )?;
        let since: Option<i64> = self.conn.query_row(
            "SELECT idle_since FROM schedule_runs WHERE id = ?1",
            [run],
            |row| row.get(0),
        )?;
        Ok(since.map_or(0, |since| now - since))
    }

    /// For how long a run has been at work. The time since the last look is
    /// added if it `counts`, but no more than a minute of it: the machine may
    /// have slept.
    pub(super) fn run_worked(&self, run: i64, counts: bool, now: i64) -> Result<i64> {
        self.conn.execute(
            "UPDATE schedule_runs
                SET worked = worked + CASE WHEN ?2
                        THEN MAX(0, MIN(60, ?3 - COALESCE(looked_at, started_at, ?3))) ELSE 0 END,
                    looked_at = ?3
              WHERE id = ?1",
            params![run, counts, now],
        )?;
        Ok(self.conn.query_row(
            "SELECT worked FROM schedule_runs WHERE id = ?1",
            [run],
            |row| row.get(0),
        )?)
    }

    /// Ends a run at work, and counts the failures in a row.
    pub(super) fn end_schedule_run(
        &self,
        run: &ScheduleRun,
        state: RunState,
        note: &str,
        result: Option<&str>,
        now: i64,
    ) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        let ended = tx.execute(
            "UPDATE schedule_runs
                SET state = ?2, note = ?3, result = ?4, ended_at = ?5, held = 0
              WHERE id = ?1 AND state = 'working'",
            params![run.id, state.as_str(), note, result, now],
        )?;
        if ended == 1 {
            let failures = match state {
                RunState::Done => "0",
                RunState::Failed => "failures + 1",
                _ => "failures",
            };
            tx.execute(
                &format!("UPDATE schedules SET failures = {failures} WHERE id = ?1"),
                [run.schedule_id],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub(super) fn schedule_failures(&self, id: i64) -> Result<i64> {
        Ok(self.conn.query_row(
            "SELECT failures FROM schedules WHERE id = ?1",
            [id],
            |row| row.get(0),
        )?)
    }

    /// Call when the daemon starts: a run it was only just starting then has
    /// nobody to go on with it. Starting it again could do its work twice.
    pub fn give_up_half_started_schedule_runs(&self, now: i64) -> Result<usize> {
        Ok(self.conn.execute(
            "UPDATE schedule_runs SET state = 'lost', ended_at = ?1,
                    note = 'Archductor ended while it was starting this run'
              WHERE state = 'working' AND sent = 0",
            [now],
        )?)
    }
}

pub(super) fn next(when: &When, now: i64, zone: &impl Zone) -> Result<i64> {
    when.next_after(now, zone)
        .context("This machine does not say what time it is here")
}
