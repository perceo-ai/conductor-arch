//! A group's tab bar: one tab per panel, and the group's own controls.

use rune::{El, FocusGroupAxis, FocusGroupMove, Tx, el, icon, row};

use super::super::model::{Leaf, PanelId, limits};
use super::super::registry;
use super::super::update::{Msg, send, update};
use super::{Frame, drag, moves};
use crate::state::AppState;
use crate::strings::workbench as copy;
use crate::screens::workspace::pull_request;
use crate::theme::{radius, size, space, typography};
use crate::ui::{self, Ui, icons, label, menu};

pub fn bar_key(leaf: &Leaf) -> String {
    format!("tabs-{}", leaf.id)
}

pub fn tab_key(panel: PanelId) -> String {
    format!("tab-{}", panel.id())
}

pub fn view(frame: &Frame, app: &AppState, ui: &mut Ui, leaf: &Leaf, collapsed: bool) -> El {
    let showing = leaf.active_panel().filter(|_| !collapsed);
    let tabs: Vec<El> = leaf
        .panels
        .iter()
        .map(|panel| tab(frame, ui, *panel, showing == Some(*panel)))
        .collect();
    let order = leaf.panels.clone();
    let list = row()
        .items_center()
        .gap(space::HAIR)
        .children(tabs)
        .role("tablist")
        .label(copy::PANELS)
        .focus_group()
        .focus_group_axis(FocusGroupAxis::Horizontal)
        .focus_group_wrap(true)
        .focus_group_active(showing.map(tab_key).unwrap_or_default())
        // Arrow keys move along the tabs and show the one they land on.
        .on_focus_group_move(move |app: &mut AppState, moved: FocusGroupMove, _: &mut Tx| {
            if let Some(panel) = order.get(moved.index) {
                update(app, Msg::Activate(*panel));
            }
        })
        .key(format!("tablist-{}", leaf.id));
    // In edit mode the empty stretch of the bar drags the panel on show.
    let spare = el().grow(1.0).h_full().key(format!("tabs-spare-{}", leaf.id));
    let spare = match showing.or(leaf.active_panel()).filter(|_| frame.editing) {
        Some(panel) => drag::source(spare, panel),
        None => spare,
    };
    let bar = row()
        .w_full()
        .h(limits::TAB_BAR)
        .items_center()
        .gap(space::XS)
        .px(space::SM)
        .child(list)
        .child(spare);
    // The review button rides with the Changes panel, whichever group holds
    // it.
    let bar = if leaf.panels.contains(&PanelId::Changes) {
        bar.child(pull_request::review::button(app, ui, &frame.pane.facts.name))
    } else {
        bar
    };
    let bar = match showing.or(leaf.active_panel()).filter(|_| frame.editing) {
        Some(panel) => bar.child(moves::button(app, ui, frame.layout, leaf, panel)),
        None => bar,
    };
    let bar = if frame.editing || collapsed {
        bar.child(collapse(ui, leaf, collapsed))
    } else {
        bar
    };
    bar.border_sides([0.0, 0.0, size::BORDER, 0.0], ui.theme.border.hairline.into())
        .key(bar_key(leaf))
}

fn collapse(ui: &Ui, leaf: &Leaf, collapsed: bool) -> El {
    let (glyph, name) = if collapsed {
        (&icons::CHEVRON_DOWN, copy::EXPAND)
    } else {
        (&icons::CHEVRON_UP, copy::COLLAPSE)
    };
    ui::icon_button(glyph, name)
        .on_press(send(Msg::Collapse { leaf: leaf.id.clone(), collapsed: !collapsed }))
        .build(&ui.kit)
        .key(format!("collapse-{}", leaf.id))
}

fn tab(frame: &Frame, ui: &Ui, panel: PanelId, selected: bool) -> El {
    let theme = &ui.theme;
    let title = registry::title(panel);
    let (ink, style) = if selected {
        (theme.text.heading, typography::SMALL_STRONG)
    } else {
        (theme.text.label, typography::SMALL)
    };
    let key = tab_key(panel);
    let face = row()
        .h(size::ICON_BUTTON)
        .items_center()
        .gap(space::SM)
        .px(space::MD)
        .radius(radius::SM)
        .child(icon(registry::glyph(panel), size::ICON_SM).color(ink.into()))
        .child(label(title, style, ink));
    let badge = registry::badge(panel, frame.pane.facts, frame.listed_changes);
    let name = badge.as_deref().map_or_else(|| title.to_owned(), |badge| copy::tab_with_badge(title, badge));
    let face = match badge {
        Some(count) => face.child(label(&count, typography::MICRO, theme.text.faint).key(format!("badge-{}", panel.id()))),
        None => face,
    };
    let face = if selected {
        face.fill(theme.overlay.selected.into())
    } else {
        face.hover(theme.overlay.hover.into())
    };
    let face = face
        .role("tab")
        .label(name)
        .a11y_selected(selected)
        .focusable(true)
        .on_press(send(Msg::Activate(panel)));
    let face = if frame.editing { drag::source(face, panel) } else { face };
    let editing = frame.editing;
    let tab = menu::context(face, &key, &copy::move_panel(title), move |app| {
        moves::entries(app, panel, editing)
    })
    .key(key);
    // Only the tab on show carries a hide button, so a group's tabs still
    // fit its bar while editing; the others hide from their menu.
    if !(frame.editing && selected && frame.layout.can_hide(panel)) {
        return tab;
    }
    let hide = ui::icon_button(&icons::X, &copy::hide(title))
        .on_press(send(Msg::Hide(panel)))
        .build(&ui.kit)
        .focus_group_item(false)
        .key(format!("hide-{}", panel.id()));
    row().items_center().child(tab).child(hide).key(format!("tab-slot-{}", panel.id()))
}
