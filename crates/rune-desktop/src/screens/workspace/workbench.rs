//! What a pane shows under its top bar.
//!
//! SEAM(WP-08): this is a stand-in, except for the chat timeline (`chat/`)
//! and the terminal dock (`terminal/`), which are real. The workbench (the
//! layout tree of chat, diff, files and terminal panels) is WP-08. Replace the body of [`view`] with the real workbench, and return
//! the layout menu from [`layout_menu`]; nothing else in this folder changes.
//!
//! What the stand-in keeps true: the pane with focus gets the full workbench
//! ([`Extent::Full`]), the other one a chat only ([`Extent::ChatOnly`]), and
//! each pane shows the chat its workspace was left on.

use rune::{El, col, icon, row};

use super::chat as timeline;
use super::model::{ChatLine, Pane};
use super::terminal;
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

pub fn view(app: &AppState, ui: &Ui, pane: &Pane<'_>) -> El {
    let id = pane.facts.id.0;
    // Clipped: beside a terminal dock in a short pane there is less room
    // than the stand-in wants.
    let chat = chat(app, ui, pane)
        .grow(1.0)
        .min_w(0.0)
        .min_h(0.0)
        .clip_rounded(0.0);
    let panels = row().min_w(0.0).min_h(0.0).grow(1.0).child(chat);
    let body = col().min_w(0.0);
    let body = match Extent::of(pane) {
        // The terminal dock is the one part of the workbench that is real.
        Extent::Full => body
            .child(panels.child(self::panels(ui).key(format!("pane-panels-{id}"))))
            .child(terminal::view(app, ui, &pane.facts.name)),
        Extent::ChatOnly => body.child(panels),
    };
    body.key(format!("pane-workbench-{id}"))
}

fn chat(app: &AppState, ui: &Ui, pane: &Pane<'_>) -> El {
    let theme = &ui.theme;
    let id = pane.facts.id.0;
    let (title, detail) = match pane.chat {
        ChatLine::Showing(chat) => {
            // `stand-in`: replace with WP-12 chat tabs. Until then one line
            // says which chat the timeline under it is.
            let title = ui::label(&chat.title, typography::SMALL_STRONG, theme.text.label)
                .truncate()
                .px(space::PAGE)
                .py(space::SM)
                .key(format!("pane-chat-{id}"));
            let rows = timeline::view(app, ui, chat.id.0).grow(1.0).min_h(0.0);
            return col().child(title).child(rows);
        }
        ChatLine::Loading => (copy::CHATS_LOADING, ""),
        ChatLine::Failed(reason) => (copy::CHATS_FAILED, reason),
        ChatLine::None => (copy::NO_CHATS, copy::NO_CHATS_DETAIL),
    };
    col()
        .center()
        .gap(space::MD)
        .padding(space::XXL)
        .child(icon(&icons::CIRCLE_DASHED, size::ICON_LARGE).color(theme.text.faint.into()))
        .child(
            ui::label(title, typography::HEADING, theme.text.heading)
                .key(format!("pane-chat-{id}")),
        )
        .child(ui::label(detail, typography::SMALL, theme.text.label).wrap())
}

fn panels(ui: &Ui) -> El {
    let theme = &ui.theme;
    col()
        .w(size::PANE_PANELS)
        .center()
        .padding(space::XL)
        .fill(theme.surface.panel.into())
        .border_sides([0.0, 0.0, 0.0, size::BORDER], theme.border.hairline.into())
        .child(ui::label(copy::PANELS_STAND_IN, typography::SMALL, theme.text.label).wrap())
}
