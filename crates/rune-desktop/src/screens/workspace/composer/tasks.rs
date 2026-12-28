//! What the agent left running in the background: commands and subagents,
//! each with how long it has been going and a button that stops it alone.
//! Pressing one shows it in the chat, or a subagent in its tab.

use std::time::{SystemTime, UNIX_EPOCH};

use archductor_core::archcar::protocol::ArchcarRequest;
use rune::{El, Tx, col, icon, row};
use rune_kit::{Button, ButtonVariant};

use super::super::{chat, chat_tabs};
use super::keys;
use super::model::Target;
use super::state::Stopping;
use super::update::{Msg, report, update};
use crate::domain::ChatId;
use crate::domain::chat::card::{Card, subagent};
use crate::domain::chat::{Row, timeline};
use crate::state::AppState;
use crate::strings::composer as copy;
use crate::strings::time;
use crate::theme::{radius, size, space, typography};
use crate::ui::ScrollFaded as _;
use crate::ui::{self, Ui, icons};

/// How often the times on show are drawn again, in seconds.
const TICK: f64 = 1.0;

/// How long work may take to end after Stop before the strip says that it
/// has not, in seconds.
const PATIENCE: f64 = 10.0;

fn work(app: &AppState, thread_id: i64) -> Vec<&Row> {
    let chat = app.screens.workspace.chat.chat(thread_id);
    chat.map_or_else(Vec::new, |chat| {
        timeline::background_work(&chat.rows, chat.session.as_ref())
    })
}

pub fn view(app: &AppState, ui: &Ui, target: &Target) -> Option<El> {
    let thread_id = target.thread_id;
    let work = work(app, thread_id);
    if work.is_empty() {
        return None;
    }
    let rows: Vec<El> = work.into_iter().map(|this| item(app, ui, thread_id, this)).collect();
    let heading = ui::label(copy::TASKS_HEADING, typography::CAPTION_STRONG, ui.theme.text.label);
    let list = col()
        .role("list")
        .label(copy::TASKS_LABEL)
        .gap(space::HAIR)
        .max_h(size::COMPOSER_QUEUE_MAX)
        .scroll_faded()
        .children(rows);
    Some(
        col()
            .key(keys::control(thread_id, keys::TASKS))
            .w_full()
            .gap(space::XS)
            .child(heading)
            .child(list),
    )
}

/// What one of them is called: a subagent's task, or the command.
fn name(this: &Row) -> String {
    if this.background_agent {
        return subagent::task(&this.title);
    }
    Card::of(this).target
}

fn item(app: &AppState, ui: &Ui, thread_id: i64, this: &Row) -> El {
    let theme = &ui.theme;
    let name = name(this);
    let glyph = if this.background_agent { &icons::USERS } else { &icons::TERMINAL };
    let show = {
        let row = this.id.clone();
        move |app: &mut AppState| update(app, Msg::ShowTask { thread_id, row: row.clone() })
    };
    let words = row()
        .key(keys::task(&this.id, keys::SHOW))
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .h(size::ICON_BUTTON)
        .items_center()
        .gap(space::SM)
        .role("button")
        .label(copy::show_task(&name))
        .focusable(true)
        .focus_ring(size::FOCUS_RING, 0.0, theme.accent.fill.into())
        .radius(radius::XS)
        .hover_fill(theme.overlay.hover_soft.into())
        .on_press(show)
        .child(icon(glyph, size::ICON_SM).color(theme.text.label.into()).a11y_hidden())
        .child(ui::line(&name, typography::SMALL, theme.text.body).min_w(0.0));
    let state = app.screens.workspace.composer.chat(thread_id);
    let asked = this.task.as_ref().and_then(|task| state?.stopping.get(&task.id));
    let stopping = asked.is_some_and(|asked| !asked.late);
    let said = this.task.as_ref().map(|task| match asked {
        Some(asked) if asked.late => copy::TASK_NOT_STOPPED.to_owned(),
        Some(_) => copy::TASK_STOPPING.to_owned(),
        None => time::elapsed(seconds_since(task.started_at_ms)),
    });
    let stop = this.task.as_ref().map(|task| {
        let task_id = task.id.clone();
        // The word: next to a time, the square looks like a box to tick.
        Button::new(copy::STOP)
            .variant(ButtonVariant::Ghost)
            .disabled(stopping)
            .on_press(move |app: &mut AppState| {
                update(app, Msg::StopTask { thread_id, task_id: task_id.clone() });
            })
            .build(&ui.kit)
            .label(copy::stop_task(&name))
            .key(keys::task(&this.id, keys::STOP))
    });
    row()
        .key(keys::task(&this.id, keys::ROW))
        .role("listitem")
        .label(name.as_str())
        .w_full()
        .items_center()
        .gap(space::SM)
        .px(space::MD)
        .radius(radius::SM)
        .fill(theme.surface.muted.into())
        .child(words)
        .children(said.map(|said| ui::label(&said, typography::CAPTION, theme.text.label)))
        .children(stop)
}

/// How long ago that was. A service on another machine may run a little
/// ahead; what just started has then been going for no time at all.
fn seconds_since(started_at_ms: u64) -> u64 {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    let started = std::time::Duration::from_millis(started_at_ms);
    now.saturating_sub(started).as_secs()
}

/// Once a frame: keep the times going while there are any on show. True
/// when they are due to be drawn again.
pub fn on_tick(app: &mut AppState, clock: f64, tx: &mut Tx) -> bool {
    let on_screen = &app.screens.workspace.composer.on_screen;
    let any = on_screen.iter().any(|thread_id| {
        work(app, *thread_id).iter().any(|this| this.task.is_some())
    });
    let overdue = watch_stops(app, clock);
    let composer = &mut app.screens.workspace.composer;
    if !any {
        composer.tasks_drawn = None;
        return false;
    }
    let drawn = *composer.tasks_drawn.get_or_insert(clock);
    let due = clock - drawn >= TICK;
    if due {
        composer.tasks_drawn = Some(clock);
    }
    tx.wake_at(if due { clock } else { drawn } + TICK);
    due || overdue
}

/// Forget the requests whose work is over, and mark the ones that have taken
/// too long. True when one was marked just now.
fn watch_stops(app: &mut AppState, clock: f64) -> bool {
    let mut marked = false;
    for thread_id in app.screens.workspace.composer.on_screen.clone() {
        let asked = app.screens.workspace.composer.chat(thread_id);
        if asked.is_none_or(|state| state.stopping.is_empty()) {
            continue;
        }
        let running: Vec<String> = work(app, thread_id)
            .into_iter()
            .filter_map(|this| this.task.as_ref().map(|task| task.id.clone()))
            .collect();
        let state = app.screens.workspace.composer.chat_mut(thread_id);
        state.stopping.retain(|task, _| running.contains(task));
        for asked in state.stopping.values_mut() {
            let since = *asked.since.get_or_insert(clock);
            if !asked.late && clock - since >= PATIENCE {
                asked.late = true;
                marked = true;
            }
        }
    }
    marked
}

/// Stop one of them and leave the turn and the agent alone. Its card says
/// so once the agent has.
pub fn stop(app: &mut AppState, thread_id: i64, task_id: String) {
    let state = app.screens.workspace.composer.chat_mut(thread_id);
    if state.stopping.get(&task_id).is_some_and(|asked| !asked.late) {
        return;
    }
    state.stopping.insert(task_id.clone(), Stopping::default());
    let request = ArchcarRequest::StopBackgroundTask { thread_id, task_id: task_id.clone() };
    app.daemon.request(request, move |app, response| {
        if let Err(error) = response {
            let state = app.screens.workspace.composer.chat_mut(thread_id);
            state.stopping.remove(&task_id);
            report(app, copy::TASK_STOP_FAILED, Some(error));
        }
        chat::update(app, chat::Msg::Refresh { thread_id });
    });
}

/// Show one of them: a subagent in its tab where there are tabs, anything
/// else where it is in the chat.
pub fn show(app: &mut AppState, thread_id: i64, row: String) {
    let chat = ChatId(thread_id);
    let rows = app.screens.workspace.chat.chat(thread_id).map(|chat| chat.rows.as_slice());
    let agent = rows
        .and_then(|rows| timeline::find(rows, &row))
        .is_some_and(|this| this.background_agent && !this.children.is_empty());
    if agent && chat_tabs::has_tabs(app, chat) {
        chat_tabs::update(app, chat_tabs::Msg::ShowSubagent { chat, row });
    } else {
        chat::update(app, chat::Msg::ShowCard { thread_id, row });
    }
}
