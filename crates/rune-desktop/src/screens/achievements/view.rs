//! The achievements page: header, the two views' tabs, the score, and the
//! view itself.

use archductor_core::achievements::{AchievementsSummary, DiscoverySummary};
use rune::{El, ScrollSpec, col, icon, row};
use rune_kit::{Badge, BadgeVariant, Button, ButtonVariant, Callout};

use super::cards;
use super::model::{Board, Tab};
use super::state::State;
use super::update::{Msg, send, update};
use crate::daemon::DaemonError;
use crate::state::AppState;
use crate::strings::achievements as copy;
use crate::theme::{size, space, typography};
use crate::ui::{self, PageHeader, Segments, Ui, icons, label};

pub fn view(app: &AppState, ui: &Ui) -> El {
    let state = &app.screens.achievements;
    let reading = state.summary.is_reading();
    let rescan = Button::new(if reading {
        copy::SCANNING
    } else {
        copy::RESCAN
    })
    .variant(if reading {
        ButtonVariant::Loading
    } else {
        ButtonVariant::Neutral
    })
    .disabled(reading)
    .on_press(send(Msg::Rescan))
    .build(&ui.kit)
    .key("achievements-rescan");
    let page = col()
        .w_full()
        .h_full()
        .padding(space::PAGE)
        .gap(space::XL)
        .child(PageHeader::new(copy::TITLE).action(rescan).build(ui));
    let summary = state.summary.value();
    let page = match state.summary.error() {
        Some(error) => page.child(banner(ui, error, summary.is_some())),
        None => page,
    };
    let page = match summary {
        Some(summary) => page
            .child(row().child(tabs(ui, state.tab)))
            .child(score(ui, summary))
            .child(body(ui, state, summary)),
        None if state.summary.error().is_some() => page,
        None => page.child(
            ui::empty_state(
                ui,
                &icons::TROPHY,
                copy::READING_TITLE,
                copy::READING_DETAIL,
            )
            .role("status")
            .key("achievements-reading"),
        ),
    };
    page.key("achievements")
}

/// The last read failed. A summary read before stays on show under this.
fn banner(ui: &Ui, error: &DaemonError, still_showing: bool) -> El {
    let callout = Callout::danger()
        .title(copy::LOAD_FAILED)
        .description(error.to_string());
    let callout = if still_showing {
        callout.child(
            label(copy::STILL_SHOWING, typography::SMALL, ui.theme.text.body)
                .wrap()
                .key("achievements-still-showing"),
        )
    } else {
        callout
    };
    callout
        .role("alert")
        .action(
            Button::new(copy::TRY_AGAIN)
                .variant(ButtonVariant::Neutral)
                .on_press(send(Msg::Rescan))
                .build(&ui.kit)
                .key("achievements-retry"),
        )
        .build(&ui.kit)
        .key("achievements-error")
}

fn tabs(ui: &Ui, current: Tab) -> El {
    Segments::tabs("achievements-tabs", copy::VIEWS)
        .option(copy::TAB_ACHIEVEMENTS)
        .option(copy::TAB_DISCOVERY)
        .selected(current.index())
        .build(ui, |app, index| {
            if let Some(tab) = Tab::ALL.get(index) {
                update(app, Msg::Show(*tab));
            }
        })
}

/// The three numbers: always on show once there is a summary.
fn score(ui: &Ui, summary: &AchievementsSummary) -> El {
    let theme = &ui.theme;
    let stat = |key: &'static str, value: String, name: &str| {
        col()
            .gap(space::HAIR)
            .child(label(&value, typography::HEADING, theme.text.heading))
            .child(label(name, typography::SMALL, theme.text.label))
            .role("group")
            .label(format!("{name} {value}"))
            .key(key)
    };
    let discovery = &summary.discovery;
    row()
        .w_full()
        .items_center()
        .gap(space::XXL)
        .child(icon(&icons::TROPHY, size::ICON_LARGE).color(theme.accent.fill.into()))
        .child(stat(
            "achievements-score-unlocked",
            copy::out_of(summary.unlocked, summary.total),
            copy::UNLOCKED,
        ))
        .child(stat(
            "achievements-score-tiers",
            summary.tiers_earned.to_string(),
            copy::TIERS_EARNED,
        ))
        .child(stat(
            "achievements-score-names",
            copy::out_of(discovery.discovered, discovery.total),
            copy::NAMES_DISCOVERED,
        ))
        .role("group")
        .label(copy::SCORE)
        .key("achievements-score")
}

fn body(ui: &Ui, state: &State, summary: &AchievementsSummary) -> El {
    let content = match state.tab {
        Tab::Achievements => {
            let board = Board::new(summary, !state.hide_locked);
            cards::board(ui, state, &board).key("achievements-board")
        }
        Tab::Discovery => discovery(ui, &summary.discovery).key("achievements-discovery"),
    };
    col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec { stick_bottom: false })
        .child(content)
        .key("achievements-body")
}

/// Which generated workspace names have been met. One not met yet is shown
/// as question marks and announced as not discovered, never by name.
fn discovery(ui: &Ui, discovery: &DiscoverySummary) -> El {
    let theme = &ui.theme;
    let names = discovery.names.iter().enumerate().map(|(index, entry)| {
        let chip = if entry.discovered {
            Badge::new(&entry.name)
                .variant(BadgeVariant::Accent)
                .non_live()
                .build(&ui.kit)
                .help(copy::DISCOVERED)
        } else {
            Badge::new(copy::undiscovered(&entry.name))
                .variant(BadgeVariant::Neutral)
                .non_live()
                .a11y_label(copy::NOT_DISCOVERED)
                .build(&ui.kit)
                .help(copy::NOT_DISCOVERED)
        };
        chip.role("listitem")
            .key(format!("achievements-name-{index}"))
    });
    col()
        .w_full()
        .gap(space::LG)
        .child(label(copy::DISCOVERY_NOTE, typography::SMALL, theme.text.label).wrap())
        .child(
            row()
                .w_full()
                .gap(space::MD)
                .flex_wrap()
                .children(names)
                .role("list")
                .label(copy::NAMES)
                .key("achievements-names"),
        )
}
