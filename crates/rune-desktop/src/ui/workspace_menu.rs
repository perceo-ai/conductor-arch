//! What a person can do to a workspace from a page that lists one: the
//! same entries, in the same order, as its row in the sidebar offers. The
//! splits, the duplicate, the ways out of the app, the other machines and
//! "More actions…" are the sidebar's own entries.
//!
//! One set of entries, offered two ways so nothing needs a right-click:
//! [`context`] on the row (also the Menu key and Shift+F10), and
//! [`button`], a "more" button beside it. Anything that hides or discards
//! work asks first.

use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse};
use rune::El;

use super::menu::{self, Entry, Item, Menu};
use super::overlay;
use super::prompt::Prompt;
use super::toast::Toast;
use super::{Ui, icon_button, icons};
use crate::daemon::DaemonError;
use crate::domain::Lifecycle;
use crate::domain::text::workspace_title;
use crate::shell::sidebar::menus as sidebar;
use crate::state::{AppState, Route};
use crate::strings::workspaces as copy;
use crate::update::{Msg, update};

/// The menu's entries for the workspace called `name`, as it stands now.
/// Empty when the workspace is gone. `opener` is the key that gets focus
/// back from a dialog an entry opens.
#[must_use]
pub fn entries(app: &AppState, name: &str, opener: &str) -> Vec<Entry> {
    let Some(facts) = app.inventory.workspace(name) else {
        return Vec::new();
    };
    let pinned = app
        .prefs
        .view(&app.daemon.identity())
        .pinned_workspaces
        .contains(&facts.id);
    let act = |run: fn(&mut AppState, &str)| {
        let name = name.to_owned();
        move |app: &mut AppState| run(app, &name)
    };
    let is_archived = facts.lifecycle == Lifecycle::Archived;
    let lifecycle = if is_archived {
        Item::new("restore", copy::RESTORE, act(restore)).icon(&icons::HISTORY)
    } else {
        Item::new("archive", copy::ARCHIVE_ITEM, act(ask_archive))
    };
    let mut entries: Vec<Entry> = vec![Item::new("open", copy::OPEN, act(open)).into()];
    // An archived workspace cannot be opened in a split.
    if !is_archived {
        entries.extend(sidebar::splits(name));
    }
    entries.extend([
        Entry::Separator,
        Item::new(
            "pin",
            if pinned { copy::UNPIN } else { copy::PIN },
            act(|app, name| update(app, Msg::TogglePin(name.to_owned()))),
        )
        .into(),
        Item::new("rename", copy::RENAME, act(ask_rename))
            .icon(&icons::PENCIL)
            .into(),
    ]);
    entries.extend(sidebar::places(app, name, opener));
    entries.extend([
        Entry::Separator,
        lifecycle.into(),
        Item::new("delete", copy::DELETE_ITEM, act(ask_delete))
            .destructive()
            .into(),
        Entry::Separator,
        sidebar::more_actions(name, opener),
    ]);
    entries
}

/// Give `row` the workspace menu on right-click, the Menu key and
/// Shift+F10. `opener` is `row`'s key, which gets focus back.
#[must_use]
pub fn context(row: El, opener: &str, name: &str) -> El {
    let label = copy::actions_for(&workspace_title(name));
    let name = name.to_owned();
    let key = opener.to_owned();
    menu::context(row, opener, &label, move |app| entries(app, &name, &key))
}

/// A "more" button that opens the workspace menu. `key` names this copy of
/// the menu, so two lists can each have one for the same workspace; the
/// button is keyed `<key>-button`.
pub fn button(app: &AppState, ui: &mut Ui, key: &str, name: &str) -> El {
    let label = copy::actions_for(&workspace_title(name));
    let trigger = icon_button(&icons::ELLIPSIS, &label).build(&ui.kit);
    // The button the menu itself gives focus back to.
    let opener = format!("{key}-button");
    Menu::new(key, &label)
        .entries(entries(app, name, &opener))
        .build(app, ui, trigger)
}

fn open(app: &mut AppState, name: &str) {
    update(
        app,
        Msg::Navigate(Route::Workspace {
            name: name.to_owned(),
        }),
    );
}

/// Bring an archived workspace back. Nothing is lost by it, so it does not
/// ask.
pub fn restore(app: &mut AppState, name: &str) {
    let done = copy::restored(&workspace_title(name));
    send(
        app,
        ArchcarRequest::RestoreWorkspace {
            workspace: name.to_owned(),
        },
        move |_| done,
        copy::RESTORE_FAILED,
    );
}

fn ask_archive(app: &mut AppState, name: &str) {
    let title = workspace_title(name);
    let name = name.to_owned();
    let prompt = Prompt::confirm(
        &copy::archive_title(&title),
        copy::ARCHIVE_DETAIL,
        copy::ARCHIVE,
        move |app| {
            let done = copy::archived(&workspace_title(&name));
            send(
                app,
                ArchcarRequest::ArchiveWorkspace {
                    workspace: name.clone(),
                    remove_worktree: false,
                },
                move |_| done,
                copy::ARCHIVE_FAILED,
            );
        },
    )
    .start_on_cancel();
    overlay::ask(app, prompt);
}

fn ask_delete(app: &mut AppState, name: &str) {
    let Some(branch) = app
        .inventory
        .workspace(name)
        .map(|facts| facts.branch.clone())
    else {
        return;
    };
    let title = workspace_title(name);
    let name = name.to_owned();
    let prompt = Prompt::confirm(
        &copy::delete_title(&title),
        &copy::delete_detail(&branch),
        copy::DELETE,
        move |app| {
            let done = copy::deleting(&workspace_title(&name));
            send(
                app,
                ArchcarRequest::DeleteWorkspace {
                    workspace: name.clone(),
                    remove_worktree: true,
                    delete_branch: true,
                },
                move |_| done,
                copy::DELETE_FAILED,
            );
        },
    )
    .destructive();
    overlay::ask(app, prompt);
}

fn ask_rename(app: &mut AppState, name: &str) {
    let old_name = name.to_owned();
    let prompt = Prompt::input(
        &copy::rename_title(&workspace_title(name)),
        copy::NEW_NAME,
        name,
        copy::RENAME_CONFIRM,
        move |app, new_name| {
            if new_name == old_name {
                return;
            }
            let was = old_name.clone();
            app.daemon.clone().request(
                ArchcarRequest::RenameWorkspace {
                    workspace: old_name.clone(),
                    new_name,
                },
                move |app, response| {
                    let renamed = response.and_then(|response| {
                        crate::expect_response!(
                            response,
                            ArchcarResponse::WorkspaceUpdated { name } => name
                        )
                    });
                    match renamed {
                        Ok(now) => {
                            // Routes and lists follow at once; the read that
                            // follows confirms it.
                            app.inventory.rename_workspace(&was, &now);
                            app.nav.rename_workspace(&was, &now);
                            finished(app, Ok(copy::renamed(&workspace_title(&now))), "");
                        }
                        Err(error) => finished(app, Err(error), copy::RENAME_FAILED),
                    }
                },
            );
        },
    );
    overlay::ask(app, prompt);
}

/// Ask the daemon to change a workspace, then say how it went and read the
/// lists again.
fn send(
    app: &mut AppState,
    request: ArchcarRequest,
    done: impl FnOnce(&ArchcarResponse) -> String + Send + 'static,
    failed: &'static str,
) {
    app.daemon.clone().request(request, move |app, response| {
        finished(app, response.map(|response| done(&response)), failed);
    });
}

fn finished(app: &mut AppState, outcome: Result<String, DaemonError>, failed: &str) {
    match outcome {
        Ok(message) => {
            overlay::toast(app, Toast::success(&message));
            update(app, Msg::Refresh);
        }
        // The app moved to another machine first: nothing here to report.
        Err(DaemonError::Superseded) => {}
        Err(error) => {
            overlay::toast(app, Toast::error(failed).detail(&error.to_string()));
        }
    }
}
