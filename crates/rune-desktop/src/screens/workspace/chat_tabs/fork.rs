//! Forking a chat: copying it, up to the end of a turn, into a new chat
//! beside it or into a workspace of its own.
//!
//! The two actions sit under the answer that ends each finished turn. They
//! are plain buttons, always there, so neither needs a menu or a pointer.

use archductor_core::archcar::protocol::{
    ArchcarChatThread, ArchcarRequest, ArchcarResponse, ForkWorkspaceRequest,
};
use rune::{El, col, icon, row};

use super::super::chat::Chat;
use super::state::Landing;
use super::update::adopt;
use super::model;
use crate::daemon::DaemonError;
use crate::domain::chat::Generation;
use crate::domain::chat::timeline::ends_turn;
use crate::domain::{ChatId, text};
use crate::expect_response;
use crate::state::{AppState, Route};
use crate::strings::chat_tabs as copy;
use crate::theme::{Theme, radius, size, space, typography};
use crate::ui::toast::Toast;
use crate::ui::{icons, label, overlay};
use crate::update::{self as shell, save_prefs};

/// `drawn` is row `index` of `chat`. When that row ends a finished turn,
/// the fork actions go under it.
#[must_use]
pub fn attach(theme: &Theme, chat: &Chat, index: usize, drawn: El) -> El {
    // A message on its way means the newest turn is not over.
    let idle = chat.generation() == Generation::Idle && chat.pending.is_empty();
    if !ends_turn(&chat.rows, index, idle, chat.leading_user_turn) {
        return drawn;
    }
    let Some(row) = chat.rows.get(index) else {
        return drawn;
    };
    let Some(through) = row.timeline_seq else {
        return drawn;
    };
    let actions = actions(theme, ChatId(chat.thread_id), &row.id, through);
    col().w_full().child(drawn).child(actions)
}

/// The element key of a fork action: `which` under the row `row_id`.
#[must_use]
pub fn action_key(which: &str, row_id: &str) -> String {
    format!("fork-{which}-{}", row_id.replace('/', "_"))
}

fn actions(theme: &Theme, chat: ChatId, row_id: &str, through: i64) -> El {
    let button = |key: String, text: &str, help: &str, new_workspace: bool| {
        row()
            .h(size::ICON_BUTTON)
            .items_center()
            .px(space::SM)
            .radius(radius::SM)
            .hover(theme.overlay.hover.into())
            .child(label(text, typography::CAPTION_STRONG, theme.text.label))
            .role("button")
            .label(help)
            .help(help)
            .focusable(true)
            .on_press(move |app: &mut AppState| fork(app, chat, through, new_workspace))
            .key(key)
    };
    row()
        .items_center()
        .gap(space::XS)
        .pt(space::XS)
        .child(icon(&icons::GIT_BRANCH, size::ICON_SM).color(theme.text.faint.into()))
        .child(label(copy::FORK_LABEL, typography::CAPTION, theme.text.faint))
        .child(button(
            action_key("chat", row_id),
            copy::FORK_CHAT,
            copy::FORK_CHAT_HELP,
            false,
        ))
        .child(button(
            action_key("workspace", row_id),
            copy::FORK_WORKSPACE,
            copy::FORK_WORKSPACE_HELP,
            true,
        ))
}

/// What the daemon says a fork made.
struct Forked {
    thread: ArchcarChatThread,
    workspace: String,
    created_workspace: bool,
}

/// Copy `chat` through the row at `through` into a new chat.
pub fn fork(app: &mut AppState, chat: ChatId, through: i64, new_workspace: bool) {
    // One at a time: a fork into a workspace takes a moment, and a second
    // press must not make a second workspace.
    if !app.screens.workspace.chat_tabs.forking.insert(chat) {
        return;
    }
    let request = ArchcarRequest::ForkChatThread {
        thread_id: chat.0,
        through_message_id: None,
        through_timeline_seq: Some(through),
        new_workspace: new_workspace.then_some(ForkWorkspaceRequest {
            name: None,
            branch: None,
            base_ref: None,
        }),
        title: None,
    };
    app.daemon.request(request, move |app, response| {
        let forked = response.and_then(|response| {
            expect_response!(
                response,
                ArchcarResponse::ChatThreadForked { thread, workspace, created_workspace, .. } => Forked {
                    thread,
                    workspace,
                    created_workspace,
                }
            )
        });
        app.screens.workspace.chat_tabs.forking.remove(&chat);
        match forked {
            Ok(forked) => landed(app, forked),
            Err(DaemonError::Superseded) => {}
            Err(error) => {
                let toast = Toast::error(copy::FORK_FAILED).detail(&error.to_string());
                overlay::toast(app, toast);
            }
        }
    });
}

fn landed(app: &mut AppState, forked: Forked) {
    if forked.created_workspace {
        let title = text::workspace_title(&forked.workspace);
        overlay::toast(app, Toast::success(&copy::forked_into(&title)));
        app.screens.workspace.chat_tabs.landing = Some(Landing {
            workspace: forked.workspace,
            chat: ChatId(forked.thread.id),
        });
        // The workspace is new to the app: go to it once the daemon lists
        // it, which may be now.
        shell::update(app, shell::Msg::Refresh);
        land(app);
    } else if let Some(workspace) = model::id_of(app, &forked.workspace) {
        adopt(app, workspace, forked.thread);
        overlay::toast(app, Toast::success(copy::FORKED));
    }
}

/// Go to the workspace a fork made, on its forked chat, once the daemon
/// lists it.
pub fn land(app: &mut AppState) {
    let tabs = &app.screens.workspace.chat_tabs;
    let Some(landing) = &tabs.landing else {
        return;
    };
    let Some(workspace) = model::id_of(app, &landing.workspace) else {
        return;
    };
    let Some(landing) = app.screens.workspace.chat_tabs.landing.take() else {
        return;
    };
    // Remembered ahead of the list: the pane opens on the forked chat as
    // soon as its chats are read.
    let daemon = app.daemon.identity();
    app.prefs.view_mut(&daemon).last_chats.insert(workspace, landing.chat);
    save_prefs(app);
    let name = landing.workspace;
    shell::update(app, shell::Msg::Navigate(Route::Workspace { name }));
}
