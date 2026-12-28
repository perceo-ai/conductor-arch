//! A batch of questions, one on show at a time.

use archductor_core::archcar::harness_contract::InteractionQuestion;
use archductor_core::provider_interactions::ProviderInteractionRecord;
use rune::{El, Tx, col, row};
use rune_kit::{Button, ButtonVariant, TextInput};

use super::super::keys;
use super::super::state::Chat;
use super::super::update::chats;
use super::update::{Msg, update};
use crate::screens::workspace::composer::handoff;
use crate::state::AppState;
use crate::strings::prompts as copy;
use crate::theme::{space, typography};
use crate::ui::{self, Ui, icons};

pub fn view(ui: &Ui, chat: &Chat, record: &ProviderInteractionRecord) -> El {
    let questions = &record.questions;
    let wizard = &chat.prompt.wizard;
    let index = wizard.index(questions);
    let Some(question) = questions.get(index) else {
        return rune::el();
    };
    col()
        .w_full()
        .gap(space::MD)
        .child(head(ui, chat, question, index, questions.len()))
        .child(options(ui, chat, question, index))
        .child(foot(ui, chat, question, index, questions))
}

fn head(ui: &Ui, chat: &Chat, question: &InteractionQuestion, index: usize, total: usize) -> El {
    let theme = &ui.theme;
    let thread_id = chat.thread_id;
    let mut text = col().grow(1.0).min_w(0.0).gap(space::XS);
    if !question.header.is_empty() {
        text = text.child(ui::label(&question.header, typography::OVERLINE, theme.text.faint));
    }
    text = text.child(
        ui::label(&question.question, typography::BODY, theme.text.body)
            .wrap()
            .w_full()
            .key(format!("chat-prompt-{thread_id}-question")),
    );
    let mut line = row().w_full().items_start().gap(space::MD).child(text);
    if total > 1 {
        let page = |forward: bool| {
            move |app: &mut AppState| update(app, Msg::GoToQuestion { thread_id, forward })
        };
        line = line
            .child(handoff::while_on(
                ui::icon_button(&icons::CHEVRON_LEFT, copy::PREVIOUS_QUESTION)
                    .disabled(index == 0)
                    .on_press(page(false))
                    .build(&ui.kit),
                keys::prompt_previous(thread_id),
                index > 0,
                keys::prompt(thread_id),
            ))
            .child(
                ui::label(&copy::question_count(index, total), typography::SMALL, theme.text.label)
                    .role("status")
                    .key(format!("chat-prompt-{thread_id}-count")),
            )
            .child(handoff::while_on(
                ui::icon_button(&icons::CHEVRON_RIGHT, copy::NEXT_QUESTION)
                    .disabled(index + 1 >= total)
                    .on_press(page(true))
                    .build(&ui.kit),
                format!("chat-prompt-{thread_id}-next"),
                index + 1 < total,
                keys::prompt(thread_id),
            ));
    }
    line
}

fn options(ui: &Ui, chat: &Chat, question: &InteractionQuestion, index: usize) -> El {
    let theme = &ui.theme;
    let thread_id = chat.thread_id;
    let busy = chat.prompt.sending.is_some();
    let rows = question.options.iter().enumerate().map(|(option, choice)| {
        let button = Button::new(copy::option(option, &choice.label))
            .variant(ButtonVariant::Outline)
            .pressed(chat.prompt.wizard.is_picked(index, option))
            .disabled(busy)
            .on_press(move |app: &mut AppState| {
                update(app, Msg::PickOption { thread_id, option });
            })
            .build(&ui.kit);
        let key = format!("chat-prompt-{thread_id}-option-{option}");
        let button = handoff::while_on(button, key, !busy, keys::prompt(thread_id));
        let mut line = row().w_full().items_center().gap(space::MD).child(button);
        if !choice.description.is_empty() {
            line = line.child(
                ui::label(&choice.description, typography::SMALL, theme.text.label)
                    .wrap()
                    .grow(1.0)
                    .min_w(0.0),
            );
        }
        line
    });
    col()
        .w_full()
        .gap(space::SM)
        .role("group")
        .label(copy::OPTIONS)
        .children(rows)
}

fn foot(
    ui: &Ui,
    chat: &Chat,
    question: &InteractionQuestion,
    index: usize,
    questions: &[InteractionQuestion],
) -> El {
    let theme = &ui.theme;
    let thread_id = chat.thread_id;
    let wizard = &chat.prompt.wizard;
    let last = wizard.is_last(questions);
    let blocked = last && wizard.first_gap(questions).is_some();
    let advance = |app: &mut AppState, thread_id: i64| update(app, Msg::Advance { thread_id });
    // Return in the field goes on. The field leaves with its question, so
    // the banner takes the keyboard back and the number keys keep working.
    let submit = move |app: &mut AppState, tx: &mut Tx| {
        let page = |app: &AppState| {
            let chat = app.screens.workspace.chat.chat(thread_id);
            chat.map(|chat| chat.prompt.wizard.page())
        };
        let before = page(app);
        advance(app, thread_id);
        if page(app) != before {
            tx.focus(keys::prompt(thread_id), true);
        }
    };

    let own = if let Some(edit) = wizard.other.get(index).filter(|_| question.allow_other) {
        TextInput::new(edit)
            .label(copy::OTHER_LABEL)
            .placeholder(copy::OTHER_PLACEHOLDER)
            .width(None)
            .on_edit_opt(move |app: &mut AppState| {
                let chat = chats(app).chats.get_mut(&thread_id)?;
                chat.prompt.wizard.other.get_mut(index)
            })
            .on_submit(submit)
            .build(&ui.kit)
            .key(keys::prompt_other(thread_id))
            .grow(1.0)
            .min_w(0.0)
    } else {
        let hint = if question.multi_select {
            copy::PICK_SEVERAL
        } else {
            copy::PICK_ONE
        };
        ui::label(hint, typography::SMALL, theme.text.faint).grow(1.0)
    };
    let ready = chat.prompt.sending.is_none() && !blocked && wizard.is_answered(questions, index);
    let mut go = Button::new(if last { copy::SUBMIT } else { copy::NEXT })
        .variant(ButtonVariant::Contrast)
        .disabled(!ready)
        .on_press(move |app: &mut AppState| advance(app, thread_id));
    if blocked && wizard.is_answered(questions, index) {
        go = go.help(copy::SUBMIT_BLOCKED);
    }
    col()
        .w_full()
        .gap(space::SM)
        .child(
            row()
                .w_full()
                .items_center()
                .gap(space::MD)
                .child(own)
                .child(handoff::while_on(
                    go.build(&ui.kit),
                    format!("chat-prompt-{thread_id}-advance"),
                    ready,
                    keys::prompt(thread_id),
                )),
        )
        .child(ui::label(copy::QUESTION_KEYS, typography::CAPTION, theme.text.faint))
}
