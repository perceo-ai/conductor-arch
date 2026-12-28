//! The row model: one [`Row`] per thing the timeline can show.
//!
//! Row views match on [`RowKind`] (or the coarser [`RowShape`]) and never on
//! the daemon's strings. A class this build does not know decodes to
//! [`RowKind::Unknown`], which is not drawn, so a newer daemon cannot break
//! an older app.

use std::hash::{Hash, Hasher};

use archductor_core::archcar::protocol::{
    ArchcarBackgroundTask, ArchcarProjectionImage, ArchcarProjectionItem, ORIGIN_ARCHDUCTOR_WATCH,
};
use archductor_core::provider_projection::{
    ProjectionRenderClass, ProviderProjectionStatus, ProviderProjectionStreamState,
};

use super::card::watch;
use super::text;

/// Every class the daemon can send. Decoding compares against core's own
/// spelling, so the strings are written once, in core.
const CLASSES: [ProjectionRenderClass; 25] = [
    ProjectionRenderClass::UserChat,
    ProjectionRenderClass::AssistantChat,
    ProjectionRenderClass::PlanCard,
    ProjectionRenderClass::ReasoningCard,
    ProjectionRenderClass::CommandCard,
    ProjectionRenderClass::ProcessCard,
    ProjectionRenderClass::FileCard,
    ProjectionRenderClass::DiffCard,
    ProjectionRenderClass::ToolCard,
    ProjectionRenderClass::SkillCard,
    ProjectionRenderClass::PluginCard,
    ProjectionRenderClass::HookCard,
    ProjectionRenderClass::HookFeedbackCard,
    ProjectionRenderClass::SubagentCard,
    ProjectionRenderClass::NestedTranscriptCard,
    ProjectionRenderClass::BackgroundCard,
    ProjectionRenderClass::PromptCard,
    ProjectionRenderClass::WebCard,
    ProjectionRenderClass::ImageCard,
    ProjectionRenderClass::UsageCard,
    ProjectionRenderClass::WarningCard,
    ProjectionRenderClass::RetryCard,
    ProjectionRenderClass::ErrorCard,
    ProjectionRenderClass::StatusCard,
    ProjectionRenderClass::FallbackCard,
];

const STATUSES: [ProviderProjectionStatus; 5] = [
    ProviderProjectionStatus::Pending,
    ProviderProjectionStatus::Running,
    ProviderProjectionStatus::Complete,
    ProviderProjectionStatus::Failed,
    ProviderProjectionStatus::Canceled,
];

const STREAM_STATES: [ProviderProjectionStreamState; 3] = [
    ProviderProjectionStreamState::Snapshot,
    ProviderProjectionStreamState::Streaming,
    ProviderProjectionStreamState::Complete,
];

/// What a row is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RowKind {
    /// Something the person sent.
    User,
    /// The agent's answer, as prose.
    Assistant,
    /// The agent thinking aloud.
    Reasoning,
    /// A shell command the agent ran.
    Command,
    /// A long-running process the agent started.
    Process,
    /// A task running behind the turn: a command or a subagent.
    Background,
    Error,
    /// The agent is waiting to ask its API again. The daemon sends this
    /// only while nothing newer has arrived.
    Retry,
    /// A file the agent read.
    File,
    /// A change the agent made to a file.
    Diff,
    Skill,
    HookFeedback,
    Tool,
    Plugin,
    /// Work handed to a subagent. Its rows are this row's `children`.
    Subagent,
    NestedTranscript,
    /// Sent by the daemon but not part of the timeline: the plan card is
    /// drawn from the pending approval, and the rest have no row design.
    Plan,
    Hook,
    Prompt,
    Web,
    Image,
    Usage,
    Warning,
    Status,
    Fallback,
    /// A class this build has never heard of.
    Unknown,
}

/// The four ways a row is laid out. Coarser than [`RowKind`]: every tool,
/// file and command row is an [`RowShape::Event`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RowShape {
    /// A bubble on the person's side.
    UserMessage,
    /// Prose on the agent's side.
    AssistantMessage,
    /// Quiet running text.
    Reasoning,
    /// A one-line card that can open: verb, target, status.
    Event,
}

/// Who a row is from, for a screen reader.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Speaker {
    You,
    Agent,
}

impl RowKind {
    fn from_class(class: ProjectionRenderClass) -> Self {
        match class {
            ProjectionRenderClass::UserChat => Self::User,
            ProjectionRenderClass::AssistantChat => Self::Assistant,
            ProjectionRenderClass::PlanCard => Self::Plan,
            ProjectionRenderClass::ReasoningCard => Self::Reasoning,
            ProjectionRenderClass::CommandCard => Self::Command,
            ProjectionRenderClass::ProcessCard => Self::Process,
            ProjectionRenderClass::FileCard => Self::File,
            ProjectionRenderClass::DiffCard => Self::Diff,
            ProjectionRenderClass::ToolCard => Self::Tool,
            ProjectionRenderClass::SkillCard => Self::Skill,
            ProjectionRenderClass::PluginCard => Self::Plugin,
            ProjectionRenderClass::HookCard => Self::Hook,
            ProjectionRenderClass::HookFeedbackCard => Self::HookFeedback,
            ProjectionRenderClass::SubagentCard => Self::Subagent,
            ProjectionRenderClass::NestedTranscriptCard => Self::NestedTranscript,
            ProjectionRenderClass::BackgroundCard => Self::Background,
            ProjectionRenderClass::PromptCard => Self::Prompt,
            ProjectionRenderClass::WebCard => Self::Web,
            ProjectionRenderClass::ImageCard => Self::Image,
            ProjectionRenderClass::UsageCard => Self::Usage,
            ProjectionRenderClass::WarningCard => Self::Warning,
            ProjectionRenderClass::RetryCard => Self::Retry,
            ProjectionRenderClass::ErrorCard => Self::Error,
            ProjectionRenderClass::StatusCard => Self::Status,
            ProjectionRenderClass::FallbackCard => Self::Fallback,
        }
    }

    /// Decode the protocol's `render_class`.
    #[must_use]
    pub fn from_wire(class: &str) -> Self {
        CLASSES
            .into_iter()
            .find(|known| known.as_str() == class)
            .map_or(Self::Unknown, Self::from_class)
    }

    /// How the row is laid out, or `None` when the timeline does not show
    /// this kind at all.
    #[must_use]
    pub const fn shape(self) -> Option<RowShape> {
        match self {
            Self::User => Some(RowShape::UserMessage),
            Self::Assistant => Some(RowShape::AssistantMessage),
            Self::Reasoning => Some(RowShape::Reasoning),
            Self::Command
            | Self::Process
            | Self::Background
            | Self::Error
            | Self::Retry
            | Self::File
            | Self::Diff
            | Self::Skill
            | Self::HookFeedback
            | Self::Tool
            | Self::Plugin
            | Self::Subagent
            | Self::NestedTranscript => Some(RowShape::Event),
            Self::Plan
            | Self::Hook
            | Self::Prompt
            | Self::Web
            | Self::Image
            | Self::Usage
            | Self::Warning
            | Self::Status
            | Self::Fallback
            | Self::Unknown => None,
        }
    }

    #[must_use]
    pub const fn speaker(self) -> Speaker {
        match self {
            Self::User => Speaker::You,
            _ => Speaker::Agent,
        }
    }
}

/// How far the work behind a row has got.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RowStatus {
    /// Sent or queued, not started.
    Pending,
    Running,
    Complete,
    Failed,
    Canceled,
    Unknown,
}

impl RowStatus {
    #[must_use]
    pub fn from_wire(status: &str) -> Self {
        let known = STATUSES.into_iter().find(|known| known.as_str() == status);
        match known {
            Some(ProviderProjectionStatus::Pending) => Self::Pending,
            Some(ProviderProjectionStatus::Running) => Self::Running,
            Some(ProviderProjectionStatus::Complete) => Self::Complete,
            Some(ProviderProjectionStatus::Failed) => Self::Failed,
            Some(ProviderProjectionStatus::Canceled) => Self::Canceled,
            None => Self::Unknown,
        }
    }
}

/// Whether a row's text is still arriving.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StreamState {
    /// A whole value replaced in place.
    Snapshot,
    Streaming,
    Complete,
    Unknown,
}

impl StreamState {
    #[must_use]
    pub fn from_wire(state: &str) -> Self {
        let known = STREAM_STATES
            .into_iter()
            .find(|known| known.as_str() == state);
        match known {
            Some(ProviderProjectionStreamState::Snapshot) => Self::Snapshot,
            Some(ProviderProjectionStreamState::Streaming) => Self::Streaming,
            Some(ProviderProjectionStreamState::Complete) => Self::Complete,
            None => Self::Unknown,
        }
    }
}

/// Where a row came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RowOrigin {
    /// The daemon's projection.
    Daemon,
    /// Typed here and sent; the daemon has not shown it back yet.
    Local,
}

/// An image a row carries: what it is, not its bytes.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct RowImage {
    pub media_type: String,
    /// Decoded size in bytes.
    pub bytes: usize,
}

/// What is known about the work an answer ends, beyond how long it took.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Worked {
    pub started: LocalMoment,
    pub ended: LocalMoment,
    /// By the agent's own name for it. `None` when it is not certain.
    pub model: Option<String>,
}

/// A moment, and what the reader's clocks said then.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct LocalMoment {
    /// Seconds since 1970.
    pub at: i64,
    /// How far the reader's time was ahead of UTC, in seconds.
    pub utc_offset: i64,
}

/// One row of the timeline.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    /// Stable for the life of the row; the element key and the scroll anchor.
    pub id: String,
    pub kind: RowKind,
    pub origin: RowOrigin,
    /// What the row is about: a tool and its target, a file path.
    pub title: String,
    /// The text to show, with hidden blocks already removed.
    pub body: String,
    pub status: RowStatus,
    pub stream: StreamState,
    /// The handle a chat is forked at. Only rows that have one can be.
    pub timeline_seq: Option<i64>,
    /// On the answer that ends a turn, how long the agent worked on it.
    /// Set by [`Timeline::time_turns`](super::Timeline::time_turns).
    pub took_ms: Option<u64>,
    /// With `took_ms`, when the daemon says when the turn ended.
    pub worked: Option<Worked>,
    /// A background task that is a subagent, not a shell command.
    pub background_agent: bool,
    /// How a command ended, when the agent said.
    pub exit_code: Option<i32>,
    /// The background work this row stands for, which can be stopped by id.
    pub task: Option<ArchcarBackgroundTask>,
    pub images: Vec<RowImage>,
    /// A user message the person did not write: an Archductor's watch update.
    pub automatic: bool,
    /// A message the agent has been sent and has not read yet.
    pub unread: bool,
    /// Rows that belong under this one: a subagent's own messages and tools.
    pub children: Vec<Row>,
    /// Changes whenever anything a row view reads changes, children
    /// included. Use it as the row's memo version.
    pub revision: u64,
}

impl Row {
    /// Decode one projection item. Children are attached by
    /// [`Timeline::build`](super::Timeline::build).
    #[must_use]
    pub fn from_item(item: ArchcarProjectionItem) -> Self {
        let kind = RowKind::from_wire(&item.render_class);
        let mut row = Self {
            automatic: kind == RowKind::User && is_watch_update(&item),
            unread: item.unread,
            body: body_for(kind, &item.body),
            id: item.id,
            kind,
            origin: RowOrigin::Daemon,
            title: item.title,
            status: RowStatus::from_wire(&item.status),
            stream: StreamState::from_wire(&item.stream_state),
            timeline_seq: item.timeline_seq,
            took_ms: None,
            worked: None,
            background_agent: item.background_agent,
            exit_code: item.exit_code,
            task: item.background_task,
            images: item.images.into_iter().map(RowImage::from).collect(),
            children: Vec::new(),
            revision: 0,
        };
        row.seal();
        row
    }

    /// A message typed here that the daemon has not shown back yet.
    #[must_use]
    pub fn local(id: String, text: &str) -> Self {
        let mut row = Self {
            id,
            kind: RowKind::User,
            origin: RowOrigin::Local,
            title: String::new(),
            body: text.trim().to_owned(),
            status: RowStatus::Pending,
            stream: StreamState::Complete,
            timeline_seq: None,
            took_ms: None,
            worked: None,
            background_agent: false,
            exit_code: None,
            task: None,
            images: Vec::new(),
            automatic: false,
            unread: false,
            children: Vec::new(),
            revision: 0,
        };
        row.seal();
        row
    }

    /// Whether the timeline shows this row. Unknown kinds are skipped, and
    /// an answer shows once it is whole: half-parsed markdown reflows on
    /// every token.
    #[must_use]
    pub fn is_shown(&self) -> bool {
        match self.kind {
            RowKind::Assistant => self.stream == StreamState::Complete,
            kind => kind.shape().is_some(),
        }
    }

    /// Recompute `revision` after the row or its children changed.
    pub fn seal(&mut self) {
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        self.kind.hash(&mut hasher);
        self.origin.hash(&mut hasher);
        self.title.hash(&mut hasher);
        self.body.hash(&mut hasher);
        self.status.hash(&mut hasher);
        self.stream.hash(&mut hasher);
        self.timeline_seq.hash(&mut hasher);
        self.took_ms.hash(&mut hasher);
        self.worked.hash(&mut hasher);
        self.background_agent.hash(&mut hasher);
        self.exit_code.hash(&mut hasher);
        if let Some(task) = &self.task {
            (&task.id, task.started_at_ms).hash(&mut hasher);
        }
        self.images.hash(&mut hasher);
        self.automatic.hash(&mut hasher);
        self.unread.hash(&mut hasher);
        for child in &self.children {
            child.id.hash(&mut hasher);
            child.revision.hash(&mut hasher);
        }
        self.revision = hasher.finish();
    }
}

/// Whether the background service wrote `item` to say what an Archductor's
/// chats did. It says so on the item; one stored before it did is known by
/// how it starts.
#[must_use]
pub fn is_watch_update(item: &ArchcarProjectionItem) -> bool {
    match item.origin.as_deref() {
        Some(origin) => origin == ORIGIN_ARCHDUCTOR_WATCH,
        None => item.body.trim_start().starts_with(watch::PREFIX),
    }
}

/// Messages lose their hidden blocks; tool output is shown as produced.
fn body_for(kind: RowKind, body: &str) -> String {
    match kind {
        RowKind::User | RowKind::Assistant | RowKind::NestedTranscript | RowKind::Subagent => {
            text::visible(body)
        }
        _ => body.to_owned(),
    }
}

impl From<ArchcarProjectionImage> for RowImage {
    fn from(image: ArchcarProjectionImage) -> Self {
        Self {
            media_type: image.media_type,
            bytes: image.bytes,
        }
    }
}

#[cfg(test)]
#[path = "row_tests.rs"]
mod tests;
