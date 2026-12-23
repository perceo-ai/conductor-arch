//! Where this package meets ones that have not landed. Each is one item
//! here, so swapping one out is one edit.

use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse};
use archductor_core::session_kind::SessionKind;

use super::model::Target;
use super::state::Problem;
use crate::daemon::DaemonError;
use crate::domain::ChatId;
use crate::expect_response;
use crate::screens::workspace::chats;
use crate::screens::workspace::file_tab;
use crate::state::AppState;
use crate::update::save_prefs;

/// `stand-in`: replace with WP-12's "new chat with this agent". Picking
/// another agent's model opens a new chat run by that agent, on that
/// model, and shows it.
pub fn open_chat_with(app: &mut AppState, from: &Target, agent: SessionKind, model: Option<String>) {
    // An Archductor has one chat, run by the agent it was made with.
    let Some(workspace) = from.workspace_id else {
        crate::screens::archductor::agent_is_fixed(app, from.thread_id);
        return;
    };
    let request = ArchcarRequest::CreateChatThread {
        workspace: from.workspace.clone(),
        provider: agent.as_str().to_owned(),
        title: String::new(),
    };
    let origin = from.thread_id;
    app.daemon.request(request, move |app, response| {
        let created = response.and_then(|response| {
            expect_response!(response, ArchcarResponse::ChatThreadCreated { thread } => thread.id)
        });
        match created {
            Ok(created) => {
                app.screens.workspace.composer.chat_mut(created).owed.model = model;
                let daemon = app.daemon.identity();
                let remembered = &mut app.prefs.view_mut(&daemon).last_chats;
                remembered.insert(workspace, ChatId(created));
                save_prefs(app);
                // A list asked for before the chat existed must not be the
                // one that decides whether it is remembered.
                chats::refresh(app, workspace);
            }
            Err(DaemonError::Superseded) => {}
            Err(error) => {
                let state = app.screens.workspace.composer.chat_mut(origin);
                state.problem = Some(Problem::Change(error.to_string()));
            }
        }
    });
}

/// Show the file behind a chip in the workspace's file tab (WP-16).
pub fn open_file(app: &mut AppState, workspace: &str, path: &str) {
    file_tab::update(
        app,
        file_tab::Msg::Open {
            workspace: workspace.to_owned(),
            path: path.to_owned(),
        },
    );
}
