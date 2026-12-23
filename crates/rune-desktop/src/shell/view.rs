//! The root view: builds the per-frame [`Ui`], asks the registry for the
//! current screen, and frames it.

use rune::{Cx, El, Tx, row};
use rune_kit::shell::{SidebarToggle, SplitView, Toolbar};

use super::{caption, confirm, hints, palette, shortcuts, sidebar};
use crate::os::{self, WindowControls};
use crate::state::AppState;
use crate::strings;
use crate::theme::{System, size, space};
use crate::ui::{self, Ui, icons};
use crate::update::{Msg, send};
use crate::{commands, screens};

pub fn view(app: &AppState, cx: &mut Cx<AppState>) -> El {
    let system = System {
        dark: cx.system_dark(),
        reduced_motion: cx.is_reduced_motion(),
    };
    let mut ui = Ui::new(app.appearance.theme(system));
    let main = screens::view(app, cx, &mut ui);
    let sidebar = sidebar::view(app, &mut ui);
    let frame = SplitView::new(main)
        .sidebar(
            &app.shell.sidebar,
            |state: &mut AppState| &mut state.shell.sidebar,
            sidebar,
        )
        .toolbar(toolbar(app, &ui, cx.is_maximized()))
        .titlebar_inset(cx.titlebar_inset())
        // The main pane is a plain rectangle that fills what the sidebar
        // leaves: no card, no gap around it, a hairline where it meets the
        // sidebar.
        .flat_main(true)
        .toolbar_in_panel()
        .main_min_width(size::CONTENT_MIN)
        .sidebar_toggle(
            SidebarToggle::new().labels(strings::shell::SHOW_SIDEBAR, strings::shell::HIDE_SIDEBAR),
        )
        .grip_labels(strings::sidebar::RESIZE, strings::sidebar::RESIZE)
        .reduced_motion(cx.is_reduced_motion())
        .build(&ui.kit);
    // Dialogs a feature opens from more than one screen.
    screens::settings::machines::overlays(app, &mut ui);
    crate::screens::dialogs::view(app, &mut ui);
    screens::archductor::dialogs(app, &mut ui);
    screens::host_setup::gate(app, &mut ui);
    hints::view(app, &mut ui);
    palette::view(app, &mut ui);
    shortcuts::view(app, &mut ui);
    confirm::view(app, &mut ui);
    // The one place menus, dialogs and toasts are drawn. Exactly one call:
    // none and they never appear, two and each is drawn twice.
    ui::overlay::host(app, &mut ui);
    commands::attach(rune_kit::root(frame, ui.overlays)).on_window_focus(
        |app: &mut AppState, focused: bool, _: &mut Tx| os::window::focus_changed(app, focused),
    )
}

fn toolbar(app: &AppState, ui: &Ui, maximized: bool) -> Toolbar {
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
    let toolbar = Toolbar::new()
        .leading(row().gap(space::HAIR).child(back).child(forward))
        .title(screens::title(app));
    match app.os.platform.window_controls() {
        WindowControls::Native => toolbar,
        WindowControls::Drawn => toolbar.trailing(caption::buttons(ui, maximized)),
    }
}
