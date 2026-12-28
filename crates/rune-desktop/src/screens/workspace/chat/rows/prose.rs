//! Markdown, for what people and agents write.
//!
//! One place sets how chat markdown reads: a single newline breaks the
//! line, raw HTML shows as the text it is, task boxes cannot be ticked, and
//! an image is named and never fetched. Every link goes to `links::follow`.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::rc::Rc;
use std::sync::Arc;

use rune::{El, Tx, col};
use rune_kit::{Kit, Markdown, MarkdownStyle, MissingImage, TextLink};

use super::super::{keys, links};
use super::{Ctx, with_copy};
use crate::domain::chat::card::marker;
use crate::domain::chat::table::{self, Place};
use crate::state::AppState;
use crate::strings::copied as copy;
use crate::theme::{Theme, size, space, typography};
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
        .link_help({
            let known = Arc::clone(ctx.pull_requests);
            move |href| links::help(href, &known)
        })
        .link_pill({
            let (known, theme) = (Arc::clone(ctx.pull_requests), *theme);
            move |href| links::pill(&theme, href, &known).map(|style| (style, None))
        })
        .link_pill_key((ctx.pull_requests, theme.mode))
        .on_link_tx(move |app: &mut AppState, href: &str, tx: &mut Tx| {
            links::follow(app, tx, thread_id, href);
        })
        .key(keys::prose(id));
    let copying = Copying {
        id: id.to_owned(),
        theme: *theme,
        kit: Rc::clone(ctx.kit),
        copied: ctx.copied.under(&keys::copy(id, "")).map(str::to_owned),
    };
    document = copying.attach(document, source);
    if voice == Voice::Message {
        document = document.text_links(FILE_MARKERS, file_links);
    }
    // The kit makes each document its own selection. A chat is one text:
    // a drag from one row into the next selects across both, so the
    // document joins the list's selection instead.
    document.render(&style).selection_group(false)
}

/// The copy buttons of one document: what its frames need to draw them.
#[derive(Clone)]
struct Copying {
    id: String,
    theme: Theme,
    kit: Rc<Kit>,
    /// The key of the one showing its check mark.
    copied: Option<String>,
}

impl Copying {
    /// Put a copy button on every code block, diff and table of `source`.
    fn attach(self, document: Markdown, source: &str) -> Markdown {
        let fenced = source.contains("```") || source.contains("~~~") || source.contains("    ");
        let tables = source.contains('|');
        // Most messages have neither, and pay nothing.
        let document = if fenced {
            let look = self.look();
            let (code, diff) = (self.clone(), self.clone());
            document
                .code_frame(move |card, frame| {
                    if frame.open {
                        return card;
                    }
                    let what = format!("code-{}", frame.index);
                    code.over(card, &what, copy::COPY_CODE, frame.source.to_owned())
                })
                .code_frame_key(look)
                .diff_frame(move |card, frame| {
                    if frame.open {
                        return card;
                    }
                    let what = format!("diff-{}", frame.index);
                    diff.over(card, &what, copy::COPY_CHANGES, frame.source.to_owned())
                })
        } else {
            document
        };
        if !tables {
            return document;
        }
        let look = self.look();
        let source: Rc<str> = source.into();
        document
            .table_frame(move |card, frame| {
                let block = frame.key.strip_prefix('b').and_then(|n| n.parse().ok());
                let Some(block) = block.filter(|_| !frame.open) else {
                    return card;
                };
                let place = Place {
                    block,
                    within: frame.sub_index,
                    columns: frame.column_count,
                    rows: frame.row_count,
                };
                // The frame does not say how the table was written, and
                // looking for it means reading the message again.
                let Some(text) = table::source(&source, place) else {
                    return card;
                };
                let button = self.button(&format!("table-{block}-{}", frame.sub_index), copy::COPY_TABLE, text);
                // Under it: a table is as narrow as its words, and over it
                // the button would hide the last heading.
                col().w_full().items_start().gap(space::XS).child(card).child(button)
            })
            .table_frame_key(look)
    }

    /// `card` with a button that copies `text` over its corner.
    fn over(&self, card: El, what: &str, label: &str, text: String) -> El {
        with_copy(&self.theme, card, self.button(what, label, text))
    }

    fn button(&self, what: &str, label: &str, text: String) -> El {
        let key = keys::copy(&self.id, what);
        let copied = self.copied.as_deref() == Some(key.as_str());
        ui::copy_button(copied, &self.kit, &key, label, text)
    }

    /// Everything the buttons are drawn from, for the kit to tell when a
    /// block it has drawn has to be drawn again.
    fn look(&self) -> u64 {
        let mut hasher = DefaultHasher::new();
        self.id.hash(&mut hasher);
        self.copied.hash(&mut hasher);
        self.kit.text_size(size::ICON).to_bits().hash(&mut hasher);
        for color in [
            self.theme.surface.raised,
            self.theme.text.label,
            self.theme.status.success,
            self.theme.accent.fill,
        ] {
            (color.r, color.g, color.b, color.a.to_bits()).hash(&mut hasher);
        }
        hasher.finish()
    }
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
