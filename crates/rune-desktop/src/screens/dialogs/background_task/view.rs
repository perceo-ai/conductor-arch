//! How the new-background-task dialog is drawn.

use rune::{El, TextEdit, col};
use rune_kit::{Checkbox, Field};

use super::{Form, Invalid, KEY, Msg, agent, form_mut, update};
use crate::screens::dialogs::form;
use crate::screens::dialogs::picker::Fetch;
use crate::state::AppState;
use crate::strings::composer as composer_copy;
use crate::strings::dialogs::{self as shared, background_task as copy};
use crate::theme::space;
use crate::ui::dialog::{Dialog, DialogWidth};
use crate::ui::{AgentModelSelect, Ui};

fn send(msg: fn() -> Msg) -> impl Fn(&mut AppState) + 'static {
    move |app| update(app, msg())
}

fn task_lens(app: &mut AppState) -> Option<&mut TextEdit> {
    form_mut(app).map(|form| &mut form.task)
}

fn checkbox(
    ui: &Ui,
    key: &str,
    name: &str,
    on: bool,
    on_toggle: impl Fn(&mut AppState) + 'static,
) -> El {
    Checkbox::new(on)
        .label(name)
        .wrap()
        .on_toggle(on_toggle)
        .build(&ui.kit)
        .key(key)
}

pub fn view(app: &AppState, form: &Form, opener: Option<&str>, ui: &mut Ui) {
    if !app.overlays.is_open(KEY) {
        return;
    }
    let task = form::text_area(
        ui,
        "background-task-task",
        copy::TASK,
        &form.task,
        copy::TASK_PLACEHOLDER,
        copy::TASK_HELP,
        (form.invalid == Some(Invalid::Task)).then_some(copy::TASK_NEEDED),
        task_lens,
    );
    let body = col()
        .w_full()
        .gap(space::LG)
        .child(task)
        .children(agents(app, form, ui))
        .child(after(form, ui));
    let body = match form.submit.error() {
        Some(reason) => body.child(form::failure(ui, "background-task-failure", reason)),
        None => body,
    };
    let dialog = Dialog::new(KEY, copy::TITLE)
        .description(&copy::detail(&form.repository))
        .width(DialogWidth::Wide)
        .scrollable()
        .child(body)
        .action(form::cancel(ui, KEY))
        .action(form::primary(
            ui,
            KEY,
            copy::START,
            copy::STARTING,
            &form.submit,
            send(|| Msg::Submit),
        ));
    match opener {
        Some(opener) => dialog.opener(opener),
        None => dialog,
    }
    .build(app, ui);
}

/// The agent that runs the task, and a checkbox for each other one that
/// could run it too.
fn agents(app: &AppState, form: &Form, ui: &mut Ui) -> Vec<El> {
    let list = &app.screens.dialogs.agents;
    match &list.fetch {
        Fetch::Idle | Fetch::Loading => {
            return vec![form::note(ui, "background-task-agents", shared::LOADING_AGENTS)];
        }
        Fetch::Failed(reason) => return vec![form::note(ui, "background-task-agents", reason)],
        Fetch::Ready(_) => {}
    }
    let Some((current, model)) = agent(app, form) else {
        return vec![form::note(ui, "background-task-agents", shared::NO_AGENTS)];
    };
    // One list, as Electron's "Agent and model" select was: picking a
    // model picks its agent.
    let select = AgentModelSelect::new("background-task-agent")
        .agents(list.managed().map(|agent| (agent.key.as_str(), agent.name.as_str())))
        .current(&current, model.as_deref())
        .build(app, ui, |app, agent, model| {
            let pick = Msg::Pick {
                agent: agent.to_owned(),
                model: model.map(str::to_owned),
            };
            update(app, pick);
        });
    let mut parts = vec![
        Field::new()
            .label(composer_copy::AGENT_AND_MODEL)
            .control(select)
            .build(&ui.kit),
    ];
    let others: Vec<El> = list
        .managed()
        .filter(|agent| agent.key != current)
        .map(|agent| {
            let key = agent.key.clone();
            checkbox(
                ui,
                &format!("background-task-extra-{}", agent.key),
                &copy::also_run(&agent.name),
                form.extra.contains(&agent.key),
                move |app| update(app, Msg::ToggleExtra(key.clone())),
            )
        })
        .collect();
    if !others.is_empty() {
        parts.push(form::section(
            ui,
            "background-task-extra",
            copy::EXTRA,
            Some(copy::EXTRA_HELP),
            others,
        ));
    }
    parts
}

/// What happens once the agent is done.
fn after(form: &Form, ui: &Ui) -> El {
    let mut choices = vec![
        checkbox(
            ui,
            "background-task-checks",
            copy::RUN_CHECKS,
            form.run_checks,
            send(|| Msg::ToggleChecks),
        ),
        checkbox(
            ui,
            "background-task-pull-request",
            copy::OPEN_PULL_REQUEST,
            form.open_pull_request,
            send(|| Msg::TogglePullRequest),
        ),
    ];
    // A draft only means something once a pull request is asked for.
    if form.open_pull_request {
        choices.push(checkbox(
            ui,
            "background-task-draft",
            copy::DRAFT,
            form.draft,
            send(|| Msg::ToggleDraft),
        ));
        choices.push(form::note(
            ui,
            "background-task-pull-request-help",
            copy::OPEN_PULL_REQUEST_HELP,
        ));
    }
    form::section(ui, "background-task-after", copy::AFTER, None, choices)
}
