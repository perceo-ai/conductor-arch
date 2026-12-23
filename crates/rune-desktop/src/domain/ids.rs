//! Ids the daemon issues.
//!
//! A workspace's name changes (the daemon renames it from the agent's
//! metadata or a pull request title); its id does not. Anything this app
//! remembers about a workspace or a chat is keyed by one of these, never by a
//! name, so a rename cannot orphan it, even one that happens while the app is
//! closed.
//!
//! An id only means something on the daemon that issued it. Pair it with a
//! [`DaemonId`](crate::daemon::DaemonId) before remembering it.

use serde::{Deserialize, Serialize};

/// One workspace on one daemon: `ArchcarWorkspaceSummary::id`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct WorkspaceId(pub i64);

/// One chat on one daemon: the chat thread's id.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ChatId(pub i64);

/// One layout preset on one daemon: `preset_id` in the protocol. The daemon
/// sends it as text ("code", "review", or the id of a preset someone made).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct LayoutPresetId(pub String);
