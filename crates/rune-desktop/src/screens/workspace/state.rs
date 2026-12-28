//! What the workspace screen holds that is not remembered between runs.
//!
//! Which workspaces are in which pane is *not* here: that is
//! `prefs.view(daemon).panes`, the one copy, so there is nothing to keep in
//! step and a restart shows what was on screen. See `update.rs`.

use std::collections::BTreeMap;

use archductor_core::session_kind::SessionKind;

use super::{changes, chat_tabs, diff_viewer, file_tab, files, panels, search, terminal, workbench};
use super::update::Msg;
use crate::domain::chat::Effort;
use crate::domain::{ChatId, WorkspaceId};
use crate::state::{Load, Route};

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
    /// Which agent the chat runs. An open set: never match on its name.
    pub agent: SessionKind,
    /// The model the chat was last told to use, when it was told.
    pub model: Option<String>,
    pub effort: Option<Effort>,
    pub fast: bool,
}

/// The chats of one open workspace.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Chats {
    pub load: Load,
    pub threads: Vec<ChatSummary>,
    /// Counts the reads sent. Only the answer to the latest is kept, so a
    /// slow old answer cannot replace a newer list.
    pub asked: u64,
    /// A read is out. Another asked for meanwhile waits for it instead of
    /// replacing it: on a slow daemon with agents at work, a read restarted
    /// by every event would never be answered.
    pub reading: bool,
    /// A read was asked for while one was out, and runs when it lands.
    pub owed: bool,
    /// The read that is out was sent before this window changed the list,
    /// so its answer is thrown away and only the one after it is used.
    pub behind: bool,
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
    /// The chat timelines (WP-09).
    pub chat: super::chat::State,
    /// The composer under each timeline (WP-11).
    pub composer: super::composer::State,
    /// Which chats finished unseen, and the edge detector behind that
    /// (WP-14).
    pub alerts: super::alerts::State,
    pub restore: Restore,
    /// What the person asked to open while the restore was owed, each with
    /// where they were when they asked. It runs once the panes are back, on
    /// top of them, unless they have gone somewhere else since.
    pub waiting: Vec<(Msg, Route)>,
    /// The workspace the app went to on its own when it put the panes back,
    /// before the daemon had said which daemon it is. Not somewhere the
    /// person chose to go. Cleared once the daemon has named itself.
    pub reopened: Option<WorkspaceId>,
    /// Chats of the workspaces in panes, by workspace.
    pub chats: BTreeMap<WorkspaceId, Chats>,
    /// The chat tabs: closed chats, new-chat context, tab marks (WP-12).
    pub chat_tabs: chat_tabs::State,
    /// The top-bar menu that is open, if one is.
    pub menu: Option<PaneMenu>,
    /// The drop zone a dragged workspace is over.
    pub drop_hover: Option<DropZone>,
    /// The summary, todos and other panels of each workspace opened, by
    /// workspace name.
    pub panels: panels::State,
    /// The pull request strip and Checks panel, per workspace.
    pub pull_request: super::pull_request::State,
    /// The terminal dock of the workspace with focus.
    pub terminal: terminal::State,
    /// The Files panel's lists, by workspace.
    pub files: files::State,
    /// The search in the files of each workspace, by name.
    pub search: search::State,
    /// The file each workspace has open, and its drafts.
    pub file_tab: file_tab::State,
    /// Layout presets, edit mode and the panel drag of the pane with focus.
    pub workbench: workbench::State,
    /// The Changes panel of each workspace opened, by workspace name.
    pub changes: changes::State,
    /// The diff each workspace has open, by workspace name.
    pub diff_viewer: diff_viewer::State,
}
