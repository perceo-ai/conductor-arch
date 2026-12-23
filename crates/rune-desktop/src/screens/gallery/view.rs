//! The gallery frame: header, page tabs, the page, and the last-action line.

use rune::{Cx, El, ScrollSpec, col, row};

use super::{Msg, Page, controls, feedback, icon_pages, overlays, send, update, Toggle};
use crate::state::AppState;
use crate::strings::gallery as copy;
use crate::theme::{radius, size, space, typography};
use crate::ui::{self, PageHeader, Segments, Ui, icons, label};

pub fn view(app: &AppState, cx: &mut Cx<AppState>, ui: &mut Ui) -> El {
    let state = &app.screens.gallery;
    let header = PageHeader::new(copy::TITLE)
        .detail(copy::DETAIL)
        .action(
            ui::icon_toggle(ui, &icons::EYE, copy::PIN, state.is_on(Toggle::Pinned), send(Msg::Flip(Toggle::Pinned)))
                .key("gallery-pin"),
        )
        .action(
            ui::icon_button(&icons::REFRESH, copy::REFRESH)
                .on_press(super::did(copy::REFRESH))
                .build(&ui.kit)
                .key("gallery-refresh"),
        )
        .build(ui);
    let tabs = Page::ALL
        .iter()
        .fold(Segments::tabs("gallery-tabs", copy::PAGES), |tabs, page| {
            tabs.option(page.title())
        })
        .selected(state.page.index())
        .build(ui, |app, index| {
            if let Some(page) = Page::ALL.get(index) {
                update(app, Msg::Show(*page));
            }
        });
    let page = match state.page {
        Page::Controls => controls::view(app, cx, ui),
        Page::Overlays => overlays::view(app, ui),
        Page::Feedback => feedback::view(app, ui),
        Page::Icons => icon_pages::icons(ui),
        Page::FileIcons => icon_pages::file_icons(ui),
    };
    let last = row()
        .w_full()
        .items_center()
        .gap(space::MD)
        .child(label(copy::LAST_ACTION, typography::CAPTION_STRONG, ui.theme.text.faint))
        .child(
            label(
                state.last.as_deref().unwrap_or(copy::NOTHING_YET),
                typography::SMALL,
                ui.theme.text.label,
            )
            .role("status")
            .key("gallery-last"),
        );
    col()
        .w_full()
        .h_full()
        .padding(space::PAGE)
        .gap(space::XL)
        .child(header)
        .child(row().child(tabs))
        .child(
            col()
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(ScrollSpec { stick_bottom: false })
                // Keyed by page, so one page's sections are never mistaken
                // for another's.
                .child(page.key(format!("gallery-page-{}", state.page.index())))
                .key("gallery-page"),
        )
        .child(last)
        .key("gallery")
}

/// A titled group of examples.
pub fn section(ui: &Ui, title: &str, body: El) -> El {
    let theme = &ui.theme;
    col()
        .w_full()
        .gap(space::MD)
        .child(label(title, typography::OVERLINE, theme.text.faint).role("heading"))
        .child(
            col()
                .w_full()
                .padding(space::XL)
                .gap(space::LG)
                .radius(radius::LG)
                .fill(theme.surface.raised.into())
                .border(size::BORDER, theme.border.hairline.into())
                .child(body),
        )
}

/// A row of examples that wraps onto more lines when it runs out of room.
pub fn examples(children: Vec<El>) -> El {
    row()
        .w_full()
        .items_center()
        .gap(space::LG)
        .flex_wrap()
        .children(children)
}
