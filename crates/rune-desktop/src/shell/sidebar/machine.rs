//! The machine switcher at the top of the sidebar: which machine the app is
//! showing, and a menu to show another.

use rune::{El, Icon, icon, row};

use super::handoff::{self, Handoff};
use super::peeks;
use crate::daemon::DaemonId;
use crate::screens::settings::machines;
use crate::state::{AppState, Route};
use crate::strings::connection::THIS_COMPUTER;
use crate::strings::sidebar_peeks as copy;
use crate::theme::{radius, size, space, typography};
use crate::ui::menu::{Entry, Item, Menu};
use crate::ui::{PeekCard, Ui, icons, label};
use crate::update as shell;

/// The key of the switcher's menu. Its button is `machine-switcher-button`.
pub const KEY: &str = "machine-switcher";
/// The key of the card that says more about the machine on show.
pub const PEEK_KEY: &str = "peek-machine";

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
        return line(ui, glyph, &name)
            .role("status")
            .label(copy::machine_button(&name))
            .description(copy::MACHINE_PINNED)
            .help(copy::MACHINE_PINNED)
            .key("machine-pinned");
    }
    let chevron = icon(&icons::CHEVRON_DOWN, size::ICON_SM)
        .color(ui.theme.text.faint.into())
        .a11y_hidden();
    let trigger = ui
        .kit
        .interactive(line(ui, glyph, &name).child(chevron))
        .role("button")
        .label(copy::machine_button(&name))
        .help(copy::machine_button(&name))
        .focusable(true)
        .focus_ring(size::FOCUS_RING, size::BORDER, ui.theme.accent.fill.into());
    let menu = Menu::new(KEY, copy::MACHINES)
        .entries(entries(app))
        .build(app, ui, trigger);
    PeekCard::new(PEEK_KEY, copy::MACHINE_DETAILS)
        .build(app, ui, menu, |ui| peeks::machine(app, ui))
}

/// The machine on show: its glyph, then its name. Laid out as the page rows
/// under it are (Dashboard, Attention, History), so the glyphs make one
/// column and the names start on one line.
fn line(ui: &Ui, glyph: &'static Icon, name: &str) -> El {
    let theme = &ui.theme;
    row()
        .w_full()
        .h(theme.density.nav_row)
        .px(space::MD)
        .gap(space::SM)
        .items_center()
        .radius(radius::SM)
        .child(
            icon(glyph, ui.kit.text_size(size::ROW_ICON))
                .color(theme.text.label.into())
                .a11y_hidden()
                .key("machine-glyph"),
        )
        .child(
            label(name, typography::BODY_STRONG, theme.text.body)
                .truncate()
                .grow(1.0)
                .shrink()
                .a11y_hidden()
                .key("machine-name"),
        )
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
    // Machines found on Tailscale and not saved yet, as the add dialog
    // lists them.
    let nearby = state
        .nearby
        .iter()
        .enumerate()
        .filter(|(_, found)| !found.saved)
        .map(|(index, found)| {
            let connect = machines::Msg::Connect(found.clone());
            Item::new(
                &format!("nearby-{index}"),
                &copy::connect_nearby(&found.name, found.needs_token),
                machines::send(connect),
            )
            .icon(&icons::PLUS)
            .into()
        });
    let problem = state
        .machines_problem
        .as_ref()
        .map(|_| Entry::Heading(copy::MACHINES_UNREADABLE.to_owned()));
    std::iter::once(local.into())
        .chain(saved)
        .chain(nearby)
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
