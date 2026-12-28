//! What a run does on GitHub. Each of these names the commit it is about, or
//! touches nothing that depends on one.

use anyhow::{Context, Result};

use super::run::ShipState;
use super::NextStep;
use crate::workspace::{command_output, pull_request_repository, WorkspaceStore};

impl WorkspaceStore {
    /// Does the one step that `seen` names and says what follows. Only for
    /// steps without work in the files: those are the agent's.
    ///
    /// The branch is looked at again first, so that nothing is done, and above
    /// all nothing merged, that the person did not see.
    pub fn take_ship_step(&self, workspace: &str, seen: &NextStep) -> Result<NextStep> {
        let shipping = self
            .latest_ship_run(workspace)?
            .is_some_and(|run| run.state == ShipState::Working);
        anyhow::ensure!(!shipping, "{workspace} is already being shipped");
        let due = self.next_ship_step(workspace)?;
        anyhow::ensure!(
            due == *seen,
            "Something has changed. What to do now: {}",
            due.describe()
        );
        match seen {
            NextStep::RerunChecks { runs, .. } if !runs.is_empty() => {
                self.rerun_checks(workspace, runs)?;
            }
            NextStep::MarkReady => self.mark_pull_request_ready(workspace)?,
            NextStep::Merge { head, .. } => {
                if self.merge_at(workspace, head)? {
                    return Ok(NextStep::Merged);
                }
            }
            _ => anyhow::bail!(
                "This step is not one Archductor can do: {}",
                seen.describe()
            ),
        }
        self.next_ship_step(workspace)
    }

    /// Merges the pull request at `head`. `false` when GitHub only has it
    /// queued so far.
    pub(crate) fn merge_at(&self, workspace: &str, head: &str) -> Result<bool> {
        let result = self.merge_checked_pull_request(workspace, head)?;
        Ok(result.archived_workspace.is_some()
            || self
                .pull_request(workspace)?
                .is_some_and(|pr| pr.state == "merged"))
    }

    /// Starts the jobs of these workflow runs again that did not succeed.
    pub(crate) fn rerun_checks(&self, workspace: &str, runs: &[i64]) -> Result<()> {
        let workspace = self.get_by_name(workspace)?;
        for run in runs {
            command_output(
                &workspace.path,
                "gh",
                &["run", "rerun", &run.to_string(), "--failed"],
            )?;
        }
        Ok(())
    }

    pub(crate) fn mark_pull_request_ready(&self, workspace: &str) -> Result<()> {
        let (workspace, pr) = (
            self.get_by_name(workspace)?,
            self.shipped_pull_request(workspace)?,
        );
        command_output(
            &workspace.path,
            "gh",
            &["pr", "ready", &pr.number.to_string()],
        )?;
        Ok(())
    }

    /// Asks GitHub to merge the base into the branch, if it still is at `head`.
    pub(crate) fn update_pull_request_branch(&self, workspace: &str, head: &str) -> Result<()> {
        let (workspace, pr) = (
            self.get_by_name(workspace)?,
            self.shipped_pull_request(workspace)?,
        );
        let (host, owner, name) = pull_request_repository(&pr.url)
            .with_context(|| format!("cannot tell the repository from {}", pr.url))?;
        command_output(
            &workspace.path,
            "gh",
            &[
                "api",
                "--hostname",
                host,
                "-X",
                "PUT",
                &format!("repos/{owner}/{name}/pulls/{}/update-branch", pr.number),
                "-f",
                &format!("expected_head_sha={head}"),
            ],
        )?;
        Ok(())
    }

    /// Brings the merge of `base` that GitHub made on top of `old` into the
    /// workspace. `false` while GitHub has not made it yet.
    ///
    /// Anything else found there is somebody's work. It stays where it is, and
    /// the next look at the branch says that a person has to see it.
    pub(crate) fn take_updated_branch(
        &self,
        workspace: &str,
        old: &str,
        base: &str,
    ) -> Result<bool> {
        let workspace = self.get_by_name(workspace)?;
        let remote = self.workspace_remote_name(&workspace)?;
        let git = |args: &[&str]| {
            command_output(&workspace.path, "git", args).map(|output| output.trim().to_owned())
        };
        let fetch = |branch: &str| {
            git(&["fetch", "--quiet", &remote, &format!("refs/heads/{branch}")])?;
            git(&["rev-parse", "FETCH_HEAD"])
        };
        let new = fetch(&workspace.branch)?;
        if new == old {
            return Ok(false);
        }
        let parents = git(&["rev-list", "--parents", "-n", "1", &new])?;
        let parents: Vec<&str> = parents.split(' ').skip(1).collect();
        let brings_in_the_base = || -> Result<bool> {
            let tip = fetch(base)?;
            Ok(git(&["merge-base", "--is-ancestor", parents[1], &tip]).is_ok())
        };
        if parents.len() == 2 && parents[0] == old && brings_in_the_base()? {
            // Fails when the workspace has moved on; the next look sees that.
            let _ = git(&["merge", "--quiet", "--ff-only", &new]);
        }
        Ok(true)
    }

    fn shipped_pull_request(&self, workspace: &str) -> Result<crate::workspace::PullRequest> {
        self.pull_request(workspace)?
            .with_context(|| format!("no pull request recorded for workspace {workspace}"))
    }
}
