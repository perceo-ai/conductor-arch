//! STAND-IN (seam `workspace-menu`): a plain list of the workspaces on the
//! machine in use, each with the copy and move items. It goes when a
//! workspace's own menu (`ui::workspace_menu`) calls
//! [`super::workspace_entries`].

use rune::{El, col, row};

use super::workspace_entries;
use crate::state::AppState;
use crate::strings::machines as copy;
use crate::theme::{radius, size, space, typography};
use crate::ui::menu::Menu;
use crate::ui::{self, Ui, icons, label};

pub fn list(app: &AppState, ui: &mut Ui) -> Option<El> {
    let theme = ui.theme;
    let mut rows = Vec::new();
    for workspace in app.inventory.workspaces() {
        if !workspace.lifecycle.in_sidebar() {
            continue;
        }
        let entries = workspace_entries(app, &workspace.name);
        if entries.is_empty() {
            continue;
        }
        let trigger = ui::icon_button(&icons::ELLIPSIS, &copy::actions_for(&workspace.name))
            .build(&ui.kit);
        let menu = Menu::new(
            &format!("move-{}", workspace.name),
            &copy::actions_for(&workspace.name),
        )
        .entries(entries)
        .build(app, ui, trigger);
        rows.push(
            row()
                .w_full()
                .items_center()
                .gap(space::LG)
                .px(space::XL)
                .py(space::MD)
                .child(
                    label(&workspace.name, typography::BODY_STRONG, theme.text.heading)
                        .truncate()
                        .grow(1.0),
                )
                .child(menu)
                .key(format!("move-row-{}", workspace.name)),
        );
    }
    if rows.is_empty() {
        return None;
    }
    Some(
        col()
            .w_full()
            .gap(space::LG)
            .child(label(copy::WORKSPACES, typography::HEADING, theme.text.heading).role("heading"))
            .child(
                col()
                    .w_full()
                    .radius(radius::LG)
                    .fill(theme.surface.raised.into())
                    .border(size::BORDER, theme.border.hairline.into())
                    .children(rows),
            )
            .key("settings-workspaces"),
    )
}
