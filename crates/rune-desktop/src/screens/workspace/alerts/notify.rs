//! The six events that become system notifications: an agent asking, an
//! Archductor asking for a decision, a turn ending, a session failing, a
//! background task finishing, and a schedule that paused itself.
//!
//! What a notification says is built by core, the same function the phone's
//! pushes come from, so the two read alike. This module supplies what the
//! app knows about the chat, and decides whether to interrupt at all. A chat
//! a running Archductor looks after never does: the Archductor is told, and
//! speaks for it.

use archductor_core::archcar::protocol::{ArchcarEvent, ArchcarRequest, ArchcarResponse};
use archductor_core::notifications::{NotificationContext, event_notification_in};

use super::find::{self, Home};
use super::{duty, left_open, model};
use crate::daemon::DaemonId;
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
    /// A background task, a schedule, or an error that names no chat.
    NoChat,
}

/// What `event` is about, if it is an event that notifies.
const fn subject(event: &ArchcarEvent) -> Option<Subject> {
    match event {
        ArchcarEvent::ProviderInteractionRequested { interaction } => {
            Some(Subject::Chat(interaction.thread_id))
        }
        ArchcarEvent::TurnCompleted { thread_id, .. }
        | ArchcarEvent::DecisionAsked { thread_id, .. }
        | ArchcarEvent::SessionError {
            thread_id: Some(thread_id),
            ..
        } => Some(Subject::Chat(*thread_id)),
        ArchcarEvent::SessionError {
            thread_id: None, ..
        }
        | ArchcarEvent::BackgroundTaskUpdated { .. }
        | ArchcarEvent::SchedulePausedItself { .. } => Some(Subject::NoChat),
        _ => None,
    }
}

/// The id of the question `event` asks, if it asks one.
fn question(event: &ArchcarEvent) -> Option<&str> {
    match event {
        ArchcarEvent::ProviderInteractionRequested { interaction } => Some(&interaction.id),
        _ => None,
    }
}

pub fn on_event(app: &mut AppState, event: &ArchcarEvent) {
    let Some(subject) = subject(event) else {
        return;
    };
    if let Some(question) = question(event) {
        left_open::told(app, question);
    }
    let sight = match subject {
        Subject::NoChat => Sight::NoChat,
        Subject::Chat(thread_id) if model::on_screen(app, thread_id) => Sight::OnScreen,
        Subject::Chat(_) => Sight::OffScreen,
    };
    if !notifies(app.os.window_focused, sight) {
        return;
    }
    // Read now: by the time an answer lands the app may be on another one.
    let machine = app.daemon.identity();
    let Subject::Chat(thread_id) = subject else {
        post(app, machine, event, &Context::default());
        return;
    };
    let asked_in = match event {
        ArchcarEvent::ProviderInteractionRequested { interaction } => {
            Home::workspace(&interaction.workspace)
        }
        _ => None,
    };
    let event = event.clone();
    match find::known(app, thread_id).or(asked_in) {
        Some(home) => named(app, machine, event, thread_id, home),
        // An Archductor whose list has not been read yet, say. Worth one
        // more question: a notification that does not say who is done is
        // little use.
        None => find::ask(app, thread_id, move |app, home| match home {
            Ok(Some(home)) => named(app, machine, event, thread_id, home),
            _ => post(app, machine, &without_workspace(&event), &Context::default()),
        }),
    }
}

/// Post `event`, about chat `thread_id`, once it is known whose chat it is.
fn named(app: &mut AppState, machine: DaemonId, event: ArchcarEvent, thread_id: i64, home: Home) {
    let workspace = match home {
        Home::Archductor(archductor) => {
            // An Archductor's chat lives in a hidden workspace whose name
            // means nothing to a person. Name the Archductor instead.
            let context = Context {
                workspace: Some(strings::alerts::ARCHDUCTOR.to_owned()),
                chat_title: Some(archductor.name),
                model: None,
                provider: Some(archductor.provider),
            };
            post(app, machine, &without_workspace(&event), &context);
            return;
        }
        Home::Workspace(name) => name,
    };
    let placed = vec![(workspace.clone(), thread_id)];
    duty::spoken_for(app, placed, move |app, quiet| {
        if quiet.is_empty() {
            in_workspace(app, machine, event, thread_id, workspace);
        } else if let Some(question) = question(&event) {
            left_open::left_to_archductor(app, question);
        }
    });
}

/// Post `event`, about chat `thread_id` of `workspace`.
fn in_workspace(
    app: &AppState,
    machine: DaemonId,
    event: ArchcarEvent,
    thread_id: i64,
    workspace: String,
) {
    // The chat's title and agent come from its workspace's list. One small
    // read per notification, and only for one that will be shown.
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
        post(app, machine, &event, &context);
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

fn post(app: &AppState, machine: DaemonId, event: &ArchcarEvent, context: &Context) {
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
        machine,
    };
    app.os.alerts.notify(&app.os.log, notice);
}
