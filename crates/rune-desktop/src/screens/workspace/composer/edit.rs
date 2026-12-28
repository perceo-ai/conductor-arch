//! Editing a queued message. Its text opens in the message box, under a key
//! of its own, so the draft that was there comes back afterwards. The daemon
//! keeps the message in the queue until the edit is saved or cancelled.

use archductor_core::archcar::protocol::{
    ArchcarInputKind, ArchcarRequest, ArchcarResponse, QueuedArchcarInput,
};
use archductor_core::turn_stop::CONTINUE_INPUT;
use rune::{El, row};
use rune_kit::{Button, ButtonVariant};

use super::document::Document;
use super::draft::Draft;
use super::state::{Editing, Problem};
use super::update::{Msg, report, update};
use super::{handoff, keys, model};
use crate::daemon::DaemonError;
use crate::expect_response;
use crate::screens::workspace::chat;
use crate::state::AppState;
use crate::strings::composer as copy;
use crate::theme::{space, typography};
use crate::ui::{self, Ui};

/// What a person wrote in `queued`. None for a message that is not theirs, or
/// that sends the agent something else than it shows.
pub fn written(queued: &QueuedArchcarInput) -> Option<Document> {
    if queued.kind != ArchcarInputKind::User || queued.input == CONTINUE_INPUT {
        return None;
    }
    Document::sent(&queued.input, queued.visible_input.as_deref())
}

/// The line over the input while a queued message is in it.
pub fn view(app: &AppState, ui: &Ui, thread_id: i64) -> Option<El> {
    app.screens.workspace.composer.editing(thread_id)?;
    let cancel = Button::new(copy::CANCEL_EDIT)
        .variant(ButtonVariant::Ghost)
        .on_press(move |app: &mut AppState| update(app, Msg::CancelEdit { thread_id }))
        .build(&ui.kit)
        .key(keys::control(thread_id, keys::CANCEL_EDIT));
    Some(
        row()
            .key(keys::control(thread_id, keys::EDITING))
            .role("status")
            .label(copy::EDITING)
            .w_full()
            .items_center()
            .gap(space::MD)
            .child(
                ui::label(copy::EDITING, typography::CAPTION_STRONG, ui.theme.text.label)
                    .grow(1.0),
            )
            .child(handoff::to_message_field(thread_id, cancel)),
    )
}

/// Have the daemon hold the message, then open what it says.
pub fn begin(app: &mut AppState, thread_id: i64, queue_id: i64) {
    let request = ArchcarRequest::EditQueuedChatInput { queue_id, editing: true };
    app.daemon.request(request, move |app, response| {
        let answer = response.and_then(|response| {
            expect_response!(response, ArchcarResponse::QueuedChatInput { input } => input)
        });
        match answer {
            Ok(queued) => {
                if let Some(document) = written(&queued) {
                    open(app, thread_id, queue_id, &document);
                }
            }
            Err(error) => report(app, copy::QUEUE_FAILED, Some(error)),
        }
        chat::update(app, chat::Msg::Refresh { thread_id });
    });
}

fn open(app: &mut AppState, thread_id: i64, queue_id: i64, document: &Document) {
    if let Some(editing) = app.screens.workspace.composer.editing(thread_id) {
        // Another message was opened while the answer was on its way. This one
        // is let go, or it would be held with nobody editing it.
        if editing.queue_id != queue_id {
            release(app, thread_id, queue_id);
        }
        return;
    }
    let mut draft = Draft::default();
    draft.append(document);
    switch(app, thread_id, Some(Editing { queue_id, saving: false }));
    let key = model::draft_key(app, thread_id);
    let slot = app.screens.workspace.composer.draft_mut(key);
    draft.edit.focused = slot.edit.focused;
    *slot = draft;
}

/// Put another draft in the input. It has the keyboard if the last one had.
fn switch(app: &mut AppState, thread_id: i64, editing: Option<Editing>) {
    let before = model::draft_key(app, thread_id);
    app.screens.workspace.composer.chat_mut(thread_id).editing = editing;
    let after = model::draft_key(app, thread_id);
    let composer = &mut app.screens.workspace.composer;
    let focused = std::mem::take(&mut composer.draft_mut(before).edit.focused);
    composer.draft_mut(after).edit.focused = focused;
}

/// Save the text in the input as the queued message.
pub fn save(app: &mut AppState, thread_id: i64) {
    let key = model::draft_key(app, thread_id);
    let composer = &mut app.screens.workspace.composer;
    let document = composer.draft(&key).document();
    if document.is_blank() {
        return;
    }
    let state = composer.chat_mut(thread_id);
    let Some(editing) = state.editing.as_mut().filter(|editing| !editing.saving) else {
        return;
    };
    editing.saving = true;
    let queue_id = editing.queue_id;
    state.problem = None;
    let ticket = composer.take_draft(&key);
    let request = ArchcarRequest::SaveQueuedChatInput {
        queue_id,
        input: document.for_agent(),
        visible_input: Some(document.for_reader()),
    };
    app.daemon.request(request, move |app, response| {
        let composer = &mut app.screens.workspace.composer;
        match response {
            Ok(_) => {
                composer.delivered(ticket);
                switch(app, thread_id, None);
                app.screens.workspace.composer.prune();
            }
            Err(error) => {
                composer.unsent(ticket);
                if error == DaemonError::Superseded {
                    return;
                }
                let state = composer.chat_mut(thread_id);
                state.problem = Some(Problem::Edit(error.to_string()));
                if let Some(editing) = &mut state.editing {
                    editing.saving = false;
                }
            }
        }
        chat::update(app, chat::Msg::Refresh { thread_id });
    });
}

/// Leave the queued message as it was.
pub fn cancel(app: &mut AppState, thread_id: i64) {
    let editing = app.screens.workspace.composer.editing(thread_id).copied();
    let Some(Editing { queue_id, saving: false }) = editing else {
        return;
    };
    close(app, thread_id);
    release(app, thread_id, queue_id);
}

/// Tell the daemon that nobody is editing the message any more.
fn release(app: &mut AppState, thread_id: i64, queue_id: i64) {
    let request = ArchcarRequest::EditQueuedChatInput { queue_id, editing: false };
    app.daemon.request(request, move |app, response| {
        report(app, copy::QUEUE_FAILED, response.err());
        chat::update(app, chat::Msg::Refresh { thread_id });
    });
}

/// End the edit and return what was in the input.
fn close(app: &mut AppState, thread_id: i64) -> Draft {
    let key = model::draft_key(app, thread_id);
    switch(app, thread_id, None);
    let composer = &mut app.screens.workspace.composer;
    composer.chat_mut(thread_id).problem = None;
    std::mem::take(composer.draft_mut(key))
}

/// A message that left the queue while it was edited, because the edit took
/// too long or another device removed it, can no longer be changed. What was
/// written goes in front of the draft, so it is not lost.
pub fn settle(app: &mut AppState, thread_id: i64) {
    let editing = app.screens.workspace.composer.editing(thread_id).copied();
    let Some(Editing { queue_id, saving: false }) = editing else {
        return;
    };
    let gone = app.screens.workspace.chat.chat(thread_id).is_some_and(|chat| {
        chat.settled() && !chat.queue.iter().any(|queued| queued.id == queue_id)
    });
    if !gone {
        return;
    }
    let edited = close(app, thread_id);
    let key = model::draft_key(app, thread_id);
    let composer = &mut app.screens.workspace.composer;
    composer.draft_mut(key).restore(edited);
    composer.touched();
    composer.chat_mut(thread_id).problem = Some(Problem::Late);
}
