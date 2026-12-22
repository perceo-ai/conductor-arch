//! The live event subscription: one thread that keeps the stream open,
//! hands events to the app in batches, and reopens the stream when it drops
//! or when the selected machine changes.
//!
//! The stream has no replay. Whatever was announced while it was closed is
//! lost, so every reopening is reported and the app re-reads what it shows.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use archductor_core::archcar::protocol::ArchcarEvent;

use super::error::DaemonError;
use super::handle::Daemon;
use super::identity::DaemonId;
use super::limits::Limits;
use super::transport::Transport;
use crate::update::{Msg, update};

/// What the subscription reports, in order.
#[derive(Debug, Clone, PartialEq)]
pub enum Signal {
    /// The stream is open. Events may have been missed before this.
    Up,
    /// Events that arrived together, oldest first, and the daemon they are
    /// about.
    Events {
        from: DaemonId,
        events: Vec<ArchcarEvent>,
    },
    /// The stream is closed; another attempt follows after a wait.
    Down(DaemonError),
    /// The selected machine is now this one. Everything before this signal
    /// was about another.
    Moved { daemon: DaemonId, label: String },
}

/// Start following the daemon's events. Call once, after the window is up.
///
/// # Errors
/// When the OS cannot start the thread. The app still works, without live
/// updates.
pub fn follow(daemon: &Daemon) -> std::io::Result<()> {
    let daemon = daemon.clone();
    let never = Arc::new(AtomicBool::new(false));
    std::thread::Builder::new()
        .name("archductor daemon events".to_owned())
        .spawn(move || {
            let transport = daemon.transport();
            run(transport.as_ref(), Limits::LIVE, &never, |signal| {
                daemon.apply(move |state| deliver(state, signal));
            });
        })
        .map(drop)
}

/// Apply one signal to the app, as a single state change.
pub(super) fn deliver(state: &mut crate::state::AppState, signal: Signal) {
    match signal {
        Signal::Up => update(state, Msg::Connected),
        Signal::Down(error) => update(state, Msg::Disconnected(Some(error.to_string()))),
        Signal::Moved { daemon, label } => update(state, Msg::MachineChanged { daemon, label }),
        // A batch that was already on its way when the app switched is
        // about the machine it left.
        Signal::Events { from, events } if from == state.daemon.identity() => {
            for event in events {
                update(state, Msg::Daemon(Box::new(event)));
            }
        }
        Signal::Events { .. } => {}
    }
}

/// Why a stream stopped being read.
enum Ended {
    Dropped,
    /// The selection moved, or the loop was asked to stop.
    Interrupted,
}

/// The subscription loop. Returns when `stop` is set.
pub(super) fn run(
    transport: &dyn Transport,
    limits: Limits,
    stop: &AtomicBool,
    mut emit: impl FnMut(Signal),
) {
    let mut listening_to = transport.identity();
    let mut failures = 0_u32;
    while !stop.load(Ordering::Relaxed) {
        let selected = transport.identity();
        if selected != listening_to {
            listening_to = selected;
            failures = 0;
            emit(Signal::Moved {
                daemon: listening_to.clone(),
                label: transport.label(),
            });
        }
        let error = match transport.subscribe() {
            Ok(events) => {
                failures = 0;
                emit(Signal::Up);
                match pump(transport, &events, &listening_to, limits, stop, &mut emit) {
                    Ended::Interrupted => continue,
                    Ended::Dropped => DaemonError::Unreachable("the event stream closed".into()),
                }
            }
            Err(error) => error,
        };
        emit(Signal::Down(error));
        wait(
            transport,
            &listening_to,
            limits.retry_delay(failures),
            limits,
            stop,
        );
        failures = failures.saturating_add(1);
    }
}

/// Read one open stream until it drops, the selection moves, or `stop`.
fn pump(
    transport: &dyn Transport,
    events: &Receiver<ArchcarEvent>,
    listening_to: &DaemonId,
    limits: Limits,
    stop: &AtomicBool,
    emit: &mut impl FnMut(Signal),
) -> Ended {
    let mut checked = Instant::now();
    loop {
        match events.recv_timeout(limits.watch_interval) {
            Ok(first) => {
                let mut batch = vec![first];
                batch.extend(events.try_iter().take(limits.event_batch.saturating_sub(1)));
                emit(Signal::Events {
                    from: listening_to.clone(),
                    events: batch,
                });
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return Ended::Dropped,
        }
        if stop.load(Ordering::Relaxed) {
            return Ended::Interrupted;
        }
        if checked.elapsed() >= limits.watch_interval {
            checked = Instant::now();
            if transport.identity() != *listening_to {
                return Ended::Interrupted;
            }
        }
    }
}

/// Sleep for `delay`, waking early when the selection moves or on `stop`.
fn wait(
    transport: &dyn Transport,
    listening_to: &DaemonId,
    delay: Duration,
    limits: Limits,
    stop: &AtomicBool,
) {
    let until = Instant::now() + delay;
    loop {
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() || stop.load(Ordering::Relaxed) {
            return;
        }
        std::thread::sleep(left.min(limits.watch_interval));
        if transport.identity() != *listening_to {
            return;
        }
    }
}

#[cfg(test)]
mod tests;
