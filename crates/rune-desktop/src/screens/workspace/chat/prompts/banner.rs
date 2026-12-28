//! The banner under the timeline: a permission or a batch of questions.

use archductor_core::archcar::harness_contract::ProviderInteractionResolution;
use rune::{El, Key, KeyEvent, Mods, Tx, col, row};

use super::super::keys;
use super::super::state::Chat;
use super::update::{Msg, armed, update};
use super::{permission, questions};
use crate::domain::chat::ask;
use crate::domain::chat::AskKind;
use crate::screens::workspace::composer::handoff;
use crate::state::AppState;
use crate::strings::prompts as copy;
use crate::theme::{radius, size, space, typography};
use crate::ui::{self, StatusTone, Ui};

/// The banner for the ask at the head of the chat's queue, or `None` when
/// nothing but a plan is waiting.
#[must_use]
pub fn view(ui: &Ui, chat: &Chat) -> Option<El> {
    let record = ask::banner(&chat.interactions)?;
    let theme = &ui.theme;
    let thread_id = chat.thread_id;
    let kind = AskKind::of(record);

    let head = row()
        .w_full()
        .items_center()
        .gap(space::MD)
        .child(ui::status_pill(ui, StatusTone::Warning, copy::WAITING))
        .child(ui::label(copy::kind(kind), typography::OVERLINE, theme.text.label));
    let mut card = col()
        .key(keys::prompt(thread_id))
        // An alert that is answered where it stands: it takes the keyboard,
        // and nothing else is blocked while it waits.
        .role("alertdialog")
        .label(copy::banner_label(kind, &record.title))
        .focusable(true)
        .w_full()
        .max_w(size::CHAT_COLUMN)
        .padding(space::LG)
        .gap(space::MD)
        .radius(radius::LG)
        .fill(theme.surface.raised.into())
        .border(size::BORDER, theme.accent.edge.into())
        .on_key(move |app: &mut AppState, event: &KeyEvent, tx: &mut Tx| {
            on_key(app, thread_id, event, tx)
        })
        .child(head);
    if !record.title.is_empty() {
        card = card.child(
            ui::label(&record.title, typography::BODY_STRONG, theme.text.heading)
                .wrap()
                .w_full(),
        );
    }
    card = card.child(match kind {
        AskKind::Questions => questions::view(ui, chat, record),
        AskKind::Permission | AskKind::Plan => permission::view(ui, chat, record),
    });
    if chat.prompt.is_sending(&record.id) {
        card = card.child(
            ui::label(copy::SENDING, typography::SMALL, theme.text.label)
                .role("status")
                .key(format!("chat-prompt-{thread_id}-sending")),
        );
    }
    if let Some(error) = &chat.prompt.error {
        card = card.child(
            ui::label(error, typography::SMALL, theme.status.error)
                .wrap()
                .w_full()
                .role("alert")
                .key(format!("chat-prompt-{thread_id}-error")),
        );
    }
    let behind = ask::queued_behind(&chat.interactions);
    if behind > 0 {
        card = card.child(
            ui::label(&copy::queued(behind), typography::CAPTION, theme.text.faint)
                .key(format!("chat-prompt-{thread_id}-queued")),
        );
    }
    Some(
        col()
            .w_full()
            .items_center()
            .px(space::PAGE)
            .pb(space::LG)
            // Answered, it leaves, and the keyboard goes back to writing.
            .child(handoff::to_message_field(thread_id, card)),
    )
}

/// The banner's own keys. They work as soon as it has focus, which it
/// takes when it appears: numbers answer a permission or pick an option,
/// the arrows page between questions, Return goes on.
fn on_key(app: &mut AppState, thread_id: i64, event: &KeyEvent, tx: &mut Tx) -> bool {
    if event.mods != Mods::default() {
        return false;
    }
    // In the reader's own answer the same keys are text.
    let typing = keys::prompt_other(thread_id);
    if tx.focused().is_some_and(|focused| focused.ends_with(&typing)) {
        return false;
    }
    let Some(chat) = app.screens.workspace.chat.chat(thread_id) else {
        return false;
    };
    let Some(record) = ask::banner(&chat.interactions) else {
        return false;
    };
    if !armed(chat) {
        return false;
    }
    let digit = match &event.key {
        Key::Text(text) => text.parse::<usize>().ok().filter(|digit| *digit > 0),
        _ => None,
    };
    let previous = keys::prompt_previous(thread_id);
    let on_previous = tx.focused().is_some_and(|focused| focused.ends_with(&previous));
    let msg = match (AskKind::of(record), &event.key, digit) {
        (AskKind::Permission, _, Some(digit)) => {
            let resolution = match digit {
                1 => ProviderInteractionResolution::Approve,
                2 => ProviderInteractionResolution::ApproveForSession,
                3 => ProviderInteractionResolution::Deny { reason: None },
                _ => return false,
            };
            Msg::Resolve {
                thread_id,
                interaction: record.id.clone(),
                resolution,
            }
        }
        (AskKind::Questions, _, Some(digit)) => Msg::PickOption {
            thread_id,
            option: digit - 1,
        },
        (AskKind::Questions, Key::Left, _) => Msg::GoToQuestion {
            thread_id,
            forward: false,
        },
        (AskKind::Questions, Key::Right, _) => Msg::GoToQuestion {
            thread_id,
            forward: true,
        },
        // Return on the back arrow presses it instead of going on.
        (AskKind::Questions, Key::Enter, _) if !on_previous => Msg::Advance { thread_id },
        _ => return false,
    };
    update(app, msg);
    true
}
