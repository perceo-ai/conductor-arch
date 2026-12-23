//! The menu that brings a closed chat back.

use rune::El;
use rune_kit::Placement;

use super::closed;
use super::model;
use crate::domain::WorkspaceId;
use crate::state::AppState;
use crate::strings::chat_tabs as copy;
use crate::ui::menu::{Entry, Item, Menu};
use crate::ui::{self, Ui, icons};

#[must_use]
pub fn key(workspace: WorkspaceId) -> String {
    format!("closed-chats-{}", workspace.0)
}

pub fn view(app: &AppState, ui: &mut Ui, workspace: WorkspaceId) -> El {
    let key = key(workspace);
    let trigger = ui::icon_button(&icons::HISTORY, copy::CLOSED_CHATS).build(&ui.kit);
    Menu::new(&key, copy::CLOSED_CHATS)
        .placement(Placement::BottomEnd)
        .entries(entries(app, workspace))
        .build(app, ui, trigger)
}

/// The list when there is one, even an old one; otherwise how the read
/// stands.
fn entries(app: &AppState, workspace: WorkspaceId) -> Vec<Entry> {
    let closed = app.screens.workspace.chat_tabs.closed.get(&workspace);
    let Some(closed) = closed else {
        return vec![Entry::Heading(copy::CLOSED_LOADING.to_owned())];
    };
    match (closed.value(), closed.error()) {
        (Some(chats), _) if chats.is_empty() => {
            vec![Entry::Heading(copy::NO_CLOSED_CHATS.to_owned())]
        }
        (Some(chats), _) => chats
            .iter()
            .map(|chat| {
                let closed = chat.closed_at.as_deref().map(ui::ago);
                let name = copy::closed_row(
                    model::named(&chat.title),
                    chat.agent.display_name(),
                    closed.as_deref(),
                );
                let chat = chat.clone();
                Item::new(&chat.id.to_string(), &name, move |app| {
                    closed::reopen(app, workspace, chat.clone());
                })
                .into()
            })
            .collect(),
        (None, Some(error)) => vec![
            Entry::Heading(copy::CLOSED_FAILED.to_owned()),
            Entry::Heading(error.to_string()),
            Item::new("retry", copy::TRY_AGAIN, move |app| closed::read(app, workspace))
                .icon(&icons::REFRESH)
                .into(),
        ],
        (None, None) => vec![Entry::Heading(copy::CLOSED_LOADING.to_owned())],
    }
}
