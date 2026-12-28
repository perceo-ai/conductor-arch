//! Starting a workspace at once: it is recorded, with its first chat and
//! message, before anything slow happens. Fetching the base, checking out the
//! files and the setup script follow, and the message waits for them.

use std::collections::HashMap;
use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::archcar::protocol::ArchcarInputKind;
use crate::session_kind::SessionKind;
use crate::workspace::{CreateWorkspace, SessionHarnessOptions, Workspace, WorkspaceStore};

/// What a chat is called until it is named after its first message.
const CHAT_TITLE: &str = "New chat";
/// How long a request that came twice waits for the first to be recorded.
const RECORDING: Duration = Duration::from_secs(20);
const LOOK_GAP: Duration = Duration::from_millis(50);

/// The message a new workspace starts with, and who gets it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceFirstMessage {
    pub text: String,
    pub kind: SessionKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
}

/// What stands between a new workspace and its first message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "step", rename_all = "snake_case")]
pub enum WorkspacePreparing {
    /// Its branch and files are being made.
    Creating,
    /// Its setup script runs.
    SettingUp,
    /// It could not be made. `reason` is withheld from guests.
    Failed {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reason: Option<String>,
        /// Its files are there, and only a later step failed: work in it can
        /// begin with another message.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        has_files: bool,
    },
}

/// A workspace to start at once.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceStart {
    pub input: CreateWorkspace,
    pub first_message: Option<WorkspaceFirstMessage>,
    /// Names the request, so that sending it again starts nothing new.
    pub request_id: Option<String>,
}

/// A workspace that is recorded, with the chat its first message is in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartedWorkspace {
    pub name: String,
    pub thread_id: Option<i64>,
}

/// A name for one request to start a workspace.
#[must_use]
pub fn new_request_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

/// What came of an earlier request of the same name.
enum Earlier {
    Nothing,
    BeingRecorded,
    Recorded(StartedWorkspace),
}

/// A setup script holds a chat that had no agent when the script started.
/// Later messages were always sent while a setup script ran again, and still
/// are; opening a chat during setup starts an agent, but releases nothing.
const SETUP_HOLDS: &str = "
    EXISTS (SELECT 1 FROM processes setup
            WHERE setup.workspace_id = w.id AND setup.kind = 'setup' AND setup.status = 'running'
              AND NOT EXISTS (SELECT 1 FROM processes session
                              WHERE session.chat_thread_id = t.id AND session.kind = 'session'
                                AND session.id < setup.id))";

/// A workspace that failed after its files were made holds the messages from
/// before that: they were written for one that is ready. Writing another
/// says to go ahead.
const LATE_FAILURE_HOLDS: &str = "
    w.status = 'failed'
    AND NOT EXISTS (SELECT 1 FROM processes session
                    WHERE session.chat_thread_id = t.id AND session.kind = 'session')
    AND COALESCE((SELECT MAX(CAST(message.created_at AS INTEGER)) FROM chat_queued_inputs message
                  WHERE message.thread_id = t.id)
                 <= (SELECT MAX(CAST(created_at AS INTEGER)) FROM workspace_timeline
                     WHERE workspace_id = w.id AND kind = 'workspace.create_failed'), 0)";

/// One that failed late has its folder, and people do work in it.
fn not_made(status: &str, path: &str) -> bool {
    status == "creating" || (status == "failed" && !Path::new(path).exists())
}

impl WorkspaceStore {
    /// Record a workspace with its first chat and message, all or nothing,
    /// tell `recorded`, and then make it. A request that was recorded before
    /// only tells `recorded` what it came to, and returns nothing.
    pub fn start_workspace(
        &self,
        start: &WorkspaceStart,
        recorded: impl FnOnce(StartedWorkspace),
    ) -> Result<Option<Workspace>> {
        let request = start.request_id.as_deref();
        let limit = Instant::now() + RECORDING;
        let (job_id, _claim) = loop {
            match self.earlier_start(request)? {
                Earlier::Recorded(workspace) => {
                    recorded(workspace);
                    return Ok(None);
                }
                Earlier::BeingRecorded => {
                    anyhow::ensure!(
                        Instant::now() < limit,
                        "The workspace is still being created. Try again in a moment."
                    );
                    thread::sleep(LOOK_GAP);
                }
                Earlier::Nothing => {
                    let (input, message) = (start.input.clone(), start.first_message.clone());
                    if let Some(job) = self.insert_start_job(input, message, request)? {
                        break job;
                    }
                }
            }
        };
        self.execute_create_lifecycle_job(job_id, |workspace| {
            recorded(StartedWorkspace {
                name: workspace.name.clone(),
                thread_id: self.first_chat(job_id),
            });
        })
        .map(Some)
    }

    fn earlier_start(&self, request_id: Option<&str>) -> Result<Earlier> {
        let Some(request_id) = request_id else {
            return Ok(Earlier::Nothing);
        };
        let job = self
            .conn
            .query_row(
                "SELECT j.status, j.thread_id, w.name, j.id
                 FROM workspace_lifecycle_jobs j LEFT JOIN workspaces w ON w.id = j.workspace_id
                 WHERE j.request_id = ?1",
                [request_id],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, Option<i64>>(1)?,
                        row.get::<_, Option<String>>(2)?,
                        row.get::<_, i64>(3)?,
                    ))
                },
            )
            .optional()
            .context("look for an earlier request")?;
        Ok(match job {
            None => Earlier::Nothing,
            Some((_, thread_id, Some(name), _)) => {
                Earlier::Recorded(StartedWorkspace { name, thread_id })
            }
            // Whoever recovers the job records it, message and all.
            Some((status, _, None, _)) if status == "queued" || status == "running" => {
                Earlier::BeingRecorded
            }
            // It failed before anything was recorded: this is a new try. Only
            // that job gives up the name: another try may have it by now.
            Some((.., job_id)) => {
                self.conn.execute(
                    "UPDATE workspace_lifecycle_jobs SET request_id = NULL WHERE id = ?1",
                    [job_id],
                )?;
                Earlier::Nothing
            }
        })
    }

    fn first_chat(&self, job_id: i64) -> Option<i64> {
        self.conn
            .query_row(
                "SELECT thread_id FROM workspace_lifecycle_jobs WHERE id = ?1",
                [job_id],
                |row| row.get(0),
            )
            .ok()
            .flatten()
    }

    /// The chat and its message, queued. The queue holds it until the
    /// workspace is ready, also across a restart.
    pub(crate) fn open_first_chat(
        &self,
        job_id: i64,
        workspace: &Workspace,
        message: &WorkspaceFirstMessage,
    ) -> Result<()> {
        anyhow::ensure!(
            crate::archcar::harness::managed_harness_for_kind(message.kind).is_some(),
            "{} does not take messages from a queue",
            message.kind.display_name()
        );
        // Asked before context is added, which is never blank.
        anyhow::ensure!(
            !message.text.trim().is_empty(),
            "The first message is empty."
        );
        let harness = SessionHarnessOptions {
            model: message.model.clone(),
            ..SessionHarnessOptions::default()
        };
        let thread = self.create_chat_thread(
            &workspace.name,
            message.kind.as_str(),
            CHAT_TITLE,
            harness.metadata().as_deref(),
        )?;
        let decorated = self.decorate_chat_input(thread.id, &message.text)?;
        let (line, asked) = crate::message_sender::split(&message.text);
        let visible = (decorated.is_some() || line.is_some()).then_some(asked);
        self.enqueue_chat_input(
            thread.id,
            decorated.as_deref().unwrap_or(&message.text),
            visible,
            ArchcarInputKind::User,
            message.kind,
        )
        .context("queue the first message")?;
        self.conn.execute(
            "UPDATE workspace_lifecycle_jobs SET thread_id = ?1 WHERE id = ?2",
            params![thread.id, job_id],
        )?;
        Ok(())
    }

    /// Whether messages for the chat stay queued because its workspace is
    /// still being made, or could not be.
    pub fn chat_waits_for_workspace(&self, thread_id: i64) -> Result<bool> {
        let state = self
            .conn
            .query_row(
                &format!(
                    "SELECT w.status, w.path, ({SETUP_HOLDS}) OR ({LATE_FAILURE_HOLDS})
                     FROM chat_threads t JOIN workspaces w ON w.id = t.workspace_id
                     WHERE t.id = ?1"
                ),
                [thread_id],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, bool>(2)?,
                    ))
                },
            )
            .optional()
            .context("read whether the workspace is ready")?;
        Ok(state.is_some_and(|(status, path, held)| held || not_made(&status, &path)))
    }

    /// Whether the workspace has no folder to work in yet.
    pub fn workspace_is_unmade(&self, name: &str) -> Result<bool> {
        let state = self
            .conn
            .query_row(
                "SELECT status, path FROM workspaces WHERE name = ?1",
                [name],
                |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
            )
            .optional()
            .context("read whether the workspace is made")?;
        Ok(state.is_some_and(|(status, path)| not_made(&status, &path)))
    }

    /// The workspaces that are not ready yet, by id.
    pub fn workspaces_preparing(&self) -> Result<HashMap<i64, WorkspacePreparing>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT w.id, w.status,
                    (SELECT summary FROM workspace_timeline
                     WHERE workspace_id = w.id AND kind = 'workspace.create_failed'
                     ORDER BY id DESC LIMIT 1),
                    w.path,
                    EXISTS (SELECT 1 FROM chat_queued_inputs q
                            JOIN chat_threads t ON t.id = q.thread_id
                            WHERE t.workspace_id = w.id AND {LATE_FAILURE_HOLDS})
             FROM workspaces w
             WHERE w.status IN ('creating', 'failed')
                OR (w.status = 'active'
                    AND EXISTS (SELECT 1 FROM chat_queued_inputs q
                                JOIN chat_threads t ON t.id = q.thread_id
                                WHERE t.workspace_id = w.id AND {SETUP_HOLDS}))"
        ))?;
        let rows = stmt.query_map([], |row| {
            let status: String = row.get(1)?;
            let preparing = match status.as_str() {
                "creating" => WorkspacePreparing::Creating,
                "failed" => {
                    let has_files = !not_made(&status, &row.get::<_, String>(3)?);
                    // With its files and nothing waiting, it is a workspace
                    // like any other.
                    if has_files && !row.get::<_, bool>(4)? {
                        return Ok(None);
                    }
                    WorkspacePreparing::Failed {
                        reason: row.get(2)?,
                        has_files,
                    }
                }
                _ => WorkspacePreparing::SettingUp,
            };
            Ok(Some((row.get(0)?, preparing)))
        })?;
        rows.filter_map(rusqlite::Result::transpose)
            .collect::<rusqlite::Result<_>>()
            .context("list workspaces that are not ready")
    }

    /// Whether somebody still works on the workspace: it is being made, or
    /// its setup script runs.
    pub fn workspace_settles(&self, workspace_id: i64) -> Result<bool> {
        self.conn
            .query_row(
                "SELECT EXISTS (SELECT 1 FROM workspaces WHERE id = ?1 AND status = 'creating')
                     OR EXISTS (SELECT 1 FROM processes
                                WHERE workspace_id = ?1 AND kind = 'setup' AND status = 'running')",
                [workspace_id],
                |row| row.get(0),
            )
            .context("read whether the workspace is ready")
    }

    pub(crate) fn workspace_failed(&self, workspace_id: i64) -> Result<bool> {
        self.conn
            .query_row(
                "SELECT EXISTS (SELECT 1 FROM workspaces WHERE id = ?1 AND status = 'failed')",
                [workspace_id],
                |row| row.get(0),
            )
            .context("read whether the workspace could be made")
    }

    /// The setup scripts recorded as running whose process is gone.
    pub(crate) fn dead_setups(&self, workspace_id: i64) -> Result<Vec<i64>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, pid FROM processes
             WHERE workspace_id = ?1 AND kind = 'setup' AND status = 'running'",
        )?;
        let running = stmt
            .query_map([workspace_id], |row| {
                Ok((row.get(0)?, row.get::<_, u32>(1)?))
            })?
            .collect::<rusqlite::Result<Vec<(i64, u32)>>>()
            .context("list the setup scripts that run")?;
        Ok(running
            .into_iter()
            .filter(|(_, pid)| !crate::platform::process_alive(*pid))
            .map(|(id, _)| id)
            .collect())
    }

    /// Record the end of a script nobody else is left to record.
    pub(crate) fn end_dead_setup(&self, process_id: i64) -> Result<()> {
        self.conn.execute(
            "UPDATE processes SET status = 'exited', ended_at = ?1
             WHERE id = ?2 AND status = 'running'",
            params![
                crate::update_check::now_epoch_seconds().to_string(),
                process_id
            ],
        )?;
        Ok(())
    }

    /// The chats of a workspace that have messages waiting.
    pub(crate) fn chats_with_queue(&self, workspace_id: i64) -> Result<Vec<i64>> {
        let mut stmt = self.conn.prepare(
            "SELECT DISTINCT q.thread_id FROM chat_queued_inputs q
             JOIN chat_threads t ON t.id = q.thread_id
             WHERE t.workspace_id = ?1 ORDER BY q.thread_id",
        )?;
        let chats = stmt
            .query_map([workspace_id], |row| row.get(0))?
            .collect::<rusqlite::Result<_>>()
            .context("list the chats that wait")?;
        Ok(chats)
    }
}
