//! What an Archductor asked the person to decide: one card at a time over
//! the message field, until each is settled.

use std::collections::HashMap;

use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse};
use archductor_core::archductor_decisions::{ArchductorDecision, DecisionReply};
use archductor_core::archductors::Archductor;
use rune::{El, TextEdit, Tx, col, el, row};
use rune_kit::{Button, ButtonVariant, TextInput};

use super::update::keep;
use crate::daemon::DaemonError;
use crate::expect_response;
use crate::screens::workspace::composer::handoff;
use crate::state::AppState;
use crate::strings::decisions as copy;
use crate::theme::{radius, size, space, typography};
use crate::ui::{self, ScrollFaded as _, StatusTone, Ui, icons};

/// Replies being written and sent.
#[derive(Default)]
pub struct Replies {
    /// The decision paged to. The oldest is on show when it is settled.
    shown: Option<i64>,
    /// What is being written, by decision.
    drafts: HashMap<i64, TextEdit>,
    /// Stands in for a draft not begun.
    blank: TextEdit,
    /// The decision whose reply is on its way.
    sending: Option<i64>,
    /// Why the last reply to a decision did not go through.
    failed: Option<(i64, String)>,
}

/// The card of the decision on show, if there is one.
pub fn view(app: &AppState, ui: &Ui, archductor: &Archductor) -> Option<El> {
    let replies = &app.screens.archductor.replies;
    let open = &archductor.decisions;
    let at = open
        .iter()
        .position(|decision| Some(decision.id) == replies.shown)
        .unwrap_or(0);
    let decision = open.get(at)?;
    let theme = &ui.theme;
    let mut card = col()
        .key(card_key(decision.id))
        // As a chat's own question card: it takes the keyboard, and nothing
        // else is blocked while it waits.
        .role("alertdialog")
        .label(copy::card(&decision.question))
        .focusable(true)
        .w_full()
        .max_w(size::CHAT_COLUMN)
        .padding(space::LG)
        .gap(space::MD)
        .radius(radius::LG)
        .fill(theme.surface.raised.into())
        .border(size::BORDER, theme.accent.edge.into())
        .child(head(ui, open, at, decision.id, replies))
        .child(
            ui::label(&decision.question, typography::BODY_STRONG, theme.text.heading)
                .wrap()
                .w_full()
                .selectable(true),
        );
    if let Some(detail) = &decision.detail {
        card = card.child(
            col()
                .w_full()
                .max_h(size::CHAT_PROMPT_DETAIL)
                .scroll_faded()
                .key(format!("decision-{}-detail", decision.id))
                .child(
                    ui::label(detail, typography::BODY, theme.text.body)
                        .wrap()
                        .w_full()
                        .selectable(true),
                ),
        );
    }
    if !decision.options.is_empty() {
        card = card.child(options(ui, decision, replies));
    }
    card = card.child(own_words(ui, decision, replies));
    if let Some((_, why)) = replies.failed.as_ref().filter(|(id, _)| *id == decision.id) {
        card = card.child(
            ui::label(&copy::failed(why), typography::SMALL, theme.status.error)
                .wrap()
                .w_full()
                .role("alert")
                .key(format!("decision-{}-error", decision.id)),
        );
    }
    // Settled, the card leaves, and the keyboard goes back to writing.
    let card = handoff::to_message_field(archductor.thread_id, card);
    Some(
        col()
            .w_full()
            .items_center()
            .px(space::PAGE)
            .pb(space::LG)
            .child(card),
    )
}

fn card_key(id: i64) -> String {
    format!("decision-{id}")
}

/// What this is, which of how many, and the way to leave it aside.
fn head(ui: &Ui, open: &[ArchductorDecision], at: usize, id: i64, replies: &Replies) -> El {
    let theme = &ui.theme;
    let mut line = row()
        .w_full()
        .items_center()
        .gap(space::MD)
        .child(ui::status_pill(ui, StatusTone::Warning, copy::DECIDE))
        .child(el().grow(1.0));
    if open.len() > 1 {
        let page = |glyph, label: &str, key: &str, to: Option<i64>| {
            let button = ui::icon_button(glyph, label)
                .disabled(to.is_none())
                .on_press(move |app: &mut AppState| {
                    app.screens.archductor.replies.shown = to;
                })
                .build(&ui.kit);
            handoff::while_on(button, key.to_owned(), to.is_some(), card_key(id))
        };
        let before = at.checked_sub(1).and_then(|at| open.get(at));
        let after = open.get(at + 1);
        line = line
            .child(page(
                &icons::CHEVRON_LEFT,
                copy::PREVIOUS,
                "decision-previous",
                before.map(|decision| decision.id),
            ))
            .child(
                ui::label(&copy::count(at, open.len()), typography::SMALL, theme.text.label)
                    .role("status")
                    .key("decision-count"),
            )
            .child(page(
                &icons::CHEVRON_RIGHT,
                copy::NEXT,
                "decision-next",
                after.map(|decision| decision.id),
            ));
    }
    let ignore = Button::new(copy::IGNORE)
        .variant(ButtonVariant::Ghost)
        .help(copy::IGNORE_HELP)
        .disabled(replies.sending.is_some())
        .on_press(move |app: &mut AppState| send(app, id, DecisionReply::Ignore {}))
        .build(&ui.kit)
        .key(format!("decision-{id}-ignore"));
    line.child(ignore)
}

fn options(ui: &Ui, decision: &ArchductorDecision, replies: &Replies) -> El {
    let id = decision.id;
    let buttons = decision.options.iter().enumerate().map(|(index, option)| {
        let text = option.clone();
        Button::new(option.as_str())
            .variant(ButtonVariant::Outline)
            .disabled(replies.sending.is_some())
            .on_press(move |app: &mut AppState| {
                send(app, id, DecisionReply::Answer { text: text.clone() });
            })
            .build(&ui.kit)
            .key(format!("decision-{id}-option-{index}"))
    });
    row()
        .w_full()
        .flex_wrap()
        .gap(space::MD)
        .role("group")
        .label(copy::OPTIONS)
        .children(buttons)
}

/// The person's own words, as the answer or as a comment that leaves the
/// decision open.
fn own_words(ui: &Ui, decision: &ArchductorDecision, replies: &Replies) -> El {
    let id = decision.id;
    let edit = replies.drafts.get(&id).unwrap_or(&replies.blank);
    let ready = replies.sending.is_none() && !edit.text.trim().is_empty();
    let field = TextInput::new(edit)
        .label(copy::OWN_LABEL)
        .placeholder(copy::OWN_PLACEHOLDER)
        .width(None)
        .on_edit_opt(move |app: &mut AppState| {
            Some(app.screens.archductor.replies.drafts.entry(id).or_default())
        })
        .on_submit(move |app: &mut AppState, _: &mut Tx| send_draft(app, id, answer))
        .build(&ui.kit)
        .key(field_key(id))
        .grow(1.0)
        .min_w(0.0);
    let button = |label: &str, help: &str, variant, key: &str, reply: fn(String) -> DecisionReply| {
        let button = Button::new(label)
            .variant(variant)
            .help(help)
            .disabled(!ready)
            .on_press(move |app: &mut AppState| send_draft(app, id, reply))
            .build(&ui.kit);
        handoff::while_on(button, format!("decision-{id}-{key}"), ready, field_key(id))
    };
    row()
        .w_full()
        .items_center()
        .gap(space::MD)
        .child(field)
        .child(button(
            copy::COMMENT,
            copy::COMMENT_HELP,
            ButtonVariant::Neutral,
            "comment",
            comment,
        ))
        .child(button(
            copy::ANSWER,
            copy::ANSWER_HELP,
            ButtonVariant::Contrast,
            "answer",
            answer,
        ))
}

fn field_key(id: i64) -> String {
    format!("decision-{id}-own")
}

const fn answer(text: String) -> DecisionReply {
    DecisionReply::Answer { text }
}

const fn comment(text: String) -> DecisionReply {
    DecisionReply::Comment { text }
}

fn send_draft(app: &mut AppState, id: i64, reply: fn(String) -> DecisionReply) {
    let draft = app.screens.archductor.replies.drafts.get(&id);
    let text = draft.map_or("", |edit| edit.text.trim()).to_owned();
    if !text.is_empty() {
        send(app, id, reply(text));
    }
}

/// Send `reply`. What was written stays until the daemon has taken it.
fn send(app: &mut AppState, decision_id: i64, reply: DecisionReply) {
    let replies = &mut app.screens.archductor.replies;
    if replies.sending.is_some() {
        return;
    }
    replies.sending = Some(decision_id);
    replies.failed = None;
    let written = !matches!(reply, DecisionReply::Ignore {});
    let request = ArchcarRequest::ReplyToDecision { decision_id, reply };
    app.daemon.request(request, move |app, response| {
        let response = response.and_then(|response| {
            expect_response!(response, ArchcarResponse::Archductor { archductor } => archductor)
        });
        let replies = &mut app.screens.archductor.replies;
        if replies.sending == Some(decision_id) {
            replies.sending = None;
        }
        match response {
            Ok(archductor) => {
                if written {
                    replies.drafts.remove(&decision_id);
                }
                keep(app, archductor);
            }
            Err(DaemonError::Superseded) => {}
            Err(error) => replies.failed = Some((decision_id, error.to_string())),
        }
    });
}

/// Drop what was being written to decisions that are settled.
pub fn forget_settled(app: &mut AppState) {
    let open: Vec<i64> = app
        .inventory
        .archductors()
        .iter()
        .flat_map(|archductor| archductor.decisions.iter().map(|decision| decision.id))
        .collect();
    let drafts = &mut app.screens.archductor.replies.drafts;
    drafts.retain(|id, _| open.contains(id));
}
