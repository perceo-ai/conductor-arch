//! Toasts, long-running action rows and the empty state.

use rune::{El, col};
use rune_kit::{Button, ButtonVariant};

use super::view::{examples, section};
use super::{Job, Msg, did, send};
use crate::state::AppState;
use crate::strings::gallery as copy;
use crate::theme::{radius, size, space};
use crate::ui::overlay;
use crate::ui::toast::Toast;
use crate::ui::{AsyncRow, EmptyState, Ui, icons};

pub fn view(app: &AppState, ui: &Ui) -> El {
    col()
        .w_full()
        .gap(space::XL)
        .child(section(ui, copy::TOASTS, toasts(ui)))
        .child(section(ui, copy::ASYNC, jobs(app, ui)))
        .child(section(ui, copy::EMPTY, empty(ui)))
}

fn show(toast: fn() -> Toast) -> impl Fn(&mut AppState) + 'static {
    move |app| overlay::toast(app, toast())
}

fn toasts(ui: &Ui) -> El {
    let button = |key: &'static str, title: &str, toast: fn() -> Toast| {
        Button::new(title)
            .variant(ButtonVariant::Neutral)
            .on_press(show(toast))
            .build(&ui.kit)
            .key(key)
    };
    examples(vec![
        button("toast-info", copy::SHOW_INFO, || Toast::info(copy::TOAST_INFO)),
        button("toast-success", copy::SHOW_SUCCESS, || {
            Toast::success(copy::TOAST_SUCCESS).action(copy::VIEW, did(copy::VIEW))
        }),
        button("toast-warning", copy::SHOW_WARNING, || {
            Toast::warning(copy::TOAST_WARNING).detail(copy::TOAST_WARNING_DETAIL)
        }),
        button("toast-error", copy::SHOW_ERROR, || {
            Toast::error(copy::TOAST_ERROR)
                .detail(copy::TOAST_ERROR_DETAIL)
                .action(crate::strings::connection::RETRY, did(crate::strings::connection::RETRY))
        }),
    ])
}

fn jobs(app: &AppState, ui: &Ui) -> El {
    let state = &app.screens.gallery;
    col()
        .w_full()
        .gap(space::XL)
        .child(
            AsyncRow::new("job-check", copy::CHECK_TITLE, copy::CHECK, copy::CHECKING)
                .detail(copy::CHECK_DETAIL)
                .build(ui, &state.check, send(Msg::Advance(Job::Check))),
        )
        .child(
            AsyncRow::new("job-sync", copy::SYNC_TITLE, copy::SYNC, copy::SYNCING)
                .build(ui, &state.sync, send(Msg::Advance(Job::Sync))),
        )
        .child(
            AsyncRow::new("job-install", copy::INSTALL_TITLE, copy::INSTALL, copy::INSTALLING)
                .build(ui, &state.install, send(Msg::Advance(Job::Install))),
        )
}

fn empty(ui: &Ui) -> El {
    let action = Button::new(copy::EMPTY_ACTION)
        .variant(ButtonVariant::Contrast)
        .on_press(did(copy::EMPTY_ACTION))
        .build(&ui.kit)
        .key("empty-action");
    col()
        .w_full()
        .h(size::SWATCH + size::SWATCH / 2.0)
        .radius(radius::MD)
        .child(
            EmptyState::new(&icons::FOLDER, copy::EMPTY_TITLE, copy::EMPTY_DETAIL)
                .action(action)
                .build(ui),
        )
}
