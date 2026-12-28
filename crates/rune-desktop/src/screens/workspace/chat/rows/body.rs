//! What an open card shows under its line.

use archductor_core::provider_projection::BACKGROUND_AGENT_LAUNCH_BODY;
use rune::{El, ScrollSpec, col, el, icon, row};
use rune_kit::{AnsiLog, AnsiLogView};

use super::super::keys;
use super::{Ctx, prose, with_copy};
use crate::domain::chat::{Row, RowKind, RowStatus};
use crate::domain::chat::card::todo::{State, Todo};
use crate::domain::chat::card::{self as facts, Body};
use crate::domain::chat::timeline::is_running;
use crate::domain::patch::Patch;
use crate::strings::{chat_cards as copy, copied};
use crate::theme::{Theme, radius, size, space, typography};
use crate::ui::{self, copy_button, icons};

/// The body of `this`, or `None` when it has none.
pub fn view(ctx: Ctx<'_>, this: &Row) -> Option<El> {
    // Its agent died with it, so nothing ever marked it as ended or replaced
    // what it said while it worked.
    if this.status == RowStatus::Running
        && this.body == BACKGROUND_AGENT_LAUNCH_BODY
        && !is_running(this, ctx.chat.session.as_ref())
    {
        let ended = copy::SUBAGENT_CUT_OFF;
        return Some(ui::label(ended, typography::SMALL, ctx.theme.text.label).wrap());
    }
    match facts::body(this) {
        Body::None => None,
        Body::Output(output) => Some(terminal(ctx, &this.id, &output)),
        Body::Text(text) => Some(plain(ctx, this, &text)),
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
fn terminal(ctx: Ctx<'_>, id: &str, output: &str) -> El {
    let log = AnsiLog::parse(output);
    let view = AnsiLogView::new(&log)
        .style(typography::TERMINAL.into())
        .palette(ui::ansi::palette(ctx.theme))
        .pad_x(space::MD)
        .pad_y(space::MD)
        .max_height(size::CHAT_CARD_BODY_MAX)
        .scroll_bar()
        .label(copy::OUTPUT_LABEL)
        .build(ctx.kit);
    // Without the colour codes, as it reads.
    let key = keys::copy(id, "output");
    let text = log.plain_text();
    let button = copy_button(ctx.copied.is(&key), ctx.kit, &key, copied::COPY_OUTPUT, text);
    with_copy(ctx.theme, view, button)
}

/// Text as it came: kept in a box of its own that scrolls when it is long.
fn plain(ctx: Ctx<'_>, this: &Row, text: &str) -> El {
    let theme = ctx.theme;
    let text = text.trim_end();
    let view = col()
        .w_full()
        .max_h(size::CHAT_CARD_BODY_MAX)
        .scroll(ScrollSpec { stick_bottom: false })
        .pl(space::MD)
        // The text wraps, so it keeps clear of the copy button.
        .pr(space::MD + size::ICON_BUTTON)
        .py(space::MD)
        .radius(radius::MD)
        .fill(theme.surface.code.into())
        .role("group")
        .label(copy::RESULT_LABEL)
        .child(
            ui::label(text, typography::CODE_SMALL, theme.text.label)
                .wrap()
                .selectable(true),
        );
    let key = keys::copy(&this.id, "result");
    let (label, text) = if this.kind == RowKind::Error {
        // What failed is in the title, and why in the body.
        (copied::COPY_ERROR, format!("{}\n{text}", this.title))
    } else {
        (copied::COPY_RESULT, text.to_owned())
    };
    let button = copy_button(ctx.copied.is(&key), ctx.kit, &key, label, text);
    with_copy(theme, view, button)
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
