//! The workspace's smaller panels: Summary, Todos, Checkpoints, Processes,
//! Timeline and Context (PARITY.md WP-19). One module each, with its own
//! state, update and view. They share [`Resource`] for what they read from
//! the daemon and `chrome` for how reading, failing and feedback are drawn.
//!
//! [`view`] is a stand-in host: a tab strip over the six.
//! replace with WP-08 workbench, which places each panel in its layout; the
//! panels themselves do not change.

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
use rune::{El, col, row};
use rune_kit::Divider;

use crate::state::AppState;
use crate::strings::panels as copy;
use crate::theme::space;
use crate::ui::{Segments, Ui};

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

    fn index(self) -> usize {
        Self::ALL
            .iter()
            .position(|panel| *panel == self)
            .unwrap_or(0)
    }
}

/// One workspace's panels.
#[derive(Default)]
pub struct Panels {
    /// The panel the stand-in host is showing.
    pub active: Panel,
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
    /// The person chose a panel.
    Pick { workspace: String, panel: Panel },
}

pub fn update(app: &mut AppState, msg: Msg) {
    match msg {
        Msg::Show(workspace) => {
            let state = &mut app.screens.workspace.panels;
            state.open.entry(workspace.clone()).or_default();
            // The workbench can show any of them at once, so all are read.
            for panel in Panel::ALL {
                load(app, &workspace, panel);
            }
        }
        Msg::Pick { workspace, panel } => {
            if let Some(panels) = app.screens.workspace.panels.of_mut(&workspace) {
                panels.active = panel;
                load(app, &workspace, panel);
            }
        }
    }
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

/// Whether `workspace` is the one on screen. Panels re-read only for what
/// a person is looking at; anything else is read when it is next shown.
fn showing(app: &AppState, workspace: &str) -> bool {
    app.nav.workspace() == Some(workspace)
}

pub fn on_daemon_event(app: &mut AppState, event: &ArchcarEvent) {
    match event {
        ArchcarEvent::SummaryUpdated { workspace, .. }
        | ArchcarEvent::TaskUpdated { workspace, .. } => {
            if showing(app, workspace) {
                load(app, workspace, Panel::Summary);
            }
        }
        // The files or the branch moved: a comparison, the process list
        // and the timeline may all have something new to say.
        ArchcarEvent::WorkspaceGitChanged { workspace } => {
            if showing(app, workspace) {
                for panel in [Panel::Checkpoints, Panel::Processes, Panel::Timeline] {
                    load(app, workspace, panel);
                }
            }
        }
        ArchcarEvent::WorkspaceRenamed {
            old_name, new_name, ..
        } => {
            app.screens.workspace.panels.rename(old_name, new_name);
            // Answers still on their way were addressed to the old name.
            if showing(app, new_name) {
                for panel in Panel::ALL {
                    load(app, new_name, panel);
                }
            }
        }
        _ => {}
    }
}

/// Events were missed, so the panels on screen are read again.
pub fn on_resync(app: &mut AppState) {
    if let Some(workspace) = app.nav.workspace().map(str::to_owned) {
        for panel in Panel::ALL {
            load(app, &workspace, panel);
        }
    }
}

/// One panel's body, for the workbench (WP-08) to place.
pub fn body(panel: Panel, app: &AppState, ui: &mut Ui, workspace: &str) -> El {
    match panel {
        Panel::Summary => summary::view(app, ui, workspace),
        Panel::Todos => todos::view(app, ui, workspace),
        Panel::Checkpoints => checkpoints::view(app, ui, workspace),
        Panel::Processes => processes::view(app, ui, workspace),
        Panel::Timeline => timeline::view(app, ui, workspace),
        Panel::Context => context::view(app, ui, workspace),
    }
}

/// All six behind one tab strip: for a place with a single slot.
pub fn view(app: &AppState, ui: &mut Ui, workspace: &str) -> El {
    let panels = app.screens.workspace.panels.of(workspace);
    let name = workspace.to_owned();
    let tabs = Panel::ALL
        .iter()
        .fold(Segments::tabs("workspace-panel-tabs", copy::TABS), |tabs, panel| {
            tabs.option(panel.title())
        })
        .selected(panels.active.index())
        .build(ui, move |app, index| {
            if let Some(panel) = Panel::ALL.get(index) {
                let workspace = name.clone();
                update(app, Msg::Pick { workspace, panel: *panel });
            }
        });
    let body = body(panels.active, app, ui, workspace);
    col()
        .w_full()
        .h_full()
        .min_h(0.0)
        .child(row().px(space::LG).py(space::MD).child(tabs))
        .child(Divider::horizontal().build(&ui.kit))
        .child(body)
        .key("workspace-panels")
}
