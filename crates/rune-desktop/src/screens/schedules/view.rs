//! The Schedules page: what comes next, then a card for each schedule.

use archductor_core::schedules::{Schedule, Schedules, Target};
use rune::{El, col, row};
use rune_kit::{Button, ButtonVariant, Callout};

use super::history;
use super::update::{Msg, send, update};
use crate::daemon::DaemonError;
use crate::screens::host_setup::Card;
use crate::state::AppState;
use crate::strings::schedules as copy;
use crate::theme::{size, space, typography};
use crate::ui::menu::{Entry, Item, Menu};
use crate::ui::{self, EmptyState, PageHeader, ScrollFaded as _, StatusTone, Ui, icons, label};

const NEW: &str = "schedules-new";
/// Lines of the prompt a card shows.
const PROMPT_LINES: usize = 2;

pub fn view(app: &AppState, ui: &mut Ui) -> El {
    let state = &app.screens.schedules;
    let list = state.list.value();
    let mut parts: Vec<El> = state
        .list
        .error()
        .map(|error| failed(ui, error))
        .into_iter()
        .collect();
    match list {
        Some(list) if list.schedules.is_empty() => {
            parts.push(
                EmptyState::new(&icons::CALENDAR_CLOCK, copy::EMPTY_TITLE, copy::EMPTY_DETAIL)
                    .build(ui)
                    .key("schedules-empty"),
            );
        }
        Some(list) => {
            parts.extend(ahead(ui, list));
            let cards = list
                .schedules
                .iter()
                .map(|schedule| card(app, ui, schedule, list.all_paused_since.is_some()))
                .collect::<Vec<_>>();
            parts.push(
                col()
                    .w_full()
                    .gap(space::LG)
                    .children(cards)
                    .role("list")
                    .label(copy::LIST),
            );
            parts.push(
                label(&copy::rules(), typography::SMALL, ui.theme.text.label)
                    .wrap()
                    .w_full()
                    .key("schedules-rules"),
            );
        }
        None if state.list.error().is_none() => parts.push(
            ui::empty_state(
                ui,
                &icons::CALENDAR_CLOCK,
                copy::READING_TITLE,
                copy::READING_DETAIL,
            )
            .role("status")
            .key("schedules-reading"),
        ),
        None => {}
    }
    let mut header = PageHeader::new(copy::TITLE).detail(&copy::detail(
        app.daemon.is_remote().then(|| app.daemon.label()).as_deref(),
    ));
    if let Some(list) = list.filter(|list| !list.schedules.is_empty() || is_paused(list)) {
        header = header.action(pause_all(app, ui, list));
    }
    let new = Button::new(copy::NEW)
        .variant(ButtonVariant::Contrast)
        .icon(&icons::PLUS)
        .on_press(send(Msg::Edit {
            schedule: None,
            opener: NEW.to_owned(),
        }))
        .build(&ui.kit)
        .key(NEW);
    col()
        .w_full()
        .h_full()
        .padding(space::PAGE)
        .gap(space::XL)
        .child(header.action(new).build(ui))
        .child(
            col()
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll_faded()
                .child(
                    col()
                        .w_full()
                        .max_w(size::READABLE)
                        .gap(space::XL)
                        .children(parts),
                )
                .key("schedules-body"),
        )
        .key("schedules")
}

const fn is_paused(list: &Schedules) -> bool {
    list.all_paused_since.is_some()
}

/// The one click that stops everything, or lets it go on.
fn pause_all(app: &AppState, ui: &Ui, list: &Schedules) -> El {
    let paused = is_paused(list);
    let (words, icon) = if paused {
        (copy::RESUME_ALL, &icons::PLAY)
    } else {
        (copy::PAUSE_ALL, &icons::PAUSE)
    };
    Button::new(words)
        .variant(ButtonVariant::Neutral)
        .icon(icon)
        .disabled(app.screens.schedules.busy.contains(&None))
        .on_press(send(Msg::Pause {
            schedule: None,
            paused: !paused,
        }))
        .build(&ui.kit)
        .key("schedules-pause-all")
}

/// What comes next over all schedules, or that nothing does.
fn ahead(ui: &Ui, list: &Schedules) -> Option<El> {
    if let Some(since) = list.all_paused_since {
        let callout = Callout::warning()
            .title(copy::ALL_PAUSED)
            .description(copy::all_paused(&ui::moment(since)))
            .role("status")
            .build(&ui.kit)
            .key("schedules-all-paused");
        return Some(callout);
    }
    let (at, schedule) = list
        .schedules
        .iter()
        .filter_map(|schedule| Some((schedule.next_at?, schedule)))
        .min_by_key(|(at, _)| *at)?;
    let words = copy::next_up(&schedule.spec.name, &ui::moment(at));
    Some(
        label(&words, typography::BODY_STRONG, ui.theme.text.heading)
            .wrap()
            .w_full()
            .key("schedules-next"),
    )
}

fn failed(ui: &Ui, error: &DaemonError) -> El {
    Callout::danger()
        .title(copy::LOAD_FAILED)
        .description(error.to_string())
        .role("alert")
        .action(
            Button::new(copy::TRY_AGAIN)
                .variant(ButtonVariant::Neutral)
                .on_press(send(Msg::Read))
                .build(&ui.kit)
                .key("schedules-retry"),
        )
        .build(&ui.kit)
        .key("schedules-error")
}

fn card(app: &AppState, ui: &mut Ui, schedule: &Schedule, all_paused: bool) -> El {
    let theme = ui.theme;
    let id = schedule.id;
    let name = &schedule.spec.name;
    let mut card = Card::new(&format!("schedule-{id}"), name)
        .detail(&copy::when(&schedule.spec.when))
        .action(run_now(app, ui, schedule))
        .action(pause(app, ui, schedule))
        .action(more(app, ui, schedule));
    if schedule.paused {
        let tone = if schedule.paused_because.is_some() {
            StatusTone::Warning
        } else {
            StatusTone::Neutral
        };
        card = card.pill(tone, copy::PAUSED);
    }
    let next = match (schedule.next_at, &schedule.paused_because) {
        (Some(at), _) => copy::runs(&ui::moment(at)),
        (None, Some(why)) => copy::paused_itself(why),
        (None, None) if schedule.paused => copy::PAUSED_LINE.to_owned(),
        (None, None) if all_paused => copy::HELD_BACK.to_owned(),
        (None, None) => copy::PAUSED_LINE.to_owned(),
    };
    let what = col()
        .w_full()
        .gap(space::HAIR)
        .child(
            label(&next, typography::BODY_STRONG, theme.text.heading)
                .wrap()
                .key(format!("schedule-{id}-next")),
        )
        .child(label(&what_it_does(app, schedule), typography::SMALL, theme.text.body).wrap())
        .child(
            label(&schedule.spec.prompt, typography::SMALL, theme.text.label)
                .wrap()
                .max_lines(PROMPT_LINES)
                .help_when_truncated(&schedule.spec.prompt)
                .role("group")
                .label(copy::PROMPT)
                .key(format!("schedule-{id}-prompt")),
        );
    let (heading, last) = match &schedule.last_run {
        Some(run) => (
            if run.state.is_open() {
                copy::CURRENT_RUN
            } else {
                copy::LAST_RUN
            },
            history::run(app, ui, &format!("schedule-{id}-last"), run),
        ),
        None => (
            copy::LAST_RUN,
            label(copy::NOT_YET, typography::SMALL, theme.text.label),
        ),
    };
    let last = col()
        .w_full()
        .gap(space::SM)
        .child(label(heading, typography::CAPTION, theme.text.label))
        .child(last);
    card.children([what, last])
        .children(history::section(app, ui, schedule))
        .build(ui)
        .role("listitem")
}

fn what_it_does(app: &AppState, schedule: &Schedule) -> String {
    match &schedule.spec.target {
        Target::NewWorkspace {
            provider, draft_pr, ..
        } => {
            let agent = app.screens.host_setup.providers.display(provider);
            copy::in_new_workspace(&agent, &schedule.place, *draft_pr)
        }
        Target::Chat { .. } => copy::in_chat(&schedule.place),
    }
}

fn run_now(app: &AppState, ui: &Ui, schedule: &Schedule) -> El {
    let id = schedule.id;
    let at_work = schedule
        .last_run
        .as_ref()
        .is_some_and(|run| run.state.is_open());
    Button::new(copy::RUN_NOW)
        .variant(ButtonVariant::Neutral)
        .disabled(at_work || app.screens.schedules.busy.contains(&Some(id)))
        .on_press(send(Msg::RunNow(id)))
        .build(&ui.kit)
        .description(copy::of(copy::RUN_NOW, &schedule.spec.name))
        .key(format!("schedule-{id}-run"))
}

fn pause(app: &AppState, ui: &Ui, schedule: &Schedule) -> El {
    let id = schedule.id;
    let (words, icon) = if schedule.paused {
        (copy::RESUME, &icons::PLAY)
    } else {
        (copy::PAUSE, &icons::PAUSE)
    };
    ui::icon_button(icon, words)
        .disabled(app.screens.schedules.busy.contains(&Some(id)))
        .on_press(send(Msg::Pause {
            schedule: Some(id),
            paused: !schedule.paused,
        }))
        .build(&ui.kit)
        .description(copy::of(words, &schedule.spec.name))
        .key(format!("schedule-{id}-pause"))
}

fn more(app: &AppState, ui: &mut Ui, schedule: &Schedule) -> El {
    let id = schedule.id;
    let key = format!("schedule-{id}-more");
    let opener = format!("{key}-button");
    let words = copy::actions_for(&schedule.spec.name);
    let trigger = ui::icon_button(&icons::ELLIPSIS, &words).build(&ui.kit);
    let delete_opener = opener.clone();
    let entries: Vec<Entry> = vec![
        Item::new("edit", copy::EDIT, move |app| {
            let opener = opener.clone();
            update(
                app,
                Msg::Edit {
                    schedule: Some(id),
                    opener,
                },
            );
        })
        .icon(&icons::PENCIL)
        .into(),
        Entry::Separator,
        Item::new("delete", copy::DELETE, move |app| {
            let opener = delete_opener.clone();
            update(
                app,
                Msg::AskDelete {
                    schedule: id,
                    opener,
                },
            );
        })
        .destructive()
        .into(),
    ];
    Menu::new(&key, &words)
        .entries(entries)
        .build(app, ui, trigger)
}

/// The control that opens the history of a schedule.
pub fn history_toggle(ui: &Ui, schedule: &Schedule, open: bool) -> El {
    let words = if open {
        copy::HIDE_HISTORY
    } else {
        copy::SHOW_HISTORY
    };
    row().child(
        Button::new(words)
            .variant(ButtonVariant::Ghost)
            .icon(&icons::HISTORY)
            .on_press(send(Msg::ToggleHistory(schedule.id)))
            .build(&ui.kit)
            .description(copy::of(words, &schedule.spec.name))
            .key(format!("schedule-{}-history", schedule.id)),
    )
}
