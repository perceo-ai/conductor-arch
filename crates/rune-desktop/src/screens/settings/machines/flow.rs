//! Copying a workspace to this computer, and moving one to another machine.
//!
//! The work is `daemon::transfer`, which is core's. This starts it, shows
//! how far it is, and asks the two questions it can come back with: stop the
//! agents that are still working, and where to clone the repository.

use rune::TextEdit;

use super::state::{Flow, Stage};
use super::{FLOW_DIALOG, state_mut};
use crate::daemon::DaemonId;
use crate::daemon::transfer::{self, Done, Failure, Job, Kind, Progress};
use crate::state::AppState;
use crate::strings::machines as copy;
use crate::ui::menu::{Entry, Item};
use crate::ui::overlay::{self, Msg as Overlay};
use crate::ui::prompt::Prompt;
use crate::ui::toast::Toast;
use crate::update as shell;

/// What the person chose in the progress dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    /// Stop the agents still working at the source, then move.
    StopAndMove,
    /// Clone the repository into the folder typed, then carry on.
    CloneAndContinue,
    TryAgain,
    /// Close the dialog. A copy or move still running carries on.
    Hide,
}

/// The copy and move items for `workspace`'s menu, given where the app is
/// and which machines are saved.
#[must_use]
pub fn workspace_entries(app: &AppState, workspace: &str) -> Vec<Entry> {
    let here = app.daemon.identity();
    let mut entries = Vec::new();
    if !here.is_local() {
        let name = workspace.to_owned();
        entries.push(
            Item::new("copy-here", copy::COPY_HERE, move |app| {
                copy_here(app, &name);
            })
            .into(),
        );
        entries.push(move_item(workspace, DaemonId::Local, copy::here()));
    }
    let saved = app.screens.settings.machines.machines.as_ref();
    for machine in saved.iter().flat_map(|machines| &machines.saved) {
        let target = DaemonId::Saved(machine.id.clone());
        if target != here {
            entries.push(move_item(workspace, target, &machine.label));
        }
    }
    entries
}

fn move_item(workspace: &str, target: DaemonId, machine: &str) -> Entry {
    let key = match &target {
        DaemonId::Local => "move-here".to_owned(),
        DaemonId::Saved(id) | DaemonId::EnvPinned(id) => format!("move-to-{id}"),
    };
    let (workspace, machine) = (workspace.to_owned(), machine.to_owned());
    Item::new(&key, &copy::move_to(&machine), move |app| {
        ask_move(app, &workspace, target.clone(), &machine);
    })
    .into()
}

/// Copy `workspace` from the machine the app shows onto this computer, with
/// its latest conversation. The original keeps running.
pub fn copy_here(app: &mut AppState, workspace: &str) {
    let job = Job {
        workspace: workspace.to_owned(),
        source: app.daemon.identity(),
        target: DaemonId::Local,
        kind: Kind::Copy,
        clone_into: None,
    };
    start(app, job, copy::here());
}

/// Ask, then move `workspace` from the machine the app shows to `target`.
pub fn ask_move(app: &mut AppState, workspace: &str, target: DaemonId, machine: &str) {
    let job = Job {
        workspace: workspace.to_owned(),
        source: app.daemon.identity(),
        target,
        kind: Kind::Move { stop_agents: false },
        clone_into: None,
    };
    let name = machine.to_owned();
    let prompt = Prompt::confirm(
        &copy::move_title(workspace, machine),
        &copy::move_detail(machine),
        copy::MOVE_CONFIRM,
        move |app| start(app, job.clone(), &name),
    );
    overlay::ask(app, prompt);
}

fn start(app: &mut AppState, job: Job, machine: &str) {
    let state = state_mut(app);
    let busy = matches!(&state.flow, Some(flow) if flow.stage == Stage::Running);
    // One at a time: show the one under way rather than start a second.
    if !busy {
        state.flows_started += 1;
        state.flow = Some(Flow {
            id: state.flows_started,
            job,
            machine: machine.to_owned(),
            step: None,
            progress: Progress::default(),
            stage: Stage::Running,
            folder: TextEdit::new(""),
        });
    }
    overlay::update(app, Overlay::OpenDialog(FLOW_DIALOG.to_owned()));
    if !busy {
        launch(app);
    }
}

/// A press handler for the progress dialog's buttons.
pub fn choose(choice: Choice) -> impl Fn(&mut AppState) + 'static {
    move |app| chose(app, choice)
}

fn chose(app: &mut AppState, choice: Choice) {
    let Some(flow) = &mut state_mut(app).flow else {
        return;
    };
    match choice {
        Choice::StopAndMove => {
            flow.job.kind = Kind::Move { stop_agents: true };
            launch(app);
        }
        Choice::CloneAndContinue => {
            let folder = flow.folder.text.trim();
            if folder.is_empty() {
                return;
            }
            flow.job.clone_into = Some(folder.to_owned());
            launch(app);
        }
        Choice::TryAgain => launch(app),
        Choice::Hide => {
            if flow.stage != Stage::Running {
                state_mut(app).flow = None;
            }
            overlay::update(app, Overlay::Close(FLOW_DIALOG.to_owned()));
        }
    }
}

/// Run the current flow's job. The wires are pinned to its two machines
/// before the first request, so it ends where it was aimed whatever the app
/// switches to meanwhile, and its outcome is delivered either way.
fn launch(app: &mut AppState) {
    let Some(flow) = &mut state_mut(app).flow else {
        return;
    };
    flow.stage = Stage::Running;
    flow.step = None;
    let (id, job) = (flow.id, flow.job.clone());
    let ui = app.daemon.clone();
    app.daemon.clone().run_pinned(
        move |transport| {
            let mut progress = Progress::default();
            let mut on_step = |step| {
                ui.apply(move |app| {
                    if let Some(flow) = state_mut(app).flow_mut(id) {
                        flow.step = Some(step);
                    }
                });
            };
            let outcome = transfer::run(transport, &job, &mut progress, &mut on_step);
            (job, outcome, progress)
        },
        move |app, (job, outcome, progress)| finished(app, id, &job, outcome, progress),
    );
}

fn finished(
    app: &mut AppState,
    id: u64,
    job: &Job,
    outcome: Result<Done, Failure>,
    progress: Progress,
) {
    let moving = matches!(job.kind, Kind::Move { .. });
    let current = state_mut(app).flow_mut(id).is_some();
    let watched = current && app.overlays.is_open(FLOW_DIALOG);
    match outcome {
        Ok(done) => {
            if current {
                state_mut(app).flow = None;
                overlay::update(app, Overlay::Close(FLOW_DIALOG.to_owned()));
            }
            let message = if moving {
                copy::moved(&job.workspace, &done.machine)
            } else {
                copy::copied(&job.workspace, &done.machine)
            };
            overlay::toast(app, Toast::success(&message));
            shell::update(app, shell::Msg::Refresh);
        }
        Err(failure) => {
            let (stage, reason) = explain(&failure, &job.workspace);
            if let Some(flow) = state_mut(app).flow_mut(id) {
                flow.progress = progress;
                flow.step = None;
                flow.stage = stage;
            }
            // Nobody is looking at the dialog: say it where they are.
            if !watched {
                let title = if moving {
                    copy::not_moved(&job.workspace)
                } else {
                    copy::not_copied(&job.workspace)
                };
                overlay::toast(app, Toast::error(&title).detail(&reason));
            }
        }
    }
}

/// What a failure asks of the person, and the sentence that says so.
fn explain(failure: &Failure, workspace: &str) -> (Stage, String) {
    match failure {
        Failure::AgentsRunning { sessions } => (
            Stage::AgentsRunning(*sessions),
            copy::agents_running(workspace, *sessions),
        ),
        Failure::NoRepository { machine } => (Stage::NoRepository, copy::no_repository(machine)),
        Failure::Stopped(error) => {
            let reason = copy::stopped(error);
            (Stage::Failed(reason.clone()), reason)
        }
        Failure::Daemon(error) => {
            let reason = format!("{error}.");
            (Stage::Failed(reason.clone()), reason)
        }
    }
}
