//! Tasks and todos as one list of outstanding work.
//!
//! To a person reading a workspace's summary, a task and a todo are the same
//! thing: a line of work. They differ only in how much the record carries.
//! The daemon sends both statuses as free strings; they are read into enums
//! here, once. Ported from `desktop/src/lib/summaryWorkItems.ts`; it belongs
//! in core (see `docs/rune/CLEANUP.md`).

use archductor_core::workspace::Todo;
use archductor_core::workspace_intel::Task;

/// Where a task stands. The daemon's set is closed today
/// (`workspace_intel::TASK_STATUSES`), but a newer daemon may add to it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TaskStatus {
    Todo,
    InProgress,
    Blocked,
    Review,
    Done,
    /// A status this build does not know, kept as the daemon sent it.
    Unknown(String),
}

impl TaskStatus {
    /// The statuses a person can choose, in the order work moves through
    /// them.
    pub const CHOICES: [Self; 5] = [
        Self::Todo,
        Self::InProgress,
        Self::Blocked,
        Self::Review,
        Self::Done,
    ];

    #[must_use]
    pub fn parse(wire: &str) -> Self {
        match wire {
            "todo" => Self::Todo,
            "in_progress" => Self::InProgress,
            "blocked" => Self::Blocked,
            "review" => Self::Review,
            "done" => Self::Done,
            other => Self::Unknown(other.to_owned()),
        }
    }

    /// The word the daemon uses for this status.
    #[must_use]
    pub fn wire(&self) -> &str {
        match self {
            Self::Todo => "todo",
            Self::InProgress => "in_progress",
            Self::Blocked => "blocked",
            Self::Review => "review",
            Self::Done => "done",
            Self::Unknown(other) => other,
        }
    }

    /// Unfinished work first, finished work last: the list is read to
    /// answer "what is outstanding".
    const fn rank(&self) -> u8 {
        match self {
            Self::Blocked => 0,
            Self::InProgress => 1,
            Self::Review => 2,
            Self::Todo | Self::Unknown(_) => 3,
            Self::Done => 4,
        }
    }
}

/// Whether a todo is still open. Todos only ever carry `open` or `done`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TodoStatus {
    Open,
    Done,
}

impl TodoStatus {
    #[must_use]
    pub fn parse(wire: &str) -> Self {
        if wire == "done" {
            Self::Done
        } else {
            Self::Open
        }
    }
}

/// Who wrote a todo down.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TodoOrigin {
    /// A person typed it.
    Person,
    /// An agent lifted it out of a chat.
    Chat,
}

impl TodoOrigin {
    #[must_use]
    pub fn parse(wire: &str) -> Self {
        if wire == "context" {
            Self::Chat
        } else {
            Self::Person
        }
    }
}

/// Which record a work item came from. Task and todo ids overlap, so an
/// item is only identified by both.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum WorkKind {
    Task,
    Todo,
}

/// One line of outstanding work.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkItem {
    pub kind: WorkKind,
    pub id: i64,
    pub title: String,
    pub status: TaskStatus,
    /// The person who owns a task, when one is recorded.
    pub owner: Option<String>,
    /// The parts of the codebase a task means to touch.
    pub areas: Vec<String>,
    /// Set for a todo an agent wrote down from a chat.
    pub from_chat: bool,
    /// Why a task is blocked, when it says.
    pub blocked_reason: Option<String>,
}

fn filled(text: Option<&str>) -> Option<String> {
    text.map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
}

impl From<&Task> for WorkItem {
    fn from(task: &Task) -> Self {
        Self {
            kind: WorkKind::Task,
            id: task.id,
            title: task.title.clone(),
            status: TaskStatus::parse(&task.status),
            owner: filled(task.owner.as_deref()),
            areas: task.intended_areas.clone(),
            from_chat: false,
            blocked_reason: filled(task.blocked_reason.as_deref()),
        }
    }
}

impl From<&Todo> for WorkItem {
    fn from(todo: &Todo) -> Self {
        Self {
            kind: WorkKind::Todo,
            id: todo.id,
            title: todo.text.clone(),
            status: match TodoStatus::parse(&todo.status) {
                TodoStatus::Open => TaskStatus::Todo,
                TodoStatus::Done => TaskStatus::Done,
            },
            owner: None,
            areas: Vec::new(),
            from_chat: TodoOrigin::parse(&todo.source) == TodoOrigin::Chat,
            blocked_reason: None,
        }
    }
}

/// Tasks and todos as one list: by status, then tasks before todos (they
/// carry more), then oldest first.
#[must_use]
pub fn merge(tasks: &[Task], todos: &[Todo]) -> Vec<WorkItem> {
    let mut items: Vec<WorkItem> = tasks
        .iter()
        .map(WorkItem::from)
        .chain(todos.iter().map(WorkItem::from))
        .collect();
    items.sort_by_key(|item| (item.status.rank(), item.kind, item.id));
    items
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_statuses_offered_are_the_ones_core_and_the_cli_accept() {
        let offered: Vec<&str> = TaskStatus::CHOICES.iter().map(TaskStatus::wire).collect();
        assert_eq!(offered, archductor_core::workspace_intel::TASK_STATUSES);
        for status in archductor_core::workspace_intel::TASK_STATUSES {
            assert_eq!(TaskStatus::parse(status).wire(), status);
            assert!(!matches!(TaskStatus::parse(status), TaskStatus::Unknown(_)));
        }
    }

    fn task(id: i64, status: &str) -> Task {
        Task {
            id,
            workspace_id: 1,
            title: format!("task {id}"),
            body: String::new(),
            status: status.to_owned(),
            owner_session_id: None,
            owner: Some("  ".to_owned()),
            intended_areas: Vec::new(),
            blocked_reason: None,
            review_notes: String::new(),
            linked_session_ids: Vec::new(),
            created_at: String::new(),
            updated_at: String::new(),
        }
    }

    fn todo(id: i64, status: &str, source: &str) -> Todo {
        Todo {
            id,
            workspace_id: 1,
            text: format!("todo {id}"),
            status: status.to_owned(),
            source: source.to_owned(),
            created_at: String::new(),
            updated_at: String::new(),
        }
    }

    #[test]
    fn outstanding_work_leads_and_tasks_lead_todos() {
        let tasks = [task(2, "done"), task(1, "todo"), task(3, "blocked")];
        let todos = [todo(1, "open", "user"), todo(2, "done", "context")];
        let order: Vec<(WorkKind, i64)> = merge(&tasks, &todos)
            .iter()
            .map(|item| (item.kind, item.id))
            .collect();
        assert_eq!(
            order,
            [
                (WorkKind::Task, 3),
                (WorkKind::Task, 1),
                (WorkKind::Todo, 1),
                (WorkKind::Task, 2),
                (WorkKind::Todo, 2),
            ]
        );
    }

    #[test]
    fn a_todo_from_a_chat_says_so_and_blank_owners_are_dropped() {
        let items = merge(&[task(1, "review")], &[todo(1, "open", "context")]);
        assert_eq!(items[0].owner, None);
        assert!(items[1].from_chat);
        assert_eq!(items[1].status, TaskStatus::Todo);
    }

    #[test]
    fn a_status_from_a_newer_daemon_survives_the_round_trip() {
        let status = TaskStatus::parse("parked");
        assert_eq!(status, TaskStatus::Unknown("parked".to_owned()));
        assert_eq!(status.wire(), "parked");
        for choice in TaskStatus::CHOICES {
            assert_eq!(TaskStatus::parse(choice.wire()), choice);
        }
    }
}
