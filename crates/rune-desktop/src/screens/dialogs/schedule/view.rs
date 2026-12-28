//! How the dialog for a schedule is drawn.

use archductor_core::schedules::{Weekday, times};
use rune::{El, TextEdit, col, row};
use rune_kit::{Checkbox, Field};

use super::{AGENTS, Every, Form, Invalid, KEY, Msg, Place, agent, form_mut, repository, update};
use crate::screens::dialogs::form;
use crate::screens::dialogs::picker::Fetch;
use crate::state::AppState;
use crate::strings::composer as composer_copy;
use crate::strings::dialogs as shared;
use crate::strings::schedules::{self as schedules, editor as copy};
use crate::theme::space;
use crate::ui::dialog::{Dialog, DialogWidth};
use crate::ui::{self, AgentModelSelect, Segments, Select, Ui};

/// The minutes offered. A schedule from the command line may have another,
/// which is offered as well.
const MINUTE_STEP: u8 = 5;

fn prompt_lens(app: &mut AppState) -> Option<&mut TextEdit> {
    form_mut(app).map(|form| &mut form.prompt)
}

fn name_lens(app: &mut AppState) -> Option<&mut TextEdit> {
    form_mut(app).map(|form| &mut form.name)
}

pub fn view(app: &AppState, form: &Form, opener: Option<&str>, ui: &mut Ui) {
    if !app.overlays.is_open(KEY) {
        return;
    }
    let wrong = |field: Invalid, words: &'static str| (form.invalid == Some(field)).then_some(words);
    let prompt = form::text_area(
        ui,
        "schedule-prompt",
        copy::PROMPT,
        &form.prompt,
        copy::PROMPT_PLACEHOLDER,
        copy::PROMPT_HELP,
        wrong(Invalid::Prompt, copy::PROMPT_NEEDED),
        prompt_lens,
    );
    let name = form::TextField::new("schedule-name", copy::NAME, &form.name)
        .placeholder(copy::NAME_PLACEHOLDER)
        .error(wrong(Invalid::Name, copy::NAME_NEEDED))
        .build(ui, name_lens, |app| update(app, Msg::Submit));
    let when = when(app, form, ui);
    let place = place(app, form, ui);
    let failure = form
        .submit
        .error()
        .map(|reason| form::failure(ui, "schedule-failure", reason));
    let body = col()
        .w_full()
        .gap(space::LG)
        .children([prompt, name, when, place])
        .children(failure);
    let (title, submit, busy) = if form.was.is_some() {
        (copy::EDIT, copy::SAVE, copy::SAVING)
    } else {
        (copy::NEW, copy::CREATE, copy::CREATING)
    };
    let dialog = Dialog::new(KEY, title)
        .description(copy::DETAIL)
        .width(DialogWidth::Wide)
        .scrollable()
        .child(body)
        .action(form::cancel(ui, KEY))
        .action(form::primary(ui, KEY, submit, busy, &form.submit, |app| {
            update(app, Msg::Submit);
        }));
    match opener {
        Some(opener) => dialog.opener(opener),
        None => dialog,
    }
    .build(app, ui);
}

fn when(app: &AppState, form: &Form, ui: &mut Ui) -> El {
    let every = Segments::new("schedule-every", copy::EVERY)
        .option(copy::EVERY_HOUR)
        .option(copy::EVERY_DAY)
        .option(copy::EVERY_WEEKDAY)
        .option(copy::EVERY_WEEK)
        .fit()
        .selected(Every::ALL.iter().position(|every| *every == form.every).unwrap_or(0))
        .build(ui, |app, index| {
            if let Some(every) = Every::ALL.get(index) {
                update(app, Msg::Every(*every));
            }
        });
    let mut parts = vec![every];
    if form.every == Every::Week {
        parts.push(days(form, ui));
        if form.invalid == Some(Invalid::Days) {
            parts.push(problem(ui, "schedule-days-error", copy::DAYS_NEEDED));
        }
    }
    let mut time = Vec::new();
    if form.every != Every::Hour {
        time.push(hour(app, form, ui));
    }
    time.push(minute(app, form, ui));
    parts.push(row().items_center().gap(space::MD).children(time));
    if let Some(words) = first(app, form) {
        parts.push(form::note(ui, "schedule-first", &words));
    }
    form::section(ui, "schedule-when", copy::WHEN, None, parts)
}

fn days(form: &Form, ui: &Ui) -> El {
    row()
        .w_full()
        .flex_wrap()
        .gap(space::SM)
        .children(Weekday::ALL.into_iter().map(|day| {
            ui::toggle_button(ui, day.short(), form.days.contains(&day), move |app| {
                update(app, Msg::ToggleDay(day));
            })
            .key(format!("schedule-day-{}", day.short().to_lowercase()))
        }))
        .role("group")
        .label(copy::DAYS)
}

fn hour(app: &AppState, form: &Form, ui: &mut Ui) -> El {
    (0..24_u8)
        .fold(Select::new("schedule-hour", copy::HOUR), |select, hour| {
            select.choice(&hour.to_string(), &copy::hour(hour))
        })
        .current(Some(&form.hour.to_string()))
        .build(app, ui, |app, id| {
            if let Ok(hour) = id.parse() {
                update(app, Msg::Hour(hour));
            }
        })
}

fn minute(app: &AppState, form: &Form, ui: &mut Ui) -> El {
    let hourly = form.every == Every::Hour;
    (0..60_u8)
        .filter(|minute| minute % MINUTE_STEP == 0 || *minute == form.minute)
        .fold(Select::new("schedule-minute", copy::MINUTE), |select, minute| {
            let words = if hourly {
                copy::minute_past(minute)
            } else {
                copy::minute(minute)
            };
            select.choice(&minute.to_string(), &words)
        })
        .current(Some(&form.minute.to_string()))
        .build(app, ui, |app, id| {
            if let Ok(minute) = id.parse() {
                update(app, Msg::Minute(minute));
            }
        })
}

/// What was chosen, in words, with the first time it comes to.
fn first(app: &AppState, form: &Form) -> Option<String> {
    let when = form.when();
    if matches!(&when, times::When::Week { days, .. } if days.is_empty()) {
        return None;
    }
    let words = schedules::when(&when);
    // Another machine may be in another time zone, and its clock counts.
    if app.daemon.is_remote() {
        return Some(copy::on_its_clock(&words, &app.daemon.label()));
    }
    let next = when.next_after(ui::now(), &ui::Here)?;
    Some(copy::first(&words, &ui::moment(next)))
}

fn place(app: &AppState, form: &Form, ui: &mut Ui) -> El {
    let which = Segments::new("schedule-place", copy::WHERE)
        .option(copy::NEW_WORKSPACE)
        .option(copy::ONE_CHAT)
        .fit()
        .selected(Place::ALL.iter().position(|place| *place == form.place).unwrap_or(0))
        .build(ui, |app, index| {
            if let Some(place) = Place::ALL.get(index) {
                update(app, Msg::Place(*place));
            }
        });
    let mut parts = vec![which];
    match form.place {
        Place::NewWorkspace => {
            parts.push(repositories(app, form, ui));
            parts.push(agents(app, form, ui));
            parts.push(
                Checkbox::new(form.draft_pr)
                    .label(copy::DRAFT)
                    .wrap()
                    .on_toggle(|app: &mut AppState| update(app, Msg::ToggleDraft))
                    .build(&ui.kit)
                    .key("schedule-draft"),
            );
            parts.push(form::note(ui, "schedule-place-help", copy::NEW_WORKSPACE_HELP));
        }
        Place::Chat => {
            parts.push(workspaces(app, form, ui));
            parts.push(chats(app, form, ui));
            parts.push(form::note(ui, "schedule-place-help", copy::ONE_CHAT_HELP));
        }
    }
    form::section(ui, "schedule-where", copy::WHERE, None, parts)
}

fn repositories(app: &AppState, form: &Form, ui: &mut Ui) -> El {
    let names = app
        .inventory
        .repositories()
        .iter()
        .map(|repository| (repository.name.as_str(), repository.name.as_str()));
    let select = Select::new("schedule-repository", copy::REPOSITORY)
        .choices(names)
        .current(repository(app, form).as_deref())
        .placeholder(copy::REPOSITORY_NEEDED)
        .build(app, ui, |app, id| update(app, Msg::Repository(id.to_owned())));
    Field::new()
        .label(copy::REPOSITORY)
        .control(select)
        .error_opt((form.invalid == Some(Invalid::Repository)).then_some(copy::REPOSITORY_NEEDED))
        .build(&ui.kit)
}

fn agents(app: &AppState, form: &Form, ui: &mut Ui) -> El {
    let list = &app.screens.dialogs.agents;
    let able: Vec<(&str, &str)> = list
        .managed()
        .filter(|agent| AGENTS.contains(&agent.key.as_str()))
        .map(|agent| (agent.key.as_str(), agent.name.as_str()))
        .collect();
    let missing = form.invalid == Some(Invalid::Agent);
    let note = match &list.fetch {
        Fetch::Idle | Fetch::Loading => shared::LOADING_AGENTS,
        Fetch::Failed(reason) => reason,
        Fetch::Ready(_) if able.is_empty() => shared::NO_AGENTS,
        Fetch::Ready(_) => {
            let mut select = AgentModelSelect::new("schedule-agent")
                .agents(able)
                .placeholder(copy::AGENT_NEEDED);
            if let Some((current, model)) = agent(app, form) {
                select = select.current(&current, model.as_deref());
            }
            let select = select.build(app, ui, |app, agent, model| {
                update(app, Msg::Pick(agent.to_owned(), model.map(str::to_owned)));
            });
            return Field::new()
                .label(composer_copy::AGENT_AND_MODEL)
                .control(select)
                .error_opt(missing.then_some(copy::AGENT_NEEDED))
                .build(&ui.kit);
        }
    };
    col()
        .w_full()
        .gap(space::SM)
        .child(form::note(ui, "schedule-agents", note))
        .children(missing.then(|| problem(ui, "schedule-agents-error", copy::NO_AGENT_YET)))
}

fn workspaces(app: &AppState, form: &Form, ui: &mut Ui) -> El {
    let select = Select::new("schedule-workspace", copy::WORKSPACE)
        .choices(super::workspaces(app).map(|name| (name, name)))
        .current(form.workspace.as_deref())
        .placeholder(copy::CHOOSE_WORKSPACE)
        .build(app, ui, |app, id| update(app, Msg::Workspace(id.to_owned())));
    Field::new()
        .label(copy::WORKSPACE)
        .control(select)
        .error_opt(
            (form.invalid == Some(Invalid::Chat) && form.workspace.is_none())
                .then_some(copy::CHAT_NEEDED),
        )
        .build(&ui.kit)
}

fn chats(app: &AppState, form: &Form, ui: &mut Ui) -> El {
    let agents = &app.screens.dialogs.agents;
    // A plain terminal takes no messages.
    let able: Vec<(String, &str)> = form
        .chats
        .items()
        .iter()
        .filter(|chat| agents.managed().any(|agent| agent.key == chat.provider))
        .map(|chat| (chat.id.to_string(), chat.title.as_str()))
        .collect();
    match &form.chats {
        // Nothing to choose from yet, except for the chat it has.
        Fetch::Idle if form.chat.is_none() => return col(),
        Fetch::Loading => return form::note(ui, "schedule-chats", copy::READING_CHATS),
        Fetch::Failed(reason) => return form::note(ui, "schedule-chats", reason),
        Fetch::Ready(_) if able.is_empty() => {
            return form::note(ui, "schedule-chats", copy::NO_CHATS);
        }
        Fetch::Idle | Fetch::Ready(_) => {}
    }
    let current = form.chat.map(|chat| chat.to_string());
    let listed = able.iter().any(|(id, _)| Some(id) == current.as_ref());
    let mut select = Select::new("schedule-chat", copy::CHAT)
        .choices(able.iter().map(|(id, title)| (id.as_str(), *title)))
        .current(current.as_deref())
        .placeholder(copy::CHOOSE_CHAT);
    if let Some(was) = form.was.as_ref().filter(|_| current.is_some() && !listed) {
        select = select.current_label(&was.place);
    }
    let select = select.build(app, ui, |app, id| {
        if let Ok(chat) = id.parse() {
            update(app, Msg::Chat(chat));
        }
    });
    Field::new()
        .label(copy::CHAT)
        .control(select)
        .error_opt((form.invalid == Some(Invalid::Chat)).then_some(copy::CHAT_NEEDED))
        .build(&ui.kit)
}

/// What is wrong with a choice that is no field of the kit.
fn problem(ui: &Ui, key: &str, words: &str) -> El {
    ui::label(words, crate::theme::typography::SMALL, ui.theme.status.error)
        .wrap()
        .role("alert")
        .key(key)
}
