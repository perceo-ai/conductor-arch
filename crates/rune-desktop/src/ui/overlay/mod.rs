//! Everything that draws above the page: menus, selects, dialogs, toasts and
//! peek cards. One [`Overlays`] value in the app state owns what is open, so
//! Escape closes only the top overlay and focus goes back to what opened it.
//!
//! Views never open an overlay by editing state. They send a [`Msg`] through
//! [`update`], or use a component in `ui` that does.

mod host;
mod stack;

use std::rc::Rc;

use rune::Tx;

use super::copied::Copied;
use super::menu::ContextMenu;
use super::peek::Peek;
use super::prompt::Prompt;
use super::toast::{Toast, Toasts};
use crate::state::AppState;

pub use host::{host, in_one_motion};
pub use stack::{CONTEXT_MENU_KEY, Layer, PROMPT_KEY, Stack};

/// Something a menu item, toast button or dialog does when chosen.
pub type Action = Rc<dyn Fn(&mut AppState)>;

/// Wrap a closure as an [`Action`].
pub fn action(run: impl Fn(&mut AppState) + 'static) -> Action {
    Rc::new(run)
}

/// What is showing above the page.
#[derive(Default)]
pub struct Overlays {
    pub stack: Stack,
    pub toasts: Toasts,
    pub peek: Peek,
    /// The row the pointer holds down, for `ui::split_row`.
    pub(super) held_row: Option<String>,
    /// The copy button that is showing its check mark.
    pub copied: Copied,
}

impl Overlays {
    /// Whether the overlay drawn under `key` is open.
    #[must_use]
    pub fn is_open(&self, key: &str) -> bool {
        self.stack.is_open(key)
    }
}

/// A change to what is open.
pub enum Msg {
    /// Open the popup under this key, or close it if it is open.
    TogglePopup(String),
    /// Open the dialog a view draws under this key.
    OpenDialog(String),
    /// Close the overlay under this key and anything opened above it.
    Close(String),
    /// Close only the top overlay: what Escape does.
    DismissTop,
    /// Show a menu at a point.
    OpenContextMenu(ContextMenu),
    /// Show the submenu of this item of the open context menu, or none.
    Submenu(Option<String>),
    /// Ask the person to confirm something, or to type a value.
    Ask(Box<Prompt>),
    /// The person accepted the open prompt.
    ConfirmPrompt,
    /// Show a toast.
    Toast(Toast),
    /// Close one toast.
    DismissToast(u64),
}

pub fn update(app: &mut AppState, msg: Msg) {
    let overlays = &mut app.overlays;
    match msg {
        Msg::TogglePopup(key) => overlays.stack.toggle_popup(&key),
        Msg::OpenDialog(key) => overlays.stack.open(Layer::Dialog(key)),
        Msg::Close(key) => {
            overlays.stack.close(&key);
        }
        Msg::DismissTop => {
            overlays.stack.dismiss_top();
        }
        Msg::OpenContextMenu(menu) => {
            if !menu.is_empty() {
                overlays.stack.open(Layer::ContextMenu(menu));
            }
        }
        Msg::Submenu(item) => {
            if let Some(menu) = overlays.stack.context_menu_mut() {
                menu.show_submenu(item);
            }
        }
        Msg::Ask(prompt) => overlays.stack.open(Layer::Prompt(prompt)),
        Msg::ConfirmPrompt => confirm_prompt(app),
        Msg::Toast(toast) => overlays.toasts.show(toast),
        Msg::DismissToast(id) => overlays.toasts.dismiss(id),
    }
}

/// Close the prompt, then run what it was asking about. A prompt that still
/// needs a value stays open.
fn confirm_prompt(app: &mut AppState) {
    let Some(prompt) = app.overlays.stack.prompt() else {
        return;
    };
    let Some(answer) = prompt.answer() else {
        return;
    };
    let on_confirm = prompt.on_confirm();
    app.overlays.stack.close(PROMPT_KEY);
    on_confirm(app, answer);
}

/// Ask the person to confirm something, or to type a value.
pub fn ask(app: &mut AppState, prompt: Prompt) {
    update(app, Msg::Ask(Box::new(prompt)));
}

/// Show a toast.
pub fn toast(app: &mut AppState, toast: Toast) {
    update(app, Msg::Toast(toast));
}

/// A handler that closes the overlay under `key`.
pub fn close(key: impl Into<String>) -> impl Fn(&mut AppState) + 'static {
    let key = key.into();
    move |app| update(app, Msg::Close(key.clone()))
}

/// A handler that opens or closes the popup under `key`.
pub fn toggle(key: impl Into<String>) -> impl Fn(&mut AppState) + 'static {
    let key = key.into();
    move |app| update(app, Msg::TogglePopup(key.clone()))
}

/// The app's frame hook: runs the timers behind toasts and peek cards.
/// Returns whether anything a person can see changed.
pub fn poll(app: &mut AppState, clock: f64, tx: &mut Tx) -> bool {
    let toasts = app.overlays.toasts.poll(clock, tx);
    let peek = app.overlays.peek.poll(clock);
    let copied = app.overlays.copied.poll(clock);
    toasts || peek || copied
}

#[cfg(test)]
mod tests;
