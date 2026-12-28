//! What a person can do about a check that did not pass, without leaving the
//! app: see why, and run it again. Only for checks GitHub Actions runs; the
//! others have no log or run to ask for.

use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse};
use archductor_core::check_failure::{ActionsJob, CheckFailure};
use rune::{El, ScrollSpec, col, row};

use super::panel;
use super::state::{Loaded, Panel};
use super::update::{Msg, entry_mut, state, sync_with_github, update};
use super::rows;
use crate::daemon::DaemonError;
use crate::domain::pull_request::Outcome;
use crate::expect_response;
use crate::state::AppState;
use crate::strings::pull_request::checks as copy;
use crate::theme::{radius, size, space, typography};
use crate::ui::overlay;
use crate::ui::toast::Toast;
use crate::ui::{self, Ui, icons};

/// The job behind a row, when there is something to explain or run again.
pub(super) fn job(outcome: Outcome, link: Option<&str>) -> Option<ActionsJob> {
    let stopped = matches!(outcome, Outcome::Failed | Outcome::Cancelled);
    link.filter(|_| stopped).and_then(ActionsJob::from_url)
}

/// The two buttons on such a row.
pub(super) fn buttons(ui: &Ui, workspace: &str, key: &str, name: &str, job: ActionsJob, panel: &Panel) -> Vec<El> {
    let (ours, theirs) = (workspace.to_owned(), workspace.to_owned());
    let shown = panel.explained(job).is_some();
    let (glyph, label) = if shown {
        (&icons::CHEVRON_UP, copy::hide_why(name))
    } else {
        (&icons::FILE_TEXT, copy::show_why(name))
    };
    let why = ui::icon_button(glyph, &label)
        .on_press(move |app: &mut AppState| update(app, Msg::Explain(ours.clone(), job)))
        .build(&ui.kit)
        .key(format!("{key}-why"));
    let again = ui::icon_button(&icons::REFRESH, &copy::run_again(name))
        .aria_disabled(panel.rerunning.contains(&job))
        .on_press(move |app: &mut AppState| update(app, Msg::Rerun(theirs.clone(), job)))
        .build(&ui.kit)
        .key(format!("{key}-rerun"));
    vec![why, again]
}

/// What is known about the failure, under its row.
pub(super) fn explanation(ui: &Ui, key: &str, name: &str, read: &Loaded<CheckFailure>) -> El {
    let theme = &ui.theme;
    let quiet = |words: &str| ui::label(words, typography::SMALL, theme.text.label).wrap();
    let mut body = Vec::new();
    if let Some(failure) = &read.value {
        for reason in &failure.reasons {
            let words = ui::label(reason, typography::SMALL, theme.status.error);
            body.push(words.wrap().selectable(true));
        }
        let place = copy::stopped_at(failure.step.as_deref(), failure.runner.as_deref());
        body.extend(place.map(|place| quiet(&place)));
        if failure.log.is_empty() {
            body.push(quiet(copy::NO_LOG));
        } else {
            body.push(log(ui, &failure.log).key(format!("{key}-log")));
        }
    } else if read.loading {
        body.push(quiet(copy::LOADING_WHY));
    }
    if let Some(problem) = &read.problem {
        body.push(ui::label(copy::WHY_NOT_LOADED, typography::SMALL, theme.status.error).wrap());
        body.push(quiet(problem));
    }
    col()
        .w_full()
        .gap(space::SM)
        .pb(space::MD)
        .children(body)
        .role("group")
        .label(copy::why(name))
        .key(format!("{key}-explanation"))
}

/// The end of the log, opened at its end: that is where it went wrong.
fn log(ui: &Ui, text: &str) -> El {
    let theme = &ui.theme;
    col()
        .w_full()
        .max_h(size::CHAT_CARD_BODY_MAX)
        .scroll(ScrollSpec { stick_bottom: true })
        .px(space::MD)
        .py(space::MD)
        .radius(radius::MD)
        .fill(theme.surface.code.into())
        .role("group")
        .label(copy::LOG)
        .child(
            row().w_full().child(
                ui::label(text, typography::CODE_SMALL, theme.text.label)
                    .wrap()
                    .selectable(true),
            ),
        )
}

/// A row of the panel, with its buttons and its explanation when it has them.
pub(super) fn with_explanation(ui: &Ui, row: rows::Row<'_>, workspace: &str, panel: &Panel) -> Vec<El> {
    let link = row.link.as_ref().map(|(url, _)| *url);
    let Some(job) = job(row.outcome, link) else {
        return vec![rows::view(ui, row, Vec::new())];
    };
    let (key, name) = (row.key.clone(), row.name);
    let buttons = buttons(ui, workspace, &key, name, job, panel);
    let mut drawn = vec![rows::view(ui, row, buttons)];
    drawn.extend(panel.explained(job).map(|read| explanation(ui, &key, name, read)));
    drawn
}

/// Show why a job did not pass, or put that away again.
pub(super) fn explain(app: &mut AppState, workspace: &str, job: ActionsJob) {
    let panel = &mut state(app).ensure(workspace).panel;
    if panel.explained(job).is_some() {
        panel.explained.retain(|(shown, _)| *shown != job);
        return;
    }
    let mut read = Loaded::default();
    read.start();
    panel.explained.push((job, read));
    let name = workspace.to_owned();
    let request = ArchcarRequest::GetCheckFailure {
        workspace: name.clone(),
        job,
    };
    app.daemon.request(request, move |app, response| {
        let failure = response.and_then(|response| {
            expect_response!(response, ArchcarResponse::CheckFailure { failure, .. } => failure)
        });
        let Some(entry) = entry_mut(app, &name) else {
            return;
        };
        let mut shown = entry.panel.explained.iter_mut();
        // Put away while it was being read.
        if let Some((_, read)) = shown.find(|(shown, _)| *shown == job) {
            read.finish(failure.map_err(|error| error.to_string()));
        }
    });
}

/// Run a job again.
pub(super) fn rerun(app: &mut AppState, workspace: &str, job: ActionsJob) {
    let panel = &mut state(app).ensure(workspace).panel;
    if panel.rerunning.contains(&job) {
        return;
    }
    panel.rerunning.push(job);
    let name = workspace.to_owned();
    let request = ArchcarRequest::RerunCheck {
        workspace: name.clone(),
        job,
    };
    app.daemon.request(request, move |app, response| {
        let done = response.and_then(|response| expect_response!(response, ArchcarResponse::Ack => ()));
        if let Some(entry) = entry_mut(app, &name) {
            entry.panel.rerunning.retain(|asked| *asked != job);
        }
        match done {
            Ok(()) => {
                if let Some(entry) = entry_mut(app, &name) {
                    // Why it failed last time says nothing about this one.
                    entry.panel.explained.retain(|(shown, _)| *shown != job);
                }
                overlay::toast(app, Toast::success(copy::RUNNING_AGAIN));
                panel::load(app, &name);
                sync_with_github(app, &name);
            }
            Err(DaemonError::Superseded) => {}
            Err(error) => {
                let toast = Toast::error(copy::NOT_RUN_AGAIN).detail(&error.to_string());
                overlay::toast(app, toast);
            }
        }
    });
}
