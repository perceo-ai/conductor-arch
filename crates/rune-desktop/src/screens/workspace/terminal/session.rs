//! Talking to a terminal's shell: its input, its size, its screen, and the
//! daemon's news about it.

use archductor_core::archcar::protocol::{
    ArchcarEvent, ArchcarInputDelivery, ArchcarInputKind, ArchcarRequest, ArchcarResponse,
};
use archductor_core::session_kind::SessionKind;

use super::state::{Attached, Phase, TerminalId};
use super::surface;
use super::update::{Msg, docks, update, with_dock};
use crate::daemon::DaemonError;
use crate::expect_response;
use crate::state::AppState;

/// Stop a shell. The daemon answers once the shell's whole process tree is
/// down, so the answer says whether anything outlived it.
pub(super) fn stop_session(
    app: &AppState,
    session: i64,
    done: impl FnOnce(&mut AppState, Result<usize, DaemonError>) + Send + 'static,
) {
    let request = ArchcarRequest::KillSession {
        session_id: session,
    };
    app.daemon.request(request, move |app, response| {
        let survivors = response.and_then(|response| {
            expect_response!(
                response,
                ArchcarResponse::SessionKilled { survivors, .. } => survivors.len()
            )
        });
        done(app, survivors);
    });
}

pub(super) fn send_input(app: &mut AppState, workspace: String, id: TerminalId) {
    let ready = docks(app)
        .existing_mut(&workspace)
        .and_then(|dock| dock.terminal_mut(id))
        .and_then(|terminal| Some((terminal.session?, terminal.input.take()?)));
    let Some((session, bytes)) = ready else {
        return;
    };
    let request = ArchcarRequest::SendInput {
        session_id: session,
        input: bytes,
        visible_input: None,
        kind: ArchcarInputKind::RawTerminal,
        delivery: ArchcarInputDelivery::default(),
    };
    app.daemon
        .request(request, move |app, _| update(app, Msg::Sent { workspace, id }));
}

/// Tell the shell how big its terminal is, if that is news to it. A shell
/// wraps its own output, so the terminal only reads right when the shell's
/// width follows the dock's.
pub(super) fn tell_size(app: &mut AppState, workspace: &str, id: TerminalId) {
    let news = docks(app).existing_mut(workspace).and_then(|dock| {
        let size = dock.size?;
        let terminal = dock.terminal_mut(id)?;
        let session = terminal.session?;
        if terminal.told_size == Some(size) || terminal.phase != Phase::Running {
            return None;
        }
        terminal.told_size = Some(size);
        Some((session, size))
    });
    if let Some((session, size)) = news {
        let request = ArchcarRequest::ResizeSession {
            session_id: session,
            rows: size.rows,
            cols: size.cols,
        };
        // The shell redraws at the new size and that arrives as a screen
        // change; the answer itself carries nothing.
        app.daemon.request(request, |_, _| {});
    }
}

/// Read a terminal's screen: one read at a time, and one more behind it.
pub(super) fn read_screen(app: &mut AppState, session: i64) {
    let Some((workspace, id)) = docks(app).find_session(session) else {
        return;
    };
    let mut start = false;
    with_dock(app, &workspace, |dock| {
        if let Some(terminal) = dock.terminal_mut(id) {
            if terminal.sync.in_flight {
                terminal.sync.stale = true;
            } else {
                terminal.sync.in_flight = true;
                start = true;
            }
        }
    });
    if !start {
        return;
    }
    let request = ArchcarRequest::GetSessionScreen {
        session_id: session,
    };
    app.daemon.request(request, move |app, response| {
        let result = response.and_then(|response| {
            expect_response!(response, ArchcarResponse::SessionScreen { screen, .. } => screen)
        });
        update(app, Msg::ScreenRead { session, result });
    });
}

pub(super) fn screen_read(app: &mut AppState, session: i64, result: &Result<String, DaemonError>) {
    let Some((workspace, _)) = docks(app).find_session(session) else {
        return;
    };
    let mut again = false;
    with_dock(app, &workspace, |dock| {
        if let Some(terminal) = dock.terminal_for_session(session) {
            terminal.sync.in_flight = false;
            again = std::mem::take(&mut terminal.sync.stale);
            // A failed read keeps the last screen: the next change retries.
            if let Ok(snapshot) = result
                && let Some(applied) = terminal.screen.apply(snapshot)
            {
                surface::redraw(
                    &mut terminal.drawn,
                    &terminal.screen,
                    applied,
                    &terminal.near,
                );
            }
        }
    });
    if again {
        read_screen(app, session);
    }
}

/// Daemon events were missed, and a screen change may be among them: read
/// every running shell's screen again.
pub fn on_resync(app: &mut AppState) {
    let sessions: Vec<i64> = docks(app)
        .docks_mut()
        .flat_map(|(_, dock)| &dock.terminals)
        .filter(|terminal| terminal.phase == Phase::Running)
        .filter_map(|terminal| terminal.session)
        .collect();
    for session in sessions {
        read_screen(app, session);
    }
}

pub fn on_daemon_event(app: &mut AppState, event: &ArchcarEvent) {
    match event {
        // A replayed session is one the daemon already had, not the answer
        // to a tab that is waiting.
        ArchcarEvent::SessionStarted {
            session_id,
            workspace,
            kind,
            replayed: false,
            ..
        } if *kind == SessionKind::SHELL => session_started(app, workspace, *session_id),
        ArchcarEvent::SessionScreenUpdated { session_id } => read_screen(app, *session_id),
        ArchcarEvent::SessionExited {
            session_id,
            exit_code,
        } => {
            if let Some((workspace, _)) = docks(app).find_session(*session_id) {
                with_dock(app, &workspace, |dock| {
                    if let Some(terminal) = dock.terminal_for_session(*session_id) {
                        terminal.phase = Phase::Exited(*exit_code);
                        terminal.input.clear();
                    }
                });
            }
        }
        ArchcarEvent::SessionError {
            session_id: None,
            thread_id: None,
            message,
            ..
        } => shell_start_failed(app, message),
        ArchcarEvent::WorkspaceRenamed {
            old_name, new_name, ..
        } => docks(app).rename_workspace(old_name, new_name),
        _ => {}
    }
}

fn session_started(app: &mut AppState, workspace: &str, session: i64) {
    let attached = docks(app)
        .existing_mut(workspace)
        .and_then(|dock| dock.attach(session));
    match attached {
        Some(Attached::Tab(id)) => {
            tell_size(app, workspace, id);
            read_screen(app, session);
            send_input(app, workspace.to_owned(), id);
        }
        // Its tab was closed while it was starting.
        Some(Attached::Unwanted) => stop_session(app, session, |_, _| {}),
        None => {}
    }
}

/// A shell failed to start somewhere. The event names no workspace, so it is
/// only believed when exactly one tab in the whole app is waiting.
fn shell_start_failed(app: &mut AppState, reason: &str) {
    let mut waiting = docks(app).docks_mut().filter(|(_, dock)| dock.waiting() > 0);
    if let (Some((_, dock)), None) = (waiting.next(), waiting.next())
        && dock.waiting() == 1
    {
        dock.start_failed(reason.to_owned());
    }
}
