//! The cards that say more about a row: shown when the pointer rests on it
//! or the keyboard reaches it.

use rune::{El, col, row};

use super::marks::Mark;
use crate::daemon::DaemonId;
use crate::domain::WorkspaceFacts;
use crate::screens::workspace::alerts;
use crate::state::AppState;
use crate::strings::sidebar as rows;
use crate::strings::sidebar_peeks as copy;
use crate::theme::{space, typography};
use crate::ui::{self, StatusTone, Ui, label};

/// What a workspace is doing, beyond what fits in its row.
pub fn workspace(app: &AppState, ui: &Ui, name: &str) -> El {
    let Some(facts) = app.inventory.workspace(name) else {
        return col();
    };
    let theme = &ui.theme;
    let state = crate::domain::GitState::of(facts);
    let pull_request = facts.pull_request.as_ref().map_or_else(
        || copy::NONE.to_owned(),
        |pull| copy::pull_request(pull.number, pull.state),
    );
    card()
        .child(label(
            &crate::domain::text::workspace_title(&facts.name),
            typography::HEADING,
            theme.text.heading,
        ))
        .child(label(
            &facts.repository,
            typography::SMALL,
            theme.text.label,
        ))
        .children(pills(ui, facts))
        .children(asked(app, ui, facts))
        .child(
            row()
                .w_full()
                .items_center()
                .gap(space::SM)
                .child(ui::git_glyph(theme, state.kind))
                .child(label(&rows::git_state(state), typography::SMALL, theme.text.body).wrap()),
        )
        .child(fact(ui, copy::BRANCH, &facts.branch))
        .child(fact(
            ui,
            copy::CHANGES,
            &copy::changes(facts.changed_files, facts.additions, facts.deletions),
        ))
        .child(fact(
            ui,
            copy::AGENTS,
            &copy::agents(facts.activity.map_or(0, |activity| activity.agent_sessions)),
        ))
        .child(fact(
            ui,
            copy::TASKS,
            &copy::tasks(facts.open_tasks, facts.blocked_tasks),
        ))
        .child(fact(ui, copy::PULL_REQUEST, &pull_request))
}

/// Where a repository lives and how much is going on in it.
pub fn repository(app: &AppState, ui: &Ui, name: &str) -> El {
    let Some(facts) = app
        .inventory
        .repositories()
        .iter()
        .find(|repository| repository.name == name)
    else {
        return col();
    };
    let theme = &ui.theme;
    card()
        .child(label(&facts.name, typography::HEADING, theme.text.heading))
        .child(fact(ui, copy::DEFAULT_BRANCH, &facts.default_branch))
        .child(fact(
            ui,
            copy::WORKSPACES,
            &copy::workspace_counts(facts.active_workspaces, facts.total_workspaces),
        ))
        .child(fact(
            ui,
            copy::REMOTE,
            facts.remote_url.as_deref().unwrap_or(copy::NONE),
        ))
        .child(fact(ui, copy::FOLDER, &facts.root_path))
}

/// Which machine the app is showing and how it reaches it.
pub fn machine(app: &AppState, ui: &Ui) -> El {
    let theme = &ui.theme;
    let current = app.daemon.identity();
    let saved = app
        .shell
        .sidebar_state
        .machines
        .iter()
        .find(|machine| current == DaemonId::Saved(machine.id.clone()));
    // A saved machine missing from an unreadable list is still remote: say
    // the address is unknown rather than claim this computer.
    let connection = match saved {
        Some(machine) => machine.address.as_str(),
        None if current.is_local() => copy::ON_THIS_COMPUTER,
        None => copy::CONNECTION_UNKNOWN,
    };
    let place = if app.daemon.is_remote() {
        copy::REMOTE_MACHINE
    } else {
        copy::THIS_COMPUTER
    };
    card()
        .child(label(
            &app.daemon.label(),
            typography::HEADING,
            theme.text.heading,
        ))
        .child(fact(ui, copy::CONNECTION, connection))
        .child(fact(ui, copy::PLACE, place))
}

fn card() -> El {
    col().w_full().padding(space::LG).gap(space::SM)
}

/// The pills at the top of a workspace card: what wants attention now.
fn pills(ui: &Ui, facts: &WorkspaceFacts) -> Option<El> {
    let waiting = Mark::of(
        facts.awaiting_input,
        facts.waiting.map(|waiting| waiting.kind),
    )
    .map(|mark| ui::status_pill_with(ui, StatusTone::Warning, mark.glyph(), mark.word()));
    let active = facts
        .at_work()
        .then(|| ui::status_pill(ui, StatusTone::Active, copy::ACTIVE));
    let pills: Vec<El> = waiting.into_iter().chain(active).collect();
    (!pills.is_empty()).then(|| row().items_center().gap(space::SM).children(pills))
}

/// The question, the plan's title or the command an agent waits on.
fn asked(app: &AppState, ui: &Ui, facts: &WorkspaceFacts) -> Option<El> {
    let words = alerts::asked_in(app, facts)?;
    Some(
        label(words, typography::BODY, ui.theme.text.heading)
            .wrap()
            .key("peek-asked"),
    )
}

/// One named fact: its name, quietly, above the value.
fn fact(ui: &Ui, name: &str, value: &str) -> El {
    let theme = &ui.theme;
    col()
        .w_full()
        .gap(space::HAIR)
        .child(label(name, typography::CAPTION, theme.text.faint))
        .child(label(value, typography::SMALL, theme.text.body).wrap())
}

#[cfg(test)]
mod tests;
