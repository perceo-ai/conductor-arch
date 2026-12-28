//! Messages waiting for the agent, in the order they will be sent. Each
//! can be edited, moved, sent now or removed, by pointer or keyboard, and its
//! buttons are always on show.

use archductor_core::archcar::protocol::QueuedArchcarInput;
use rune::{El, col, row};

use super::limits::QUEUED_LINES;
use super::model::Target;
use super::update::{Msg, QueueAction, update};
use super::state::Editing;
use super::{edit, handoff, keys};
use crate::domain::chat::Generation;
use crate::screens::workspace::chat::{Chat, waiting};
use crate::state::AppState;
use crate::strings::composer as copy;
use crate::strings::usage_limit as limit_copy;
use crate::theme::{radius, size, space, typography};
use crate::ui::{self, Ui, icons};
use crate::ui::ScrollFaded as _;

pub fn view(app: &AppState, ui: &Ui, target: &Target) -> Option<El> {
    let chat = app.screens.workspace.chat.chat(target.thread_id)?;
    let queue = waiting(&chat.queue).collect::<Vec<_>>();
    let last = queue.len().checked_sub(1)?;
    let theme = &ui.theme;
    let editing = app.screens.workspace.composer.editing(target.thread_id);
    let paused = |index: usize| queue.get(index).is_some_and(|queued| queued.editing_until.is_some());
    let rows = queue.iter().enumerate().map(|(index, queued)| {
        // Two texts trade places, so neither may be the one being edited.
        let moves = Moves {
            up: index > 0 && !paused(index) && !paused(index - 1),
            down: index < last && !paused(index) && !paused(index + 1),
        };
        item(ui, target, queued, index, moves, editing)
    });
    let scroller = col()
        .role("list")
        .label(copy::QUEUE_LABEL)
        .gap(space::HAIR)
        .max_h(size::COMPOSER_QUEUE_MAX)
        .scroll_faded()
        .children(rows.collect::<Vec<El>>());
    Some(
        col()
            .key(keys::control(target.thread_id, keys::QUEUE))
            .w_full()
            .gap(space::XS)
            .child(ui::label(heading(chat), typography::CAPTION_STRONG, theme.text.label))
            .child(scroller),
    )
}

/// What the messages wait for.
fn heading(chat: &Chat) -> &'static str {
    if chat.usage_limit.as_ref().is_some_and(|limit| limit.stop.holds_queue) {
        limit_copy::QUEUE_HEADING
    } else if chat.queue.first().is_some_and(|queued| queued.editing_until.is_some()) {
        copy::QUEUE_AFTER_EDIT
    } else if !chat.interactions.is_empty() {
        copy::QUEUE_AFTER_ANSWER
    } else {
        match chat.generation() {
            Generation::Generating => copy::QUEUE_AFTER_TURN,
            Generation::Starting => copy::QUEUE_AFTER_START,
            Generation::Idle => copy::QUEUE_HEADING,
        }
    }
}

/// Which ways a message can move.
#[derive(Clone, Copy)]
struct Moves {
    up: bool,
    down: bool,
}

fn item(
    ui: &Ui,
    target: &Target,
    queued: &QueuedArchcarInput,
    index: usize,
    moves: Moves,
    editing: Option<&Editing>,
) -> El {
    let theme = &ui.theme;
    let text = queued.visible_input.as_deref().unwrap_or(&queued.input);
    let position = index + 1;
    let button = |glyph, word: &str, label: &str, action: QueueAction, enabled: bool| {
        let (thread_id, queue_id) = (target.thread_id, queued.id);
        let button = ui::icon_button(glyph, &copy::queued_action(label, position))
            .disabled(!enabled)
            .on_press(move |app: &mut AppState| {
                update(app, Msg::Queue { thread_id, queue_id, action });
            })
            .build(&ui.kit);
        handoff::while_on(button, keys::queued_action(queue_id, word), enabled, keys::input(thread_id))
    };
    let paused = queued.editing_until.is_some();
    let here = editing.is_some_and(|editing| editing.queue_id == queued.id);
    let state = paused.then(|| {
        ui::label(copy::BEING_EDITED, typography::CAPTION, theme.text.label)
    });
    row()
        .key(keys::queued(queued.id))
        .role("listitem")
        .label(copy::queued_label(position, text))
        .w_full()
        .items_center()
        .gap(space::XS)
        .px(space::MD)
        .py(space::XS)
        .radius(radius::SM)
        .fill(theme.surface.muted.into())
        .child(
            ui::label(text, typography::SMALL, theme.text.body)
                .wrap()
                .max_lines(QUEUED_LINES)
                .grow(1.0)
                .shrink()
                .min_w(0.0),
        )
        .children(state)
        .child(button(
            &icons::PENCIL,
            keys::EDIT,
            copy::EDIT,
            QueueAction::Edit,
            editing.is_none() && edit::written(queued).is_some(),
        ))
        .child(button(&icons::ARROW_UP, keys::MOVE_UP, copy::MOVE_UP, QueueAction::MoveUp, moves.up))
        .child(button(
            &icons::ARROW_DOWN,
            keys::MOVE_DOWN,
            copy::MOVE_DOWN,
            QueueAction::MoveDown,
            moves.down,
        ))
        .child(button(
            &icons::SEND,
            keys::SEND_NOW,
            copy::SEND_NOW,
            QueueAction::SendNow,
            target.session.is_some() && !paused,
        ))
        .child(handoff::to_message_field(
            target.thread_id,
            ui::danger_icon_button(&icons::CIRCLE_X, &copy::queued_action(copy::REMOVE, position))
                .disabled(here)
                .on_press({
                    let (thread_id, queue_id) = (target.thread_id, queued.id);
                    move |app: &mut AppState| {
                        let action = QueueAction::Remove;
                        update(app, Msg::Queue { thread_id, queue_id, action });
                    }
                })
                .build(&ui.kit)
                .key(keys::queued_action(queued.id, keys::REMOVE)),
        ))
}
