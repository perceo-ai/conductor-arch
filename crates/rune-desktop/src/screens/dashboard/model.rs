//! What the Dashboard draws, derived from the inventory and the tasks.

use crate::domain::text::workspace_title;
use crate::domain::workspace::PullRequestState;
use crate::domain::{BackgroundTaskFacts, GitState, Stage, WorkspaceFacts};
use crate::state::{AppState, Load};
use crate::strings::{self, dashboard as copy};
use crate::ui::StatusTone;

/// How many finished tasks the strip keeps on show, newest last.
const FINISHED_TASKS_SHOWN: usize = 3;

/// One fact about a workspace worth a badge on its card.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Badge {
    Agents(usize),
    RunLive,
    Blocked { blocked: usize, open: usize },
    Tasks(usize),
    PullRequest { number: i64, state: PullRequestState },
    Files(usize),
    Todos(usize),
}

impl Badge {
    /// The badges for a workspace, most pressing first.
    #[must_use]
    pub fn of(facts: &WorkspaceFacts) -> Vec<Self> {
        let activity = facts.activity;
        // Agents mid-turn. One alive and parked is not active.
        let agents = activity
            .map(|activity| activity.agents_at_work)
            .filter(|sessions| *sessions > 0)
            .map(Self::Agents);
        let run = activity
            .is_some_and(|activity| activity.run_script)
            .then_some(Self::RunLive);
        let tasks = if facts.blocked_tasks > 0 {
            Some(Self::Blocked {
                blocked: facts.blocked_tasks,
                open: facts.open_tasks,
            })
        } else {
            (facts.open_tasks > 0).then_some(Self::Tasks(facts.open_tasks))
        };
        let pull_request = facts.pull_request.map(|pull_request| Self::PullRequest {
            number: pull_request.number,
            state: pull_request.state,
        });
        let files = (facts.changed_files > 0).then_some(Self::Files(facts.changed_files));
        let todos = (facts.open_todos > 0).then_some(Self::Todos(facts.open_todos));
        [agents, run, tasks, pull_request, files, todos]
            .into_iter()
            .flatten()
            .collect()
    }

    /// What the badge says.
    #[must_use]
    pub fn label(self) -> String {
        match self {
            Self::Agents(sessions) => copy::agents(sessions),
            Self::RunLive => copy::RUN_LIVE.to_owned(),
            Self::Blocked { blocked, .. } => copy::blocked(blocked),
            Self::Tasks(open) => copy::tasks(open),
            Self::PullRequest { number, .. } => copy::pull_request(number),
            Self::Files(changed) => copy::files(changed),
            Self::Todos(open) => strings::workspaces::todos(open),
        }
    }

    /// The same fact in full, for the card's description.
    #[must_use]
    pub fn detail(self) -> String {
        match self {
            Self::Agents(sessions) => copy::agents_detail(sessions),
            Self::RunLive => copy::RUN_LIVE_DETAIL.to_owned(),
            Self::Blocked { blocked, open } => copy::blocked_detail(blocked, open),
            Self::Tasks(open) => copy::tasks_detail(open),
            Self::PullRequest { number, state } => copy::pull_request_detail(number, state),
            Self::Files(changed) => copy::files_detail(changed),
            Self::Todos(open) => copy::todos_detail(open),
        }
    }

    #[must_use]
    pub const fn tone(self) -> StatusTone {
        match self {
            Self::Agents(_) | Self::RunLive => StatusTone::Active,
            Self::Blocked { .. } => StatusTone::Warning,
            Self::PullRequest {
                state: PullRequestState::Merged,
                ..
            } => StatusTone::Success,
            Self::Tasks(_) | Self::PullRequest { .. } | Self::Files(_) | Self::Todos(_) => {
                StatusTone::Neutral
            }
        }
    }
}

/// One workspace on the board.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Card {
    pub name: String,
    pub title: String,
    pub stage: Stage,
    pub git: GitState,
    pub additions: usize,
    pub deletions: usize,
    pub badges: Vec<Badge>,
}

impl Card {
    fn of(facts: &WorkspaceFacts, stage: Stage) -> Self {
        Self {
            name: facts.name.clone(),
            title: workspace_title(&facts.name),
            stage,
            git: GitState::of(facts),
            additions: facts.additions,
            deletions: facts.deletions,
            badges: Badge::of(facts),
        }
    }

    #[must_use]
    pub const fn has_diff(&self) -> bool {
        self.additions > 0 || self.deletions > 0
    }

    /// Everything the card shows, as one line for screen readers and the
    /// tooltip: its stage, where its branch stands, then each badge.
    #[must_use]
    pub fn summary(&self) -> String {
        let stage = strings::workspaces::stage(self.stage).to_owned();
        let git = strings::sidebar::git_state(self.git);
        let diff = self
            .has_diff()
            .then(|| strings::workspaces::diff_summary(self.additions, self.deletions));
        let badges = self.badges.iter().map(|badge| badge.detail());
        let parts: Vec<String> = [stage, git]
            .into_iter()
            .chain(diff)
            .chain(badges)
            .collect();
        strings::workspaces::joined(&parts)
    }
}

/// One column: a stage and the workspaces in it, in the daemon's order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Column {
    pub stage: Stage,
    pub cards: Vec<Card>,
}

/// The board for `repository`, or for every repository. Always one column
/// per stage, in [`Stage::BOARD`] order.
#[must_use]
pub fn board(workspaces: &[WorkspaceFacts], repository: Option<&str>) -> Vec<Column> {
    let staged: Vec<(&WorkspaceFacts, Stage)> = workspaces
        .iter()
        .filter(|facts| repository.is_none_or(|name| facts.repository == name))
        .filter_map(|facts| Stage::of(facts).map(|stage| (facts, stage)))
        .collect();
    Stage::BOARD
        .iter()
        .map(|stage| Column {
            stage: *stage,
            cards: staged
                .iter()
                .filter(|(_, have)| have == stage)
                .map(|(facts, stage)| Card::of(facts, *stage))
                .collect(),
        })
        .collect()
}

/// The tasks the strip shows for `repository`: every one still under way,
/// then the latest few that finished.
#[must_use]
pub fn visible_tasks<'a>(
    tasks: &'a [BackgroundTaskFacts],
    repository: Option<&str>,
) -> Vec<&'a BackgroundTaskFacts> {
    let shown: Vec<&BackgroundTaskFacts> = tasks
        .iter()
        .filter(|task| repository.is_none_or(|name| task.repository == name))
        .collect();
    let (active, finished): (Vec<_>, Vec<_>) =
        shown.into_iter().partition(|task| task.status.is_active());
    let skipped = finished.len().saturating_sub(FINISHED_TASKS_SHOWN);
    active
        .into_iter()
        .chain(finished.into_iter().skip(skipped))
        .collect()
}

/// What fills the page under the header.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Body {
    /// Nothing has been read from the daemon yet.
    Loading,
    /// There is nothing to put on a board: offer the way to start.
    NoRepositories,
    Board,
}

/// The repository tab that is showing, if it still exists. A repository
/// removed while its tab was selected falls back to "All".
#[must_use]
pub fn selected_repository(app: &AppState) -> Option<&str> {
    let selected = app.screens.dashboard.repository.as_deref()?;
    app.inventory
        .repositories()
        .iter()
        .any(|repository| repository.name == selected)
        .then_some(selected)
}

#[must_use]
pub fn body(app: &AppState) -> Body {
    let inventory = &app.inventory;
    if !inventory.repositories().is_empty() {
        Body::Board
    } else if *inventory.load() == Load::Pending {
        Body::Loading
    } else {
        Body::NoRepositories
    }
}
