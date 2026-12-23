//! Draws the overlays the app owns outright: the context menu, the prompt
//! and the toasts. Menus, selects and dialogs that belong to a view are
//! drawn by that view; they only keep their open state here.

use super::Layer;
use crate::state::AppState;
use crate::ui::{Ui, menu, prompt, toast};

/// Called by the shell once per frame, after the page is drawn, so these
/// sit above anything a screen put in the overlay layer.
pub fn host(app: &AppState, ui: &mut Ui) {
    for layer in app.overlays.stack.layers() {
        match layer {
            Layer::ContextMenu(context) => menu::draw_context(context, ui),
            Layer::Prompt(asked) => prompt::draw_prompt(asked, ui),
            Layer::Popup(_) | Layer::Dialog(_) => {}
        }
    }
    toast::draw(&app.overlays.toasts, ui);
}
