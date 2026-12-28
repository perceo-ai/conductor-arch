//! The Checks panel: the review decision, the pull request's checks, and
//! the branch's workflow runs.

use rune::{El, Tx, col, row};
use rune_kit::{Button, ButtonVariant};

use super::rows::{self, Row};
use super::state::{Entry, Loaded, Panel};
use super::update::{Msg, update};
use super::{failure, model, review};
use crate::domain::pull_request::{Outcome, Readiness, SHOWN_RUNS, run_outcome};
use crate::os;
use crate::state::AppState;
use crate::strings::connection::RETRY;
use crate::strings::pull_request::checks as copy;
use crate::strings::pull_request::tally;
use crate::theme::{space, typography};
use crate::ui::{self, StatusTone, Ui, icons};
use crate::ui::ScrollFaded as _;

pub fn view(app: &AppState, ui: &Ui, workspace: &str) -> El {
    let theme = &ui.theme;
    let empty = Entry::default();
    let entry = model::entry(app, workspace).unwrap_or(&empty);
    let has_pull_request = app
        .inventory
        .workspace(workspace)
        .is_some_and(|facts| facts.pull_request.is_some());

    let name = workspace.to_owned();
    let reload = ui::icon_button(&icons::REFRESH, copy::RELOAD)
        .on_press(move |app: &mut AppState| update(app, Msg::ReloadPanel(name.clone())))
        .build(&ui.kit)
        .key("checks-reload");
    let header = row()
        .w_full()
        .items_center()
        .gap(space::MD)
        .child(
            ui::label(copy::PANEL, typography::HEADING, theme.text.heading)
                .role("heading")
                .grow(1.0),
        )
        .child(reload)
        .child(review::button(app, ui, workspace));

    let body = if nothing_to_show(entry, has_pull_request) {
        ui::empty_state(ui, &icons::CIRCLE_DASHED, copy::EMPTY, copy::EMPTY_DETAIL)
            .key("checks-empty")
    } else {
        col()
            .w_full()
            .gap(space::XL)
            .child(review_section(app, ui, workspace, entry, has_pull_request))
            .child(checks_section(ui, workspace, entry))
            .child(runs_section(ui, workspace, &entry.panel))
    };
    col()
        .w_full()
        .h_full()
        .padding(space::LG)
        .gap(space::LG)
        .child(header)
        .child(
            col()
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll_faded()
                .child(body)
                .key("checks-scroll"),
        )
        .role("region")
        .label(copy::PANEL)
        .key("checks-panel")
}

/// No pull request, and every list came back with nothing in it.
fn nothing_to_show(entry: &Entry, has_pull_request: bool) -> bool {
    let panel = &entry.panel;
    let settled = |loading: bool, problem: Option<&String>| !loading && problem.is_none();
    !has_pull_request
        && settled(panel.runs.loading, panel.runs.problem.as_ref())
        && settled(panel.configured.loading, panel.configured.problem.as_ref())
        && panel.runs.value.as_ref().is_none_or(|runs| runs.runs.is_empty())
        && panel.configured.value.as_ref().is_none_or(Vec::is_empty)
}

fn section(ui: &Ui, title: &str, key: &'static str, body: Vec<El>) -> El {
    col()
        .w_full()
        .gap(space::XS)
        .child(
            ui::label(title, typography::OVERLINE, ui.theme.text.label)
                .role("heading")
                .pb(space::XS),
        )
        .child(col().w_full().children(body).role("list").label(title))
        .key(key)
}

fn review_section(app: &AppState, ui: &Ui, workspace: &str, entry: &Entry, has_pull_request: bool) -> El {
    let readiness = entry.panel.readiness.value.as_ref();
    let decision = readiness.map(|readiness| &readiness.review);
    let (tone, words) = match decision {
        Some(decision) => (review_tone(decision), copy::review(decision, has_pull_request)),
        None if has_pull_request => (StatusTone::Neutral, copy::WAITING_FOR_REVIEW.to_owned()),
        None => (StatusTone::Neutral, copy::NO_PULL_REQUEST.to_owned()),
    };
    // The pull request itself is one press from what GitHub decided.
    let open = model::pull_request_url(app, workspace).map(|url| {
        let url = url.to_owned();
        ui::icon_button(&icons::EXTERNAL, crate::strings::workspace::OPEN_PULL_REQUEST)
            .on_press(move |app: &mut AppState, tx: &mut Tx| os::open::open_url(app, tx, &url))
            .build(&ui.kit)
            .key("checks-open-pull-request")
    });
    let pill = row()
        .w_full()
        .items_center()
        .gap(space::MD)
        .child(row().grow(1.0).child(ui::status_pill(ui, tone, &words)))
        .children(open)
        .key("checks-review-decision");
    section(ui, copy::REVIEW_SECTION, "checks-review", vec![pill])
}

fn review_tone(decision: &crate::domain::pull_request::ReviewDecision) -> StatusTone {
    use crate::domain::pull_request::ReviewDecision as Decision;
    match decision {
        Decision::Approved => StatusTone::Success,
        Decision::ChangesRequested => StatusTone::Danger,
        Decision::ReviewRequired => StatusTone::Warning,
        Decision::Undecided | Decision::Other(_) => StatusTone::Neutral,
    }
}

/// The pull request's checks as GitHub reports them. Before there are any,
/// the checks the repository has set up, so the list is not just empty.
fn checks_section(ui: &Ui, workspace: &str, entry: &Entry) -> El {
    let panel = &entry.panel;
    let mut body = Vec::new();
    let counts = entry.summary.as_ref().and_then(|summary| summary.counts);
    if let Some(words) = counts.map(tally).filter(|words| !words.is_empty()) {
        body.push(rows::note(ui, &words, "checks-tally"));
    }
    let reported = panel
        .readiness
        .value
        .as_ref()
        .map_or(&[][..], |readiness: &Readiness| &readiness.checks);
    for (index, check) in reported.iter().enumerate() {
        let result = copy::outcome(check.outcome, &check.status);
        body.extend(failure::with_explanation(
            ui,
            Row {
                key: format!("check-{index}"),
                name: &check.name,
                detail: None,
                outcome: check.outcome,
                result,
                link: check
                    .link
                    .as_deref()
                    .map(|link| (link, copy::open_check(&check.name))),
            },
            workspace,
            panel,
        ));
    }
    if reported.is_empty() {
        let configured = panel.configured.value.as_deref().unwrap_or_default();
        for check in configured {
            body.push(rows::view(
                ui,
                Row {
                    key: format!("configured-{}", check.key),
                    name: &check.label,
                    detail: None,
                    outcome: Outcome::Unknown,
                    result: copy::CONFIGURED.to_owned(),
                    link: None,
                },
                Vec::new(),
            ));
        }
        if configured.is_empty() && !panel.readiness.loading && !panel.configured.loading {
            body.push(rows::note(ui, copy::NO_CHECKS, "checks-none"));
        }
    }
    let loading = panel.readiness.loading || panel.configured.loading;
    if loading && reported.is_empty() {
        body.push(rows::note(ui, copy::LOADING_CHECKS, "checks-loading"));
    }
    let problem = panel
        .readiness
        .problem
        .as_ref()
        .or(panel.configured.problem.as_ref());
    if let Some(problem) = problem {
        body.push(failed(ui, workspace, copy::CHECKS_NOT_LOADED, problem, "checks-failed"));
    }
    section(ui, copy::CHECKS_SECTION, "checks-checks", body)
}

fn runs_section(ui: &Ui, workspace: &str, panel: &Panel) -> El {
    let Loaded {
        value,
        loading,
        problem,
    } = &panel.runs;
    let mut body = Vec::new();
    match value {
        Some(summary) if summary.unavailable.is_some() => {
            body.push(rows::note(ui, copy::RUNS_UNAVAILABLE, "runs-unavailable"));
        }
        Some(summary) if summary.runs.is_empty() => {
            body.push(rows::note(ui, copy::NO_RUNS, "runs-none"));
        }
        Some(summary) => {
            for (index, run) in summary.runs.iter().take(SHOWN_RUNS).enumerate() {
                let outcome = run_outcome(run);
                let status = if run.conclusion.is_empty() {
                    &run.status
                } else {
                    &run.conclusion
                };
                body.extend(failure::with_explanation(
                    ui,
                    Row {
                        key: format!("run-{index}"),
                        name: &run.name,
                        detail: Some(copy::run_number(run.number)),
                        outcome,
                        result: copy::outcome(outcome, status),
                        link: Some(&run.url)
                            .filter(|url| !url.is_empty())
                            .map(|url| (url.as_str(), copy::open_run(&run.name))),
                    },
                    workspace,
                    panel,
                ));
            }
        }
        None if *loading => body.push(rows::note(ui, copy::LOADING_RUNS, "runs-loading")),
        None => {}
    }
    if let Some(problem) = problem {
        body.push(failed(ui, workspace, copy::RUNS_NOT_LOADED, problem, "runs-failed"));
    }
    section(ui, copy::RUNS_SECTION, "checks-runs", body)
}

/// A list that could not be read: what failed, why, and a way to try again.
fn failed(ui: &Ui, workspace: &str, what: &str, why: &str, key: &'static str) -> El {
    let theme = &ui.theme;
    let name = workspace.to_owned();
    let retry = Button::new(RETRY)
        .variant(ButtonVariant::Neutral)
        .on_press(move |app: &mut AppState| update(app, Msg::ReloadPanel(name.clone())))
        .build(&ui.kit)
        .key(format!("{key}-retry"));
    col()
        .w_full()
        .gap(space::SM)
        .py(space::SM)
        .child(ui::label(what, typography::SMALL, theme.status.error).wrap())
        .child(ui::label(why, typography::SMALL, theme.text.label).wrap())
        .child(row().child(retry))
        .role("alert")
        .key(key)
}
