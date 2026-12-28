//! Questions for the person: "are you sure?" and "what should it be
//! called?". One prompt at a time, drawn by the overlay host as an alert
//! dialog. Open one with `overlay::ask`.

use std::rc::Rc;

use rune::{El, Key, KeyEvent, TextEdit, Tx};
use rune_kit::{Button, ButtonVariant, Field, TextInput};

use super::dialog::{body, footer};
use super::overlay::{self, Msg, PROMPT_KEY};
use super::{Ui, label};
use crate::state::AppState;
use crate::strings::dialog as copy;
use crate::theme::{size, typography};

/// How a prompt's confirm button reads.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum PromptTone {
    #[default]
    Normal,
    /// Confirming removes or discards something.
    Destructive,
}

/// The value a prompt asks for.
struct PromptInput {
    label: String,
    edit: TextEdit,
}

/// What runs when a prompt is confirmed: gets the trimmed value for a
/// prompt with an input, `None` for a plain confirmation.
type OnConfirm = Rc<dyn Fn(&mut AppState, Option<String>)>;

/// A question for the person: confirm something, or type a value. Open it
/// with [`overlay::Msg::Ask`]; the overlay host draws it.
pub struct Prompt {
    title: String,
    message: String,
    confirm_label: String,
    dismiss_label: Option<String>,
    tone: PromptTone,
    cautious: bool,
    input: Option<PromptInput>,
    opener: Option<String>,
    on_confirm: OnConfirm,
}

impl Prompt {
    /// Ask before doing something. `confirm_label` names the action
    /// ("Archive", "Delete"), not "OK".
    pub fn confirm(
        title: &str,
        message: &str,
        confirm_label: &str,
        run: impl Fn(&mut AppState) + 'static,
    ) -> Self {
        Self {
            title: title.to_owned(),
            message: message.to_owned(),
            confirm_label: confirm_label.to_owned(),
            dismiss_label: None,
            tone: PromptTone::Normal,
            cautious: false,
            input: None,
            opener: None,
            on_confirm: Rc::new(move |app, _| run(app)),
        }
    }

    /// Ask for one line of text. `run` gets the trimmed value, which is
    /// never empty.
    pub fn input(
        title: &str,
        field_label: &str,
        initial: &str,
        confirm_label: &str,
        run: impl Fn(&mut AppState, String) + 'static,
    ) -> Self {
        // The whole value starts selected, so typing replaces it.
        let mut edit = TextEdit::new(initial);
        edit.anchor = 0;
        edit.focus = edit.text.len();
        Self {
            title: title.to_owned(),
            message: String::new(),
            confirm_label: confirm_label.to_owned(),
            dismiss_label: None,
            tone: PromptTone::Normal,
            cautious: false,
            input: Some(PromptInput {
                label: field_label.to_owned(),
                edit,
            }),
            opener: None,
            on_confirm: Rc::new(move |app, value| {
                if let Some(value) = value {
                    run(app, value);
                }
            }),
        }
    }

    /// A sentence saying what will happen.
    #[must_use]
    pub fn message(mut self, message: &str) -> Self {
        message.clone_into(&mut self.message);
        self
    }

    /// What the button that backs out says, when "Cancel" would be
    /// misread: a prompt about cancelling something offers "Keep running".
    #[must_use]
    pub fn dismiss_label(mut self, label: &str) -> Self {
        self.dismiss_label = Some(label.to_owned());
        self
    }

    #[must_use]
    pub const fn destructive(mut self) -> Self {
        self.tone = PromptTone::Destructive;
        self
    }

    /// Start on the button that backs out, for something that can be undone
    /// but should not happen on a stray Return.
    #[must_use]
    pub const fn start_on_cancel(mut self) -> Self {
        self.cautious = true;
        self
    }

    /// The key of the element focus returns to when the prompt closes.
    #[must_use]
    pub fn opener(mut self, key: &str) -> Self {
        self.opener = Some(key.to_owned());
        self
    }

    /// What confirming would pass on: `Some(None)` for a plain confirmation,
    /// `Some(Some(value))` for a filled input, `None` while the input is
    /// blank and the prompt cannot be confirmed.
    #[must_use]
    pub fn answer(&self) -> Option<Option<String>> {
        match &self.input {
            None => Some(None),
            Some(input) => {
                let value = input.edit.text.trim();
                (!value.is_empty()).then(|| Some(value.to_owned()))
            }
        }
    }

    pub(super) fn on_confirm(&self) -> OnConfirm {
        Rc::clone(&self.on_confirm)
    }

    fn edit_mut(&mut self) -> Option<&mut TextEdit> {
        self.input.as_mut().map(|input| &mut input.edit)
    }
}

const CANCEL_KEY: &str = "prompt-cancel";

fn confirm(app: &mut AppState) {
    overlay::update(app, Msg::ConfirmPrompt);
}

/// Draw the open prompt into the overlay layer.
pub(super) fn draw_prompt(prompt: &Prompt, ui: &mut Ui) {
    let theme = ui.theme;
    let destructive = prompt.tone == PromptTone::Destructive;
    let cancel = Button::new(prompt.dismiss_label.as_deref().unwrap_or(copy::CANCEL))
        .variant(ButtonVariant::Ghost)
        .on_press(overlay::close(PROMPT_KEY))
        .build(&ui.kit)
        .key(CANCEL_KEY);
    let accept = Button::new(&prompt.confirm_label)
        .variant(if destructive {
            ButtonVariant::Danger
        } else {
            ButtonVariant::Contrast
        })
        .disabled(prompt.answer().is_none())
        .on_press(confirm)
        .build(&ui.kit)
        .key("prompt-confirm");
    // A plain confirmation starts on the button that does what was asked;
    // a destructive or cautious one starts on Cancel, so Return alone does
    // nothing.
    let (cancel, accept) = match (&prompt.input, destructive || prompt.cautious) {
        (Some(_), _) => (cancel, accept),
        (None, true) => (cancel.autofocus(), accept),
        (None, false) => (cancel, accept.autofocus()),
    };
    let dialog = rune_kit::Dialog::alert(PROMPT_KEY, &prompt.title)
        .open(true)
        .width(size::DIALOG)
        .fit()
        .close_button(false)
        // Return presses the button that has focus, wherever in the prompt
        // focus is, so the answer never depends on which element took the key.
        .on_key(|app: &mut AppState, event: &KeyEvent, tx: &mut Tx| {
            if event.key != Key::Enter {
                return false;
            }
            if tx.focused().is_some_and(|key| key.ends_with(CANCEL_KEY)) {
                overlay::update(app, Msg::Close(PROMPT_KEY.to_owned()));
            } else {
                confirm(app);
            }
            true
        })
        .on_close(overlay::close(PROMPT_KEY));
    let message = (!prompt.message.is_empty()).then(|| {
        label(&prompt.message, typography::BODY, theme.text.label)
            .wrap()
            .w_full()
            .key("prompt-message")
    });
    let field = prompt.input.as_ref().map(|input| {
        Field::new()
            .label(&input.label)
            .control(
                TextInput::new(&input.edit)
                    .label(&input.label)
                    .width(None)
                    .autofocus()
                    .on_edit_opt(|app: &mut AppState| {
                        app.overlays.stack.prompt_mut().and_then(Prompt::edit_mut)
                    })
                    .on_submit(|app: &mut AppState, _: &mut Tx| confirm(app))
                    .build(&ui.kit)
                    .key("prompt-input"),
            )
            .build(&ui.kit)
    });
    let content: Vec<El> = message.into_iter().chain(field).collect();
    let dialog = if content.is_empty() {
        dialog
    } else {
        dialog.child(body(content))
    };
    let dialog = match &prompt.opener {
        Some(opener) => dialog.focus_return(opener.clone()),
        None => dialog,
    };
    dialog
        .footer(footer(vec![cancel, accept]))
        .build(&ui.kit, &mut ui.overlays);
}
