//! The Dashboard: the board of workspaces and the background-task strip.

use crate::domain::workspace::PullRequestState;
use crate::domain::{Stage, TaskStatus};

pub const TITLE: &str = "Dashboard";
pub const DETAIL: &str = "Every workspace, by what it is waiting on";
pub const REPOSITORIES: &str = "Repositories";
pub const ALL: &str = "All";
pub const NEW_WORKSPACE: &str = "New workspace";

pub const LOADING: &str = "Loading workspaces…";
pub const NO_REPOSITORIES: &str = "No repositories yet";
pub const NO_REPOSITORIES_DETAIL: &str =
    "Add a local repository or clone one to create your first workspace and start running agents.";
pub const ADD_REPOSITORY: &str = "Add repository";

pub const RUN_LIVE: &str = "Run live";
pub const RUN_LIVE_DETAIL: &str = "Run script is running";

pub const TASKS: &str = "Background tasks";
pub const NEW_TASK: &str = "New background task";
pub const NO_TASKS: &str = "No background tasks in this repository";
pub const TASKS_FAILED: &str = "Couldn't load background tasks";

/// The line shown when the tasks could not be read, with the reason.
#[must_use]
pub fn tasks_failed(reason: &str) -> String {
    format!("{TASKS_FAILED}: {reason}")
}
pub const OPEN_TASK: &str = "Open";
pub const CANCEL_TASK: &str = "Cancel";
pub const CANCELLING: &str = "Cancelling…";
pub const CANCEL_DETAIL: &str = "Archductor stops following this task: no checks, summary or pull request. \
     Its workspace stays, and an agent already at work there keeps going until you stop it.";
pub const CANCEL_CONFIRM: &str = "Cancel task";
pub const KEEP_RUNNING: &str = "Keep running";
pub const CANCEL_FAILED: &str = "Couldn't cancel the task";

pub const NOT_BUILT_YET: &str = "This isn't in the new app yet";
pub const ADD_REPOSITORY_INSTEAD: &str =
    "For now, add a repository with the Archductor command line.";
pub const NEW_WORKSPACE_INSTEAD: &str =
    "For now, create a workspace with the Archductor command line.";
pub const NEW_TASK_INSTEAD: &str =
    "For now, start a background task with the Archductor command line.";

/// The tooltip on "New workspace".
#[must_use]
pub fn new_workspace_in(repository: &str) -> String {
    format!("New workspace in {repository}")
}

/// What a column says when it has no cards.
#[must_use]
pub const fn empty(stage: Stage) -> &'static str {
    match stage {
        Stage::NeedsYou => "No agent is waiting",
        Stage::Running => "Nothing running",
        Stage::Review => "Nothing in review",
        Stage::Ready => "No ready workspaces",
        Stage::Archived => "No archived workspaces",
    }
}

/// What a screen reader calls a column: `Needs you, 2 workspaces`.
#[must_use]
pub fn column(stage: Stage, cards: usize) -> String {
    format!(
        "{}, {}",
        super::workspaces::stage(stage),
        super::count(cards, "workspace", "workspaces")
    )
}

#[must_use]
pub fn agents(sessions: usize) -> String {
    super::count(sessions, "agent", "agents")
}

#[must_use]
pub fn agents_detail(sessions: usize) -> String {
    super::count(sessions, "active agent session", "active agent sessions")
}

#[must_use]
pub fn blocked(tasks: usize) -> String {
    format!("{tasks} blocked")
}

#[must_use]
pub fn blocked_detail(blocked: usize, open: usize) -> String {
    format!(
        "{} of {}",
        super::count(blocked, "blocked task", "blocked tasks"),
        super::count(open, "open task", "open tasks")
    )
}

#[must_use]
pub fn tasks(open: usize) -> String {
    super::count(open, "task", "tasks")
}

#[must_use]
pub fn tasks_detail(open: usize) -> String {
    super::count(open, "open task", "open tasks")
}

#[must_use]
pub fn files(changed: usize) -> String {
    super::count(changed, "file", "files")
}

#[must_use]
pub fn files_detail(changed: usize) -> String {
    super::count(changed, "changed file", "changed files")
}

#[must_use]
pub fn todos_detail(open: usize) -> String {
    super::count(open, "open todo", "open todos")
}

/// A pull request badge: `#311`. The icon beside it says what it is.
#[must_use]
pub fn pull_request(number: i64) -> String {
    format!("#{number}")
}

/// A pull request badge in full: `Pull request #311 is open`.
#[must_use]
pub fn pull_request_detail(number: i64, state: PullRequestState) -> String {
    let state = match state {
        PullRequestState::Open => "open",
        PullRequestState::Merged => "merged",
        PullRequestState::Closed => "closed",
    };
    format!("Pull request #{number} is {state}")
}

/// Where a background task is, as its row says it.
#[must_use]
pub const fn task_status(status: TaskStatus) -> &'static str {
    match status {
        TaskStatus::Pending => "Starting agent",
        TaskStatus::Running => "Agent working",
        TaskStatus::Checking => "Running checks",
        TaskStatus::Summarizing => "Writing summary",
        TaskStatus::OpeningPullRequest => "Opening pull request",
        TaskStatus::Ready => "Ready for review",
        TaskStatus::Failed => "Failed",
        TaskStatus::Cancelled => "Cancelled",
        TaskStatus::Unknown => "In progress",
    }
}

/// The line under a task's title: its stage, then the service's own note.
#[must_use]
pub fn task_summary(status: TaskStatus, detail: Option<&str>) -> String {
    match detail {
        Some(detail) => format!("{} \u{2014} {detail}", task_status(status)),
        None => task_status(status).to_owned(),
    }
}

#[must_use]
pub fn cancel_title(task: &str) -> String {
    format!("Cancel \u{201c}{task}\u{201d}?")
}

/// What a screen reader calls one task's Open button.
#[must_use]
pub fn open_task(task: &str) -> String {
    format!("Open the workspace for {task}")
}

/// What a screen reader calls one task's Cancel button.
#[must_use]
pub fn cancel_task(task: &str) -> String {
    format!("Cancel {task}")
}
