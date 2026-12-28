//! What the strip offers once the service's answers are in: the next step
//! towards the merge, and "Ship it", which takes all of them.
//!
//! The strip's own table ([`Standing`](super::Standing)) is at hand at once
//! and knows the files in the workspace. The service has asked GitHub, so it
//! also knows about comments, drafts, conflicts with the base and the review
//! bot. Its answer wins for an open pull request with nothing left to push.

use archductor_core::ship::run::{ShipRun, ShipState, StartedBy};
use archductor_core::ship::{NeedsPerson, NextStep};

use super::{Action, Standing, Strip};
use crate::domain::{GitStateKind, Tone};

/// What stands in the way, where the strip's own words do not say it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Notice {
    BaseConflicts,
    ReviewComments,
    LostChecks,
    Draft,
    WaitingForReview,
    MergeQueued,
    NewerOnGitHub,
    Approval,
    ReviewBotLate,
    UnknownCheck,
    Blocked,
    /// On its way to the merge: where it is, in the service's words.
    Shipping(String),
    /// It ended because only a person can go on: why.
    NeedsYou(String),
}

impl Notice {
    #[must_use]
    pub const fn tone(&self) -> Tone {
        match self {
            Self::BaseConflicts | Self::NeedsYou(_) => Tone::Failed,
            _ => Tone::Pending,
        }
    }
}

/// The button for the next step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NextButton {
    /// Work in the files: the agent is asked.
    Ask(Action),
    /// The service does it: checks run again, a draft marked, the merge.
    Take(NextStep),
    /// Ship without the automatic review that did not come.
    GoWithoutBot,
    StopShipping,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Offer {
    pub notice: Option<Notice>,
    /// `None` while there is nothing to do but wait, or nothing at all.
    pub next: Option<NextButton>,
    /// Whether "Ship it" can be pressed.
    pub ship: bool,
    /// Who started the run that the strip shows or that made the merge.
    pub started_by: Option<StartedBy>,
}

/// What the service said, as far as it has.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Said {
    pub step: Option<NextStep>,
    pub run: Option<ShipRun>,
    /// Whether the service can ship at all. An older one cannot.
    pub ships: bool,
}

impl Offer {
    #[must_use]
    pub fn of(strip: &Strip, said: &Said) -> Self {
        let Standing::Git(kind) = strip.standing else {
            return Self::from_table(strip, said);
        };
        if matches!(kind, GitStateKind::Merged | GitStateKind::Closed) {
            let shipped = said
                .run
                .as_ref()
                .filter(|run| kind == GitStateKind::Merged && run.state == ShipState::Merged);
            return Self {
                started_by: shipped.map(|run| run.started_by),
                ..Self::from_table(strip, said)
            };
        }
        if let Some(run) = said
            .run
            .as_ref()
            .filter(|run| run.state == ShipState::Working)
        {
            return Self {
                notice: Some(Notice::Shipping(run.note.clone())),
                next: Some(NextButton::StopShipping),
                ship: false,
                started_by: Some(run.started_by),
            };
        }
        let mut offer = match &said.step {
            Some(step) if on_github(kind) => Self::from_step(strip, said, step),
            _ => Self::from_table(strip, said),
        };
        // Why shipping ended, for as long as that is still what is to do.
        let ended = said.run.as_ref().filter(|run| {
            run.state == ShipState::NeedsPerson
                && (said.step.is_none() || run.step == said.step)
                && offer.notice != Some(Notice::ReviewBotLate)
        });
        if let Some(run) = ended {
            offer.notice = Some(Notice::NeedsYou(run.note.clone()));
            offer.started_by = Some(run.started_by);
        }
        offer
    }

    fn from_table(strip: &Strip, said: &Said) -> Self {
        let next = strip.action().map(NextButton::Ask);
        Self {
            notice: None,
            ship: said.ships
                && next.is_some()
                && strip.standing != Standing::Git(GitStateKind::Closed),
            next,
            started_by: None,
        }
    }

    fn from_step(strip: &Strip, said: &Said, step: &NextStep) -> Self {
        let table = Self::from_table(strip, said);
        let with = |notice, next| Self {
            notice: Some(notice),
            next,
            ship: said.ships,
            started_by: None,
        };
        let ask = |action| Some(NextButton::Ask(action));
        let take = || Some(NextButton::Take(step.clone()));
        match step {
            NextStep::ResolveConflicts => {
                with(Notice::BaseConflicts, ask(Action::ResolveConflicts))
            }
            NextStep::AnswerReview { .. } => {
                with(Notice::ReviewComments, ask(Action::AnswerReview))
            }
            // Checks from elsewhere can only be started again there.
            NextStep::RerunChecks { runs, .. } => with(
                Notice::LostChecks,
                if runs.is_empty() { None } else { take() },
            ),
            NextStep::MarkReady => with(Notice::Draft, take()),
            NextStep::WaitForReview => with(Notice::WaitingForReview, None),
            NextStep::WaitForMerge => Self {
                ship: false,
                ..with(Notice::MergeQueued, None)
            },
            NextStep::NeedsPerson { reason } => match reason {
                NeedsPerson::NewerOnGitHub => with(Notice::NewerOnGitHub, None),
                NeedsPerson::Approval => with(Notice::Approval, None),
                NeedsPerson::UnknownCheck => with(Notice::UnknownCheck, None),
                NeedsPerson::Blocked => with(Notice::Blocked, None),
                NeedsPerson::ReviewBotLate => Self {
                    ship: false,
                    ..with(
                        Notice::ReviewBotLate,
                        said.ships.then_some(NextButton::GoWithoutBot),
                    )
                },
                NeedsPerson::Closed => table,
            },
            // The table sees a failed check or a new base sooner: it is read
            // more often.
            _ if !matches!(strip.action(), Some(Action::Review | Action::Merge)) => table,
            // Shipping would do no more than this.
            NextStep::Merge { .. } => Self {
                next: take(),
                ship: false,
                ..table
            },
            _ => Self {
                next: None,
                ..table
            },
        }
    }
}

/// Whether everything there is to ship is on GitHub, so that its word counts.
const fn on_github(kind: GitStateKind) -> bool {
    matches!(
        kind,
        GitStateKind::ChecksRunning
            | GitStateKind::ChecksUnknown
            | GitStateKind::ChecksFailed
            | GitStateKind::BehindBase
            | GitStateKind::Ready
    )
}

#[cfg(test)]
pub(crate) mod tests;
