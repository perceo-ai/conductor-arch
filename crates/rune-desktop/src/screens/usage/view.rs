//! The usage page: the plans' limits, the totals, and the tables.

use archductor_core::usage_summary::{UsageGroup, UsageSummary};
use rune::{El, Tx, col, row};
use rune_kit::{Button, ButtonVariant, Callout};

use super::state::{Period, State, TABLES};
use super::{chart, tables};
use super::update::{Msg, send, update};
use crate::daemon::DaemonError;
use crate::os::open::open_url;
use crate::screens::host_setup::{self, Card};
use crate::state::AppState;
use crate::strings::usage as copy;
use crate::theme::{size, space, typography};
use crate::ui::ScrollFaded as _;
use crate::ui::{self, PageHeader, Segments, Ui, icons, label};

pub fn view(app: &AppState, ui: &mut Ui) -> El {
    let state = &app.screens.usage;
    let refresh = ui::icon_button(&icons::REFRESH, copy::REFRESH)
        .disabled(state.reading)
        .on_press(send(Msg::Refresh))
        .build(&ui.kit)
        .key("usage-refresh");
    let limits = host_setup::limits(app, ui);
    let mut cards = vec![limits];
    cards.extend(
        state
            .error
            .as_ref()
            .map(|error| failed(ui, error, !state.shown.is_empty())),
    );
    match state.table(UsageGroup::Agent) {
        Some(summary) => {
            cards.push(totals(app, ui, state, summary));
            if summary.total.tokens.total() > 0 {
                cards.extend(state.table(UsageGroup::Day).and_then(|days| chart::card(ui, days)));
                cards.extend(
                    TABLES
                        .into_iter()
                        .filter_map(|by| state.table(by))
                        .map(|summary| tables::card(app, ui, summary)),
                );
            }
        }
        None if state.error.is_none() => cards.push(
            ui::empty_state(ui, &icons::GAUGE, copy::READING_TITLE, copy::READING_DETAIL)
                .role("status")
                .key("usage-reading"),
        ),
        None => {}
    }
    col()
        .w_full()
        .h_full()
        .padding(space::PAGE)
        .gap(space::XL)
        .child(
            PageHeader::new(copy::TITLE)
                .detail(&copy::detail(&app.daemon.label()))
                .action(refresh)
                .build(ui),
        )
        .child(
            col()
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll_faded()
                .child(
                    col()
                        .w_full()
                        .max_w(size::READABLE)
                        .gap(space::XL)
                        .children(cards),
                )
                .key("usage-body"),
        )
        .key("usage")
}

fn failed(ui: &Ui, error: &DaemonError, still_showing: bool) -> El {
    let callout = Callout::danger()
        .title(copy::LOAD_FAILED)
        .description(error.to_string());
    let callout = if still_showing {
        callout.child(label(copy::STILL_SHOWING, typography::SMALL, ui.theme.text.body).wrap())
    } else {
        callout
    };
    callout
        .role("alert")
        .action(
            Button::new(copy::TRY_AGAIN)
                .variant(ButtonVariant::Neutral)
                .on_press(send(Msg::Refresh))
                .build(&ui.kit)
                .key("usage-retry"),
        )
        .build(&ui.kit)
        .key("usage-error")
}

fn periods(ui: &Ui, state: &State) -> El {
    Period::ALL
        .iter()
        .fold(Segments::new("usage-period", copy::PERIOD), |control, period| {
            control.option(copy::period(*period))
        })
        .selected(state.period.index())
        .build(ui, |app, index| {
            if let Some(period) = Period::ALL.get(index) {
                update(app, Msg::Show(*period));
            }
        })
}

/// The whole period in a few numbers, and everything to know about them.
fn totals(app: &AppState, ui: &Ui, state: &State, summary: &UsageSummary) -> El {
    let total = &summary.total;
    let card = Card::new("usage-totals", copy::TOTALS)
        .detail(&copy::since(&summary.since))
        .action(periods(ui, state));
    if total.tokens.total() == 0 {
        return card
            .children([
                ui::empty_state(ui, &icons::GAUGE, copy::NOTHING_TITLE, copy::NOTHING_DETAIL)
                    .key("usage-nothing"),
            ])
            .children(silent(app, ui, summary))
            .build(ui);
    }
    let theme = &ui.theme;
    let stat = |key: &str, name: &str, value: String, spoken: String| {
        col()
            .gap(space::HAIR)
            .child(label(&value, typography::HEADING, theme.text.heading))
            .child(label(name, typography::SMALL, theme.text.label))
            .role("group")
            .label(copy::stat(name, &spoken))
            .key(format!("usage-total-{key}"))
    };
    let tokens = |key: &str, name: &str, count: i64| {
        stat(
            key,
            name,
            copy::marked(copy::tokens(count), total.tokens_complete),
            copy::marked_aloud(copy::exact(count), total.tokens_complete),
        )
    };
    let cost = copy::cost(total);
    let mut numbers = vec![
        stat("cost", copy::COST, cost.clone(), cost),
        tokens("input", copy::INPUT, total.tokens.input),
        tokens("cache-read", copy::CACHE_READ, total.tokens.cache_read),
        stat(
            "cache-write",
            copy::CACHE_WRITE,
            copy::cache_write(total),
            copy::marked_aloud(
                copy::exact_reported(total.tokens.cache_write),
                total.tokens.cache_write.is_none()
                    || (total.tokens_complete && total.cache_write_complete),
            ),
        ),
        tokens("output", copy::OUTPUT, total.tokens.output),
    ];
    numbers.extend(
        total
            .tokens
            .thinking
            .map(|thinking| tokens("thinking", copy::THINKING, thinking)),
    );
    let note = |key: &str, text: &str| {
        label(text, typography::SMALL, theme.text.label)
            .wrap()
            .w_full()
            .key(key.to_owned())
    };
    let agents = app
        .screens
        .host_setup
        .providers
        .display_all(&summary.prices.agents);
    let source = summary.prices.source.clone();
    let prices = row().child(
        Button::new(copy::OPEN_PRICES)
            .variant(ButtonVariant::Outline)
            .icon(&icons::EXTERNAL)
            .on_press(move |app: &mut AppState, tx: &mut Tx| open_url(app, tx, &source))
            .build(&ui.kit)
            .key("usage-prices-open"),
    );
    card.children([
        row()
            .w_full()
            .flex_wrap()
            .gap(space::XXL)
            .children(numbers)
            .key("usage-numbers"),
        note("usage-estimate", copy::ESTIMATE),
    ])
    .children((!total.cost_complete).then(|| note("usage-incomplete", copy::INCOMPLETE)))
    .children((!total.tokens_complete).then(|| note("usage-partial", copy::PARTIAL)))
    .children(
        (total.tokens.cache_write.is_some() && !total.cache_write_complete)
            .then(|| note("usage-partial-cache-write", copy::PARTIAL_CACHE_WRITE)),
    )
    .children([
        note(
            "usage-prices",
            &copy::prices(&agents, &summary.prices.source, &summary.prices.checked_on),
        ),
        prices,
    ])
    .children(silent(app, ui, summary))
    .children(
        summary
            .counted_since
            .as_deref()
            .map(|day| note("usage-counting-began", &copy::counting_began(day))),
    )
    .children([note("usage-outside", copy::OUTSIDE)])
    .build(ui)
}

/// The agents that ran and state no figures: missing, not zero.
fn silent(app: &AppState, ui: &Ui, summary: &UsageSummary) -> Option<El> {
    (!summary.not_reported.is_empty()).then(|| {
        let names = app
            .screens
            .host_setup
            .providers
            .display_all(&summary.not_reported);
        label(
            &copy::not_reported(&names),
            typography::SMALL,
            ui.theme.text.label,
        )
        .wrap()
        .w_full()
        .key("usage-not-reported")
    })
}
