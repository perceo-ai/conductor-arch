//! Markdown, for what people and agents write.
//!
//! One place sets how chat markdown reads: a single newline breaks the
//! line, raw HTML shows as the text it is, task boxes cannot be ticked, and
//! an image is named and never fetched. Every link goes to `links::follow`.

use rune::{El, Tx};
use rune_kit::{Markdown, MarkdownStyle, MissingImage, TextLink};

use super::super::{keys, links};
use super::Ctx;
use crate::domain::chat::card::marker;
use crate::state::AppState;
use crate::theme::typography;
use crate::ui;

/// Who is writing, which sets the size and the colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Voice {
    /// The reader's own message. File markers in it are links.
    Message,
    /// The agent's answer.
    Answer,
    /// A subagent's words or its report: smaller and quieter.
    Quiet,
}

/// `source` as markdown. `id` names the text for keys; it is a row id, or
/// a row id with a suffix where a row draws two texts.
pub fn markdown(ctx: Ctx<'_>, id: &str, source: &str, voice: Voice) -> El {
    let theme = ctx.theme;
    let (font, color) = match voice {
        Voice::Message => (typography::BODY, theme.text.heading),
        Voice::Answer => (typography::BODY, theme.text.body),
        Voice::Quiet => (typography::SMALL, theme.text.label),
    };
    let style = MarkdownStyle::from_kit(ctx.kit)
        .body_font(font.into())
        .text(color.into())
        .code_block_font(typography::CODE_SMALL.into())
        .syntax_theme(ui::syntax_theme_in(theme, ctx.kit))
        .diff(
            theme.diff.added.background.into(),
            theme.diff.removed.background.into(),
        )
        .diff_text(theme.diff.added.accent.into(), theme.diff.removed.accent.into())
        .diff_hunk(theme.diff.hunk_foreground.into());
    let thread_id = ctx.chat.thread_id;
    let mut document = Markdown::new(source)
        .hard_breaks(true)
        .html_as_text(true)
        .selectable(true)
        .scroll_wide(true)
        // A word longer than the line (a link, a path, a hash) breaks
        // inside itself instead of running past the edge of its row.
        .wrap_anywhere(true)
        .tasks_read_only()
        .missing_image(MissingImage::AltText)
        .link_help(links::help)
        .on_link_tx(move |app: &mut AppState, href: &str, tx: &mut Tx| {
            links::follow(app, tx, thread_id, href);
        })
        .key(keys::prose(id));
    if voice == Voice::Message {
        document = document.text_links(FILE_MARKERS, file_links);
    }
    // The kit makes each document its own selection. A chat is one text:
    // a drag from one row into the next selects across both, so the
    // document joins the list's selection instead.
    document.render(&style).selection_group(false)
}

/// Names the marker scanner to the markdown cache. It changes only if the
/// scanner does.
const FILE_MARKERS: u8 = 1;

/// The file markers in one run of text, each a link drawn as the bare file
/// name. Code is never passed here, so a marker in code stays as typed.
fn file_links(run: &str) -> Vec<TextLink> {
    marker::find(run)
        .into_iter()
        .map(|found| TextLink::new(found.range, links::file_href(&found.name)).text(found.name))
        .collect()
}
