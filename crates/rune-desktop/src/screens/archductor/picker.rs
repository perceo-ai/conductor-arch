//! The watch picker: open workspaces by repository, each with its open
//! chats, every row a checkbox.
//!
//! Electron drew these as buttons with a checkbox role in a list with no
//! list items, and a chat covered by its workspace took focus and then
//! ignored the press. Here each repository is a named group under a
//! heading, and a covered chat is a disabled checkbox that says why.

use rune::{El, ScrollSpec, TextEdit, col};
use rune_kit::{Checkbox, TextInput};

use super::catalog::{ChatRef, Group, WorkspaceRow, groups, watchable};
use super::selection::{ChatCheck, Selection, WorkspaceCheck};
use super::update::{Msg, update};
use crate::screens::dialogs::form::{self, EditLens};
use crate::state::AppState;
use crate::strings::archductor as copy;
use crate::theme::{radius, size, space, typography};
use crate::ui::{Ui, label};

/// Draw the picker. `key` prefixes every element in it; `lens` reaches the
/// filter's text.
pub fn view(
    app: &AppState,
    ui: &Ui,
    key: &str,
    selection: &Selection,
    filter: &TextEdit,
    lens: impl EditLens,
) -> El {
    let theme = &ui.theme;
    let catalog = &app.screens.archductor.catalog;
    let search = TextInput::new(filter)
        .label(copy::FILTER)
        .placeholder(copy::FILTER)
        .width(None)
        .autofocus()
        .on_edit_opt(lens)
        .build(&ui.kit)
        .key(format!("{key}-filter"));
    let listed = groups(&app.inventory, catalog, &filter.text);
    let list = if listed.is_empty() {
        let words = if watchable(&app.inventory).next().is_none() {
            copy::NO_WORKSPACES
        } else {
            copy::NO_MATCH
        };
        col()
            .w_full()
            .padding(space::XL)
            .items_center()
            .child(label(words, typography::SMALL, theme.text.label))
            .key(format!("{key}-empty"))
    } else {
        // The scroll view keeps its own role, so the named group sits
        // inside it.
        col()
            .w_full()
            .max_h(size::PICKER_HEIGHT)
            .scroll(ScrollSpec { stick_bottom: false })
            .child(
                col()
                    .w_full()
                    .padding(space::MD)
                    .gap(space::LG)
                    .role("group")
                    .label(copy::PICKER)
                    .children(listed.iter().map(|group| repository(ui, key, group, selection)))
                    .key(format!("{key}-list")),
            )
    };
    let (workspaces, chats) = selection.counts();
    let mut picker = col()
        .w_full()
        .gap(space::MD)
        .child(form::note(ui, &format!("{key}-help"), copy::PICKER_HELP))
        .child(search)
        .child(
            col()
                .w_full()
                .radius(radius::MD)
                .border(size::BORDER, theme.border.hairline.into())
                .child(list),
        );
    if catalog.loading {
        picker = picker.child(form::note(ui, &format!("{key}-loading"), copy::LOADING_CHATS));
    } else if catalog.incomplete {
        picker = picker.child(form::note(ui, &format!("{key}-incomplete"), copy::CHATS_INCOMPLETE));
    }
    picker
        .child(
            label(&copy::picked(workspaces, chats), typography::SMALL_STRONG, theme.text.label)
                .role("status")
                .key(format!("{key}-summary")),
        )
        .key(key)
}

fn repository(ui: &Ui, key: &str, group: &Group<'_>, selection: &Selection) -> El {
    let heading = label(group.repository, typography::OVERLINE, ui.theme.text.faint)
        .role("heading")
        // The style draws capitals; a screen reader gets the name as it is.
        .label(group.repository)
        .key(format!("{key}-repository-{}", group.repository));
    let mut rows = vec![heading];
    for workspace in &group.workspaces {
        rows.push(workspace_row(ui, key, workspace, selection));
        for chat in &workspace.chats {
            rows.push(chat_row(ui, key, workspace.name, chat, selection));
        }
    }
    col()
        .w_full()
        .gap(space::SM)
        .role("group")
        .label(group.repository)
        .children(rows)
}

fn workspace_row(ui: &Ui, key: &str, workspace: &WorkspaceRow<'_>, selection: &Selection) -> El {
    let check = selection.workspace(workspace.name);
    let covers = match check {
        WorkspaceCheck::Some(picked) => copy::covers(Some(picked), workspace.total_chats),
        WorkspaceCheck::All | WorkspaceCheck::Off => copy::covers(None, workspace.total_chats),
    };
    let name = workspace.name.to_owned();
    Checkbox::new(check == WorkspaceCheck::All)
        .indeterminate(matches!(check, WorkspaceCheck::Some(_)))
        .label(workspace.name)
        .description(covers)
        .on_toggle(move |app: &mut AppState| update(app, Msg::ToggleWorkspace(name.clone())))
        .build(&ui.kit)
        .key(format!("{key}-workspace-{}", workspace.name))
}

fn chat_row(ui: &Ui, key: &str, workspace: &str, chat: &ChatRef, selection: &Selection) -> El {
    let check = selection.chat(workspace, chat.id);
    let title = if chat.title.is_empty() {
        copy::chat_number(chat.id)
    } else {
        chat.title.clone()
    };
    let row = Checkbox::new(check != ChatCheck::Off).label(title);
    let row = if check == ChatCheck::Covered {
        // Shown checked and disabled, with the reason as its description.
        row.description(copy::IMPLIED).aria_disabled(true)
    } else {
        let workspace = workspace.to_owned();
        let thread_id = chat.id;
        row.on_toggle(move |app: &mut AppState| {
            update(
                app,
                Msg::ToggleChat {
                    workspace: workspace.clone(),
                    thread_id,
                },
            );
        })
    };
    col()
        .w_full()
        .pl(space::XL)
        .child(row.build(&ui.kit).key(format!("{key}-chat-{}", chat.id)))
}
