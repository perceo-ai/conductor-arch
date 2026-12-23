//! The one modal dialog. `ui::prompt` builds the confirm and prompt forms
//! on it.
//!
//! A dialog has the dialog role and a title, keeps focus inside itself while
//! it is open, closes on Escape, the close button or a press outside, and
//! hands focus back to the element that opened it.

use rune::{El, col, row};

use super::overlay;
use super::{Ui, icons};
use crate::state::AppState;
use crate::strings::dialog as copy;
use crate::theme::{size, space};
use crate::ui;

/// How wide a dialog is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum DialogWidth {
    /// Confirmations and short forms.
    #[default]
    Regular,
    /// Forms with lists or two columns.
    Wide,
}

impl DialogWidth {
    const fn points(self) -> f32 {
        match self {
            Self::Regular => size::DIALOG,
            Self::Wide => size::DIALOG_WIDE,
        }
    }
}

/// A modal dialog a view draws while `app.overlays.is_open(key)`. Open it
/// with [`overlay::Msg::OpenDialog`].
pub struct Dialog {
    key: String,
    title: String,
    description: Option<String>,
    width: DialogWidth,
    opener: Option<String>,
    scrollable: bool,
    body: Vec<El>,
    footer: Vec<El>,
}

impl Dialog {
    #[must_use]
    pub fn new(key: &str, title: &str) -> Self {
        Self {
            key: key.to_owned(),
            title: title.to_owned(),
            description: None,
            width: DialogWidth::Regular,
            opener: None,
            scrollable: false,
            body: Vec::new(),
            footer: Vec::new(),
        }
    }

    /// A sentence under the title. It is also what a screen reader reads
    /// after the title.
    #[must_use]
    pub fn description(mut self, description: &str) -> Self {
        self.description = Some(description.to_owned());
        self
    }

    #[must_use]
    pub const fn width(mut self, width: DialogWidth) -> Self {
        self.width = width;
        self
    }

    /// The key of the element focus returns to when the dialog closes.
    #[must_use]
    pub fn opener(mut self, key: &str) -> Self {
        self.opener = Some(key.to_owned());
        self
    }

    /// Let the body scroll when it is taller than the window allows. The
    /// title and the buttons stay where they are.
    #[must_use]
    pub const fn scrollable(mut self) -> Self {
        self.scrollable = true;
        self
    }

    #[must_use]
    pub fn child(mut self, child: El) -> Self {
        self.body.push(child);
        self
    }

    /// A button in the row at the foot of the dialog, leading to trailing.
    /// Put the main action last.
    #[must_use]
    pub fn action(mut self, button: El) -> Self {
        self.footer.push(button);
        self
    }

    /// Draw the dialog into the overlay layer if it is open.
    pub fn build(self, app: &AppState, ui: &mut Ui) {
        if !app.overlays.is_open(&self.key) {
            return;
        }
        let dialog = rune_kit::Dialog::new(&self.key, self.title)
            .open(true)
            .modal(true)
            .width(self.width.points())
            .fit()
            .body_scrollable(self.scrollable)
            // Our own close button: the kit's is smaller than a comfortable
            // target.
            .close_button(false)
            .header_action(
                ui::icon_button(&icons::X, copy::CLOSE)
                    .on_press(overlay::close(&self.key))
                    .build(&ui.kit)
                    .key(format!("{}-close", self.key)),
            )
            .on_close(overlay::close(&self.key));
        let dialog = match self.description {
            Some(description) => dialog.description(description),
            None => dialog,
        };
        let dialog = match self.opener {
            Some(opener) => dialog.focus_return(opener),
            None => dialog,
        };
        let dialog = if self.body.is_empty() {
            dialog
        } else {
            dialog.child(body(self.body))
        };
        let dialog = if self.footer.is_empty() {
            dialog
        } else {
            dialog.footer(footer(self.footer))
        };
        dialog.build(&ui.kit, &mut ui.overlays);
    }
}

/// The dialog's content, inset to line up with its title.
pub(super) fn body(children: Vec<El>) -> El {
    col()
        .w_full()
        .px(space::XL)
        .pb(space::LG)
        .gap(space::LG)
        .children(children)
}

/// The row of buttons at the foot of a dialog, at the trailing edge.
pub(super) fn footer(buttons: Vec<El>) -> El {
    row()
        .w_full()
        .gap(space::MD)
        .padding(space::XL)
        .justify_end()
        .children(buttons)
}
