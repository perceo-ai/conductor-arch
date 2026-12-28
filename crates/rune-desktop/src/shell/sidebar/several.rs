//! What can be done to several selected workspaces at once: the menu on any
//! of their rows, and the bar at the foot of the sidebar that counts them.
//!
//! The service takes one workspace per request, so they are sent one after
//! the other. One that is refused does not stop the rest, and the person is
//! told once at the end.

use std::collections::VecDeque;

use archductor_core::archcar::protocol::ArchcarRequest;
use rune::{El, el, row};

use super::arrange;
use super::selection::{clear, selected};
use crate::daemon::DaemonError;
use crate::domain::WorkspaceId;
use crate::state::AppState;
use crate::strings::sidebar_arrange as copy;
use crate::theme::{space, typography};
use crate::ui::menu::{Entry, Item, Menu};
use crate::ui::prompt::Prompt;
use crate::ui::toast::Toast;
use crate::ui::{self, Ui, icons, overlay};
use crate::update::{self as shell, save_prefs};

/// Everything that can be done to these workspaces together.
pub fn menu(app: &AppState, workspaces: &[(WorkspaceId, String)]) -> Vec<Entry> {
    let ids: Vec<WorkspaceId> = workspaces.iter().map(|(id, _)| *id).collect();
    let names: Vec<String> = workspaces.iter().map(|(_, name)| name.clone()).collect();
    let pinned = &app.prefs.view(&app.daemon.identity()).pinned_workspaces;
    let all_pinned = ids.iter().all(|id| pinned.contains(id));
    let mut entries = vec![
        Entry::Heading(copy::selected(ids.len())),
        Item::new(
            "pin",
            if all_pinned {
                copy::UNPIN_ALL
            } else {
                copy::PIN_ALL
            },
            {
                let ids = ids.clone();
                move |app| pin(app, &ids, !all_pinned)
            },
        )
        .icon(&icons::ARROW_UP)
        .into(),
    ];
    entries.extend(arrange::sections(app, &ids));
    let archived = names.clone();
    entries.extend([
        Entry::Separator,
        Item::new("archive", copy::ARCHIVE_ALL, move |app| {
            archive(app, archived.clone());
        })
        .into(),
        Item::new("delete", copy::DELETE_ALL, move |app| {
            ask_delete(app, names.clone());
        })
        .destructive()
        .into(),
    ]);
    entries
}

/// "3 workspaces selected", with their menu and a way out. `None` while
/// nothing is selected.
pub fn bar(app: &AppState, ui: &mut Ui) -> Option<El> {
    let chosen = selected(app);
    if chosen.is_empty() {
        return None;
    }
    let trigger = ui::icon_button(&icons::ELLIPSIS, copy::SELECTION_MENU)
        .build(&ui.kit)
        .no_focus_follows();
    let menu = Menu::new("selection-menu", copy::SELECTION_MENU)
        .entries(menu(app, &chosen))
        .build(app, ui, trigger);
    let done = ui::icon_button(&icons::X, copy::CLEAR_SELECTION)
        .on_press(clear)
        .build(&ui.kit)
        .key("selection-clear")
        .no_focus_follows();
    let count = ui::label(
        &copy::selected(chosen.len()),
        typography::SMALL,
        ui.theme.text.label,
    )
    .truncate()
    .shrink()
    .role("status");
    Some(
        row()
            .w_full()
            .px(space::MD)
            .gap(space::HAIR)
            .items_center()
            .child(count)
            .child(el().grow(1.0).a11y_hidden())
            .child(menu)
            .child(done)
            .key("selection-bar"),
    )
}

fn pin(app: &mut AppState, workspaces: &[WorkspaceId], pinned: bool) {
    let daemon = app.daemon.identity();
    let pins = &mut app.prefs.view_mut(&daemon).pinned_workspaces;
    for workspace in workspaces {
        if pinned {
            pins.insert(*workspace);
        } else {
            pins.remove(workspace);
        }
    }
    save_prefs(app);
}

/// Archiving keeps everything, so it is done at once and can be undone.
fn archive(app: &mut AppState, workspaces: Vec<String>) {
    clear(app);
    let batch = Batch {
        request: |workspace| ArchcarRequest::ArchiveWorkspace {
            workspace,
            remove_worktree: false,
        },
        failed: copy::archive_failed,
        done: |app, done| {
            let toast = Toast::success(&copy::archived(done.len()))
                .action(copy::UNDO, move |app| restore(app, done.clone()));
            overlay::toast(app, toast);
        },
    };
    run(app, batch, workspaces);
}

fn restore(app: &mut AppState, workspaces: Vec<String>) {
    let batch = Batch {
        request: |workspace| ArchcarRequest::RestoreWorkspace { workspace },
        failed: copy::restore_failed,
        done: |_, _| {},
    };
    run(app, batch, workspaces);
}

fn ask_delete(app: &mut AppState, workspaces: Vec<String>) {
    let title = copy::delete_title(workspaces.len());
    let detail = copy::delete_detail(&workspaces);
    let prompt = Prompt::confirm(&title, &detail, copy::DELETE_CONFIRM, move |app| {
        clear(app);
        let batch = Batch {
            request: |workspace| ArchcarRequest::DeleteWorkspace {
                workspace,
                remove_worktree: true,
                delete_branch: true,
            },
            failed: copy::delete_failed,
            done: |_, _| {},
        };
        run(app, batch, workspaces.clone());
    })
    .destructive();
    overlay::ask(app, prompt);
}

/// One request for each of several workspaces.
#[derive(Clone, Copy)]
struct Batch {
    request: fn(String) -> ArchcarRequest,
    /// Says how many of how many were refused.
    failed: fn(usize, usize) -> String,
    /// Runs with those that worked, when any did.
    done: fn(&mut AppState, Vec<String>),
}

fn run(app: &mut AppState, batch: Batch, workspaces: Vec<String>) {
    next(app, batch, workspaces.into(), Vec::new(), Vec::new());
}

fn next(
    app: &mut AppState,
    batch: Batch,
    mut left: VecDeque<String>,
    mut done: Vec<String>,
    mut refused: Vec<String>,
) {
    let Some(workspace) = left.pop_front() else {
        finish(app, batch, done, &refused);
        return;
    };
    let request = (batch.request)(workspace.clone());
    app.daemon
        .clone()
        .request(request, move |app, outcome| match outcome {
            Ok(_) => {
                done.push(workspace);
                next(app, batch, left, done, refused);
            }
            // The app moved to another machine: the rest is not for it.
            Err(DaemonError::Superseded) => {}
            Err(error) => {
                refused.push(copy::refused(&workspace, &error.to_string()));
                next(app, batch, left, done, refused);
            }
        });
}

fn finish(app: &mut AppState, batch: Batch, done: Vec<String>, refused: &[String]) {
    shell::update(app, shell::Msg::Refresh);
    if !refused.is_empty() {
        let title = (batch.failed)(refused.len(), refused.len() + done.len());
        overlay::toast(app, Toast::error(&title).detail(&refused.join("\n")));
    }
    if !done.is_empty() {
        (batch.done)(app, done);
    }
}

#[cfg(test)]
mod tests;
