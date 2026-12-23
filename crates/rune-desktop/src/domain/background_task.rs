//! A background task, typed from the daemon's record.
//!
//! The daemon sends `status` as a string (`BACKGROUND_TASK_STATUSES` in
//! core). It is parsed here, once; see `docs/rune/CLEANUP.md`.

use archductor_core::background_tasks::BackgroundTask;

/// Where a background task is in its run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TaskStatus {
    Pending,
    Running,
    Checking,
    Summarizing,
    OpeningPullRequest,
    Ready,
    Failed,
    Cancelled,
    /// A status this build does not know. Core treats anything that is not
    /// a finished status as still under way, so this does too.
    Unknown,
}

impl TaskStatus {
    #[must_use]
    pub fn parse(status: &str) -> Self {
        match status {
            "pending" => Self::Pending,
            "running" => Self::Running,
            "checking" => Self::Checking,
            "summarizing" => Self::Summarizing,
            "opening_pr" => Self::OpeningPullRequest,
            "ready" => Self::Ready,
            "failed" => Self::Failed,
            "cancelled" => Self::Cancelled,
            _ => Self::Unknown,
        }
    }

    /// Still under way, so it can be cancelled.
    #[must_use]
    pub const fn is_active(self) -> bool {
        !matches!(self, Self::Ready | Self::Failed | Self::Cancelled)
    }
}

/// The typed reading of one [`BackgroundTask`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackgroundTaskFacts {
    pub id: i64,
    pub repository: String,
    /// The workspace made for the task, once there is one.
    pub workspace: Option<String>,
    pub title: String,
    pub status: TaskStatus,
    /// The daemon's note on the current status: the error when it failed,
    /// its progress note otherwise. `None` when it sent neither.
    pub detail: Option<String>,
}

impl BackgroundTaskFacts {
    #[must_use]
    pub fn from_record(task: &BackgroundTask) -> Self {
        let note = |text: &str| {
            let text = text.trim();
            (!text.is_empty()).then(|| text.to_owned())
        };
        Self {
            id: task.id,
            repository: task.repository_name.clone(),
            workspace: task.workspace_name.clone(),
            title: task.title.clone(),
            status: TaskStatus::parse(&task.status),
            detail: task
                .error
                .as_deref()
                .and_then(note)
                .or_else(|| note(&task.detail)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::TaskStatus;
    use archductor_core::background_tasks::{
        BACKGROUND_TASK_STATUSES, background_task_is_terminal,
    };

    #[test]
    fn every_status_core_knows_is_typed_and_agrees_on_finished() {
        for status in BACKGROUND_TASK_STATUSES {
            let parsed = TaskStatus::parse(status);
            assert_ne!(parsed, TaskStatus::Unknown, "{status}");
            assert_eq!(
                parsed.is_active(),
                !background_task_is_terminal(status),
                "{status}"
            );
        }
        assert!(TaskStatus::parse("rebasing").is_active());
    }
}
