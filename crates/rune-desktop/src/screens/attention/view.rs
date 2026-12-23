//! The attention page: a header, a banner when the last read failed, and
//! the queue as headed tiers of rows on one surface.

use archductor_core::attention::AttentionKind;
use rune::{El, Icon, ScrollSpec, col, icon, row};
use rune_kit::{Button, ButtonVariant, Callout, ListRow};

use super::model::{Item, Queue, Section, Target, Tier};
use super::state::State;
use super::update::{Msg, send};
use crate::daemon::DaemonError;
use crate::state::AppState;
use crate::strings::attention as copy;
use crate::theme::{Rgba, Theme, size, space, typography};
use crate::ui::{self, PageHeader, Ui, icons, label};

pub fn view(app: &AppState, ui: &Ui) -> El {
    let state = &app.screens.attention;
    let queue = state.queue.value();
    let age = queue.and_then(|queue| queue.age(state.now));
    let reading = state.queue.is_reading();

    let refresh = Button::new(if reading {
        copy::REFRESHING
    } else {
        copy::REFRESH
    })
    .variant(if reading {
        ButtonVariant::Loading
    } else {
        ButtonVariant::Neutral
    })
    .disabled(reading)
    .on_press(send(Msg::Refresh))
    .build(&ui.kit)
    .key("attention-refresh");
    let header = PageHeader::new(copy::TITLE);
    let header = match age {
        Some(age) => header.detail(&copy::as_of(age)),
        None => header,
    };

    let body = match queue.filter(|queue| !queue.items.is_empty()) {
        Some(queue) => list(app, ui, queue),
        None => nothing(ui, state),
    };
    let page = col()
        .w_full()
        .h_full()
        .padding(space::PAGE)
        .gap(space::XL)
        .child(header.action(refresh).build(ui));
    let page = match state.queue.error() {
        Some(error) => page.child(banner(ui, error, age.map(copy::still_showing))),
        None => page,
    };
    page.child(body).key("attention")
}

/// The last read failed. Whatever was read before stays on show under this.
fn banner(ui: &Ui, error: &DaemonError, still_showing: Option<String>) -> El {
    let callout = Callout::danger()
        .title(copy::REFRESH_FAILED)
        .description(error.to_string());
    let callout = match still_showing {
        Some(still_showing) => callout.child(
            label(&still_showing, typography::SMALL, ui.theme.text.body)
                .wrap()
                .key("attention-still-showing"),
        ),
        None => callout,
    };
    callout
        .role("alert")
        .action(
            Button::new(copy::TRY_AGAIN)
                .variant(ButtonVariant::Neutral)
                .on_press(send(Msg::Refresh))
                .build(&ui.kit)
                .key("attention-retry"),
        )
        .build(&ui.kit)
        .key("attention-error")
}

/// What stands where the list would be. "Nothing needs you" is only a fact
/// once an answer is in, none is owed, and the last read did not fail.
fn nothing(ui: &Ui, state: &State) -> El {
    if state.queue.error().is_some() {
        // The banner says it; an empty state under it would claim more
        // than is known.
        return col().grow(1.0).key("attention-unknown");
    }
    if state.queue.has_answered() && !state.is_behind() {
        ui::empty_state(
            ui,
            &icons::CIRCLE_CHECK,
            copy::NOTHING_TITLE,
            copy::NOTHING_DETAIL,
        )
        .role("status")
        .key("attention-empty")
    } else {
        ui::empty_state(
            ui,
            &icons::LOADER_CIRCLE,
            copy::CHECKING_TITLE,
            copy::CHECKING_DETAIL,
        )
        .role("status")
        .key("attention-checking")
    }
}

fn list(app: &AppState, ui: &Ui, queue: &Queue) -> El {
    let sections = queue
        .sections()
        .iter()
        .enumerate()
        .map(|(run, section)| tier(app, ui, section, run))
        .collect::<Vec<_>>();
    col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec { stick_bottom: false })
        .child(col().w_full().gap(space::XL).children(sections))
        .role("region")
        .label(copy::LIST)
        .key("attention-list")
}

/// One tier: a heading that names it in words, then its rows.
fn tier(app: &AppState, ui: &Ui, section: &Section<'_>, run: usize) -> El {
    let theme = &ui.theme;
    let name = tier_name(section.tier);
    let heading = row()
        .w_full()
        .items_center()
        .gap(space::MD)
        .px(space::MD)
        // The overline style draws capitals; the name a screen reader says
        // stays as written.
        .child(
            label(name, typography::OVERLINE, theme.text.label)
                .role("heading")
                .label(name),
        )
        .child(label(
            &copy::items(section.rows.len()),
            typography::CAPTION,
            theme.text.faint,
        ));
    let rows = section
        .rows
        .iter()
        .map(|(index, item)| item_row(app, ui, *index, item))
        .collect::<Vec<_>>();
    col()
        .w_full()
        .gap(space::XS)
        .child(heading)
        .child(col().w_full().role("list").label(name).children(rows))
        .role("group")
        .label(name)
        .key(format!("attention-tier-{}-{run}", section.tier.slug()))
}

fn item_row(app: &AppState, ui: &Ui, index: usize, item: &Item) -> El {
    let theme = &ui.theme;
    let target = Target::of(item, &app.inventory);
    let opens = matches!(target, Target::Workspace { .. });
    let detail = copy::row_detail(
        copy::kind(item.kind),
        item.detail.as_deref(),
        (!opens).then_some(copy::NO_WORKSPACE),
    );
    let (workspace, headline) = (item.workspace.clone(), item.headline.clone());
    let (strong, body) = (theme.text.heading, theme.text.body);
    let built = ListRow::new(copy::row(&item.workspace, &item.headline))
        .title_with(move |_, _| {
            row()
                .w_full()
                .items_center()
                .gap(space::MD)
                .child(label(&workspace, typography::BODY_STRONG, strong))
                .child(
                    label(&headline, typography::BODY, body)
                        .truncate()
                        .grow(1.0)
                        .shrink(),
                )
        })
        .description(detail)
        .leading(icon(kind_icon(item.kind), size::ICON).color(tier_color(theme, item.tier).into()));
    let built = if opens {
        built.chevron().on_press(send(Msg::Open(index)))
    } else {
        built
    };
    built.build(&ui.kit).key(format!("attention-row-{index}"))
}

const fn tier_name(tier: Tier) -> &'static str {
    match tier {
        Tier::Now => copy::NEEDS_YOU_NOW,
        Tier::Soon => copy::WORTH_A_LOOK,
        Tier::Later => copy::WHEN_YOU_HAVE_A_MOMENT,
    }
}

/// The glyph's colour. It repeats what the tier's heading says in words.
const fn tier_color(theme: &Theme, tier: Tier) -> Rgba {
    match tier {
        Tier::Now => theme.status.error,
        Tier::Soon => theme.status.warning,
        Tier::Later => theme.text.faint,
    }
}

const fn kind_icon(kind: AttentionKind) -> &'static Icon {
    match kind {
        AttentionKind::AgentAsked => &icons::CIRCLE_HELP,
        AttentionKind::SessionFailed | AttentionKind::ChecksFailed => &icons::CIRCLE_X,
        AttentionKind::Stalled => &icons::ALERT_CIRCLE,
        AttentionKind::TaskFinished => &icons::CIRCLE_CHECK,
        AttentionKind::PrOpen => &icons::GIT_PULL_REQUEST,
        AttentionKind::DiffReady => &icons::GIT_COMPARE,
        AttentionKind::Idle => &icons::CIRCLE_DOT,
    }
}
