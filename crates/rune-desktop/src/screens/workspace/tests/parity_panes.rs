//! Parity with the Electron app for pages, panes and the pane's top bar
//! (`docs/rune/PARITY.md` Part 1 §1.3): each behaviour the other test files
//! here do not already drive. The checklist that maps every behaviour to its
//! test is `docs/rune/checklist/wp-30b/panes.md`.

use archductor_core::archcar::protocol::ArchcarRequest;
use rune::{Key, Mods};

use super::{LOGS, PAYMENTS, POLISH, daemon, panes, route, showing, split, workspace};
use crate::commands::{self, CommandId};
use crate::daemon::DaemonId;
use crate::domain::{ChatId, WorkspaceId};
use crate::os::open::{self, PathKind};
use crate::screens::workspace::{Msg, chats, update};
use crate::settings::SplitDirection;
use crate::state::{Connection, Route};
use crate::strings::workbench as bench_copy;
use crate::strings::workspace as copy;
use crate::testing::{Harness, fixtures};
use crate::update::Msg as ShellMsg;

/// The key of each page's screen, to tell which one is drawn.
const SCREENS: [&str; 9] = [
    "dashboard",
    "attention",
    "history",
    "achievements",
    "usage",
    "schedules",
    "settings",
    "archductor",
    "workspace-panes",
];

/// The pull request of `daemon-logs` in the fixtures.
const LOGS_PULL_REQUEST: &str = "https://example.invalid/pull/311";

const COMMAND: Mods = Mods {
    cmd: true,
    ..Mods::NONE
};

/// Where the element with this key is drawn: `[x, y, width, height]`.
fn rect(app: &Harness, key: &str) -> [f32; 4] {
    app.rect(key).expect("the element is on screen")
}

/// Whether the two lengths are the same to within half a point.
fn close(one: f32, other: f32) -> bool {
    (one - other).abs() < 0.5
}

/// Whether the pane keyed `pane` has an element keyed `key` inside it.
fn in_pane(app: &Harness, pane: &str, key: &str) -> bool {
    let tree = app.tree();
    tree.find(pane).is_some_and(|node| node.find(key).is_some())
}

/// How many requests the app has sent that `wanted` picks out.
fn asked(app: &Harness, wanted: fn(&ArchcarRequest) -> bool) -> usize {
    let requests = app.daemon.requests();
    requests.iter().filter(|request| wanted(request)).count()
}

/// Whether the toolbar button with this key is drawn disabled.
fn off(app: &Harness, key: &str) -> bool {
    let tree = app.tree();
    tree.find(key)
        .expect("a toolbar arrow")
        .has_state("disabled")
}

/// Run a command as its shortcut, the palette or the menu bar would.
fn run(app: &mut Harness, command: CommandId) {
    app.change_with(|state, tx| {
        assert!(
            commands::invoke(state, tx, command),
            "{command:?} cannot run here"
        );
    });
}

// ---- Pages and history ----

#[test]
fn each_page_opens_its_own_screen_and_only_that_one() {
    let mut app = Harness::builder().daemon(daemon()).start();
    assert_eq!(
        *app.state().nav.current(),
        Route::Dashboard,
        "the app opens on the dashboard"
    );
    assert!(app.has("dashboard"));

    let archductor = Route::Archductor {
        id: fixtures::FIRST_ARCHDUCTOR,
    };
    let stops = [
        ("page-attention", Route::Attention, "attention"),
        ("page-history", Route::History, "history"),
        ("page-achievements", Route::Achievements, "achievements"),
        ("page-schedules", Route::Schedules, "schedules"),
        ("page-usage", Route::Usage, "usage"),
        ("page-settings", Route::Settings, "settings"),
        ("archductor-1", archductor, "archductor"),
        (
            "workspace-payments-retry",
            workspace(PAYMENTS),
            "workspace-panes",
        ),
        ("page-dashboard", Route::Dashboard, "dashboard"),
    ];
    for (row, place, screen) in stops {
        app.click(row);
        assert_eq!(*app.state().nav.current(), place, "{row}");
        let drawn: Vec<&str> = SCREENS.into_iter().filter(|key| app.has(key)).collect();
        assert_eq!(drawn, [screen], "one page at a time");
    }
}

#[test]
fn back_and_forward_are_off_when_there_is_nowhere_to_go() {
    let mut app = Harness::builder().daemon(daemon()).start();
    assert!(
        off(&app, "nav-back") && off(&app, "nav-forward"),
        "nothing has been visited yet"
    );

    let archductor = Route::Archductor {
        id: fixtures::FIRST_ARCHDUCTOR,
    };
    app.dispatch(ShellMsg::Navigate(archductor.clone()));
    app.dispatch(ShellMsg::Navigate(workspace(PAYMENTS)));
    assert!(!off(&app, "nav-back") && off(&app, "nav-forward"));

    app.click("nav-back");
    assert_eq!(*app.state().nav.current(), archductor);
    assert!(app.has("archductor"), "Back shows the Archductor again");
    assert!(!off(&app, "nav-forward"));

    app.press(Key::Command(']'), COMMAND);
    assert_eq!(route(&app), Some(PAYMENTS), "the shortcut goes forward");
    assert!(off(&app, "nav-forward"), "at the newest stop again");

    app.click("nav-back");
    app.click("nav-back");
    assert_eq!(*app.state().nav.current(), Route::Dashboard);
    assert!(off(&app, "nav-back"), "back where the app opened");

    app.dispatch(ShellMsg::Navigate(Route::History));
    assert!(
        off(&app, "nav-forward"),
        "going somewhere new drops what was ahead"
    );
}

#[test]
fn going_back_to_a_workspace_shows_the_chat_it_was_on() {
    let mut app = showing(PAYMENTS);
    let (first, chat) = (WorkspaceId(1), ChatId(12));
    app.change(|state| {
        update(
            state,
            Msg::SelectChat {
                workspace: first,
                chat,
            },
        );
    });
    app.dispatch(ShellMsg::Navigate(workspace(POLISH)));
    assert_eq!(chats::focused(app.state()), Some(21));

    app.dispatch(ShellMsg::Back);
    assert_eq!(route(&app), Some(PAYMENTS));
    assert_eq!(
        chats::focused(app.state()),
        Some(12),
        "the chat it was left on, not its first"
    );
}

// ---- Panes ----

#[test]
fn a_third_workspace_opened_beside_takes_the_pane_without_focus() {
    let mut app = showing(PAYMENTS);
    split(&mut app, POLISH, SplitDirection::Right);
    split(&mut app, LOGS, SplitDirection::Right);

    assert_eq!(panes(&app), (vec![3, 2], 0), "never a third pane");
    assert_eq!(route(&app), Some(LOGS));
    assert!(app.has("pane-3") && app.has("pane-2") && !app.has("pane-1"));
}

#[test]
fn more_than_two_remembered_panes_are_cut_to_two() {
    let mut app = showing(PAYMENTS);
    // What a file edited by hand, or written by another build, could hold.
    app.change(|state| {
        let daemon = state.daemon.identity();
        state.prefs.view_mut(&daemon).panes.workspaces =
            vec![WorkspaceId(1), WorkspaceId(2), WorkspaceId(3)];
    });
    app.dispatch(ShellMsg::Refresh);

    let (open, _) = panes(&app);
    assert!(
        open.len() <= crate::screens::workspace::panes::MAX_PANES,
        "{open:?}"
    );
}

#[test]
fn side_by_side_the_pane_with_focus_is_wider_and_stacked_panes_sit_one_above_the_other() {
    let mut app = showing(PAYMENTS);
    split(&mut app, POLISH, SplitDirection::Right);

    let (first, second) = (rect(&app, "pane-1"), rect(&app, "pane-2"));
    assert!(
        close(first[1], second[1]),
        "side by side: {first:?} {second:?}"
    );
    assert!(second[0] > first[0], "the second pane is to the right");
    assert!(
        second[2] > first[2],
        "focus is on the second: {first:?} {second:?}"
    );

    app.change(|state| update(state, Msg::FocusPane(0)));
    let (first, second) = (rect(&app, "pane-1"), rect(&app, "pane-2"));
    assert!(first[2] > second[2], "the extra width follows the focus");

    app.change(|state| update(state, Msg::SetDirection(SplitDirection::Down)));
    let (first, second) = (rect(&app, "pane-1"), rect(&app, "pane-2"));
    assert!(close(first[0], second[0]), "stacked: {first:?} {second:?}");
    assert!(close(first[2], second[2]), "each as wide as the page");
    assert!(
        second[1] > first[1] + first[3] - 0.5,
        "the second pane starts where the first ends: {first:?} {second:?}"
    );
}

#[test]
fn pressing_a_pane_bar_gives_that_pane_the_focus() {
    let mut app = showing(PAYMENTS);
    split(&mut app, POLISH, SplitDirection::Right);
    assert_eq!(panes(&app), (vec![1, 2], 1));

    // The name in the bar is not a control: the press lands on the pane.
    app.click("pane-title-1");
    assert_eq!(panes(&app), (vec![1, 2], 0));
    assert_eq!(route(&app), Some(PAYMENTS), "the route follows the focus");
    assert!(app.has("pane-panels-1") && !app.has("pane-panels-2"));
}

#[test]
fn keyboard_focus_arriving_in_a_pane_gives_it_the_focus() {
    let mut app = showing(PAYMENTS);
    split(&mut app, POLISH, SplitDirection::Right);
    assert_eq!(panes(&app), (vec![1, 2], 1));

    // A chat tab of the pane without focus, reached by the keyboard.
    app.focus("chat-tab-11");
    assert_eq!(panes(&app), (vec![1, 2], 0));
    assert_eq!(route(&app), Some(PAYMENTS));
}

#[test]
fn only_the_pane_with_focus_has_the_layout_controls() {
    let mut app = showing(PAYMENTS);
    assert!(
        in_pane(&app, "pane-1", "toggle-side") && in_pane(&app, "pane-1", "layout-menu-button"),
        "a lone pane has them"
    );

    split(&mut app, POLISH, SplitDirection::Right);
    for key in ["toggle-side", "layout-menu-button"] {
        assert!(in_pane(&app, "pane-2", key), "{key} in the pane with focus");
        assert!(!in_pane(&app, "pane-1", key), "{key} in the other pane");
    }
    // What is done to the pane itself stays on both.
    for key in ["pane-arrange-1-trigger", "pane-close-1"] {
        assert!(app.has(key), "{key}");
    }

    app.change(|state| update(state, Msg::FocusPane(0)));
    assert!(in_pane(&app, "pane-1", "toggle-side"));
    assert!(
        !in_pane(&app, "pane-2", "toggle-side"),
        "they follow the focus"
    );
}

#[test]
fn the_close_button_names_its_pane_and_works_from_the_keyboard() {
    let mut app = showing(PAYMENTS);
    split(&mut app, POLISH, SplitDirection::Right);

    let tree = app.tree();
    let button = tree.find("pane-close-1").expect("the close button");
    assert_eq!(
        button.name.as_deref(),
        Some(copy::close_label("Payments Retry").as_str())
    );

    app.focus("pane-close-1");
    assert_eq!(app.focused().as_deref(), Some("pane-close-1"));
    app.click("pane-close-1");
    assert_eq!(panes(&app), (vec![2], 0));
    assert_eq!(route(&app), Some(POLISH));
    assert!(
        !app.has("pane-close-2"),
        "one pane: nothing to close back to"
    );
}

#[test]
fn a_lone_pane_is_not_offered_its_own_workspace() {
    let mut app = showing(PAYMENTS);
    app.drag_start("workspace-payments-retry");
    for key in ["drop-zones-0", "drop-here-0", "drop-split-right"] {
        assert!(!app.has(key), "{key}");
    }
    app.drag_end();
    assert_eq!(panes(&app), (vec![1], 0), "nothing moved");
}

#[test]
fn a_window_wide_command_is_about_the_pane_with_focus() {
    let mut app = showing(LOGS);
    split(&mut app, PAYMENTS, SplitDirection::Right);
    assert_eq!(panes(&app), (vec![3, 1], 1));
    assert!(
        !commands::available(app.state(), CommandId::OpenPullRequest),
        "the pane with focus has no pull request"
    );

    app.change(|state| update(state, Msg::FocusPane(0)));
    run(&mut app, CommandId::OpenPullRequest);
    assert_eq!(app.runtime().take_url_requests(), [LOGS_PULL_REQUEST]);
}

// ---- The top bar ----

#[test]
fn the_open_menu_lists_the_file_manager_and_each_editor() {
    // A workspace with no pull request still has a folder to open.
    let mut app = showing(PAYMENTS);
    assert!(
        app.has("pane-open-1-trigger"),
        "the Open menu is in the bar: {:?}",
        app.keys()
    );
    app.click("pane-open-1-trigger");
    for entry in open::entries(app.state(), PathKind::Folder) {
        assert!(app.has_text(&entry.label), "{}", entry.label);
    }
    app.assert_accessible();
}

#[test]
fn on_another_machine_the_open_menu_turns_off_what_needs_this_computer() {
    let daemon = daemon();
    daemon.set_identity(DaemonId::Saved("studio.local:7420".to_owned()));
    let mut app = Harness::builder()
        .daemon(daemon)
        .route(workspace(PAYMENTS))
        .start();
    assert!(app.state().daemon.is_remote());
    assert!(
        app.has("pane-open-1-trigger"),
        "the Open menu is in the bar: {:?}",
        app.keys()
    );
    app.click("pane-open-1-trigger");

    let tree = app.tree();
    for entry in open::entries(app.state(), PathKind::Folder) {
        assert!(entry.availability.reason().is_some(), "{}", entry.label);
        let item = tree
            .walk()
            .find(|node| node.name.as_deref() == Some(entry.label.as_str()))
            .expect("the entry is listed, not left out");
        assert!(item.has_state("disabled"), "{item:?}");
    }
}

#[test]
fn a_pull_request_still_opens_in_the_browser_on_another_machine() {
    let daemon = daemon();
    daemon.set_identity(DaemonId::Saved("studio.local:7420".to_owned()));
    let mut app = Harness::builder()
        .daemon(daemon)
        .route(workspace(LOGS))
        .start();
    assert!(app.state().daemon.is_remote());

    app.click("pane-open-3-trigger");
    app.click("pane-open-3-pull-request");
    assert_eq!(app.runtime().take_url_requests(), [LOGS_PULL_REQUEST]);
}

#[test]
fn the_right_panel_command_folds_and_unfolds_the_side_panel() {
    let mut app = showing(PAYMENTS);
    let toggle = |app: &Harness| {
        let tree = app.tree();
        tree.find("toggle-side").and_then(|node| node.name.clone())
    };
    assert_eq!(toggle(&app).as_deref(), Some(bench_copy::COLLAPSE_SIDE));

    run(&mut app, CommandId::ToggleRightPanel);
    assert_eq!(
        toggle(&app).as_deref(),
        Some(bench_copy::EXPAND_SIDE),
        "one press folds it"
    );
    run(&mut app, CommandId::ToggleRightPanel);
    assert_eq!(
        toggle(&app).as_deref(),
        Some(bench_copy::COLLAPSE_SIDE),
        "and the next brings it back"
    );
}

// ---- Keeping current ----

#[test]
fn a_reconnect_reads_the_lists_and_the_open_chats_again() {
    let mut app = showing(PAYMENTS);
    let reads = |app: &Harness| {
        [
            asked(app, |request| {
                matches!(request, ArchcarRequest::ListWorkspaces)
            }),
            asked(app, |request| {
                matches!(request, ArchcarRequest::ListArchductors { .. })
            }),
            asked(app, |request| {
                matches!(request, ArchcarRequest::ListChatThreads { .. })
            }),
        ]
    };
    let before = reads(&app);

    app.dispatch(ShellMsg::Disconnected(None));
    assert_eq!(app.state().connection, Connection::Lost(None));
    assert_eq!(reads(&app), before, "a dropped stream reads nothing");

    // The stream has no replay: whatever was announced meanwhile is gone.
    app.dispatch(ShellMsg::Connected);
    assert_eq!(app.state().connection, Connection::Connected);
    let after = reads(&app);
    assert!(after[0] > before[0], "the workspaces");
    assert!(after[1] > before[1], "the Archductors");
    assert!(after[2] > before[2], "and the open pane's chats");
}

#[test]
fn a_list_asked_for_before_a_chat_was_opened_does_not_take_the_pane_off_it() {
    let mut app = showing(PAYMENTS);
    let (payments, fresh) = (WorkspaceId(1), ChatId(99));
    app.change(|state| {
        state.daemon.park();
        // A read of the list goes out, as after any read of the workspaces.
        chats::reload(state);
        // Then a chat is opened here, as the tabs do it. The daemon's
        // answer to the read above was written before it existed.
        let chat = crate::screens::workspace::ChatSummary {
            id: fresh,
            title: "Just opened".to_owned(),
            agent: archductor_core::session_kind::SessionKind::new("claude"),
            model: None,
            effort: None,
            fast: false,
        };
        chats::add(state, payments, chat);
        chats::select(state, payments, fresh);
        chats::refresh(state, payments);
    });
    assert!(app.state().daemon.release_oldest(), "the older read lands");
    app.settle();

    let state = app.state();
    let remembered = state.prefs.view(&DaemonId::Local).last_chats.get(&payments);
    assert_eq!(remembered, Some(&fresh), "the pane stays on the chat just opened");
    assert_eq!(chats::focused(state), Some(fresh.0));
}
