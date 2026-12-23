//! The readiness card, and the list of requirement rows it shares with the
//! setup gate.

use rune::{El, Tx, col, row};
use rune_kit::{Button, ButtonVariant};

use super::super::card::{self, Card};
use super::{Report, Row, RowState, file_access, links, load, recheck};
use crate::os::open::open_url;
use crate::state::AppState;
use crate::strings::host_setup as words;
use crate::strings::host_setup::readiness as copy;
use crate::theme::{space, typography};
use crate::ui::{self, StatusTone, Ui, label};

const KEY: &str = "readiness-card";

pub fn card(app: &AppState, ui: &mut Ui) -> El {
    let state = &app.screens.host_setup.readiness;
    let checking = state.report.is_loading();
    let (tone, word) = match state.report.value() {
        Some(report) if report.complete && report.denied.is_empty() => {
            (StatusTone::Success, words::READY)
        }
        Some(_) => (StatusTone::Warning, words::NEEDS_ATTENTION),
        None if checking => (StatusTone::Active, words::WORKING),
        None => (StatusTone::Neutral, words::UNAVAILABLE),
    };
    let body = card::body(ui, KEY, &state.report, load, |report| {
        let summary = if report.complete {
            copy::ALL_READY
        } else {
            report.feedback.as_str()
        };
        let mut parts = vec![card::note(ui, summary), rows(app, ui, KEY, report)];
        parts.extend(file_access::card(app, ui, KEY, &report.denied));
        parts.extend(problem(ui, KEY, report));
        parts
    });
    Card::new(KEY, copy::TITLE)
        .detail(copy::DETAIL)
        .pill(tone, word)
        .action(check_again(ui, KEY, checking, ButtonVariant::Neutral))
        .children(body)
        .build(ui)
}

/// The one "Check again" button. Says so while the check runs, and cannot
/// start a second.
pub fn check_again(ui: &Ui, prefix: &str, checking: bool, variant: ButtonVariant) -> El {
    Button::new(if checking { copy::CHECKING } else { copy::CHECK_AGAIN })
        .variant(if checking { ButtonVariant::Loading } else { variant })
        .disabled(checking)
        .on_press(recheck)
        .build(&ui.kit)
        .key(format!("{prefix}-check"))
}

/// Why the machine could not look afresh, when it tried and could not.
pub fn problem(ui: &Ui, prefix: &str, report: &Report) -> Option<El> {
    report.refresh_error.as_deref().map(|reason| {
        label(&copy::refresh_problem(reason), typography::SMALL, ui.theme.status.error)
            .wrap()
            .w_full()
            .role("status")
            .key(format!("{prefix}-refresh-problem"))
    })
}

/// The requirement rows. `prefix` keys them, so the gate and the card can
/// both be on screen.
pub fn rows(app: &AppState, ui: &Ui, prefix: &str, report: &Report) -> El {
    col()
        .w_full()
        .gap(space::LG)
        .children(
            report
                .rows
                .iter()
                .enumerate()
                .map(|(index, item)| requirement(app, ui, &format!("{prefix}-row-{index}"), item)),
        )
        .role("list")
        .label(copy::ROWS)
}

/// The pill for a row, in the screen's one status vocabulary. A missing
/// optional tool is not an alarm.
const fn status(item: &Row) -> (StatusTone, &'static str) {
    match (item.state, item.required) {
        (RowState::Ready, _) => (StatusTone::Success, words::READY),
        (RowState::Action, _) => (StatusTone::Warning, words::NEEDS_ATTENTION),
        (RowState::Missing, true) => (StatusTone::Danger, words::NOT_SET_UP),
        (RowState::Missing, false) => (StatusTone::Neutral, words::NOT_SET_UP),
    }
}

fn requirement(app: &AppState, ui: &Ui, key: &str, item: &Row) -> El {
    let theme = &ui.theme;
    let (tone, word) = status(item);
    let need = if item.required { copy::REQUIRED } else { copy::OPTIONAL };
    let words = col()
        .grow(1.0)
        .shrink()
        .gap(space::HAIR)
        .child(
            row()
                .items_center()
                .gap(space::MD)
                .child(label(&item.name, typography::BODY_STRONG, theme.text.heading))
                .child(label(need, typography::CAPTION, theme.text.faint)),
        )
        .child(label(&item.detail, typography::SMALL, theme.text.label).wrap());
    let install = if item.state == RowState::Ready {
        Vec::new()
    } else {
        links::install(&item.kind, &app.screens.host_setup.providers)
    };
    let buttons = install.into_iter().enumerate().map(|(index, link)| {
        let url = link.url;
        Button::new(&link.label)
            .variant(ButtonVariant::Outline)
            .icon(&ui::icons::EXTERNAL)
            .on_press(move |app: &mut AppState, tx: &mut Tx| open_url(app, tx, url))
            .build(&ui.kit)
            .key(format!("{key}-get-{index}"))
    });
    row()
        .w_full()
        .items_center()
        .gap(space::LG)
        .child(ui::status_pill(ui, tone, word))
        .child(words)
        .child(row().items_center().gap(space::SM).children(buttons))
        .role("listitem")
        .label(copy::row_label(&item.name, word))
        .key(key)
}
