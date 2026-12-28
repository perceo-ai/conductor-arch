//! A chat as its tab shows it: whether it has a name yet, and the one mark
//! it carries.
//!
//! The tab strip, the closed-chats menu and the new-chat intro all ask the
//! same two questions, so they are answered once, here.

use archductor_core::turn_stop::TurnStopCause;

use super::generation::Generation;

/// The name a chat goes by, or `None` while it has none of its own.
///
/// A chat is opened under a placeholder title and named later, by its
/// agent. `placeholder` is that title: the one string this app sends when it
/// opens a chat, so a chat still wearing it is unnamed, exactly as one with
/// an empty title is.
#[must_use]
pub fn own_title<'a>(title: &'a str, placeholder: &str) -> Option<&'a str> {
    let title = title.trim();
    (!title.is_empty() && !title.eq_ignore_ascii_case(placeholder)).then_some(title)
}

/// What a tab says about its chat beyond its name.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum TabMark {
    #[default]
    None,
    /// The agent is producing output.
    Working,
    /// The agent asked something and waits for the answer.
    NeedsInput,
    /// The agent stopped, and only a person makes it go on.
    Stopped(TurnStopCause),
    /// A turn ended that nobody has looked at yet.
    Finished,
}

/// What is known about a chat when its tab is drawn.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TabFacts {
    /// The chat on show. Nothing needs pointing out about it.
    pub showing: bool,
    pub needs_input: bool,
    pub finished: bool,
    /// Why the chat stopped, if it did.
    pub stopped: Option<TurnStopCause>,
    pub generation: Generation,
}

impl TabFacts {
    /// The one mark the tab carries. A question outranks everything: the
    /// agent is stopped until someone answers. The chat on show is marked
    /// only while it works, since the person is already looking at the rest.
    #[must_use]
    pub const fn mark(self) -> TabMark {
        if self.needs_input {
            return if self.showing {
                TabMark::None
            } else {
                TabMark::NeedsInput
            };
        }
        if !matches!(self.generation, Generation::Idle) {
            return TabMark::Working;
        }
        if self.showing {
            return TabMark::None;
        }
        match self.stopped {
            Some(cause) => TabMark::Stopped(cause),
            None if self.finished => TabMark::Finished,
            None => TabMark::None,
        }
    }
}

#[cfg(test)]
mod tests {
    use archductor_core::turn_stop::TurnStopCause;

    use super::{TabFacts, TabMark, own_title};
    use crate::domain::chat::Generation;

    #[test]
    fn a_chat_is_unnamed_until_it_drops_the_placeholder() {
        assert_eq!(own_title("  Retry queue ", "New chat"), Some("Retry queue"));
        assert_eq!(own_title("", "New chat"), None);
        assert_eq!(own_title("new CHAT", "New chat"), None);
        assert_eq!(
            own_title("New chat about retries", "New chat"),
            Some("New chat about retries")
        );
    }

    #[test]
    fn a_question_outranks_work_and_a_finished_turn() {
        let facts = TabFacts {
            needs_input: true,
            finished: true,
            stopped: Some(TurnStopCause::SignIn),
            generation: Generation::Generating,
            showing: false,
        };
        assert_eq!(facts.mark(), TabMark::NeedsInput);
    }

    #[test]
    fn the_chat_on_show_is_marked_only_while_it_works() {
        let seen = TabFacts {
            showing: true,
            needs_input: true,
            finished: true,
            stopped: Some(TurnStopCause::SignIn),
            generation: Generation::Idle,
        };
        assert_eq!(seen.mark(), TabMark::None);
        let working = TabFacts {
            generation: Generation::Starting,
            ..seen
        };
        assert_eq!(
            TabFacts {
                needs_input: false,
                ..working
            }
            .mark(),
            TabMark::Working
        );
    }

    #[test]
    fn a_stopped_chat_says_why_until_it_goes_on() {
        let facts = TabFacts {
            finished: true,
            stopped: Some(TurnStopCause::SignIn),
            ..TabFacts::default()
        };
        assert_eq!(facts.mark(), TabMark::Stopped(TurnStopCause::SignIn));
        let working = TabFacts {
            generation: Generation::Generating,
            ..facts
        };
        assert_eq!(working.mark(), TabMark::Working);
    }

    #[test]
    fn a_finished_turn_marks_a_chat_nobody_is_looking_at() {
        let facts = TabFacts {
            finished: true,
            ..TabFacts::default()
        };
        assert_eq!(facts.mark(), TabMark::Finished);
    }
}
