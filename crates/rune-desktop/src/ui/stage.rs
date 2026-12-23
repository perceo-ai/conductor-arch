//! The mark for a workspace's stage: a dot in the stage's colour. The word
//! is always beside it (a column title, a line of text), so the colour is
//! never the only cue.

use rune::{El, el};

use super::Ui;
use crate::domain::Stage;
use crate::theme::{Rgba, Theme, radius, size};

/// The colour that goes with a stage, from the theme's workspace tokens.
#[must_use]
pub const fn stage_color(theme: &Theme, stage: Stage) -> Rgba {
    let workspace = theme.workspace;
    match stage {
        Stage::NeedsYou => workspace.blocked,
        Stage::Running => workspace.running,
        Stage::Review => workspace.review,
        Stage::Ready => workspace.idle,
        Stage::Archived => workspace.archived,
    }
}

/// A dot in the stage's colour. Decorative: the caller puts the stage's
/// name beside it or in the name of the control that holds it.
#[must_use]
pub fn stage_dot(ui: &Ui, stage: Stage) -> El {
    el().size(size::DOT, size::DOT)
        .radius(radius::PILL)
        .fill(stage_color(&ui.theme, stage).into())
}
