//! The live event subscription: one thread that keeps the stream open,
//! forwards every event into `update`, and reconnects when it drops.

use std::time::Duration;

use super::handle::Daemon;
use crate::update::{Msg, update};

/// How long to wait before the first reconnect, and the longest wait after
/// repeated failures.
const RETRY_FIRST: Duration = Duration::from_secs(1);
const RETRY_LONGEST: Duration = Duration::from_secs(15);

/// Start following the daemon's events. Call once, after the window is up.
///
/// # Errors
/// When the OS cannot start the thread. The app still works, without live
/// updates.
pub fn follow(daemon: &Daemon) -> std::io::Result<()> {
    let daemon = daemon.clone();
    std::thread::Builder::new()
        .name("archductor daemon events".to_owned())
        .spawn(move || {
            let mut wait = RETRY_FIRST;
            loop {
                let reason = match daemon.transport().subscribe() {
                    Ok(events) => {
                        wait = RETRY_FIRST;
                        daemon.apply(|state| update(state, Msg::Connected));
                        for event in events {
                            daemon.apply(move |state| update(state, Msg::Daemon(Box::new(event))));
                        }
                        None
                    }
                    Err(error) => Some(error.to_string()),
                };
                daemon.apply(move |state| update(state, Msg::Disconnected(reason)));
                std::thread::sleep(wait);
                wait = (wait * 2).min(RETRY_LONGEST);
            }
        })
        .map(drop)
}
