//! What the workspace screen shows, worked out from state.

use super::chats;
use super::state::{ChatSummary, Restore};
use super::update::layout;
use crate::domain::WorkspaceFacts;
use crate::settings::SplitDirection;
use crate::state::{AppState, Load};

/// The chat line of a pane.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChatLine<'a> {
    Loading,
    Failed(&'a str),
    None,
    Showing(&'a ChatSummary),
}

/// One pane, ready to draw.
#[derive(Debug, Clone, Copy)]
pub struct Pane<'a> {
    pub index: usize,
    pub facts: &'a WorkspaceFacts,
    /// Whether this pane has the focus: it gets the full workbench.
    pub focused: bool,
    /// Whether there is another pane beside it.
    pub split: bool,
    pub chat: ChatLine<'a>,
    pub pull_request_url: Option<&'a str>,
}

#[derive(Debug)]
pub enum Showing<'a> {
    /// The daemon has not said which workspaces exist yet.
    Loading,
    /// It could not say; holds why.
    Unreachable(&'a str),
    /// The route names a workspace that is archived or being deleted.
    Archived(&'a WorkspaceFacts),
    Panes {
        panes: Vec<Pane<'a>>,
        direction: SplitDirection,
    },
}

#[must_use]
pub fn build(app: &AppState) -> Showing<'_> {
    if app.screens.workspace.restore == Restore::Owed {
        return match app.inventory.load() {
            Load::Failed(reason) => Showing::Unreachable(reason),
            Load::Pending | Load::Ready => Showing::Loading,
        };
    }
    let routed = app.nav.workspace().and_then(|name| app.inventory.workspace(name));
    if let Some(facts) = routed
        && !facts.lifecycle.in_sidebar()
    {
        return Showing::Archived(facts);
    }
    let layout = layout(app);
    let split = layout.workspaces.len() > 1;
    let panes: Vec<Pane<'_>> = layout
        .workspaces
        .iter()
        .enumerate()
        .filter_map(|(index, id)| {
            let listed = app.inventory.workspaces().iter();
            let facts = listed.filter(|facts| facts.id == *id).next()?;
            let summary = app.inventory.workspace_summary(&facts.name);
            Some(Pane {
                index,
                facts,
                focused: index == layout.focused,
                split,
                chat: chat_line(app, facts),
                pull_request_url: summary.and_then(|summary| summary.pull_request_url.as_deref()),
            })
        })
        .collect();
    if panes.is_empty() {
        // A route to a workspace the daemon no longer lists: the shell is
        // about to leave it.
        return Showing::Loading;
    }
    Showing::Panes {
        panes,
        direction: layout.direction,
    }
}

fn chat_line<'a>(app: &'a AppState, facts: &WorkspaceFacts) -> ChatLine<'a> {
    let Some(chats) = app.screens.workspace.chats.get(&facts.id) else {
        return ChatLine::Loading;
    };
    match (&chats.load, chats::selected(app, chats, facts.id)) {
        (_, Some(chat)) => ChatLine::Showing(chat),
        (Load::Pending, None) => ChatLine::Loading,
        (Load::Failed(reason), None) => ChatLine::Failed(reason),
        (Load::Ready, None) => ChatLine::None,
    }
}
