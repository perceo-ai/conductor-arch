//! The control that picks which changes the panel lists.
//!
//! A stand-in built straight on rune-kit's select.
//! replace with WP-02 `ui::Select` (compact look); the options and what a
//! choice does stay as they are.

use rune::{El, Tx};
use rune_kit::{Select, SelectOption};

use super::model::scope_options;
use super::{Msg, Panel, update};
use crate::state::AppState;
use crate::strings::changes as copy;
use crate::ui::Ui;

pub fn view(ui: &mut Ui, workspace: &str, panel: &Panel) -> El {
    let options = scope_options(panel);
    // The select names its options by id; a position in the list is the
    // only one a scope needs, so no second spelling of a scope exists.
    let current = options
        .iter()
        .position(|option| option.scope == panel.scope)
        .map(|index| index.to_string());
    let entries = options.iter().enumerate().map(|(index, option)| {
        let entry = SelectOption::new(index.to_string(), option.label.clone());
        match option.group {
            Some(group) => entry.group(group),
            None => entry,
        }
    });
    let opener = workspace.to_owned();
    let chooser = workspace.to_owned();
    let scopes: Vec<_> = options.iter().map(|option| option.scope.clone()).collect();
    Select::options("changes-scope", entries)
        .label(copy::SCOPE)
        .help(copy::SCOPE)
        .current(current.as_deref())
        // The control says "Commit c7fec7f"; the subject, which can be
        // longer than the panel is wide, is in the list.
        .current_label(Some(copy::scope(&panel.scope)))
        .open_state(&panel.picker, move |app: &mut AppState| {
            &mut app.screens.workspace.changes.panel_mut(&opener).picker
        })
        .on_choose(move |app: &mut AppState, id: &str, _: &mut Tx| {
            let chosen = id.parse::<usize>().ok().and_then(|index| scopes.get(index));
            if let Some(scope) = chosen {
                update(
                    app,
                    Msg::ChooseScope {
                        workspace: chooser.clone(),
                        scope: scope.clone(),
                    },
                );
            }
        })
        .build(&ui.kit, &mut ui.overlays)
}
