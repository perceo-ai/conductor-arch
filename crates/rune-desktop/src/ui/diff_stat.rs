//! Lines added and removed, as the two counts beside a workspace: `+12 −3`.
//! One helper, so every list colours and words them the same way.

use rune::{El, row};

use super::{Ui, label};
use crate::strings::workspaces as copy;
use crate::theme::{space, typography};

/// The counts in the diff colours. A screen reader hears them as one
/// phrase; the colour is never the only cue, the sign is.
#[must_use]
pub fn diff_stat(ui: &Ui, additions: usize, deletions: usize) -> El {
    let diff = ui.theme.diff;
    row()
        .items_center()
        .gap(space::SM)
        .role("text")
        .label(copy::diff_summary(additions, deletions))
        .child(label(
            &copy::additions(additions),
            typography::CODE_SMALL,
            diff.added.accent,
        ))
        .child(label(
            &copy::deletions(deletions),
            typography::CODE_SMALL,
            diff.removed.accent,
        ))
}
