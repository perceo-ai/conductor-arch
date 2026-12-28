//! One chat's composer: what went wrong or is waited for, what is queued,
//! and the box.

use rune::{El, col};

use super::model::{self, Target};
use super::{
    banner, cut_off, edit, input, keys, menu, preparing, queue, tasks, toolbar, usage_limit,
};
use crate::state::AppState;
use crate::strings::composer as copy;
use crate::theme::{radius, size, space};
use crate::ui::Ui;

/// Draw the composer of chat `thread_id`. Empty for a chat the open panes
/// do not list.
#[must_use]
pub fn view(app: &AppState, ui: &mut Ui, thread_id: i64) -> El {
    let Some(target) = model::target(app, thread_id) else {
        return col();
    };
    let open_menu = model::menu(app, &target);
    let composer = col()
        .key(keys::region(thread_id))
        .role("group")
        .label(copy::REGION_LABEL)
        .w_full()
        .max_w(size::CHAT_COLUMN)
        .self_center()
        .px(space::PAGE)
        .pb(space::LG)
        .gap(space::MD);
    let composer = match banner::view(app, ui, &target) {
        Some(banner) => composer.child(banner),
        None => composer,
    };
    let composer = match preparing::view(app, ui, &target) {
        Some(notice) => composer.child(notice),
        None => composer,
    };
    let composer = match usage_limit::view(app, ui, &target) {
        Some(card) => composer.child(card),
        None => composer,
    };
    let composer = match cut_off::view(app, ui, &target) {
        Some(card) => composer.child(card),
        None => composer,
    };
    let composer = composer.children(tasks::view(app, ui, &target));
    let composer = match queue::view(app, ui, &target) {
        Some(queue) => composer.child(queue),
        None => composer,
    };
    let frame = frame(app, ui, &target, open_menu.as_ref());
    if let Some(open_menu) = &open_menu {
        menu::view(ui, &target, open_menu);
    }
    composer.child(frame)
}

/// The input over its toolbar, in one bordered box.
fn frame(app: &AppState, ui: &mut Ui, target: &Target, open_menu: Option<&model::Menu>) -> El {
    let theme = ui.theme;
    col()
        .key(keys::frame(target.thread_id))
        .w_full()
        .fill(theme.surface.raised.into())
        .border(size::BORDER, theme.border.strong.into())
        .radius(radius::LG)
        .padding(space::MD)
        .gap(space::SM)
        .children(edit::view(app, ui, target.thread_id))
        .child(input::view(app, ui, target, open_menu))
        .child(toolbar::view(app, ui, target))
}
