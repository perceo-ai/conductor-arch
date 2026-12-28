//! What an Archductor did lately, for the person looking at it.
//!
//! An Archductor acts through the MCP tools and the `archductor` command
//! line. Both mark their requests with its id (see
//! [`crate::archductors::acting_archductor`]), and the daemon notes each one
//! that changed something and succeeded. Reading, and anything that failed,
//! is not an action. Only the latest few of each Archductor are kept.

use anyhow::Result;
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::archcar::protocol::{ArchcarInputKind, ArchcarRequest, ArchcarResponse};
use crate::archductors::is_home_workspace;
use crate::ship::run::ShipState;
use crate::workspace::{timestamp, WorkspaceStore};

/// How many actions are told when nobody says how many.
pub const SHOWN: usize = 5;
/// How many actions of one Archductor are kept.
const KEPT: usize = 50;
/// How much of a message is kept, in characters.
const DETAIL_CHARS: usize = 140;

pub(crate) const SCHEMA: &str = "
    -- The workspace and the chat are plain ids, not references: an action
    -- outlives what it was done to. An id can be handed out again after a
    -- delete, so a reader also compares the times (see `latest`).
    CREATE TABLE IF NOT EXISTS archductor_actions (
      id INTEGER PRIMARY KEY,
      archductor_id INTEGER NOT NULL,
      kind TEXT NOT NULL,
      workspace_id INTEGER,
      workspace_name TEXT,
      thread_id INTEGER,
      chat_title TEXT,
      detail TEXT,
      created_at TEXT NOT NULL
    );

    CREATE INDEX IF NOT EXISTS idx_archductor_actions_archductor
      ON archductor_actions(archductor_id, id);
";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ArchductorActionKind {
    SentMessage,
    CreatedWorkspace,
    RenamedWorkspace,
    ArchivedWorkspace,
    RestoredWorkspace,
    DeletedWorkspace,
    OpenedChat,
    RenamedChat,
    ClosedChat,
    ReopenedChat,
    StartedAgent,
    StoppedAgent,
    InterruptedAgent,
    AnsweredQuestion,
    StoppedShipping,
    /// One this version does not know, from a newer daemon.
    #[serde(other)]
    Other,
}

impl ArchductorActionKind {
    fn as_str(self) -> &'static str {
        match self {
            Self::SentMessage => "sent_message",
            Self::CreatedWorkspace => "created_workspace",
            Self::RenamedWorkspace => "renamed_workspace",
            Self::ArchivedWorkspace => "archived_workspace",
            Self::RestoredWorkspace => "restored_workspace",
            Self::DeletedWorkspace => "deleted_workspace",
            Self::OpenedChat => "opened_chat",
            Self::RenamedChat => "renamed_chat",
            Self::ClosedChat => "closed_chat",
            Self::ReopenedChat => "reopened_chat",
            Self::StartedAgent => "started_agent",
            Self::StoppedAgent => "stopped_agent",
            Self::InterruptedAgent => "interrupted_agent",
            Self::AnsweredQuestion => "answered_question",
            Self::StoppedShipping => "stopped_shipping",
            Self::Other => "other",
        }
    }

    fn parse(value: &str) -> Self {
        serde_json::from_value(serde_json::Value::from(value)).unwrap_or(Self::Other)
    }

    /// What was done, in the words every client uses.
    pub fn words(self) -> &'static str {
        match self {
            Self::SentMessage => "Sent a message",
            Self::CreatedWorkspace => "Created the workspace",
            Self::RenamedWorkspace => "Renamed the workspace",
            Self::ArchivedWorkspace => "Archived the workspace",
            Self::RestoredWorkspace => "Restored the workspace",
            Self::DeletedWorkspace => "Deleted the workspace",
            Self::OpenedChat => "Opened a chat",
            Self::RenamedChat => "Renamed the chat",
            Self::ClosedChat => "Closed the chat",
            Self::ReopenedChat => "Reopened the chat",
            Self::StartedAgent => "Started the agent",
            Self::StoppedAgent => "Stopped the agent",
            Self::InterruptedAgent => "Interrupted the agent",
            Self::AnsweredQuestion => "Answered the agent",
            Self::StoppedShipping => "Stopped shipping",
            Self::Other => "Did something else",
        }
    }
}

/// One thing an Archductor did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArchductorAction {
    pub id: i64,
    pub kind: ArchductorActionKind,
    /// The workspace it was done in, by the name it has now, or had last.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace: Option<String>,
    /// The chat it was done to, while that chat exists.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread_id: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chat_title: Option<String>,
    /// The start of the message, or the name something had before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// Epoch seconds.
    pub at: String,
}

/// An action about to be tried. What it is done to is looked up beforehand,
/// because afterwards it can be gone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingAction {
    archductor_id: i64,
    kind: ArchductorActionKind,
    place: Place,
    detail: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Place {
    workspace_id: Option<i64>,
    workspace_name: Option<String>,
    thread_id: Option<i64>,
    chat_title: Option<String>,
}

/// The start of a message: its first line with words, clipped.
fn excerpt(text: &str) -> Option<String> {
    let line = text.lines().map(str::trim).find(|line| !line.is_empty())?;
    let mut clipped: String = line.chars().take(DETAIL_CHARS).collect();
    if clipped.len() < line.len() {
        clipped.push('\u{2026}');
    }
    Some(clipped)
}

impl WorkspaceStore {
    /// The action `request` would be for Archductor `archductor_id`, or
    /// `None` when it changes nothing worth telling.
    pub fn pending_archductor_action(
        &self,
        archductor_id: i64,
        request: &ArchcarRequest,
    ) -> Result<Option<PendingAction>> {
        use ArchductorActionKind as Kind;
        let Some(own_thread) = self
            .conn
            .query_row(
                "SELECT thread_id FROM archductors WHERE id = ?1",
                [archductor_id],
                |row| row.get::<_, i64>(0),
            )
            .optional()?
        else {
            return Ok(None);
        };
        let (kind, place, detail) = match request {
            ArchcarRequest::QueueChatInput {
                thread_id,
                input,
                kind: ArchcarInputKind::User,
                ..
            } => (
                Kind::SentMessage,
                self.chat_place(*thread_id)?,
                excerpt(input),
            ),
            ArchcarRequest::SendInput {
                session_id,
                input,
                kind: ArchcarInputKind::User,
                ..
            } => (
                Kind::SentMessage,
                self.session_place(*session_id)?,
                excerpt(input),
            ),
            ArchcarRequest::KillSession { session_id } => {
                (Kind::StoppedAgent, self.session_place(*session_id)?, None)
            }
            ArchcarRequest::InterruptTurn { session_id } => (
                Kind::InterruptedAgent,
                self.session_place(*session_id)?,
                None,
            ),
            // Asking for a session that runs already starts nothing.
            ArchcarRequest::EnsureChatThreadSession { thread_id, .. }
                if !self.chat_has_running_agent(*thread_id)? =>
            {
                (Kind::StartedAgent, self.chat_place(*thread_id)?, None)
            }
            ArchcarRequest::ResolveProviderInteraction { interaction_id, .. } => (
                Kind::AnsweredQuestion,
                self.interaction_place(interaction_id)?,
                None,
            ),
            // Stopping is also accepted when nothing is being shipped.
            ArchcarRequest::StopShipping { workspace } if self.is_shipping(workspace)? => (
                Kind::StoppedShipping,
                self.workspace_place(workspace)?,
                None,
            ),
            ArchcarRequest::CreateWorkspace { .. }
            | ArchcarRequest::StartWorkspace { .. }
            | ArchcarRequest::CreateWorkspaceFromPrompt { .. }
            | ArchcarRequest::CreateWorkspaceFromIssue { .. }
            | ArchcarRequest::CreateWorkspaceFromPullRequest { .. }
            | ArchcarRequest::CreateWorkspaceFromLinear { .. }
            | ArchcarRequest::DuplicateWorkspace { .. } => {
                (Kind::CreatedWorkspace, Place::default(), None)
            }
            ArchcarRequest::RenameWorkspace { workspace, .. } => (
                Kind::RenamedWorkspace,
                self.workspace_place(workspace)?,
                Some(workspace.clone()),
            ),
            ArchcarRequest::ArchiveWorkspace { workspace, .. } => (
                Kind::ArchivedWorkspace,
                self.workspace_place(workspace)?,
                None,
            ),
            ArchcarRequest::RestoreWorkspace { workspace } => (
                Kind::RestoredWorkspace,
                self.workspace_place(workspace)?,
                None,
            ),
            ArchcarRequest::DeleteWorkspace { workspace, .. } => (
                Kind::DeletedWorkspace,
                self.workspace_place(workspace)?,
                None,
            ),
            ArchcarRequest::CreateChatThread { workspace, .. } => {
                (Kind::OpenedChat, self.workspace_place(workspace)?, None)
            }
            ArchcarRequest::ApplyAgentContext {
                thread_id: Some(thread_id),
                chat_title: Some(_),
                ..
            } => {
                let place = self.chat_place(*thread_id)?;
                let before = place.chat_title.clone();
                (Kind::RenamedChat, place, before)
            }
            ArchcarRequest::CloseChatThread { thread_id } => {
                (Kind::ClosedChat, self.chat_place(*thread_id)?, None)
            }
            ArchcarRequest::ReopenChatThread { thread_id } => {
                (Kind::ReopenedChat, self.chat_place(*thread_id)?, None)
            }
            _ => return Ok(None),
        };
        if place.thread_id == Some(own_thread) {
            return Ok(None);
        }
        Ok(Some(PendingAction {
            archductor_id,
            kind,
            place,
            detail,
        }))
    }

    /// Note `pending` as done, unless `response` says it was not.
    pub fn finish_archductor_action(
        &self,
        mut pending: PendingAction,
        response: &ArchcarResponse,
    ) -> Result<()> {
        match response {
            ArchcarResponse::Error { .. } => return Ok(()),
            // It ended by itself just before it could be stopped.
            ArchcarResponse::ShipRun { run: Some(run), .. } if run.state != ShipState::Stopped => {
                return Ok(());
            }
            ArchcarResponse::WorkspaceCreated { name, .. }
            | ArchcarResponse::WorkspaceStarted { name, .. } => {
                pending.place = self.workspace_place(name)?;
            }
            ArchcarResponse::ChatThreadCreated { thread } => {
                pending.place = self.chat_place(thread.id)?;
            }
            _ => {}
        }
        self.insert_archductor_action(&pending)
    }

    /// Note something the command line did to a workspace without asking the
    /// daemon. `workspace_id` is its id, `name` the name it has now.
    pub fn note_archductor_action(
        &self,
        archductor_id: i64,
        kind: ArchductorActionKind,
        workspace_id: i64,
        name: &str,
        detail: Option<&str>,
    ) -> Result<()> {
        self.insert_archductor_action(&PendingAction {
            archductor_id,
            kind,
            place: Place {
                workspace_id: Some(workspace_id),
                workspace_name: Some(name.to_owned()),
                ..Place::default()
            },
            detail: detail.map(str::to_owned),
        })
    }

    fn insert_archductor_action(&self, action: &PendingAction) -> Result<()> {
        self.in_transaction(|store| {
            // The command line starts a chat's agent and then sends to it.
            // To a person that is one action: a message.
            if action.kind == ArchductorActionKind::SentMessage {
                store.conn.execute(
                    "DELETE FROM archductor_actions
                     WHERE id = (SELECT MAX(id) FROM archductor_actions WHERE archductor_id = ?1)
                       AND kind = 'started_agent' AND thread_id = ?2",
                    params![action.archductor_id, action.place.thread_id],
                )?;
            }
            store.conn.execute(
                "INSERT INTO archductor_actions (
                    archductor_id, kind, workspace_id, workspace_name, thread_id, chat_title,
                    detail, created_at
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![
                    action.archductor_id,
                    action.kind.as_str(),
                    action.place.workspace_id,
                    action.place.workspace_name,
                    action.place.thread_id,
                    action.place.chat_title,
                    action.detail,
                    timestamp(),
                ],
            )?;
            store.conn.execute(
                "DELETE FROM archductor_actions
                 WHERE archductor_id = ?1 AND id NOT IN (
                   SELECT id FROM archductor_actions
                   WHERE archductor_id = ?1 ORDER BY id DESC LIMIT ?2
                 )",
                params![action.archductor_id, KEPT as i64],
            )?;
            Ok(())
        })
    }

    /// The latest actions of an Archductor, newest first.
    pub fn list_archductor_actions(
        &self,
        archductor_id: i64,
        limit: usize,
    ) -> Result<Vec<ArchductorAction>> {
        // A row made after the action is not what the action was done to,
        // whatever its id says.
        let mut stmt = self.conn.prepare(
            "SELECT a.id, a.kind, COALESCE(w.name, a.workspace_name), t.id,
                    COALESCE(t.title, a.chat_title), a.detail, a.created_at
             FROM archductor_actions a
             LEFT JOIN workspaces w ON w.id = a.workspace_id
               AND CAST(w.created_at AS INTEGER) <= CAST(a.created_at AS INTEGER)
             LEFT JOIN chat_threads t ON t.id = a.thread_id AND t.workspace_id = w.id
               AND CAST(t.created_at AS INTEGER) <= CAST(a.created_at AS INTEGER)
             WHERE a.archductor_id = ?1
             ORDER BY a.id DESC
             LIMIT ?2",
        )?;
        let actions = stmt
            .query_map(params![archductor_id, limit.min(KEPT) as i64], |row| {
                // The hidden home another Archductor's chat lives in means
                // nothing to a person.
                let workspace: Option<String> = row.get(2)?;
                Ok(ArchductorAction {
                    id: row.get(0)?,
                    kind: ArchductorActionKind::parse(&row.get::<_, String>(1)?),
                    workspace: workspace.filter(|name| !is_home_workspace(name)),
                    thread_id: row.get(3)?,
                    chat_title: row.get(4)?,
                    detail: row.get(5)?,
                    at: row.get(6)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(actions)
    }

    fn workspace_place(&self, name: &str) -> Result<Place> {
        let id = self
            .conn
            .query_row("SELECT id FROM workspaces WHERE name = ?1", [name], |row| {
                row.get(0)
            })
            .optional()?;
        Ok(Place {
            workspace_id: id,
            workspace_name: Some(name.to_owned()),
            ..Place::default()
        })
    }

    fn chat_place(&self, thread_id: i64) -> Result<Place> {
        self.place_where("t.id = ?1", thread_id)
    }

    fn session_place(&self, session_id: i64) -> Result<Place> {
        self.place_where(
            "t.id = (SELECT chat_thread_id FROM processes WHERE id = ?1)",
            session_id,
        )
    }

    fn interaction_place(&self, interaction_id: &str) -> Result<Place> {
        self.place_where(
            "t.id = (SELECT thread_id FROM provider_interactions WHERE id = ?1)",
            interaction_id,
        )
    }

    fn place_where(&self, which: &str, id: impl rusqlite::ToSql) -> Result<Place> {
        let sql = format!(
            "SELECT w.id, w.name, t.id, t.title FROM chat_threads t
             JOIN workspaces w ON w.id = t.workspace_id WHERE {which}"
        );
        let found = self
            .conn
            .query_row(&sql, [id], |row| {
                Ok(Place {
                    workspace_id: row.get(0)?,
                    workspace_name: row.get(1)?,
                    thread_id: row.get(2)?,
                    chat_title: row.get(3)?,
                })
            })
            .optional()?;
        Ok(found.unwrap_or_default())
    }

    fn is_shipping(&self, workspace: &str) -> Result<bool> {
        let run = self.latest_ship_run(workspace)?;
        Ok(run.is_some_and(|run| run.state == ShipState::Working))
    }

    fn chat_has_running_agent(&self, thread_id: i64) -> Result<bool> {
        Ok(self.conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM processes
                            WHERE chat_thread_id = ?1 AND status = 'running')",
            [thread_id],
            |row| row.get(0),
        )?)
    }
}

#[cfg(test)]
mod tests;
