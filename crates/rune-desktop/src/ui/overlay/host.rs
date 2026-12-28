//! Draws the overlays the app owns outright: the context menu, the prompt
//! and the toasts. Menus, selects and dialogs that belong to a view are
//! drawn by that view; they only keep their open state here.

use rune::{El, Transition};

use super::Layer;
use crate::state::AppState;
use crate::theme::motion::{Easing, Motion};
use crate::ui::{Ui, menu, prompt, toast};

/// Give everything that opens over the page the same timing. The kit has
/// its own for each kind, and dialogs took twice as long as menus.
#[must_use]
pub fn in_one_motion(layers: Vec<El>, motion: Motion) -> Vec<El> {
    let timing = motion.tween(motion.fast, Easing::Enter);
    layers
        .into_iter()
        .map(|layer| {
            if motion.fast > 0.0 {
                layer.transition_motion(timing, timing)
            } else {
                // Whole, or what is inside it still fades in by itself.
                layer.mount_whole().transition(Transition::none())
            }
        })
        .collect()
}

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
