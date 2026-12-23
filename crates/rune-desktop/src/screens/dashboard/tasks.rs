//! The background-task strip: agents working with nobody at the keyboard.

use rune::{El, ScrollSpec, col, row};
use rune_kit::{Button, ButtonVariant};

use super::model::visible_tasks;
use super::update::{Msg, update};
use crate::domain::{BackgroundTaskFacts, TaskStatus};
use crate::screens::dialogs::Dialog;
use crate::state::{AppState, Load, Route};
use crate::strings::dashboard as copy;
use crate::theme::{radius, size, space, typography};
use crate::ui::{self, StatusTone, Ui, label};

/// The button that opens the new-task dialog, which gets focus back.
const NEW_TASK_KEY: &str = "background-task-new";

/// The strip for `repository`, or `None` when there is nothing to show:
/// every repository, and no task to list.
pub fn strip(app: &AppState, ui: &Ui, repository: Option<&str>) -> Option<El> {
    let theme = &ui.theme;
    let state = &app.screens.dashboard;
    let tasks = visible_tasks(&state.tasks, repository);
    let failure = match &state.tasks_load {
        Load::Failed(reason) => Some(reason),
        Load::Pending | Load::Ready => None,
    };
    if tasks.is_empty() && repository.is_none() && failure.is_none() {
        return None;
    }
    let heading = label(copy::TASKS, typography::OVERLINE, theme.text.faint).role("heading");
    let head = row()
        .w_full()
        .items_center()
        .gap(space::LG)
        .child(col().grow(1.0).shrink().child(heading));
    let head = match repository {
        Some(repository) => {
            let dialog = Dialog::BackgroundTask {
                repository: repository.to_owned(),
            };
            head.child(
                Button::new(copy::NEW_TASK)
                    .variant(ButtonVariant::Neutral)
                    .on_press(move |app: &mut AppState| {
                        let dialog = dialog.clone();
                        update(app, Msg::Open { dialog, opener: NEW_TASK_KEY });
                    })
                    .build(&ui.kit)
                    .key(NEW_TASK_KEY),
            )
        }
        None => head,
    };
    let body = col().w_full().gap(space::MD).child(head);
    let body = match failure {
        Some(reason) => body.child(
            label(
                &copy::tasks_failed(reason),
                typography::SMALL,
                theme.status.error,
            )
            .wrap()
            .role("status")
            .key("background-tasks-failed"),
        ),
        None => body,
    };
    let body = if tasks.is_empty() && failure.is_none() {
        body.child(
            label(copy::NO_TASKS, typography::SMALL, theme.text.label).key("background-tasks-empty"),
        )
    } else {
        body.child(
            col()
                .w_full()
                .gap(space::MD)
                // Many tasks scroll inside the strip, so the board below is
                // never pushed out of the window. The cap is a popup list's.
                .max_h(size::POPUP_MAX_HEIGHT)
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .role("list")
                .label(copy::TASKS)
                .children(tasks.into_iter().map(|task| task_row(app, ui, task))),
        )
    };
    Some(
        body.padding(space::LG)
            .radius(radius::LG)
            .fill(theme.surface.raised.into())
            .border(size::BORDER, theme.border.hairline.into())
            .role("region")
            .label(copy::TASKS)
            .key("background-tasks"),
    )
}

const fn tone(status: TaskStatus) -> StatusTone {
    match status {
        TaskStatus::Pending | TaskStatus::Cancelled => StatusTone::Neutral,
        TaskStatus::Running
        | TaskStatus::Checking
        | TaskStatus::Summarizing
        | TaskStatus::OpeningPullRequest
        | TaskStatus::Unknown => StatusTone::Active,
        TaskStatus::Ready => StatusTone::Success,
        TaskStatus::Failed => StatusTone::Danger,
    }
}

fn task_row(app: &AppState, ui: &Ui, task: &BackgroundTaskFacts) -> El {
    let theme = &ui.theme;
    let id = task.id;
    let words = col()
        .grow(1.0)
        .shrink()
        .gap(space::HAIR)
        .child(label(&task.title, typography::BODY_STRONG, theme.text.heading).truncate());
    let words = match &task.detail {
        Some(detail) => words.child(
            label(detail, typography::SMALL, theme.text.label)
                .truncate()
                .help(detail.clone()),
        ),
        None => words,
    };
    let line = row()
        .w_full()
        .items_center()
        .gap(space::LG)
        .child(ui::status_pill(ui, tone(task.status), copy::task_status(task.status)))
        .child(words);
    // Only a workspace the inventory still lists can be opened.
    let workspace = task
        .workspace
        .as_ref()
        .filter(|name| app.inventory.workspace(name).is_some());
    let line = match workspace {
        Some(name) => {
            let route = Route::Workspace { name: name.clone() };
            line.child(
                Button::new(copy::OPEN_TASK)
                    .variant(ButtonVariant::Neutral)
                    .on_press(crate::update::send(crate::update::Msg::Navigate(route)))
                    .build(&ui.kit)
                    .description(copy::open_task(&task.title))
                    .key(format!("background-task-open-{id}")),
            )
        }
        None => line,
    };
    let line = if task.status.is_active() {
        let cancelling = app.screens.dashboard.cancelling.contains(&id);
        let key = format!("background-task-cancel-{id}");
        let opener = key.clone();
        line.child(
            Button::new(if cancelling {
                copy::CANCELLING
            } else {
                copy::CANCEL_TASK
            })
            .variant(if cancelling {
                ButtonVariant::Loading
            } else {
                ButtonVariant::Danger
            })
            .disabled(cancelling)
            .on_press(move |app: &mut AppState| {
                update(
                    app,
                    Msg::AskCancel {
                        task: id,
                        opener: opener.clone(),
                    },
                );
            })
            .build(&ui.kit)
            .description(copy::cancel_task(&task.title))
            .key(key),
        )
    } else {
        line
    };
    line.role("listitem")
        .label(copy::task_summary(task.status, task.detail.as_deref()))
        .key(format!("background-task-{id}"))
}

#[cfg(test)]
mod tests;
