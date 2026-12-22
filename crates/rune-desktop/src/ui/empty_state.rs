//! What a screen or list shows when it has nothing to show.

use rune::{El, Icon, col, icon};

use super::{Ui, label};
use crate::theme::{size, space, typography};

/// A centred icon, title and one line of detail.
#[must_use]
pub fn empty_state(ui: &Ui, glyph: &'static Icon, title: &str, detail: &str) -> El {
    let theme = &ui.theme;
    col()
        .w_full()
        .h_full()
        .center()
        .gap(space::MD)
        .padding(space::XXL)
        .child(icon(glyph, size::ICON_LARGE).color(theme.text.faint.into()))
        .child(label(title, typography::HEADING, theme.text.heading))
        .child(label(detail, typography::SMALL, theme.text.label).wrap())
}
