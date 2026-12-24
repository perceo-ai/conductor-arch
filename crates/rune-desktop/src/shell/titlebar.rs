//! The window's title bar row: Back, Forward and the sidebar's toggle.
//!
//! While the sidebar is docked they sit at the end of its top row, level
//! with the macOS window buttons, and the main pane has no bar of its own:
//! a screen starts at the top of the pane. With the sidebar folded there is
//! no such row, so a toolbar across the main pane carries them instead,
//! clear of the window buttons. Windows and Linux keep that toolbar either
//! way: it is where their drawn window buttons go.

use rune::{El, col, el, row};
use rune_kit::shell::{Toolbar, toolbar_height};

use super::caption;
use crate::os::WindowControls;
use crate::screens;
use crate::state::AppState;
use crate::strings;
use crate::theme::space;
use crate::ui::{self, Ui, icons};
use crate::update::{Msg, send};

/// Where the row's buttons are drawn this frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Placement {
    /// The sidebar is docked: its top row has the buttons.
    pub in_sidebar: bool,
    /// A toolbar runs across the top of the main pane.
    pub toolbar: bool,
}

impl Placement {
    #[must_use]
    pub fn of(app: &AppState) -> Self {
        let in_sidebar = app.shell.sidebar.is_open();
        let drawn = app.os.platform.window_controls() == WindowControls::Drawn;
        Self {
            in_sidebar,
            toolbar: drawn || !in_sidebar,
        }
    }
}

/// Back, Forward and the sidebar's toggle, in that order.
fn buttons(app: &AppState, ui: &Ui) -> [El; 3] {
    let back = ui::icon_button(&icons::ARROW_LEFT, strings::shell::BACK)
        .disabled(!app.nav.can_go_back())
        .on_press(send(Msg::Back))
        .build(&ui.kit)
        .key("nav-back");
    let forward = ui::icon_button(&icons::ARROW_RIGHT, strings::shell::FORWARD)
        .disabled(!app.nav.can_go_forward())
        .on_press(send(Msg::Forward))
        .build(&ui.kit)
        .key("nav-forward");
    let open = app.shell.sidebar.is_open();
    let name = if open {
        strings::shell::HIDE_SIDEBAR
    } else {
        strings::shell::SHOW_SIDEBAR
    };
    let toggle = ui::icon_button(&icons::PANEL_LEFT, name)
        .on_press(send(Msg::ToggleSidebar))
        .build(&ui.kit)
        .expanded(open)
        .key("sidebar-toggle");
    [back, forward, toggle]
}

/// The sidebar under its title bar row. `inset` is the room the macOS
/// window buttons take at the window's leading edge, zero where there are
/// none.
pub fn sidebar(app: &AppState, ui: &Ui, placement: Placement, inset: f32, content: El) -> El {
    let clear = if inset > 0.0 {
        inset + space::MD
    } else {
        space::RAIL
    };
    let band = row()
        .w_full()
        // As tall as the toolbar, so the two line up when both show and the
        // window buttons sit level with either.
        .h(toolbar_height(&ui.kit))
        .pl(clear)
        .pr(space::RAIL)
        .gap(space::HAIR)
        .items_center()
        .child(el().grow(1.0).a11y_hidden());
    // A folded sidebar is still built, out of sight: its buttons are then
    // the toolbar's.
    let band = if placement.in_sidebar {
        band.children(buttons(app, ui))
    } else {
        band
    };
    col()
        .w_full()
        .h_full()
        .min_h(0.0)
        .child(band.window_drag().key("sidebar-titlebar"))
        .child(content.grow(1.0).min_h(0.0))
}

/// The toolbar across the main pane, when there is one.
pub fn toolbar(app: &AppState, ui: &Ui, placement: Placement, maximized: bool) -> Option<Toolbar> {
    if !placement.toolbar {
        return None;
    }
    let toolbar = Toolbar::new().title(screens::title(app));
    let toolbar = if placement.in_sidebar {
        toolbar
    } else {
        // The toggle first, nearest the window buttons, where it was
        // before the sidebar folded away from under it.
        let [back, forward, toggle] = buttons(app, ui);
        toolbar.leading(row().gap(space::HAIR).children([toggle, back, forward]))
    };
    Some(match app.os.platform.window_controls() {
        WindowControls::Native => toolbar,
        WindowControls::Drawn => toolbar.trailing(caption::buttons(ui, maximized)),
    })
}
