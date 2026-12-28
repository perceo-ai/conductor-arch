//! What is open above the page, in order. One stack for the whole window, so
//! "close the top one" and "give focus back" each have a single owner.

use crate::ui::menu::ContextMenu;
use crate::ui::prompt::Prompt;

/// The key of the one context menu the host draws.
pub const CONTEXT_MENU_KEY: &str = "context-menu";
/// The key of the one confirm or prompt dialog the host draws.
pub const PROMPT_KEY: &str = "prompt";

/// One open overlay.
pub enum Layer {
    /// A menu, select or popover drawn by the view that owns it. It has no
    /// children of its own: opening anything else closes it.
    Popup(String),
    /// A dialog drawn by the view that owns it. Popups and further dialogs
    /// may open above it.
    Dialog(String),
    /// A menu at a point or under an element, drawn by the host.
    ContextMenu(ContextMenu),
    /// A confirm or prompt dialog, drawn by the host.
    Prompt(Box<Prompt>),
}

impl Layer {
    /// The key the overlay is drawn and found under.
    #[must_use]
    pub fn key(&self) -> &str {
        match self {
            Self::Popup(key) | Self::Dialog(key) => key,
            Self::ContextMenu(_) => CONTEXT_MENU_KEY,
            Self::Prompt(_) => PROMPT_KEY,
        }
    }

    /// Whether other overlays may open above this one and leave it open.
    const fn hosts_children(&self) -> bool {
        matches!(self, Self::Dialog(_) | Self::Prompt(_))
    }
}

/// The open overlays, bottom to top.
#[derive(Default)]
pub struct Stack {
    layers: Vec<Layer>,
}

impl Stack {
    #[must_use]
    pub fn is_open(&self, key: &str) -> bool {
        self.layers.iter().any(|layer| layer.key() == key)
    }

    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.layers.is_empty()
    }

    /// The open overlays, bottom to top.
    #[must_use]
    pub fn layers(&self) -> &[Layer] {
        &self.layers
    }

    /// The overlay that Escape and an outside press act on.
    #[must_use]
    pub fn top(&self) -> Option<&Layer> {
        self.layers.last()
    }

    /// The keys of the open overlays, bottom to top.
    #[must_use]
    pub fn keys(&self) -> Vec<&str> {
        self.layers.iter().map(Layer::key).collect()
    }

    #[must_use]
    pub fn context_menu(&self) -> Option<&ContextMenu> {
        self.layers.iter().find_map(|layer| match layer {
            Layer::ContextMenu(menu) => Some(menu),
            _ => None,
        })
    }

    pub fn context_menu_mut(&mut self) -> Option<&mut ContextMenu> {
        self.layers.iter_mut().find_map(|layer| match layer {
            Layer::ContextMenu(menu) => Some(menu),
            _ => None,
        })
    }

    #[must_use]
    pub fn prompt(&self) -> Option<&Prompt> {
        self.layers.iter().find_map(|layer| match layer {
            Layer::Prompt(prompt) => Some(&**prompt),
            _ => None,
        })
    }

    pub fn prompt_mut(&mut self) -> Option<&mut Prompt> {
        self.layers.iter_mut().find_map(|layer| match layer {
            Layer::Prompt(prompt) => Some(&mut **prompt),
            _ => None,
        })
    }

    /// Put `layer` on top. An overlay already open under the same key is
    /// replaced, along with everything above it; popups on top are closed
    /// first, because a popup cannot host another overlay.
    pub fn open(&mut self, layer: Layer) {
        self.close(layer.key());
        while self.layers.last().is_some_and(|top| !top.hosts_children()) {
            self.layers.pop();
        }
        self.layers.push(layer);
    }

    /// Close the overlay under `key` and everything that opened above it.
    /// Returns whether anything was open under that key.
    pub fn close(&mut self, key: &str) -> bool {
        let Some(index) = self.layers.iter().position(|layer| layer.key() == key) else {
            return false;
        };
        self.layers.truncate(index);
        true
    }

    /// Open the popup under `key`, or close it if it is open.
    pub fn toggle_popup(&mut self, key: &str) {
        if !self.close(key) {
            self.open(Layer::Popup(key.to_owned()));
        }
    }

    /// Close only the top overlay. Returns it, so the caller can act on what
    /// closed.
    pub fn dismiss_top(&mut self) -> Option<Layer> {
        self.layers.pop()
    }
}

#[cfg(test)]
mod tests {
    use super::{Layer, Stack};

    fn popup(key: &str) -> Layer {
        Layer::Popup(key.to_owned())
    }

    fn dialog(key: &str) -> Layer {
        Layer::Dialog(key.to_owned())
    }

    #[test]
    fn a_popup_replaces_the_popup_beside_it() {
        let mut stack = Stack::default();
        stack.open(popup("model"));
        stack.open(popup("layout"));
        assert_eq!(stack.keys(), ["layout"]);
    }

    #[test]
    fn a_popup_opens_above_a_dialog_and_closes_alone() {
        let mut stack = Stack::default();
        stack.open(dialog("new-workspace"));
        stack.open(popup("base-branch"));
        assert_eq!(stack.keys(), ["new-workspace", "base-branch"]);
        assert_eq!(
            stack.dismiss_top().as_ref().map(Layer::key),
            Some("base-branch")
        );
        assert_eq!(stack.keys(), ["new-workspace"]);
    }

    #[test]
    fn closing_a_dialog_closes_what_opened_above_it() {
        let mut stack = Stack::default();
        stack.open(dialog("new-workspace"));
        stack.open(dialog("discard"));
        stack.open(popup("reason"));
        assert!(stack.close("new-workspace"));
        assert!(stack.is_empty());
    }

    #[test]
    fn a_dialog_opening_over_a_popup_closes_the_popup() {
        let mut stack = Stack::default();
        stack.open(popup("row-menu"));
        stack.open(dialog("rename"));
        assert_eq!(stack.keys(), ["rename"]);
    }

    #[test]
    fn toggling_a_popup_opens_then_closes_it() {
        let mut stack = Stack::default();
        stack.toggle_popup("model");
        assert!(stack.is_open("model"));
        stack.toggle_popup("model");
        assert!(!stack.is_open("model"));
        assert!(!stack.close("model"), "closing a closed overlay is a no-op");
    }

    #[test]
    fn reopening_an_open_overlay_does_not_duplicate_it() {
        let mut stack = Stack::default();
        stack.open(dialog("settings"));
        stack.open(dialog("settings"));
        assert_eq!(stack.keys(), ["settings"]);
    }
}
