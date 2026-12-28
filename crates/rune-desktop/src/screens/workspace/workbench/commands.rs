//! The commands the workbench answers for: the shortcuts, palette entries
//! and menu items that show a panel or change the layout.

use super::model::PanelId;
use super::state;
use super::update::{Msg, update};
use crate::commands::CommandId;
use crate::screens::workspace::{search, terminal};
use crate::state::AppState;
use rune::Tx;

/// The panel a "show" command brings on screen.
const fn revealed(command: CommandId) -> Option<PanelId> {
    match command {
        CommandId::ShowChanges => Some(PanelId::Changes),
        // The search is at the top of the Files panel.
        CommandId::ShowFiles | CommandId::ShowSearch => Some(PanelId::Files),
        CommandId::ShowChecks => Some(PanelId::Checks),
        CommandId::ShowSummary => Some(PanelId::Summary),
        CommandId::ShowTodos => Some(PanelId::Todos),
        CommandId::ShowCheckpoints => Some(PanelId::Checkpoints),
        CommandId::ShowProcesses => Some(PanelId::Processes),
        CommandId::ShowTimeline => Some(PanelId::Timeline),
        CommandId::ShowContext => Some(PanelId::Context),
        _ => None,
    }
}

#[must_use]
pub fn can_run(app: &AppState, command: CommandId) -> bool {
    match command {
        CommandId::EditLayout
        | CommandId::NextPanel
        | CommandId::PreviousPanel
        | CommandId::ToggleTerminal
        | CommandId::SaveLayoutAsNew => true,
        // A built-in is not the person's to rename or delete.
        CommandId::RenameLayout | CommandId::DeleteLayout => !state::active(app).builtin,
        CommandId::SetDefaultLayout => {
            state::workspace(app).is_some()
                && state::repository_default(app) != Some(&state::active(app).id)
        }
        CommandId::ToggleRightPanel => state::active(app).layout.side_leaf().is_some(),
        other => revealed(other).is_some(),
    }
}

pub fn run(app: &mut AppState, command: CommandId, tx: &mut Tx) {
    let msg = match command {
        CommandId::EditLayout => Msg::Edit(!app.screens.workspace.workbench.editing()),
        CommandId::NextPanel => Msg::Cycle { forward: true },
        CommandId::PreviousPanel => Msg::Cycle { forward: false },
        CommandId::ToggleRightPanel => Msg::ToggleSide,
        CommandId::SaveLayoutAsNew => Msg::AskSaveCopy,
        CommandId::RenameLayout => Msg::AskRename,
        CommandId::DeleteLayout => Msg::AskDelete,
        CommandId::SetDefaultLayout => Msg::SetRepositoryDefault,
        CommandId::ToggleTerminal => return toggle_terminal(app),
        other => match revealed(other) {
            Some(panel) => {
                update(app, Msg::Reveal(panel));
                if command == CommandId::ShowSearch {
                    search::open(app, tx);
                    return;
                }
                // The keyboard goes where the eye was sent: to the panel's
                // tab, one Tab key away from what is in it.
                tx.focus(format!("tab-{}", panel.id()), true);
                return;
            }
            None => return,
        },
    };
    update(app, msg);
}

/// Bring the terminal on screen when it is hidden, collapsed or folded to
/// its bar; fold it to its bar when it is showing.
fn toggle_terminal(app: &mut AppState) {
    let showing = state::active(app)
        .layout
        .leaf_of(PanelId::Terminal)
        .is_some_and(|leaf| !leaf.collapsed && leaf.active_panel() == Some(PanelId::Terminal));
    let open = app.prefs.window.terminal_dock_open;
    if !showing {
        update(app, Msg::Reveal(PanelId::Terminal));
    }
    terminal::update(app, terminal::Msg::SetExpanded(!(showing && open)));
}
