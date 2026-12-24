//! The window rows of the parity checklist (`docs/rune/WP-30-CHECKLIST.md`,
//! 1.2.01 to 1.2.04) that `tests.rs` does not already prove: the window's
//! sizes, where it can be dragged from, and that it keeps working while it
//! is not the window in front.

use archductor_core::archcar::protocol::ArchcarEvent;
use rune::TitlebarAction;

use super::Platform;
use crate::settings::PrefsStore;
use crate::state::Route;
use crate::strings;
use crate::testing::{Harness, fixtures};
use crate::theme::{radius, size};
use crate::ui::overlay;
use crate::ui::toast::Toast;
use crate::update::{Msg, flush_prefs, save_prefs};

/// Press the primary button at a point and say what the window frame made
/// of it. Linux starts a drag on the first move, the others on the press.
fn press_in_frame(app: &mut Harness, x: f32, y: f32) -> Option<TitlebarAction> {
    let runtime = app.runtime();
    runtime.pointer_move(x, y);
    runtime.pointer_down(x, y);
    let action = runtime.take_titlebar_action().or_else(|| {
        runtime.pointer_move(x + size::ICON, y);
        runtime.take_titlebar_action()
    });
    runtime.pointer_up(x, y);
    app.settle();
    action
}

#[test]
fn the_window_opens_at_the_size_the_old_app_did_and_holds_together_at_its_smallest() {
    assert_eq!(size::WINDOW_DEFAULT, (1280.0, 800.0));
    assert_eq!(size::WINDOW_MIN, (900.0, 600.0));

    let (width, height) = size::WINDOW_MIN;
    let mut app = Harness::new();
    app.change(|state| state.os.platform = Platform::Linux);
    app.resize(width, height);
    app.settle();
    for key in [
        "nav-back",
        "nav-forward",
        "window-minimize",
        "window-maximize",
        "window-close",
    ] {
        let [left, top, wide, tall] = app.rect(key).unwrap_or_else(|| panic!("no {key}"));
        assert!(
            left >= 0.0 && top >= 0.0 && left + wide <= width && top + tall <= height,
            "{key} is outside the smallest window: {left} {top} {wide} {tall}"
        );
    }
    app.assert_accessible();
}

#[test]
fn the_main_pane_is_a_plain_rectangle_that_fills_what_the_sidebar_leaves() {
    let (width, height) = size::WINDOW_DEFAULT;
    let mut app = Harness::new();
    // macOS draws no buttons of ours in the pane's top corner.
    app.change(|state| state.os.platform = Platform::MacOs);
    app.settle();
    let sidebar = app.state().shell.sidebar.width();
    let near = |a: f32, b: f32| (a - b).abs() < 0.5;

    let [left, top, wide, tall] = app.rect("main-pane").expect("the main pane");
    assert!(
        near(left, sidebar) && near(top, 0.0),
        "it starts at the sidebar and the top of the window: {left} {top}"
    );
    assert!(
        near(left + wide, width) && near(top + tall, height),
        "and runs to the window's far edges: {wide} {tall}"
    );

    // Its corners are square: the outermost pixel of one is the pane's own
    // colour, as it is a corner's radius further in. A rounded card leaves
    // the window's background showing there.
    let corner = app.pixel(width - 1.0, 1.0);
    let inside = app.pixel(width - radius::LG, radius::LG);
    assert_eq!(corner, inside, "the top corner is not rounded off");

    // Folding the sidebar gives the pane the whole window.
    app.dispatch(Msg::ToggleSidebar);
    app.advance(1.0);
    let [left, top, wide, tall] = app.rect("main-pane").expect("the main pane");
    assert!(
        near(left, 0.0) && near(top, 0.0) && near(wide, width) && near(tall, height),
        "edge to edge: {left} {top} {wide} {tall}"
    );
    assert!(app.snapshot("main-pane-flat").exists());
}

#[test]
fn the_title_bar_row_drags_the_window_and_its_buttons_do_not() {
    let mut app = Harness::new();
    app.dispatch(Msg::Navigate(Route::History));
    let [left, top, _, height] = app.rect("nav-back").expect("the back button");
    let band = top + height / 2.0;

    // The bare row, just before the buttons.
    let bare = left - size::ICON_LARGE;
    assert_eq!(
        press_in_frame(&mut app, bare, band),
        Some(TitlebarAction::Drag),
        "the bare row moves the window"
    );
    assert_eq!(
        app.state().nav.current(),
        &Route::History,
        "and does nothing else"
    );

    // A button in the same row is a button.
    let (x, y) = app.center("nav-back");
    assert_eq!(
        press_in_frame(&mut app, x, y),
        None,
        "a button is not a handle"
    );
    assert_ne!(app.state().nav.current(), &Route::History, "Back went back");

    // With the sidebar folded the toolbar is the handle, as before.
    app.dispatch(Msg::ToggleSidebar);
    app.advance(1.0);
    let [left, top, width, height] = app.rect("nav-forward").expect("the forward button");
    assert_eq!(
        press_in_frame(
            &mut app,
            left + width + size::ICON_LARGE,
            top + height / 2.0
        ),
        Some(TitlebarAction::Drag),
        "the bare toolbar moves the window"
    );
}

#[test]
fn the_workspace_bar_at_the_top_of_the_window_drags_it() {
    let mut app = Harness::builder()
        .route(Route::Workspace {
            name: fixtures::FIRST_WORKSPACE.to_owned(),
        })
        .start();
    app.change(|state| state.os.platform = Platform::MacOs);
    app.settle();
    let id = app
        .state()
        .inventory
        .workspace(fixtures::FIRST_WORKSPACE)
        .expect("the workspace")
        .id;
    let [left, top, width, height] = app
        .rect(&format!("pane-branch-{}", id.0))
        .expect("the branch in the pane's bar");
    assert_eq!(
        press_in_frame(
            &mut app,
            left + width + size::ICON_LARGE,
            top + height / 2.0
        ),
        Some(TitlebarAction::Drag),
        "the bare bar moves the window"
    );
}

#[test]
fn a_window_that_is_not_in_front_keeps_up_with_the_daemon() {
    let mut app = Harness::new();
    app.set_window_focused(false);
    let reads = |app: &Harness| app.daemon.requests().len();

    // Events are still acted on.
    let before = reads(&app);
    app.emit(ArchcarEvent::WorkspaceGitChanged {
        workspace: fixtures::FIRST_WORKSPACE.to_owned(),
    });
    assert!(reads(&app) > before, "an event re-reads the inventory");

    // And the clock still runs: a notice put up now still times out.
    app.change(|state| overlay::toast(state, Toast::info(strings::window::CLOSE)));
    assert_eq!(app.state().overlays.toasts.len(), 1);
    app.advance(60.0);
    assert_eq!(
        app.state().overlays.toasts.len(),
        0,
        "timers are not paused"
    );
}

/// What the app runs when it quits: see `on_quit` in `app::build`.
fn quit(app: &mut Harness) {
    app.change(flush_prefs);
}

#[test]
fn quitting_saves_what_this_device_remembers_and_asks_nothing_of_the_daemon() {
    let folder = std::env::temp_dir().join(format!("archductor-rune-quit-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    let path = folder.join("prefs.json");
    let mut app = Harness::builder()
        .prefs(PrefsStore::file_without_timer(path.clone()))
        .start();
    app.change(|state| {
        state.prefs.window.terminal_dock_open = false;
        save_prefs(state);
    });
    let asked = app.daemon.requests().len();

    quit(&mut app);

    assert!(
        !PrefsStore::file(path)
            .load()
            .prefs
            .window
            .terminal_dock_open,
        "the change is on disk"
    );
    // Archductor's background service outlives the window: quitting sends
    // it nothing, least of all a request to stop.
    assert_eq!(app.daemon.requests().len(), asked);
    let _ = std::fs::remove_dir_all(&folder);
}
