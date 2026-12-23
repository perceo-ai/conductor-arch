//! What a pane shows under its top bar.
//!
//! SEAM(WP-08, WP-09): this is a stand-in, except for the terminal dock
//! (`terminal/`), which is real. The workbench (the layout tree of chat,
//! diff, files and terminal panels) is WP-08, and the chat inside it is
//! WP-09. Replace the body of [`view`] with the real workbench, and return
//! the layout menu from [`layout_menu`]; nothing else in this folder changes.
//!
//! What the stand-in keeps true: the pane with focus gets the full workbench
//! ([`Extent::Full`]), the other one a chat only ([`Extent::ChatOnly`]), and
//! each pane shows the chat its workspace was left on.

use rune::{El, col, icon, row};

use super::model::{ChatLine, Pane};
use super::{pull_request, review, terminal};
use crate::state::AppState;
use crate::strings::workspace as copy;
use crate::theme::{size, space, typography};
use crate::ui::{self, Ui, icons};

/// How much of the workbench a pane draws.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Extent {
    /// Every panel of the layout: the pane with focus.
    Full,
    /// The chat alone: the pane beside it.
    ChatOnly,
}

impl Extent {
    #[must_use]
    pub const fn of(pane: &Pane<'_>) -> Self {
        if pane.focused {
            Self::Full
        } else {
            Self::ChatOnly
        }
    }
}

/// The layout menu for the pane's top bar. None until WP-08 provides it.
#[must_use]
pub const fn layout_menu(_ui: &Ui, _pane: &Pane<'_>) -> Option<El> {
    None
}

pub fn view(app: &AppState, ui: &mut Ui, pane: &Pane<'_>) -> El {
    let id = pane.facts.id.0;
    let name = &pane.facts.name;
    let full = Extent::of(pane) == Extent::Full;
    // An open diff takes the chat's place (WP-15, `review.rs`).
    let center = full.then(|| review::center(app, ui, name)).flatten();
    // Clipped: beside a terminal dock in a short pane there is less room
    // than the stand-in wants.
    let center = center
        .unwrap_or_else(|| chat(ui, pane))
        .grow(1.0)
        .min_w(0.0)
        .min_h(0.0)
        .clip_rounded(0.0);
    let panels = row().min_w(0.0).min_h(0.0).grow(1.0).child(center);
    let body = col().min_w(0.0);
    let body = if full {
        // The pull request strip and the Checks panel (WP-17), the Changes
        // panel (WP-15) and the terminal dock are the parts of the workbench
        // that are real. The panels sit side by side where WP-08's tabs will
        // hold them.
        let side = row()
            .min_h(0.0)
            .child(review::side(app, ui, name))
            .child(checks(app, ui, pane))
            .key(format!("pane-panels-{id}"));
        body.children(pull_request::strip::view(app, ui, name))
            .child(panels.child(side))
            .child(terminal::view(app, ui, name))
    } else {
        body.child(panels)
    };
    body.key(format!("pane-workbench-{id}"))
}

fn chat(ui: &Ui, pane: &Pane<'_>) -> El {
    let theme = &ui.theme;
    let (title, detail) = match pane.chat {
        ChatLine::Loading => (copy::CHATS_LOADING, ""),
        ChatLine::Failed(reason) => (copy::CHATS_FAILED, reason),
        ChatLine::None => (copy::NO_CHATS, copy::NO_CHATS_DETAIL),
        ChatLine::Showing(chat) => (chat.title.as_str(), copy::CHAT_STAND_IN),
    };
    col()
        .center()
        .gap(space::MD)
        .padding(space::XXL)
        .child(icon(&icons::CIRCLE_DASHED, size::ICON_LARGE).color(theme.text.faint.into()))
        .child(
            ui::label(title, typography::HEADING, theme.text.heading)
                .key(format!("pane-chat-{}", pane.facts.id.0)),
        )
        .child(ui::label(detail, typography::SMALL, theme.text.label).wrap())
}

fn checks(app: &AppState, ui: &Ui, pane: &Pane<'_>) -> El {
    let theme = &ui.theme;
    col()
        .w(size::PANE_PANELS)
        .min_h(0.0)
        .fill(theme.surface.panel.into())
        .border_sides([0.0, 0.0, 0.0, size::BORDER], theme.border.hairline.into())
        .child(pull_request::checks_panel::view(app, ui, &pane.facts.name))
}
