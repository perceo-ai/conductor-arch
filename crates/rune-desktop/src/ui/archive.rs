//! Archiving a workspace, wherever it is asked for: the sidebar, a card, a
//! History row, the workspace dialog or the shortcut.
//!
//! Archiving hides a workspace and keeps everything in it, so it happens at
//! once and the message that says so offers to undo it. The one thing an
//! undo cannot give back is work that was under way, so that alone is asked
//! about first.

use archductor_core::archcar::protocol::ArchcarRequest;

use super::overlay;
use super::prompt::Prompt;
use super::toast::{Lifetime, Toast};
use crate::daemon::DaemonError;
use crate::domain::text::workspace_title;
use crate::state::{AppState, Route};
use crate::strings::workspaces as copy;
use crate::update::{Msg, update};

/// Archive the workspace called `name`, asking first only when something in
/// it would be cut short. `opener` is the key that gets focus back from the
/// question.
pub fn archive(app: &mut AppState, name: &str, opener: Option<&str>) {
    let interrupts = app
        .inventory
        .workspace(name)
        .is_some_and(|facts| facts.at_work() || facts.awaiting_input);
    if !interrupts {
        return archive_now(app, name);
    }
    let workspace = name.to_owned();
    let prompt = Prompt::confirm(
        &copy::archive_title(&workspace_title(name)),
        copy::ARCHIVE_DETAIL,
        copy::ARCHIVE,
        move |app| archive_now(app, &workspace),
    )
    .start_on_cancel();
    let prompt = match opener {
        Some(opener) => prompt.opener(opener),
        None => prompt,
    };
    overlay::ask(app, prompt);
}

fn archive_now(app: &mut AppState, name: &str) {
    let on_show = app.nav.workspace() == Some(name);
    // Gone from the lists at once: the service first stops what runs there
    // and runs the repository's archive script, which can take a while.
    app.inventory.put_away(name);
    let workspace = name.to_owned();
    let request = ArchcarRequest::ArchiveWorkspace {
        workspace: workspace.clone(),
        remove_worktree: false,
    };
    app.daemon
        .clone()
        .request(request, move |app, outcome| match outcome {
            Ok(_) => {
                let title = workspace_title(&workspace);
                let toast = Toast::success(&copy::archived(&title))
                    .lifetime(Lifetime::Long)
                    .action(copy::UNDO, move |app| undo(app, &workspace, on_show));
                overlay::toast(app, toast);
                update(app, Msg::Refresh);
            }
            // The app moved to another machine; the answer is not for it.
            Err(DaemonError::Superseded) => {}
            Err(error) => {
                app.inventory.bring_back(&workspace);
                let toast = Toast::error(copy::ARCHIVE_FAILED).detail(&error.to_string());
                overlay::toast(app, toast);
            }
        });
}

/// Bring `name` back, and show it again when it was on show.
fn undo(app: &mut AppState, name: &str, show: bool) {
    let name = name.to_owned();
    let request = ArchcarRequest::RestoreWorkspace {
        workspace: name.clone(),
    };
    app.daemon
        .clone()
        .request(request, move |app, outcome| match outcome {
            Ok(_) => {
                app.inventory.bring_back(&name);
                if show {
                    update(app, Msg::Navigate(Route::Workspace { name }));
                }
                update(app, Msg::Refresh);
            }
            Err(DaemonError::Superseded) => {}
            Err(error) => {
                let toast = Toast::error(copy::RESTORE_FAILED).detail(&error.to_string());
                overlay::toast(app, toast);
            }
        });
}
