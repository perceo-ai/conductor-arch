//! The frame every card on this screen is drawn in: a title, one status
//! pill, the card's own actions, and a body. Also the few lines the cards
//! share: a named fact, a note, and the loading and could-not-load states.

use rune::{El, col, row};
use rune_kit::{Button, ButtonVariant, Divider, Spinner};

use super::fetched::Fetched;
use crate::state::AppState;
use crate::strings::host_setup as copy;
use crate::theme::{radius, size, space, typography};
use crate::ui::{self, StatusTone, Ui, icons, label};

pub struct Card {
    key: String,
    title: String,
    detail: Option<String>,
    pill: Option<(StatusTone, String)>,
    actions: Vec<El>,
    body: Vec<El>,
}

impl Card {
    /// `key` names the card in the element tree; its parts are keyed from it.
    #[must_use]
    pub fn new(key: &str, title: &str) -> Self {
        Self {
            key: key.to_owned(),
            title: title.to_owned(),
            detail: None,
            pill: None,
            actions: Vec::new(),
            body: Vec::new(),
        }
    }

    /// One line under the title saying what the card is for.
    #[must_use]
    pub fn detail(mut self, detail: &str) -> Self {
        self.detail = Some(detail.to_owned());
        self
    }

    /// Where the thing this card manages stands, in the one vocabulary from
    /// `strings::host_setup`.
    #[must_use]
    pub fn pill(mut self, tone: StatusTone, text: &str) -> Self {
        self.pill = Some((tone, text.to_owned()));
        self
    }

    /// A control at the trailing edge of the title row.
    #[must_use]
    pub fn action(mut self, action: El) -> Self {
        self.actions.push(action);
        self
    }

    #[must_use]
    pub fn children(mut self, children: impl IntoIterator<Item = El>) -> Self {
        self.body.extend(children);
        self
    }

    #[must_use]
    pub fn build(self, ui: &Ui) -> El {
        let theme = &ui.theme;
        let title = label(&self.title, typography::HEADING, theme.text.heading)
            .truncate()
            .role("heading");
        let words = col().grow(1.0).shrink().gap(space::HAIR).child(title);
        let words = match &self.detail {
            Some(detail) => words.child(label(detail, typography::SMALL, theme.text.label).wrap()),
            None => words,
        };
        let pill = self.pill.map(|(tone, text)| {
            ui::status_pill(ui, tone, &text).key(format!("{}-pill", self.key))
        });
        let head = row()
            .w_full()
            .items_center()
            .gap(space::LG)
            .child(words)
            .children(pill)
            .child(row().items_center().gap(space::SM).children(self.actions));
        col()
            .w_full()
            .padding(space::XL)
            .gap(space::LG)
            .radius(radius::LG)
            .fill(theme.surface.raised.into())
            .border(size::BORDER, theme.border.hairline.into())
            .child(head)
            .children(self.body)
            .role("group")
            .label(self.title)
            .key(self.key)
    }
}

/// The one refresh control: the same icon, the same word, on every card.
/// Off while the card is already reading.
pub fn refresh(
    ui: &Ui,
    key: &str,
    busy: bool,
    on_press: impl Fn(&mut AppState) + 'static,
) -> El {
    ui::icon_button(&icons::REFRESH, copy::REFRESH)
        .disabled(busy)
        .on_press(on_press)
        .build(&ui.kit)
        .key(format!("{key}-refresh"))
}

/// A named fact: what it is on the leading edge, its value after it.
#[must_use]
pub fn fact(ui: &Ui, name: &str, value: &str) -> El {
    let theme = &ui.theme;
    row()
        .w_full()
        .gap(space::LG)
        .child(label(name, typography::SMALL, theme.text.faint).w(size::FACT_NAME))
        .child(
            label(value, typography::SMALL, theme.text.body)
                .wrap()
                .grow(1.0)
                .shrink(),
        )
}

/// A sentence of explanation inside a card.
#[must_use]
pub fn note(ui: &Ui, text: &str) -> El {
    label(text, typography::SMALL, ui.theme.text.label)
        .wrap()
        .w_full()
}

/// A hairline between the parts of a card.
#[must_use]
pub fn divider(ui: &Ui) -> El {
    Divider::horizontal().build(&ui.kit)
}

/// A button in a card. `variant` says how much it stands out.
pub fn button(
    ui: &Ui,
    key: &str,
    text: &str,
    variant: ButtonVariant,
    on_press: impl Fn(&mut AppState) + 'static,
) -> El {
    Button::new(text)
        .variant(variant)
        .on_press(on_press)
        .build(&ui.kit)
        .key(key)
}

/// A card's body for data that is read from the daemon: a spinner before the
/// first answer, the reason and a way to retry when there is none, and
/// `ready` once there is one. A failed refresh keeps the old answer and adds
/// the reason above it.
pub fn body<T>(
    ui: &Ui,
    key: &str,
    fetched: &Fetched<T>,
    retry: impl Fn(&mut AppState) + 'static,
    ready: impl FnOnce(&T) -> Vec<El>,
) -> Vec<El> {
    let theme = &ui.theme;
    let problem = fetched.error().map(|reason| {
        row()
            .w_full()
            .items_center()
            .gap(space::MD)
            .child(
                label(&copy::could_not_load(reason), typography::SMALL, theme.status.error)
                    .wrap()
                    .grow(1.0)
                    .shrink()
                    .role("status")
                    .key(format!("{key}-problem")),
            )
            .child(button(
                ui,
                &format!("{key}-retry"),
                copy::TRY_AGAIN,
                ButtonVariant::Neutral,
                retry,
            ))
    });
    match fetched.value() {
        Some(value) => problem.into_iter().chain(ready(value)).collect(),
        None if problem.is_some() => problem.into_iter().collect(),
        None => vec![
            row()
                .items_center()
                .gap(space::SM)
                .child(Spinner::new().size(size::ICON_SM).build(&ui.kit))
                .child(label(copy::LOADING, typography::SMALL, theme.text.label))
                .role("status")
                .key(format!("{key}-loading")),
        ],
    }
}
