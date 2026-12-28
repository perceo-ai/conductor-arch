//! When the app may interrupt a person: the rules for system notifications
//! and for the sound a finished chat makes.
//!
//! Rules only. What an alert says is `archductor_core::notifications`, shared
//! with the phone; showing and playing them is `os::alerts`.

/// Where the chat an event names is, relative to what is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sight {
    /// The event names no chat (a background task, an error with no chat).
    NoChat,
    /// The chat is drawn in the window.
    OnScreen,
    /// The chat is not drawn: another workspace, another page.
    OffScreen,
}

/// Whether an event becomes a system notification.
///
/// A chat on screen tells its own story, so a notification there is noise.
/// A turn ending in *another* workspace is the reason to run several at
/// once, and notifies even while the window has focus.
#[must_use]
pub const fn notifies(window_focused: bool, sight: Sight) -> bool {
    !window_focused || matches!(sight, Sight::OffScreen)
}

/// Whether the system is holding interruptions back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Disturb {
    /// Do-not-disturb, a focus mode or presentation mode is on.
    Held,
    Allowed,
    /// The system would not say. macOS says only once the person has let
    /// the app read their focus status.
    Unknown,
}

impl Disturb {
    /// From what the system reports: whether interruptions are allowed.
    #[must_use]
    pub const fn from_allowed(allowed: Option<bool>) -> Self {
        match allowed {
            Some(false) => Self::Held,
            Some(true) => Self::Allowed,
            None => Self::Unknown,
        }
    }
}

/// Everything that decides whether a finished chat makes a sound.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SoundGate {
    /// "Sound when a chat finishes".
    pub enabled: bool,
    /// "Quiet for the chat on screen".
    pub quiet_when_viewing: bool,
    /// The chat is the one the pane with focus shows, in a focused window.
    pub viewing: bool,
    pub disturb: Disturb,
}

impl SoundGate {
    /// Whether the sound plays. Not knowing whether do-not-disturb is on
    /// plays it: missing a silence is a smaller harm than swallowing the one
    /// signal that a chat needs someone.
    #[must_use]
    pub const fn rings(self) -> bool {
        if !self.enabled || (self.quiet_when_viewing && self.viewing) {
            return false;
        }
        !matches!(self.disturb, Disturb::Held)
    }
}

/// What a chat's tab, or its workspace's row, says about it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    /// The agent asked something and waits for the answer.
    NeedsInput,
    /// The chat finished and has not been looked at since.
    Finished,
}

/// The chat after `current` in `waiting`, going round at the end; the first
/// when `current` is not one of them.
#[must_use]
pub fn next_after(waiting: &[i64], current: Option<i64>) -> Option<i64> {
    let at = current.and_then(|current| waiting.iter().position(|chat| *chat == current));
    at.and_then(|at| waiting.get(at + 1))
        .or_else(|| waiting.first())
        .copied()
}

#[cfg(test)]
mod tests {
    use super::{Disturb, Sight, SoundGate, next_after, notifies};

    #[test]
    fn the_next_chat_goes_round() {
        assert_eq!(next_after(&[], Some(1)), None);
        assert_eq!(next_after(&[4, 2, 9], None), Some(4));
        assert_eq!(next_after(&[4, 2, 9], Some(7)), Some(4));
        assert_eq!(next_after(&[4, 2, 9], Some(4)), Some(2));
        assert_eq!(next_after(&[4, 2, 9], Some(9)), Some(4));
        assert_eq!(next_after(&[4], Some(4)), Some(4));
    }

    #[test]
    fn the_notification_policy_table() {
        let table = [
            (false, Sight::NoChat, true),
            (false, Sight::OnScreen, true),
            (false, Sight::OffScreen, true),
            (true, Sight::NoChat, false),
            (true, Sight::OnScreen, false),
            (true, Sight::OffScreen, true),
        ];
        for (window_focused, sight, expected) in table {
            assert_eq!(
                notifies(window_focused, sight),
                expected,
                "window focused: {window_focused}, chat: {sight:?}"
            );
        }
    }

    #[test]
    fn the_sound_gate_table() {
        // (enabled, quiet when viewing, viewing, disturb) -> rings
        let table = [
            (true, false, false, Disturb::Allowed, true),
            (true, false, true, Disturb::Allowed, true),
            (true, true, false, Disturb::Allowed, true),
            (true, true, true, Disturb::Allowed, false),
            (false, false, false, Disturb::Allowed, false),
            (false, true, true, Disturb::Unknown, false),
            (true, false, false, Disturb::Unknown, true),
            (true, true, true, Disturb::Unknown, false),
            (true, false, false, Disturb::Held, false),
            (true, false, true, Disturb::Held, false),
            (true, true, false, Disturb::Held, false),
        ];
        for (enabled, quiet_when_viewing, viewing, disturb, expected) in table {
            let gate = SoundGate {
                enabled,
                quiet_when_viewing,
                viewing,
                disturb,
            };
            assert_eq!(gate.rings(), expected, "{gate:?}");
        }
    }

    #[test]
    fn do_not_disturb_is_read_from_what_the_system_allows() {
        assert_eq!(Disturb::from_allowed(Some(false)), Disturb::Held);
        assert_eq!(Disturb::from_allowed(Some(true)), Disturb::Allowed);
        assert_eq!(Disturb::from_allowed(None), Disturb::Unknown);
    }
}
