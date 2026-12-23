//! The one status pill: a word and an icon in the colour of what it means.
//! The meaning never rests on colour alone; the icon and the word carry it.

use rune::{El, Icon};
use rune_kit::{Badge, BadgeVariant};

use super::{Ui, icons};

/// What a status means. One vocabulary for sessions, checks, pull requests
/// and machines.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum StatusTone {
    /// Nothing to report: idle, archived, unknown.
    #[default]
    Neutral,
    /// Under way.
    Active,
    /// Finished well.
    Success,
    /// Needs a look.
    Warning,
    /// Failed.
    Danger,
}

impl StatusTone {
    const fn variant(self) -> BadgeVariant {
        match self {
            Self::Neutral => BadgeVariant::Neutral,
            Self::Active => BadgeVariant::Accent,
            Self::Success => BadgeVariant::Success,
            Self::Warning => BadgeVariant::Warning,
            Self::Danger => BadgeVariant::Danger,
        }
    }

    const fn glyph(self) -> &'static Icon {
        match self {
            Self::Neutral => &icons::CIRCLE_DASHED,
            Self::Active => &icons::LOADER_CIRCLE,
            Self::Success => &icons::CIRCLE_CHECK,
            Self::Warning => &icons::ALERT,
            Self::Danger => &icons::CIRCLE_X,
        }
    }
}

/// A status pill with the tone's own icon.
#[must_use]
pub fn status_pill(ui: &Ui, tone: StatusTone, label: &str) -> El {
    status_pill_with(ui, tone, tone.glyph(), label)
}

/// A status pill with a more specific icon than the tone's own.
#[must_use]
pub fn status_pill_with(ui: &Ui, tone: StatusTone, glyph: &'static Icon, label: &str) -> El {
    Badge::new(label)
        .variant(tone.variant())
        .icon(glyph)
        .non_live()
        .build(&ui.kit)
}
