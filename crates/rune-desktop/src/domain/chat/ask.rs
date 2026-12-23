//! What an agent is asking the reader: the three shapes a pending
//! interaction takes on screen.

use archductor_core::archcar::harness_contract::ProviderInteractionKind;
use archductor_core::provider_interactions::ProviderInteractionRecord;

/// How a pending interaction is answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AskKind {
    /// Allow or deny one thing the agent wants to do.
    Permission,
    /// One or more questions, each with options.
    Questions,
    /// A plan to approve or send back.
    Plan,
}

impl AskKind {
    /// A question with nothing to pick from can only be allowed or denied,
    /// so it is drawn as a permission.
    #[must_use]
    pub fn of(record: &ProviderInteractionRecord) -> Self {
        match record.kind {
            ProviderInteractionKind::PlanApproval => Self::Plan,
            ProviderInteractionKind::UserQuestion if !record.questions.is_empty() => {
                Self::Questions
            }
            ProviderInteractionKind::UserQuestion | ProviderInteractionKind::Permission => {
                Self::Permission
            }
        }
    }
}

/// The ask that sits between the timeline and the composer: the oldest
/// pending one that is not a plan. Plans are drawn in the timeline.
#[must_use]
pub fn banner(pending: &[ProviderInteractionRecord]) -> Option<&ProviderInteractionRecord> {
    pending
        .iter()
        .find(|record| AskKind::of(record) != AskKind::Plan)
}

/// The plan waiting for approval. This is the one place that decides it.
#[must_use]
pub fn plan(pending: &[ProviderInteractionRecord]) -> Option<&ProviderInteractionRecord> {
    pending
        .iter()
        .find(|record| AskKind::of(record) == AskKind::Plan)
}

/// How many asks are waiting behind the one in the banner.
#[must_use]
pub fn queued_behind(pending: &[ProviderInteractionRecord]) -> usize {
    pending
        .iter()
        .filter(|record| AskKind::of(record) != AskKind::Plan)
        .count()
        .saturating_sub(1)
}
