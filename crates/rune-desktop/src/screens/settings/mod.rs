//! The settings screen.
//!
//! STAND-IN (seam `settings-shell`): the settings shell with its section
//! list is WP-24 and has not landed. Until it does, this page shows the one
//! section built so far, Machines, and a plain list of the workspaces on the
//! machine in use so they can be copied or moved. WP-24 replaces this file
//! and keeps `machines::section`; the workspace list goes when the sidebar's
//! workspace menu (WP-06) calls `machines::workspace_entries`.

pub mod machines;

use rune::{Cx, El, ScrollSpec, col, row};

use crate::screens::Screen;
use crate::state::{AppState, Route};
use crate::strings;
use crate::strings::machines as copy;
use crate::theme::{radius, size, space, typography};
use crate::ui::menu::Menu;
use crate::ui::{self, PageHeader, Ui, icons, label};

pub struct Registration;

impl Screen for Registration {
    type State = machines::State;

    fn handles(route: &Route) -> bool {
        matches!(route, Route::Settings)
    }

    fn title(_app: &AppState) -> String {
        strings::sidebar::SETTINGS.to_owned()
    }

    fn view(app: &AppState, _cx: &mut Cx<AppState>, ui: &mut Ui) -> El {
        let header = PageHeader::new(strings::sidebar::SETTINGS).build(ui);
        let machines = machines::section(app, ui);
        let page = col().w_full().gap(space::XXL).child(machines);
        let page = match workspaces(app, ui) {
            Some(list) => page.child(list),
            None => page,
        };
        col()
            .w_full()
            .h_full()
            .padding(space::PAGE)
            .gap(space::XL)
            .child(header)
            .child(
                col()
                    .w_full()
                    .grow(1.0)
                    .min_h(0.0)
                    .scroll(ScrollSpec { stick_bottom: false })
                    .child(page)
                    .key("settings-page"),
            )
            .key("settings")
    }

    fn on_enter(app: &mut AppState) {
        machines::update(app, machines::Msg::Load);
    }

    fn on_resync(app: &mut AppState) {
        machines::update(app, machines::Msg::Load);
    }
}

/// STAND-IN (seam `workspace-menu`): the workspaces on the machine in use,
/// each with the copy and move items the sidebar's menu will carry.
fn workspaces(app: &AppState, ui: &mut Ui) -> Option<El> {
    let theme = ui.theme;
    let mut rows = Vec::new();
    for workspace in app.inventory.workspaces() {
        if !workspace.lifecycle.in_sidebar() {
            continue;
        }
        let entries = machines::workspace_entries(app, &workspace.name);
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
