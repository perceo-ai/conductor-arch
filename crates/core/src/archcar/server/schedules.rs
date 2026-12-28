//! Schedules in the daemon: looks after the runs of [`crate::schedules`] and
//! gives them workspaces, chats and agents.

use super::*;
use crate::schedules::run::{tick, Agent, ChatTarget, Host, Ticked};
use crate::schedules::times::Here;

const SCHEDULE_TICK: Duration = Duration::from_secs(10);

/// How much of a chat's end is read for commands still running.
const ROWS_LOOKED_AT: usize = 60;

/// One look at a time, or two of them could start the same run.
static LOOKING: Mutex<()> = Mutex::new(());

/// Why an agent may not send `request`, if it may not. A schedule spends usage
/// again and again, so only a person says that and when it runs.
pub(super) const fn needs_the_person(request: &ArchcarRequest) -> Option<&'static str> {
    match request {
        ArchcarRequest::CreateSchedule { .. }
        | ArchcarRequest::EditSchedule { .. }
        | ArchcarRequest::DeleteSchedule { .. }
        | ArchcarRequest::RunScheduleNow { .. }
        | ArchcarRequest::SetSchedulePaused { paused: false, .. } => Some(
            "only the person can create, change, delete, run or resume a schedule, in the app or \
             on the command line; others can look at schedules and pause them",
        ),
        _ => None,
    }
}

struct Daemon<'a>(&'a Arc<Mutex<ServerState>>);

impl Daemon<'_> {
    /// Sends a request as the daemon itself, and tells the clients what came
    /// of it.
    fn dispatch(&self, request: ArchcarRequest) -> Result<ArchcarResponse> {
        match dispatch_request(request, self.0) {
            ArchcarResponse::Error { message } => anyhow::bail!(message),
            response => {
                broadcast_inventory_change_for_response(self.0, &response);
                Ok(response)
            }
        }
    }

    /// Whether a command or a sub-agent of the chat goes on without it.
    fn left_something_running(&self, thread_id: i64) -> Result<bool> {
        let request = ArchcarRequest::GetChatProjection {
            thread_id,
            limit: Some(ROWS_LOOKED_AT),
        };
        let ArchcarResponse::ChatProjection {
            items,
            active_subagent_count,
            ..
        } = self.dispatch(request)?
        else {
            return Ok(false);
        };
        Ok(active_subagent_count > 0
            || items
                .iter()
                .any(|item| item.background_task.is_some() && item.status == "running"))
    }

    fn store(&self) -> Result<WorkspaceStore> {
        open_lifecycle_workspace_store(self.0)
    }
}

impl Host for Daemon<'_> {
    fn agent(&self, thread_id: i64) -> Result<Agent> {
        let (db_path, runtime) = {
            let guard = self.0.lock().unwrap();
            let runtime = guard.sessions.values().find_map(|handle| {
                let snapshot = handle.snapshot.lock().ok()?;
                (snapshot.thread_id == thread_id).then_some(snapshot.runtime_state)
            });
            (guard.db_path.clone(), runtime)
        };
        if !ProviderInteractionStore::new(db_path)
            .list(Some(thread_id), true)?
            .is_empty()
        {
            return Ok(Agent::Asking);
        }
        Ok(match runtime {
            None => Agent::Absent,
            Some(
                AgentSessionState::Starting
                | AgentSessionState::Running
                | AgentSessionState::Streaming
                | AgentSessionState::ToolRunning,
            ) => Agent::Busy,
            Some(_) if self.left_something_running(thread_id)? => Agent::Background,
            Some(_) => Agent::Idle,
        })
    }

    fn create_workspace(&self, repository: &str, name: &str) -> Result<String> {
        let request = ArchcarRequest::CreateWorkspaceFromPrompt {
            repository: repository.to_owned(),
            prompt: name.to_owned(),
            name: None,
            branch: None,
            base_ref: None,
        };
        match self.dispatch(request)? {
            ArchcarResponse::WorkspaceCreated { name, .. } => Ok(name),
            other => anyhow::bail!("no workspace: {}", archcar_response_summary(&other)),
        }
    }

    fn create_chat(&self, workspace: &str, provider: &str, title: &str) -> Result<i64> {
        let request = ArchcarRequest::CreateChatThread {
            workspace: workspace.to_owned(),
            provider: provider.to_owned(),
            title: title.to_owned(),
        };
        match self.dispatch(request)? {
            ArchcarResponse::ChatThreadCreated { thread } => Ok(thread.id),
            other => anyhow::bail!("no chat: {}", archcar_response_summary(&other)),
        }
    }

    fn send(&self, chat: &ChatTarget, text: String, shown: &str) -> Result<()> {
        let kind = SessionKind::new(&chat.provider);
        self.dispatch(ArchcarRequest::EnsureChatThreadSession {
            workspace: chat.workspace.clone(),
            thread_id: chat.thread_id,
            kind,
            harness: chat
                .model
                .clone()
                .map(|model| crate::workspace::SessionHarnessOptions {
                    model: Some(model),
                    ..Default::default()
                }),
        })?;
        self.dispatch(ArchcarRequest::QueueChatInput {
            thread_id: chat.thread_id,
            input: text,
            visible_input: Some(shown.to_owned()),
            kind: crate::archcar::protocol::ArchcarInputKind::User,
            session_kind: kind,
            verbatim: true,
            // Nobody is there to say that a stopped chat should go on.
            from_agent: true,
        })?;
        Ok(())
    }

    fn open_pull_request(&self, workspace: &str, title: &str) -> Result<()> {
        let store = self.store()?;
        if store.pull_request(workspace)?.is_some() {
            // The agent opened one itself.
            store.push_branch(workspace)?;
        } else {
            store.hand_in_as_pull_request(workspace, title, true)?;
        }
        Ok(())
    }

    fn stop(&self, thread_id: i64) -> Result<()> {
        // Why the chat had stopped before is over as well.
        broadcast(
            &mut self.0.lock().unwrap(),
            ArchcarEvent::ChatStopChanged { thread_id },
        );
        shutdown_managed_sessions_where(self.0, "a scheduled run took too long", |snapshot| {
            snapshot.thread_id == thread_id
        })
    }

    fn put_away(&self, workspace: &str, remove: bool) -> Result<()> {
        if !remove {
            return self
                .dispatch(ArchcarRequest::ArchiveWorkspace {
                    workspace: workspace.to_owned(),
                    remove_worktree: false,
                })
                .map(drop);
        }
        stop_workspace_managed_sessions(self.0, workspace)?;
        let removed = self.store()?.discard(workspace)?;
        forget_workspace_git_facts(self.0, workspace);
        broadcast_inventory_change_for_response(
            self.0,
            &ArchcarResponse::WorkspaceUpdated { name: removed.name },
        );
        Ok(())
    }
}

fn look(state: &Arc<Mutex<ServerState>>, settled: bool) -> Result<()> {
    let _looking = LOOKING.lock().unwrap_or_else(|err| err.into_inner());
    refresh_session_workspace_names(state);
    let (db_path, logs_dir) = {
        let guard = state.lock().unwrap();
        (guard.db_path.clone(), guard.logs_dir.clone())
    };
    let Ticked { changed, paused } = tick(
        &WorkspaceStore::open_app_with_logs(&db_path, &logs_dir)?,
        &Daemon(state),
        &Here::new()?,
        crate::turn_stop::epoch_now(),
        settled,
    )?;
    let mut guard = state.lock().unwrap();
    if changed {
        broadcast(&mut guard, ArchcarEvent::SchedulesChanged {});
    }
    for schedule in paused {
        info!(schedule = schedule.id, why = ?schedule.paused_because, "a schedule paused itself");
        broadcast(&mut guard, ArchcarEvent::SchedulePausedItself { schedule });
    }
    Ok(())
}

pub(super) fn spawn_supervisor(state: &Arc<Mutex<ServerState>>, shutdown: Arc<AtomicBool>) {
    // Before any look, and before a person can ask for a run.
    let db_path = state.lock().unwrap().db_path.clone();
    match WorkspaceStore::open_app(&db_path)
        .and_then(|store| store.give_up_half_started_schedule_runs(crate::turn_stop::epoch_now()))
    {
        Ok(0) => {}
        Ok(lost) => warn!(lost, "scheduled runs were lost while they were starting"),
        Err(err) => {
            error!(error = %format!("{err:#}"), "could not look at the schedules; none runs until the next start");
            return;
        }
    }
    let state = Arc::clone(state);
    std::thread::spawn(move || {
        let mut wake = WakeWatch::new(crate::turn_stop::epoch_now(), Instant::now());
        while !shutdown.load(Ordering::SeqCst) {
            std::thread::sleep(SCHEDULE_TICK);
            if shutdown.load(Ordering::SeqCst) || state.lock().unwrap().shutting_down {
                break;
            }
            let _in_flight = InFlight::enter();
            let settled = wake.settled(crate::turn_stop::epoch_now(), Instant::now());
            if let Err(err) = look(&state, settled) {
                warn!(error = %format!("{err:#}"), "could not look after the schedules");
            }
        }
    });
}

/// Answers a request about schedules.
pub(super) fn answer(state: &Arc<Mutex<ServerState>>, request: &ArchcarRequest) -> ArchcarResponse {
    let now = crate::turn_stop::epoch_now();
    let mut changed = true;
    let response = with_store(state, |store| {
        let one = |schedule| ArchcarResponse::Schedule { schedule };
        Ok(match request {
            ArchcarRequest::ListSchedules => {
                changed = false;
                ArchcarResponse::Schedules {
                    schedules: store.schedules()?,
                }
            }
            ArchcarRequest::GetScheduleRuns { schedule_id, limit } => {
                changed = false;
                ArchcarResponse::ScheduleRuns {
                    schedule_id: *schedule_id,
                    runs: store.schedule_runs(*schedule_id, *limit)?,
                }
            }
            ArchcarRequest::CreateSchedule { spec } => {
                one(store.create_schedule(spec.clone(), now)?)
            }
            ArchcarRequest::EditSchedule { schedule_id, spec } => {
                one(store.edit_schedule(*schedule_id, spec.clone(), now)?)
            }
            ArchcarRequest::RunScheduleNow { schedule_id } => {
                one(store.run_schedule_now(*schedule_id, now)?)
            }
            ArchcarRequest::DeleteSchedule { schedule_id } => {
                store.delete_schedule(*schedule_id)?;
                ArchcarResponse::Schedules {
                    schedules: store.schedules()?,
                }
            }
            ArchcarRequest::SetSchedulePaused {
                schedule_id,
                paused,
            } => {
                store.set_schedule_paused(*schedule_id, *paused, now)?;
                ArchcarResponse::Schedules {
                    schedules: store.schedules()?,
                }
            }
            other => anyhow::bail!("not about schedules: {}", archcar_request_summary(other)),
        })
    });
    if changed && !matches!(response, ArchcarResponse::Error { .. }) {
        broadcast(
            &mut state.lock().unwrap(),
            ArchcarEvent::SchedulesChanged {},
        );
    }
    response
}
