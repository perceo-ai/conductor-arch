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

/// The longest an ask is quoted where it is only mentioned.
const HEADLINE_MAX: usize = 240;

/// The ask itself in a few words, for a place that only mentions it: the
/// question, a plan's title, or what the agent wants to do.
#[must_use]
pub fn headline(record: &ProviderInteractionRecord) -> String {
    let line = |text: &str| {
        let mut lines = text.lines().map(str::trim);
        lines.find(|line| !line.is_empty()).unwrap_or("").to_owned()
    };
    let (title, detail) = (line(&record.title), line(&record.detail));
    let words = match AskKind::of(record) {
        AskKind::Questions => record
            .questions
            .first()
            .map(|asked| line(&asked.question))
            .unwrap_or_default(),
        // A plan is markdown and opens with its heading.
        AskKind::Plan => detail.trim_start_matches('#').trim().to_owned(),
        AskKind::Permission if title.is_empty() || detail.is_empty() => detail,
        AskKind::Permission => format!("{title} {detail}"),
    };
    let words = if words.is_empty() { title } else { words };
    if words.chars().count() <= HEADLINE_MAX {
        return words;
    }
    let cut: String = words.chars().take(HEADLINE_MAX - 1).collect();
    format!("{}\u{2026}", cut.trim_end())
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

#[cfg(test)]
mod tests {
    use archductor_core::archcar::harness_contract::ProviderInteractionKind as Kind;

    use super::{HEADLINE_MAX, headline};
    use crate::testing::chat::{interaction, question};

    #[test]
    fn a_headline_is_the_ask_itself() {
        let ask = |kind, title: &str, detail: &str| interaction("a", "w", 1, kind, title, detail);
        let mut asked = ask(Kind::UserQuestion, "Agent question", "");
        asked.questions = vec![question("q", "Which database?\nPick one.", &["Postgres"])];
        assert_eq!(headline(&asked), "Which database?");
        let plan = ask(
            Kind::PlanApproval,
            "Plan",
            "\n## Persist the timer\n\n1. Store it",
        );
        assert_eq!(headline(&plan), "Persist the timer");
        let command = ask(Kind::Permission, "Approve command?", "cargo test\n--locked");
        assert_eq!(headline(&command), "Approve command? cargo test");
        // Whatever is missing, something is said.
        assert_eq!(
            headline(&ask(Kind::PlanApproval, "Plan ready", "")),
            "Plan ready"
        );
        assert_eq!(
            headline(&ask(Kind::Permission, "", "cargo test")),
            "cargo test"
        );
        assert_eq!(
            headline(&ask(Kind::Permission, "Allow it?", "")),
            "Allow it?"
        );
        let long = headline(&ask(Kind::Permission, "", &"long ".repeat(100)));
        assert!(long.chars().count() <= HEADLINE_MAX && long.ends_with('\u{2026}'));
    }
}
