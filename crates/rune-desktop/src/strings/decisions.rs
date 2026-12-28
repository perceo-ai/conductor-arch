//! The cards of what an Archductor asks the person to decide.

pub const DECIDE: &str = "Your decision";
pub const PREVIOUS: &str = "Previous decision";
pub const NEXT: &str = "Next decision";
pub const OPTIONS: &str = "Answers";
pub const OWN_LABEL: &str = "Your own words";
pub const OWN_PLACEHOLDER: &str = "Answer or comment in your own words";
pub const ANSWER: &str = "Answer";
pub const ANSWER_HELP: &str = "Settle it with what you wrote";
pub const COMMENT: &str = "Comment";
pub const COMMENT_HELP: &str = "Send what you wrote and keep the decision open";
pub const IGNORE: &str = "Ignore";
pub const IGNORE_HELP: &str = "Close it without an answer. The Archductor is told not to wait.";

/// What a screen reader calls the card.
#[must_use]
pub fn card(question: &str) -> String {
    format!("{DECIDE}: {question}")
}

/// `1 of 3`: which decision is on show.
#[must_use]
pub fn count(index: usize, total: usize) -> String {
    format!("{} of {total}", index + 1)
}

#[must_use]
pub fn failed(why: &str) -> String {
    format!("Couldn't send your reply: {why}")
}
