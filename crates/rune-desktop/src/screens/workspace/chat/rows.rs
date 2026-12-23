//! How one row is drawn.
//!
//! STAND-IN: plain text for each of the four shapes, enough for the list,
//! scrolling and the rail to be built and measured against. WP-10 owns the
//! real rows (markdown, cards, actions) and replaces `content` below; the
//! spacing and the accessible wrapper in `view` stay.

use rune::{El, col, el, row};

use crate::domain::chat::timeline::{Spacing, is_running, spacing};
use crate::domain::chat::tunables::ROW_LABEL_CHARS;
use crate::domain::chat::{Row, RowOrigin, RowShape, RowStatus, SessionFacts, text};
use crate::strings::chat as copy;
use crate::theme::{Theme, radius, size, space, typography};
use crate::ui;

/// The row at its place in the list: the room above it, and a name a
/// screen reader says before the row's own text.
#[must_use]
pub fn view(theme: &Theme, this: &Row, previous: Option<&Row>, session: Option<&SessionFacts>) -> El {
    let shape = this.kind.shape().unwrap_or(RowShape::Event);
    let above = previous.and_then(|row| row.kind.shape());
    let gap = match spacing(above, shape) {
        Spacing::None => 0.0,
        Spacing::Prose => space::XL,
        Spacing::EventRun => space::LG,
        Spacing::EventStack => space::HAIR,
        Spacing::ThoughtAfterEvent => space::MD,
    };
    let preview = text::preview(&this.body, ROW_LABEL_CHARS);
    let preview = if preview.is_empty() { &this.title } else { &preview };
    col()
        .w_full()
        .pt(gap)
        .role("article")
        .label(copy::row_label(this.kind, preview))
        .child(content(theme, this, shape, session))
}

// replace with WP-10 rows
fn content(theme: &Theme, this: &Row, shape: RowShape, session: Option<&SessionFacts>) -> El {
    match shape {
        RowShape::UserMessage => user(theme, this),
        RowShape::AssistantMessage => prose(&this.body, typography::BODY, theme.text.body)
            .max_w(size::CHAT_MEASURE),
        RowShape::Reasoning => el()
            .pl(space::LG)
            .border_sides([0.0, 0.0, 0.0, size::QUOTE_RULE], theme.border.strong.into())
            .child(prose(&this.body, typography::SMALL, theme.text.label))
            .max_w(size::CHAT_MEASURE_QUIET),
        RowShape::Event => event(theme, this, session),
    }
}

fn prose(body: &str, style: crate::theme::TextStyle, color: crate::theme::Rgba) -> El {
    let body = if body.is_empty() { copy::EMPTY_MESSAGE } else { body };
    ui::label(body, style, color).wrap().selectable(true)
}

fn user(theme: &Theme, this: &Row) -> El {
    // A watch update the background service posted into an Archductor's
    // chat is a card, not something the reader said (WP-23).
    if let Some(card) = crate::screens::archductor::watch_card::view(theme, &this.body) {
        return card;
    }
    let bubble = el()
        .max_w(size::CHAT_BUBBLE)
        .px(space::LG)
        .py(space::MD)
        .radius(radius::LG)
        .fill(theme.surface.raised.into())
        .child(prose(&this.body, typography::BODY, theme.text.heading));
    let mut message = col().w_full().items_end().gap(space::XS).child(bubble);
    if this.origin == RowOrigin::Local {
        message = message.child(ui::label(copy::SENDING, typography::CAPTION, theme.text.faint));
    }
    message
}

fn event(theme: &Theme, this: &Row, session: Option<&SessionFacts>) -> El {
    let target = if this.title.is_empty() { &this.body } else { &this.title };
    let target = text::preview(target, ROW_LABEL_CHARS);
    let mut line = row()
        .w_full()
        .h(size::CHAT_EVENT_ROW)
        .items_center()
        .gap(space::MD)
        .child(ui::label(copy::verb(this.kind), typography::SMALL_STRONG, theme.text.label))
        .child(
            ui::label(&target, typography::CODE_SMALL, theme.text.faint)
                .truncate()
                .grow(1.0),
        );
    if is_running(this, session) {
        line = line.child(ui::label(copy::RUNNING, typography::CAPTION, theme.text.faint));
    } else if this.status == RowStatus::Failed {
        line = line.child(ui::label(copy::FAILED, typography::CAPTION, theme.status.error));
    }
    line
}
