//! Every change to the composer, by what a person did. `send` holds the
//! path a message takes; `controls` how a chat is told to run; `paste`
//! what happens to a paste.

use archductor_core::archcar::protocol::{ArchcarEvent, ArchcarRequest};
use archductor_core::session_kind::SessionKind;
use rune::Tx;

use super::limits::TERMINAL_LINES;
use super::mention::{self, Kind, Pick};
use super::{context, controls};
use super::model;
use super::paste;
use super::quote;
use super::saved;
use super::send::{self, Delivery};
use super::sources;
use super::state::Problem;
use super::tasks;
use super::{cut_off, edit, usage_limit};
use crate::commands::CommandId;
use crate::daemon::DaemonError;
use crate::domain::chat::Effort;
use crate::screens::host_setup::{self, usage as limits};
use crate::screens::workspace::chat::{self, Phase};
use super::keys;
use crate::screens::workspace::chats;
use crate::screens::workspace::terminal::{self, TerminalId};
use crate::state::AppState;
use crate::strings::composer as copy;
use crate::ui::overlay;
use crate::ui::toast::Toast;
use crate::update::save_prefs;

/// What can be done to one queued message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QueueAction {
    MoveUp,
    MoveDown,
    /// Send it into the running turn instead of waiting.
    SendNow,
    /// Put it in the input to change it. It is not sent meanwhile.
    Edit,
    Remove,
}

/// Something a person did in the composer of chat `thread_id`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Msg {
    /// The text or the caret changed.
    Edited { thread_id: i64 },
    Send { thread_id: i64, delivery: Delivery },
    /// Stop the turn that is running.
    Stop { thread_id: i64 },
    MenuStep { thread_id: i64, step: isize },
    /// Put the menu's `row`, or its highlighted one, in the text.
    MenuPick { thread_id: i64, row: Option<usize> },
    MenuDismiss { thread_id: i64 },
    /// `agent` differs from the chat's own when a new chat is wanted.
    SetModel {
        thread_id: i64,
        agent: SessionKind,
        model: Option<String>,
    },
    SetEffort { thread_id: i64, effort: Effort },
    ToggleFast { thread_id: i64 },
    TogglePlan { thread_id: i64 },
    ToggleAsk { thread_id: i64 },
    Queue {
        thread_id: i64,
        queue_id: i64,
        action: QueueAction,
    },
    /// Leave the queued message being edited as it was.
    CancelEdit { thread_id: i64 },
    /// Continue after the usage limit that stopped the chat, or take that
    /// back.
    Continue { thread_id: i64, stop_id: i64, cancel: bool },
    /// Stop one thing the agent left running in the background.
    StopTask { thread_id: i64, task_id: String },
    /// Show one of them, by the id of its row.
    ShowTask { thread_id: i64, row: String },
    /// Go on with the turn that was cut off, or with `all` of them.
    Resume { thread_id: i64, stop_id: i64, all: bool },
    RestartAgent { thread_id: i64 },
    /// Run the agent's own sign-in in a terminal of the workspace.
    SignIn { thread_id: i64 },
    DismissProblem { thread_id: i64 },
}

/// Apply `msg`.
pub fn update(app: &mut AppState, msg: Msg) {
    match msg {
        Msg::Edited { thread_id } => edited(app, thread_id),
        Msg::Send { thread_id, delivery } => send::send(app, thread_id, delivery),
        Msg::Stop { thread_id } => stop(app, thread_id),
        Msg::CancelEdit { thread_id } => edit::cancel(app, thread_id),
        Msg::MenuStep { thread_id, step } => {
            let Some(menu) = menu(app, thread_id) else {
                return;
            };
            let cursor = mention::step(menu.cursor, step, menu.choices.len());
            app.screens.workspace.composer.chat_mut(thread_id).menu_cursor = Some(cursor);
        }
        Msg::MenuPick { thread_id, row } => {
            let Some(menu) = menu(app, thread_id) else {
                return;
            };
            let Some(choice) = menu.choices.get(row.or(menu.cursor).unwrap_or_default()) else {
                return;
            };
            let key = model::draft_key(app, thread_id);
            let composer = &mut app.screens.workspace.composer;
            composer.touched();
            composer.chat_mut(thread_id).menu_cursor = None;
            let draft = composer.draft_mut(key);
            match choice.pick.clone() {
                Pick::Chip(chip) => draft.insert_chip(Some(menu.range), chip),
                Pick::Terminal(terminal) => {
                    draft.remove(menu.range);
                    attach_terminal(app, thread_id, terminal);
                }
            }
        }
        Msg::MenuDismiss { thread_id } => {
            app.screens.workspace.composer.chat_mut(thread_id).menu_dismissed = true;
        }
        Msg::SetModel { thread_id, agent, model } => {
            controls::set_model(app, thread_id, agent, model);
        }
        Msg::SetEffort { thread_id, effort } => controls::set_effort(app, thread_id, effort),
        Msg::ToggleFast { thread_id } => controls::toggle_fast(app, thread_id),
        Msg::TogglePlan { thread_id } => controls::toggle_plan(app, thread_id),
        Msg::ToggleAsk { thread_id } => controls::toggle_ask(app, thread_id),
        Msg::Queue { thread_id, queue_id, action } => queue(app, thread_id, queue_id, action),
        Msg::Continue { thread_id, stop_id, cancel } => {
            usage_limit::answer(app, thread_id, stop_id, cancel);
        }
        Msg::StopTask { thread_id, task_id } => tasks::stop(app, thread_id, task_id),
        Msg::ShowTask { thread_id, row } => tasks::show(app, thread_id, row),
        Msg::Resume { thread_id, stop_id, all } => cut_off::resume(app, thread_id, stop_id, all),
        Msg::RestartAgent { thread_id } => restart(app, thread_id),
        Msg::SignIn { thread_id } => sign_in(app, thread_id),
        Msg::DismissProblem { thread_id } => {
            app.screens.workspace.composer.chat_mut(thread_id).problem = None;
            if model::session_failure(app, thread_id).is_some() {
                send::set_phase(app, thread_id, Phase::Ready);
            }
        }
    }
}

/// Put what `terminal` shows in the message, as a file.
fn attach_terminal(app: &mut AppState, thread_id: i64, terminal: TerminalId) {
    let Some(target) = model::target(app, thread_id) else {
        return;
    };
    let terminals = &app.screens.workspace.terminal;
    if let Some(shown) = terminals.shown(&target.workspace, terminal, TERMINAL_LINES) {
        paste::save_text(app, thread_id, shown);
    }
}

fn menu(app: &AppState, thread_id: i64) -> Option<model::Menu> {
    model::menu(app, &model::target(app, thread_id)?)
}

/// The text changed: a new mention starts with its menu open at the top,
/// and reads what it is about to offer.
fn edited(app: &mut AppState, thread_id: i64) {
    app.screens.workspace.composer.touched();
    let key = model::draft_key(app, thread_id);
    let trigger = app.screens.workspace.composer.draft(&key).trigger();
    let state = app.screens.workspace.composer.chat_mut(thread_id);
    state.menu_cursor = None;
    let Some(trigger) = trigger else {
        state.menu_dismissed = false;
        return;
    };
    // A mention reads its list as it starts, so the list is as fresh as
    // the mention, and again only if nothing has been read yet.
    let starting = trigger.query.is_empty();
    match trigger.kind {
        // Known already: the workspaces are always kept current.
        Kind::PullRequest => {}
        Kind::Command => {
            if starting || !app.screens.workspace.composer.skills.has_answered() {
                sources::load_skills(app);
            }
        }
        Kind::File => {
            let Some(target) = model::target(app, thread_id) else {
                return;
            };
            let files = &app.screens.workspace.composer.files;
            let read = files.get(&target.workspace).is_some_and(|files| {
                files.has_answered() || files.is_reading()
            });
            if starting || !read {
                sources::load_files(app, &target.workspace);
            }
        }
    }
}

/// Stop the turn, not the agent: the session stays for the next message.
fn stop(app: &mut AppState, thread_id: i64) {
    let Some(session) = model::target(app, thread_id).and_then(|target| target.session) else {
        return;
    };
    let request = ArchcarRequest::InterruptTurn {
        session_id: session.id,
    };
    app.daemon.request(request, move |app, response| {
        report(app, copy::STOP_FAILED, response.err());
        chat::update(app, chat::Msg::Refresh { thread_id });
    });
}

/// Say that something a person asked for did not happen.
pub(super) fn report(app: &mut AppState, what: &str, error: Option<DaemonError>) {
    match error {
        None | Some(DaemonError::Superseded) => {}
        Some(error) => overlay::toast(app, Toast::error(what).detail(&error.to_string())),
    }
}

fn queue(app: &mut AppState, thread_id: i64, queue_id: i64, action: QueueAction) {
    let refresh = move |app: &mut AppState, error: Option<DaemonError>| {
        report(app, copy::QUEUE_FAILED, error);
        chat::update(app, chat::Msg::Refresh { thread_id });
    };
    let request = match action {
        QueueAction::MoveUp => ArchcarRequest::MoveQueuedChatInput { queue_id, up: true },
        QueueAction::MoveDown => ArchcarRequest::MoveQueuedChatInput { queue_id, up: false },
        QueueAction::Remove => ArchcarRequest::RemoveQueuedChatInput { queue_id },
        QueueAction::SendNow => {
            send_queued_now(app, thread_id, queue_id);
            return;
        }
        QueueAction::Edit => {
            edit::begin(app, thread_id, queue_id);
            return;
        }
    };
    app.daemon.request(request, move |app, response| refresh(app, response.err()));
}

/// Send one queued message into the running turn, then take it off the
/// queue. If it cannot be sent it stays queued.
fn send_queued_now(app: &mut AppState, thread_id: i64, queue_id: i64) {
    let Some(session) = model::target(app, thread_id).and_then(|target| target.session) else {
        return;
    };
    let chats = &app.screens.workspace.chat;
    let queued = chats.chat(thread_id).and_then(|chat| {
        let mut queue = chat.queue.iter();
        queue.find(|queued| queued.id == queue_id).cloned()
    });
    let Some(queued) = queued else {
        return;
    };
    app.daemon.run(
        move |transport| {
            transport.send(ArchcarRequest::SendInput {
                session_id: session.id,
                input: queued.input,
                visible_input: queued.visible_input,
                kind: queued.kind,
                delivery: archductor_core::archcar::protocol::ArchcarInputDelivery::Immediate,
            })?;
            transport.send(ArchcarRequest::RemoveQueuedChatInput { queue_id })
        },
        move |app, outcome| {
            report(app, copy::QUEUE_FAILED, outcome.err());
            chat::update(app, chat::Msg::Refresh { thread_id });
        },
    );
}

fn sign_in(app: &mut AppState, thread_id: i64) {
    let Some(target) = model::target(app, thread_id) else {
        return;
    };
    if let Some(command) = model::sign_in(app, &target) {
        let (workspace, command) = (target.workspace, command.to_owned());
        terminal::update(app, terminal::Msg::RunInTerminal { workspace, command });
    }
}

fn restart(app: &mut AppState, thread_id: i64) {
    let Some(target) = model::target(app, thread_id) else {
        return;
    };
    app.screens.workspace.composer.chat_mut(thread_id).problem = None;
    send::set_phase(app, thread_id, Phase::Launching);
    let request = ArchcarRequest::EnsureChatThreadSession {
        workspace: target.workspace,
        thread_id,
        kind: target.agent,
        harness: None,
    };
    app.daemon.request(request, move |app, response| match response {
        Ok(_) | Err(DaemonError::Superseded) => {}
        Err(error) => {
            send::set_phase(app, thread_id, Phase::Ready);
            let state = app.screens.workspace.composer.chat_mut(thread_id);
            state.problem = Some(Problem::Change(error.to_string()));
        }
    });
}

/// Which composers are on screen, once a frame: a chat that just came on
/// screen reads what its composer shows, and an open context card the plan's
/// limits when they are old.
pub fn showing(app: &mut AppState) {
    let on_screen = chats::drawn(app);
    if on_screen.iter().any(|thread_id| context::is_open(app, *thread_id)) {
        limits::load_if_stale(app);
    }
    for thread_id in &on_screen {
        edit::settle(app, *thread_id);
    }
    if app.screens.workspace.composer.on_screen == on_screen {
        return;
    }
    let before = std::mem::replace(&mut app.screens.workspace.composer.on_screen, on_screen.clone());
    if on_screen.iter().any(|thread_id| !before.contains(thread_id)) {
        host_setup::load_limits(app);
    }
    for thread_id in on_screen {
        if !before.contains(&thread_id) {
            sources::load_usage(app, thread_id);
            saved::restore(app, thread_id);
        }
    }
    let composer = &app.screens.workspace.composer;
    if !composer.skills.has_answered() {
        sources::load_skills(app);
    }
    if !app.screens.workspace.composer.agents.has_answered() {
        sources::load_agents(app);
    }
    app.screens.workspace.composer.prune();
}

/// The frame hook: save what was typed, a moment after it was, and keep the
/// times of the background work going. Returns whether there is something
/// new to draw.
pub fn on_tick(app: &mut AppState, now: f64, tx: &mut Tx) -> bool {
    if app.screens.workspace.composer.save_is_due(now, tx) {
        save_prefs(app);
    }
    tasks::on_tick(app, now, tx)
}

pub fn on_daemon_event(app: &mut AppState, event: &ArchcarEvent) {
    match event {
        ArchcarEvent::ChatUsageChanged { thread_id }
        | ArchcarEvent::TurnCompleted { thread_id, .. } => {
            if app.screens.workspace.composer.on_screen.contains(thread_id) {
                sources::load_usage(app, *thread_id);
            }
        }
        ArchcarEvent::SessionStarted { thread_id, session_id, kind, .. } if !kind.is_shell() => {
            controls::session_started(app, *thread_id, *session_id);
        }
        ArchcarEvent::SessionReady { thread_id, session_id } => {
            controls::session_started(app, *thread_id, *session_id);
        }
        _ => {}
    }
}

/// Events may have been missed: read again what is on show.
pub fn on_resync(app: &mut AppState) {
    sources::load_skills(app);
    sources::load_agents(app);
    for thread_id in app.screens.workspace.composer.on_screen.clone() {
        sources::load_usage(app, thread_id);
    }
}

/// The chat of the pane with focus, or the one chat of the Archductor page.
pub(super) fn focused_chat(app: &AppState) -> Option<i64> {
    let Some(workspace) = app.nav.workspace() else {
        return crate::screens::archductor::chat_on_screen(app);
    };
    let facts = app.inventory.workspace(workspace)?;
    let lists = &app.screens.workspace.chats;
    chats::selected(app, lists.get(&facts.id)?, facts.id).map(|chat| chat.id.0)
}

#[must_use]
pub fn can_run(app: &AppState, command: CommandId) -> bool {
    let Some(thread_id) = focused_chat(app) else {
        return false;
    };
    match command {
        CommandId::FocusComposer | CommandId::TogglePlanMode => true,
        CommandId::SendImmediately => model::can_send(app, thread_id),
        _ => false,
    }
}

pub fn run_command(app: &mut AppState, command: CommandId, tx: &mut Tx) {
    let Some(thread_id) = focused_chat(app) else {
        return;
    };
    match command {
        CommandId::FocusComposer => match quote::selected(app, thread_id, tx) {
            Some(text) => quote::add(app, thread_id, &text, tx),
            None => tx.focus(keys::input(thread_id), true),
        },
        CommandId::TogglePlanMode => update(app, Msg::TogglePlan { thread_id }),
        CommandId::SendImmediately => {
            let delivery = Delivery::Now;
            update(app, Msg::Send { thread_id, delivery });
        }
        _ => {}
    }
}
