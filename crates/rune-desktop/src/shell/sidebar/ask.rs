//! The questions the sidebar asks before it changes something.

use super::update::{Msg, update};
use crate::state::AppState;
use crate::strings::sidebar_menus as copy;
use crate::ui::overlay;
use crate::ui::prompt::Prompt;

/// The key of a workspace's row: where focus goes back to.
pub fn workspace_key(workspace: &str) -> String {
    format!("workspace-{workspace}")
}

pub fn archductor_key(id: i64) -> String {
    format!("archductor-{id}")
}

pub fn rename(app: &mut AppState, workspace: &str) {
    let from = workspace.to_owned();
    let prompt = Prompt::input(
        copy::RENAME_TITLE,
        copy::NEW_NAME,
        workspace,
        copy::RENAME_CONFIRM,
        move |app, new_name| {
            let workspace = from.clone();
            update(
                app,
                Msg::Rename {
                    workspace,
                    new_name,
                },
            );
        },
    )
    .opener(&workspace_key(workspace));
    overlay::ask(app, prompt);
}

/// `opener` is the key that asked, which gets focus back.
pub fn duplicate(app: &mut AppState, workspace: &str, opener: &str) {
    let from = workspace.to_owned();
    let prompt = Prompt::input(
        copy::DUPLICATE_TITLE,
        copy::DUPLICATE_NAME,
        &copy::copy_name(workspace),
        copy::DUPLICATE_CONFIRM,
        move |app, new_name| {
            let workspace = from.clone();
            update(
                app,
                Msg::Duplicate {
                    workspace,
                    new_name,
                },
            );
        },
    )
    .opener(opener);
    overlay::ask(app, prompt);
}

pub fn archive(app: &mut AppState, workspace: &str) {
    let name = workspace.to_owned();
    let prompt = Prompt::confirm(
        &copy::archive_title(workspace),
        copy::ARCHIVE_DETAIL,
        copy::ARCHIVE_CONFIRM,
        move |app| update(app, Msg::Archive(name.clone())),
    )
    .start_on_cancel()
    .opener(&workspace_key(workspace));
    overlay::ask(app, prompt);
}

pub fn delete(app: &mut AppState, workspace: &str) {
    let branch = app
        .inventory
        .workspace(workspace)
        .map(|facts| facts.branch.clone())
        .unwrap_or_default();
    let name = workspace.to_owned();
    let prompt = Prompt::confirm(
        &copy::delete_title(workspace),
        &copy::delete_detail(&branch),
        copy::DELETE_CONFIRM,
        move |app| update(app, Msg::Delete(name.clone())),
    )
    .destructive()
    .opener(&workspace_key(workspace));
    overlay::ask(app, prompt);
}

pub fn remove_repository(app: &mut AppState, repository: &str) {
    let name = repository.to_owned();
    let prompt = Prompt::confirm(
        &copy::remove_repository_title(repository),
        copy::REMOVE_REPOSITORY_DETAIL,
        copy::REMOVE_CONFIRM,
        move |app| update(app, Msg::RemoveRepository(name.clone())),
    )
    .destructive();
    overlay::ask(app, prompt);
}

pub fn rename_archductor(app: &mut AppState, id: i64) {
    let Some(current) = app.inventory.archductor(id).map(|it| it.name.clone()) else {
        return;
    };
    let prompt = Prompt::input(
        copy::RENAME_ARCHDUCTOR_TITLE,
        copy::NEW_NAME,
        &current,
        copy::RENAME_CONFIRM,
        move |app, name| update(app, Msg::RenameArchductor { id, name }),
    )
    .opener(&archductor_key(id));
    overlay::ask(app, prompt);
}

pub fn delete_archductor(app: &mut AppState, id: i64) {
    let Some(name) = app.inventory.archductor(id).map(|it| it.name.clone()) else {
        return;
    };
    let prompt = Prompt::confirm(
        &copy::delete_title(&name),
        copy::DELETE_ARCHDUCTOR_DETAIL,
        copy::DELETE_CONFIRM,
        move |app| update(app, Msg::DeleteArchductor(id)),
    )
    .destructive()
    .opener(&archductor_key(id));
    overlay::ask(app, prompt);
}
