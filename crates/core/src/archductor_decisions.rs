//! Decisions an Archductor leaves to the person.
//!
//! An Archductor reports in prose, and what it needs decided drowns in it. A
//! decision stands apart: a question, perhaps some choices, and a card that
//! stays until it is settled. Asking does not stop the Archductor; it goes on
//! with other work, and the reply arrives in its chat as a message from the
//! person.
//!
//! The person can answer, leave it aside, or comment. A comment leaves the
//! decision open. The Archductor can take a decision back when it no longer
//! matters.

use anyhow::{Context, Result};
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::archcar::protocol::ArchcarInputKind;
use crate::message_sender;
use crate::workspace::{timestamp, SessionKind, WorkspaceStore};

const QUESTION_CHARS: usize = 300;
const DETAIL_CHARS: usize = 2_000;
const OPTION_CHARS: usize = 120;
const MAX_OPTIONS: usize = 6;
/// More cards than this are no longer read. The Archductor is told to take
/// some back first.
const MAX_OPEN: usize = 10;

pub(crate) const SCHEMA: &str = "
    -- AUTOINCREMENT: a number names a decision in the chat, so it is never
    -- handed out twice.
    CREATE TABLE IF NOT EXISTS archductor_decisions (
      id INTEGER PRIMARY KEY AUTOINCREMENT,
      archductor_id INTEGER NOT NULL,
      question TEXT NOT NULL,
      detail TEXT,
      options TEXT NOT NULL DEFAULT '[]',
      -- open, answered, ignored or withdrawn
      status TEXT NOT NULL DEFAULT 'open',
      answer TEXT,
      created_at TEXT NOT NULL,
      settled_at TEXT
    );

    CREATE INDEX IF NOT EXISTS idx_archductor_decisions_archductor
      ON archductor_decisions(archductor_id, status, id);
";

/// One open decision.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArchductorDecision {
    pub id: i64,
    pub question: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// Answers to choose from. The person can always write their own.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<String>,
    /// Epoch seconds.
    pub created_at: String,
}

/// What the person does with a decision.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DecisionReply {
    /// Settle it with one of the options, or in the person's own words.
    Answer { text: String },
    /// Say something about it. It stays open.
    Comment { text: String },
    /// Settle it without an answer.
    Ignore {},
}

impl DecisionReply {
    pub(crate) fn text_mut(&mut self) -> Option<&mut String> {
        match self {
            Self::Answer { text } | Self::Comment { text } => Some(text),
            Self::Ignore {} => None,
        }
    }

    /// Take off the line that says who sent this, if there is one.
    fn take_sender(&mut self) -> Option<String> {
        let text = self.text_mut()?;
        let (line, said) = message_sender::split(text);
        let (line, said) = (line?.to_owned(), said.to_owned());
        *text = said;
        Some(line)
    }

    /// The message the Archductor gets, in the person's voice. It also
    /// stands in the chat, so it reads on its own.
    fn message(&self, decision: &ArchductorDecision) -> String {
        let which = format!(
            "decision {} (\u{201c}{}\u{201d})",
            decision.id, decision.question
        );
        match self {
            Self::Answer { text } => format!("My answer to {which}:\n\n{}", text.trim()),
            Self::Comment { text } => {
                format!("About {which}, which is still open:\n\n{}", text.trim())
            }
            Self::Ignore {} => {
                format!("I am leaving {which} aside. Do not wait for an answer.")
            }
        }
    }
}

/// Whether `text` starts the way [`DecisionReply::message`] does. Coming from
/// an agent, it would pass for the person's reply.
pub(crate) fn reads_as_reply(text: &str) -> bool {
    let starts = [
        "My answer to decision ",
        "About decision ",
        "I am leaving decision ",
    ];
    starts.iter().any(|start| {
        text.trim_start().strip_prefix(start).is_some_and(|rest| {
            rest.trim_start_matches(|c: char| c.is_ascii_digit())
                .trim_start()
                .starts_with(['(', ':'])
        })
    })
}

/// `text` on one line, or an error when it is empty or too long.
fn checked(what: &str, text: &str, limit: usize) -> Result<String> {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    anyhow::ensure!(!text.is_empty(), "{what} is empty");
    anyhow::ensure!(
        text.chars().count() <= limit,
        "{what} is longer than {limit} characters"
    );
    Ok(text)
}

impl WorkspaceStore {
    /// Put a decision before the person.
    pub fn ask_archductor_decision(
        &self,
        archductor_id: i64,
        question: &str,
        detail: Option<&str>,
        options: &[String],
    ) -> Result<ArchductorDecision> {
        let question = checked("the question", question, QUESTION_CHARS)?;
        let detail = detail.map(str::trim).filter(|detail| !detail.is_empty());
        anyhow::ensure!(
            detail.is_none_or(|detail| detail.chars().count() <= DETAIL_CHARS),
            "the detail is longer than {DETAIL_CHARS} characters"
        );
        anyhow::ensure!(
            options.len() <= MAX_OPTIONS,
            "give at most {MAX_OPTIONS} options"
        );
        let mut kept: Vec<String> = Vec::new();
        for option in options {
            let option = checked("an option", option, OPTION_CHARS)?;
            anyhow::ensure!(!kept.contains(&option), "two options are the same");
            kept.push(option);
        }
        // Fails for one that does not exist.
        let open = self.get_archductor(archductor_id)?.decisions;
        anyhow::ensure!(
            open.iter().all(|decision| decision.question != question),
            "that decision is open already"
        );
        anyhow::ensure!(
            open.len() < MAX_OPEN,
            "{MAX_OPEN} decisions are open; withdraw some that no longer matter first"
        );
        let now = timestamp();
        self.conn.execute(
            "INSERT INTO archductor_decisions (archductor_id, question, detail, options, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                archductor_id,
                question,
                detail,
                serde_json::to_string(&kept)?,
                now
            ],
        )?;
        Ok(ArchductorDecision {
            id: self.conn.last_insert_rowid(),
            question,
            detail: detail.map(str::to_owned),
            options: kept,
            created_at: now,
        })
    }

    /// The decisions of an Archductor that wait for the person, oldest first.
    pub(crate) fn open_archductor_decisions(
        &self,
        archductor_id: i64,
    ) -> Result<Vec<ArchductorDecision>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, question, detail, options, created_at FROM archductor_decisions
             WHERE archductor_id = ?1 AND status = 'open' ORDER BY id",
        )?;
        let open = stmt
            .query_map([archductor_id], |row| {
                let options: String = row.get(3)?;
                Ok(ArchductorDecision {
                    id: row.get(0)?,
                    question: row.get(1)?,
                    detail: row.get(2)?,
                    options: serde_json::from_str(&options).unwrap_or_default(),
                    created_at: row.get(4)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(open)
    }

    /// Do what the person said about decision `id`, and queue it for the
    /// Archductor. Both happen or neither does, so a settled decision has
    /// always been passed on. Answers with the Archductor's id.
    pub fn reply_to_archductor_decision(&self, id: i64, reply: &DecisionReply) -> Result<i64> {
        if let DecisionReply::Answer { text } | DecisionReply::Comment { text } = reply {
            anyhow::ensure!(!text.trim().is_empty(), "the reply is empty");
        }
        let mut reply = reply.clone();
        let sender = reply.take_sender();
        self.in_transaction(|store| {
            let (archductor_id, decision) = store.settle(id, &reply)?;
            let archductor = store.get_archductor(archductor_id)?;
            // The person asks to go on now, as when they write in the chat.
            store.resume_held_queue(archductor.thread_id)?;
            let message = reply.message(&decision);
            store.enqueue_chat_input(
                archductor.thread_id,
                &message_sender::attach(sender.as_deref(), &message),
                sender.is_some().then_some(message.as_str()),
                ArchcarInputKind::User,
                SessionKind::new(&archductor.provider),
            )?;
            Ok(archductor_id)
        })
    }

    /// Mark decision `id` as `reply` says and return it as it was. The write
    /// comes first: it takes the write lock, so of two replies at once only
    /// one finds the decision open.
    fn settle(&self, id: i64, reply: &DecisionReply) -> Result<(i64, ArchductorDecision)> {
        let (status, answer) = match reply {
            DecisionReply::Answer { text } => ("answered", Some(text.trim())),
            DecisionReply::Ignore {} => ("ignored", None),
            DecisionReply::Comment { .. } => ("open", None),
        };
        let settled_at = (status != "open").then(timestamp);
        let changed = self.conn.execute(
            "UPDATE archductor_decisions SET status = ?2, answer = ?3, settled_at = ?4
             WHERE id = ?1 AND status = 'open'",
            params![id, status, answer, settled_at],
        )?;
        self.ensure_was_open(id, changed)?;
        self.decision(id)
    }

    /// The Archductor `archductor_id` takes back its own decision `id`.
    pub fn withdraw_archductor_decision(&self, archductor_id: i64, id: i64) -> Result<()> {
        let changed = self.conn.execute(
            "UPDATE archductor_decisions SET status = 'withdrawn', settled_at = ?3
             WHERE id = ?1 AND archductor_id = ?2 AND status = 'open'",
            params![id, archductor_id, timestamp()],
        )?;
        self.ensure_was_open(id, changed)
    }

    /// Whether the queued message `queue_id` waits in an Archductor's chat,
    /// where it can be the person's reply to a decision.
    pub(crate) fn queued_for_archductor(&self, queue_id: i64) -> Result<bool> {
        let thread_id: Option<i64> = self
            .conn
            .query_row(
                "SELECT thread_id FROM chat_queued_inputs WHERE id = ?1",
                [queue_id],
                |row| row.get(0),
            )
            .optional()?;
        thread_id.map_or(Ok(false), |id| self.thread_in_archductor_home(id))
    }

    fn ensure_was_open(&self, id: i64, changed: usize) -> Result<()> {
        if changed > 0 {
            return Ok(());
        }
        let status: Option<String> = self
            .conn
            .query_row(
                "SELECT status FROM archductor_decisions WHERE id = ?1",
                [id],
                |row| row.get(0),
            )
            .optional()?;
        match status.as_deref() {
            Some("open") => anyhow::bail!("decision {id} belongs to another Archductor"),
            Some(status) => anyhow::bail!("decision {id} is already {status}"),
            None => anyhow::bail!("no decision with number {id}"),
        }
    }

    fn decision(&self, id: i64) -> Result<(i64, ArchductorDecision)> {
        self.conn
            .query_row(
                "SELECT archductor_id, question, created_at FROM archductor_decisions
                 WHERE id = ?1",
                [id],
                |row| {
                    Ok((
                        row.get(0)?,
                        ArchductorDecision {
                            id,
                            question: row.get(1)?,
                            detail: None,
                            options: Vec::new(),
                            created_at: row.get(2)?,
                        },
                    ))
                },
            )
            .with_context(|| format!("read decision {id}"))
    }
}

#[cfg(test)]
mod tests;
