//! Buttons that copy something and then say so: the icon turns into a check
//! mark for a moment. A screen reader hears it too.

use rune::{El, Tx};
use rune_kit::{CopyButton, CopyButtonState, Kit};

use crate::state::AppState;
use crate::strings::copied as copy;

/// The button pressed last, while it still shows its check mark.
#[derive(Debug, Default)]
pub struct Copied {
    key: String,
    state: CopyButtonState,
}

impl Copied {
    /// Whether the button under `key` is showing its check mark.
    #[must_use]
    pub fn is(&self, key: &str) -> bool {
        self.state.is_copied() && self.key == key
    }

    /// Which button is showing its check mark, among those whose keys start
    /// with `prefix`.
    #[must_use]
    pub fn under(&self, prefix: &str) -> Option<&str> {
        (self.state.is_copied() && self.key.starts_with(prefix)).then_some(self.key.as_str())
    }

    /// The button under `key` was pressed and its text is on the clipboard.
    pub(super) fn mark(&mut self, key: &str, tx: &mut Tx) {
        key.clone_into(&mut self.key);
        self.state.trigger_tx(CopyButton::DEFAULT_DURATION, tx);
    }

    /// Put the icon back once its time is up. True when that changed
    /// something on screen.
    pub(super) fn poll(&mut self, clock: f64) -> bool {
        self.state.poll(clock)
    }
}

/// A quiet icon button under `key` that copies `text`. `label` says what is
/// copied, to a screen reader and in the tooltip.
#[must_use]
pub fn copy_button(copied: bool, kit: &Kit, key: &str, label: &str, text: String) -> El {
    let name = key.to_owned();
    CopyButton::new(text)
        .label(label)
        .help(label)
        .copied_label(copy::COPIED)
        .copied(copied)
        .on_copy(move |app: &mut AppState, tx: &mut Tx| app.overlays.copied.mark(&name, tx))
        .build(kit)
        .key(key.to_owned())
}
