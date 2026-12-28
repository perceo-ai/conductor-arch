//! Every change to the dock's tabs and terminals. The consoles' changes are
//! in [`console`](super::console).

use std::ops::Range;

use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse};
use archductor_core::session_kind::SessionKind;
use rune::Tx;

use super::console;
use super::session::{read_screen, screen_read, send_input, stop_session, tell_size};
use super::limits::{RUN_LOG_POLL_SECONDS, RUN_LOG_WAKE};
use super::seams::{CONFIRM_CLOSING_A_LIVE_TERMINAL, Notice};
use super::state::{Dock, GridSize, Phase, State, Tab, TerminalId};
use super::surface;
use crate::daemon::DaemonError;
use crate::expect_response;
use crate::state::AppState;
use crate::strings::terminal as copy;
use crate::ui::overlay;
use crate::ui::toast::Toast;
use crate::update::save_prefs;

pub enum Msg {
    /// The workspace's dock came on screen.
    Show { workspace: String },
    SetExpanded(bool),
    Select { workspace: String, tab: Tab },
    OpenTerminal { workspace: String },
    /// Open a terminal and run `command` in it once its shell is up.
    RunInTerminal { workspace: String, command: String },
    /// Close a terminal, asking first when its shell is still running.
    Close { workspace: String, id: TerminalId },
    ConfirmClose { workspace: String },
    KeepOpen { workspace: String },
    /// The daemon answered a request to stop a closed terminal's shell.
    /// `Ok` holds how many of its processes outlived it.
    Stopped {
        workspace: String,
        number: usize,
        result: Result<usize, DaemonError>,
    },
    /// Bytes for the shell: keys or a paste.
    Typed {
        workspace: String,
        id: TerminalId,
        bytes: String,
    },
    /// The daemon answered a send.
    Sent { workspace: String, id: TerminalId },
    /// The terminal area was measured.
    Resized { workspace: String, size: GridSize },
    /// A terminal scrolled far enough that other rows are near its screen.
    Scrolled {
        workspace: String,
        id: TerminalId,
        near: Range<usize>,
    },
    ScreenRead {
        session: i64,
        result: Result<String, DaemonError>,
    },
    DismissNotice { workspace: String },
    Console(console::Msg),
}

pub(super) const fn docks(app: &mut AppState) -> &mut State {
    &mut app.screens.workspace.terminal
}

pub fn update(app: &mut AppState, msg: Msg) {
    match msg {
        Msg::Show { workspace } => {
            let sessions: Vec<i64> = docks(app)
                .dock_mut(&workspace)
                .terminals
                .iter()
                .filter_map(|terminal| terminal.session)
                .collect();
            // Screens are only re-read on change, and a change can be missed
            // while the connection is down.
            for session in sessions {
                read_screen(app, session);
            }
            console::update(app, console::Msg::Load { workspace });
        }
        Msg::SetExpanded(expanded) => set_expanded(app, expanded),
        Msg::Select { workspace, tab } => {
            let state = docks(app);
            let dock = state.dock_mut(&workspace);
            // A press on a tab's close button also reaches the tab, after
            // the terminal is gone.
            if let Tab::Terminal(id) = tab
                && dock.terminal(id).is_none()
            {
                return;
            }
            dock.tab = tab;
            set_expanded(app, true);
            // The settings may have changed since the console last showed.
            if matches!(tab, Tab::Setup | Tab::Run) {
                let workspace = workspace.clone();
                console::update(app, console::Msg::ReadScripts { workspace });
            }
            if tab == Tab::Run {
                console::update(app, console::Msg::ReadLog { workspace });
            }
        }
        Msg::OpenTerminal { workspace } => {
            open_terminal(app, workspace);
        }
        Msg::RunInTerminal { workspace, command } => {
            let Some(id) = open_terminal(app, workspace.clone()) else {
                overlay::toast(app, Toast::error(copy::TERMINAL_LIMIT));
                return;
            };
            with_dock(app, &workspace, |dock| {
                if let Some(terminal) = dock.terminal_mut(id) {
                    terminal.input.push(&format!("{command}\r"));
                }
            });
        }
        Msg::Close { workspace, id } => {
            let Some(dock) = docks(app).existing_mut(&workspace) else {
                return;
            };
            let live = dock
                .terminal(id)
                .is_some_and(|terminal| terminal.phase.is_live());
            if live && CONFIRM_CLOSING_A_LIVE_TERMINAL {
                dock.closing = Some(id);
            } else {
                close(app, workspace, id);
            }
        }
        Msg::ConfirmClose { workspace } => {
            let closing = docks(app)
                .existing_mut(&workspace)
                .and_then(|dock| dock.closing.take());
            if let Some(id) = closing {
                close(app, workspace, id);
            }
        }
        Msg::KeepOpen { workspace } => with_dock(app, &workspace, |dock| dock.closing = None),
        Msg::Stopped {
            workspace,
            number,
            result,
        } => {
            let problem = match result {
                Ok(0) => return,
                Ok(_) => copy::processes_outlived(number),
                Err(error) => copy::close_failed(number, &error.to_string()),
            };
            with_dock(app, &workspace, |dock| {
                dock.notice = Some(Notice::problem(problem));
            });
        }
        Msg::Typed {
            workspace,
            id,
            bytes,
        } => {
            with_dock(app, &workspace, |dock| {
                if let Some(terminal) = dock.terminal_mut(id)
                    && terminal.phase.is_live()
                {
                    terminal.input.push(&bytes);
                }
            });
            send_input(app, workspace, id);
        }
        Msg::Sent { workspace, id } => {
            with_dock(app, &workspace, |dock| {
                if let Some(terminal) = dock.terminal_mut(id) {
                    terminal.input.sent();
                }
            });
            send_input(app, workspace, id);
        }
        Msg::Resized { workspace, size } => {
            let ids: Vec<TerminalId> = {
                let dock = docks(app).dock_mut(&workspace);
                dock.size = Some(size);
                dock.terminals.iter().map(|terminal| terminal.id).collect()
            };
            for id in ids {
                tell_size(app, &workspace, id);
            }
        }
        Msg::Scrolled {
            workspace,
            id,
            near,
        } => with_dock(app, &workspace, |dock| {
            if let Some(terminal) = dock.terminal_mut(id) {
                surface::move_near(&mut terminal.drawn, &terminal.near, &near);
                terminal.near = near;
            }
        }),
        Msg::ScreenRead { session, result } => screen_read(app, session, &result),
        Msg::DismissNotice { workspace } => with_dock(app, &workspace, |dock| dock.notice = None),
        Msg::Console(msg) => console::update(app, msg),
    }
}

/// Show or hide the docks' bodies, and remember the choice.
fn set_expanded(app: &mut AppState, expanded: bool) {
    if app.prefs.window.terminal_dock_open != expanded {
        app.prefs.window.terminal_dock_open = expanded;
        save_prefs(app);
    }
}

/// Change a dock that already exists. Answers for a workspace whose dock is
/// gone are dropped here.
pub(super) fn with_dock(app: &mut AppState, workspace: &str, change: impl FnOnce(&mut Dock)) {
    if let Some(dock) = docks(app).existing_mut(workspace) {
        change(dock);
    }
}

/// None when no more terminals fit.
fn open_terminal(app: &mut AppState, workspace: String) -> Option<TerminalId> {
    let scrollback = usize::try_from(app.appearance.terminal_scrollback).unwrap_or(usize::MAX);
    let state = docks(app);
    let id = state.dock_mut(&workspace).open_terminal(scrollback)?;
    set_expanded(app, true);
    let request = ArchcarRequest::SpawnSession {
        workspace: workspace.clone(),
        kind: SessionKind::SHELL,
        harness: None,
    };
    app.daemon.request(request, move |app, response| {
        // Success says only that a shell is on its way; `session_started`
        // brings it. A refusal means none is coming for this request.
        let queued = response.and_then(|response| {
            expect_response!(response, ArchcarResponse::SessionSpawnQueued { .. } => ())
        });
        if let Err(error) = queued {
            start_failed(app, &workspace, error.to_string());
        }
    });
    Some(id)
}

/// A request for a shell failed. The failure does not say which request, so
/// it is only believed when one request is waiting.
fn start_failed(app: &mut AppState, workspace: &str, reason: String) {
    with_dock(app, workspace, |dock| {
        if dock.waiting() == 1 {
            dock.start_failed(reason);
        }
    });
}

fn close(app: &mut AppState, workspace: String, id: TerminalId) {
    let Some(closed) = docks(app)
        .existing_mut(&workspace)
        .and_then(|dock| dock.remove_terminal(id))
    else {
        return;
    };
    let (Some(session), Phase::Running) = (closed.session, &closed.phase) else {
        return;
    };
    let number = closed.number;
    stop_session(app, session, move |app, result| {
        update(
            app,
            Msg::Stopped {
                workspace,
                number,
                result,
            },
        );
    });
}

/// Called at the start of every frame. Reads the run log on a timer while
/// the Run console is on screen and its script is live, and once more when
/// the script stops, so the last lines are not lost.
pub fn on_tick(app: &mut AppState, now: f64, tx: &mut Tx) -> bool {
    let Some(workspace) = app.nav.workspace().map(str::to_owned) else {
        return false;
    };
    let live = console::run_is_live(app, &workspace);
    let expanded = app.prefs.window.terminal_dock_open;
    let state = docks(app);
    let Some(dock) = state.existing_mut(&workspace) else {
        return false;
    };
    let watching = live && expanded && dock.tab == Tab::Run;
    match (watching, dock.log.next_poll) {
        (false, None) => return false,
        (true, Some(due)) if now < due => {
            tx.wake_at_key(RUN_LOG_WAKE, due);
            return false;
        }
        // The script stopped, or the console went away: read once more so
        // the last lines are not lost, then stop the timer.
        (false, Some(_)) => {
            dock.log.next_poll = None;
            tx.cancel_wake(RUN_LOG_WAKE);
        }
        (true, _) => {
            let next = now + RUN_LOG_POLL_SECONDS;
            dock.log.next_poll = Some(next);
            tx.wake_at_key(RUN_LOG_WAKE, next);
        }
    }
    console::update(app, console::Msg::ReadLog { workspace });
    true
}
