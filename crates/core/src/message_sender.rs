//! Who sent a message to a chat, said to the agent that receives it.
//!
//! A chat's transcript shows every message as the user's, also one that
//! another agent sent. So the daemon opens each message that is not the
//! person's with a line of its own, which reaches the transcript with it:
//!
//! ```text
//! [Archductor] Sent by manager: Release captain (chat #12)
//!
//! Please rebase the branch.
//! ```
//!
//! Other programs read this line (Archivum's hook does), so its wording is a
//! contract. What the person writes carries no line and arrives unchanged.
//!
//! The daemon works the sender out itself. Every agent session gets a token
//! that names its chat and that only the daemon can make; a request without
//! one that still comes from an agent is from an unknown agent. A sender can
//! claim to be less than it is, never more. An agent that hides every sign of
//! its session cannot be told from the person at a terminal.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};

use anyhow::{Context, Result};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::workspace::WorkspaceStore;

/// Proves to the daemon which chat's agent sends a request. Set on agent
/// sessions, and with them on every command the agent runs. The name avoids
/// "token", "key" and "secret": Codex can keep such variables from commands.
pub const TOKEN_ENV: &str = "ARCHDUCTOR_SENDER_PASS";
/// Tells programs in an agent session that messages say who sent them, so
/// that a message without a line is the person's.
pub const MARKS_ENV: &str = "ARCHDUCTOR_SENDER_MARKS";

const SECRET_FILE: &str = "sender-secret";
const NAME_LIMIT: usize = 60;

const BY_MANAGER: &str = "[Archductor] Sent by manager: ";
const BY_AGENT: &str = "[Archductor] Sent by agent: ";
const BY_SCHEDULE: &str = "[Archductor] Sent by schedule: ";
const BY_UNKNOWN_AGENT: &str = "[Archductor] Sent by agent: unknown";
const BY_UNKNOWN: &str = "[Archductor] Sent by: unknown";
const AUTOMATIC: &str = "[Archductor] Sent automatically";

/// Who sent a message, as far as the daemon can tell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Sender {
    Person,
    Manager {
        name: String,
        chat: i64,
    },
    Agent {
        workspace: String,
        chat: i64,
    },
    /// A schedule the person made, at its time.
    Schedule {
        name: String,
    },
    UnknownAgent,
    Unknown,
    /// Archductor wrote it: a notice, or a prompt behind a button.
    Automatic,
}

impl Sender {
    /// The line that says so. None for the person.
    pub fn line(&self) -> Option<String> {
        match self {
            Self::Person => None,
            Self::Manager { name, chat } => Some(named(BY_MANAGER, name, *chat)),
            Self::Agent { workspace, chat } => Some(named(BY_AGENT, workspace, *chat)),
            Self::Schedule { name } => Some(format!("{BY_SCHEDULE}{}", clean_name(name))),
            Self::UnknownAgent => Some(BY_UNKNOWN_AGENT.to_owned()),
            Self::Unknown => Some(BY_UNKNOWN.to_owned()),
            Self::Automatic => Some(AUTOMATIC.to_owned()),
        }
    }

    /// `text` with the line that says who sent it. The person's stays as it is.
    pub fn mark(&self, text: &str) -> String {
        attach(self.line().as_deref(), text)
    }
}

fn named(opening: &str, name: &str, chat: i64) -> String {
    format!("{opening}{} (chat #{chat})", clean_name(name))
}

/// A name that cannot end the line or look like another part of it.
fn clean_name(name: &str) -> String {
    let plain: String = name
        .chars()
        .map(|ch| {
            let breaks = ch.is_control() || matches!(ch, '\u{2028}' | '\u{2029}');
            if breaks || matches!(ch, '(' | ')' | '[' | ']' | '<' | '>') {
                ' '
            } else {
                ch
            }
        })
        .collect();
    let words = plain.split_whitespace().collect::<Vec<_>>().join(" ");
    let short: String = words.chars().take(NAME_LIMIT).collect();
    let short = short.trim_end();
    if short.is_empty() {
        "unnamed".to_owned()
    } else {
        short.to_owned()
    }
}

/// Put `line` on `text`: first, or last when the text is a slash command,
/// which a provider only knows by its first character.
pub(crate) fn attach(line: Option<&str>, text: &str) -> String {
    match line {
        None => text.to_owned(),
        Some(line) if is_slash_command(text) => format!("{text}\n\n{line}"),
        Some(line) => format!("{line}\n\n{text}"),
    }
}

pub(crate) fn is_slash_command(text: &str) -> bool {
    text.trim_start().starts_with('/')
}

/// The line of a marked message, and the message without it.
pub fn split(text: &str) -> (Option<&str>, &str) {
    let found = if is_slash_command(text) {
        text.rsplit_once("\n\n").map(|(body, line)| (line, body))
    } else {
        text.split_once("\n\n")
    };
    match found {
        Some((line, body)) if is_line(line) => (Some(line), body),
        _ => (None, text),
    }
}

fn is_line(line: &str) -> bool {
    !line.contains('\n')
        && (matches!(line, BY_UNKNOWN_AGENT | BY_UNKNOWN | AUTOMATIC)
            || line
                .strip_prefix(BY_SCHEDULE)
                .is_some_and(|name| !name.is_empty())
            || ((line.starts_with(BY_MANAGER) || line.starts_with(BY_AGENT))
                && line.contains(" (chat #")
                && line.ends_with(')')))
}

/// Change what a message says and keep who sent it.
pub(crate) fn rewrite(text: &str, change: impl FnOnce(&str) -> String) -> String {
    let (line, body) = split(text);
    attach(line, &change(body))
}

static UNATTENDED: AtomicBool = AtomicBool::new(false);

/// This process runs commands nobody types: no terminal belongs to it. What
/// it sends is then not taken for the person's.
pub fn set_unattended(unattended: bool) {
    UNATTENDED.store(unattended, Ordering::Relaxed);
}

pub(crate) fn unattended() -> bool {
    UNATTENDED.load(Ordering::Relaxed)
}

/// The token of the agent session this process runs in.
pub(crate) fn token_from_env() -> Option<String> {
    std::env::var(TOKEN_ENV)
        .ok()
        .filter(|token| !token.is_empty())
}

/// The token for the agent of one chat. It stays good across daemon restarts.
pub(crate) fn token_for(db_path: &Path, chat: i64) -> Result<String> {
    Ok(format!("{chat}.{}", seal(&secret(db_path)?, chat)))
}

/// The chat a token names, if this daemon's secret made it.
pub(crate) fn chat_of_token(db_path: &Path, token: &str) -> Result<Option<i64>> {
    let Some((chat, sealed)) = token.split_once('.') else {
        return Ok(None);
    };
    let Ok(chat) = chat.parse::<i64>() else {
        return Ok(None);
    };
    Ok((seal(&secret(db_path)?, chat) == sealed).then_some(chat))
}

/// Hashed twice, so that a seal cannot be extended to another chat's.
fn seal(secret: &str, chat: i64) -> String {
    let inner = Sha256::digest(format!("{secret}:{chat}"));
    let mut outer = Sha256::new();
    outer.update(secret);
    outer.update(inner);
    format!("{:x}", outer.finalize())
}

/// The secret next to the database, made on first use.
fn secret(db_path: &Path) -> Result<String> {
    static MAKING: Mutex<()> = Mutex::new(());
    let _making = MAKING.lock().unwrap_or_else(PoisonError::into_inner);
    let path = db_path.with_file_name(SECRET_FILE);
    match std::fs::read_to_string(&path) {
        Ok(secret) if !secret.trim().is_empty() => return Ok(secret.trim().to_owned()),
        Err(err) if err.kind() != std::io::ErrorKind::NotFound => {
            return Err(err).with_context(|| format!("read {}", path.display()));
        }
        _ => {}
    }
    let secret = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
    crate::archcar::remote::write_owner_only_atomic(&path, &secret)?;
    Ok(secret)
}

impl WorkspaceStore {
    /// The agent whose chat this is: an Archductor, or a workspace's agent.
    pub(crate) fn sender_of_chat(&self, chat: i64) -> Result<Sender> {
        if let Some(archductor) = self.archductor_for_thread(chat)? {
            return Ok(Sender::Manager {
                name: archductor.name,
                chat,
            });
        }
        if self.thread_in_archductor_home(chat)? {
            return Ok(Sender::UnknownAgent);
        }
        let thread = self.get_chat_thread_record(chat)?;
        Ok(Sender::Agent {
            workspace: self.get_by_id(thread.workspace_id)?.name,
            chat,
        })
    }
}

#[cfg(test)]
#[path = "message_sender_tests.rs"]
mod tests;
