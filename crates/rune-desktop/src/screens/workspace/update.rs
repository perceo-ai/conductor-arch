//! Every change the workspace screen makes.
//!
//! Two things move together here and must never disagree:
//!
//! - **the panes**, `prefs.view(daemon).panes`: the workspaces on screen, by
//!   id, so a rename cannot orphan one;
//! - **the route**: `Route::Workspace { name }` names the workspace in the
//!   pane with focus.
//!
//! Going to a workspace route puts that workspace in the focused pane
//! ([`enter`]). Moving focus or closing a pane re-points the route without
//! adding to the history ([`follow_focus`]). Opening beside or onto a pane is
//! a place the person went, so it adds to the history.
//!
//! Leaving the workspace page (for the dashboard, settings, anywhere) keeps
//! the panes: coming back to any workspace shows the split as it was left.

use std::collections::BTreeSet;

use archductor_core::archcar::protocol::ArchcarEvent;

use super::state::{DropZone, PaneMenu, Restore};
use super::{alerts, chats, panes};
use crate::domain::{ChatId, WorkspaceId};
use crate::settings::{PaneLayout, SplitDirection};
use crate::state::{AppState, Route};
use crate::{screens, update as shell};

#[derive(Debug, Clone)]
pub enum Msg {
    /// Give pane `0` or `1` the focus.
    FocusPane(usize),
    ClosePane(usize),
    /// Trade the two panes' places.
    SwapPanes,
    /// Put the two panes side by side, or one above the other.
    SetDirection(SplitDirection),
    /// Open the named workspace beside what is showing.
    OpenInSplit {
        name: String,
        direction: SplitDirection,
    },
    /// Show the named workspace in a pane, as a drop onto it does.
    OpenInPane {
        name: String,
        pane: usize,
    },
    /// A workspace dragged over the panes was let go on `zone`.
    Drop {
        name: String,
        zone: DropZone,
    },
    /// A dragged workspace is over this drop zone, or over none.
    DropHover(Option<DropZone>),
    /// Open this top-bar menu, or close it when it is the open one.
    ToggleMenu(PaneMenu),
    CloseMenu,
    /// Show this chat in its workspace's pane, and remember it.
    SelectChat {
        workspace: WorkspaceId,
        chat: ChatId,
    },
}

impl Msg {
    /// Whether this opens a workspace, which needs the daemon to have said
    /// which workspaces exist.
    const fn opens_a_workspace(&self) -> bool {
        matches!(
            self,
            Self::OpenInSplit { .. } | Self::OpenInPane { .. } | Self::Drop { .. }
        )
    }
}

pub fn update(app: &mut AppState, msg: Msg) {
    let state = &mut app.screens.workspace;
    if state.restore == Restore::Owed && msg.opens_a_workspace() {
        state.waiting.push((msg, app.nav.current().clone()));
        return;
    }
    match msg {
        Msg::FocusPane(index) => {
            if change(app, |layout| panes::focus(layout, index)) {
                follow_focus(app);
            }
        }
        Msg::ClosePane(index) => {
            app.screens.workspace.menu = None;
            if change(app, |layout| panes::close(layout, index)) {
                follow_focus(app);
                chats::sync(app);
            }
        }
        Msg::SwapPanes => {
            app.screens.workspace.menu = None;
            change(app, panes::swap);
        }
        Msg::SetDirection(direction) => {
            app.screens.workspace.menu = None;
            change(app, |layout| layout.direction = direction);
        }
        Msg::OpenInSplit { name, direction } => {
            go(app, name, |layout, id| panes::split(layout, id, direction));
        }
        Msg::OpenInPane { name, pane } => {
            go(app, name, |layout, id| panes::open_in(layout, id, pane));
        }
        Msg::Drop { name, zone } => {
            app.screens.workspace.drop_hover = None;
            let msg = match zone {
                DropZone::Here(pane) => Msg::OpenInPane { name, pane },
                DropZone::SplitRight => Msg::OpenInSplit {
                    name,
                    direction: SplitDirection::Right,
                },
                DropZone::SplitDown => Msg::OpenInSplit {
                    name,
                    direction: SplitDirection::Down,
                },
            };
            update(app, msg);
        }
        Msg::DropHover(zone) => app.screens.workspace.drop_hover = zone,
        Msg::ToggleMenu(menu) => {
            let open = &mut app.screens.workspace.menu;
            *open = (*open != Some(menu)).then_some(menu);
        }
        Msg::CloseMenu => app.screens.workspace.menu = None,
        Msg::SelectChat { workspace, chat } => chats::select(app, workspace, chat),
    }
}

/// The panes on screen for the selected machine.
#[must_use]
pub fn layout(app: &AppState) -> &PaneLayout {
    &app.prefs.view(&app.daemon.identity()).panes
}

/// Change the panes and remember the result. Returns whether anything
/// changed; when nothing did, nothing is written.
fn change(app: &mut AppState, edit: impl FnOnce(&mut PaneLayout)) -> bool {
    let mut next = layout(app).clone();
    edit(&mut next);
    if next == *layout(app) {
        return false;
    }
    let daemon = app.daemon.identity();
    app.prefs.view_mut(&daemon).panes = next;
    shell::save_prefs(app);
    true
}

/// The id of a workspace a pane may show: one the daemon lists and has not
/// archived.
fn openable(app: &AppState, name: &str) -> Option<WorkspaceId> {
    app.inventory
        .workspace(name)
        .filter(|facts| facts.lifecycle.in_sidebar())
        .map(|facts| facts.id)
}

fn name_of(app: &AppState, workspace: WorkspaceId) -> Option<&str> {
    app.inventory
        .workspaces()
        .iter()
        .find(|facts| facts.id == workspace)
        .map(|facts| facts.name.as_str())
}

/// Place the named workspace with `place`, then go to it: a new stop in the
/// history, since the person chose to look at something else.
fn go(app: &mut AppState, name: String, place: impl FnOnce(&mut PaneLayout, WorkspaceId)) {
    let Some(id) = openable(app, &name) else {
        return;
    };
    change(app, |layout| place(layout, id));
    // Usually this moves the route, and `enter` then finds the workspace
    // already in its pane. When the route already names it (it was on show
    // and only moved), there is nothing to go to.
    shell::update(app, shell::Msg::Navigate(Route::Workspace { name }));
    chats::sync(app);
}

/// The route just became a workspace: show it in the pane with focus, or
/// focus the pane that already has it.
pub fn enter(app: &mut AppState) {
    // Before the first inventory nothing can be opened: `restore` comes back
    // to this route once the daemon has said what exists.
    if app.screens.workspace.restore == Restore::Owed {
        return;
    }
    let Some(id) = app.nav.workspace().and_then(|name| openable(app, name)) else {
        return;
    };
    change(app, |layout| panes::open(layout, id));
    chats::sync(app);
}

/// Make the route name the workspace in the focused pane, without adding to
/// the history. With no pane left there is no workspace to show, and the
/// dashboard takes over.
fn follow_focus(app: &mut AppState) {
    if !matches!(app.nav.current(), Route::Workspace { .. }) {
        return;
    }
    let focused = panes::focused(layout(app)).and_then(|id| name_of(app, id));
    let target = focused.map_or(Route::Dashboard, |name| Route::Workspace {
        name: name.to_owned(),
    });
    if *app.nav.current() != target {
        app.nav.replace(target);
        screens::on_enter(app);
    }
}

/// The inventory was read afresh. A pane whose workspace was archived or
/// deleted closes; and the first time on this machine, the panes the person
/// left open are put back.
pub fn on_inventory(app: &mut AppState) {
    let open: BTreeSet<WorkspaceId> = app
        .inventory
        .workspaces()
        .iter()
        .filter(|facts| facts.lifecycle.in_sidebar())
        .map(|facts| facts.id)
        .collect();
    let closed = change(app, |layout| layout.retain(|id| open.contains(&id)));
    let state = &mut app.screens.workspace;
    if std::mem::replace(&mut state.restore, Restore::Done) == Restore::Owed {
        restore(app);
    } else {
        // The route may name a workspace no pane shows: the panes were
        // forgotten because another daemon now answers on this connection,
        // and it has a workspace of the same name. Show it.
        enter(app);
        if closed {
            follow_focus(app);
        }
    }
    // Every fresh read of the inventory (a daemon event, a reconnect, the
    // window coming back) is also when the chat lists may have moved on.
    chats::reload(app);
    alerts::on_inventory(app);
}

/// Whether the workspace on show is there only because the app reopened it
/// from what it remembered, and the person has gone nowhere since.
#[must_use]
pub fn reopened_unasked(app: &AppState) -> bool {
    let Some(reopened) = app.screens.workspace.reopened else {
        return false;
    };
    // By id: a rename moves the route's name and leaves the workspace.
    let on_show = app.nav.workspace().and_then(|name| app.inventory.workspace(name));
    !app.nav.can_go_back()
        && !app.nav.can_go_forward()
        && on_show.is_some_and(|facts| facts.id == reopened)
}

/// Put back what was on screen when the app last showed this machine.
///
/// The remembered panes were just checked against the daemon, so only
/// workspaces that still exist are left. What happens next depends on where
/// the person is:
///
/// - somewhere they went while the daemon was not answering: a workspace
///   opens on top of the restored panes, anything else is left alone;
/// - still where the app opened: it goes to the workspace that had focus, so
///   the app reopens where it was closed.
///
/// Then anything asked for meanwhile that could not be done yet is done,
/// unless the person has gone somewhere else since asking: where they are
/// now is the later wish, and an older request must not take them away.
fn restore(app: &mut AppState) {
    if app.nav.workspace().is_some() {
        enter(app);
    } else if app.nav.is_untouched()
        && let Some(id) = panes::focused(layout(app))
        && let Some(name) = name_of(app, id)
    {
        let name = name.to_owned();
        // Worth remembering only until the daemon has said which daemon
        // it is; after that the panes were checked against the right one.
        app.screens.workspace.reopened = app.sync.instance.is_none().then_some(id);
        app.nav.replace(Route::Workspace { name });
        // Arriving, as far as the rest of the screen is concerned.
        screens::on_enter(app);
    }
    let here = app.nav.current().clone();
    for (msg, asked_at) in std::mem::take(&mut app.screens.workspace.waiting) {
        if asked_at == here {
            update(app, msg);
        }
    }
}

pub fn on_daemon_event(app: &mut AppState, event: &ArchcarEvent) {
    match event {
        // Nothing to do for the panes on a rename: they hold ids, and the
        // shell has already re-pointed the route.
        ArchcarEvent::ChatThreadRenamed { thread_id, title } => {
            chats::renamed(app, ChatId(*thread_id), title);
        }
        // The daemon does not announce a chat being opened or closed; these
        // are the events that come with one. An inventory change is covered
        // by `on_inventory`, which the read it causes ends in.
        ArchcarEvent::SessionStarted { .. } | ArchcarEvent::SessionExited { .. } => {
            chats::reload(app);
        }
        _ => {}
    }
}
