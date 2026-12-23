//! The Archductor's one chat, as the composer needs it.
//!
//! A workspace chat is found among the chats of the open panes. An
//! Archductor's chat lives in a hidden workspace no pane shows, so the
//! composer asks here instead: where the chat lives, and how it runs.

use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse};
use archductor_core::archductors::Archductor;
use archductor_core::session_kind::SessionKind;

use crate::domain::ChatId;
use crate::expect_response;
use crate::screens::workspace::{ChatSummary, chat_summary};
use crate::state::AppState;
use crate::strings::archductor as copy;
use crate::ui::overlay;
use crate::ui::toast::Toast;

fn owner(app: &AppState, thread_id: i64) -> Option<&Archductor> {
    let mut all = app.inventory.archductors().iter();
    all.find(|archductor| archductor.thread_id == thread_id)
}

/// What is known of the chat before the daemon has listed it: the agent the
/// Archductor was made with, on that agent's defaults.
fn from_record(archductor: &Archductor) -> ChatSummary {
    ChatSummary {
        id: ChatId(archductor.thread_id),
        title: archductor.name.clone(),
        agent: SessionKind::new(&archductor.provider),
        model: None,
        effort: None,
        fast: false,
    }
}

/// The workspace chat `thread_id` lives in and how it runs, when it is the
/// chat of an Archductor.
#[must_use]
pub fn chat_home(app: &AppState, thread_id: i64) -> Option<(String, ChatSummary)> {
    let archductor = owner(app, thread_id)?;
    let listed = app.screens.archductor.chats.get(&thread_id).cloned();
    let summary = listed.unwrap_or_else(|| from_record(archductor));
    Some((archductor.workspace.clone(), summary))
}

/// The daemon accepted a change to how `chat` runs. Nothing happens unless
/// it is the chat of an Archductor.
pub fn chat_changed(app: &mut AppState, chat: ChatId, change: &impl Fn(&mut ChatSummary)) {
    let Some(known) = owner(app, chat.0).map(from_record) else {
        return;
    };
    change(app.screens.archductor.chats.entry(chat.0).or_insert(known));
}

/// Another agent's model was picked for an Archductor's chat. A workspace
/// would open a new chat for it; an Archductor has one chat, so say why
/// nothing changed.
pub fn agent_is_fixed(app: &mut AppState, thread_id: i64) {
    let Some(archductor) = owner(app, thread_id) else {
        return;
    };
    let agent = SessionKind::new(&archductor.provider).display_name();
    let toast = Toast::info(&copy::agent_is_fixed(&archductor.name, agent)).detail(copy::AGENT_IS_FIXED_HELP);
    overlay::toast(app, toast);
}

/// Read the model, effort and speed the chat of `archductor` was last told
/// to use. Until it answers, and if it fails, the agent's defaults show.
pub(super) fn load(app: &mut AppState, archductor: i64) {
    let Some(archductor) = app.inventory.archductor(archductor) else {
        return;
    };
    let thread_id = archductor.thread_id;
    let request = ArchcarRequest::ListChatThreads {
        workspace: archductor.workspace.clone(),
    };
    app.daemon.request(request, move |app, response| {
        let threads = response.and_then(|response| {
            expect_response!(response, ArchcarResponse::ChatThreads { threads, .. } => threads)
        });
        let listed = threads.ok().into_iter().flatten();
        if let Some(thread) = listed.into_iter().find(|thread| thread.id == thread_id) {
            let chats = &mut app.screens.archductor.chats;
            chats.insert(thread_id, chat_summary(thread.into()));
        }
    });
}
