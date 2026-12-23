//! A fake daemon that keeps what the panels ask it to keep, and the host's
//! own tests. Each panel's tests are beside the panel and start from
//! [`open`].

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use archductor_core::archcar::protocol::{ArchcarEvent, ArchcarRequest, ArchcarResponse};

use super::Panel;
use crate::screens::workspace::workbench::{self, model::PanelId};
use crate::state::Route;
use crate::testing::{FakeDaemon, Harness, Node, fixtures};

mod answers;
mod store;

pub use store::{CHAT, DIFF, Store, WORKSPACE};

/// The store a test started the daemon with, to change or read back.
pub type Shared = Arc<Mutex<Store>>;

pub fn lock(store: &Shared) -> MutexGuard<'_, Store> {
    store.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The app on `panel` of the first fixture workspace, against a daemon
/// holding `store`.
pub fn open(store: Store, panel: Panel, dark: bool) -> (Harness, Shared) {
    let store = Arc::new(Mutex::new(store));
    let daemon = FakeDaemon::with_inventory(fixtures::inventory());
    let answers = Arc::clone(&store);
    // Layout changes are kept, as the real daemon keeps them: a test puts
    // its panel on screen by changing the layout.
    let layouts = workbench::tests::Presets::default();
    daemon.respond(move |request| {
        let mut store = lock(&answers);
        layouts
            .layouts(request)
            .or_else(|| store.lists(request))
            .or_else(|| store.runtime(request))
            .or_else(|| store.intel(request))
    });
    let builder = Harness::builder().daemon(daemon).size(1280.0, 800.0);
    let builder = if dark { builder } else { builder.light() };
    let mut harness = builder.start();
    // "The chat this workspace has open" reads the device's
    // remembered chat.
    harness.change(|app| {
        let daemon = app.daemon.identity();
        if let Some(id) = app.inventory.workspace(WORKSPACE).map(|facts| facts.id) {
            app.prefs.view_mut(&daemon).last_chats.insert(id, CHAT);
        }
    });
    harness.dispatch(crate::update::Msg::Navigate(Route::Workspace {
        name: WORKSPACE.to_owned(),
    }));
    // The terminal dock is not this package's; fold it away so the panel
    // has the window.
    if harness.has("dock-toggle") {
        harness.click("dock-toggle");
    }
    pick(&mut harness, panel);
    (harness, store)
}

/// Put `panel` on screen and take the other five off it, so a test sees
/// one panel's reads and nothing else's.
pub fn pick(harness: &mut Harness, panel: Panel) {
    harness.change(|app| {
        for other in Panel::ALL {
            if other != panel {
                workbench::update(app, workbench::Msg::Hide(place(other)));
            }
        }
        workbench::update(app, workbench::Msg::Reveal(place(panel)));
    });
}

const fn place(panel: Panel) -> PanelId {
    match panel {
        Panel::Summary => PanelId::Summary,
        Panel::Todos => PanelId::Todos,
        Panel::Checkpoints => PanelId::Checkpoints,
        Panel::Processes => PanelId::Processes,
        Panel::Timeline => PanelId::Timeline,
        Panel::Context => PanelId::Context,
    }
}

/// Make every request matching `fails` be refused, until `recovered` is set.
pub fn refuse(harness: &Harness, fails: fn(&ArchcarRequest) -> bool) {
    harness.daemon.respond(move |request| {
        fails(request).then(|| ArchcarResponse::Error {
            message: "the database is locked".to_owned(),
        })
    });
}

/// How many times the daemon was asked something matching `wanted`.
pub fn asked(harness: &Harness, wanted: fn(&ArchcarRequest) -> bool) -> usize {
    harness.daemon.requests().iter().filter(|request| wanted(request)).count()
}

/// Snapshot `panel` on `store` in dark and light under `name`, and check
/// each for accessibility.
/// The name a screen reader says for the text field keyed `key`.
pub fn field_name<'a>(tree: &'a Node, key: &str) -> Option<&'a str> {
    let field = tree.find(key)?;
    field.walk().find(|node| node.role.ends_with("text-input"))?.name.as_deref()
}

pub fn snapshots(store: fn() -> Store, panel: Panel, name: &str) {
    for (dark, mode) in [(true, "dark"), (false, "light")] {
        let (mut harness, _) = open(store(), panel, dark);
        assert!(harness.snapshot(&format!("{name}-{mode}")).exists());
        harness.assert_accessible();
    }
}

#[test]
fn the_workbench_draws_each_of_the_six_and_a_panel_reads_when_it_comes_on_screen() {
    let (mut harness, _) = open(Store::busy(), Panel::Summary, true);
    assert!(harness.has("panel-summary"));
    assert!(!harness.has("todo-1"));
    pick(&mut harness, Panel::Todos);
    assert_eq!(harness.state().screens.workspace.panels.of(WORKSPACE).shown, vec![Panel::Todos]);
    assert!(harness.has("panel-todos"));
    assert!(harness.has("todo-1"), "the panel read its list when it was shown");
    for panel in Panel::ALL {
        pick(&mut harness, panel);
        assert_eq!(harness.state().screens.workspace.panels.of(WORKSPACE).shown, vec![panel]);
    }
    harness.assert_accessible();
}

#[test]
fn a_panel_rereads_on_the_events_that_concern_it_and_only_while_showing() {
    let (mut harness, _) = open(Store::busy(), Panel::Timeline, true);
    let timeline = |request: &ArchcarRequest| matches!(request, ArchcarRequest::ListWorkspaceTimeline { .. });
    let tasks = |request: &ArchcarRequest| matches!(request, ArchcarRequest::ListTasks { .. });
    let before = asked(&harness, timeline);
    harness.emit(ArchcarEvent::WorkspaceGitChanged {
        workspace: WORKSPACE.to_owned(),
    });
    assert_eq!(asked(&harness, timeline), before + 1);
    harness.emit(ArchcarEvent::WorkspaceGitChanged {
        workspace: "daemon-logs".to_owned(),
    });
    assert_eq!(asked(&harness, timeline), before + 1, "another workspace's news");
    // The summary is not showing, so its news waits until it is.
    let before = asked(&harness, tasks);
    harness.emit(ArchcarEvent::TaskUpdated {
        workspace: WORKSPACE.to_owned(),
        task_id: 1,
        status: "done".to_owned(),
    });
    assert_eq!(asked(&harness, tasks), before);
    pick(&mut harness, Panel::Summary);
    assert_eq!(asked(&harness, tasks), before + 1);
    harness.emit(ArchcarEvent::TaskUpdated {
        workspace: WORKSPACE.to_owned(),
        task_id: 1,
        status: "done".to_owned(),
    });
    assert_eq!(asked(&harness, tasks), before + 2);
    harness.dispatch(crate::update::Msg::Resync);
    assert_eq!(asked(&harness, tasks), before + 3, "a gap in events re-reads what is showing");
}

#[test]
fn a_rename_carries_the_panels_to_the_new_name() {
    let (mut harness, _) = open(Store::busy(), Panel::Todos, true);
    harness.type_into("todo-draft", "half typed");
    harness.daemon.update_inventory(|inventory| {
        if let Some(workspace) = inventory.workspaces.iter_mut().find(|have| have.name == WORKSPACE) {
            workspace.name = "payments-backoff".to_owned();
        }
    });
    harness.emit(ArchcarEvent::WorkspaceRenamed {
        old_name: WORKSPACE.to_owned(),
        new_name: "payments-backoff".to_owned(),
    });
    let panels = harness.state().screens.workspace.panels.of("payments-backoff");
    assert_eq!(panels.shown, vec![Panel::Todos]);
    assert_eq!(panels.todos.draft.text, "half typed");
    assert!(harness.has("todo-1"));
}
