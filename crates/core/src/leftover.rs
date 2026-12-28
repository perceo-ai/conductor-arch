//! Agents that outlived the service that started them, which happens when it
//! was killed: nothing can talk to such an agent any more, but it goes on
//! working. It is ended only when its process id, the moment it started and
//! the mark it was given all match what was saved. Anything less leaves it
//! alone, and its chat gets no second agent beside it.

use anyhow::{Context, Result};
use rusqlite::params;

use crate::workspace::{JobClaim, SessionLaunch, WorkspaceStore};

/// The variable that carries the mark. What the agent starts inherits it, so
/// alone it does not name the agent.
const MARK: &str = "ARCHDUCTOR_SESSION_MARK";

const GRACE: std::time::Duration = std::time::Duration::from_secs(2);

/// Gives the agent of `launch` a mark of its own.
pub(crate) fn mark(launch: &mut SessionLaunch) {
    launch.env.retain(|(name, _)| name != MARK);
    let mark = uuid::Uuid::new_v4().simple().to_string();
    launch.env.push((MARK.to_owned(), mark.into()));
}

/// The system's processes, so that tests need none.
pub(crate) trait Processes: Sync {
    fn alive(&self, pid: u32) -> bool;
    /// Names the process at `pid` together with the id, or `None` if that
    /// cannot be read.
    fn start(&self, pid: u32) -> Option<i64>;
    /// When the computer was started, in seconds since 1970.
    fn booted(&self) -> Option<i64>;
    /// Whether `pid` was started with `name=value` in its environment, or
    /// `None` if that cannot be read.
    fn carries(&self, pid: u32, name: &str, value: &str) -> Option<bool>;
    /// Ends `pid` and what it started, if it is still `sure` once they are
    /// known. Returns whether all are gone.
    fn end(&self, pid: u32, sure: &dyn Fn() -> bool) -> bool;
}

pub(crate) struct System;

impl Processes for System {
    fn alive(&self, pid: u32) -> bool {
        crate::platform::process_alive(pid)
    }
    fn start(&self, pid: u32) -> Option<i64> {
        crate::platform::process_start_time(pid).and_then(|start| i64::try_from(start).ok())
    }
    fn booted(&self) -> Option<i64> {
        crate::platform::booted_at()
    }
    fn carries(&self, pid: u32, name: &str, value: &str) -> Option<bool> {
        crate::platform::process_has_env(pid, name, value)
    }
    fn end(&self, pid: u32, sure: &dyn Fn() -> bool) -> bool {
        crate::platform::kill_process_tree_if(pid, GRACE, sure)
            .survivors
            .is_empty()
    }
}

/// What was saved about the process of a session.
#[derive(Clone, Debug, Default)]
pub(crate) struct Saved {
    pub pid: u32,
    pub start: Option<i64>,
    pub mark: Option<String>,
    pub service: Option<SavedService>,
    /// When the row was written, in seconds since 1970.
    pub written_at: Option<i64>,
}

/// The service that started an agent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SavedService {
    pub pid: u32,
    pub start: Option<i64>,
    /// Names its run of the program: an update replaces that in place, and id
    /// and start stay.
    pub run: Option<String>,
}

impl SavedService {
    fn this() -> Self {
        let pid = std::process::id();
        Self {
            pid,
            start: System.start(pid),
            run: Some(JobClaim::image().to_owned()),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Settled {
    /// The agent is gone, or was ended now.
    Gone,
    /// It may still be at work.
    Left,
}

#[derive(Debug, PartialEq, Eq)]
enum Found {
    Gone,
    Ours,
    Unclear,
}

fn look(saved: &Saved, system: &dyn Processes) -> Found {
    if !system.alive(saved.pid) {
        return Found::Gone;
    }
    match (saved.start, system.start(saved.pid)) {
        // The id was given to another program.
        (Some(saved), Some(now)) if saved != now => return Found::Gone,
        (Some(_), Some(_)) => {}
        (Some(_), None) => return Found::Unclear,
        // Saved by a version that could not read it. Nothing outlives a
        // restart of the computer.
        (None, _) => {
            let before_boot = system
                .booted()
                .zip(saved.written_at)
                .is_some_and(|(booted, written)| written < booted);
            return if before_boot {
                Found::Gone
            } else {
                Found::Unclear
            };
        }
    }
    match &saved.mark {
        Some(mark) if system.carries(saved.pid, MARK, mark) == Some(true) => Found::Ours,
        _ => Found::Unclear,
    }
}

/// Whether the program at a saved id is the one that was saved, for a process
/// somebody asks to stop. False if that one has ended, and an error if it
/// cannot be told: a start that was never saved, or cannot be read, says
/// nothing, so the program must not be stopped.
pub(crate) fn may_be_stopped(saved: &Saved, system: &dyn Processes) -> Result<bool> {
    if look(saved, system) == Found::Gone {
        return Ok(false);
    }
    anyhow::ensure!(
        saved.start.is_some() && saved.start == system.start(saved.pid),
        "process {} may be another program by now, so it was not stopped. If it is the one you \
         mean, end it yourself, or restart the computer, and try again",
        saved.pid
    );
    Ok(true)
}

/// Whether the service that started the agent is the one asking, or still runs
/// beside it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Service {
    Over,
    Asking,
    Running,
}

fn service(saved: &Saved, system: &dyn Processes) -> Service {
    let Some(service) = &saved.service else {
        return Service::Over;
    };
    if service.run.as_deref() == Some(JobClaim::image()) {
        return Service::Asking;
    }
    // The program that ran in this process before an update.
    if service.pid == std::process::id() {
        return Service::Over;
    }
    let now = system.start(service.pid);
    let another = service.start.is_some() && now.is_some() && service.start != now;
    if !another && system.alive(service.pid) {
        Service::Running
    } else {
        Service::Over
    }
}

/// Ends the agent of a session that no service looks after any more. The
/// caller knows that this service does not.
pub(crate) fn settle(saved: &Saved, system: &dyn Processes) -> Settled {
    match look(saved, system) {
        Found::Gone => Settled::Gone,
        Found::Unclear => Settled::Left,
        Found::Ours if service(saved, system) == Service::Running => Settled::Left,
        Found::Ours => {
            if system.end(saved.pid, &|| look(saved, system) == Found::Ours) {
                Settled::Gone
            } else {
                Settled::Left
            }
        }
    }
}

/// What a chat says about an agent that was left alone.
pub(crate) fn notice(pid: u32) -> String {
    format!(
        "An agent from before may still be at work in this chat (process {pid}). It could not be \
         ended safely, so it was left alone. The chat gets a new agent once that process has \
         ended: end it yourself, or restart the computer."
    )
}

impl WorkspaceStore {
    /// Saves by what the agent of `launch` and its service are known again.
    pub(crate) fn save_session_mark(&self, process_id: i64, launch: &SessionLaunch) -> Result<()> {
        let Some(mark) = launch.env_value(MARK) else {
            return Ok(());
        };
        let service = SavedService::this();
        self.conn.execute(
            "UPDATE processes SET mark = ?2, service_pid = ?3, service_start_time = ?4,
                    service_run = ?5
              WHERE id = ?1",
            params![process_id, mark, service.pid, service.start, service.run],
        )?;
        Ok(())
    }

    pub(crate) fn saved_session(&self, process_id: i64) -> Result<Saved> {
        self.conn
            .query_row(
                "SELECT pid, pid_start_time, mark, service_pid, service_start_time, started_at,
                        service_run
                   FROM processes WHERE id = ?1",
                [process_id],
                |row| {
                    let service: Option<u32> = row.get(3)?;
                    let (start, run) = (row.get(4)?, row.get(6)?);
                    let written_at: String = row.get(5)?;
                    Ok(Saved {
                        pid: row.get(0)?,
                        start: row.get(1)?,
                        mark: row.get(2)?,
                        service: service.map(|pid| SavedService { pid, start, run }),
                        written_at: written_at.parse().ok(),
                    })
                },
            )
            .with_context(|| format!("load what is known of session {process_id}"))
    }

    /// Refuses a new agent for a chat while one from an earlier service may
    /// still be at work in it.
    pub(crate) fn ensure_no_leftover_agent(
        &self,
        thread_id: i64,
        system: &dyn Processes,
    ) -> Result<()> {
        for process in self.list_thread_processes(thread_id)? {
            if process.status != crate::workspace::ProcessStatus::Running
                || !self.owns_process_log_path(&process.log_path)
            {
                continue;
            }
            let saved = self.saved_session(process.id)?;
            // The agents of this service end in their own way.
            if service(&saved, system) == Service::Asking {
                continue;
            }
            anyhow::ensure!(settle(&saved, system) == Settled::Gone, notice(process.pid));
            self.mark_session_process_exited(process.id, None)?;
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "leftover_tests.rs"]
mod tests;
