//! What happens when something panics.
//!
//! The window's job includes explaining what is wrong, so one failed handler
//! must not take it down. Two parts:
//!
//! - [`install`] writes every panic, from any thread, to the log with where
//!   it happened. A bug report then has the cause even though nothing was
//!   printed anywhere a person looks.
//! - `app::build` turns on Rune's panic recovery, so a panic in a view or a
//!   handler drops that one update and the window keeps running.
//!
//! There is no native crash dump: Rune does not make one, and neither did
//! the Electron app.

use std::panic::PanicHookInfo;

use super::{Category, Log};

/// Log panics to `log`. The hook that was there before still runs after, so
/// the message reaches stderr as usual.
pub fn install(log: Log) {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |panic| {
        log.write(Category::Crash, &describe(panic));
        previous(panic);
    }));
}

/// `thread 'main' panicked at src/x.rs:1:2: the message`.
fn describe(panic: &PanicHookInfo<'_>) -> String {
    let payload = panic.payload();
    let message = payload
        .downcast_ref::<&str>()
        .copied()
        .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
        .unwrap_or("no message");
    let thread = std::thread::current();
    let thread = thread.name().unwrap_or("unnamed");
    match panic.location() {
        Some(location) => format!("thread '{thread}' panicked at {location}: {message}"),
        None => format!("thread '{thread}' panicked: {message}"),
    }
}
