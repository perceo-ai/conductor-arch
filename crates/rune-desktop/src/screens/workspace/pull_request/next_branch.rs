//! Going on in the same workspace after its pull request was merged: a new
//! branch from the latest base, with the chats kept. The service does the
//! git work, not the agent, so the workspace is ready at once.

use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse};
use rune::El;
use rune_kit::{Button, ButtonVariant};

use super::state::Asking;
use super::update::{Msg, entry_mut, read_summary, state, update};
use crate::daemon::DaemonError;
use crate::expect_response;
use crate::state::AppState;
use crate::strings::pull_request as copy;
use crate::ui::Ui;
use crate::ui::overlay;
use crate::ui::toast::Toast;

/// The strip's button once the pull request is merged.
pub(super) fn button(ui: &Ui, workspace: &str, asking: Option<Asking>) -> El {
    let built = match asking {
        Some(Asking::NewBranch) => Button::new(copy::CONTINUING)
            .variant(ButtonVariant::Loading)
            .aria_disabled(true)
            .help(copy::CONTINUE_HELP),
        Some(Asking::Strip(_) | Asking::Review | Asking::Step | Asking::Ship) => Button::new(copy::CONTINUE)
            .variant(ButtonVariant::Neutral)
            .aria_disabled(true)
            .help(copy::ALREADY_ASKING),
        None => {
            let name = workspace.to_owned();
            Button::new(copy::CONTINUE)
                .variant(ButtonVariant::Neutral)
                .help(copy::CONTINUE_HELP)
                .on_press(move |app: &mut AppState| update(app, Msg::Continue(name.clone())))
        }
    };
    built.build(&ui.kit).key("pull-request-continue")
}

/// Ask the service for the new branch.
pub(super) fn start(app: &mut AppState, workspace: String) {
    let Some(old) = app.inventory.workspace(&workspace) else {
        return;
    };
    let old = old.branch.clone();
    let entry = state(app).ensure(&workspace);
    if entry.asking.is_some() {
        return;
    }
    entry.asking = Some(Asking::NewBranch);
    let request = ArchcarRequest::ContinueOnNewBranch {
        workspace: workspace.clone(),
        branch: None,
    };
    app.daemon.request(request, move |app, response| {
        let done = response.and_then(|response| {
            expect_response!(response, ArchcarResponse::WorkspaceUpdated { name } => name)
        });
        if let Some(entry) = entry_mut(app, &workspace) {
            entry.asking = None;
        }
        match done {
            Ok(_) => {
                read_summary(app, &workspace);
                let toast = Toast::success(copy::CONTINUED).detail(&copy::old_branch_kept(&old));
                overlay::toast(app, toast);
            }
            Err(DaemonError::Superseded) => {}
            Err(error) => {
                let toast = Toast::error(copy::NOT_CONTINUED).detail(&error.to_string());
                overlay::toast(app, toast);
            }
        }
    });
}
