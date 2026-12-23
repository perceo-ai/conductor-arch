//! An event: one line saying what was done to what, and how it went. A
//! card with more to show opens to it.

use rune::{Cycle, El, col, el, icon, row};

use super::super::cards::Msg;
use super::super::keys;
use super::{Ctx, body, nested, pictures};
use crate::domain::chat::card::{self as facts, Card, Glyph, subagent};
use crate::domain::chat::timeline::is_running;
use crate::domain::chat::{Row, RowStatus};
use crate::state::AppState;
use crate::strings::chat as copy;
use crate::strings::chat_cards as card_copy;
use crate::theme::{Motion, Rgba, Theme, radius, size, space, typography};
use crate::ui::{self, icons};

/// How a card stands, in the one vocabulary every surface uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Standing {
    Running,
    Failed,
    Settled,
}

impl Standing {
    fn of(ctx: Ctx<'_>, this: &Row) -> Self {
        if is_running(this, ctx.chat.session.as_ref()) {
            Self::Running
        } else if this.status == RowStatus::Failed {
            Self::Failed
        } else {
            Self::Settled
        }
    }

    /// The word for it. A settled card needs none.
    const fn word(self) -> Option<&'static str> {
        match self {
            Self::Running => Some(copy::RUNNING),
            Self::Failed => Some(copy::FAILED),
            Self::Settled => None,
        }
    }

    const fn color(self, theme: &Theme) -> Rgba {
        match self {
            Self::Running => theme.tint.info.foreground,
            Self::Failed => theme.status.error,
            Self::Settled => theme.text.label,
        }
    }
}

pub fn view(ctx: Ctx<'_>, this: &Row) -> El {
    let card = Card::of(this);
    let standing = Standing::of(ctx, this);
    let title = card_copy::card_title(card.verb, &card.target);
    let opens = facts::opens(this);
    let open = opens && ctx.chat.cards.is_open(this, &card);

    let mut view = col().w_full().child(header(ctx, this, &card, standing, &title, open));
    if let Some(strip) = pictures::strip(ctx, this, &title) {
        view = view.child(el().pl(size::CHAT_CARD_INDENT).pt(space::XS).child(strip));
    }
    if open {
        let mut inside = col()
            .key(keys::card_body(&this.id))
            .w_full()
            .pl(size::CHAT_CARD_INDENT)
            .pt(space::XS)
            .pb(space::SM)
            .gap(space::MD);
        if !this.children.is_empty() {
            inside = inside.child(nested::view(ctx, this));
        }
        if let Some(body) = body::view(ctx, this) {
            inside = inside.child(body);
        }
        view = view.child(inside);
    }
    view
}

fn header(
    ctx: Ctx<'_>,
    this: &Row,
    card: &Card,
    standing: Standing,
    title: &str,
    open: bool,
) -> El {
    let theme = ctx.theme;
    let opens = facts::opens(this);
    let mut line = row()
        .w_full()
        .min_h(size::CHAT_EVENT_ROW)
        .items_center()
        .gap(space::MD)
        .child(name(ctx, this, card, standing, title, opens.then_some(open)));
    if let Some(word) = standing.word() {
        line = line.child(status(theme, standing, word));
    }
    if card.delegation {
        let count = card_copy::action_count(subagent::action_count(this));
        line = line.child(ui::label(&count, typography::CAPTION, theme.text.faint));
    }
    if let Some((done, total)) = card.progress {
        let progress = card_copy::todo_progress(done, total);
        line = line.child(ui::label(&progress, typography::CAPTION, theme.text.faint));
    }
    line
}

/// The glyph, verb and target. When the card opens this is the button that
/// opens it, named by the card's title; `open` is `None` for a card with
/// nothing more to show.
fn name(
    ctx: Ctx<'_>,
    this: &Row,
    card: &Card,
    standing: Standing,
    title: &str,
    open: Option<bool>,
) -> El {
    let theme = ctx.theme;
    let lead = match open {
        Some(true) => icon(&icons::CHEVRON_DOWN, size::ICON_SM).color(theme.text.faint.into()),
        Some(false) => icon(&icons::CHEVRON_RIGHT, size::ICON_SM).color(theme.text.faint.into()),
        None => el()
            .w(size::ICON_SM)
            .h(size::ICON_SM)
            .center()
            .child(
                el().w(size::CHAT_CARD_DOT)
                    .h(size::CHAT_CARD_DOT)
                    .radius(radius::PILL)
                    .fill(theme.text.faint.into()),
            ),
    };
    let mut words = row()
        .grow(1.0)
        .min_w(0.0)
        .h(size::CHAT_EVENT_ROW)
        .items_center()
        .gap(space::SM)
        .child(lead.a11y_hidden())
        .child(
            icon(glyph(card.glyph), size::ICON_SM)
                .color(theme.text.label.into())
                .a11y_hidden(),
        )
        .child(ui::label(
            card_copy::verb(card.verb),
            typography::SMALL_STRONG,
            standing.color(theme),
        ));
    if !card.target.is_empty() {
        words = words.child(
            ui::label(&card.target, typography::CODE_SMALL, theme.text.faint)
                .truncate()
                .min_w(0.0),
        );
    }
    if let (true, Some(false), Some(latest)) = (
        card.delegation && standing == Standing::Running,
        open,
        subagent::latest_action(this),
    ) {
        let latest = Card::of(latest);
        let latest = card_copy::card_title(latest.verb, &latest.target);
        words = words.child(
            ui::label(&latest, typography::CAPTION, theme.text.faint)
                .truncate()
                .min_w(0.0),
        );
    }
    let Some(open) = open else {
        return words;
    };
    let thread_id = ctx.chat.thread_id;
    let id = this.id.clone();
    let hint = if open { card_copy::HIDE_DETAILS } else { card_copy::SHOW_DETAILS };
    words
        .key(keys::card_toggle(&this.id))
        .role("button")
        .label(title)
        .expanded(open)
        .help(hint)
        .focusable(true)
        .focus_ring(size::FOCUS_RING, 0.0, theme.accent.fill.into())
        .radius(radius::XS)
        .hover_fill(theme.overlay.hover_soft.into())
        .on_press(move |app: &mut AppState| {
            let msg = Msg::SetOpen { thread_id, row: id.clone(), open: !open };
            super::super::cards::update(app, msg);
        })
}

/// The standing in words, with a dot that breathes while the card runs.
/// The word is what says it; the dot and the colour only repeat it.
fn status(theme: &Theme, standing: Standing, word: &str) -> El {
    let color = standing.color(theme);
    let mut line = row().items_center().gap(space::XS).role("status").label(word);
    if standing == Standing::Running {
        let dot = el()
            .w(size::CHAT_CARD_DOT)
            .h(size::CHAT_CARD_DOT)
            .radius(radius::PILL)
            .fill(color.into());
        let dot = if theme.motion.loops {
            dot.cycle(Cycle {
                period: theme.motion.cycle,
                phase: 0.0,
                stops: crate::theme::motion::loader::WAVE,
                still: Motion::STILL_OPACITY,
                fps: Cycle::DISPLAY_RATE,
            })
        } else {
            dot.opacity(Motion::STILL_OPACITY)
        };
        line = line.child(dot.a11y_hidden());
    }
    line.child(ui::label(word, typography::CAPTION, color).a11y_hidden())
}

const fn glyph(glyph: Glyph) -> &'static rune::Icon {
    match glyph {
        Glyph::Terminal => &icons::TERMINAL,
        Glyph::File => &icons::FILE_TEXT,
        Glyph::Diff => &icons::GIT_COMPARE,
        Glyph::Tool => &icons::WRENCH,
        Glyph::Hook => &icons::ALERT,
        Glyph::Subagent => &icons::BOLT,
        Glyph::Delegation => &icons::USERS,
        Glyph::Error => &icons::ALERT_CIRCLE,
        Glyph::Todos => &icons::LIST_CHECKS,
    }
}
