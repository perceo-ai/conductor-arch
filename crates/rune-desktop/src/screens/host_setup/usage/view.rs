//! The usage card: one block per agent, a bar per limit window.

use rune::{El, Tx, col, row};
use rune_kit::{Button, ButtonVariant, Progress};

use super::super::card::{self, Card};
use super::{Meter, Provider, Severity, Status, load, refresh, reset_text};
use crate::os::open::open_url;
use crate::state::AppState;
use crate::strings::host_setup as words;
use crate::strings::host_setup::usage as copy;
use crate::theme::{size, space, typography};
use crate::ui::{self, StatusTone, Ui, icons, label};

const KEY: &str = "usage-card";

pub fn card(app: &AppState, ui: &mut Ui) -> El {
    let state = &app.screens.host_setup.usage;
    let body = card::body(ui, KEY, &state.report, load, |providers| {
        if providers.is_empty() {
            return vec![
                col()
                    .w_full()
                    .h(size::SWATCH)
                    .child(ui::empty_state(ui, &icons::GAUGE, copy::EMPTY_TITLE, copy::EMPTY_DETAIL))
                    .key("usage-empty"),
            ];
        }
        let mut blocks = Vec::new();
        for (index, provider) in providers.iter().enumerate() {
            if index > 0 {
                blocks.push(card::divider(ui));
            }
            blocks.push(block(ui, provider, state.now));
        }
        blocks
    });
    Card::new(KEY, copy::TITLE)
        .detail(copy::DETAIL)
        .action(card::refresh(ui, KEY, state.report.is_loading(), refresh))
        .children(body)
        .build(ui)
}

/// Where an agent's usage stands, in the screen's one status vocabulary.
fn status(provider: &Provider) -> (StatusTone, &'static str) {
    match provider.status {
        Status::Ok => match provider.worst().map(|meter| meter.severity) {
            Some(Severity::Critical) => (StatusTone::Danger, words::NEEDS_ATTENTION),
            Some(Severity::Warning) => (StatusTone::Warning, words::NEEDS_ATTENTION),
            _ => (StatusTone::Success, words::READY),
        },
        Status::Unauthenticated => (StatusTone::Neutral, words::NOT_SET_UP),
        Status::Error => (StatusTone::Danger, words::NEEDS_ATTENTION),
        Status::Unsupported | Status::Unknown => (StatusTone::Neutral, words::UNAVAILABLE),
    }
}

fn block(ui: &Ui, provider: &Provider, now: i64) -> El {
    let theme = &ui.theme;
    let key = format!("usage-{}", provider.key);
    let (tone, word) = status(provider);
    let head = row()
        .w_full()
        .items_center()
        .gap(space::MD)
        .child(label(&provider.name, typography::BODY_STRONG, theme.text.heading).role("heading"))
        .children(
            provider
                .plan
                .as_deref()
                .map(|plan| label(plan, typography::CAPTION_STRONG, theme.text.faint)),
        )
        .child(row().grow(1.0))
        .child(ui::status_pill(ui, tone, word).key(format!("{key}-pill")));
    let headline = label(&provider.headline(), typography::SMALL, theme.text.label)
        .wrap()
        .w_full()
        .key(format!("{key}-headline"));
    let account = provider
        .account
        .as_deref()
        .map(|account| card::fact(ui, copy::ACCOUNT, account));
    let meters = provider
        .meters
        .iter()
        .enumerate()
        .map(|(index, item)| meter(ui, &format!("{key}-meter-{index}"), &provider.name, item, now));
    // The agent's own usage page is the way forward only when the app has
    // nothing to show for it.
    let manage = provider
        .manage_url
        .clone()
        .filter(|_| provider.status != Status::Ok)
        .map(|url| {
            row().child(
                Button::new(copy::open_usage(&provider.name))
                    .variant(ButtonVariant::Outline)
                    .icon(&icons::EXTERNAL)
                    .on_press(move |app: &mut AppState, tx: &mut Tx| open_url(app, tx, &url))
                    .build(&ui.kit)
                    .key(format!("{key}-manage")),
            )
        });
    col()
        .w_full()
        .gap(space::MD)
        .child(head)
        .child(headline)
        .children(account)
        .children(meters)
        .children(manage)
        .role("group")
        .label(provider.name.clone())
        .key(key)
}

/// One limit window: its name, the bar, and when it starts again. The bar
/// carries its value as words, so it does not rest on the fill alone.
fn meter(ui: &Ui, key: &str, agent: &str, item: &Meter, now: i64) -> El {
    let theme = &ui.theme;
    let percent = i64::from(item.percent_used);
    let bar = Progress::new(Some(f32::from(item.percent_used) / PERCENT))
        .label(item.label.clone())
        .show_value()
        .value_text(copy::percent_used(percent))
        .height(size::METER);
    let bar = match item.severity {
        Severity::Critical => bar.color(theme.status.error.into()),
        Severity::Warning => bar.color(theme.status.warning.into()),
        Severity::Normal | Severity::Unknown => bar,
    };
    let reset = item.resets_at.map(|at| reset_text(at, now));
    let under = [item.detail.clone(), reset]
        .into_iter()
        .flatten()
        .map(|line| label(&line, typography::CAPTION, theme.text.faint).wrap());
    col()
        .w_full()
        .gap(space::XS)
        .child(
            bar.build(&ui.kit)
                .label(copy::meter_label(agent, &item.label))
                .key(key),
        )
        .children(under)
}

/// Percent to the 0-to-1 range a bar takes.
const PERCENT: f32 = 100.0;
