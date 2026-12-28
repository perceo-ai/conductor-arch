//! An event: one line saying what was done to what, and how it went. A
//! card with more to show opens to it.
//!
//! A card that is still running says so in one place: its icon is the
//! working spinner until it finishes. There is no second mark beside it.

use rune::{El, col, el, icon, row};

use super::super::super::chat_tabs;
use super::super::cards::Msg;
use super::super::keys;
use super::{Ctx, body, nested, pictures};
use crate::domain::ChatId;
use crate::domain::chat::card::{self as facts, Card, Glyph, subagent};
use crate::domain::chat::timeline::is_running;
use crate::domain::chat::{Row, RowKind, RowStatus};
use crate::state::AppState;
use crate::strings::chat as copy;
use crate::strings::chat_cards as card_copy;
use crate::theme::{Rgba, Theme, radius, size, space, typography};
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
    if standing == Standing::Failed {
        line = line.child(failure(theme, this.exit_code));
    }
    if card.delegation {
        let count = card_copy::action_count(subagent::action_count(this));
        line = line.child(ui::label(&count, typography::CAPTION, theme.text.faint));
        if ctx.tabs {
            line = line.child(open_in_tab(ctx, this));
        }
    }
    if let Some((done, total)) = card.progress {
        let progress = card_copy::todo_progress(done, total);
        line = line.child(ui::label(&progress, typography::CAPTION, theme.text.faint));
    }
    line
}

/// Opens a subagent's work in a tab of its own.
fn open_in_tab(ctx: Ctx<'_>, this: &Row) -> El {
    let chat = ChatId(ctx.chat.thread_id);
    let row = this.id.clone();
    ui::icon_button(&icons::EXTERNAL_LINK, card_copy::OPEN_IN_TAB)
        .on_press(move |app: &mut AppState| {
            chat_tabs::update(app, chat_tabs::Msg::ShowSubagent { chat, row: row.clone() });
        })
        .build(ctx.kit)
        .key(keys::open_in_tab(&this.id))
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
        .child(mark(ctx, this, card, standing))
        .child(ui::label(
            card_copy::verb(card.verb),
            typography::SMALL_STRONG,
            standing.color(theme),
        ));
    if !card.target.is_empty() {
        let target = match this.kind {
            RowKind::File | RowKind::Diff => ui::path,
            _ => ui::line,
        };
        words = words.child(
            target(&card.target, typography::CODE_SMALL, theme.text.faint)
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
            ui::line(&latest, typography::CAPTION, theme.text.faint)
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
        .press_fill(theme.overlay.selected.into())
        .on_press(move |app: &mut AppState| {
            let msg = Msg::SetOpen { thread_id, row: id.clone(), open: !open };
            super::super::cards::update(app, msg);
        })
}

/// What the card leads with: the icon for its kind, or, while it runs, the
/// working spinner in the icon's place. Both are drawn at one size, the
/// icon size scaled with the UI font, so the words beside the mark stay put
/// when the call finishes, at any font size. Every kind of card is drawn
/// through here, so every kind that can run spins the same way. The
/// spinner is the one thing that shows a card running, and it says so to a
/// screen reader.
fn mark(ctx: Ctx<'_>, this: &Row, card: &Card, standing: Standing) -> El {
    let mark_size = ctx.kit.text_size(size::ICON_SM);
    if standing == Standing::Running {
        return ui::working_spinner_sized(ctx.theme, ctx.kit, mark_size)
            .role("status")
            .label(copy::RUNNING)
            .key(keys::card_working(&this.id));
    }
    icon(glyph(card.glyph), mark_size)
        .color(ctx.theme.text.label.into())
        .a11y_hidden()
        .key(keys::card_glyph(&this.id))
}

/// A failure, written out beside the card, with the exit code when there is
/// one. The words are what say it; the colour only repeats them.
fn failure(theme: &Theme, exit_code: Option<i32>) -> El {
    let shown = card_copy::failed(exit_code);
    row()
        .items_center()
        .role("status")
        .label(card_copy::failed_aloud(exit_code))
        .child(ui::label(&shown, typography::CAPTION, theme.status.error).a11y_hidden())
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
        Glyph::Retry => &icons::REFRESH,
        Glyph::Todos => &icons::LIST_CHECKS,
    }
}
