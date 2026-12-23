//! A row for something that takes a while: what it does, a button to do it,
//! and where it stands. Used wherever the app asks the daemon to act
//! (check, sync, install, sign in) so each of those reads the same way.

use rune::{El, col, icon, row};
use rune_kit::{Button, ButtonVariant, Spinner};

use super::{Ui, icons, label};
use crate::state::AppState;
use crate::theme::{size, space, typography};

/// Where an action stands.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum AsyncAction {
    /// Not started.
    #[default]
    Idle,
    /// Running. The button is disabled so it cannot be started twice.
    Busy,
    /// Finished, with what to tell the person.
    Done(String),
    /// Failed, with the reason written for people. The button stays
    /// enabled, to try again.
    Failed(String),
}

impl AsyncAction {
    #[must_use]
    pub const fn is_busy(&self) -> bool {
        matches!(self, Self::Busy)
    }
}

pub struct AsyncRow {
    key: String,
    title: String,
    detail: Option<String>,
    button: String,
    busy_label: String,
    destructive: bool,
}

impl AsyncRow {
    /// `button` names the action; `busy_label` is what the button and the
    /// status line say while it runs ("Checking…"). The button is keyed
    /// `<key>-button` and the status line `<key>-status`.
    #[must_use]
    pub fn new(key: &str, title: &str, button: &str, busy_label: &str) -> Self {
        Self {
            key: key.to_owned(),
            title: title.to_owned(),
            detail: None,
            button: button.to_owned(),
            busy_label: busy_label.to_owned(),
            destructive: false,
        }
    }

    #[must_use]
    pub fn detail(mut self, detail: &str) -> Self {
        self.detail = Some(detail.to_owned());
        self
    }

    #[must_use]
    pub const fn destructive(mut self) -> Self {
        self.destructive = true;
        self
    }

    pub fn build(
        self,
        ui: &Ui,
        state: &AsyncAction,
        on_press: impl Fn(&mut AppState) + 'static,
    ) -> El {
        let theme = &ui.theme;
        let busy = state.is_busy();
        let button = Button::new(if busy { &self.busy_label } else { &self.button })
            .variant(match (busy, self.destructive) {
                (true, _) => ButtonVariant::Loading,
                (false, true) => ButtonVariant::Danger,
                (false, false) => ButtonVariant::Neutral,
            })
            .disabled(busy)
            .on_press(on_press)
            .build(&ui.kit)
            .key(format!("{}-button", self.key));
        let words = col()
            .grow(1.0)
            .shrink()
            .gap(space::HAIR)
            .child(label(&self.title, typography::BODY_STRONG, theme.text.heading).truncate());
        let words = match &self.detail {
            Some(detail) => words.child(label(detail, typography::SMALL, theme.text.label).wrap()),
            None => words,
        };
        let status = match state {
            AsyncAction::Idle => None,
            AsyncAction::Busy => Some(
                row()
                    .items_center()
                    .gap(space::SM)
                    .child(Spinner::new().size(size::ICON_SM).build(&ui.kit))
                    .child(label(&self.busy_label, typography::SMALL, theme.text.label)),
            ),
            AsyncAction::Done(message) => Some(
                row()
                    .items_center()
                    .gap(space::SM)
                    .child(
                        icon(&icons::CIRCLE_CHECK, size::ICON_SM)
                            .color(theme.status.success.into()),
                    )
                    .child(label(message, typography::SMALL, theme.text.label).wrap()),
            ),
            AsyncAction::Failed(reason) => Some(
                row()
                    .items_center()
                    .gap(space::SM)
                    .child(icon(&icons::CIRCLE_X, size::ICON_SM).color(theme.status.error.into()))
                    .child(label(reason, typography::SMALL, theme.status.error).wrap()),
            ),
        };
        // The status line is always in the tree, so a screen reader hears
        // it change; it is announced politely, or at once for a failure.
        let live = if matches!(state, AsyncAction::Failed(_)) {
            rune::LiveRegion::Assertive
        } else {
            rune::LiveRegion::Polite
        };
        let status = status
            .unwrap_or_else(row)
            .role("status")
            .live_region(live)
            .key(format!("{}-status", self.key));
        col()
            .w_full()
            .gap(space::SM)
            .child(
                row()
                    .w_full()
                    .items_center()
                    .gap(space::LG)
                    .child(words)
                    .child(button),
            )
            .child(status)
            .key(self.key)
    }
}
