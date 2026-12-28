//! The composer: the box a person writes to an agent in.
//!
//! One verb each: a message is *sent* (now) or *queued* (for when the agent
//! is free), and a turn is *stopped*.

use crate::domain::chat::Effort;

/// What a screen reader calls the input.
pub const INPUT_LABEL: &str = "Message";
pub const PLACEHOLDER: &str = "Ask for a change, @ a file or / a command";
pub const PLACEHOLDER_PLANNING: &str = "Describe what to plan";
pub const PLACEHOLDER_REVISING: &str = "What should change in the plan?";
pub const REGION_LABEL: &str = "Write a message";

pub const SEND: &str = "Send";
pub const STOP: &str = "Stop";
pub const STOP_FAILED: &str = "The agent could not be stopped";

pub const FILES_MENU: &str = "Files";
pub const COMMANDS_MENU: &str = "Commands";

pub const AGENT_AND_MODEL: &str = "Agent and model";
/// The one choice under an agent that has no choice of model.
pub const ONLY_MODEL: &str = "Default model";
pub const EFFORT: &str = "Reasoning effort";
pub const FAST: &str = "Fast";
pub const PLAN: &str = "Plan";
pub const ASK: &str = "Ask";
pub const FAST_HELP: &str = "Answer faster, at a higher cost";
pub const PLAN_HELP: &str = "Have the agent propose a plan before it changes anything";
pub const ASK_HELP: &str = "Have the agent ask before each tool it runs";
pub const CHOICE_FAILED: &str = "That setting could not be changed";

pub const CONTEXT_HELP: &str = "How much of the agent's context window is used";
pub const WAITING: &str = "Waiting for you";

pub const QUEUE_LABEL: &str = "Queued messages";
pub const QUEUE_HEADING: &str = "Queued";
/// The same, with what they wait for.
pub const QUEUE_AFTER_EDIT: &str = "Queued. Waiting until you finish editing";
pub const QUEUE_AFTER_ANSWER: &str = "Queued. The agent needs your answer first";
pub const QUEUE_AFTER_TURN: &str = "Queued. Sent when this turn ends";
pub const QUEUE_AFTER_START: &str = "Queued. Sent when the agent is ready";
pub const BEING_EDITED: &str = "Being edited";
pub const EDIT: &str = "Edit";
pub const EDITING: &str = "Editing a queued message";
pub const SAVE_EDIT: &str = "Save";
pub const CANCEL_EDIT: &str = "Cancel";
pub const MOVE_UP: &str = "Move up";
pub const MOVE_DOWN: &str = "Move down";
pub const SEND_NOW: &str = "Send now";
pub const REMOVE: &str = "Remove";
pub const QUEUE_FAILED: &str = "The queue could not be changed";

pub const SEND_FAILED: &str = "Your message was not sent";
pub const SEND_FAILED_HINT: &str = "It is back in the box. Send it again, or restart the agent.";
pub const SESSION_FAILED: &str = "The agent stopped";
pub const SESSION_FAILED_HINT: &str =
    "Restart it to carry on. Queued messages are sent once it is ready.";
/// The turn failed and the agent lives: a new message is all it takes.
pub const TURN_FAILED: &str = "The last message failed";
pub const TURN_FAILED_HINT: &str = "Send a message to try again.";
pub const CHANGE_FAILED: &str = "That change was not saved";
pub const EDIT_FAILED: &str = "The queued message was not changed";
pub const EDIT_FAILED_HINT: &str = "Your text is still in the box. Save it again, or cancel.";
pub const EDIT_LATE: &str = "That message is no longer in the queue";
pub const EDIT_LATE_HINT: &str = "It was sent or removed. Your text is in the box.";
pub const SIGNED_OUT: &str = "The agent is signed out";
pub const SIGNED_OUT_HINT: &str = "Sign in, then send your message again.";
pub const SIGN_IN: &str = "Sign in";
pub const SIGN_IN_HELP: &str = "Run the agent's own sign-in in a terminal";
pub const RESTART_AGENT: &str = "Restart agent";
pub const DISMISS: &str = "Dismiss";

pub const PASTE_FAILED: &str = "The paste could not be attached";
pub const PASTED_IMAGE: &str = "pasted-image.png";
pub const PASTED_FILE: &str = "pasted-file.bin";

/// `42%`.
#[must_use]
pub fn context_used(percent: u8) -> String {
    format!("{percent}%")
}

/// What a screen reader says for the context figure.
#[must_use]
pub fn context_used_label(percent: u8) -> String {
    format!("{percent}% of the context window used")
}

#[must_use]
pub const fn effort(effort: Effort) -> &'static str {
    match effort {
        Effort::Low => "Low",
        Effort::Medium => "Medium",
        Effort::High => "High",
    }
}

/// A choice in the agent and model list: `Claude · Fable 5.1`.
#[must_use]
pub fn agent_model(agent: &str, model: &str) -> String {
    format!("{agent} · {model}")
}

/// A model in the agent and model list that its agent starts on when
/// nobody picks one: `Fable 5.1 · Default`.
#[must_use]
pub fn default_model(model: &str) -> String {
    format!("{model} · Default")
}

/// The name of one queued message's row.
#[must_use]
pub fn queued_label(position: usize, text: &str) -> String {
    format!("Queued message {position}: {text}")
}

/// The name of an action on one queued message.
#[must_use]
pub fn queued_action(action: &str, position: usize) -> String {
    format!("{action}, queued message {position}")
}

/// The toast for pasted files that were too big or unreadable.
#[must_use]
pub fn paste_skipped(names: &[String]) -> String {
    format!("Could not attach {}", names.join(", "))
}

/// What a screen reader says for one row of a mention menu: both of its
/// lines.
#[must_use]
pub fn menu_row(title: &str, detail: &str) -> String {
    if detail.is_empty() {
        title.to_owned()
    } else {
        format!("{title}, {detail}")
    }
}
