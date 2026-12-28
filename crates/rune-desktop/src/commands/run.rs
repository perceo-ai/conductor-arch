//! Running a command: whether it can run now, asking first when it should,
//! and doing it.
//!
//! Commands the shell owns are handled here. Every other command belongs to
//! the screen that is showing, through `Screen::can_run` and
//! `Screen::run_command`; until a screen answers for one it is unavailable,
//! so the palette does not offer it and its shortcut does nothing.

use rune::{El, Tx};

use super::{COMMANDS, CommandId, actions, workspace as places};
use crate::domain::workspace::PullRequestState;
use crate::domain::{Lifecycle, WorkspaceFacts};
use crate::screens::{self, archductor};
use crate::shell::sidebar::model::{SidebarInput, SidebarModel};
use crate::shell::{palette, shortcuts};
use crate::state::{AppState, Route};
use crate::strings::commands as copy;
use crate::ui::archive;
use crate::update::{Msg, update};

/// What a confirmation asks, in words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Confirmation {
    pub title: String,
    pub detail: &'static str,
    /// The label of the button that goes ahead.
    pub action: &'static str,
}

/// Register every command on the window's root element, so a shortcut
/// pressed anywhere reaches it. An element nearer the focus that registers
/// the same command id is asked first.
#[must_use]
pub fn attach(root: El) -> El {
    COMMANDS.iter().fold(root, |root, command| {
        let id = command.id;
        root.on_action_id(id.id(), move |app: &mut AppState, tx: &mut Tx| {
            // Declining passes the key on to the text field.
            let typing = tx.text_focused() && !id.spec().while_typing;
            !typing && invoke(app, tx, id)
        })
    })
}

/// Run `id` if it can run now: at once, or after the person confirms.
/// Returns whether anything happened.
pub fn invoke(app: &mut AppState, tx: &mut Tx, id: CommandId) -> bool {
    if !available(app, id) {
        return false;
    }
    if id.spec().confirms {
        app.shell.confirming = Some(id);
    } else {
        perform(app, tx, id);
    }
    true
}

/// What the open confirmation asks, when one is open.
#[must_use]
pub fn confirmation(app: &AppState) -> Option<Confirmation> {
    let id = app.shell.confirming?;
    let workspace = current_workspace(app)?;
    let (title, detail, action) = match id {
        CommandId::MergePullRequest => (
            copy::merge_title(workspace.pull_request?.number),
            copy::MERGE_DETAIL,
            copy::MERGE_ACTION,
        ),
        CommandId::PushBranch => (
            copy::push_title(&workspace.branch),
            copy::PUSH_DETAIL,
            copy::PUSH_ACTION,
        ),
        _ => return None,
    };
    Some(Confirmation {
        title,
        detail,
        action,
    })
}

/// The person said yes: run the command that was waiting.
pub fn confirm(app: &mut AppState, tx: &mut Tx) {
    if let Some(id) = app.shell.confirming.take()
        && available(app, id)
    {
        perform(app, tx, id);
    }
}

/// The person said no.
pub fn cancel_confirmation(app: &mut AppState) {
    app.shell.confirming = None;
}

/// Whether `id` can run right now.
#[must_use]
pub fn available(app: &AppState, id: CommandId) -> bool {
    use CommandId as Id;
    let workspace = current_workspace(app);
    match id {
        Id::OpenPalette
        | Id::ShowShortcuts
        | Id::GoToDashboard
        | Id::GoToAttention
        | Id::GoToHistory
        | Id::GoToAchievements
        | Id::GoToUsage
        | Id::GoToSettings
        | Id::ToggleSidebar
        | Id::FilterSidebar
        | Id::NewArchductor
        | Id::NextWaitingChat
        | Id::SwitchTheme
        | Id::NextAccent => true,
        Id::NavigateBack => app.nav.can_go_back(),
        Id::NavigateForward => app.nav.can_go_forward(),
        Id::NextWorkspace | Id::PreviousWorkspace => !workspace_order(app).is_empty(),
        Id::ArchiveWorkspace | Id::PushBranch => workspace.is_some(),
        Id::CreatePullRequest => workspace.is_some_and(|workspace| {
            workspace.pull_request.is_none()
                && (workspace.commits_ahead > 0 || workspace.has_diff())
        }),
        Id::RefreshPullRequest => {
            workspace.is_some_and(|workspace| workspace.pull_request.is_some())
        }
        Id::MergePullRequest => workspace
            .and_then(|workspace| workspace.pull_request)
            .is_some_and(|pull_request| pull_request.state == PullRequestState::Open),
        _ => match id.workspace_slot() {
            Some(slot) => workspace_order(app).get(slot).is_some(),
            None => {
                places::available(app, workspace, id).unwrap_or_else(|| screens::can_run(app, id))
            }
        },
    }
}

fn perform(app: &mut AppState, tx: &mut Tx, id: CommandId) {
    use CommandId as Id;
    match id {
        Id::OpenPalette => palette::toggle(app, tx),
        Id::ShowShortcuts => shortcuts::toggle(app),
        Id::NavigateBack => update(app, Msg::Back),
        Id::NavigateForward => update(app, Msg::Forward),
        Id::GoToDashboard => update(app, Msg::Navigate(Route::Dashboard)),
        Id::GoToAttention => update(app, Msg::Navigate(Route::Attention)),
        Id::GoToHistory => update(app, Msg::Navigate(Route::History)),
        Id::GoToAchievements => update(app, Msg::Navigate(Route::Achievements)),
        Id::GoToUsage => update(app, Msg::Navigate(Route::Usage)),
        Id::GoToSettings => update(app, Msg::Navigate(Route::Settings)),
        Id::NextWorkspace => step_workspace(app, 1),
        Id::PreviousWorkspace => step_workspace(app, -1),
        Id::NextWaitingChat => screens::workspace::alerts::go_to_next(app),
        Id::ToggleSidebar => update(app, Msg::ToggleSidebar),
        Id::NewArchductor => {
            // No opener: the palette or the menu bar asked, and both are gone.
            archductor::update(app, archductor::Msg::OpenCreate { opener: None });
        }
        Id::SwitchTheme => screens::settings::next_theme(app),
        Id::NextAccent => screens::settings::next_accent(app),
        // Named for the sidebar filter it once focused; saved shortcuts
        // are kept by that name. It opens the search the sidebar's Search
        // row opens.
        Id::FilterSidebar => palette::open(app, tx),
        Id::ArchiveWorkspace => {
            if let Some(name) = current_workspace(app).map(|workspace| workspace.name.clone()) {
                archive::archive(app, &name, None);
            }
        }
        Id::CreatePullRequest | Id::RefreshPullRequest | Id::MergePullRequest | Id::PushBranch => {
            if let Some(workspace) = current_workspace(app) {
                actions::run(app, id, workspace.name.clone());
            }
        }
        _ => {
            if let Some(slot) = id.workspace_slot() {
                if let Some(name) = workspace_order(app).into_iter().nth(slot) {
                    update(app, Msg::Navigate(Route::Workspace { name }));
                }
            } else {
                let workspace = current_workspace(app).cloned();
                if !places::perform(app, tx, workspace, id) {
                    screens::run_command(app, id, tx);
                }
            }
        }
    }
}

/// The workspace on screen, when it is one the sidebar lists.
fn current_workspace(app: &AppState) -> Option<&WorkspaceFacts> {
    app.inventory
        .workspace(app.nav.workspace()?)
        .filter(|workspace| Lifecycle::in_sidebar(workspace.lifecycle))
}

/// Workspace names in sidebar order: what "next workspace" and the
/// numbered shortcuts walk.
#[must_use]
pub fn workspace_order(app: &AppState) -> Vec<String> {
    SidebarModel::build(SidebarInput {
        inventory: &app.inventory,
        route: app.nav.current(),
        pinned: &app.prefs.view(&app.daemon.identity()).pinned_workspaces,
    })
    .workspace_order()
    .map(str::to_owned)
    .collect()
}

/// Go `step` workspaces down the sidebar (up when negative), wrapping. From
/// a page that is not a workspace, down starts at the top and up at the
/// bottom.
fn step_workspace(app: &mut AppState, step: isize) {
    let order = workspace_order(app);
    let Ok(count) = isize::try_from(order.len()) else {
        return;
    };
    if count == 0 {
        return;
    }
    let current = app
        .nav
        .workspace()
        .and_then(|name| order.iter().position(|have| have == name))
        .and_then(|index| isize::try_from(index).ok());
    let next = match current {
        Some(index) => (index + step).rem_euclid(count),
        None if step > 0 => 0,
        None => count - 1,
    };
    let name = usize::try_from(next)
        .ok()
        .and_then(|index| order.into_iter().nth(index));
    if let Some(name) = name {
        update(app, Msg::Navigate(Route::Workspace { name }));
    }
}
