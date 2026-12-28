//! The one mark at the end of a workspace's row: why it needs the person.
//!
//! Where the branch and its pull request stand is the glyph that leads the
//! row (`ui::git_glyph`), and so are an agent at work and a finished chat.
//! This is the other end: something stopped and will not go on by itself.
//!
//! To add a reason: add a variant, give it its place in [`Mark::of`] (first
//! match wins, most urgent first), and answer for it in the three methods
//! below. The row, its spoken description and the card follow from those.

use rune::{Icon, icon};
use rune_kit::shell::RowStatus;

use super::model::WorkspaceRow;
use crate::domain::chat::AskKind;
use crate::strings::{sidebar as copy, sidebar_peeks as peeks};
use crate::theme::size;
use crate::ui::{Ui, icons};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    /// An agent asked a question.
    Question,
    /// An agent wrote a plan and waits for approval.
    Plan,
    /// An agent wants leave to do one thing.
    Permission,
    /// An agent waits, and an older service does not say for what.
    Waiting,
}

impl Mark {
    /// The mark for a workspace: `awaiting_input` and `waiting` as listed.
    #[must_use]
    pub const fn of(awaiting_input: bool, waiting: Option<AskKind>) -> Option<Self> {
        match waiting {
            Some(AskKind::Questions) => Some(Self::Question),
            Some(AskKind::Plan) => Some(Self::Plan),
            Some(AskKind::Permission) => Some(Self::Permission),
            None if awaiting_input => Some(Self::Waiting),
            None => None,
        }
    }

    #[must_use]
    pub const fn glyph(self) -> &'static Icon {
        match self {
            Self::Question => &icons::CIRCLE_HELP,
            Self::Plan => &icons::LIST_CHECKS,
            Self::Permission | Self::Waiting => &icons::ALERT_CIRCLE,
        }
    }

    /// What the row's description says.
    #[must_use]
    pub const fn sentence(self) -> &'static str {
        match self {
            Self::Question => copy::HAS_A_QUESTION,
            Self::Plan => copy::HAS_A_PLAN,
            Self::Permission => copy::WANTS_PERMISSION,
            Self::Waiting => copy::AWAITING_INPUT,
        }
    }

    /// The word on the card's pill.
    #[must_use]
    pub const fn word(self) -> &'static str {
        match self {
            Self::Question => peeks::QUESTION,
            Self::Plan => peeks::PLAN,
            Self::Permission => peeks::PERMISSION,
            Self::Waiting => peeks::NEEDS_INPUT,
        }
    }
}

impl WorkspaceRow {
    #[must_use]
    pub const fn mark(&self) -> Option<Mark> {
        Mark::of(self.awaiting_input, self.waiting)
    }
}

/// The mark as the row draws it. Decoration only; the row's description
/// says it.
pub fn status(ui: &Ui, mark: Mark) -> RowStatus {
    let glyph = icon(mark.glyph(), size::ICON_SM).color(ui.theme.status.warning.into());
    RowStatus::Other(glyph.a11y_hidden())
}

#[cfg(test)]
mod tests {
    use super::Mark;
    use crate::domain::chat::AskKind;

    #[test]
    fn a_mark_says_what_the_agent_wants_when_the_service_does() {
        assert_eq!(Mark::of(false, None), None);
        assert_eq!(Mark::of(true, None), Some(Mark::Waiting));
        assert_eq!(
            Mark::of(true, Some(AskKind::Questions)),
            Some(Mark::Question)
        );
        assert_eq!(Mark::of(true, Some(AskKind::Plan)), Some(Mark::Plan));
        assert_eq!(
            Mark::of(true, Some(AskKind::Permission)),
            Some(Mark::Permission)
        );
    }
}
