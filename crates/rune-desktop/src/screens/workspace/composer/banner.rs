//! The banner above the input: a message that was not sent, a change the
//! daemon refused, or an agent that stopped. Each says what happened and
//! what to do next; the daemon's own words are the detail, never the
//! whole message.

use rune::{El, col, icon, row};
use rune_kit::{Button, ButtonVariant};

use super::model::{self, Target};
use super::state::Problem;
use super::update::{Msg, update};
use super::{handoff, keys};
use crate::state::AppState;
use crate::strings::{composer as copy, copied};
use crate::theme::{radius, size, space, typography};
use crate::ui::{self, Ui, icons};

pub fn view(app: &AppState, ui: &Ui, target: &Target) -> Option<El> {
    let thread_id = target.thread_id;
    let state = app.screens.workspace.composer.chat(thread_id);
    let problem = state.and_then(|state| state.problem.as_ref());
    let sign_in = model::sign_in(app, target).filter(|_| problem.is_none());
    let (title, hint, detail) = match (problem, model::shown_failure(app, thread_id)) {
        (Some(Problem::Send(why)), _) => (copy::SEND_FAILED, copy::SEND_FAILED_HINT, why.as_str()),
        (Some(Problem::Change(why)), _) => (copy::CHANGE_FAILED, "", why.as_str()),
        (Some(Problem::Edit(why)), _) => (copy::EDIT_FAILED, copy::EDIT_FAILED_HINT, why.as_str()),
        (Some(Problem::Late), _) => (copy::EDIT_LATE, copy::EDIT_LATE_HINT, ""),
        (None, Some(why)) if sign_in.is_some() => (copy::SIGNED_OUT, copy::SIGNED_OUT_HINT, why),
        (None, Some(why)) if target.session.is_some_and(|session| session.ready) => {
            (copy::TURN_FAILED, copy::TURN_FAILED_HINT, why)
        }
        (None, Some(why)) => (copy::SESSION_FAILED, copy::SESSION_FAILED_HINT, why),
        (None, None) => return None,
    };
    let theme = &ui.theme;
    let tint = theme.tint.negative;
    let words = [detail, hint]
        .into_iter()
        .filter(|line| !line.is_empty())
        .fold(
            col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .gap(space::HAIR)
                .child(ui::label(title, typography::SMALL_STRONG, theme.text.heading)),
            |words, line| words.child(ui::label(line, typography::SMALL, theme.text.body).wrap()),
        );
    let copy_key = keys::control(thread_id, keys::COPY_PROBLEM);
    let copy_why = ui::copy_button(
        app.overlays.copied.is(&copy_key),
        &ui.kit,
        &copy_key,
        copied::COPY_ERROR,
        format!("{title}\n{detail}").trim_end().to_owned(),
    );
    let sign_in = sign_in.map(|_| {
        Button::new(copy::SIGN_IN)
            .variant(ButtonVariant::Contrast)
            .help(copy::SIGN_IN_HELP)
            .on_press(move |app: &mut AppState| update(app, Msg::SignIn { thread_id }))
            .build(&ui.kit)
            .key(keys::control(thread_id, keys::SIGN_IN))
    });
    let restart = Button::new(copy::RESTART_AGENT)
        .variant(ButtonVariant::Outline)
        .on_press(move |app: &mut AppState| update(app, Msg::RestartAgent { thread_id }))
        .build(&ui.kit)
        .key(keys::control(thread_id, keys::RESTART));
    let dismiss = ui::icon_button(&icons::CIRCLE_X, copy::DISMISS)
        .on_press(move |app: &mut AppState| update(app, Msg::DismissProblem { thread_id }))
        .build(&ui.kit)
        .key(keys::control(thread_id, keys::DISMISS));
    Some(handoff::to_message_field(
        thread_id,
        row()
            .key(keys::control(thread_id, keys::BANNER))
            .role("alert")
            .w_full()
            .items_center()
            .gap(space::MD)
            .px(space::LG)
            .py(space::MD)
            .radius(radius::MD)
            .fill(tint.background.into())
            .child(icon(&icons::ALERT, size::ICON).color(tint.foreground.into()))
            .child(words)
            .child(copy_why)
            .children(sign_in)
            .child(restart)
            .child(dismiss),
    ))
}
