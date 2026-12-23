//! What the scope picker offers, derived from the panel.

use archductor_core::archcar::protocol::WorkspaceChangeScope;

use super::Panel;
use crate::strings::changes as copy;

/// One choice in the scope picker.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScopeOption {
    pub scope: WorkspaceChangeScope,
    pub label: String,
    /// The heading it is listed under, if any.
    pub group: Option<&'static str>,
}

/// Every scope the panel can list, in picker order: all changes,
/// uncommitted, then the recent commits. The scope the panel is on is always
/// among them, even when its commit is no longer one of the recent ones.
#[must_use]
pub fn scope_options(panel: &Panel) -> Vec<ScopeOption> {
    let fixed = [WorkspaceChangeScope::All, WorkspaceChangeScope::Uncommitted]
        .into_iter()
        .map(|scope| ScopeOption {
            label: copy::scope(&scope),
            scope,
            group: None,
        });
    let commits = panel.commits.iter().map(|commit| ScopeOption {
        scope: WorkspaceChangeScope::Commit {
            sha: commit.sha.clone(),
        },
        label: copy::commit_option(commit),
        group: Some(copy::RECENT_COMMITS),
    });
    let mut options: Vec<ScopeOption> = fixed.chain(commits).collect();
    if !options.iter().any(|option| option.scope == panel.scope) {
        options.push(ScopeOption {
            scope: panel.scope.clone(),
            label: copy::scope(&panel.scope),
            group: Some(copy::RECENT_COMMITS),
        });
    }
    options
}

#[cfg(test)]
mod tests {
    use archductor_core::archcar::protocol::WorkspaceChangeScope;

    use super::{Panel, scope_options};
    use crate::domain::commits::Commit;
    use crate::strings::changes as copy;

    fn commit(sha: &str, subject: &str) -> Commit {
        Commit {
            sha: sha.to_owned(),
            refs: Vec::new(),
            subject: subject.to_owned(),
        }
    }

    #[test]
    fn lists_the_two_fixed_scopes_then_recent_commits() {
        let panel = Panel {
            commits: vec![commit("c7fec7f", "Add jitter"), commit("6751272", "Initial")],
            ..Panel::default()
        };
        let labels: Vec<(String, Option<&str>)> = scope_options(&panel)
            .into_iter()
            .map(|option| (option.label, option.group))
            .collect();
        assert_eq!(
            labels,
            [
                (copy::ALL.to_owned(), None),
                (copy::UNCOMMITTED.to_owned(), None),
                ("c7fec7f Add jitter".to_owned(), Some(copy::RECENT_COMMITS)),
                ("6751272 Initial".to_owned(), Some(copy::RECENT_COMMITS)),
            ]
        );
    }

    #[test]
    fn a_chosen_commit_that_left_the_recent_list_is_still_offered() {
        let scope = WorkspaceChangeScope::Commit {
            sha: "0ld5ha1".to_owned(),
        };
        let panel = Panel {
            scope: scope.clone(),
            commits: vec![commit("c7fec7f", "Add jitter")],
            ..Panel::default()
        };
        let options = scope_options(&panel);
        let last = options.last().unwrap();
        assert_eq!(last.scope, scope);
        assert_eq!(last.label, "Commit 0ld5ha1");
    }
}
