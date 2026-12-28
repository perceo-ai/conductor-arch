//! Forking a chat: copying it, up to the end of a turn, into a new chat
//! beside it or into a workspace of its own.
//!
//! Both are in the menu under the answer that ends each finished turn
//! (`turn_footer`).

use archductor_core::archcar::protocol::{
    ArchcarChatThread, ArchcarRequest, ArchcarResponse, ForkWorkspaceRequest,
};

use super::state::Landing;
use super::update::adopt;
use super::model;
use crate::daemon::DaemonError;
use crate::domain::{ChatId, text};
use crate::expect_response;
use crate::screens::archductor;
use crate::state::{AppState, Route};
use crate::strings::chat_tabs as copy;
use crate::ui::overlay;
use crate::ui::toast::Toast;
use crate::update::{self as shell, save_prefs};

/// Whether `chat` can be forked. An Archductor cannot: a copy of its chat
/// would be an ordinary chat in a workspace nobody sees. The daemon refuses
/// it too.
#[must_use]
pub fn can_fork(app: &AppState, chat: ChatId) -> bool {
    archductor::chat_home(app, chat.0).is_none()
}

/// What the daemon says a fork made.
struct Forked {
    thread: ArchcarChatThread,
    workspace: String,
    created_workspace: bool,
}

/// Copy `chat` through the row at `through` into a new chat.
pub fn fork(app: &mut AppState, chat: ChatId, through: i64, new_workspace: bool) {
    if !can_fork(app, chat) {
        return;
    }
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
