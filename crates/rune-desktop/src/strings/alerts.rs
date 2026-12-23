//! Copy for what tells a person a chat needs them. What a system
//! notification says is built in core (`archductor_core::notifications`),
//! shared with the phone.

/// What an Archductor's chat is filed under in a notification's title, in
/// place of the hidden workspace it lives in.
pub const ARCHDUCTOR: &str = "Archductor";

/// Said of a chat that stopped working and has not been looked at since.
pub const FINISHED: &str = "Finished, not seen yet";

/// A workspace row's summary, with the news that a chat in it finished.
#[must_use]
pub fn with_finished(summary: &str) -> String {
    format!("{summary} \u{b7} {FINISHED}")
}
