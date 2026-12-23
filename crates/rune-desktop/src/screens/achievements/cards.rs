//! The achievements view: the "show locked" switch, cards by category, and
//! the note about secrets still out of sight.

use rune::{El, col, icon, row};
use rune_kit::{Collapsible, Progress};

use super::model::{Board, Card, Group, Rank, Rung};
use super::state::State;
use super::update::{Msg, send};
use crate::strings::achievements as copy;
use crate::theme::{Rgba, Theme, radius, size, space, typography};
use crate::ui::{self, Ui, icons, label};

pub fn board(ui: &Ui, state: &State, board: &Board<'_>) -> El {
    let theme = &ui.theme;
    let show_locked = ui::switch(
        ui,
        "achievements-show-locked",
        copy::SHOW_LOCKED,
        !state.hide_locked,
        send(Msg::ToggleLocked),
    );
    let page = col().w_full().gap(space::XL).child(row().child(show_locked));
    let page = if board.groups.is_empty() {
        page.child(
            ui::empty_state(
                ui,
                &icons::TROPHY,
                copy::NOTHING_UNLOCKED,
                copy::NOTHING_UNLOCKED_DETAIL,
            )
            .key("achievements-none"),
        )
    } else {
        page.children(
            board
                .groups
                .iter()
                .enumerate()
                .map(|(index, group)| category(ui, state, group, index)),
        )
    };
    if board.hidden_secrets == 0 {
        return page;
    }
    page.child(
        label(
            &copy::secrets_hidden(board.hidden_secrets),
            typography::SMALL,
            theme.text.label,
        )
        .wrap()
        .key("achievements-secrets"),
    )
}

/// One category: its name as a heading under the page's, then its cards.
fn category(ui: &Ui, state: &State, group: &Group<'_>, index: usize) -> El {
    let cards = group.cards.iter().map(|card| {
        let open = state.explained.contains(&card.entry.id);
        self::card(ui, card, open)
    });
    col()
        .w_full()
        .gap(space::MD)
        // The overline style draws capitals; the name a screen reader says
        // stays as written.
        .child(
            label(group.category, typography::OVERLINE, ui.theme.text.label)
                .role("heading")
                .label(group.category),
        )
        .child(
            row()
                .w_full()
                .items_start()
                .gap(space::LG)
                .flex_wrap()
                .children(cards)
                .role("list")
                .label(group.category),
        )
        .role("group")
        .label(group.category)
        .key(format!("achievements-group-{index}"))
}

fn card(ui: &Ui, card: &Card<'_>, explained: bool) -> El {
    let theme = &ui.theme;
    let entry = card.entry;
    let hue = rank_color(theme, card.rank);
    // The tier is said in words; the colour only repeats it.
    let tier = row()
        .items_center()
        .gap(space::XS)
        .child(icon(rank_icon(card.rank), size::ICON_SM).color(hue.into()))
        .child(label(
            card.tier_name.unwrap_or(copy::LOCKED),
            typography::CAPTION_STRONG,
            hue,
        ))
        .key(format!("achievement-{}-tier", entry.id));
    let head = row()
        .w_full()
        .items_center()
        .gap(space::MD)
        .child(
            label(&entry.name, typography::BODY_STRONG, theme.text.heading)
                .truncate()
                .grow(1.0)
                .shrink(),
        )
        .child(tier);
    let standing = copy::progress(entry.value, entry.next_threshold);
    let bar = Progress::new(Some(card.progress))
        .value_text(standing.clone())
        .color(hue.into())
        .track_color(theme.surface.muted.into())
        .build(&ui.kit)
        .label(copy::progress_of(&entry.name))
        .key(format!("achievement-{}-progress", entry.id));
    let id = entry.id.clone();
    let counts = Collapsible::new(copy::WHAT_COUNTS, explained)
        .key(format!("achievement-{}-counts", entry.id))
        .ghost()
        .arrow_always()
        .on_toggle(send(Msg::ToggleExplained(id)))
        .child(explanation(ui, card))
        .build(&ui.kit);
    col()
        .w(size::GRID_CARD)
        .padding(theme.density.card_padding + space::XS)
        .gap(space::MD)
        .radius(radius::MD)
        .fill(theme.surface.raised.into())
        .border(size::BORDER, theme.border.hairline.into())
        .child(head)
        .child(label(&entry.description, typography::SMALL, theme.text.label).wrap())
        .child(bar)
        .child(label(&standing, typography::CAPTION, theme.text.faint))
        .child(counts)
        .role("listitem")
        .label(entry.name.clone())
        .key(format!(
            "achievement-{}-{}",
            entry.id,
            card.rank.slug()
        ))
}

/// What the count measures, and the ladder with the rungs already earned.
fn explanation(ui: &Ui, card: &Card<'_>) -> El {
    let theme = &ui.theme;
    let rungs = card.ladder.iter().map(|rung| self::rung(theme, rung));
    col()
        .w_full()
        .gap(space::MD)
        .pt(space::XS)
        .child(label(&card.entry.counts, typography::SMALL, theme.text.body).wrap())
        .child(
            row()
                .w_full()
                .gap(space::MD)
                .flex_wrap()
                .children(rungs),
        )
}

fn rung(theme: &Theme, rung: &Rung) -> El {
    let (glyph, color) = if rung.earned {
        (&icons::CIRCLE_CHECK, rank_color(theme, rung.rank))
    } else {
        (&icons::CIRCLE_DASHED, theme.text.faint)
    };
    row()
        .items_center()
        .gap(space::HAIR)
        .child(icon(glyph, size::ICON_SM).color(color.into()))
        .child(label(
            &copy::rung(rung.name, rung.threshold, false),
            typography::CAPTION,
            color,
        ))
        .role("text")
        .label(copy::rung(rung.name, rung.threshold, rung.earned))
}

const fn rank_color(theme: &Theme, rank: Rank) -> Rgba {
    match rank {
        Rank::Locked => theme.tier.none,
        Rank::Copper => theme.tier.copper,
        Rank::Silver => theme.tier.silver,
        Rank::Gold => theme.tier.gold,
        Rank::Diamond => theme.tier.diamond,
        Rank::Olympian => theme.tier.olympian,
    }
}

const fn rank_icon(rank: Rank) -> &'static rune::Icon {
    match rank {
        Rank::Locked => &icons::CIRCLE_DASHED,
        _ => &icons::TROPHY,
    }
}
