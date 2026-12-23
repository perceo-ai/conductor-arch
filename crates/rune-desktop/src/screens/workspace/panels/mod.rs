//! The workspace's smaller panels: Summary, Todos, Checkpoints, Processes,
//! Timeline and Context (PARITY.md WP-19). One module each, with its own
//! state, update and view. They share [`Resource`] for what they read from
//! the daemon and `chrome` for how reading, failing and feedback are drawn.
//!
//! The workbench places each panel in its layout and draws it. This module
//! reads a panel when the workbench brings it on show, and again on the
//! daemon's news while it stays there.

pub mod checkpoints;
mod chrome;
pub mod context;
pub mod processes;
mod resource;
mod seams;
pub mod summary;
#[cfg(test)]
pub(super) mod tests;
pub mod timeline;
pub mod todos;

use std::collections::BTreeMap;

use archductor_core::archcar::protocol::ArchcarEvent;

use super::workbench::{self, model::PanelId};
use crate::state::AppState;
use crate::strings::panels as copy;

pub use resource::{Read, Resource, Ticket, read};

/// One of the panels.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Panel {
    #[default]
    Summary,
    Todos,
    Checkpoints,
    Processes,
    Timeline,
    Context,
}

impl Panel {
    pub const ALL: [Self; 6] = [
        Self::Summary,
        Self::Todos,
        Self::Checkpoints,
        Self::Processes,
        Self::Timeline,
        Self::Context,
    ];

    #[must_use]
    pub const fn title(self) -> &'static str {
        match self {
            Self::Summary => copy::SUMMARY,
            Self::Todos => copy::TODOS,
            Self::Checkpoints => copy::CHECKPOINTS,
            Self::Processes => copy::PROCESSES,
            Self::Timeline => copy::TIMELINE,
            Self::Context => copy::CONTEXT,
        }
    }

    /// The workbench's name for this panel.
    #[must_use]
    pub const fn id(self) -> PanelId {
        match self {
            Self::Summary => PanelId::Summary,
            Self::Todos => PanelId::Todos,
            Self::Checkpoints => PanelId::Checkpoints,
            Self::Processes => PanelId::Processes,
            Self::Timeline => PanelId::Timeline,
            Self::Context => PanelId::Context,
        }
    }

    fn of(id: PanelId) -> Option<Self> {
        Self::ALL.into_iter().find(|panel| panel.id() == id)
    }
}

/// One workspace's panels.
#[derive(Default)]
pub struct Panels {
    /// The panels the workbench had on show when this was last checked.
    /// One that joins them is read; the rest keep what they have.
    pub shown: Vec<Panel>,
    pub summary: summary::State,
    pub todos: todos::State,
    pub checkpoints: checkpoints::State,
    pub processes: processes::State,
    pub timeline: timeline::State,
    pub context: context::State,
}

/// Every opened workspace's panels, by workspace name. A switch of machine
/// resets the whole screen, so two machines never share an entry.
#[derive(Default)]
pub struct State {
    open: BTreeMap<String, Panels>,
    /// What a workspace nobody has opened yet shows.
    blank: Panels,
}

impl State {
    #[must_use]
    pub fn of(&self, workspace: &str) -> &Panels {
        self.open.get(workspace).unwrap_or(&self.blank)
    }

    /// `None` for a workspace that is not open: an answer that arrives for
    /// one has nowhere to go, and is dropped.
    pub fn of_mut(&mut self, workspace: &str) -> Option<&mut Panels> {
        self.open.get_mut(workspace)
    }

    fn rename(&mut self, from: &str, to: &str) {
        if let Some(panels) = self.open.remove(from) {
            self.open.insert(to.to_owned(), panels);
        }
    }
}

#[derive(Debug, Clone)]
pub enum Msg {
    /// The workspace came on screen. Everything on show is read again, in
    /// every pane: news was not followed for any of them while away.
    Show(String),
}

pub fn update(app: &mut AppState, msg: Msg) {
    match msg {
        Msg::Show(workspace) => {
            let mut names = panes(app);
            names.push(workspace);
            for name in names {
                app.screens.workspace.panels.open.entry(name).or_default().shown.clear();
            }
            sync(app);
        }
    }
}

/// The workspaces on screen, one per pane, with focus or without: a pane
/// without focus draws its panels too when its layout has no chat. None
/// while another screen is showing: the panes are remembered, not drawn.
fn panes(app: &AppState) -> Vec<String> {
    if app.nav.workspace().is_none() {
        return Vec::new();
    }
    super::update::layout(app)
        .workspaces
        .iter()
        .filter_map(|id| app.inventory.workspaces().iter().find(|facts| facts.id == *id))
        .map(|facts| facts.name.clone())
        .collect()
}

/// The panels the workbench is drawing for `workspace`, in its own layout:
/// the tab showing in each group that is not folded away. A pane without
/// focus draws only the group holding its chat, as the workbench view does,
/// or the whole layout when it has no chat. Empty for a workspace in no
/// pane.
fn showing(app: &AppState, workspace: &str) -> Vec<Panel> {
    if !panes(app).iter().any(|name| name == workspace) {
        return Vec::new();
    }
    let facts = app.inventory.workspace(workspace);
    let panes = super::update::layout(app);
    let focused = facts.is_some_and(|facts| panes.workspaces.get(panes.focused) == Some(&facts.id));
    let layout = &workbench::active_for(app, facts).layout;
    let only = if focused {
        None
    } else {
        layout.leaf_of(PanelId::Chat).map(|leaf| leaf.id.as_str())
    };
    layout
        .leaves()
        .into_iter()
        .filter(|leaf| only.is_none_or(|id| leaf.id == id))
        .filter(|leaf| !leaf.collapsed)
        .filter_map(|leaf| leaf.active_panel().and_then(Panel::of))
        .collect()
}

/// Read each panel that has come on show since the last look, in every
/// pane: a tab was chosen, a group unfolded, the layout changed. `true`
/// when one did.
pub fn sync(app: &mut AppState) -> bool {
    let mut any = false;
    // Not `||`: it would skip the next pane once one had read something.
    for workspace in panes(app) {
        if sync_one(app, &workspace) {
            any = true;
        }
    }
    any
}

/// [`sync`] for the one workspace in a pane.
fn sync_one(app: &mut AppState, workspace: &str) -> bool {
    let showing = showing(app, workspace);
    let chat = seams::current_chat(app, workspace);
    // A pane restored without focus was never shown, but is on screen.
    let panels = app
        .screens
        .workspace
        .panels
        .open
        .entry(workspace.to_owned())
        .or_default();
    // The Summary's "Current chat" is about the chat on show in the pane.
    // Another chat chosen there means another context to read.
    let chat_moved = showing.contains(&Panel::Summary)
        && panels.shown.contains(&Panel::Summary)
        && panels.summary.chat_id != chat;
    if chat_moved {
        load(app, workspace, Panel::Summary);
        return true;
    }
    if panels.shown == showing {
        return false;
    }
    let arrived: Vec<Panel> = showing
        .iter()
        .copied()
        .filter(|panel| !panels.shown.contains(panel))
        .collect();
    panels.shown = showing;
    for panel in &arrived {
        load(app, workspace, *panel);
    }
    !arrived.is_empty()
}

/// Read what `panel` shows. A panel already on screen keeps what it has
/// until the answer lands.
fn load(app: &mut AppState, workspace: &str, panel: Panel) {
    match panel {
        Panel::Summary => summary::update(app, workspace, summary::Msg::Load),
        Panel::Todos => todos::update(app, workspace, todos::Msg::Load),
        Panel::Checkpoints => checkpoints::update(app, workspace, checkpoints::Msg::Load),
        Panel::Processes => processes::update(app, workspace, processes::Msg::Load),
        Panel::Timeline => timeline::update(app, workspace, timeline::Msg::Load),
        Panel::Context => context::update(app, workspace, context::Msg::Load),
    }
}

pub fn on_daemon_event(app: &mut AppState, event: &ArchcarEvent) {
    match event {
        ArchcarEvent::SummaryUpdated { workspace, .. }
        | ArchcarEvent::TaskUpdated { workspace, .. } => {
            if showing(app, workspace).contains(&Panel::Summary) {
                load(app, workspace, Panel::Summary);
            }
        }
        // The files or the branch moved: a comparison, the process list
        // and the timeline may all have something new to say.
        ArchcarEvent::WorkspaceGitChanged { workspace } => {
            for panel in showing(app, workspace) {
                if matches!(panel, Panel::Checkpoints | Panel::Processes | Panel::Timeline) {
                    load(app, workspace, panel);
                }
            }
        }
        ArchcarEvent::WorkspaceRenamed {
            old_name, new_name, ..
        } => {
            app.screens.workspace.panels.rename(old_name, new_name);
            // Answers still on their way were addressed to the old name.
            for panel in showing(app, new_name) {
                load(app, new_name, panel);
            }
        }
        _ => {}
    }
}

/// Events were missed, so the panels on screen are read again.
pub fn on_resync(app: &mut AppState) {
    for workspace in panes(app) {
        for panel in showing(app, &workspace) {
            load(app, &workspace, panel);
        }
    }
}
