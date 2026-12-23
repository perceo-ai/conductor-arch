//! What every dialog form here is made of: where a submit stands, a labelled
//! text field tied to its error, the error line for what the background
//! service refused, section headings and the buttons at the foot.
//!
//! Electron had `useSubmit` plus hand-written markup per dialog; one busy
//! word was "Working…", another "Creating...". Here they are one set.

use rune::{El, TextEdit, Tx, col};
use rune_kit::{Button, ButtonVariant, Callout, Field, TextArea, TextInput};

use crate::state::AppState;
use crate::strings::dialog as dialog_copy;
use crate::strings::dialogs as copy;
use crate::theme::{space, typography};
use crate::ui::overlay;
use crate::ui::{Ui, label};

/// Where a form's request stands.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Submit {
    #[default]
    Idle,
    /// Sent and not answered. The form cannot be sent twice.
    Busy,
    /// Turned down, with the reason written for people. What was typed stays.
    Failed(String),
}

impl Submit {
    #[must_use]
    pub const fn is_busy(&self) -> bool {
        matches!(self, Self::Busy)
    }

    #[must_use]
    pub fn error(&self) -> Option<&str> {
        match self {
            Self::Failed(reason) => Some(reason),
            Self::Idle | Self::Busy => None,
        }
    }
}

/// Reaches a form's text from the app state. `None` once the dialog that
/// owned it has been replaced, which drops the edit.
pub trait EditLens: for<'a> Fn(&'a mut AppState) -> Option<&'a mut TextEdit> + 'static {}
impl<F> EditLens for F where F: for<'a> Fn(&'a mut AppState) -> Option<&'a mut TextEdit> + 'static {}

/// One labelled line of text. Its error, when it has one, is drawn under it,
/// announced, and read as the field's description.
pub struct TextField<'a> {
    key: &'a str,
    label: &'a str,
    edit: &'a TextEdit,
    placeholder: &'a str,
    help: Option<&'a str>,
    error: Option<&'a str>,
    autofocus: bool,
    trailing: Option<El>,
}

impl<'a> TextField<'a> {
    #[must_use]
    pub const fn new(key: &'a str, label: &'a str, edit: &'a TextEdit) -> Self {
        Self {
            key,
            label,
            edit,
            placeholder: "",
            help: None,
            error: None,
            autofocus: false,
            trailing: None,
        }
    }

    #[must_use]
    pub const fn placeholder(mut self, placeholder: &'a str) -> Self {
        self.placeholder = placeholder;
        self
    }

    /// A line under the field saying what it is for.
    #[must_use]
    pub const fn help(mut self, help: &'a str) -> Self {
        self.help = Some(help);
        self
    }

    #[must_use]
    pub const fn error(mut self, error: Option<&'a str>) -> Self {
        self.error = error;
        self
    }

    #[must_use]
    pub const fn autofocus(mut self) -> Self {
        self.autofocus = true;
        self
    }

    /// A button inside the field's box, at its trailing edge.
    #[must_use]
    pub fn trailing(mut self, button: El) -> Self {
        self.trailing = Some(button);
        self
    }

    /// `on_submit` runs on Return, so every field sends its form.
    pub fn build(self, ui: &Ui, lens: impl EditLens, on_submit: impl Fn(&mut AppState) + 'static) -> El {
        let input = TextInput::new(self.edit)
            .label(self.label)
            .placeholder(self.placeholder)
            .width(None)
            .invalid(self.error.is_some())
            .on_edit_opt(lens)
            .on_submit(move |app: &mut AppState, _: &mut Tx| on_submit(app));
        let input = if self.autofocus { input.autofocus() } else { input };
        let input = match self.trailing {
            Some(button) => input.trailing(button),
            None => input,
        };
        let field = Field::new()
            .label(self.label)
            .control(input.build(&ui.kit).key(self.key))
            .error_opt(self.error);
        match self.help {
            Some(help) => field.suffix(help),
            None => field,
        }
        .build(&ui.kit)
    }
}

/// A labelled box for several lines of text: a task or a prompt. Return adds
/// a line here, as it does anywhere people write prose.
// One argument per thing a caller says about its field; a builder for two
// callers would be more code than it saves.
#[allow(clippy::too_many_arguments)]
pub fn text_area(
    ui: &Ui,
    key: &str,
    name: &str,
    edit: &TextEdit,
    placeholder: &str,
    help: &str,
    error: Option<&str>,
    lens: impl EditLens,
) -> El {
    let area = TextArea::new(edit)
        .label(name)
        .placeholder(placeholder)
        .width(None)
        .auto_grow(AREA_ROWS.0, AREA_ROWS.1)
        .invalid(error.is_some())
        .autofocus()
        .on_edit_opt(lens)
        .build(&ui.kit)
        .key(key);
    Field::new()
        .label(name)
        .control(area)
        .suffix(help)
        .error_opt(error)
        .build(&ui.kit)
}

/// The fewest and the most lines a text area shows before it scrolls.
const AREA_ROWS: (usize, usize) = (3, 8);

/// What the background service said when it turned the form down. It is an
/// alert, so it is read out as it appears; what was typed stays.
#[must_use]
pub fn failure(ui: &Ui, key: &str, reason: &str) -> El {
    Callout::danger()
        .title(copy::PROBLEM)
        .description(reason)
        .wrap_anywhere()
        .role("alert")
        .label(reason)
        .build(&ui.kit)
        .key(key)
}

/// A hint that is not an error: why something is off, what happens next.
#[must_use]
pub fn note(ui: &Ui, key: &str, words: &str) -> El {
    label(words, typography::SMALL, ui.theme.text.label)
        .wrap()
        .w_full()
        .key(key)
}

/// A titled group inside a dialog.
#[must_use]
pub fn section(ui: &Ui, key: &str, title: &str, detail: Option<&str>, children: Vec<El>) -> El {
    let theme = &ui.theme;
    let heading = col()
        .w_full()
        .gap(space::HAIR)
        .child(label(title, typography::BODY_STRONG, theme.text.heading));
    let heading = match detail {
        Some(detail) => heading.child(label(detail, typography::SMALL, theme.text.label).wrap()),
        None => heading,
    };
    col()
        .w_full()
        .gap(space::MD)
        .role("group")
        .label(title)
        .child(heading)
        .children(children)
        .key(key)
}

/// The Cancel button every dialog here ends with.
#[must_use]
pub fn cancel(ui: &Ui, dialog: &'static str) -> El {
    Button::new(dialog_copy::CANCEL)
        .variant(ButtonVariant::Ghost)
        .on_press(overlay::close(dialog))
        .build(&ui.kit)
        .key(format!("{dialog}-cancel"))
}

/// The button that sends a form. While the request runs it says so and
/// cannot be pressed again.
pub fn primary(
    ui: &Ui,
    dialog: &'static str,
    name: &str,
    busy_name: &str,
    submit: &Submit,
    on_press: impl Fn(&mut AppState) + 'static,
) -> El {
    let busy = submit.is_busy();
    Button::new(if busy { busy_name } else { name })
        .variant(if busy { ButtonVariant::Loading } else { ButtonVariant::Contrast })
        .disabled(busy)
        .on_press(on_press)
        .build(&ui.kit)
        .key(format!("{dialog}-submit"))
}

/// A secondary button inside a form: "Rename", "Link".
pub fn action(
    ui: &Ui,
    key: &str,
    name: &str,
    disabled: bool,
    on_press: impl Fn(&mut AppState) + 'static,
) -> El {
    Button::new(name)
        .variant(ButtonVariant::Neutral)
        .disabled(disabled)
        .on_press(on_press)
        .build(&ui.kit)
        .key(key)
}

/// The same, for something that removes or discards.
pub fn danger_action(
    ui: &Ui,
    key: &str,
    name: &str,
    disabled: bool,
    on_press: impl Fn(&mut AppState) + 'static,
) -> El {
    Button::new(name)
        .variant(ButtonVariant::Danger)
        .disabled(disabled)
        .on_press(on_press)
        .build(&ui.kit)
        .key(key)
}
