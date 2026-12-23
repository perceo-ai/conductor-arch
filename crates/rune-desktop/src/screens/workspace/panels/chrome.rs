//! What every panel here draws the same way: its frame, a section heading,
//! "loading", "could not be read", "may be out of date", the line that says
//! how an action went, and a labelled text field.

use rune::{El, LiveRegion, ScrollSpec, TextEdit, Tx, col, icon, row};
use rune_kit::{Button, ButtonVariant, Spinner, TextInput};

use super::Panels;
use crate::state::AppState;
use crate::strings::panels as copy;
use crate::theme::{size, space, typography};
use crate::ui::{self, AsyncAction, Ui, icons, label};

/// A panel: `head` stays put (forms, feedback), `body` scrolls under it.
pub fn panel(key: &str, head: Vec<El>, body: El) -> El {
    col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(
            col()
                .w_full()
                .px(space::XL)
                .pt(space::LG)
                .gap(space::MD)
                .children(head),
        )
        .child(
            col()
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(ScrollSpec { stick_bottom: false })
                .child(col().w_full().padding(space::XL).gap(space::LG).child(body))
                .key(format!("{key}-scroll")),
        )
        .key(key)
}

/// The heading of one part of a panel.
pub fn section(ui: &Ui, title: &str) -> El {
    label(title, typography::OVERLINE, ui.theme.text.faint).role("heading")
}

/// A list a screen reader announces as one, under `name`.
pub fn list(key: &str, name: &str, rows: Vec<El>) -> El {
    col()
        .w_full()
        .gap(space::MD)
        .role("list")
        .label(name)
        .children(rows)
        .key(key)
}

pub fn loading(ui: &Ui, key: &str) -> El {
    row()
        .items_center()
        .gap(space::SM)
        .role("status")
        .child(Spinner::new().size(size::ICON_SM).build(&ui.kit))
        .child(label(copy::LOADING, typography::SMALL, ui.theme.text.label))
        .key(key)
}

fn retry_button(ui: &Ui, key: &str, retry: impl Fn(&mut AppState) + 'static) -> El {
    Button::new(copy::TRY_AGAIN)
        .variant(ButtonVariant::Neutral)
        .on_press(retry)
        .build(&ui.kit)
        .key(format!("{key}-retry"))
}

/// The first read failed: what happened, and the way out.
pub fn failed(ui: &Ui, key: &str, reason: &str, retry: impl Fn(&mut AppState) + 'static) -> El {
    let theme = &ui.theme;
    col()
        .w_full()
        .gap(space::MD)
        .child(
            col()
                .w_full()
                .gap(space::XS)
                .role("alert")
                .child(label(copy::NOT_READ, typography::BODY_STRONG, theme.text.heading))
                .child(label(reason, typography::SMALL, theme.status.error).wrap()),
        )
        .child(row().child(retry_button(ui, key, retry)))
        .key(key)
}

/// A re-read failed, so what is listed may be out of date.
pub fn stale(ui: &Ui, key: &str, reason: &str, retry: impl Fn(&mut AppState) + 'static) -> El {
    let theme = &ui.theme;
    row()
        .w_full()
        .items_center()
        .gap(space::MD)
        .child(icon(&icons::ALERT, size::ICON_SM).color(theme.status.warning.into()))
        .child(
            label(&copy::stale(reason), typography::SMALL, theme.text.label)
                .wrap()
                .grow(1.0)
                .shrink()
                .role("status"),
        )
        .child(retry_button(ui, key, retry))
        .key(key)
}

/// How the panel's last action went. Always in the tree, so a screen
/// reader hears it change: politely, or at once for a failure.
pub fn feedback(ui: &Ui, key: &str, action: &AsyncAction, busy: &str) -> El {
    let theme = &ui.theme;
    let pair = |glyph: El, words: El| row().items_center().gap(space::SM).child(glyph).child(words);
    let (content, live) = match action {
        AsyncAction::Idle => (row(), LiveRegion::Polite),
        AsyncAction::Busy => (
            pair(
                Spinner::new().size(size::ICON_SM).build(&ui.kit),
                label(busy, typography::SMALL, theme.text.label),
            ),
            LiveRegion::Polite,
        ),
        AsyncAction::Done(message) => (
            pair(
                icon(&icons::CIRCLE_CHECK, size::ICON_SM).color(theme.status.success.into()),
                label(message, typography::SMALL, theme.text.label).wrap().shrink(),
            ),
            LiveRegion::Polite,
        ),
        AsyncAction::Failed(reason) => (
            pair(
                icon(&icons::CIRCLE_X, size::ICON_SM).color(theme.status.error.into()),
                label(reason, typography::SMALL, theme.status.error).wrap().shrink(),
            ),
            LiveRegion::Assertive,
        ),
    };
    content.w_full().role("status").live_region(live).key(key)
}

/// A way to reach one of a workspace's text fields from the app state.
pub fn lens(
    workspace: &str,
    pick: fn(&mut Panels) -> Option<&mut TextEdit>,
) -> impl for<'a> Fn(&'a mut AppState) -> Option<&'a mut TextEdit> + 'static {
    let workspace = workspace.to_owned();
    move |app| app.screens.workspace.panels.of_mut(&workspace).and_then(pick)
}

/// One line of text to type, named for a screen reader. Return submits.
pub fn text_field(
    ui: &Ui,
    edit: &TextEdit,
    name: &str,
    placeholder: &str,
    on_edit: impl for<'a> Fn(&'a mut AppState) -> Option<&'a mut TextEdit> + 'static,
    on_submit: impl Fn(&mut AppState) + 'static,
) -> El {
    TextInput::new(edit)
        .label(name)
        .placeholder(placeholder)
        .width(None)
        .on_edit_opt(on_edit)
        .on_submit(move |app: &mut AppState, _: &mut Tx| on_submit(app))
        .build(&ui.kit)
}

/// The button that does a panel's main thing. It cannot be pressed twice.
pub fn action_button(
    ui: &Ui,
    title: &str,
    enabled: bool,
    on_press: impl Fn(&mut AppState) + 'static,
) -> El {
    Button::new(title)
        .variant(ButtonVariant::Contrast)
        .disabled(!enabled)
        .on_press(on_press)
        .build(&ui.kit)
}

/// Nothing to list yet.
pub fn empty(ui: &Ui, key: &str, glyph: &'static rune::Icon, title: &str, detail: &str) -> El {
    ui::empty_state(ui, glyph, title, detail).key(key)
}
