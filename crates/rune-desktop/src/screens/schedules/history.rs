//! The runs of a schedule: the last one on its card, and those before it.

use archductor_core::schedules::{RunState, Schedule, ScheduleRun};
use rune::{El, col, row};
use rune_kit::{Button, ButtonVariant};

use super::update::{Msg, send};
use super::view::history_toggle;
use crate::domain::ChatId;
use crate::state::AppState;
use crate::strings::schedules as copy;
use crate::theme::{space, typography};
use crate::ui::{self, StatusTone, Ui, label};

/// Lines of the last answer a run shows. The chat has all of it.
const RESULT_LINES: usize = 3;

const fn tone(run: &ScheduleRun) -> StatusTone {
    match run.state {
        RunState::Working if run.held => StatusTone::Warning,
        RunState::Working => StatusTone::Active,
        RunState::Done => StatusTone::Success,
        RunState::Failed => StatusTone::Danger,
        RunState::Missed | RunState::Lost => StatusTone::Warning,
        RunState::Waiting | RunState::Stopped | RunState::Skipped => StatusTone::Neutral,
    }
}

/// The button for the history, and the history while it is open.
pub fn section(app: &AppState, ui: &Ui, schedule: &Schedule) -> Vec<El> {
    let Some(last) = &schedule.last_run else {
        return Vec::new();
    };
    let id = schedule.id;
    let runs = app.screens.schedules.histories.get(&id);
    let mut parts = vec![history_toggle(ui, schedule, runs.is_some())];
    let Some(runs) = runs else {
        return parts;
    };
    let theme = &ui.theme;
    if let Some(error) = runs.error() {
        parts.push(
            label(&error.to_string(), typography::SMALL, theme.status.error)
                .wrap()
                .role("alert")
                .key(format!("schedule-{id}-runs-error")),
        );
    }
    match runs.value() {
        // The card shows the last one already.
        Some(runs) if runs.iter().all(|one| one.id == last.id) => parts.push(
            label(copy::NOTHING_BEFORE, typography::SMALL, theme.text.label)
                .key(format!("schedule-{id}-runs")),
        ),
        Some(runs) => parts.push(
            col()
                .w_full()
                .gap(space::LG)
                .children(
                    runs.iter()
                        .filter(|one| one.id != last.id)
                        .map(|one| run(app, ui, &format!("schedule-run-{}", one.id), one)),
                )
                .role("list")
                .label(copy::HISTORY)
                .key(format!("schedule-{id}-runs")),
        ),
        None if runs.error().is_none() => parts.push(
            label(copy::READING_HISTORY, typography::SMALL, theme.text.label).role("status"),
        ),
        None => {}
    }
    parts
}

/// One run: how it went, when, why, what the agent said last, and its chat.
pub fn run(app: &AppState, ui: &Ui, key: &str, run: &ScheduleRun) -> El {
    let theme = &ui.theme;
    let state = copy::state(run.state);
    let time = copy::run_time(&ui::moment(run.started_at.unwrap_or(run.due_at)), run.by_hand);
    let line = row()
        .w_full()
        .items_center()
        .gap(space::LG)
        .child(ui::status_pill(ui, tone(run), state))
        .child(
            col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .gap(space::HAIR)
                .child(ui::line(&time, typography::SMALL, theme.text.body))
                .child(label(&run.note, typography::SMALL, theme.text.label).wrap()),
        )
        .children(open(app, ui, key, run, &time));
    let result = run.result.as_ref().map(|result| {
        label(result, typography::SMALL, theme.text.body)
            .wrap()
            .max_lines(RESULT_LINES)
            .w_full()
            .key(format!("{key}-result"))
    });
    col()
        .w_full()
        .gap(space::SM)
        .child(line)
        .children(result)
        .role("listitem")
        .label(copy::run_summary(state, &time, &run.note))
        .key(key.to_owned())
}

/// Only a workspace the app still lists can be opened.
fn open(app: &AppState, ui: &Ui, key: &str, run: &ScheduleRun, time: &str) -> Option<El> {
    let workspace = app.inventory.workspace(run.workspace.as_ref()?)?;
    let msg = Msg::Open {
        workspace: workspace.name.clone(),
        id: workspace.id,
        chat: ChatId(run.thread_id?),
    };
    Some(
        Button::new(copy::OPEN)
            .variant(ButtonVariant::Neutral)
            .on_press(send(msg))
            .build(&ui.kit)
            .description(copy::open_run(time))
            .key(format!("{key}-open")),
    )
}
