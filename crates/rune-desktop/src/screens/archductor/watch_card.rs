//! A watch update drawn as a card in the chat, in place of the raw message.

use rune::{El, Icon, col, icon, row};

use crate::domain::archductor_watch::{Change, Digest, Tone, parse};
use crate::strings::archductor as copy;
use crate::theme::{Rgba, Theme, radius, size, space, typography};
use crate::ui::{self, icons, label};

/// The card for `body`, or `None` when it is not a watch update.
#[must_use]
pub fn view(theme: &Theme, body: &str) -> Option<El> {
    let digest = parse(body)?;
    let (title, lines): (String, Vec<El>) = match &digest {
        Digest::Changes(changes) => (
            copy::watch_changes(changes.len()),
            changes.iter().map(|change| change_line(theme, change)).collect(),
        ),
        Digest::Watching(watching) => (
            copy::NOW_WATCHING.to_owned(),
            watching.iter().map(|line| plain_line(theme, line)).collect(),
        ),
        Digest::Nothing => (
            copy::NOW_WATCHING.to_owned(),
            vec![plain_line(theme, copy::WATCHING_NOTHING_NOW)],
        ),
        Digest::Text(text) => (copy::WATCH_UPDATE.to_owned(), vec![plain_line(theme, text)]),
    };
    let head = row()
        .items_center()
        .gap(space::MD)
        .child(icon(&icons::RADAR, size::ICON).color(theme.text.label.into()))
        .child(label(&title, typography::SMALL_STRONG, theme.text.heading));
    Some(
        col()
            .w_full()
            .max_w(size::CHAT_MEASURE)
            .gap(space::MD)
            .px(space::LG)
            .py(space::MD)
            .radius(radius::MD)
            .border(size::BORDER, theme.border.hairline.into())
            .fill(theme.surface.panel.into())
            .child(head)
            .children(lines),
    )
}

fn plain_line(theme: &Theme, text: &str) -> El {
    label(text, typography::SMALL, theme.text.body).wrap().w_full()
}

const fn mark(theme: &Theme, tone: Tone) -> (&'static Icon, Rgba) {
    match tone {
        Tone::Waiting => (&icons::ALERT, theme.status.warning),
        Tone::Trouble => (&icons::CIRCLE_X, theme.status.error),
        Tone::Finished => (&icons::CIRCLE_CHECK, theme.status.success),
        Tone::Other => (&icons::CIRCLE_DOT, theme.text.faint),
    }
}

/// `berlin · Fix the parser  is waiting for input`, with the tone's mark.
fn change_line(theme: &Theme, change: &Change) -> El {
    let (glyph, color) = mark(theme, change.tone);
    let chat = change
        .title
        .clone()
        .unwrap_or_else(|| copy::chat_number(change.thread_id));
    row()
        .w_full()
        .items_center()
        .gap(space::MD)
        .child(icon(glyph, size::ICON).color(color.into()).a11y_hidden())
        .child(label(&change.workspace, typography::SMALL_STRONG, theme.text.heading))
        .child(ui::line(&chat, typography::SMALL, theme.text.label).shrink())
        .child(
            // Why a worker failed may take more than a line.
            label(&change.what, typography::SMALL, theme.text.body)
                .wrap()
                .shrink()
                .min_w(0.0)
                .grow(1.0),
        )
}
