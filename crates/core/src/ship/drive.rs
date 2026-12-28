//! Takes a run one step further: look, decide, save, and only then act.
//!
//! Saving comes first so that a crash in the middle can cost a try but never
//! repeat one unseen, and so that nothing is done for a run that was stopped
//! while its pull request was being read.

use anyhow::Result;

use super::run::{Move, ShipRun, ShipState};
use super::{next_step, NextStep, PullRequestStanding};
use crate::workspace::WorkspaceStore;

/// GitHub merges the base in within seconds; after this it is asked again.
const UPDATE_SECONDS: i64 = 600;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Agent {
    Idle,
    /// Working, here or in another chat of the workspace, or about to: a
    /// message waits for it.
    Busy,
    /// It asked the person something and waits for the answer.
    Asking,
}

/// The part of the daemon a run needs.
pub trait Host {
    fn agent(&self, run: &ShipRun) -> Result<Agent>;
    /// Sends `prompt` to the run's chat, which shows `label`.
    fn ask(&self, run: &ShipRun, label: &str, prompt: String) -> Result<()>;
}

/// The run as it is afterwards, if anything about it changed.
pub fn advance(
    store: &WorkspaceStore,
    host: &impl Host,
    mut run: ShipRun,
    now: i64,
) -> Result<Option<ShipRun>> {
    let before = run.clone();
    let next = match look(store, host, &mut run, now) {
        Ok(next) => next,
        // GitHub or the network may be back the next time.
        Err(err) => {
            run.note = format!("Could not look at the branch: {}", reason(&err));
            Move::Wait
        }
    };
    if let Move::End { state, why } = &next {
        run.state = *state;
        run.note.clone_from(why);
    }
    if run != before && !store.save_ship_run(&run, now)? {
        return Ok(None);
    }
    let merging = matches!(next, Move::Merge { .. });
    if let Err(err) = act(store, host, &mut run, next, now) {
        if merging {
            run.tried.refused = Some(reason(&err));
        }
        run.note = format!("{}. It did not work: {}", run.note, reason(&err));
    }
    if run == before {
        return Ok(None);
    }
    Ok(store.save_ship_run(&run, now)?.then_some(run).or(store
        .latest_ship_run(&before.workspace)?
        .filter(|saved| saved.id == before.id)))
}

fn look(store: &WorkspaceStore, host: &impl Host, run: &mut ShipRun, now: i64) -> Result<Move> {
    if store.get_by_name(&run.workspace)?.status != "active" {
        return Ok(Move::End {
            state: ShipState::Stopped,
            why: "The workspace was archived".to_owned(),
        });
    }
    let agent = host.agent(run)?;
    if agent == Agent::Asking {
        run.note = "The agent has a question for you".to_owned();
        return Ok(Move::Wait);
    }
    let stop = store
        .list_chat_stops(false)?
        .into_iter()
        .find(|stop| stop.thread_id == run.thread_id && stop.stopped_at >= run.started_at);
    if let Some(stop) = stop {
        if stop.continuing || stop.sends_at.is_some() {
            run.note = "The agent reached its usage limit and goes on after the reset".to_owned();
            return Ok(Move::Wait);
        }
        if agent == Agent::Idle {
            return Ok(Move::End {
                state: ShipState::NeedsPerson,
                why: "The agent stopped before it was done. Its chat says why".to_owned(),
            });
        }
    }
    if agent == Agent::Busy {
        run.note = "The agent is working".to_owned();
        return Ok(Move::Wait);
    }
    if let Some((old, since)) = run.tried.updating.clone() {
        let base = run.base.as_deref().unwrap_or_default();
        if !store.take_updated_branch(&run.workspace, &old, base)? && now < since + UPDATE_SECONDS {
            run.note = "Bringing the branch up to date".to_owned();
            return Ok(Move::Wait);
        }
        run.tried.updating = None;
    }

    let seen = run.head.as_deref().zip(run.head_since);
    let branch = store.ship_facts(&run.workspace, seen, now)?;
    if let Some(pr) = &branch.pull_request {
        run.see_head(&pr.head, pr.since);
    }
    let step = next_step(&branch);
    if let Some(pr) = &branch.pull_request {
        let approved = run.base.get_or_insert_with(|| pr.base.clone()).clone();
        if approved != pr.base && pr.standing == PullRequestStanding::Open {
            run.step = Some(step);
            return Ok(Move::End {
                state: ShipState::NeedsPerson,
                why: format!(
                    "The pull request now goes into {} and no longer into {approved}. \
                     Ship it again if that is right",
                    pr.base
                ),
            });
        }
    }
    let branch_free = !store.working_ship_runs()?.iter().any(|other| {
        other.id != run.id && other.repository_id == run.repository_id && other.holds_the_base()
    });
    let next = run.next_move(&step, &branch.head, branch_free);
    run.note = match (&step, &next) {
        (NextStep::UpdateBranch, Move::Wait) => {
            "Waiting for another branch of this repository to be merged first".to_owned()
        }
        _ => step.describe(),
    };
    run.step = Some(step);
    if let (Move::UpdateBranch { head }, true) = (&next, run.tried.updating.is_none()) {
        run.tried.updating = Some((head.clone(), now));
    }
    Ok(next)
}

fn act(
    store: &WorkspaceStore,
    host: &impl Host,
    run: &mut ShipRun,
    next: Move,
    now: i64,
) -> Result<()> {
    match next {
        Move::Wait | Move::End { .. } => Ok(()),
        Move::AskAgent => {
            let Some(step) = run.step.clone() else {
                return Ok(());
            };
            host.ask(run, &step.describe(), prompt(store, &run.workspace, &step)?)
        }
        Move::Rerun { runs } => store.rerun_checks(&run.workspace, &runs),
        Move::MarkReady => {
            store.mark_pull_request_ready(&run.workspace)?;
            // Checks and reviewers that leave drafts alone begin only now.
            run.head_since = Some(now);
            Ok(())
        }
        Move::UpdateBranch { head } => store
            .update_pull_request_branch(&run.workspace, &head)
            .inspect_err(|_| run.tried.updating = None),
        Move::Merge { head } => {
            // Else the next look says that GitHub has it queued.
            if store.merge_at(&run.workspace, &head)? {
                run.state = ShipState::Merged;
                run.step = Some(NextStep::Merged);
                run.note = NextStep::Merged.describe();
            }
            Ok(())
        }
    }
}

/// What the agent is told. It repairs and pushes; the merge is not its job.
fn prompt(store: &WorkspaceStore, workspace: &str, step: &NextStep) -> Result<String> {
    let task = match step {
        NextStep::CreatePullRequest => store.create_pull_request_agent_prompt(workspace)?,
        NextStep::Push => store.push_branch_agent_prompt(workspace)?,
        _ => store.review_pull_request_agent_prompt(workspace)?,
    };
    let todo = match step {
        NextStep::FixChecks { checks } => format!("Fix the failed checks: {}", checks.join(", ")),
        _ => step.describe(),
    };
    Ok(format!(
        "{task}\n\nThis branch is being shipped: once nothing stands in the way, Archductor \
         merges it. To do now: {todo}. Commit and push what you change, then stop; do not wait \
         for the checks.\n\n\
         - Do not merge or close the pull request, and do not turn checks or tests off to get \
         them green.\n\
         - Resolve a review thread once you have dealt with it. If one needs a decision from the \
         person, leave it open and say in your answer what has to be decided."
    ))
}

/// The error in one short piece. `gh`'s own words follow in the lines after
/// the command that failed.
fn reason(err: &anyhow::Error) -> String {
    const LONGEST: usize = 300;
    let text = err.to_string();
    let words = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match words.char_indices().nth(LONGEST) {
        Some((end, _)) => format!("{}…", &words[..end]),
        None => words,
    }
}

#[cfg(test)]
mod tests;
