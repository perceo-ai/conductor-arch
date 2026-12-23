//! The subscription loop against the fake daemon, on a real thread with
//! millisecond limits.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::thread::JoinHandle;
use std::time::Duration;

use archductor_core::archcar::protocol::ArchcarEvent;

use super::{Signal, run};
use crate::daemon::fake::FakeDaemon;
use crate::daemon::{DaemonError, DaemonId, Limits};

const FAST: Limits = Limits {
    request_timeout: Duration::from_secs(1),
    retry_first: Duration::from_millis(10),
    retry_longest: Duration::from_millis(40),
    watch_interval: Duration::from_millis(5),
    event_batch: 3,
};

/// Long enough for the loop to act, short enough to keep the suite quick.
const PATIENCE: Duration = Duration::from_secs(5);

struct Following {
    signals: Receiver<Signal>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Following {
    fn start(daemon: &FakeDaemon) -> Self {
        let (sender, signals) = channel();
        let stop = Arc::new(AtomicBool::new(false));
        let (daemon, flag) = (daemon.clone(), Arc::clone(&stop));
        let thread = std::thread::spawn(move || {
            run(&daemon, FAST, &flag, |signal| {
                let _ = sender.send(signal);
            });
        });
        Self {
            signals,
            stop,
            thread: Some(thread),
        }
    }

    fn next(&self) -> Signal {
        self.signals
            .recv_timeout(PATIENCE)
            .expect("the subscription loop reported nothing")
    }

    /// The next signal that is not a `Down` (retries repeat those).
    fn next_progress(&self) -> Signal {
        loop {
            match self.next() {
                Signal::Down(_) => {}
                signal => return signal,
            }
        }
    }
}

impl Drop for Following {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn changed() -> ArchcarEvent {
    ArchcarEvent::ArchductorsChanged {}
}

fn wait_for_subscriber(daemon: &FakeDaemon) {
    let deadline = std::time::Instant::now() + PATIENCE;
    while daemon.subscriber_count() == 0 {
        assert!(std::time::Instant::now() < deadline, "never subscribed");
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn events_arrive_tagged_with_the_daemon_they_are_about() {
    let daemon = FakeDaemon::new();
    let following = Following::start(&daemon);
    assert_eq!(following.next(), Signal::Up);
    daemon.push_event(&changed());
    assert_eq!(
        following.next(),
        Signal::Events {
            from: DaemonId::Local,
            events: vec![changed()]
        }
    );
}

#[test]
fn a_burst_is_delivered_in_batches_no_larger_than_the_limit() {
    let daemon = FakeDaemon::new();
    // Hold the loop off the stream until the whole burst is queued.
    daemon.set_unreachable(Some("starting"));
    let following = Following::start(&daemon);
    assert!(matches!(following.next(), Signal::Down(_)));
    daemon.set_unreachable(None);
    assert_eq!(following.next_progress(), Signal::Up);
    wait_for_subscriber(&daemon);
    // The loop may wake between pushes, so count events, not batches.
    for _ in 0..7 {
        daemon.push_event(&changed());
    }
    let mut seen = 0;
    while seen < 7 {
        let Signal::Events { events, .. } = following.next() else {
            panic!("expected events");
        };
        assert!(
            events.len() <= FAST.event_batch,
            "batch of {}",
            events.len()
        );
        seen += events.len();
    }
    assert_eq!(seen, 7);
}

#[test]
fn a_dropped_stream_is_reported_and_reopened() {
    let daemon = FakeDaemon::new();
    let following = Following::start(&daemon);
    assert_eq!(following.next(), Signal::Up);
    wait_for_subscriber(&daemon);

    daemon.drop_streams();
    assert!(matches!(
        following.next(),
        Signal::Down(DaemonError::Unreachable(_))
    ));
    // `Up` again is the cue to re-read: the stream has no replay.
    assert_eq!(following.next_progress(), Signal::Up);
    assert_eq!(daemon.subscriptions(), 2);

    daemon.push_event(&changed());
    assert!(matches!(following.next(), Signal::Events { .. }));
}

#[test]
fn an_unreachable_daemon_is_retried_until_it_answers() {
    let daemon = FakeDaemon::new();
    daemon.set_unreachable(Some("connection refused"));
    let following = Following::start(&daemon);
    for _ in 0..3 {
        assert_eq!(
            following.next(),
            Signal::Down(DaemonError::Unreachable("connection refused".into()))
        );
    }
    daemon.set_unreachable(None);
    assert_eq!(following.next_progress(), Signal::Up);
}

#[test]
fn a_selection_changed_elsewhere_moves_the_stream_to_the_new_machine() {
    let daemon = FakeDaemon::new();
    let following = Following::start(&daemon);
    assert_eq!(following.next(), Signal::Up);
    wait_for_subscriber(&daemon);

    // What `archductor remote use devbox` in a terminal does.
    daemon.set_identity(DaemonId::Saved("devbox".into()));
    assert_eq!(
        following.next(),
        Signal::Moved {
            daemon: DaemonId::Saved("devbox".into()),
            label: "devbox".into()
        }
    );
    assert_eq!(following.next(), Signal::Up);
    wait_for_subscriber(&daemon);
    daemon.push_event(&changed());
    assert_eq!(
        following.next(),
        Signal::Events {
            from: DaemonId::Saved("devbox".into()),
            events: vec![changed()]
        }
    );
}

#[test]
fn a_selection_change_cuts_a_retry_wait_short() {
    let slow = Limits {
        retry_first: PATIENCE * 4,
        retry_longest: PATIENCE * 4,
        ..FAST
    };
    let daemon = FakeDaemon::new();
    daemon.set_unreachable(Some("down"));
    let (sender, signals) = channel();
    let stop = Arc::new(AtomicBool::new(false));
    let (wire, flag) = (daemon.clone(), Arc::clone(&stop));
    let thread = std::thread::spawn(move || {
        run(&wire, slow, &flag, |signal| {
            let _ = sender.send(signal);
        });
    });
    assert!(matches!(
        signals.recv_timeout(PATIENCE),
        Ok(Signal::Down(_))
    ));
    daemon.set_unreachable(None);
    daemon.set_identity(DaemonId::Saved("devbox".into()));
    assert!(matches!(
        signals.recv_timeout(PATIENCE),
        Ok(Signal::Moved { .. })
    ));
    assert_eq!(signals.recv_timeout(PATIENCE), Ok(Signal::Up));
    stop.store(true, Ordering::Relaxed);
    thread.join().unwrap();
}
