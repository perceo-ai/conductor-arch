//! What a screen or list shows when it has nothing to show.

use rune::{El, Icon, col, icon};

use super::{Ui, label};
use crate::theme::{size, space, typography};

/// A centred icon, title and one line of detail.
#[must_use]
pub fn empty_state(ui: &Ui, glyph: &'static Icon, title: &str, detail: &str) -> El {
    EmptyState::new(glyph, title, detail).build(ui)
}

/// An empty state that also offers the way out of being empty.
pub struct EmptyState {
    glyph: &'static Icon,
    title: String,
    detail: String,
    action: Option<El>,
}

impl EmptyState {
    #[must_use]
    pub fn new(glyph: &'static Icon, title: &str, detail: &str) -> Self {
        Self {
            glyph,
            title: title.to_owned(),
            detail: detail.to_owned(),
            action: None,
        }
    }

    /// The button that fixes the emptiness: "New workspace", "Try again".
    #[must_use]
    pub fn action(mut self, action: El) -> Self {
        self.action = Some(action);
        self
    }

    #[must_use]
    pub fn build(self, ui: &Ui) -> El {
        let theme = &ui.theme;
        let words = col()
            .w_full()
            .h_full()
            .center()
            .gap(space::MD)
            .padding(space::XXL)
            .child(icon(self.glyph, size::ICON_LARGE).color(theme.text.faint.into()))
            .child(label(&self.title, typography::HEADING, theme.text.heading))
            .child(label(&self.detail, typography::SMALL, theme.text.label).wrap());
        match self.action {
            Some(action) => words.child(col().pt(space::MD).child(action)),
            None => words,
        }
    }
}
