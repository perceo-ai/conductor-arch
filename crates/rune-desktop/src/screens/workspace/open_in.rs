//! Where a workspace can be opened from its pane's top bar.
//!
//! SEAM(WP-28): opening a workspace in an editor, a terminal or the file
//! manager needs the OS integration that work package builds (which apps are
//! installed, and refusing local paths on another machine). Until it lands
//! the only place is the pull request, which is a link. WP-28 adds its
//! variants to [`OpenAction`] and its entries to [`actions`]; the menu in
//! `pane.rs` draws whatever is listed.

use rune::Tx;

use super::model::Pane;
use crate::strings::workspace as copy;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OpenAction {
    /// The pull request's page, in the browser.
    PullRequest { url: String },
}

/// Every place this pane's workspace can be opened, in menu order.
#[must_use]
pub fn actions(pane: &Pane<'_>) -> Vec<OpenAction> {
    let pull_request = pane.pull_request_url.map(|url| OpenAction::PullRequest {
        url: url.to_owned(),
    });
    pull_request.into_iter().collect()
}

#[must_use]
pub const fn label(action: &OpenAction) -> &'static str {
    match action {
        OpenAction::PullRequest { .. } => copy::OPEN_PULL_REQUEST,
    }
}

/// The part of the menu item's key that names the action.
#[must_use]
pub const fn key(action: &OpenAction) -> &'static str {
    match action {
        OpenAction::PullRequest { .. } => "pull-request",
    }
}

/// Do it.
///
/// # Errors
/// A sentence for the person when the link could not be handed to the
/// system.
pub fn perform(action: &OpenAction, tx: &mut Tx) -> Result<(), String> {
    match action {
        OpenAction::PullRequest { url } => tx
            .open_url(url)
            .map_err(|_| copy::OPEN_PULL_REQUEST_FAILED.to_owned()),
    }
}
