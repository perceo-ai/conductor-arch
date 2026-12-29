//! Puts away the workspaces that the runs of a schedule leave behind.
//!
//! The newest one always stays, and so do the last few with changes. Of the
//! rest, a folder goes only when git can show that nothing in it would be
//! lost; otherwise the workspace is archived, and restoring it brings all of
//! it back. One the person worked in since is theirs and stays.

use anyhow::Result;
use rusqlite::params;

use super::run::Host;
use super::WORKSPACES_KEPT;
use crate::workspace::{git_output_dynamic, is_conductor_context_path, is_note, WorkspaceStore};

/// What git says about a workspace.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Left {
    /// Files or commits that the base branch does not have.
    changes: bool,
    /// The same without changed notes, which are never handed in.
    to_hand_in: bool,
    /// Whether any of it is only on this computer. Not known counts as yes.
    only_here: bool,
}

pub(super) fn tidy(store: &WorkspaceStore, host: &impl Host, id: i64, now: i64) -> Result<()> {
    let mut with_changes = 0;
    for (index, workspace) in store.workspaces_of_schedule(id)?.into_iter().enumerate() {
        let left = store.what_is_left(&workspace.name).unwrap_or(Left {
            changes: true,
            to_hand_in: true,
            only_here: true,
        });
        with_changes += usize::from(left.changes);
        if index == 0 || !workspace.finished || (left.changes && with_changes <= WORKSPACES_KEPT) {
            continue;
        }
        if store.person_worked_in(&workspace)? {
            continue;
        }
        let in_review = store
            .pull_request(&workspace.name)?
            .is_some_and(|pull_request| pull_request.state.eq_ignore_ascii_case("open"));
        let remove = !left.only_here && !in_review;
        tracing::info!(schedule = id, workspace = %workspace.name, remove, now, "putting away the workspace of an old run");
        if let Err(err) = host.put_away(&workspace.name, remove) {
            tracing::warn!(workspace = %workspace.name, error = %format!("{err:#}"), "could not put away the workspace of an old run");
        }
    }
    Ok(())
}

struct RunWorkspace {
    id: i64,
    name: String,
    /// The chat of the run.
    thread_id: Option<i64>,
    finished: bool,
    ended_at: i64,
}

impl WorkspaceStore {
    /// Those still open, the newest first.
    fn workspaces_of_schedule(&self, id: i64) -> Result<Vec<RunWorkspace>> {
        let mut stmt = self.conn.prepare(
            "SELECT w.id, w.name, r.thread_id, r.state NOT IN ('waiting', 'working'),
                    COALESCE(r.ended_at, 0)
               FROM schedule_runs r JOIN workspaces w ON w.id = r.workspace_id
              WHERE r.schedule_id = ?1 AND w.status = 'active' ORDER BY r.id DESC",
        )?;
        let workspaces = stmt
            .query_map([id], |row| {
                Ok(RunWorkspace {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    thread_id: row.get(2)?,
                    finished: row.get(3)?,
                    ended_at: row.get(4)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(workspaces)
    }

    /// Whether an agent had another turn in the workspace since its run, there
    /// is another chat, or "Ship it" was started, which only a person can do.
    fn person_worked_in(&self, workspace: &RunWorkspace) -> Result<bool> {
        Ok(self.conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM chat_threads
                             WHERE workspace_id = ?1 AND id IS NOT ?2)
                 OR EXISTS (SELECT 1 FROM ship_runs WHERE workspace_id = ?1)
                 OR EXISTS (SELECT 1 FROM chat_queued_inputs q
                              JOIN chat_threads t ON t.id = q.thread_id
                             WHERE t.workspace_id = ?1)
                 OR EXISTS (SELECT 1 FROM provider_events e
                              JOIN chat_threads t ON t.id = e.chat_thread_id
                             WHERE t.workspace_id = ?1 AND e.kind = 'turn'
                               AND e.occurred_at_ms >= ?3 * 1000)",
            params![workspace.id, workspace.thread_id, workspace.ended_at],
            |row| row.get(0),
        )?)
    }

    /// Whether a workspace has anything to propose to its base branch.
    pub(super) fn has_changes(&self, name: &str) -> Result<bool> {
        Ok(self.what_is_left(name)?.to_hand_in)
    }

    fn what_is_left(&self, name: &str) -> Result<Left> {
        let workspace = self.get_by_name(name)?;
        let base = self.workspace_base_ref(name)?;
        let path = &workspace.path;
        let status = git_output_dynamic(path, &["status", "--porcelain", "--untracked-files=all"])?;
        let files: Vec<_> = status
            .lines()
            // Notes there do not count, but a repository may track files in the
            // same folders, and a change to one of those does.
            .filter(|line| {
                !line
                    .strip_prefix("?? ")
                    .is_some_and(|file| is_conductor_context_path(file.trim_matches('"')))
            })
            .collect();
        // The branch by its name as well: the agent may have left another one
        // checked out, and both go with the folder.
        let branch = format!("refs/heads/{}", workspace.branch);
        let missing_from = |known: &[&str]| -> Result<bool> {
            let mut args = vec!["rev-list", "--max-count=1", "HEAD", &branch, "--not"];
            args.extend(known);
            Ok(!git_output_dynamic(path, &args)?.trim().is_empty())
        };
        let commits = missing_from(&[&base])?;
        Ok(Left {
            changes: commits || !files.is_empty(),
            to_hand_in: commits || files.iter().any(|line| !line.get(3..).is_some_and(is_note)),
            only_here: !files.is_empty() || (commits && missing_from(&[&base, "--remotes"])?),
        })
    }
}
