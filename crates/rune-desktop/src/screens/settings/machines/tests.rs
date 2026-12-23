//! The machines feature through the harness: two fake daemons, each
//! answering a copy or a move with core's `ScriptedDaemon`, so the real
//! orchestration runs end to end without a socket.

use std::sync::{Arc, Mutex, PoisonError};

use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse};
use archductor_core::archcar::transfer::scripted::{ScriptedDaemon, repository};
use rune::{Key, Mods, TextEdit};

use super::state::{Flow, Stage};
use super::{ADD_DIALOG, FLOW_DIALOG};
use crate::daemon::fake::FakeDaemon;
use crate::daemon::transfer::{self, Job, Kind, Progress, Step};
use crate::daemon::{DaemonError, DaemonId, Nearby, Transport};
use crate::screens::settings;
use crate::state::Route;
use crate::strings::{connection, machines as copy};
use crate::testing::Harness;
use crate::ui::overlay::{self, Msg as Overlay};

const WORKSPACE: &str = "berlin";

type Script = Arc<Mutex<ScriptedDaemon>>;

/// A fake daemon that answers a copy or a move from `script`.
fn scripted(script: ScriptedDaemon) -> (FakeDaemon, Script) {
    let daemon = FakeDaemon::new();
    let script = Arc::new(Mutex::new(script));
    let answers = Arc::clone(&script);
    daemon.respond(move |request| read(&answers).answer(request.clone()));
    (daemon, script)
}

fn read(script: &Script) -> std::sync::MutexGuard<'_, ScriptedDaemon> {
    script.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A machine with the workspace on it and no agent running.
fn with_workspace() -> ScriptedDaemon {
    ScriptedDaemon {
        live_session: None,
        ..ScriptedDaemon::with_workspace()
    }
}

/// A machine that has the repository and nothing else.
fn empty() -> ScriptedDaemon {
    ScriptedDaemon {
        token: "target-token",
        repositories: vec![repository("app")],
        ..ScriptedDaemon::default()
    }
}

fn devbox_id() -> DaemonId {
    DaemonId::Saved("devbox".to_owned())
}

/// This computer with Devbox saved on it.
fn pair(home: ScriptedDaemon, devbox: ScriptedDaemon) -> (FakeDaemon, Script, FakeDaemon, Script) {
    let (home, home_script) = scripted(home);
    let (devbox, devbox_script) = scripted(devbox);
    home.save_machine("devbox", "Devbox", "devbox:7420", &devbox);
    (home, home_script, devbox, devbox_script)
}

fn settings(daemon: &FakeDaemon, dark: bool) -> Harness {
    let builder = Harness::builder()
        .daemon(daemon.clone())
        .route(Route::Settings);
    let builder = if dark { builder } else { builder.light() };
    let mut harness = builder.start();
    harness.change(|app| settings::update(app, settings::Msg::Show(settings::Section::Machines)));
    harness
}

fn says(harness: &Harness, text: &str) -> bool {
    harness.texts().iter().any(|have| have.contains(text))
}

fn status(script: &Script, workspace: &str) -> Option<String> {
    read(script)
        .workspaces
        .iter()
        .find(|candidate| candidate.name == workspace)
        .map(|found| found.status.clone())
}

/// Open the workspace's menu on the settings stand-in and ask to move it to
/// Devbox, answering the confirmation.
fn move_to_devbox(harness: &mut Harness) {
    harness.click(&format!("move-{WORKSPACE}-trigger"));
    harness.click(&format!("move-{WORKSPACE}-move-to-devbox"));
    assert!(says(harness, &copy::move_title(WORKSPACE, "Devbox")));
    harness.click("prompt-confirm");
}

fn three_machines() -> FakeDaemon {
    let home = FakeDaemon::with_inventory(crate::testing::fixtures::inventory());
    home.save_machine("devbox", "Devbox", "devbox:7420", &FakeDaemon::new());
    home.save_machine("studio", "Studio", "ssh://kit@studio", &FakeDaemon::new());
    home
}

#[test]
fn the_section_lists_this_computer_and_the_saved_machines() {
    for (dark, mode) in [(true, "dark"), (false, "light")] {
        let mut harness = settings(&three_machines(), dark);
        for key in [
            "machine-local",
            "machine-devbox",
            "machine-studio",
            "machine-in-use-local",
            "machine-switch-devbox",
            "machine-forget-studio",
        ] {
            assert!(harness.has(key), "{key} is missing: {:?}", harness.keys());
        }
        assert!(!harness.has("machines-none"));
        assert!(harness.snapshot(&format!("machines-section-{mode}")).exists());
        if dark {
            harness.dump_tree("machines-section");
        }
        harness.assert_accessible();
    }
}

#[test]
fn with_nothing_saved_the_section_says_so() {
    let harness = settings(&FakeDaemon::new(), true);
    assert!(harness.has("machine-local"));
    assert!(harness.has("machines-none"));
    assert!(says(&harness, copy::NONE_TITLE));
}

#[test]
fn a_window_tied_to_one_machine_says_so_without_naming_the_variable() {
    let home = three_machines();
    home.set_identity(DaemonId::EnvPinned("devbox:7420".to_owned()));
    let harness = settings(&home, true);
    assert!(harness.has("machines-pinned"));
    assert!(says(&harness, "devbox:7420"));
    assert!(!harness.texts().iter().any(|text| text.contains("ARCHDUCTOR_")));
    let tree = harness.tree();
    let add = tree.find("machines-add").expect("the add button");
    assert!(add.has_state("disabled"), "adding is off under a pin");
}

#[test]
fn switching_selects_the_machine_and_forgetting_it_comes_back_here() {
    let home = three_machines();
    let mut harness = settings(&home, true);

    harness.click("machine-switch-devbox");
    assert_eq!(home.identity(), devbox_id());
    assert_eq!(harness.state().daemon.identity(), devbox_id());
    assert!(harness.has("machine-in-use-devbox"));
    assert!(harness.has("machine-switch-local"));

    harness.click("machine-forget-devbox");
    assert!(says(&harness, &copy::forget_title("Devbox")));
    assert!(says(&harness, "goes back to this"));
    harness.click("prompt-confirm");
    assert_eq!(home.identity(), DaemonId::Local);
    assert_eq!(harness.state().daemon.identity(), DaemonId::Local);
    assert!(!harness.has("machine-devbox"));
    assert!(harness.has("machine-studio"));
    assert!(harness.has("machine-in-use-local"));
    assert!(says(&harness, &copy::forgot("Devbox")));
}

#[test]
fn renaming_changes_what_a_machine_is_called_and_nothing_else() {
    let home = three_machines();
    home.set_identity(devbox_id());
    let mut harness = settings(&home, true);
    assert_eq!(harness.state().daemon.label(), "Devbox");

    harness.click("machine-rename-devbox");
    assert!(says(&harness, &copy::rename_title("Devbox")));
    harness.snapshot("machines-rename-dark");
    harness.assert_accessible();
    harness.click("prompt-cancel");
    assert!(says(&harness, "Devbox"), "cancelling keeps the name");

    // The name starts selected, so typing replaces it.
    harness.click("machine-rename-devbox");
    harness.press(Key::Text("Build box".to_owned()), Mods::default());
    harness.click("prompt-confirm");
    assert!(says(&harness, "Build box"), "{:?}", harness.texts());
    assert!(says(&harness, &copy::renamed("Build box")));
    // Still the machine in use, at the same address, under its new name.
    assert_eq!(home.identity(), devbox_id());
    assert_eq!(harness.state().daemon.identity(), devbox_id());
    assert_eq!(harness.state().daemon.label(), "Build box");
    assert!(harness.has("machine-in-use-devbox"));
    assert!(says(&harness, "devbox:7420"));
    assert!(harness.has("machine-studio"));
}

#[test]
fn this_computer_has_no_name_to_change_and_a_pinned_window_renames_nothing() {
    let home = three_machines();
    let harness = settings(&home, true);
    assert!(harness.has("machine-local"));
    assert!(!harness.has("machine-rename-local"));
    assert!(harness.has("machine-rename-studio"));

    home.set_identity(DaemonId::EnvPinned("devbox:7420".to_owned()));
    let harness = settings(&home, true);
    let tree = harness.tree();
    let rename = tree.find("machine-rename-studio").expect("the rename button");
    assert!(rename.has_state("disabled"), "renaming is off under a pin");
}

#[test]
fn adding_a_machine_verifies_it_before_saving_then_switches_to_it() {
    for (dark, mode) in [(true, "dark"), (false, "light")] {
        add_a_machine(dark, mode);
    }
}

fn add_a_machine(dark: bool, mode: &str) {
    let home = FakeDaemon::new();
    home.set_nearby(vec![
        Nearby {
            name: "devbox".to_owned(),
            address: "devbox.tail1234.ts.net:7420".to_owned(),
            needs_token: true,
            saved: false,
        },
        Nearby {
            name: "studio".to_owned(),
            address: "ssh://studio.tail1234.ts.net".to_owned(),
            needs_token: false,
            saved: true,
        },
    ]);
    let mut harness = settings(&home, dark);

    harness.click("machines-add");
    assert!(harness.state().overlays.is_open(ADD_DIALOG));
    assert!(harness.has("add-machine-nearby-0"));
    assert!(harness.has("add-machine-use-0"));
    // The one already saved offers nothing to press.
    assert!(!harness.has("add-machine-use-1"));
    harness.snapshot(&format!("machines-add-tailscale-{mode}"));
    harness.assert_accessible();

    harness.click("add-machine-use-0");
    assert_eq!(
        harness.state().screens.settings.machines.form.address.text,
        "devbox.tail1234.ts.net:7420"
    );

    // No token: refused before anything is asked of the machine.
    harness.click("add-machine-confirm");
    assert!(says(&harness, connection::TOKEN_NEEDED));
    assert!(harness.state().screens.settings.machines.machines.as_ref().is_some_and(|m| m.saved.is_empty()));

    // The machine does not answer: nothing is saved, and the dialog says why.
    home.refuse_new_machines(Some(DaemonError::NotAuthorized));
    harness.type_into("add-machine-token", "wrong");
    harness.click("add-machine-confirm");
    assert!(harness.has("add-machine-error"));
    assert!(says(&harness, connection::WRONG_TOKEN));
    assert!(harness.state().overlays.is_open(ADD_DIALOG));
    assert_eq!(home.identity(), DaemonId::Local);
    harness.snapshot(&format!("machines-add-verify-error-{mode}"));
    harness.assert_accessible();

    home.refuse_new_machines(None);
    harness.click("add-machine-confirm");
    assert!(!harness.state().overlays.is_open(ADD_DIALOG));
    assert_eq!(home.identity(), devbox_id());
    assert_eq!(harness.state().daemon.identity(), devbox_id());
    assert!(harness.has("machine-in-use-devbox"));
    assert!(says(&harness, &copy::added("devbox")));
}

#[test]
fn the_add_dialog_renders_light_and_hides_the_token_for_ssh() {
    let home = FakeDaemon::new();
    let mut harness = settings(&home, false);
    harness.click("machines-add");
    assert!(harness.has("add-machine-token"));
    harness.type_into("add-machine-address", "ssh://kit@studio");
    assert!(!harness.has("add-machine-token"), "SSH needs no token");
    harness.snapshot("machines-add-light");

    // A half-typed address is caught here, in words, before any connection.
    harness.change(|app| {
        app.screens.settings.machines.form.address = TextEdit::new("devbox:port");
    });
    harness.click("add-machine-confirm");
    assert!(says(&harness, &connection::bad_port("port")));
}

#[test]
fn a_list_that_cannot_be_read_says_why_and_reading_again_recovers() {
    let home = three_machines();
    let failure = DaemonError::Storage("clients.json is damaged".to_owned());
    home.fail_machines(Some(failure.clone()));
    let mut harness = settings(&home, true);
    assert!(harness.has("machines-failed"), "{:?}", harness.keys());
    assert!(says(&harness, &failure.to_string()));
    assert!(!harness.has("machine-local"), "no list is made up");
    harness.snapshot("machines-failed-dark");
    harness.assert_accessible();

    home.fail_machines(None);
    harness.click("machines-retry");
    assert!(!harness.has("machines-failed"));
    assert!(harness.has("machine-devbox"));
    assert!(harness.has("machine-in-use-local"));
}

#[test]
fn a_switch_that_fails_changes_nothing_and_says_why() {
    let home = three_machines();
    let mut harness = settings(&home, true);
    home.refuse_switch(Some(DaemonError::NotAuthorized));
    harness.click("machine-switch-devbox");
    assert_eq!(home.identity(), DaemonId::Local);
    assert_eq!(harness.state().daemon.identity(), DaemonId::Local);
    assert!(harness.has("machine-in-use-local"));
    assert!(harness.has("machine-switch-devbox"));
    let reason = connection::switch_failed(&DaemonError::NotAuthorized.to_string());
    assert!(says(&harness, &reason), "{:?}", harness.texts());

    home.refuse_switch(None);
    harness.click("machine-switch-devbox");
    assert_eq!(home.identity(), devbox_id());
}

#[test]
fn forgetting_asks_first_and_cancelling_keeps_the_machine() {
    let home = three_machines();
    let mut harness = settings(&home, true);
    harness.click("machine-forget-studio");
    assert!(says(&harness, &copy::forget_title("Studio")));
    assert!(says(&harness, copy::FORGET_DETAIL));
    harness.click("prompt-cancel");
    assert!(harness.has("machine-studio"));

    harness.click("machine-forget-studio");
    harness.click("prompt-confirm");
    assert!(!harness.has("machine-studio"));
    assert!(harness.has("machine-devbox"));
    // It was not the one in use: nothing else moves.
    assert_eq!(home.identity(), DaemonId::Local);
    assert!(harness.has("machine-in-use-local"));
}

#[test]
fn with_nothing_found_nearby_the_dialog_is_the_form_and_cancel_saves_nothing() {
    let home = FakeDaemon::new();
    let mut harness = settings(&home, true);
    harness.click("machines-add");
    assert!(!harness.has("add-machine-looking"), "the search has ended");
    assert!(!harness.has("add-machine-nearby"), "no empty list is drawn");
    let tree = harness.tree();
    let confirm = tree.find("add-machine-confirm").expect("the add button");
    assert!(confirm.has_state("disabled"), "nothing to add without an address");

    harness.type_into("add-machine-address", "devbox:7420");
    harness.type_into("add-machine-token", "secret");
    harness.click("add-machine-cancel");
    assert!(!harness.state().overlays.is_open(ADD_DIALOG));
    assert_eq!(home.identity(), DaemonId::Local);
    assert!(harness.has("machines-none"));

    // Opened again it starts empty: the token typed before is not kept.
    harness.click("machines-add");
    let form = &harness.state().screens.settings.machines.form;
    assert_eq!(form.address.text, "");
    assert_eq!(form.token.text, "");
}

#[test]
fn copying_a_workspace_here_leaves_the_original_running() {
    let (home, home_script, _devbox, devbox_script) = pair(empty(), with_workspace());
    home.set_identity(devbox_id());
    let mut harness = settings(&home, true);

    harness.click(&format!("move-{WORKSPACE}-trigger"));
    assert!(harness.has(&format!("move-{WORKSPACE}-move-here")));
    harness.click(&format!("move-{WORKSPACE}-copy-here"));

    assert!(read(&home_script).asked.contains(&"import"));
    assert_eq!(read(&home_script).workspaces.len(), 1);
    assert_eq!(status(&devbox_script, WORKSPACE).as_deref(), Some("active"));
    assert!(!read(&devbox_script).asked.contains(&"archive"));
    assert!(!harness.state().overlays.is_open(FLOW_DIALOG));
    assert!(harness.state().screens.settings.machines.flow.is_none());
    assert!(says(&harness, &copy::copied(WORKSPACE, connection::THIS_COMPUTER)));
}

#[test]
fn moving_stops_for_running_agents_until_told_to_stop_them() {
    let (home, home_script, _devbox, devbox_script) =
        pair(ScriptedDaemon::with_workspace(), empty());
    let mut harness = settings(&home, true);

    move_to_devbox(&mut harness);
    assert!(harness.has("move-agents-running"));
    assert!(says(&harness, "Nothing has changed"));
    assert!(!read(&home_script).asked.contains(&"kill"));
    assert_eq!(read(&devbox_script).workspaces, [] as [archductor_core::archcar::protocol::ArchcarWorkspaceSummary; 0]);
    harness.snapshot("machines-move-agents-running-dark");
    harness.assert_accessible();

    harness.click("move-stop-agents");
    assert!(read(&home_script).asked.contains(&"kill"));
    assert_eq!(status(&home_script, WORKSPACE).as_deref(), Some("archived"));
    assert_eq!(read(&devbox_script).workspaces.len(), 1);
    assert!(read(&devbox_script).asked.contains(&"queue"));
    assert!(!harness.state().overlays.is_open(FLOW_DIALOG));
    assert!(says(&harness, &copy::moved(WORKSPACE, "Devbox")));
}

#[test]
fn moving_asks_where_to_clone_when_the_target_lacks_the_repository() {
    let (home, home_script, devbox, devbox_script) = pair(
        with_workspace(),
        ScriptedDaemon {
            token: "target-token",
            ..ScriptedDaemon::default()
        },
    );
    let cloned = Arc::clone(&devbox_script);
    devbox.respond(move |request| match request {
        ArchcarRequest::CloneRepository { .. } => {
            read(&cloned).repositories.push(repository("app"));
            Some(ArchcarResponse::RepositoryAdded {
                name: "app".to_owned(),
            })
        }
        _ => None,
    });
    let mut harness = settings(&home, true);

    move_to_devbox(&mut harness);
    assert!(harness.has("move-no-repository"));
    assert!(says(&harness, &copy::no_repository("Devbox")));
    assert_eq!(status(&home_script, WORKSPACE).as_deref(), Some("active"));

    // No folder typed: nothing to do yet.
    harness.click("move-clone");
    assert!(harness.has("move-no-repository"));

    harness.type_into("move-clone-folder", "~/code");
    harness.click("move-clone");
    assert!(devbox.requests().iter().any(
        |request| matches!(request, ArchcarRequest::CloneRepository { dest, .. } if dest == "~/code")
    ));
    assert_eq!(read(&devbox_script).workspaces.len(), 1);
    assert_eq!(status(&home_script, WORKSPACE).as_deref(), Some("archived"));
    assert!(says(&harness, &copy::moved(WORKSPACE, "Devbox")));
}

#[test]
fn a_machine_that_stops_answering_can_be_tried_again() {
    let (home, home_script, devbox, devbox_script) = pair(with_workspace(), empty());
    let mut harness = settings(&home, true);

    devbox.set_unreachable(Some("connection refused"));
    move_to_devbox(&mut harness);
    assert!(harness.has("move-failed"));
    assert!(says(&harness, copy::RETRY_HINT));
    assert_eq!(status(&home_script, WORKSPACE).as_deref(), Some("active"));
    harness.snapshot("machines-move-failed-dark");

    devbox.set_unreachable(None);
    harness.click("move-retry");
    assert_eq!(read(&devbox_script).workspaces.len(), 1);
    assert_eq!(status(&home_script, WORKSPACE).as_deref(), Some("archived"));
    assert!(!harness.state().overlays.is_open(FLOW_DIALOG));
}

#[test]
fn closing_a_stopped_move_forgets_it() {
    let (home, _home_script, _devbox, _devbox_script) =
        pair(ScriptedDaemon::with_workspace(), empty());
    let mut harness = settings(&home, true);
    move_to_devbox(&mut harness);
    assert!(harness.has("move-agents-running"));
    harness.click("move-hide");
    assert!(!harness.state().overlays.is_open(FLOW_DIALOG));
    assert!(harness.state().screens.settings.machines.flow.is_none());
}

/// The app can switch machine while a move runs. The move's two wires were
/// pinned before its first request, so both halves still reach the machines
/// it was aimed at and the one now selected hears nothing.
#[test]
fn a_move_reaches_its_own_machines_whatever_is_selected() {
    let (home, home_script, _devbox, devbox_script) = pair(with_workspace(), empty());
    let other = FakeDaemon::new();
    home.save_machine("other", "Other", "other:7420", &other);
    home.set_identity(DaemonId::Saved("other".to_owned()));

    let job = Job {
        workspace: WORKSPACE.to_owned(),
        source: DaemonId::Local,
        target: devbox_id(),
        kind: Kind::Move { stop_agents: false },
        clone_into: None,
    };
    let mut progress = Progress::default();
    let mut steps = Vec::new();
    let done = transfer::run(&home, &job, &mut progress, &mut |step| steps.push(step))
        .expect("the move finishes");

    assert_eq!(done.machine, "Devbox");
    assert_eq!(steps, Step::ALL);
    assert!(Step::ALL.iter().all(|step| progress.finished(*step)));
    assert_eq!(status(&home_script, WORKSPACE).as_deref(), Some("archived"));
    assert_eq!(read(&devbox_script).workspaces.len(), 1);
    assert!(other.requests().is_empty(), "{:?}", other.requests());
}

#[test]
fn a_move_in_progress_shows_each_step_and_where_it_stands() {
    for (dark, mode) in [(true, "dark"), (false, "light")] {
        let (home, ..) = pair(with_workspace(), empty());
        let mut harness = settings(&home, dark);
        harness.change(|app| {
            app.screens.settings.machines.flow = Some(Flow {
                id: 1,
                job: Job {
                    workspace: WORKSPACE.to_owned(),
                    source: DaemonId::Local,
                    target: devbox_id(),
                    kind: Kind::Move { stop_agents: false },
                    clone_into: None,
                },
                machine: "Devbox".to_owned(),
                step: Some(Step::Create),
                progress: Progress {
                    sessions_stopped: true,
                    pushed_commit: Some("0123abcdef".to_owned()),
                    ..Progress::default()
                },
                stage: Stage::Running,
                folder: TextEdit::new(""),
            });
            overlay::update(app, Overlay::OpenDialog(FLOW_DIALOG.to_owned()));
        });
        assert!(says(&harness, &copy::moving(WORKSPACE, "Devbox")));
        assert!(says(&harness, copy::STEP_DONE));
        assert!(says(&harness, copy::STEP_RUNNING));
        assert!(says(&harness, copy::STEP_WAITING));
        assert!(harness.has("move-step-4"));
        assert!(harness.snapshot(&format!("machines-move-progress-{mode}")).exists());
        harness.assert_accessible();
    }
}
