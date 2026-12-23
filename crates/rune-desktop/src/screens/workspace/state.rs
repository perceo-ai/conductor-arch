//! What the workspace screen holds that is not remembered between runs.
//!
//! Which workspaces are in which pane is *not* here: that is
//! `prefs.view(daemon).panes`, the one copy, so there is nothing to keep in
//! step and a restart shows what was on screen. See `update.rs`.

use std::collections::BTreeMap;

use super::terminal;
use super::update::Msg;
use crate::domain::{ChatId, WorkspaceId};
use crate::state::Load;

/// Whether the panes the person left open have been put back yet.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Restore {
    /// Not yet: the daemon has not said which workspaces exist. Until it
    /// does, nothing remembered is shown, changed or written.
    #[default]
    Owed,
    Done,
}

/// One chat, as the pane needs it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatSummary {
    pub id: ChatId,
    pub title: String,
}

/// The chats of one open workspace.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Chats {
    pub load: Load,
    pub threads: Vec<ChatSummary>,
}

/// A menu in a pane's top bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaneMenu {
    /// Move, restack or close the pane: the grip's menu.
    Arrange(WorkspaceId),
    /// Where the workspace can be opened.
    OpenIn(WorkspaceId),
}

/// Where a dragged workspace would land.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DropZone {
    /// In this pane, replacing or swapping with what it shows.
    Here(usize),
    SplitRight,
    SplitDown,
}

#[derive(Default)]
pub struct State {
    pub restore: Restore,
    /// What the person asked to open while the restore was owed. It runs once
    /// the panes are back, on top of them.
    pub waiting: Vec<Msg>,
    /// Chats of the workspaces in panes, by workspace.
    pub chats: BTreeMap<WorkspaceId, Chats>,
    /// The top-bar menu that is open, if one is.
    pub menu: Option<PaneMenu>,
    /// The drop zone a dragged workspace is over.
    pub drop_hover: Option<DropZone>,
    /// The terminal dock of the workspace with focus.
    pub terminal: terminal::State,
}
