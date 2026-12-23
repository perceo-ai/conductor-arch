//! The one select: a button showing the current choice that opens a list.
//! The list takes focus, moves with the arrow keys and by typing, and closes
//! on a choice, Escape or an outside press, giving focus back to the button.

use rune::{El, Tx};
use rune_kit::{SelectAppearance, SelectOption};

use super::Ui;
use super::overlay::{self, Msg};
use crate::state::AppState;
use crate::theme::size;

/// How the closed select is drawn.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum SelectLook {
    /// A bordered field, for forms.
    #[default]
    Field,
    /// Text and a chevron with no border, for toolbars and dense rows.
    Compact,
}

/// A list of choices, one of which is current.
pub struct Select {
    key: String,
    label: String,
    choices: Vec<(String, String)>,
    current: Option<String>,
    placeholder: Option<String>,
    look: SelectLook,
}

impl Select {
    /// `label` is what a screen reader calls the control.
    #[must_use]
    pub fn new(key: &str, label: &str) -> Self {
        Self {
            key: key.to_owned(),
            label: label.to_owned(),
            choices: Vec::new(),
            current: None,
            placeholder: None,
            look: SelectLook::Field,
        }
    }

    /// Add a choice. `id` is what the handler receives and names the option
    /// element, `<key>-option-<id>`; `label` is what people read.
    #[must_use]
    pub fn choice(mut self, id: &str, label: &str) -> Self {
        self.choices.push((id.to_owned(), label.to_owned()));
        self
    }

    #[must_use]
    pub fn choices<'a>(mut self, choices: impl IntoIterator<Item = (&'a str, &'a str)>) -> Self {
        for (id, label) in choices {
            self = self.choice(id, label);
        }
        self
    }

    /// The id of the current choice.
    #[must_use]
    pub fn current(mut self, id: Option<&str>) -> Self {
        self.current = id.map(str::to_owned);
        self
    }

    /// What the button says when nothing is chosen.
    #[must_use]
    pub fn placeholder(mut self, text: &str) -> Self {
        self.placeholder = Some(text.to_owned());
        self
    }

    #[must_use]
    pub const fn look(mut self, look: SelectLook) -> Self {
        self.look = look;
        self
    }

    /// Returns the button; the open list goes to the overlay layer.
    /// `on_choose` gets the id of the choice, after the list has closed.
    pub fn build(
        self,
        app: &AppState,
        ui: &mut Ui,
        on_choose: impl Fn(&mut AppState, &str) + Clone + 'static,
    ) -> El {
        let owner = self.key.clone();
        let options = self
            .choices
            .into_iter()
            .map(|(id, label)| SelectOption::new(id, label));
        let select = rune_kit::Select::options(&self.key, options)
            .label(self.label)
            .current(self.current.as_deref())
            .appearance(match self.look {
                SelectLook::Field => SelectAppearance::Field,
                SelectLook::Compact => SelectAppearance::Inline,
            })
            .max_height(size::POPUP_MAX_HEIGHT)
            .open(app.overlays.is_open(&self.key))
            .on_toggle(overlay::toggle(&self.key))
            .on_close(overlay::close(&self.key))
            .on_choose(move |app: &mut AppState, id: &str, _: &mut Tx| {
                overlay::update(app, Msg::Close(owner.clone()));
                on_choose(app, id);
            });
        let select = match self.placeholder {
            Some(placeholder) => select.placeholder(placeholder),
            None => select,
        };
        select.build(&ui.kit, &mut ui.overlays)
    }
}
