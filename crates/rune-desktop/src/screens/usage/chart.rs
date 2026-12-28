//! What each day cost, as one bar per day.

use archductor_core::usage_summary::{UsageRow, UsageSummary};
use rune::{El, col, row};

use crate::screens::host_setup::Card;
use crate::strings::usage as copy;
use crate::theme::{size, space, typography};
use crate::ui::{Ui, label};

/// Nothing when no day has a cost: the tables say that there is no price.
pub fn card(ui: &Ui, summary: &UsageSummary) -> Option<El> {
    let theme = &ui.theme;
    let most = summary.rows.iter().max_by_key(|day| cost(day))?;
    let highest = cost(most);
    if highest == 0 {
        return None;
    }
    let bars = row()
        .w_full()
        .h(size::USAGE_CHART)
        .gap(space::HAIR)
        .children(
            summary
                .rows
                .iter()
                .enumerate()
                .map(|(index, day)| bar(ui, day, highest).key(format!("usage-day-{index}"))),
        )
        .role("list")
        .label(copy::BY_DAY)
        .key("usage-days");
    let date = |day: Option<&UsageRow>| {
        let name = day.and_then(|day| day.name.as_deref()).unwrap_or_default();
        label(name, typography::CAPTION, theme.text.faint)
    };
    let ends = row()
        .w_full()
        .child(date(summary.rows.first()))
        .child(row().grow(1.0))
        .child(date(summary.rows.last()));
    let line = row()
        .w_full()
        .h(size::BORDER)
        .fill(theme.border.hairline.into());
    let detail = copy::most(&copy::cost(&most.sum), most.name.as_deref().unwrap_or_default());
    Some(
        Card::new("usage-by-day", copy::BY_DAY)
            .detail(&detail)
            .children([col().w_full().child(bars).child(line), ends])
            .build(ui),
    )
}

fn cost(day: &UsageRow) -> i64 {
    day.sum.estimated_cost_micros.unwrap_or(0)
}

/// One day: a place as tall as the chart, so that a low bar is easy to point
/// at too. A day whose tokens have no price keeps a mark, but no height.
fn bar(ui: &Ui, day: &UsageRow, highest: i64) -> El {
    let theme = &ui.theme;
    let used = day.sum.tokens.total() > 0;
    let (height, color) = match cost(day) {
        0 => (space::HAIR, theme.text.faint),
        cost => (
            (size::USAGE_CHART * share(cost, highest)).max(space::HAIR),
            theme.accent.fill,
        ),
    };
    let name = day.name.as_deref().unwrap_or_default();
    col()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .h_full()
        .items_center()
        .justify_end()
        .children(used.then(|| {
            row()
                .w_full()
                .max_w(size::USAGE_BAR)
                .h(height)
                .radius(space::HAIR)
                .fill(color.into())
        }))
        .help(copy::day(name, &copy::cost(&day.sum), day.sum.tokens.total()))
        .role("listitem")
        .label(copy::row(name, None, &day.sum))
}

/// From 0 to 1, in thousandths: plenty for a chart this tall.
fn share(cost: i64, highest: i64) -> f32 {
    let thousandths = i128::from(cost) * 1_000 / i128::from(highest.max(1));
    f32::from(u16::try_from(thousandths.clamp(0, 1_000)).unwrap_or(0)) / 1_000.0
}
