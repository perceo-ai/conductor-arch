use rune::{El, col, row};
use rune_kit::{Button, ButtonVariant};

use super::super::{Read, chrome};
use super::{Job, Msg, State, update};
use crate::domain::processes::{
    Process, ProcessGroup, ProcessKind, ProcessList, ProcessStatus, plain_log, tail_lines,
};
use crate::state::AppState;
use crate::strings::processes as copy;
use crate::theme::{radius, size, space, typography};
use crate::ui::{self, StatusTone, Ui, icons, label};

/// How many lines of run output are drawn. The daemon sends the whole log.
const LOG_LINES: usize = 300;

fn send(workspace: &str, msg: Msg) -> impl Fn(&mut AppState) + Clone + 'static {
    let workspace = workspace.to_owned();
    move |app| update(app, &workspace, msg.clone())
}

pub fn view(app: &AppState, ui: &mut Ui, workspace: &str) -> El {
    let state = &app.screens.workspace.panels.of(workspace).processes;
    // The inventory hears about a run starting before this panel re-reads.
    let running = state.processes.value().is_some_and(ProcessList::run_is_running)
        || app
            .inventory
            .workspace(workspace)
            .and_then(|facts| facts.activity)
            .is_some_and(|activity| activity.run_script);
    let busy = match state.job {
        Job::Run => copy::STARTING,
        Job::Stop => copy::STOPPING,
        Job::Spotlight => crate::strings::checkpoints::WORKING,
        Job::CleanUp => copy::CLEANING_UP,
    };
    let body = col()
        .w_full()
        .gap(space::XL)
        .child(run_section(ui, state, workspace, running))
        .child(spotlight_section(ui, state, workspace))
        .child(clean_up_section(ui, state, workspace))
        .child(list_section(ui, state, workspace))
        .child(log_section(ui, state, workspace));
    chrome::panel(
        "panel-processes",
        vec![chrome::feedback(ui, "processes-feedback", &state.action, busy)],
        body,
    )
}

fn button(ui: &Ui, title: &str, variant: ButtonVariant, enabled: bool, on_press: impl Fn(&mut AppState) + 'static) -> El {
    Button::new(title)
        .variant(variant)
        .disabled(!enabled)
        .on_press(on_press)
        .build(&ui.kit)
}

/// A titled part of the panel: words on the left, its controls on the right.
fn part(ui: &Ui, title: &str, detail: El, controls: Vec<El>) -> El {
    col().w_full().gap(space::MD).child(chrome::section(ui, title)).child(
        row()
            .w_full()
            .items_center()
            .gap(space::LG)
            .child(col().grow(1.0).shrink().min_w(0.0).child(detail))
            .children(controls),
    )
}

fn run_section(ui: &Ui, state: &State, workspace: &str, running: bool) -> El {
    let theme = &ui.theme;
    let idle = !state.action.is_busy();
    let script = state.run_script();
    let note = |words: &str| label(words, typography::SMALL, theme.text.label).wrap();
    // Until the scripts are known, the Run button is left to the daemon.
    let (detail, runnable) = match (script, state.scripts.value().is_some()) {
        _ if running => (note(copy::RUNNING_NOW), false),
        (Some(script), _) if script.runnable_here => (
            label(&script.command, typography::CODE_SMALL, theme.code.foreground).wrap(),
            true,
        ),
        (Some(script), _) => (
            note(script.unavailable_reason.as_deref().unwrap_or(copy::NOT_RUNNABLE)),
            false,
        ),
        (None, true) => (note(copy::NO_RUN_SCRIPT), false),
        (None, false) => (note(""), true),
    };
    let run = button(ui, copy::RUN, ButtonVariant::Contrast, idle && runnable, send(workspace, Msg::Run))
        .key("processes-run");
    let stop = button(ui, copy::STOP, ButtonVariant::Danger, idle && running, send(workspace, Msg::Stop))
        .key("processes-stop");
    part(ui, copy::RUN_SCRIPT, detail.key("processes-run-detail"), vec![run, stop])
}

fn spotlight_section(ui: &Ui, state: &State, workspace: &str) -> El {
    let theme = &ui.theme;
    let idle = !state.action.is_busy();
    let on = state.spotlight.value().copied();
    let pill = match on {
        Some(true) => ui::status_pill(ui, StatusTone::Active, copy::SPOTLIGHT_ON),
        Some(false) => ui::status_pill(ui, StatusTone::Neutral, copy::SPOTLIGHT_OFF),
        None => row(),
    }
    .key("processes-spotlight-status");
    let toggle = if on == Some(true) {
        button(ui, copy::STOP_SPOTLIGHT, ButtonVariant::Danger, idle, send(workspace, Msg::Spotlight(false)))
    } else {
        button(ui, copy::START_SPOTLIGHT, ButtonVariant::Neutral, idle, send(workspace, Msg::Spotlight(true)))
    }
    .key("processes-spotlight");
    let detail = label(copy::SPOTLIGHT_DETAIL, typography::SMALL, theme.text.label).wrap();
    part(ui, copy::SPOTLIGHT, detail, vec![pill, toggle])
}

fn clean_up_section(ui: &Ui, state: &State, workspace: &str) -> El {
    let detail = label(copy::CLEAN_UP_DETAIL, typography::SMALL, ui.theme.text.label).wrap();
    let clean = button(
        ui,
        copy::CLEAN_UP_BUTTON,
        ButtonVariant::Neutral,
        !state.action.is_busy(),
        send(workspace, Msg::CleanUp),
    )
    .key("processes-clean-up");
    part(ui, copy::CLEAN_UP, detail, vec![clean])
}

fn list_section(ui: &Ui, state: &State, workspace: &str) -> El {
    let theme = &ui.theme;
    let reload = send(workspace, Msg::Load);
    let body = match state.processes.read() {
        Read::Loading => chrome::loading(ui, "processes-loading"),
        Read::Failed(reason) => chrome::failed(ui, "processes-failed", reason, reload),
        Read::Ready { value, stale } => {
            let groups: Vec<El> = if value.is_empty() {
                vec![label(copy::EMPTY, typography::SMALL, theme.text.label).key("processes-empty")]
            } else {
                value.groups.iter().filter_map(|group| group_view(ui, group)).collect()
            };
            let notice = stale.map(|reason| chrome::stale(ui, "processes-stale", reason, reload));
            col().w_full().gap(space::LG).children(notice).children(groups)
        }
    };
    col().w_full().gap(space::MD).child(chrome::section(ui, copy::LIST)).child(body)
}

const fn group_name(kind: ProcessKind) -> (&'static str, &'static str) {
    match kind {
        ProcessKind::Setup => (copy::SETUPS, "setup"),
        ProcessKind::Run => (copy::RUNS, "run"),
        ProcessKind::Check => (copy::CHECKS, "check"),
        ProcessKind::Session => (copy::SESSIONS, "session"),
    }
}

/// One kind of process and its rows; nothing when it has none.
fn group_view(ui: &Ui, group: &ProcessGroup) -> Option<El> {
    let theme = &ui.theme;
    if group.processes.is_empty() && group.problem.is_none() && group.unread.is_empty() {
        return None;
    }
    let (title, slug) = group_name(group.kind);
    let problem = group.problem.as_deref().map(|reason| {
        label(&copy::not_listed(reason), typography::SMALL, theme.status.error)
            .wrap()
            .role("alert")
    });
    let rows = group
        .processes
        .iter()
        .map(|process| process_row(ui, title, slug, process))
        .collect();
    // A line this build could not read is shown as it came, not hidden.
    let unread = group
        .unread
        .iter()
        .map(|line| label(line, typography::CODE_SMALL, theme.text.label).wrap());
    Some(
        col()
            .w_full()
            .gap(space::MD)
            .child(label(title, typography::SMALL_STRONG, theme.text.label))
            .children(problem)
            .child(chrome::list(&format!("processes-{slug}"), title, rows))
            .children(unread),
    )
}

fn process_row(ui: &Ui, group: &str, slug: &str, process: &Process) -> El {
    let theme = &ui.theme;
    let (tone, status) = match (&process.status, process.exit_code) {
        (ProcessStatus::Running, _) => (StatusTone::Active, copy::RUNNING),
        (ProcessStatus::Stopped, _) => (StatusTone::Neutral, copy::STOPPED),
        (ProcessStatus::Exited, Some(0) | None) => (StatusTone::Success, copy::EXITED),
        (ProcessStatus::Exited, Some(_)) => (StatusTone::Danger, copy::EXITED),
        (ProcessStatus::Unknown(_), _) => (StatusTone::Neutral, copy::UNKNOWN_STATUS),
    };
    let mut facts = vec![copy::process_number(process.pid)];
    facts.extend(process.exit_code.map(copy::exit_code));
    let facts = copy::facts(&facts);
    let what = process.command.as_deref().unwrap_or(group);
    let command = process
        .command
        .as_deref()
        .map(|command| label(command, typography::CODE_SMALL, theme.code.foreground).wrap());
    row()
        .w_full()
        .items_center()
        .gap(space::MD)
        .role("listitem")
        .label(copy::row(what, status))
        .child(ui::status_pill(ui, tone, status))
        .child(
            col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .gap(space::HAIR)
                .children(command)
                .child(label(&facts, typography::SMALL, theme.text.label).wrap()),
        )
        .child(ui::timestamp(ui, &process.started_at))
        .key(format!("process-{slug}-{}", process.id))
}

fn log_section(ui: &Ui, state: &State, workspace: &str) -> El {
    let theme = &ui.theme;
    let refresh = ui::icon_button(&icons::REFRESH, copy::REFRESH_LOG)
        .on_press(send(workspace, Msg::RefreshLog))
        .build(&ui.kit)
        .key("processes-refresh-log");
    let body = match state.log.read() {
        Read::Loading => chrome::loading(ui, "processes-log-loading"),
        Read::Failed(reason) => {
            chrome::failed(ui, "processes-log-failed", reason, send(workspace, Msg::RefreshLog))
        }
        Read::Ready { value, .. } => {
            let plain = plain_log(value);
            if plain.trim().is_empty() {
                label(copy::NO_RUN_LOG, typography::SMALL, theme.text.label).key("processes-log-empty")
            } else {
                let (lines, hidden) = tail_lines(&plain, LOG_LINES);
                let earlier = (hidden > 0)
                    .then(|| label(&copy::earlier_lines(hidden), typography::SMALL, theme.text.label));
                col()
                    .w_full()
                    .gap(space::SM)
                    .padding(space::MD)
                    .radius(radius::MD)
                    .fill(theme.surface.code.into())
                    .border(size::BORDER, theme.code.border.into())
                    .children(earlier)
                    .child(
                        label(&lines.join("\n"), typography::CODE_SMALL, theme.code.foreground)
                            .wrap()
                            .w_full(),
                    )
                    .key("processes-log")
            }
        }
    };
    col()
        .w_full()
        .gap(space::MD)
        .child(
            row()
                .w_full()
                .items_center()
                .child(chrome::section(ui, copy::RUN_LOG).grow(1.0))
                .child(refresh),
        )
        .child(body)
}
