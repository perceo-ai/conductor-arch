//! Copy for what tells a person a chat needs them. What a system
//! notification says is built in core (`archductor_core::notifications`),
//! shared with the phone.

/// What an Archductor's chat is filed under in a notification's title, in
/// place of the hidden workspace it lives in.
pub const ARCHDUCTOR: &str = "Archductor";

/// Said of a chat that stopped working and has not been looked at since.
pub const FINISHED: &str = "Finished, not seen yet";

/// A clicked notification came from a machine the app has since left.
pub const OTHER_MACHINE: &str = "That chat is on another machine";
pub const OTHER_MACHINE_HELP: &str = "Switch to that machine to open it.";
/// A clicked notification's chat was closed, or its workspace put away.
pub const CHAT_GONE: &str = "That chat is no longer open";
pub const NOT_OPENED: &str = "The chat could not be opened";

/// Asked for the next chat that needs someone, and there is none, or only
/// the one on show.
pub const NOTHING_WAITING: &str = "No other chat needs you";
pub const NEXT_FAILED: &str = "Couldn't look for the next chat that needs you";

/// A workspace row's summary, with the news that a chat in it finished.
#[must_use]
pub fn with_finished(summary: &str) -> String {
    format!("{summary} \u{b7} {FINISHED}")
}
