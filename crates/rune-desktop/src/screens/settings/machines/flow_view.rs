//! The progress dialog for a copy or a move: the steps, where it stands,
//! and the question it stopped to ask, if it did.

use rune::{El, TextEdit, Tx, col, icon, row};
use rune_kit::{Button, ButtonVariant, Callout, Field, Spinner, TextInput};

use super::FLOW_DIALOG;
use super::flow::{Choice, choose};
use super::state::{Flow, Stage};
use crate::daemon::transfer::{Kind, Step};
use crate::state::AppState;
use crate::strings::machines as copy;
use crate::theme::{size, space, typography};
use crate::ui::dialog::Dialog;
use crate::ui::{Ui, icons, label};

pub fn dialog(app: &AppState, ui: &mut Ui) {
    if !app.overlays.is_open(FLOW_DIALOG) {
        return;
    }
    let Some(flow) = &app.screens.settings.machines.flow else {
        return;
    };
    let moving = matches!(flow.job.kind, Kind::Move { .. });
    let title = if moving {
        copy::moving(&flow.job.workspace, &flow.machine)
    } else {
        copy::copying(&flow.job.workspace, &flow.machine)
    };
    let running = flow.stage == Stage::Running;
    let body = if moving {
        steps(flow, ui)
    } else {
        copying(running, ui)
    };
    let hide = Button::new(if running { copy::HIDE } else { copy::DONE })
        .variant(ButtonVariant::Ghost)
        .on_press(choose(Choice::Hide))
        .build(&ui.kit)
        .key("move-hide");
    let built = Dialog::new(FLOW_DIALOG, &title).child(body);
    let built = match question(flow, ui) {
        Some(asked) => built.child(asked),
        None => built,
    };
    built.action(hide).build(app, ui);
}

fn copying(running: bool, ui: &Ui) -> El {
    let line = row().w_full().items_center().gap(space::MD);
    let line = if running {
        line.child(Spinner::new().size(size::ICON).build(&ui.kit))
    } else {
        line
    };
    line.child(label(copy::COPYING_DETAIL, typography::SMALL, ui.theme.text.label).wrap())
        .role("status")
        .key("move-copying")
}

/// The five steps of a move, each with where it stands.
fn steps(flow: &Flow, ui: &Ui) -> El {
    let theme = &ui.theme;
    Step::ALL
        .iter()
        .enumerate()
        .fold(col().w_full().gap(space::MD), |list, (index, step)| {
            let text = copy::step(*step, &flow.machine);
            let (glyph, standing, color) = if flow.progress.finished(*step) {
                (
                    icon(&icons::CIRCLE_CHECK, size::ICON).color(theme.status.success.into()),
                    copy::STEP_DONE,
                    theme.text.heading,
                )
            } else if flow.step == Some(*step) && flow.stage == Stage::Running {
                (
                    Spinner::new().size(size::ICON).build(&ui.kit),
                    copy::STEP_RUNNING,
                    theme.text.heading,
                )
            } else {
                (
                    icon(&icons::CIRCLE_DOT, size::ICON).color(theme.text.faint.into()),
                    copy::STEP_WAITING,
                    theme.text.label,
                )
            };
            list.child(
                row()
                    .w_full()
                    .items_center()
                    .gap(space::MD)
                    .child(glyph)
                    .child(label(&text, typography::BODY, color).grow(1.0))
                    .child(label(standing, typography::CAPTION, theme.text.faint))
                    .key(format!("move-step-{index}")),
            )
        })
        .role("status")
        .label(copy::STEPS)
        .key("move-steps")
}

/// What the move stopped to ask or to say, with the button that answers it.
fn question(flow: &Flow, ui: &Ui) -> Option<El> {
    let button = |text: &str, variant: ButtonVariant, choice: Choice, key: &'static str| {
        Button::new(text)
            .variant(variant)
            .on_press(choose(choice))
            .build(&ui.kit)
            .key(key)
    };
    match &flow.stage {
        Stage::Running => None,
        Stage::AgentsRunning(sessions) => Some(
            Callout::warning()
                .description(copy::agents_running(&flow.job.workspace, *sessions))
                .action(button(
                    copy::STOP_AND_MOVE,
                    ButtonVariant::Danger,
                    Choice::StopAndMove,
                    "move-stop-agents",
                ))
                .role("alert")
                .build(&ui.kit)
                .key("move-agents-running"),
        ),
        Stage::NoRepository => {
            let name = copy::clone_folder(&flow.machine);
            let folder = TextInput::new(&flow.folder)
                .label(&name)
                .placeholder(copy::CLONE_PLACEHOLDER)
                .width(None)
                .autofocus()
                .on_edit_opt(|app: &mut AppState| -> Option<&mut TextEdit> {
                    app.screens.settings.machines.flow.as_mut().map(|flow| &mut flow.folder)
                })
                .on_submit(|app: &mut AppState, _: &mut Tx| choose(Choice::CloneAndContinue)(app))
                .build(&ui.kit)
                .key("move-clone-folder");
            Some(
                col()
                    .w_full()
                    .gap(space::LG)
                    .child(
                        Callout::warning()
                            .description(copy::no_repository(&flow.machine))
                            .role("alert")
                            .build(&ui.kit),
                    )
                    .child(Field::new().label(name).control(folder).build(&ui.kit))
                    .child(row().w_full().justify_end().child(button(
                        copy::CLONE_AND_CONTINUE,
                        ButtonVariant::Contrast,
                        Choice::CloneAndContinue,
                        "move-clone",
                    )))
                    .key("move-no-repository"),
            )
        }
        Stage::Failed(reason) => Some(
            Callout::danger()
                .title(reason.clone())
                .description(copy::RETRY_HINT)
                .action(button(
                    copy::TRY_AGAIN,
                    ButtonVariant::Neutral,
                    Choice::TryAgain,
                    "move-retry",
                ))
                .role("alert")
                .build(&ui.kit)
                .key("move-failed"),
        ),
    }
}
