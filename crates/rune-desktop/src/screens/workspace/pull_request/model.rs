//! What the views draw, derived from the inventory and this screen's state.

use super::state::Entry;
use crate::domain::pull_request::{Offer, Said, Strip};
use crate::state::AppState;

/// This workspace's entry, once the workspace has been on screen.
#[must_use]
pub fn entry<'a>(app: &'a AppState, workspace: &str) -> Option<&'a Entry> {
    app.screens.workspace.pull_request.entry(workspace)
}

/// Where the workspace's pull request stands and what to do next. `None`
/// for a workspace the daemon no longer lists.
#[must_use]
pub fn strip(app: &AppState, workspace: &str) -> Option<Strip> {
    let facts = app.inventory.workspace(workspace)?;
    let pushed_ahead = app
        .inventory
        .workspace_summary(workspace)
        .and_then(|summary| summary.branch_ahead);
    let checks = entry(app, workspace).and_then(|entry| entry.summary.as_ref());
    Some(Strip::of(facts, pushed_ahead, checks))
}

/// What the strip offers: the next step, and "Ship it".
#[must_use]
pub fn offer(app: &AppState, workspace: &str) -> Option<Offer> {
    let strip = strip(app, workspace)?;
    Some(entry(app, workspace).map_or_else(
        || Offer::of(&strip, &Said::default()),
        |entry| Offer::of(&strip, &entry.ship),
    ))
}

/// The pull request's page on GitHub.
#[must_use]
pub fn pull_request_url<'a>(app: &'a AppState, workspace: &str) -> Option<&'a str> {
    app.inventory
        .workspace_summary(workspace)?
        .pull_request_url
        .as_deref()
        .filter(|url| !url.is_empty())
}
