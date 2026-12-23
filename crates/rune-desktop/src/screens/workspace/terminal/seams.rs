//! Stand-ins for what other work packages own and have not landed yet.
//!
//! Each one is the smallest thing the dock needs, behind a name, so the real
//! thing can replace it in one place. They are tracked in the WP-18 pull
//! request.

/// Whether closing a terminal whose shell is still running asks first.
/// An owner decision (PARITY.md 3.5, "confirmations on destructive
/// actions"); flip it here to make closing one click again.
pub const CONFIRM_CLOSING_A_LIVE_TERMINAL: bool = true;

/// A message for the person, shown in the dock until dismissed.
// replace with WP-02 toasts
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    pub text: String,
    pub tone: NoticeTone,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoticeTone {
    Info,
    Problem,
}

impl Notice {
    #[must_use]
    pub fn info(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            tone: NoticeTone::Info,
        }
    }

    #[must_use]
    pub fn problem(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            tone: NoticeTone::Problem,
        }
    }
}
