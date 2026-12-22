//! Shared components. Anything two screens draw lives here, built from theme
//! tokens, with its role, label, focus and key already set.
//!
//! Views receive a [`Ui`] and pass it down. It carries the resolved theme, the
//! rune-kit `Kit` drawn in that theme, and the overlay layer.

pub mod diff;
mod empty_state;
mod git_glyph;
pub mod icons;
mod text;

use rune::El;
use rune_kit::{IconButton, IconButtonVariant, Kit};

use crate::theme::{Theme, typography};

pub use empty_state::empty_state;
pub use git_glyph::git_glyph;
pub use text::label;

/// What a view needs to draw: built once per frame by the shell.
pub struct Ui {
    /// Design tokens for the current mode, accent and density.
    pub theme: Theme,
    /// rune-kit components (`Button`, `TextInput`, `Menu`...) in this theme.
    /// Finish kit builders with `.build(&ui.kit)`.
    pub kit: Kit,
    /// Popovers, menus and dialogs. Kit overlays end with
    /// `.build(&ui.kit, &mut ui.overlays)`; the shell stacks them above
    /// every screen.
    pub overlays: Vec<El>,
}

impl Ui {
    /// Also puts the theme's font sizes in force, so every text style drawn
    /// this frame follows them.
    #[must_use]
    pub fn new(theme: Theme) -> Self {
        typography::activate(theme.type_scale);
        Self {
            kit: theme.kit(),
            theme,
            overlays: Vec::new(),
        }
    }
}

/// A quiet icon-only button. `label` is what a screen reader says and what
/// the tooltip shows; an icon alone is never enough.
///
/// Returns the kit builder so the caller adds the handler and the key:
/// `ui::icon_button(&icons::PLUS, label).on_press(..).build(&ui.kit).key("add")`.
#[must_use]
pub fn icon_button(icon: &'static rune::Icon, label: &str) -> IconButton {
    IconButton::new(icon)
        .variant(IconButtonVariant::GhostMuted)
        .label(label)
        .help(label)
}
