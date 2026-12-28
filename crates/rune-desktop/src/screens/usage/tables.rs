//! One table of the usage page: a row per agent, model, workspace or chat.

use archductor_core::usage_summary::{UsageGroup, UsageRow, UsageSum, UsageSummary};
use rune::{El, col, row};

use crate::domain::models;
use crate::screens::host_setup::Card;
use crate::state::AppState;
use crate::strings::usage as copy;
use crate::theme::{Rgba, TextStyle, size, space, typography};
use crate::ui::{Ui, label};

pub fn card(app: &AppState, ui: &Ui, summary: &UsageSummary) -> El {
    let (key, title) = match summary.by {
        UsageGroup::Day => ("usage-by-day", copy::BY_DAY),
        UsageGroup::Agent => ("usage-by-agent", copy::BY_AGENT),
        UsageGroup::Model => ("usage-by-model", copy::BY_MODEL),
        UsageGroup::Workspace => ("usage-by-workspace", copy::BY_WORKSPACE),
        UsageGroup::Chat => ("usage-by-chat", copy::BY_CHAT),
    };
    let lines = summary
        .rows
        .iter()
        .enumerate()
        .map(|(index, one)| line(app, ui, summary.by, one).key(format!("{key}-{index}")));
    let more = (summary.rows_left_out > 0).then(|| {
        label(
            &copy::left_out(summary.rows_left_out),
            typography::SMALL,
            ui.theme.text.label,
        )
        .wrap()
        .key(format!("{key}-more"))
    });
    Card::new(key, title)
        .children([
            headings(ui),
            col()
                .w_full()
                .gap(space::MD)
                .children(lines)
                .role("list")
                .label(title),
        ])
        .children(more)
        .build(ui)
}

fn cell(text: &str, width: f32, style: TextStyle, color: Rgba) -> El {
    row()
        .w(width)
        .justify_end()
        .child(label(text, style, color))
}

fn headings(ui: &Ui) -> El {
    let theme = &ui.theme;
    let heading =
        |text: &str, width: f32| cell(text, width, typography::CAPTION, theme.text.faint);
    row()
        .w_full()
        .gap(space::MD)
        .child(row().grow(1.0))
        .child(heading(copy::INPUT, size::USAGE_COUNT))
        .child(heading(copy::CACHE_READ, size::USAGE_COUNT))
        .child(heading(copy::CACHE_WRITE, size::USAGE_COUNT))
        .child(heading(copy::OUTPUT, size::USAGE_COUNT))
        .child(heading(copy::COST_SHORT, size::USAGE_COST))
}

fn line(app: &AppState, ui: &Ui, by: UsageGroup, one: &UsageRow) -> El {
    let theme = &ui.theme;
    let (name, under) = words(app, by, one);
    let UsageSum { tokens, .. } = &one.sum;
    let whole = one.sum.tokens_complete;
    let count = |text: String| {
        cell(
            &text,
            size::USAGE_COUNT,
            typography::SMALL,
            theme.text.body,
        )
    };
    row()
        .w_full()
        .items_center()
        .gap(space::MD)
        .child(
            col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .child(label(&name, typography::SMALL, theme.text.heading).truncate())
                .children(
                    under
                        .as_deref()
                        .map(|text| label(text, typography::CAPTION, theme.text.faint).truncate()),
                ),
        )
        .child(count(copy::marked(copy::tokens(tokens.input), whole)))
        .child(count(copy::marked(copy::tokens(tokens.cache_read), whole)))
        .child(count(copy::cache_write(&one.sum)))
        .child(count(copy::marked(copy::tokens(tokens.output), whole)))
        .child(cell(
            &copy::cost(&one.sum),
            size::USAGE_COST,
            typography::SMALL,
            theme.text.heading,
        ))
        .role("listitem")
        .label(copy::row(&name, under.as_deref(), &one.sum))
}

/// What a row is called, and the smaller line under it.
fn words(app: &AppState, by: UsageGroup, one: &UsageRow) -> (String, Option<String>) {
    let parent = one.parent.clone();
    match (by, one.name.as_deref()) {
        (UsageGroup::Agent, Some(agent)) => {
            (app.screens.host_setup.providers.display(agent), None)
        }
        (UsageGroup::Model, Some(model)) => (model_name(model), None),
        (UsageGroup::Workspace, Some(name)) if one.deleted => {
            (name.to_owned(), Some(copy::deleted(parent.as_deref())))
        }
        (UsageGroup::Chat, None) => (copy::DELETED_CHATS.to_owned(), None),
        (_, Some(name)) => (name.to_owned(), parent),
        (_, None) => (copy::NO_MODEL.to_owned(), None),
    }
}

/// A row by model does not say whose it is; the catalogue does.
fn model_name(model: &str) -> String {
    ["claude", "codex"]
        .into_iter()
        .flat_map(models::models)
        .find(|known| known.id == model)
        .map_or_else(|| models::readable(model), |known| known.label.clone())
}
