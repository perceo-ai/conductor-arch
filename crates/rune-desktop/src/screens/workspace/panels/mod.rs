//! The workspace's smaller panels: Summary, Todos, Checkpoints, Processes,
//! Timeline and Context (PARITY.md WP-19). One module each, with its own
//! state, update and view. They share [`Resource`] for what they read from
//! the daemon and `chrome` for how reading, failing and feedback are drawn.
//!
//! The workbench (WP-08) places each panel in its layout and draws it
//! through [`body`]. A panel reads when it comes on screen ([`on_tick`])
//! and re-reads only while it stays there.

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
use rune::El;

use super::workbench::{self, model::PanelId};
use crate::state::AppState;
use crate::strings::panels as copy;
use crate::ui::Ui;

pub use resource::{Read, Resource, read};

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

    /// The panel the workbench places under `id`, if it is one of these.
    #[must_use]
    pub const fn from_id(id: PanelId) -> Option<Self> {
        match id {
            PanelId::Summary => Some(Self::Summary),
            PanelId::Todos => Some(Self::Todos),
            PanelId::Checkpoints => Some(Self::Checkpoints),
            PanelId::Processes => Some(Self::Processes),
            PanelId::Timeline => Some(Self::Timeline),
            PanelId::Context => Some(Self::Context),
            _ => None,
        }
    }
}

/// One workspace's panels.
#[derive(Default)]
pub struct Panels {
    /// The panels on screen as of the last frame, which are the ones that
    /// have been read and are kept up to date.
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
    /// The workspace came on screen.
    Show(String),
}

pub fn update(app: &mut AppState, msg: Msg) {
    match msg {
        // Nothing counts as read: the next frame reads what is on screen.
        Msg::Show(workspace) => {
            let state = &mut app.screens.workspace.panels;
            state.open.entry(workspace).or_default().shown.clear();
        }
    }
}

/// The panels the workbench is drawing now: the showing tab of every group
/// that is not folded away.
fn on_screen(app: &AppState) -> Vec<Panel> {
    workbench::active(app)
        .layout
        .leaves()
        .into_iter()
        .filter(|leaf| !leaf.collapsed)
        .filter_map(|leaf| leaf.active_panel().and_then(Panel::from_id))
        .collect()
}

/// Read every panel that came on screen since the last frame. Returns
/// whether anything was asked for.
pub fn on_tick(app: &mut AppState) -> bool {
    let Some(workspace) = app.nav.workspace().map(str::to_owned) else {
        return false;
    };
    let now = on_screen(app);
    let Some(panels) = app.screens.workspace.panels.of_mut(&workspace) else {
        return false;
    };
    if panels.shown == now {
        return false;
    }
    let before = std::mem::replace(&mut panels.shown, now.clone());
    let arrived: Vec<Panel> = now.into_iter().filter(|panel| !before.contains(panel)).collect();
    for panel in &arrived {
        load(app, &workspace, *panel);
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

/// The panels showing for `workspace`: none unless that workspace is the
/// one on screen. Panels re-read only for what a person is looking at;
/// anything else is read when it is next shown.
fn showing(app: &AppState, workspace: &str) -> Vec<Panel> {
    if app.nav.workspace() == Some(workspace) {
        app.screens.workspace.panels.of(workspace).shown.clone()
    } else {
        Vec::new()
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

/// Events were missed, so the panel on screen is read again.
pub fn on_resync(app: &mut AppState) {
    if let Some(workspace) = app.nav.workspace().map(str::to_owned) {
        for panel in showing(app, &workspace) {
            load(app, &workspace, panel);
        }
    }
}

/// Draw `panel` for `workspace`, in the place the workbench gives it.
pub fn body(app: &AppState, ui: &mut Ui, workspace: &str, panel: Panel) -> El {
    match panel {
        Panel::Summary => summary::view(app, ui, workspace),
        Panel::Todos => todos::view(app, ui, workspace),
        Panel::Checkpoints => checkpoints::view(app, ui, workspace),
        Panel::Processes => processes::view(app, ui, workspace),
        Panel::Timeline => timeline::view(app, ui, workspace),
        Panel::Context => context::view(app, ui, workspace),
    }
}
