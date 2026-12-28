//! "Ship it" in the daemon: looks after the runs of [`crate::ship::run`] and
//! gives them the agent of their chat.

use super::*;
use crate::ship::drive::{advance, Agent, Host};
use crate::ship::run::{ShipRun, StartedBy};
use crate::ship::NextStep;

/// Every look asks GitHub once per run.
const SHIP_TICK: Duration = Duration::from_secs(20);

/// One look at a time, or two of them could act on the same answer.
static LOOKING: Mutex<()> = Mutex::new(());

struct Daemon<'a>(&'a Arc<Mutex<ServerState>>);

impl Host for Daemon<'_> {
    fn agent(&self, run: &ShipRun) -> Result<Agent> {
        let db_path = self.0.lock().unwrap().db_path.clone();
        let questions =
            ProviderInteractionStore::new(db_path.clone()).list(Some(run.thread_id), true)?;
        if !questions.is_empty() {
            return Ok(Agent::Asking);
        }
        let waiting = !WorkspaceStore::open_app(&db_path)?
            .list_queued_chat_inputs(run.thread_id)?
            .is_empty();
        // Another chat of the workspace may be changing the same files.
        Ok(
            if waiting || busy_agent_workspaces(self.0).contains(&run.workspace) {
                Agent::Busy
            } else {
                Agent::Idle
            },
        )
    }

    fn ask(&self, run: &ShipRun, label: &str, prompt: String) -> Result<()> {
        let db_path = self.0.lock().unwrap().db_path.clone();
        let thread = WorkspaceStore::open_app(&db_path)?.get_chat_thread_record(run.thread_id)?;
        let kind = SessionKind::new(&thread.provider);
        for request in [
            ArchcarRequest::EnsureChatThreadSession {
                workspace: run.workspace.clone(),
                thread_id: run.thread_id,
                kind,
                harness: None,
            },
            ArchcarRequest::QueueChatInput {
                thread_id: run.thread_id,
                input: crate::message_sender::Sender::Automatic.mark(&prompt),
                visible_input: Some(label.to_owned()),
                kind: crate::archcar::protocol::ArchcarInputKind::User,
                session_kind: kind,
                verbatim: true,
                from_agent: true,
            },
        ] {
            if let ArchcarResponse::Error { message } = dispatch_request(request, self.0) {
                anyhow::bail!("could not ask the agent: {message}");
            }
        }
        Ok(())
    }
}

fn announce(state: &Arc<Mutex<ServerState>>, run: ShipRun) {
    broadcast(
        &mut state.lock().unwrap(),
        ArchcarEvent::ShipRunChanged { run },
    );
}

/// Takes every run one step further.
fn tick(state: &Arc<Mutex<ServerState>>) -> Result<()> {
    let _looking = LOOKING.lock().unwrap_or_else(|err| err.into_inner());
    refresh_session_workspace_names(state);
    let (db_path, logs_dir) = {
        let guard = state.lock().unwrap();
        (guard.db_path.clone(), guard.logs_dir.clone())
    };
    let store = WorkspaceStore::open_app_with_logs(&db_path, &logs_dir)?;
    for run in store.working_ship_runs()? {
        if state.lock().unwrap().shutting_down {
            break;
        }
        let workspace = run.workspace.clone();
        match advance(&store, &Daemon(state), run, crate::turn_stop::epoch_now()) {
            Ok(Some(run)) => {
                info!(workspace = %run.workspace, state = ?run.state, note = %run.note, "ship run moved");
                announce(state, run);
            }
            Ok(None) => {}
            Err(err) => {
                warn!(%workspace, error = %format!("{err:#}"), "could not go on shipping");
            }
        }
    }
    Ok(())
}

pub(super) fn spawn_supervisor(state: &Arc<Mutex<ServerState>>, shutdown: Arc<AtomicBool>) {
    let state = Arc::clone(state);
    std::thread::spawn(move || {
        while !shutdown.load(Ordering::SeqCst) {
            std::thread::sleep(SHIP_TICK);
            if shutdown.load(Ordering::SeqCst) || state.lock().unwrap().shutting_down {
                break;
            }
            look_now(&state);
        }
    });
}

fn look_now(state: &Arc<Mutex<ServerState>>) {
    let _in_flight = InFlight::enter();
    if let Err(err) = tick(state) {
        warn!(error = %format!("{err:#}"), "could not look after the branches being shipped");
    }
}

/// Ships through `thread_id`, or the chat of an agent used last.
pub(super) fn start(
    state: &Arc<Mutex<ServerState>>,
    workspace: &str,
    thread_id: Option<i64>,
    without_review_bot: bool,
    started_by: StartedBy,
) -> ArchcarResponse {
    let response = with_store(state, |store| {
        let has_agent =
            |provider: &str| managed_harness_for_kind(SessionKind::new(provider)).is_some();
        let chat = store
            .list_chat_threads(workspace)?
            .into_iter()
            .filter(|chat| chat.archived_at.is_none() && has_agent(&chat.provider))
            .find(|chat| thread_id.is_none_or(|id| chat.id == id))
            .context("There is no open chat with an agent that could ship this branch")?;
        let now = crate::turn_stop::epoch_now();
        if without_review_bot {
            // Before the start: a refusal must not leave a run behind.
            anyhow::ensure!(
                store.pull_request(workspace)?.is_some(),
                "There is no pull request yet that could go on without its automatic review"
            );
        }
        let mut run = store.start_ship_run(workspace, chat.id, started_by, now)?;
        if without_review_bot {
            run = store.ship_without_review_bot(workspace, now)?;
        }
        Ok(ArchcarResponse::ShipRun {
            workspace: workspace.to_owned(),
            run: Some(run),
        })
    });
    if let ArchcarResponse::ShipRun { run: Some(run), .. } = &response {
        announce(state, run.clone());
        let state = Arc::clone(state);
        std::thread::spawn(move || look_now(&state));
    }
    response
}

/// Does `step` for the person who saw it on the button.
pub(super) fn take_step(
    state: &Arc<Mutex<ServerState>>,
    workspace: &str,
    step: &NextStep,
) -> ArchcarResponse {
    with_store(state, |store| {
        let next = store.take_ship_step(workspace, step)?;
        Ok(ArchcarResponse::NextShipStep {
            workspace: workspace.to_owned(),
            text: next.describe(),
            step: next,
        })
    })
}

/// Ends the run. The agent finishes what it is at, as after any message.
pub(super) fn stop(state: &Arc<Mutex<ServerState>>, workspace: &str) -> ArchcarResponse {
    let response = with_store(state, |store| {
        store.stop_ship_run(workspace, crate::turn_stop::epoch_now())?;
        latest(store, workspace)
    });
    if let ArchcarResponse::ShipRun { run: Some(run), .. } = &response {
        announce(state, run.clone());
    }
    response
}

pub(super) fn latest(store: &WorkspaceStore, workspace: &str) -> Result<ArchcarResponse> {
    Ok(ArchcarResponse::ShipRun {
        workspace: workspace.to_owned(),
        run: store.latest_ship_run(workspace)?,
    })
}
