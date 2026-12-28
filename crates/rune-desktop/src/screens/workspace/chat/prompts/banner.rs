//! The banner under the timeline: a permission or a batch of questions.

use archductor_core::archcar::harness_contract::ProviderInteractionResolution;
use archductor_core::provider_interactions::ProviderInteractionRecord;
use rune::{El, Key, KeyEvent, Mods, Tx, col, el, row};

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
use crate::ui::{self, StatusTone, Ui, icons};

/// The banner for the ask at the head of the chat's queue, or `None` when
/// nothing but a plan is waiting.
#[must_use]
pub fn view(ui: &Ui, chat: &Chat) -> Option<El> {
    let record = ask::banner(&chat.interactions)?;
    let theme = &ui.theme;
    let thread_id = chat.thread_id;
    let kind = AskKind::of(record);

    let folded = chat.prompt.is_folded(&record.id);
    let head = row()
        .w_full()
        .items_center()
        .gap(space::MD)
        .child(ui::status_pill(ui, StatusTone::Warning, copy::WAITING))
        .child(ui::label(copy::kind(kind), typography::OVERLINE, theme.text.label))
        // Folded, the one line still says what is asked.
        .child(if folded {
            ui::label(asked(record), typography::SMALL, theme.text.body)
                .truncate()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
        } else {
            el().grow(1.0)
        })
        .child(fold_button(ui, thread_id, folded));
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
        .on_key_preview(move |app: &mut AppState, event: &KeyEvent, tx: &mut Tx| {
            on_escape(app, thread_id, event, tx)
        })
        .on_key(move |app: &mut AppState, event: &KeyEvent, tx: &mut Tx| {
            on_key(app, thread_id, event, tx)
        })
        .child(head);
    if folded {
        return Some(placed(thread_id, card));
    }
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
    Some(placed(thread_id, card))
}

/// The card in its place: centred under the timeline. Answered, it leaves,
/// and the keyboard goes back to writing.
fn placed(thread_id: i64, card: El) -> El {
    col()
        .w_full()
        .items_center()
        .px(space::PAGE)
        .pb(space::LG)
        .child(handoff::to_message_field(thread_id, card))
}

/// What is asked, in one line.
fn asked(record: &ProviderInteractionRecord) -> &str {
    if record.title.is_empty() {
        record.questions.first().map_or("", |question| &question.question)
    } else {
        &record.title
    }
}

/// Folds the banner, so the chat behind it can be read, and opens it again.
fn fold_button(ui: &Ui, thread_id: i64, folded: bool) -> El {
    let (glyph, label) = if folded {
        (&icons::CHEVRON_UP, copy::UNFOLD)
    } else {
        (&icons::CHEVRON_DOWN, copy::FOLD)
    };
    ui::icon_button(glyph, label)
        .on_press(move |app: &mut AppState| update(app, Msg::Fold { thread_id }))
        .build(&ui.kit)
        .expanded(!folded)
        .key(keys::prompt_fold(thread_id))
}

fn is_folded(app: &AppState, thread_id: i64) -> bool {
    let Some(chat) = app.screens.workspace.chat.chat(thread_id) else {
        return false;
    };
    ask::banner(&chat.interactions).is_some_and(|record| chat.prompt.is_folded(&record.id))
}

/// Escape folds the banner from anywhere in it, and opens it again. It is
/// seen before the reader's own answer sees it: a text field that has the
/// keyboard keeps its keys from [`on_key`]. An input method that is composing
/// is asked before either.
fn on_escape(app: &mut AppState, thread_id: i64, event: &KeyEvent, tx: &mut Tx) -> bool {
    if event.key != Key::Escape || event.mods != Mods::default() {
        return false;
    }
    if !tx.key_repeat() {
        update(app, Msg::Fold { thread_id });
        tx.focus(keys::prompt(thread_id), true);
    }
    true
}

/// The banner's own keys. They work as soon as it has focus, which it
/// takes when it appears: numbers answer a permission or pick an option,
/// the arrows page between questions, and Return goes on.
fn on_key(app: &mut AppState, thread_id: i64, event: &KeyEvent, tx: &mut Tx) -> bool {
    if event.mods != Mods::default() {
        return false;
    }
    // Folded, only what opens it works: nothing answers an ask that cannot
    // be read.
    if is_folded(app, thread_id) {
        if event.key != Key::Enter {
            return false;
        }
        update(app, Msg::Fold { thread_id });
        tx.focus(keys::prompt(thread_id), true);
        return true;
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
    // These two do something other than going on, so Return on them is a
    // press of the button.
    let own_return = [keys::prompt_previous(thread_id), keys::prompt_fold(thread_id)];
    let on_own_return = tx
        .focused()
        .is_some_and(|focused| own_return.iter().any(|key| focused.ends_with(key)));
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
        (AskKind::Questions, Key::Enter, _) if !on_own_return => Msg::Advance { thread_id },
        _ => return false,
    };
    update(app, msg);
    true
}
