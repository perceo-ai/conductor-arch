//! Messages waiting for the agent, in the order they will be sent. Each
//! can be moved, sent now or removed, by pointer or keyboard, and its
//! buttons are always on show.

use archductor_core::archcar::protocol::QueuedArchcarInput;
use rune::{El, col, row};

use super::limits::QUEUED_LINES;
use super::model::Target;
use super::update::{Msg, QueueAction, update};
use super::{handoff, keys};
use crate::screens::workspace::chat::waiting;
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
    let held = chat.usage_limit.as_ref().is_some_and(|limit| limit.stop.holds_queue);
    let heading = if held { limit_copy::QUEUE_HEADING } else { copy::QUEUE_HEADING };
    let rows = queue.into_iter().enumerate().map(|(index, queued)| {
        item(ui, target, queued, index, last)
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
            .child(ui::label(heading, typography::CAPTION_STRONG, theme.text.label))
            .child(scroller),
    )
}

fn item(ui: &Ui, target: &Target, queued: &QueuedArchcarInput, index: usize, last: usize) -> El {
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
        .child(button(&icons::ARROW_UP, keys::MOVE_UP, copy::MOVE_UP, QueueAction::MoveUp, index > 0))
        .child(button(
            &icons::ARROW_DOWN,
            keys::MOVE_DOWN,
            copy::MOVE_DOWN,
            QueueAction::MoveDown,
            index < last,
        ))
        .child(button(
            &icons::SEND,
            keys::SEND_NOW,
            copy::SEND_NOW,
            QueueAction::SendNow,
            target.session.is_some(),
        ))
        .child(handoff::to_message_field(
            target.thread_id,
            ui::danger_icon_button(&icons::CIRCLE_X, &copy::queued_action(copy::REMOVE, position))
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
