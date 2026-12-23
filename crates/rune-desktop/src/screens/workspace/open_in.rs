//! Where a workspace can be opened from its pane's top bar: its folder in
//! the file manager and in each editor, and its pull request in the browser.
//!
//! The folder entries are `os::open::entries`, which knows that a folder on
//! another machine cannot be opened here. Those are still listed, turned
//! off, with the reason as their help text.

use std::path::PathBuf;

use rune::Tx;

use super::model::Pane;
use super::pull_request::model::pull_request_url;
use crate::domain::WorkspaceFacts;
use crate::os;
use crate::os::open::{Opener, PathKind};
use crate::state::AppState;
use crate::strings::workspace as copy;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OpenAction {
    /// The workspace's folder, in the file manager or an editor.
    Folder {
        opener: Opener,
        label: String,
        path: PathBuf,
        /// Why it cannot be done from here, when it cannot.
        unavailable: Option<String>,
        /// Its place among the folder entries, for its key.
        index: usize,
    },
    /// The pull request's page, in the browser.
    PullRequest { url: String },
}

/// The folder the menu opens: the workspace's own, or its repository's when
/// it has none yet.
fn folder<'a>(app: &'a AppState, workspace: &'a WorkspaceFacts) -> Option<&'a str> {
    let repository = app
        .inventory
        .repositories()
        .iter()
        .find(|repository| repository.name == workspace.repository)
        .map(|repository| repository.root_path.as_str());
    os::open::workspace_folder(Some(&workspace.path), repository)
}

/// Whether `workspace`'s pane has an Open menu: it does whenever there is a
/// folder or a pull request to offer. The shortcut that opens the menu asks
/// this, so it is on exactly when the menu is drawn.
#[must_use]
pub fn has_menu(app: &AppState, workspace: &WorkspaceFacts) -> bool {
    folder(app, workspace).is_some() || pull_request_url(app, &workspace.name).is_some()
}

/// Every place this pane's workspace can be opened, in menu order.
#[must_use]
pub fn actions(app: &AppState, pane: &Pane<'_>) -> Vec<OpenAction> {
    let folder = folder(app, pane.facts);
    let folders = folder.into_iter().flat_map(|folder| {
        os::open::entries(app, PathKind::Folder)
            .into_iter()
            .enumerate()
            .map(move |(index, entry)| OpenAction::Folder {
                opener: entry.opener,
                unavailable: entry.availability.reason().map(str::to_owned),
                label: entry.label,
                path: PathBuf::from(folder),
                index,
            })
    });
    let pull_request = pane.pull_request_url.map(|url| OpenAction::PullRequest {
        url: url.to_owned(),
    });
    folders.chain(pull_request).collect()
}

#[must_use]
pub fn label(action: &OpenAction) -> &str {
    match action {
        OpenAction::Folder { label, .. } => label,
        OpenAction::PullRequest { .. } => copy::OPEN_PULL_REQUEST,
    }
}

/// Why the action is turned off, when it is.
#[must_use]
pub fn unavailable(action: &OpenAction) -> Option<&str> {
    match action {
        OpenAction::Folder { unavailable, .. } => unavailable.as_deref(),
        OpenAction::PullRequest { .. } => None,
    }
}

/// The part of the menu item's key that names the action.
#[must_use]
pub fn key(action: &OpenAction) -> String {
    match action {
        OpenAction::Folder { index, .. } => format!("folder-{index}"),
        OpenAction::PullRequest { .. } => "pull-request".to_owned(),
    }
}

/// Do it. A problem is reported by `os::open`, in the notice line.
pub fn perform(action: &OpenAction, app: &mut AppState, tx: &mut Tx) {
    match action {
        OpenAction::Folder { opener, path, .. } => {
            os::open::open_path(app, path.clone(), *opener);
        }
        OpenAction::PullRequest { url } => os::open::open_url(app, tx, url),
    }
}
