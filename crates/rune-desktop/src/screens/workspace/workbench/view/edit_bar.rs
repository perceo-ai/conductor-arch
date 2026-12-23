//! The bar shown while editing a layout: add a hidden panel, go back to how
//! the layout was, finish.

use rune::{El, el, icon, row};
use rune_kit::{Button, ButtonVariant};

use super::super::model::Layout;
use super::super::registry;
use super::super::update::{Msg, send};
use crate::state::AppState;
use crate::strings::workbench as copy;
use crate::theme::{size, space, typography};
use crate::ui::menu::{Item, Menu};
use crate::ui::{Ui, icons, label};

pub fn view(app: &AppState, ui: &mut Ui, layout: &Layout) -> El {
    let theme = ui.theme;
    let title = row()
        .items_center()
        .gap(space::SM)
        .child(icon(&icons::WRENCH, size::ICON).color(theme.accent.on_wash.into()))
        .child(label(copy::EDITING, typography::SMALL_STRONG, theme.accent.on_wash));
    let bar = row()
        .w_full()
        .items_center()
        .gap(space::MD)
        .px(space::LG)
        .py(space::SM)
        .fill(theme.accent.wash.into())
        .child(title)
        .child(el().grow(1.0));
    let hidden = layout.hidden();
    let bar = if hidden.is_empty() {
        bar
    } else {
        let trigger = Button::new(copy::ADD_PANEL)
            .variant(ButtonVariant::Ghost)
            .leading(icon(&icons::PLUS, size::ICON).color(ui.theme.text.label.into()))
            .build(&ui.kit);
        let menu = hidden.into_iter().fold(Menu::new("add-panel", copy::ADD_PANEL), |menu, panel| {
            menu.entry(
                Item::new(panel.id(), registry::title(panel), send(Msg::Add(panel)))
                    .icon(registry::glyph(panel)),
            )
        });
        bar.child(menu.build(app, ui, trigger))
    };
    let unchanged = app
        .screens
        .workspace
        .workbench
        .edit
        .as_ref()
        .is_none_or(|edit| edit.snapshot == *layout);
    let revert = Button::new(copy::REVERT)
        .variant(ButtonVariant::Ghost)
        .disabled(unchanged)
        .on_press(send(Msg::Revert))
        .build(&ui.kit)
        .key("layout-revert");
    let done = Button::new(copy::DONE)
        .variant(ButtonVariant::Contrast)
        .on_press(send(Msg::Edit(false)))
        .build(&ui.kit)
        .key("layout-done");
    bar.child(revert)
        .child(done)
        .role("toolbar")
        .label(copy::EDITING)
        .key("layout-edit-bar")
}
