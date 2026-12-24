//! Shortcut hints: while Alt is held, the controls that have a shortcut show
//! its keys beside them.

use rune::{Align, El, Side, row};
use rune_kit::Keybind;

use crate::commands::{self, CommandId};
use crate::screens::workspace::workbench::{self, model::PanelId};
use crate::state::{AppState, Route};
use crate::strings::shortcuts as copy;
use crate::theme::{radius, space};
use crate::ui::Ui;

/// How many workspace rows get a numbered hint: one per numbered shortcut.
const NUMBERED: usize = 9;

/// The workbench tabs a shortcut brings on screen, each with its command.
const TABS: [(PanelId, CommandId); 5] = [
    (PanelId::Changes, CommandId::ShowChanges),
    (PanelId::Files, CommandId::ShowFiles),
    (PanelId::Checks, CommandId::ShowChecks),
    (PanelId::Summary, CommandId::ShowSummary),
    (PanelId::Terminal, CommandId::ToggleTerminal),
];

pub fn view(app: &AppState, ui: &mut Ui) {
    if !app.shell.hints {
        return;
    }
    // The two buttons touch, so their hints go to different sides. In the
    // sidebar's row the toggle follows Forward; in the toolbar it comes
    // before Back.
    let (back, forward) = if app.shell.sidebar.is_open() {
        (Side::Left, Side::Bottom)
    } else {
        (Side::Bottom, Side::Right)
    };
    let mut targets = vec![
        ("nav-back".to_owned(), CommandId::NavigateBack, back),
        (
            "nav-forward".to_owned(),
            CommandId::NavigateForward,
            forward,
        ),
    ];
    if app.shell.sidebar.is_open() {
        targets.push((
            "sidebar-search".to_owned(),
            CommandId::FilterSidebar,
            Side::Right,
        ));
        targets.push((
            "page-settings".to_owned(),
            CommandId::GoToSettings,
            Side::Right,
        ));
        targets.extend(numbered_workspaces(app));
    }
    targets.extend(workbench_tabs(app));
    for (anchor, command, side) in targets {
        if let Some(hint) = hint(app, ui, &anchor, command, side) {
            ui.overlays.push(hint);
        }
    }
}

/// The first nine workspaces, as long as their rows are on screen.
fn numbered_workspaces(app: &AppState) -> Vec<(String, CommandId, Side)> {
    let folded = &app.prefs.view(&app.daemon.identity()).collapsed_sections;
    commands::workspace_order(app)
        .into_iter()
        .take(NUMBERED)
        .enumerate()
        .filter_map(|(slot, name)| {
            let repository = app.inventory.workspace(&name)?.repository.clone();
            let command = CommandId::for_workspace_slot(slot)?;
            (!folded.contains(&format!("repository-{repository}")))
                .then(|| (format!("workspace-{name}"), command, Side::Right))
        })
        .collect()
}

/// The tabs of the workspace on show that have a shortcut. A tab is only
/// hinted while it is drawn: its panel is in the layout and its group is
/// not folded away.
fn workbench_tabs(app: &AppState) -> Vec<(String, CommandId, Side)> {
    if !matches!(app.nav.current(), Route::Workspace { .. }) || workbench::workspace(app).is_none()
    {
        return Vec::new();
    }
    let layout = &workbench::active(app).layout;
    TABS.iter()
        .filter_map(|&(panel, command)| {
            let leaf = layout.leaf_of(panel).filter(|leaf| !leaf.collapsed)?;
            // The terminal on show has no tab of its own to point at; its
            // shortcut folds the dock, so the hint sits by the button that
            // does the same.
            let docked = panel == PanelId::Terminal && leaf.active_panel() == Some(panel);
            Some(if docked {
                ("dock-toggle".to_owned(), command, Side::Left)
            } else {
                (format!("tab-{}", panel.id()), command, Side::Bottom)
            })
        })
        .collect()
}

fn hint(app: &AppState, ui: &Ui, anchor: &str, command: CommandId, side: Side) -> Option<El> {
    let keymap = &app.prefs.keymap;
    let keys = commands::keymap::keycaps(keymap, command)?;
    let spoken = commands::keymap::label(keymap, command)?;
    Some(
        row()
            .key(format!("hint-{}", command.id()))
            .role("note")
            .label(copy::hint(command.spec().label, &spoken))
            .padding(space::HAIR)
            .radius(radius::SM)
            .fill(ui.theme.surface.overlay.into())
            .child(Keybind::new(&keys).build(&ui.kit))
            .anchored(anchor.to_owned(), side, Align::Center, space::XS),
    )
}
