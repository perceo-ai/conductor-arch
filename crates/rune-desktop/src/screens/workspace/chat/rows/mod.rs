//! How one row is drawn.
//!
//! - `prose`: markdown, for what people and agents write.
//! - `card`: an event's one line, and what it opens to.
//! - `body`: an open card's output, text, diff, report or to-do list.
//! - `nested`: a subagent's rows inside the card that started it.
//! - `pictures`: the images a row carries.
//! - `watch`: an Archductor watch digest.
//! - `transcript`: what copying across rows puts on the clipboard.
//!
//! What a card says is worked out in `domain::chat::card`; nothing here
//! reads a title or a body for meaning.

mod body;
mod card;
mod nested;
pub(super) mod pictures;
mod prose;
pub mod transcript;
mod watch;

use std::borrow::Cow;
use std::rc::Rc;
use std::sync::Arc;

use rune::{El, col, row};
use rune_kit::Kit;

use super::keys;
use super::state::Chat;
use crate::domain::chat::card::{self as facts, Card};
use crate::domain::chat::timeline::{Spacing, is_running, spacing};
use crate::domain::chat::tunables::ROW_LABEL_CHARS;
use crate::domain::pull_request::PullRequestLinks;
use crate::domain::chat::{Row, RowKind, RowOrigin, RowShape, text};
use crate::strings::chat as copy;
use crate::strings::chat_cards as card_copy;
use crate::theme::{Motion, Theme, radius, size, space, typography};
use crate::ui::{self, Copied};

/// What every row view reads.
#[derive(Clone, Copy)]
pub struct Ctx<'a> {
    pub theme: &'a Theme,
    pub kit: &'a Rc<Kit>,
    pub chat: &'a Chat,
    /// The copy button that is showing its check mark.
    pub copied: &'a Copied,
    /// The pull requests a link can lead to.
    pub pull_requests: &'a Arc<PullRequestLinks>,
    /// The chat has tabs, so a subagent's work can open in one of them.
    pub tabs: bool,
}

/// All of a subagent's work, as its own tab shows it: what it did and said,
/// its report, and whether it is still at it.
#[must_use]
pub fn subagent(ctx: Ctx<'_>, this: &Row) -> El {
    let working = is_running(this, ctx.chat.session.as_ref()).then(|| {
        ui::working_spinner_sized(ctx.theme, ctx.kit, ctx.kit.text_size(size::ICON_SM))
            .role("status")
            .label(copy::RUNNING)
            .key(keys::card_working(&this.id))
    });
    col()
        .w_full()
        .gap(space::XL)
        .child(nested::list(ctx, this))
        .children(body::view(ctx, this))
        .children(working)
}

/// The row at its place in the list: the room above it, and a name a
/// screen reader says before the row's own text.
#[must_use]
pub fn view(ctx: Ctx<'_>, this: &Row, previous: Option<&Row>) -> El {
    let shape = this.kind.shape().unwrap_or(RowShape::Event);
    let above = previous.and_then(|row| row.kind.shape());
    let gap = match spacing(above, shape) {
        Spacing::None => 0.0,
        Spacing::Prose => space::XL,
        Spacing::EventRun => space::LG,
        Spacing::EventStack => space::HAIR,
        Spacing::ThoughtAfterEvent => space::MD,
    };
    article(this).pt(gap).child(content(ctx, this))
}

/// The wrapper every row has, top-level or nested: its name.
pub(super) fn article(this: &Row) -> El {
    col().w_full().role("article").label(label(this))
}

fn label(this: &Row) -> String {
    if this.kind.shape() == Some(RowShape::Event) && !says_prose(this) {
        let card = Card::of(this);
        return card_copy::event_label(card.verb, &card.target);
    }
    let preview = text::preview(&this.body, ROW_LABEL_CHARS);
    let preview = if preview.is_empty() { &this.title } else { &preview };
    let label = copy::row_label(this.kind, preview);
    if this.unread { copy::unread_label(&label) } else { label }
}

/// What a subagent said: an event by class, prose by nature.
fn says_prose(this: &Row) -> bool {
    this.kind == RowKind::NestedTranscript && this.children.is_empty()
}

/// The markdown a row is drawn from, for the rows that are.
#[must_use]
pub fn source(this: &Row) -> Option<Cow<'_, str>> {
    match this.kind.shape() {
        Some(RowShape::UserMessage | RowShape::AssistantMessage) => Some(Cow::Borrowed(&this.body)),
        Some(RowShape::Event) if says_prose(this) => Some(Cow::Owned(facts::subagent::report(&this.body))),
        _ => None,
    }
}

/// `block` with its copy button laid over the top right corner, on a ground
/// of its own so that what runs under it does not show through.
pub(super) fn with_copy(theme: &Theme, block: El, button: El) -> El {
    let button = button
        .radius(radius::SM)
        .fill(theme.surface.raised.into())
        .pin(None, Some(space::XS), Some(space::XS), None);
    col().w_full().child(block).child(button)
}

/// The row itself, with no room above it. A subagent's rows are drawn by
/// this too.
pub(super) fn content(ctx: Ctx<'_>, this: &Row) -> El {
    match this.kind.shape() {
        Some(RowShape::UserMessage) => user(ctx, this),
        Some(RowShape::AssistantMessage) => {
            prose::markdown(ctx, &this.id, &this.body, prose::Voice::Answer)
                .max_w(size::CHAT_MEASURE)
        }
        Some(RowShape::Reasoning) => reasoning(ctx.theme, this),
        Some(RowShape::Event) if says_prose(this) => {
            prose::markdown(ctx, &this.id, &facts::subagent::report(&this.body), prose::Voice::Quiet)
                .max_w(size::CHAT_MEASURE_QUIET)
        }
        Some(RowShape::Event) | None => card::view(ctx, this),
    }
}

/// A thought: plain text beside a rule, never markdown and never closed.
fn reasoning(theme: &Theme, this: &Row) -> El {
    let thought = facts::thought(&this.body);
    let thought = if thought.is_empty() { copy::EMPTY_MESSAGE } else { &thought };
    col()
        .w_full()
        .max_w(size::CHAT_MEASURE_QUIET)
        .pl(space::LG)
        .border_sides([0.0, 0.0, 0.0, size::QUOTE_RULE], theme.border.strong.into())
        .child(
            ui::label(thought, typography::SMALL, theme.text.label)
                .wrap()
                .selectable(true),
        )
}

fn user(ctx: Ctx<'_>, this: &Row) -> El {
    if let Some(digest) = facts::watch::parse(&this.body) {
        return watch::view(ctx.theme, &digest);
    }
    let theme = ctx.theme;
    let said = if this.body.is_empty() {
        ui::label(copy::EMPTY_MESSAGE, typography::BODY, theme.text.label)
    } else {
        prose::markdown(ctx, &this.id, &this.body, prose::Voice::Message)
    };
    // The bubble is as wide as what it says, up to its measure, and never
    // wider than the chat. It sits in a row so that its width is settled
    // before its height is: text that wraps is then measured at the width
    // it is drawn at, and the bubble is as tall as every line of it.
    let bubble = col()
        .shrink()
        .min_w(0.0)
        .max_w(size::CHAT_BUBBLE)
        .px(space::LG)
        .py(space::MD)
        .radius(radius::LG)
        .fill(theme.surface.raised.into())
        .border(size::BORDER, theme.border.hairline.into())
        .child(said)
        .key(keys::bubble(&this.id));
    let bubble = if this.unread {
        bubble.opacity(Motion::UNREAD_OPACITY).help(copy::UNREAD)
    } else {
        bubble
    };
    let mut message = col()
        .w_full()
        .items_end()
        .gap(space::XS)
        .child(row().w_full().justify_end().child(bubble));
    if let Some(strip) = pictures::strip(ctx, this) {
        message = message.child(strip);
    }
    if this.origin == RowOrigin::Local {
        message = message.child(ui::label(copy::SENDING, typography::CAPTION, theme.text.faint));
    }
    message
}
