//! Where a workspace can be opened from its pane's top bar.
//!
//! SEAM(WP-28 follow-up): today the only place is the pull request, opened
//! through `os::open`. Opening the workspace in an editor, a terminal or the
//! file manager is `os::open::entries`, which also knows to refuse local
//! paths on another machine; adding those means new variants on
//! [`OpenAction`] and entries in [`actions`]. The menu in `pane.rs` draws
//! whatever is listed.

use rune::Tx;

use super::model::Pane;
use crate::os;
use crate::state::AppState;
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

/// Do it. A problem is reported by `os::open`, in the notice line.
pub fn perform(action: &OpenAction, app: &mut AppState, tx: &mut Tx) {
    match action {
        OpenAction::PullRequest { url } => os::open::open_url(app, tx, url),
    }
}
