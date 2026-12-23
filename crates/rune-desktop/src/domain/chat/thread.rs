//! A chat as a workspace lists it, and the facts that ride with a chat's
//! snapshot.

use archductor_core::archcar::protocol::ArchcarChatThread;
use archductor_core::session_kind::SessionKind;

use super::effort::Effort;

/// The wire value of the one thread status this app acts on.
const CLOSED: &str = "closed";
/// The wire values of the two approval modes.
const ASK: &str = "default";
const UNATTENDED: &str = "bypassPermissions";

/// One chat in a workspace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThreadFacts {
    pub id: i64,
    pub title: String,
    /// Which agent the chat runs. An open set: never match on its name.
    pub agent: SessionKind,
    /// Closed chats keep their history and can be reopened.
    pub open: bool,
    /// When the chat was closed, as the daemon sent it.
    pub closed_at: Option<String>,
    /// The model the chat was last told to use, when it was told.
    pub model: Option<String>,
    pub effort: Option<Effort>,
    pub fast: bool,
}

impl ThreadFacts {
    /// Whether the chat belongs in the chat pane: open, and run by an agent
    /// rather than being a plain terminal.
    #[must_use]
    pub fn is_chat(&self) -> bool {
        self.open && !self.agent.is_shell()
    }
}

impl From<ArchcarChatThread> for ThreadFacts {
    fn from(thread: ArchcarChatThread) -> Self {
        Self {
            id: thread.id,
            title: thread.title,
            agent: SessionKind::new(&thread.provider),
            open: thread.status != CLOSED,
            closed_at: thread.archived_at,
            model: thread.model,
            effort: thread.effort_mode.as_deref().and_then(Effort::from_wire),
            fast: thread.fast_mode,
        }
    }
}

/// Whether the agent asks before each tool call.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum Approval {
    /// The chat has never been told either way.
    #[default]
    Unset,
    Ask,
    Unattended,
    /// A mode this build does not know.
    Other,
}

impl Approval {
    #[must_use]
    pub fn from_wire(mode: Option<&str>) -> Self {
        match mode {
            None => Self::Unset,
            Some(ASK) => Self::Ask,
            Some(UNATTENDED) => Self::Unattended,
            Some(_) => Self::Other,
        }
    }

    /// The word the daemon takes for this mode. `None` for the two that are
    /// not something to ask for.
    #[must_use]
    pub const fn wire(self) -> Option<&'static str> {
        match self {
            Self::Ask => Some(ASK),
            Self::Unattended => Some(UNATTENDED),
            Self::Unset | Self::Other => None,
        }
    }
}

/// The plan a chat is working from.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Plan {
    /// The agent may only plan, not act.
    pub planning: bool,
    /// Where the plan is written, relative to the workspace.
    pub path: Option<String>,
}

#[cfg(test)]
mod tests {
    use archductor_core::archcar::protocol::ArchcarChatThread;

    use super::{Approval, ThreadFacts};

    fn thread(provider: &str, status: &str) -> ThreadFacts {
        ThreadFacts::from(ArchcarChatThread {
            id: 1,
            provider: provider.to_owned(),
            title: "Chat".to_owned(),
            status: status.to_owned(),
            model: None,
            effort_mode: None,
            fast_mode: false,
            updated_at: String::new(),
            archived_at: None,
        })
    }

    #[test]
    fn terminals_and_closed_chats_are_not_in_the_chat_pane() {
        assert!(thread("claude", "idle").is_chat());
        assert!(thread("some-new-agent", "running").is_chat());
        assert!(!thread("shell", "idle").is_chat());
        assert!(!thread("claude", "closed").is_chat());
    }

    #[test]
    fn approval_modes_decode_with_an_unknown_arm() {
        assert_eq!(Approval::from_wire(None), Approval::Unset);
        assert_eq!(Approval::from_wire(Some("default")), Approval::Ask);
        assert_eq!(
            Approval::from_wire(Some("bypassPermissions")),
            Approval::Unattended
        );
        assert_eq!(Approval::from_wire(Some("acceptEdits")), Approval::Other);
    }
}
