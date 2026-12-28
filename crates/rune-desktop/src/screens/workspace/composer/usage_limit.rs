//! The card above the input of a chat that a usage limit stopped: which
//! limit, when it resets, what is waiting, and the offer to continue. It
//! stands in for the banner about the refused turn, so the limit is said once.
//! Any other failure has its banner above this card.

use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse};
use rune::{El, col, icon, row};
use rune_kit::{Button, ButtonVariant};

use super::model::{self, Target};
use super::update::{Msg, report, update};
use super::{handoff, keys};
use crate::expect_response;
use crate::screens::workspace::chat::{self, Limit};
use crate::state::AppState;
use crate::strings::usage_limit as copy;
use crate::theme::{radius, size, space, typography};
use crate::ui::{self, Ui, icons};

pub fn view(app: &AppState, ui: &Ui, target: &Target) -> Option<El> {
    let thread_id = target.thread_id;
    let Limit { stop, utc_offset } = model::limit(app, thread_id)?;
    let theme = &ui.theme;
    let tint = theme.tint.info;
    let now = ui::now();
    let stop_id = stop.id;
    let queued = chat::waiting(&app.screens.workspace.chat.chat(thread_id)?.queue).count();
    let resets = match (stop.resets_at, utc_offset) {
        (Some(at), Some(offset)) => copy::resets(at, *offset, now),
        _ => copy::UNKNOWN_RESET.to_owned(),
    };
    let line = |text: &str| ui::label(text, typography::SMALL, theme.text.body).wrap();
    let words = col()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .gap(space::HAIR)
        .child(ui::label(&copy::title(stop), typography::SMALL_STRONG, theme.text.heading))
        .child(line(&resets))
        .child(line(&copy::next(stop, queued, utc_offset.unwrap_or_default(), now)));
    let button = |label: &str, variant: ButtonVariant, cancel: bool, key: &str| {
        let button = Button::new(label)
            .variant(variant)
            .on_press(move |app: &mut AppState| {
                update(app, Msg::Continue { thread_id, stop_id, cancel });
            })
            .build(&ui.kit)
            .key(keys::control(thread_id, key));
        handoff::to_message_field(thread_id, button)
    };
    let card = row()
        .key(keys::control(thread_id, keys::LIMIT))
        .role("status")
        .label(copy::LABEL)
        .w_full()
        .items_center()
        .gap(space::MD)
        .px(space::LG)
        .py(space::MD)
        .radius(radius::MD)
        .fill(tint.background.into())
        .child(icon(&icons::GAUGE, size::ICON).color(tint.foreground.into()))
        .child(words);
    Some(if stop.can_continue {
        let label = if stop.continues_at.is_some() {
            copy::CONTINUE_LATER
        } else {
            copy::CONTINUE_NOW
        };
        card.child(button(label, ButtonVariant::Contrast, false, keys::CONTINUE))
    } else if stop.continuing {
        card.child(button(copy::TAKE_BACK, ButtonVariant::Outline, true, keys::TAKE_BACK))
    } else {
        card
    })
}

/// Tell the daemon to continue the chat, or not to after all. `stop_id` is
/// the stop on the card, so an answer never counts for a newer one.
pub(super) fn answer(app: &mut AppState, thread_id: i64, stop_id: i64, cancel: bool) {
    let request = ArchcarRequest::ContinueChat { thread_id, stop_id, cancel };
    app.daemon.request(request, move |app, response| {
        let stops = response.and_then(|response| {
            expect_response!(response, ArchcarResponse::ChatStops { stops } => stops)
        });
        match stops {
            Ok(stops) => {
                let limit = Limit::among(stops, thread_id).map(Box::new);
                chat::update(app, chat::Msg::Limit { thread_id, limit });
            }
            Err(error) => {
                report(app, copy::FAILED, Some(error));
                chat::update(app, chat::Msg::Refresh { thread_id });
            }
        }
    });
}
