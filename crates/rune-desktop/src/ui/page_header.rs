//! The one page header: a title, an optional line under it, and the page's
//! actions at the trailing edge.

use rune::{El, col, row};

use super::{Ui, label};
use crate::theme::{space, typography};

pub struct PageHeader {
    title: String,
    detail: Option<String>,
    actions: Vec<El>,
}

impl PageHeader {
    #[must_use]
    pub fn new(title: &str) -> Self {
        Self {
            title: title.to_owned(),
            detail: None,
            actions: Vec::new(),
        }
    }

    /// One line under the title saying what the page is for.
    #[must_use]
    pub fn detail(mut self, detail: &str) -> Self {
        self.detail = Some(detail.to_owned());
        self
    }

    /// A button at the trailing edge. Put the main action last.
    #[must_use]
    pub fn action(mut self, action: El) -> Self {
        self.actions.push(action);
        self
    }

    #[must_use]
    pub fn build(self, ui: &Ui) -> El {
        let theme = &ui.theme;
        let title = label(&self.title, typography::TITLE, theme.text.heading)
            .truncate()
            .role("heading");
        let words = col().grow(1.0).shrink().gap(space::HAIR).child(title);
        let words = match &self.detail {
            Some(detail) => {
                words.child(label(detail, typography::SMALL, theme.text.label).truncate())
            }
            None => words,
        };
        row()
            .w_full()
            .items_center()
            .gap(space::LG)
            .child(words)
            .child(row().items_center().gap(space::MD).children(self.actions))
    }
}
