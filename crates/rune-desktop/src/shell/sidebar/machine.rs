//! The machine switcher at the top of the sidebar: which machine the app is
//! showing, and a menu to show another.

use rune::{El, icon, row};
use rune_kit::{Button, ButtonVariant};

use super::handoff::{self, Handoff};
use crate::daemon::DaemonId;
use crate::state::{AppState, Route};
use crate::strings::connection::THIS_COMPUTER;
use crate::strings::sidebar_peeks as copy;
use crate::theme::{size, space, typography};
use crate::ui::menu::{Entry, Item, Menu};
use crate::ui::{Ui, icons, label};
use crate::update as shell;

/// The key of the switcher's menu. Its button is `machine-switcher-button`.
pub const KEY: &str = "machine-switcher";

pub fn view(app: &AppState, ui: &mut Ui) -> El {
    let name = app.daemon.label();
    let glyph = if app.daemon.is_remote() {
        &icons::CLOUD
    } else {
        &icons::MONITOR
    };
    // Started for one machine only: there is nothing to choose, so this is
    // a plain line that says which machine and why it cannot change.
    if !app.daemon.identity().can_switch() {
        let theme = &ui.theme;
        return row()
            .w_full()
            .items_center()
            .gap(space::SM)
            .px(space::MD)
            .py(space::XS)
            .role("status")
            .label(copy::machine_button(&name))
            .description(copy::MACHINE_PINNED)
            .help(copy::MACHINE_PINNED)
            .child(icon(glyph, size::ICON).color(theme.text.label.into()))
            .child(label(&name, typography::SMALL_STRONG, theme.text.body).truncate())
            .key("machine-pinned");
    }
    let faint = ui.theme.text.faint;
    let trigger = Button::new(name.clone())
        .variant(ButtonVariant::Ghost)
        .icon(glyph)
        .trailing(icon(&icons::CHEVRON_DOWN, size::ICON_SM).color(faint.into()))
        .help(copy::machine_button(&name))
        .build(&ui.kit)
        .label(copy::machine_button(&name));
    Menu::new(KEY, copy::MACHINES)
        .entries(entries(app))
        .build(app, ui, trigger)
}

/// The machines the switcher offers, the current one checked.
fn entries(app: &AppState) -> Vec<Entry> {
    let current = app.daemon.identity();
    let choose = |daemon: DaemonId| shell::send(shell::Msg::SwitchMachine(daemon));
    let local = Item::new("local", THIS_COMPUTER, choose(DaemonId::Local))
        .icon(&icons::MONITOR)
        .checked(current.is_local());
    let state = &app.shell.sidebar_state;
    let saved = state.machines.iter().map(|machine| {
        let id = DaemonId::Saved(machine.id.clone());
        Item::new(
            &format!("saved-{}", machine.id),
            &machine.label,
            choose(id.clone()),
        )
        .icon(&icons::CLOUD)
        .checked(current == id)
        .into()
    });
    let problem = state
        .machines_problem
        .as_ref()
        .map(|_| Entry::Heading(copy::MACHINES_UNREADABLE.to_owned()));
    std::iter::once(local.into())
        .chain(saved)
        .chain(problem)
        .chain([
            Entry::Separator,
            Item::new("add", copy::ADD_MACHINE, handoff::ask(Handoff::AddMachine))
                .icon(&icons::PLUS)
                .into(),
            Item::new(
                "manage",
                copy::MANAGE_MACHINES,
                shell::send(shell::Msg::Navigate(Route::Settings)),
            )
            .icon(&icons::SETTINGS)
            .into(),
        ])
        .collect()
}

#[cfg(test)]
mod tests;
