//! One "Ship it": the saved record of a branch on its way to being merged.
//!
//! The daemon looks at a run every so often, takes [`next_step`]'s answer and
//! asks [`ShipRun::next_move`] what to do about it. Everything a run has tried
//! is in the database, so a restart goes on where it was and forgets no limit.
//!
//! [`next_step`]: super::next_step

use std::collections::BTreeMap;

use anyhow::{Context, Result};
use rusqlite::{params, OptionalExtension, Row};
use serde::{Deserialize, Serialize};

use super::NextStep;
use crate::workspace::WorkspaceStore;

/// How often the agent is asked to repair something before a person is.
pub const FIX_ROUNDS: u32 = 3;
pub const RERUNS_PER_CHECK: u32 = 2;
pub const BRANCH_UPDATES: u32 = 5;
/// GitHub may refuse a merge for a moment; more than that has a reason.
pub const MERGE_TRIES: u32 = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShipState {
    Working,
    /// Ended because only a person can go on. Shipping again starts anew.
    NeedsPerson,
    Stopped,
    Merged,
}

impl ShipState {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Working => "working",
            Self::NeedsPerson => "needs_person",
            Self::Stopped => "stopped",
            Self::Merged => "merged",
        }
    }

    /// A word from a newer version must not look like a run to go on with.
    fn from_stored(word: &str) -> Self {
        match word {
            "working" => Self::Working,
            "merged" => Self::Merged,
            "stopped" => Self::Stopped,
            _ => Self::NeedsPerson,
        }
    }
}

/// Who pressed "Ship it", and so approved the merge. The service refuses an
/// agent, so for now it is always the person; this says where they did it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StartedBy {
    PersonInApp,
    PersonOnCommandLine,
    /// From somewhere that did not say.
    #[default]
    #[serde(other)]
    Person,
}

impl StartedBy {
    const fn as_str(self) -> &'static str {
        match self {
            Self::PersonInApp => "person_in_app",
            Self::PersonOnCommandLine => "person_on_command_line",
            Self::Person => "person",
        }
    }

    fn from_stored(word: &str) -> Self {
        match word {
            "person_in_app" => Self::PersonInApp,
            "person_on_command_line" => Self::PersonOnCommandLine,
            _ => Self::Person,
        }
    }

    /// To go on after "Started by".
    #[must_use]
    pub const fn describe(self) -> &'static str {
        match self {
            Self::PersonInApp => "you, in the app",
            Self::PersonOnCommandLine => "you, on the command line",
            Self::Person => "you",
        }
    }
}

/// What a run has already tried.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Tried {
    pub fix_rounds: u32,
    pub branch_updates: u32,
    pub merges: u32,
    /// Why the last merge did not work.
    pub refused: Option<String>,
    pub reruns: BTreeMap<String, u32>,
    /// What the agent was last asked, and at which commit. Finding both
    /// unchanged once it is done means that asking again will not help.
    pub asked: Option<(NextStep, String)>,
    /// The commit GitHub was asked to bring up to date, until the result is
    /// in the workspace; and since when.
    pub updating: Option<(String, i64)>,
    pub ready: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShipRun {
    pub id: i64,
    pub workspace: String,
    pub repository_id: i64,
    /// The chat whose agent does the work.
    pub thread_id: i64,
    #[serde(default)]
    pub started_by: StartedBy,
    pub state: ShipState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step: Option<NextStep>,
    /// Where it stands or why it ended, for a person.
    pub note: String,
    /// The commit on GitHub, and since when it can be judged.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub head: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub head_since: Option<i64>,
    /// The branch the pull request goes into. Starting approved a merge into
    /// this one and no other.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<String>,
    pub tried: Tried,
    /// The number of the pull request that the person lets go on without the
    /// automatic review. Another pull request needs another word from them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub without_bot: Option<i64>,
    /// Epoch seconds.
    pub started_at: i64,
    pub updated_at: i64,
}

/// What the daemon does next for a run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Move {
    Wait,
    AskAgent,
    Rerun { runs: Vec<i64> },
    UpdateBranch { head: String },
    MarkReady,
    Merge { head: String },
    End { state: ShipState, why: String },
}

impl ShipRun {
    /// The move for `step` at the workspace's commit `head`, counted against
    /// the limits. `branch_free` is whether no other run of the repository is
    /// about to merge: updating two branches in turns would start the checks
    /// of both again and again.
    ///
    /// Only call it while the agent is idle and has no messages waiting.
    pub fn next_move(&mut self, step: &NextStep, head: &str, branch_free: bool) -> Move {
        match step {
            NextStep::WaitForChecks { .. }
            | NextStep::WaitForReview
            | NextStep::WaitForGitHub
            | NextStep::WaitForMerge => Move::Wait,
            NextStep::CreatePullRequest | NextStep::Push => self.ask(step, head, false),
            NextStep::ResolveConflicts
            | NextStep::FixChecks { .. }
            | NextStep::AnswerReview { .. } => self.ask(step, head, true),
            NextStep::RerunChecks { checks, runs } => self.rerun(step, checks, runs),
            NextStep::UpdateBranch if !branch_free => Move::Wait,
            NextStep::UpdateBranch => {
                if self.tried.branch_updates >= BRANCH_UPDATES {
                    return needs_person(format!(
                        "The base branch kept moving: it was brought in {BRANCH_UPDATES} times. \
                         Ship it again when it is quieter"
                    ));
                }
                self.tried.branch_updates += 1;
                Move::UpdateBranch {
                    head: head.to_owned(),
                }
            }
            NextStep::MarkReady => {
                if self.tried.ready >= MERGE_TRIES {
                    return needs_person(
                        "GitHub keeps the pull request a draft. Mark it as ready there".to_owned(),
                    );
                }
                self.tried.ready += 1;
                Move::MarkReady
            }
            NextStep::Merge { head, .. } => {
                if self.tried.merges >= MERGE_TRIES {
                    let why = self.tried.refused.as_deref().unwrap_or("no reason given");
                    return needs_person(format!("The merge did not work twice: {why}"));
                }
                self.tried.merges += 1;
                Move::Merge { head: head.clone() }
            }
            NextStep::Merged => Move::End {
                state: ShipState::Merged,
                why: step.describe(),
            },
            NextStep::NothingToShip | NextStep::NeedsPerson { .. } => needs_person(step.describe()),
        }
    }

    fn ask(&mut self, step: &NextStep, head: &str, counts: bool) -> Move {
        let asking = (step.clone(), head.to_owned());
        if self.tried.asked.as_ref() == Some(&asking) {
            return needs_person(format!(
                "The agent finished, but this is still to do: {}",
                step.describe()
            ));
        }
        if counts {
            if self.tried.fix_rounds >= FIX_ROUNDS {
                return needs_person(format!(
                    "The agent has tried {FIX_ROUNDS} times, and this is still to do: {}",
                    step.describe()
                ));
            }
            self.tried.fix_rounds += 1;
        }
        self.tried.asked = Some(asking);
        Move::AskAgent
    }

    fn rerun(&mut self, step: &NextStep, checks: &[String], runs: &[i64]) -> Move {
        if runs.is_empty() {
            return needs_person(step.describe());
        }
        let worn_out = checks
            .iter()
            .find(|check| self.tried.reruns.get(*check).copied().unwrap_or(0) >= RERUNS_PER_CHECK);
        if let Some(check) = worn_out {
            return needs_person(format!(
                "{check} was run again {RERUNS_PER_CHECK} times and never gave a result"
            ));
        }
        for check in checks {
            *self.tried.reruns.entry(check.clone()).or_default() += 1;
        }
        Move::Rerun {
            runs: runs.to_vec(),
        }
    }

    /// Notes the commit on GitHub. A new one has its own checks and reruns.
    pub fn see_head(&mut self, head: &str, since: i64) {
        self.head_since = Some(since);
        if self.head.as_deref() != Some(head) {
            self.head = Some(head.to_owned());
            self.tried.reruns.clear();
        }
    }

    /// Whether this run is so close to its merge that updating another branch
    /// of the repository should wait for it.
    #[must_use]
    pub fn holds_the_base(&self) -> bool {
        self.state == ShipState::Working
            && matches!(
                self.step,
                Some(
                    NextStep::WaitForChecks { .. }
                        | NextStep::MarkReady
                        | NextStep::WaitForReview
                        | NextStep::WaitForGitHub
                        | NextStep::Merge { .. }
                        | NextStep::WaitForMerge
                )
            )
    }
}

const fn needs_person(why: String) -> Move {
    Move::End {
        state: ShipState::NeedsPerson,
        why,
    }
}

const COLUMNS: &str = "r.id, w.name, w.repository_id, r.thread_id, r.state, r.step_json, r.note, \
     r.head, r.head_since, r.tried_json, r.without_bot, r.started_at, r.updated_at, r.base, r.started_by";

fn row_to_run(row: &Row<'_>) -> rusqlite::Result<ShipRun> {
    let step: Option<String> = row.get(5)?;
    let tried: String = row.get(9)?;
    Ok(ShipRun {
        id: row.get(0)?,
        workspace: row.get(1)?,
        repository_id: row.get(2)?,
        thread_id: row.get(3)?,
        state: ShipState::from_stored(&row.get::<_, String>(4)?),
        step: step.and_then(|step| serde_json::from_str(&step).ok()),
        note: row.get(6)?,
        head: row.get(7)?,
        head_since: row.get(8)?,
        // Unreadable means unknown, and an unknown past must not grant a new
        // set of tries.
        tried: serde_json::from_str(&tried).unwrap_or(Tried {
            fix_rounds: FIX_ROUNDS,
            branch_updates: BRANCH_UPDATES,
            merges: MERGE_TRIES,
            ..Tried::default()
        }),
        without_bot: row.get(10)?,
        started_at: row.get(11)?,
        updated_at: row.get(12)?,
        base: row.get(13)?,
        started_by: StartedBy::from_stored(&row.get::<_, String>(14)?),
    })
}

impl WorkspaceStore {
    /// Starts shipping a workspace through the agent of `thread_id`, or gives
    /// back the run that is already at it. Starting approves the merge.
    ///
    /// A new run keeps the person's word to go on without the review bot, as
    /// long as it is about the same pull request.
    pub fn start_ship_run(
        &self,
        workspace: &str,
        thread_id: i64,
        started_by: StartedBy,
        now: i64,
    ) -> Result<ShipRun> {
        let id = self.get_by_name(workspace)?.id;
        let belongs: bool = self.conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM chat_threads
              WHERE id = ?1 AND workspace_id = ?2 AND archived_at IS NULL)",
            params![thread_id, id],
            |row| row.get(0),
        )?;
        anyhow::ensure!(
            belongs,
            "chat {thread_id} is not an open chat of {workspace}"
        );
        self.conn.execute(
            "INSERT INTO ship_runs
                (workspace_id, thread_id, state, note, without_bot, started_at, updated_at,
                 started_by)
             VALUES (?1, ?2, 'working', 'Looking at the branch',
                (SELECT p.number FROM ship_runs r
                   JOIN pull_requests p
                     ON p.workspace_id = r.workspace_id AND p.number = r.without_bot
                  WHERE r.workspace_id = ?1 ORDER BY r.id DESC LIMIT 1),
                ?3, ?3, ?4)
             ON CONFLICT(workspace_id) WHERE state = 'working' DO NOTHING",
            params![id, thread_id, now, started_by.as_str()],
        )?;
        self.latest_ship_run(workspace)?
            .context("the run was not saved")
    }

    /// Lets the workspace's run go on without the automatic review of the pull
    /// request it has now. Open comments and requested changes still count.
    pub fn ship_without_review_bot(&self, workspace: &str, now: i64) -> Result<ShipRun> {
        let number = self
            .pull_request(workspace)?
            .context("There is no pull request yet that could go on without its automatic review")?
            .number;
        let noted = self.conn.execute(
            "UPDATE ship_runs SET without_bot = ?2, updated_at = ?3
              WHERE state = 'working'
                AND workspace_id = (SELECT id FROM workspaces WHERE name = ?1)",
            params![workspace, number, now],
        )?;
        anyhow::ensure!(noted == 1, "{workspace} is not being shipped");
        self.latest_ship_run(workspace)?
            .context("the run was not saved")
    }

    pub fn latest_ship_run(&self, workspace: &str) -> Result<Option<ShipRun>> {
        Ok(self
            .conn
            .query_row(
                &format!(
                    "SELECT {COLUMNS} FROM ship_runs r JOIN workspaces w ON w.id = r.workspace_id
                      WHERE w.name = ?1 ORDER BY r.id DESC LIMIT 1"
                ),
                [workspace],
                row_to_run,
            )
            .optional()?)
    }

    /// The runs to go on with, oldest first.
    pub fn working_ship_runs(&self) -> Result<Vec<ShipRun>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {COLUMNS} FROM ship_runs r JOIN workspaces w ON w.id = r.workspace_id
              WHERE r.state = 'working' ORDER BY r.id"
        ))?;
        let runs = stmt.query_map([], row_to_run)?.collect::<Result<_, _>>()?;
        Ok(runs)
    }

    /// Saves what a run learned or tried. `false` when it is no longer at
    /// work, or was let go on without the review bot, so that the person who
    /// did that meanwhile is not overruled: nothing may then be done for it
    /// until it was looked at again.
    pub fn save_ship_run(&self, run: &ShipRun, now: i64) -> Result<bool> {
        let step = run.step.as_ref().map(serde_json::to_string).transpose()?;
        let saved = self.conn.execute(
            "UPDATE ship_runs SET state = ?2, step_json = ?3, note = ?4, head = ?5,
                    head_since = ?6, tried_json = ?7, updated_at = ?8, base = ?10
              WHERE id = ?1 AND state = 'working' AND without_bot IS ?9",
            params![
                run.id,
                run.state.as_str(),
                step,
                run.note,
                run.head,
                run.head_since,
                serde_json::to_string(&run.tried)?,
                now,
                run.without_bot,
                run.base
            ],
        )?;
        Ok(saved == 1)
    }

    /// `false` when nothing was being shipped. A merge that GitHub has already
    /// accepted is not taken back.
    pub fn stop_ship_run(&self, workspace: &str, now: i64) -> Result<bool> {
        let stopped = self.conn.execute(
            "UPDATE ship_runs SET state = 'stopped', updated_at = ?2,
                    note = CASE WHEN json_extract(step_json, '$.step') IN ('merge', 'wait_for_merge')
                      THEN 'Stopped. If GitHub had already accepted the merge, it can still happen'
                      ELSE 'Stopped' END
              WHERE state = 'working'
                AND workspace_id = (SELECT id FROM workspaces WHERE name = ?1)",
            params![workspace, now],
        )?;
        Ok(stopped > 0)
    }
}

#[cfg(test)]
mod tests;
