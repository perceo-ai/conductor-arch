//! The window's minimize, maximize and close buttons, where the app draws
//! them: Windows and Linux. macOS keeps its traffic lights.
//!
//! They sit at the end of the toolbar, which is the window's title bar. Each
//! is a real button with a name, a tooltip and keyboard focus. The middle
//! one is named for what it will do: "Maximize", or "Restore" once the
//! window is maximized.

use rune::{El, Icon, Tx, row};
use rune_kit::IconButtonVariant;

use crate::os::window::{self, Control};
use crate::state::AppState;
use crate::strings::window as copy;
use crate::theme::space;
use crate::ui::{self, Ui, icons};

pub fn buttons(ui: &Ui, maximized: bool) -> El {
    let (maximize_icon, maximize_label) = if maximized {
        (&icons::RESTORE, copy::RESTORE)
    } else {
        (&icons::SQUARE, copy::MAXIMIZE)
    };
    row()
        .gap(space::HAIR)
        .role("group")
        .label(copy::CONTROLS)
        .key("window-controls")
        .child(button(ui, &icons::MINUS, copy::MINIMIZE, Control::Minimize))
        .child(button(
            ui,
            maximize_icon,
            maximize_label,
            Control::ToggleMaximize,
        ))
        .child(button(ui, &icons::X, copy::CLOSE, Control::Close))
}

fn button(ui: &Ui, icon: &'static Icon, label: &str, control: Control) -> El {
    let (key, variant) = match control {
        Control::Minimize => ("window-minimize", IconButtonVariant::GhostMuted),
        Control::ToggleMaximize => ("window-maximize", IconButtonVariant::GhostMuted),
        // Close turns red under the pointer, as it does on both platforms.
        Control::Close => ("window-close", IconButtonVariant::GhostDanger),
    };
    ui::icon_button(icon, label)
        .variant(variant)
        .on_press(move |app: &mut AppState, tx: &mut Tx| window::control(app, tx, control))
        .build(&ui.kit)
        .key(key)
}
