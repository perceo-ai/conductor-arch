//! One pane: a bar naming the workspace and its branch, and the workbench
//! under it.

use rune::{Cx, El, Key, KeyEvent, Tx, col, icon, row};
use rune_kit::{Menu, MenuItem};

use super::model::Pane;
use super::state::PaneMenu;
use super::update::{Msg, update};
use super::{open_in, workbench};
use crate::domain::{WorkspaceDrag, text};
use crate::settings::SplitDirection;
use crate::state::AppState;
use crate::strings::workspace as copy;
use crate::theme::{size, space, typography};
use crate::ui::{self, Ui, icons};

fn send(msg: Msg) -> impl Fn(&mut AppState) + 'static {
    move |app| update(app, msg.clone())
}

/// `zones` is the layer of drop targets to draw over the pane while a
/// workspace is being dragged.
pub fn view(
    app: &AppState,
    cx: &mut Cx<AppState>,
    ui: &mut Ui,
    pane: &Pane<'_>,
    zones: Option<El>,
) -> El {
    let index = pane.index;
    let title = text::workspace_title(&pane.facts.name);
    let direction = super::update::layout(app).direction;
    let bar = bar(app, ui, pane, &title, direction);
    let edge = ui.theme.border.hairline.into();
    // The line between two panes: on the second one's leading edge. Sides
    // run top, right, bottom, left.
    let sides = match (index, direction) {
        (0, _) => [0.0; 4],
        (_, SplitDirection::Right) => [0.0, 0.0, 0.0, size::BORDER],
        (_, SplitDirection::Down) => [size::BORDER, 0.0, 0.0, 0.0],
    };
    let body = col()
        .min_w(0.0)
        .min_h(0.0)
        .border_sides(sides, edge)
        .child(bar)
        .child(workbench::view(app, cx, ui, pane).grow(1.0).min_h(0.0));
    let body = match zones {
        Some(zones) => body.child(zones),
        None => body,
    };
    // A press anywhere that is not a control, or keyboard focus arriving
    // inside, gives the pane the focus. Workbench content that handles its
    // own presses sends `Msg::FocusPane` itself.
    // Escape ends layout editing from the pane's bar too: "Edit layout"
    // leaves the keyboard on the layout button up there. A drag in progress
    // takes Escape itself, to cancel only the drag.
    let body = if pane.focused {
        body.on_key(|app: &mut AppState, event: &KeyEvent, _: &mut Tx| {
            let workbench = &app.screens.workspace.workbench;
            if event.key != Key::Escape || !workbench.editing() || workbench.drag.is_some() {
                return false;
            }
            workbench::update(app, workbench::Msg::Edit(false));
            true
        })
    } else {
        body
    };
    body.role("region")
        .label(copy::pane_label(&title, pane.split && pane.focused))
        .on_background_press(send(Msg::FocusPane(index)))
        .on_focus_within_change(move |app: &mut AppState, within: bool, _: &mut Tx| {
            if within {
                update(app, Msg::FocusPane(index));
            }
        })
        .key(super::pane_key(pane.facts.id))
}

fn bar(app: &AppState, ui: &mut Ui, pane: &Pane<'_>, title: &str, direction: SplitDirection) -> El {
    let theme = &ui.theme;
    let name_color = if pane.focused {
        theme.text.heading
    } else {
        theme.text.label
    };
    let name = ui::label(title, typography::BODY_STRONG, name_color)
        .truncate()
        .key(format!("pane-title-{}", pane.facts.id.0));
    let branch = row()
        .gap(space::XS)
        .items_center()
        .shrink()
        .min_w(0.0)
        .child(icon(&icons::GIT_BRANCH, size::ICON_SM).color(theme.text.faint.into()))
        .child(
            ui::label(&pane.facts.branch, typography::CODE_SMALL, theme.text.label).truncate(),
        )
        .label(copy::branch_label(&pane.facts.branch))
        .key(format!("pane-branch-{}", pane.facts.id.0));
    let edge = theme.border.hairline.into();
    let bar = row()
        .h(size::PANE_BAR)
        .px(space::LG)
        .gap(space::MD)
        .items_center()
        .border_sides([0.0, 0.0, size::BORDER, 0.0], edge)
        .child(name)
        .child(branch)
        .child(row().grow(1.0));
    // With the sidebar docked this bar is the top of the window: it moves
    // the window, as Electron's workspace top bar did. Its buttons stay
    // buttons. Only the pane with focus: a press on the other pane's bar
    // gives that pane the focus, and a handle would take the press.
    let bar = if pane.focused {
        bar.window_drag()
    } else {
        bar
    };
    // Only the pane with focus has a workbench to lay out.
    let layout_menu = pane
        .focused
        .then(|| workbench::layout_menu(app, ui, pane))
        .flatten();
    let bar = match layout_menu {
        Some(menu) => bar.child(menu),
        None => bar,
    };
    let bar = match open_menu(app, ui, pane, title) {
        Some(menu) => bar.child(menu),
        None => bar,
    };
    if pane.split {
        bar.child(arrange_menu(app, ui, pane, title, direction))
            .child(close_button(ui, pane, title))
    } else {
        bar
    }
}

/// Where the workspace can be opened. Absent when there is nowhere.
fn open_menu(app: &AppState, ui: &mut Ui, pane: &Pane<'_>, title: &str) -> Option<El> {
    let actions = open_in::actions(app, pane);
    if actions.is_empty() {
        return None;
    }
    let id = pane.facts.id;
    let which = PaneMenu::OpenIn(id);
    let trigger = ui::icon_button(&icons::EXTERNAL_LINK, &copy::open_label(title)).build(&ui.kit);
    let menu = actions.into_iter().fold(
        Menu::new(format!("pane-open-{}", id.0))
            .label(copy::open_label(title))
            .trigger(trigger),
        |menu, action| {
            let key = format!("pane-open-{}-{}", id.0, open_in::key(&action));
            let item = MenuItem::new(open_in::label(&action)).key(key);
            // Listed, turned off and explained, rather than failing when
            // chosen.
            let item = match open_in::unavailable(&action) {
                Some(reason) => item.aria_disabled(true).help(reason),
                None => item,
            };
            menu.item(item.on_select_tx(
                move |app: &mut AppState, tx: &mut Tx| {
                    update(app, Msg::CloseMenu);
                    open_in::perform(&action, app, tx);
                },
            ))
        },
    );
    Some(
        menu.open(app.screens.workspace.menu == Some(which))
            .on_toggle(send(Msg::ToggleMenu(which)))
            .on_close(send(Msg::CloseMenu))
            .build(&ui.kit, &mut ui.overlays),
    )
}

/// The grip. Dragging it onto the other pane trades the two; pressing it
/// offers the same, and the rest of what can be done to a pane, as a menu,
/// so none of it needs a pointer.
fn arrange_menu(
    app: &AppState,
    ui: &mut Ui,
    pane: &Pane<'_>,
    title: &str,
    direction: SplitDirection,
) -> El {
    let id = pane.facts.id;
    let which = PaneMenu::Arrange(id);
    let (restack, restack_label) = match direction {
        SplitDirection::Right => (SplitDirection::Down, copy::STACK_PANES),
        SplitDirection::Down => (SplitDirection::Right, copy::PANES_SIDE_BY_SIDE),
    };
    let trigger = ui::icon_button(&icons::GRIP_VERTICAL, &copy::arrange_label(title))
        .build(&ui.kit)
        .drag_payload(WorkspaceDrag {
            name: pane.facts.name.clone(),
        })
        .drag_preview_label(title);
    Menu::new(format!("pane-arrange-{}", id.0))
        .label(copy::arrange_label(title))
        .trigger(trigger)
        .item(
            MenuItem::new(copy::MOVE_TO_OTHER_SIDE)
                .key(format!("pane-swap-{}", id.0))
                .on_select(send(Msg::SwapPanes)),
        )
        .item(
            MenuItem::new(restack_label)
                .key(format!("pane-restack-{}", id.0))
                .on_select(send(Msg::SetDirection(restack))),
        )
        .separator()
        .item(
            MenuItem::new(copy::CLOSE_PANE)
                .key(format!("pane-close-item-{}", id.0))
                .on_select(send(Msg::ClosePane(pane.index))),
        )
        .open(app.screens.workspace.menu == Some(which))
        .on_toggle(send(Msg::ToggleMenu(which)))
        .on_close(send(Msg::CloseMenu))
        .build(&ui.kit, &mut ui.overlays)
}

fn close_button(ui: &Ui, pane: &Pane<'_>, title: &str) -> El {
    ui::icon_button(&icons::X, &copy::close_label(title))
        .on_press(send(Msg::ClosePane(pane.index)))
        .build(&ui.kit)
        .key(format!("pane-close-{}", pane.facts.id.0))
}
