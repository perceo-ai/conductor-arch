//! The glyph that says where a workspace's branch stands.

use rune::{El, Icon, icon};

use super::icons;
use crate::domain::{GitStateKind, Tone};
use crate::theme::{Rgba, Theme, size};

/// The icon for a git state, in the colour of its tone.
#[must_use]
pub fn git_glyph(theme: &Theme, kind: GitStateKind, tone: Tone) -> El {
    icon(glyph(kind), size::ICON).color(tone_color(theme, tone).into())
}

const fn glyph(kind: GitStateKind) -> &'static Icon {
    match kind {
        GitStateKind::NoChanges => &icons::CIRCLE_DASHED,
        GitStateKind::NoPullRequest => &icons::GIT_BRANCH,
        GitStateKind::Uncommitted => &icons::CIRCLE_DOT,
        GitStateKind::Unpushed => &icons::ARROW_UP_CIRCLE,
        GitStateKind::ChecksRunning => &icons::LOADER_CIRCLE,
        GitStateKind::ChecksFailed => &icons::CIRCLE_X,
        GitStateKind::ChecksUnknown => &icons::GIT_PULL_REQUEST,
        GitStateKind::BehindBase => &icons::ARROW_DOWN_CIRCLE,
        GitStateKind::Ready => &icons::CIRCLE_CHECK,
        GitStateKind::Merged => &icons::GIT_MERGE,
        GitStateKind::Closed => &icons::CIRCLE_SLASH,
    }
}

const fn tone_color(theme: &Theme, tone: Tone) -> Rgba {
    match tone {
        Tone::Muted => theme.text.faint,
        Tone::Pending => theme.status.warning,
        Tone::Failed => theme.status.error,
        Tone::Ready => theme.status.success,
        Tone::Merged => theme.tint.info.foreground,
    }
}
