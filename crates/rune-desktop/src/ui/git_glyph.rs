//! The glyph that says where a workspace's branch stands.

use rune::{El, Icon, icon};

use super::icons;
use crate::domain::GitStateKind;
use crate::theme::{Rgba, Theme, size};

/// The icon for a git state, in that state's colour.
#[must_use]
pub fn git_glyph(theme: &Theme, kind: GitStateKind) -> El {
    icon(glyph(kind), size::ICON).color(color(theme, kind).into())
}

/// The same icon and colour, for something that draws them itself.
#[must_use]
pub const fn git_paint(theme: &Theme, kind: GitStateKind) -> (&'static Icon, Rgba) {
    (glyph(kind), color(theme, kind))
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

const fn color(theme: &Theme, kind: GitStateKind) -> Rgba {
    let git = theme.git;
    match kind {
        GitStateKind::NoChanges | GitStateKind::ChecksUnknown | GitStateKind::Closed => git.idle,
        GitStateKind::NoPullRequest => git.no_pull_request,
        GitStateKind::Uncommitted | GitStateKind::Unpushed => git.local,
        GitStateKind::ChecksRunning => git.running,
        GitStateKind::ChecksFailed => git.failing,
        GitStateKind::BehindBase => git.behind,
        GitStateKind::Ready => git.ready,
        GitStateKind::Merged => git.merged,
    }
}
