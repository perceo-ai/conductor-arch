//! The root view: builds the per-frame [`Ui`], asks the registry for the
//! current screen, and frames it.

use rune::{Anim, Cx, El, Tx};
use rune_kit::shell::SplitView;

use super::{confirm, hints, palette, shortcuts, sidebar, titlebar};
use crate::os;
use crate::state::AppState;
use crate::strings;
use crate::theme::{System, size};
use crate::ui::{self, Ui};
use crate::{commands, screens};

pub fn view(app: &AppState, cx: &mut Cx<AppState>) -> El {
    let system = System {
        dark: cx.system_dark(),
        reduced_motion: cx.is_reduced_motion(),
    };
    // Return presses the button that has focus, as Space does. A text field,
    // the terminal and any handler that takes Return itself come first.
    cx.press_on_return();
    let mut ui = Ui::new(app.appearance.theme(system));
    let main = screens::view(app, cx, &mut ui);
    let placement = titlebar::Placement::of(app);
    let inset = cx.titlebar_inset();
    let sidebar = sidebar::view(app, &mut ui);
    let sidebar = titlebar::sidebar(app, &ui, placement, inset, sidebar);
    // The title bar row is ours (`titlebar`), so the kit draws neither its
    // own band in the sidebar nor its own toggle.
    let split = SplitView::new(main)
        .sidebar(
            &app.shell.sidebar,
            |state: &mut AppState| &mut state.shell.sidebar,
            sidebar,
        )
        .titlebar(false)
        .hide_sidebar_toggle()
        .titlebar_inset(inset)
        // The main pane is a plain rectangle that fills what the sidebar
        // leaves: no card, no gap around it, a hairline where it meets the
        // sidebar.
        .flat_main(true)
        .main_min_width(size::CONTENT_MIN)
        .grip_labels(strings::sidebar::RESIZE, strings::sidebar::RESIZE)
        .reduced_motion(cx.is_reduced_motion());
    let split = match titlebar::toolbar(app, &ui, placement, cx.is_maximized()) {
        Some(toolbar) => split.toolbar(toolbar).toolbar_in_panel(),
        None => split,
    };
    let frame = split.build(&ui.kit);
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
    let overlays = ui::overlay::in_one_motion(ui.overlays, ui.theme.motion);
    // A hover lands and leaves at once, so sweeping over a list leaves no
    // trail of fading rows. The overlays take it from the frame.
    let frame = frame.hover_motion_within(Anim::INSTANT, Anim::INSTANT);
    commands::attach(rune_kit::root(frame, overlays)).on_window_focus(
        |app: &mut AppState, focused: bool, _: &mut Tx| os::window::focus_changed(app, focused),
    )
}
