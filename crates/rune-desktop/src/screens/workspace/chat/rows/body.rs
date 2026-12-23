//! What an open card shows under its line.

use rune::{El, ScrollSpec, col, el, icon, row};
use rune_kit::{AnsiLog, AnsiLogView};

use super::super::keys;
use super::{Ctx, prose};
use crate::domain::chat::Row;
use crate::domain::chat::card::todo::{State, Todo};
use crate::domain::chat::card::{self as facts, Body};
use crate::domain::patch::Patch;
use crate::strings::chat_cards as copy;
use crate::theme::{Theme, radius, size, space, typography};
use crate::ui::{self, icons};

/// The body of `this`, or `None` when it has none.
pub fn view(ctx: Ctx<'_>, this: &Row) -> Option<El> {
    match facts::body(this) {
        Body::None => None,
        Body::Output(output) => Some(terminal(ctx, &output)),
        Body::Text(text) => Some(plain(ctx.theme, &text)),
        Body::Diff(diff) => Some(patch(ctx, &this.id, &diff)),
        Body::Report(report) => Some(
            prose::markdown(ctx, &keys::card_body(&this.id), &report, prose::Voice::Quiet)
                .max_w(size::CHAT_MEASURE_QUIET)
                .role("group")
                .label(copy::REPORT_LABEL),
        ),
        Body::Todos(todos) => Some(checklist(ctx.theme, &todos)),
    }
}

/// A command's output, with its colours.
fn terminal(ctx: Ctx<'_>, output: &str) -> El {
    AnsiLogView::new(&AnsiLog::parse(output))
        .style(typography::TERMINAL.into())
        .palette(ui::ansi::palette(ctx.theme))
        .pad_x(space::MD)
        .pad_y(space::MD)
        .max_height(size::CHAT_CARD_BODY_MAX)
        .scroll_bar()
        .label(copy::OUTPUT_LABEL)
        .build(ctx.kit)
}

/// Text as it came: kept in a box of its own that scrolls when it is long.
fn plain(theme: &Theme, text: &str) -> El {
    col()
        .w_full()
        .max_h(size::CHAT_CARD_BODY_MAX)
        .scroll(ScrollSpec { stick_bottom: false })
        .px(space::MD)
        .py(space::MD)
        .radius(radius::MD)
        .fill(theme.surface.code.into())
        .role("group")
        .label(copy::RESULT_LABEL)
        .child(
            ui::label(text.trim_end(), typography::CODE_SMALL, theme.text.label)
                .wrap()
                .selectable(true),
        )
}

/// A diff, as a fenced block: added and removed lines keep their `+` and
/// `-` as text, so the signs are read aloud and copied, and the colour
/// only repeats them.
fn patch(ctx: Ctx<'_>, id: &str, diff: &str) -> El {
    if Patch::parse(diff).is_empty() {
        return ui::label(copy::NO_CHANGES, typography::SMALL, ctx.theme.text.label);
    }
    let fence = "`".repeat(facts::fence_length(diff));
    let source = format!("{fence}diff\n{}\n{fence}", diff.trim_end());
    prose::markdown(ctx, &keys::card_body(id), &source, prose::Voice::Quiet)
}

fn checklist(theme: &Theme, todos: &[Todo]) -> El {
    let mut list = col()
        .w_full()
        .gap(space::XS)
        .role("list")
        .label(copy::TODO_LIST_LABEL);
    for todo in todos {
        let (glyph, mark, words) = match todo.state {
            State::Done => (&icons::CIRCLE_CHECK, theme.status.success, theme.text.faint),
            State::Active => (&icons::CIRCLE_DOT, theme.tint.info.foreground, theme.text.heading),
            State::Open => (&icons::CIRCLE_DASHED, theme.text.faint, theme.text.label),
        };
        list = list.child(
            row()
                .w_full()
                .gap(space::MD)
                .role("listitem")
                .label(copy::todo_item(todo.state, &todo.text))
                .child(
                    el().pt(space::HAIR)
                        .child(icon(glyph, size::ICON_SM).color(mark.into()))
                        .a11y_hidden(),
                )
                .child(
                    ui::label(&todo.text, typography::SMALL, words)
                        .wrap()
                        .selectable(true)
                        .copy_prefix(copy::todo_copy_mark(todo.state))
                        .grow(1.0)
                        .min_w(0.0),
                ),
        );
    }
    list
}
