//! The card above the input of a chat whose turn was cut off because the
//! agent or the service ended: resume it, or every chat this happened to.

use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse};
use rune::{El, col, icon, row};
use rune_kit::{Button, ButtonVariant};

use super::model::Target;
use super::update::{Msg, report, update};
use super::{handoff, keys};
use crate::expect_response;
use crate::screens::workspace::chat;
use crate::state::AppState;
use crate::strings::cut_off as copy;
use crate::theme::{radius, size, space, typography};
use crate::ui::{self, Ui, icons};

pub fn view(app: &AppState, ui: &Ui, target: &Target) -> Option<El> {
    let thread_id = target.thread_id;
    let cut_off = app.screens.workspace.chat.chat(thread_id)?.cut_off.as_ref()?;
    let theme = &ui.theme;
    let tint = theme.tint.info;
    let stop_id = cut_off.stop.id;
    let again = cut_off.stop.cut_off_again;
    let line = if cut_off.stop.continuing {
        copy::CONTINUING
    } else if again {
        copy::AGAIN
    } else {
        copy::WHY
    };
    let words = col()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .gap(space::HAIR)
        .child(ui::label(copy::TITLE, typography::SMALL_STRONG, theme.text.heading))
        .child(ui::label(line, typography::SMALL, theme.text.body).wrap());
    let button = |label: &str, variant: ButtonVariant, all: bool, key: &str| {
        let button = Button::new(label)
            .variant(variant)
            .on_press(move |app: &mut AppState| {
                update(app, Msg::Resume { thread_id, stop_id, all });
            })
            .build(&ui.kit)
            .key(keys::control(thread_id, key));
        handoff::to_message_field(thread_id, button)
    };
    let card = row()
        .key(keys::control(thread_id, keys::CUT_OFF))
        .role("status")
        .label(copy::LABEL)
        .w_full()
        .items_center()
        .gap(space::MD)
        .px(space::LG)
        .py(space::MD)
        .radius(radius::MD)
        .fill(tint.background.into())
        .child(icon(&icons::ALERT, size::ICON).color(tint.foreground.into()))
        .child(words);
    if !cut_off.stop.can_continue {
        return Some(card);
    }
    // Resuming all leaves this chat out when it was cut off again so soon.
    let card = if cut_off.others > 0 && !again {
        let label = copy::resume_all(cut_off.others);
        card.child(button(&label, ButtonVariant::Outline, true, keys::RESUME_ALL))
    } else {
        card
    };
    Some(card.child(button(copy::RESUME, ButtonVariant::Contrast, false, keys::RESUME)))
}

/// Tell the daemon to go on with this chat, or with all that were cut off.
pub(super) fn resume(app: &mut AppState, thread_id: i64, stop_id: i64, all: bool) {
    let request = if all {
        ArchcarRequest::ResumeInterruptedChats
    } else {
        ArchcarRequest::ContinueChat { thread_id, stop_id, cancel: false }
    };
    app.daemon.request(request, move |app, response| {
        let answer = response.and_then(|response| {
            expect_response!(response, ArchcarResponse::ChatStops { stops } => stops)
        });
        if let Err(error) = answer {
            report(app, copy::FAILED, Some(error));
        }
        chat::update(app, chat::Msg::Refresh { thread_id });
    });
}
