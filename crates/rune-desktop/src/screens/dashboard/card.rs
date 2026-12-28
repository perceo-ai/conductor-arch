//! One workspace on the board. The card is a single button that opens the
//! workspace; its menu sits beside it, and on right-click and the Menu key.

use rune::{El, col, row};

use super::model::{Badge, Card};
use crate::state::{AppState, Route};
use crate::strings::sidebar;
use crate::theme::{radius, size, space, typography};
use crate::ui::{self, Ui, icons, label, workspace_menu};
use crate::update::{Msg, update};

pub fn card(app: &AppState, ui: &mut Ui, card: &Card) -> El {
    let theme = ui.theme;
    let key = format!("dashboard-card-{}", card.name);
    let summary = card.summary();
    let heading = row()
        .w_full()
        .gap(space::MD)
        .child(ui::git_glyph(&theme, card.git.kind))
        .child(
            col().grow(1.0).shrink().child(
                label(&card.title, typography::BODY_STRONG, theme.text.heading)
                    .wrap()
                    .max_lines(2),
            ),
        );
    // Where the branch stands: the size of its diff, or in words when there
    // is none to count.
    let standing = if card.has_diff() {
        ui::diff_stat(ui, card.additions, card.deletions)
    } else {
        label(
            &sidebar::git_state(card.git),
            typography::SMALL,
            theme.text.label,
        )
        .wrap()
        .max_lines(2)
    };
    let name = card.name.clone();
    let opens = col()
        .grow(1.0)
        .shrink()
        .gap(space::SM)
        .padding(space::LG)
        .radius(radius::MD)
        // No label of its own: the name is the text on the card, so what is
        // read out is what is seen. Return opens it, as it does a list row.
        .role("button")
        .description(summary.clone())
        .help(summary)
        .focusable(true)
        .on_press(move |app: &mut AppState| {
            update(app, Msg::Navigate(Route::Workspace { name: name.clone() }));
        })
        .child(heading)
        .child(standing);
    let opens = if card.badges.is_empty() {
        opens
    } else {
        opens.child(
            row()
                .w_full()
                .gap(space::SM)
                .flex_wrap()
                .children(card.badges.iter().map(|badge| pill(ui, *badge))),
        )
    };
    let opens = ui::split_row::opens(opens, &key);
    let opens = workspace_menu::context(opens, &key, &card.name).key(key.clone());
    let menu = workspace_menu::button(
        app,
        ui,
        &format!("dashboard-menu-{}", card.name),
        &card.name,
    );
    let surface = row()
        .w_full()
        .radius(radius::MD)
        .fill(theme.surface.raised.into())
        .border(size::BORDER, theme.border.hairline.into());
    ui::split_row::surface(app, &theme, surface, &key)
        .child(opens)
        .child(col().pt(space::MD).pr(space::MD).child(menu))
}

fn pill(ui: &Ui, badge: Badge) -> El {
    let glyph = match badge {
        Badge::Agents(_) => &icons::BRAIN,
        Badge::RunLive => &icons::PLAY,
        Badge::Blocked { .. } => &icons::ALERT,
        Badge::Tasks(_) => &icons::CIRCLE_DOT,
        Badge::PullRequest { .. } => &icons::GIT_PULL_REQUEST,
        Badge::Files(_) => &icons::FILE_TEXT,
        Badge::Todos(_) => &icons::CIRCLE_CHECK,
    };
    ui::status_pill_with(ui, badge.tone(), glyph, &badge.label())
}
