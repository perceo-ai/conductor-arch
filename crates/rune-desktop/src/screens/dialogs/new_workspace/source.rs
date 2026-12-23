//! What a new workspace can start from, whether each source can be used
//! right now, and the summary of what will be created.

use super::Form;
use crate::os::github::{WorkItem, WorkKind};
use crate::screens::dialogs::picker::Fetch;
use crate::state::AppState;
use crate::strings::dialogs::new_workspace as copy;
use crate::ui::StatusTone;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum Source {
    /// A task for an agent. The workspace and branch are named for it.
    #[default]
    Prompt,
    /// A named workspace on a new branch off a base.
    Branch,
    /// An open GitHub issue or pull request.
    Github,
    /// A Linear issue.
    Linear,
}

impl Source {
    pub const ALL: [Self; 4] = [Self::Prompt, Self::Branch, Self::Github, Self::Linear];

    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Prompt => copy::PROMPT,
            Self::Branch => copy::BRANCH,
            Self::Github => copy::GITHUB,
            Self::Linear => copy::LINEAR,
        }
    }

    #[must_use]
    pub const fn detail(self) -> &'static str {
        match self {
            Self::Prompt => copy::PROMPT_DETAIL,
            Self::Branch => copy::BRANCH_DETAIL,
            Self::Github => copy::GITHUB_DETAIL,
            Self::Linear => copy::LINEAR_DETAIL,
        }
    }

    /// Names the source's radio button: `new-workspace-source-<slug>`.
    #[must_use]
    pub const fn slug(self) -> &'static str {
        match self {
            Self::Prompt => "prompt",
            Self::Branch => "branch",
            Self::Github => "github",
            Self::Linear => "linear",
        }
    }
}

/// Whether a source can be used, as far as the app knows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Readiness {
    Ready,
    /// Nothing has looked yet. Not the same as ready: saying "Ready" for a
    /// check that never ran is a promise the app cannot keep.
    NotChecked,
    Checking,
    /// Looked, and something has to be set up first.
    SetupNeeded,
    /// Cannot be used from here at all.
    Unavailable,
}

impl Readiness {
    #[must_use]
    pub const fn words(self) -> &'static str {
        match self {
            Self::Ready => copy::READY,
            Self::NotChecked => copy::NOT_CHECKED,
            Self::Checking => copy::CHECKING,
            Self::SetupNeeded => copy::SETUP_NEEDED,
            Self::Unavailable => copy::UNAVAILABLE,
        }
    }

    #[must_use]
    pub const fn tone(self) -> StatusTone {
        match self {
            Self::Ready => StatusTone::Success,
            Self::NotChecked | Self::Unavailable => StatusTone::Neutral,
            Self::Checking => StatusTone::Active,
            Self::SetupNeeded => StatusTone::Warning,
        }
    }
}

/// Why GitHub's list cannot be read for this repository from here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GithubBlock {
    /// The list is read on this computer, and another machine is connected.
    OtherMachine(String),
    /// The repository has no folder on record to ask about.
    NoFolder,
}

impl GithubBlock {
    #[must_use]
    pub fn words(&self) -> String {
        match self {
            Self::OtherMachine(machine) => copy::github_needs_this_computer(machine),
            Self::NoFolder => copy::NO_FOLDER.to_owned(),
        }
    }
}

/// The folder of the repository the workspace is for, when it is known.
#[must_use]
pub fn repository_root<'a>(app: &'a AppState, form: &Form) -> Option<&'a str> {
    app.inventory
        .repositories()
        .iter()
        .find(|repository| repository.name == form.repository)
        .map(|repository| repository.root_path.as_str())
        .filter(|root| !root.trim().is_empty())
}

#[must_use]
pub fn github_block(app: &AppState, form: &Form) -> Option<GithubBlock> {
    if app.daemon.is_remote() {
        return Some(GithubBlock::OtherMachine(app.daemon.label()));
    }
    repository_root(app, form)
        .is_none()
        .then_some(GithubBlock::NoFolder)
}

#[must_use]
pub fn readiness(app: &AppState, form: &Form, source: Source) -> Readiness {
    match source {
        Source::Prompt | Source::Branch => Readiness::Ready,
        // Nothing reports whether the background service has a Linear key,
        // so the app cannot say more until a create is tried.
        Source::Linear => Readiness::NotChecked,
        Source::Github if github_block(app, form).is_some() => Readiness::Unavailable,
        Source::Github => match &form.work {
            Fetch::Idle => Readiness::NotChecked,
            Fetch::Loading => Readiness::Checking,
            Fetch::Ready(_) => Readiness::Ready,
            Fetch::Failed(_) => Readiness::SetupNeeded,
        },
    }
}

/// An issue or pull request, as the picker and the form name it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct WorkRef {
    pub kind: WorkKind,
    pub number: u64,
}

impl WorkRef {
    #[must_use]
    pub const fn of(item: &WorkItem) -> Self {
        Self {
            kind: item.kind,
            number: item.number,
        }
    }

    /// Names the picker row. Issue and pull request numbers share one
    /// sequence on GitHub, but the kind keeps the id honest either way.
    #[must_use]
    pub fn id(self) -> String {
        match self.kind {
            WorkKind::Issue => format!("issue-{}", self.number),
            WorkKind::PullRequest => format!("pull-request-{}", self.number),
        }
    }

    #[must_use]
    pub fn from_id(id: &str) -> Option<Self> {
        let (kind, number) = match id.strip_prefix("issue-") {
            Some(number) => (WorkKind::Issue, number),
            None => (WorkKind::PullRequest, id.strip_prefix("pull-request-")?),
        };
        Some(Self {
            kind,
            number: number.parse().ok()?,
        })
    }

    #[must_use]
    pub fn short(self) -> String {
        match self.kind {
            WorkKind::Issue => copy::issue_short(self.number),
            WorkKind::PullRequest => copy::pull_request_short(self.number),
        }
    }
}

/// One line of "what will be created": a label and its value.
pub type SummaryRow = (&'static str, String);

fn or_named(typed: &str) -> String {
    let typed = typed.trim();
    if typed.is_empty() {
        copy::NAMED_FOR_YOU.to_owned()
    } else {
        typed.to_owned()
    }
}

/// What pressing the button will make, in the form's own words.
#[must_use]
pub fn summary(form: &Form, agent_name: Option<&str>) -> Vec<SummaryRow> {
    match form.source {
        Source::Prompt => {
            let first_message = match (form.task.text.trim().is_empty(), agent_name) {
                (false, Some(agent)) => copy::sent_to(agent),
                _ => copy::NO_FIRST_MESSAGE.to_owned(),
            };
            vec![
                (copy::ROW_WORKSPACE, copy::NAMED_FOR_YOU.to_owned()),
                (copy::ROW_FIRST_MESSAGE, first_message),
            ]
        }
        Source::Branch => {
            let base = form.base.text.trim();
            vec![
                (copy::ROW_WORKSPACE, or_named(&form.name.text)),
                (copy::ROW_BRANCH, or_named(&form.branch.text)),
                (
                    copy::ROW_BASE,
                    if base.is_empty() {
                        copy::DEFAULT_BRANCH.to_owned()
                    } else {
                        base.to_owned()
                    },
                ),
            ]
        }
        Source::Github => vec![(
            copy::ROW_FROM,
            form.selected
                .map_or_else(|| copy::NOTHING_SELECTED.to_owned(), WorkRef::short),
        )],
        Source::Linear => vec![(copy::ROW_FROM, {
            let issue = form.issue.text.trim();
            if issue.is_empty() {
                copy::NOTHING_SELECTED.to_owned()
            } else {
                issue.to_owned()
            }
        })],
    }
}
