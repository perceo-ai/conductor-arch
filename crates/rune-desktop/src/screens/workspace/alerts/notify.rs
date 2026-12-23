//! The four events that become system notifications: an agent asking, a
//! turn ending, a session failing, and a background task finishing.
//!
//! What a notification says is built by core, the same function the phone's
//! pushes come from, so the two read alike. This module supplies what the
//! app knows about the chat, and decides whether to interrupt at all.

use archductor_core::archcar::protocol::{ArchcarEvent, ArchcarRequest, ArchcarResponse};
use archductor_core::notifications::{NotificationContext, event_notification_in};

use super::model;
use crate::domain::alerts::{Sight, notifies};
use crate::expect_response;
use crate::os::alerts::Notice;
use crate::state::AppState;
use crate::strings;

/// What the app knows about the chat an event names. Every part is
/// optional: a missing one costs detail, never the notification.
#[derive(Debug, Clone, Default)]
struct Context {
    workspace: Option<String>,
    chat_title: Option<String>,
    model: Option<String>,
    provider: Option<String>,
}

/// What a notifying event is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Subject {
    Chat(i64),
    /// A background task, or an error that names no chat.
    NoChat,
}

/// What `event` is about, if it is an event that notifies.
const fn subject(event: &ArchcarEvent) -> Option<Subject> {
    match event {
        ArchcarEvent::ProviderInteractionRequested { interaction } => {
            Some(Subject::Chat(interaction.thread_id))
        }
        ArchcarEvent::TurnCompleted { thread_id, .. }
        | ArchcarEvent::SessionError {
            thread_id: Some(thread_id),
            ..
        } => Some(Subject::Chat(*thread_id)),
        ArchcarEvent::SessionError {
            thread_id: None, ..
        }
        | ArchcarEvent::BackgroundTaskUpdated { .. } => Some(Subject::NoChat),
        _ => None,
    }
}

pub fn on_event(app: &mut AppState, event: &ArchcarEvent) {
    let Some(subject) = subject(event) else {
        return;
    };
    let sight = match subject {
        Subject::NoChat => Sight::NoChat,
        Subject::Chat(thread_id) if model::on_screen(app, thread_id) => Sight::OnScreen,
        Subject::Chat(_) => Sight::OffScreen,
    };
    if !notifies(app.os.window_focused, sight) {
        return;
    }
    let Subject::Chat(thread_id) = subject else {
        post(app, event, &Context::default());
        return;
    };
    let archductors = app.inventory.archductors();
    if let Some(archductor) = archductors.iter().find(|one| one.thread_id == thread_id) {
        // An Archductor's chat lives in a hidden workspace whose name means
        // nothing to a person. Name the Archductor instead.
        let context = Context {
            workspace: Some(strings::alerts::ARCHDUCTOR.to_owned()),
            chat_title: Some(archductor.name.clone()),
            model: None,
            provider: Some(archductor.provider.clone()),
        };
        post(app, &without_workspace(event), &context);
        return;
    }
    let asked_in = match event {
        ArchcarEvent::ProviderInteractionRequested { interaction } => {
            Some(interaction.workspace.as_str())
        }
        _ => None,
    };
    let Some(workspace) = model::place(app, thread_id).or(asked_in).map(str::to_owned) else {
        post(app, event, &Context::default());
        return;
    };
    // The chat's title and agent come from its workspace's list. One small
    // read per notification, and only for one that will be shown.
    let event = event.clone();
    let request = ArchcarRequest::ListChatThreads {
        workspace: workspace.clone(),
    };
    app.daemon.request(request, move |app, response| {
        let listed = response.and_then(|response| {
            expect_response!(response, ArchcarResponse::ChatThreads { threads, .. } => threads)
        });
        let chat = listed
            .ok()
            .and_then(|chats| chats.into_iter().find(|chat| chat.id == thread_id));
        let context = chat.map_or_else(Context::default, |chat| Context {
            workspace: None,
            chat_title: Some(chat.title),
            model: chat.model,
            provider: Some(chat.provider),
        });
        let context = Context {
            workspace: Some(workspace),
            ..context
        };
        post(app, &event, &context);
    });
}

/// The same event with the workspace it names blanked, so the wording
/// falls back to the one the app supplies.
fn without_workspace(event: &ArchcarEvent) -> ArchcarEvent {
    let mut event = event.clone();
    if let ArchcarEvent::ProviderInteractionRequested { interaction } = &mut event {
        interaction.workspace.clear();
    }
    event
}

fn post(app: &AppState, event: &ArchcarEvent, context: &Context) {
    // With nothing known about the chat, the wording would fall back to
    // the chat's number, which means nothing to a person. The product's
    // name says at least who is asking.
    let nameless = context.workspace.is_none() && context.chat_title.is_none();
    let workspace = if nameless {
        Some(strings::APP_NAME)
    } else {
        context.workspace.as_deref()
    };
    let context = NotificationContext {
        workspace,
        chat_title: context.chat_title.as_deref(),
        model: context.model.as_deref(),
        provider: context.provider.as_deref(),
    };
    let Some(built) = event_notification_in(event, context) else {
        return;
    };
    let notice = Notice {
        id: built.id,
        title: built.title,
        body: built.body,
        thread_id: built.thread_id,
    };
    app.os.alerts.notify(&app.os.log, notice);
}
