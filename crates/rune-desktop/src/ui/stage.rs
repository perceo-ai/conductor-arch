//! The mark for a workspace's stage: a dot in the stage's colour. The word
//! is always beside it (a column title, a line of text), so the colour is
//! never the only cue.

use rune::{El, el};
use rune_kit::{Kit, Spinner};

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

/// The mark for work under way: the kit's row spinner, in the colour for
/// work under way. The sidebar leads a working workspace's row with it and
/// a tool call in a chat leads with it while it runs, so the two say "at
/// work" the same way. Decorative: the caller says what is at work.
#[must_use]
pub fn working_spinner(ui: &Ui) -> El {
    working_spinner_in(&ui.theme, &ui.kit)
}

/// [`working_spinner`], for a view that is handed the theme and the kit
/// and not the whole `Ui`.
#[must_use]
pub fn working_spinner_in(theme: &Theme, kit: &Kit) -> El {
    working_spinner_sized(theme, kit, kit.text_size(size::ICON_SM))
}

/// [`working_spinner_in`], at an explicit size instead of the icon size the
/// UI font is scaled to. Lets a caller share one size between the spinner
/// and whatever it replaces.
#[must_use]
pub fn working_spinner_sized(theme: &Theme, kit: &Kit, size: f32) -> El {
    Spinner::new()
        .size(size)
        .color(theme.workspace.working.into())
        .build(kit)
}
