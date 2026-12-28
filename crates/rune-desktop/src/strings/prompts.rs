//! What an agent asks mid-turn: permissions, questions and plans.
//!
//! One vocabulary: a permission is *allowed* or *denied*, a plan is
//! *approved*, a question is *answered*.

use crate::domain::chat::AskKind;

pub const WAITING: &str = "Waiting for you";
pub const PERMISSION: &str = "Permission needed";
pub const QUESTION: &str = "Question";
pub const PLAN: &str = "Proposed plan";

/// The button that makes room for the chat behind an ask.
pub const FOLD: &str = "Fold to read the chat";
pub const UNFOLD: &str = "Open to answer";

pub const ALLOW_ONCE: &str = "Allow once";
pub const ALLOW_SESSION: &str = "Allow for this session";
pub const ALLOW_SESSION_HELP: &str = "Allow this and anything like it until the agent session ends";
pub const DENY: &str = "Deny";
pub const PERMISSION_KEYS: &str = "Press 1, 2 or 3 to answer. Escape shows the chat";

pub const PREVIOUS_QUESTION: &str = "Previous question";
pub const NEXT_QUESTION: &str = "Next question";
pub const OPTIONS: &str = "Answers";
pub const OTHER_LABEL: &str = "Your own answer";
pub const OTHER_PLACEHOLDER: &str = "Type your own answer";
pub const PICK_ONE: &str = "Pick an option";
pub const PICK_SEVERAL: &str = "Pick one or more options";
pub const QUESTION_KEYS: &str = "Press a number to pick, Return to go on. Escape shows the chat";
pub const NEXT: &str = "Next";
pub const SUBMIT: &str = "Submit";
pub const SUBMIT_BLOCKED: &str = "Answer every question first";
pub const SENDING: &str = "Sending your answer…";

pub const OPEN_PLAN: &str = "Open plan";
pub const APPROVE_PLAN: &str = "Approve and build";
pub const PLAN_HINT: &str = "Reply in the chat to ask for changes";
pub const PLAN_BODY: &str = "Plan";

/// The word over the banner: what kind of answer is wanted.
#[must_use]
pub const fn kind(kind: AskKind) -> &'static str {
    match kind {
        AskKind::Permission => PERMISSION,
        AskKind::Questions => QUESTION,
        AskKind::Plan => PLAN,
    }
}

/// What a screen reader calls the banner.
#[must_use]
pub fn banner_label(ask: AskKind, title: &str) -> String {
    if title.is_empty() {
        kind(ask).to_owned()
    } else {
        format!("{}: {title}", kind(ask))
    }
}

/// What is said aloud when an ask appears.
#[must_use]
pub fn announce(ask: AskKind, title: &str) -> String {
    let lead = match ask {
        AskKind::Permission => "The agent needs your permission",
        AskKind::Questions => "The agent has a question for you",
        AskKind::Plan => "The agent proposed a plan",
    };
    if title.is_empty() {
        lead.to_owned()
    } else {
        format!("{lead}: {title}")
    }
}

/// Where the reader is in a batch of questions.
#[must_use]
pub fn question_count(index: usize, total: usize) -> String {
    format!("Question {} of {total}", index + 1)
}

/// An option's button: its number, which is also its key, then its label.
#[must_use]
pub fn option(index: usize, label: &str) -> String {
    format!("{}. {label}", index + 1)
}

/// The line under the banner when more asks wait behind it.
#[must_use]
pub fn queued(count: usize) -> String {
    if count == 1 {
        "1 more request is waiting".to_owned()
    } else {
        format!("{count} more requests are waiting")
    }
}

/// An answer that did not reach the agent.
#[must_use]
pub fn failed(reason: &str) -> String {
    format!("Your answer was not sent: {reason}. Try again.")
}
