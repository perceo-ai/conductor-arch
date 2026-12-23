//! On/off controls: a switch for a setting that takes effect at once, and a
//! toggle button for a mode in a toolbar.

use rune::{El, Icon};
use rune_kit::{Button, ButtonVariant, IconButton, IconButtonVariant, Switch};

use super::Ui;
use crate::state::AppState;
use crate::theme::size;

/// A labelled switch. Keyed `key`; announced as a switch, on or off.
pub fn switch(
    ui: &Ui,
    key: &str,
    label: &str,
    on: bool,
    on_toggle: impl Fn(&mut AppState) + 'static,
) -> El {
    Switch::new(on)
        .key(key)
        .label(label)
        .on_toggle(on_toggle)
        .build(&ui.kit)
        // The kit draws the row as tall as its track; this gives the whole
        // row a target big enough to hit.
        .h(size::ICON_BUTTON)
}

/// A button that stays pressed while its mode is on.
pub fn toggle_button(
    ui: &Ui,
    label: &str,
    on: bool,
    on_press: impl Fn(&mut AppState) + 'static,
) -> El {
    Button::new(label)
        .variant(ButtonVariant::Ghost)
        .pressed(on)
        .on_press(on_press)
        .build(&ui.kit)
}

/// An icon-only button that stays pressed while its mode is on. `label` is
/// its name and tooltip.
pub fn icon_toggle(
    ui: &Ui,
    glyph: &'static Icon,
    label: &str,
    on: bool,
    on_press: impl Fn(&mut AppState) + 'static,
) -> El {
    IconButton::new(glyph)
        .variant(IconButtonVariant::GhostMuted)
        .label(label)
        .help(label)
        .pressed(on)
        .on_press(on_press)
        .build(&ui.kit)
}
