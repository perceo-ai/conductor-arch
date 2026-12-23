//! The root view: builds the per-frame [`Ui`], asks the registry for the
//! current screen, and frames it.

use rune::{Cx, El, row};
use rune_kit::shell::{SplitView, Toolbar};

use super::sidebar;
use crate::screens;
use crate::state::AppState;
use crate::strings;
use crate::theme::{System, size, space};
use crate::ui::{self, Ui, icons};
use crate::update::{Msg, send, update};

pub fn view(app: &AppState, cx: &mut Cx<AppState>) -> El {
    let system = System {
        dark: cx.system_dark(),
        reduced_motion: cx.is_reduced_motion(),
    };
    let mut ui = Ui::new(app.appearance.theme(system));
    let main = screens::view(app, cx, &mut ui);
    let sidebar = sidebar::view(app, &ui);
    let frame = SplitView::new(main)
        .sidebar(
            &app.shell.sidebar,
            |state: &mut AppState| &mut state.shell.sidebar,
            sidebar,
        )
        .toolbar(toolbar(app, &ui))
        .titlebar_inset(cx.titlebar_inset())
        .frame_inset(size::FRAME_INSET)
        .toolbar_in_panel()
        .main_min_width(size::CONTENT_MIN)
        .reduced_motion(cx.is_reduced_motion())
        .build(&ui.kit);
    rune_kit::root(frame, ui.overlays).on_window_focus(came_back)
}

/// The window has focus again. Whatever the daemon announced while the person
/// was elsewhere may have been missed (a sleeping laptop drops the event
/// stream without closing it), so everything on show is read again.
fn came_back(state: &mut AppState, focused: bool, _: &mut rune::Tx) {
    if focused {
        update(state, Msg::Resync);
    }
}

fn toolbar(app: &AppState, ui: &Ui) -> Toolbar {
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
    Toolbar::new()
        .leading(row().gap(space::HAIR).child(back).child(forward))
        .title(screens::title(app))
}
