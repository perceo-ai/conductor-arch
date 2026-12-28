//! Shared components. Anything two screens draw lives here, built from theme
//! tokens, with its role, label, focus and key already set.
//!
//! Views receive a [`Ui`] and pass it down. It carries the resolved theme, the
//! rune-kit `Kit` drawn in that theme, and the overlay layer.

mod agent_model;
pub mod ansi;
pub mod archive;
mod async_action;
mod copied;
pub mod dialog;
pub mod diff;
mod diff_stat;
mod empty_state;
#[cfg(test)]
mod feel_tests;
mod file_icons;
mod git_glyph;
pub mod icons;
pub mod menu;
pub mod overlay;
mod page_header;
mod peek;
pub mod prompt;
mod resize;
mod scroll;
mod segmented;
mod select;
pub mod split_row;
mod stage;
mod status_pill;
mod syntax;
mod text;
mod time;
pub mod toast;
mod toggle;
pub mod workspace_menu;

use rune::El;
use rune_kit::{IconButton, IconButtonVariant, Kit};

use crate::theme::{Theme, typography};

pub use agent_model::{AgentModelSelect, choice_id as agent_model_choice_id};
pub use async_action::{AsyncAction, AsyncRow};
pub use copied::{Copied, copy_button};
pub use diff_stat::diff_stat;
pub use empty_state::{EmptyState, empty_state};
pub use file_icons::{file_icon, folder_icon};
pub use git_glyph::{git_glyph, git_paint};
pub use page_header::PageHeader;
pub use peek::{Peek, PeekCard};
pub use resize::Split;
pub use scroll::ScrollFaded;
pub use segmented::Segments;
pub use select::{Select, SelectLook};
pub use stage::{
    stage_color, stage_dot, working_spinner, working_spinner_in, working_spinner_sized,
};
pub use status_pill::{StatusTone, status_pill, status_pill_with};
pub use syntax::{syntax_theme, syntax_theme_in};
pub use text::{label, line, path, path_cut};
pub use time::{Here, ago, moment, now, timestamp, utc_offset};
pub use toggle::{icon_toggle, switch, toggle_button};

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

/// How a row or a tab we draw ourselves answers the pointer: a fill while it
/// is pointed at and a stronger one while it is held down. Goes on the
/// element that has the press handler.
#[must_use]
pub fn pressable(theme: &Theme, element: El) -> El {
    element
        .hover_fill(theme.overlay.hover.into())
        .press_fill(theme.overlay.selected.into())
}

/// An icon-only button for an action that removes or discards something.
/// Same rules as [`icon_button`].
#[must_use]
pub fn danger_icon_button(icon: &'static rune::Icon, label: &str) -> IconButton {
    IconButton::new(icon)
        .variant(IconButtonVariant::GhostDanger)
        .label(label)
        .help(label)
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
