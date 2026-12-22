//! Test-only seams in the archcar input path.
//!
//! Compiled in only with the `test-handoff-delay` feature, which the CLI's
//! integration tests turn on through a dev-dependency. Release and ordinary
//! builds get the empty versions below, so nothing here ships.

/// Stalls right after an input has been handed to the provider (the session
/// command sent, or the turn written to the provider's stdin) for
/// `ARCHDUCTOR_TEST_HANDOFF_DELAY_MS` milliseconds. A test widens the gap
/// between handoff and the rest of the bookkeeping this way, so a `session
/// send` can land in it deterministically.
#[cfg(feature = "test-handoff-delay")]
pub(crate) fn pause_after_provider_handoff() {
    let delay = std::env::var("ARCHDUCTOR_TEST_HANDOFF_DELAY_MS")
        .ok()
        .and_then(|value| value.parse::<u64>().ok());
    if let Some(delay) = delay {
        std::thread::sleep(std::time::Duration::from_millis(delay));
    }
}

#[cfg(not(feature = "test-handoff-delay"))]
#[inline(always)]
pub(crate) fn pause_after_provider_handoff() {}

/// Stalls a session loop for `ARCHDUCTOR_TEST_HANDOFF_PICKUP_DELAY_MS`
/// milliseconds when it takes a `SendInput` off its channel, before it marks
/// the session busy itself. The queue drain marks the session busy before it
/// sends; with this stall, the loop's own mark cannot be what closes the gap
/// behind the drain's send, so a test can pin the drain's mark on its own.
#[cfg(feature = "test-handoff-delay")]
pub(crate) fn pause_before_session_takes_input() {
    let delay = std::env::var("ARCHDUCTOR_TEST_HANDOFF_PICKUP_DELAY_MS")
        .ok()
        .and_then(|value| value.parse::<u64>().ok());
    if let Some(delay) = delay {
        std::thread::sleep(std::time::Duration::from_millis(delay));
    }
}

#[cfg(not(feature = "test-handoff-delay"))]
#[inline(always)]
pub(crate) fn pause_before_session_takes_input() {}

/// Stalls the daemon's event pump for
/// `ARCHDUCTOR_TEST_TURN_BOUNDARY_MARK_DELAY_MS` milliseconds when it handles a
/// `TurnCompleted`, before it marks the session ready for it. The session loop
/// has marked the session ready itself by then, so a test can open the next
/// turn with a `session send` before this late mark lands.
#[cfg(feature = "test-handoff-delay")]
pub(crate) fn pause_before_turn_boundary_ready_mark() {
    let delay = std::env::var("ARCHDUCTOR_TEST_TURN_BOUNDARY_MARK_DELAY_MS")
        .ok()
        .and_then(|value| value.parse::<u64>().ok());
    if let Some(delay) = delay {
        std::thread::sleep(std::time::Duration::from_millis(delay));
    }
}

#[cfg(not(feature = "test-handoff-delay"))]
#[inline(always)]
pub(crate) fn pause_before_turn_boundary_ready_mark() {}

/// When set, and the path it names exists, `durable_thread_is_first_user_turn`
/// returns this as an Err instead of reading chat history -- lets a test force
/// the dropped-`SendInput`-above-the-readiness-write path deterministically,
/// for one specific send, by creating the marker file only once earlier sends
/// (e.g. the one that starts the session) must still succeed.
#[cfg(feature = "test-handoff-delay")]
pub(crate) fn forced_first_turn_check_failure() -> Option<String> {
    let path = std::env::var_os("ARCHDUCTOR_TEST_FORCE_FIRST_TURN_CHECK_ERROR_PATH")?;
    std::path::Path::new(&path).exists().then(|| {
        format!(
            "forced failure via test seam: {}",
            std::path::Path::new(&path).display()
        )
    })
}

#[cfg(not(feature = "test-handoff-delay"))]
#[inline(always)]
pub(crate) fn forced_first_turn_check_failure() -> Option<String> {
    None
}

/// When `ARCHDUCTOR_TEST_FORCE_FIRST_TURN_CHECK_ERROR_PATH` is set, appends a
/// line to that path with `.ready-handled` added each time the daemon's event
/// pump finishes handling a `SessionReady`, queue drain included.
///
/// A loop sends `TurnCompleted` and then `SessionReady` as a turn ends, and
/// `status` reports the session finished once the first is handled. The second
/// still waits in the pump, and it drains the thread's queue: a send that
/// lands first and has its input requeued by a forced failure can see that
/// drain claim the input straight back off the queue. A test counts these
/// lines to know the turn's last drain has run before it arms the failure.
#[cfg(feature = "test-handoff-delay")]
pub(crate) fn note_session_ready_handled() {
    use std::io::Write;
    let Some(mut path) = std::env::var_os("ARCHDUCTOR_TEST_FORCE_FIRST_TURN_CHECK_ERROR_PATH")
    else {
        return;
    };
    path.push(".ready-handled");
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let _ = writeln!(file, "ready");
    }
}

#[cfg(not(feature = "test-handoff-delay"))]
#[inline(always)]
pub(crate) fn note_session_ready_handled() {}

/// How long a direct send waits to hear what the session loop made of it.
///
/// While the forced first-turn-check failure above is armed, the send waits for
/// the loop's real answer (up to 10s) instead of the daemon's short
/// confirmation window. The loop answers a forced failure only after it has put
/// the input back on the chat's queue, a SQLite write measured at ~190ms of the
/// 250ms window under the full parallel suite; when it overran, the send reported
/// "not confirmed" and a test asserting the "queued" answer failed by the
/// clock, not by the behaviour. Arming is the test saying it wants that
/// answer, so the wait keys off the same sentinel and every other send keeps
/// the product window.
#[cfg(feature = "test-handoff-delay")]
pub(crate) fn input_write_confirmation_window(window: std::time::Duration) -> std::time::Duration {
    if forced_first_turn_check_failure().is_some() {
        window.max(std::time::Duration::from_secs(10))
    } else {
        window
    }
}

#[cfg(not(feature = "test-handoff-delay"))]
#[inline(always)]
pub(crate) fn input_write_confirmation_window(window: std::time::Duration) -> std::time::Duration {
    window
}

/// When `ARCHDUCTOR_TEST_HOLD_CLAUDE_READY_PATH` is set, holds a new Claude
/// session loop just before it reports the transport ready, until the file it
/// names exists. The session stays registered and `starting` meanwhile, so a
/// test can land a `session send` in the window between the daemon handing out
/// the session id and the transport coming up -- or never create the file and
/// watch the send time out. Gives up after 30s so a forgotten hold cannot wedge
/// a test daemon's session forever.
#[cfg(feature = "test-handoff-delay")]
pub(crate) fn hold_before_claude_transport_ready() {
    let Some(path) = std::env::var_os("ARCHDUCTOR_TEST_HOLD_CLAUDE_READY_PATH") else {
        return;
    };
    let path = std::path::Path::new(&path);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while !path.exists() && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

#[cfg(not(feature = "test-handoff-delay"))]
#[inline(always)]
pub(crate) fn hold_before_claude_transport_ready() {}

/// When `ARCHDUCTOR_TEST_NOT_READY_STATUS_SEEN_PATH` is set, creates that file
/// the first time the daemon answers a status request with `ready=false`. A
/// test that releases a held session only once this file exists knows the
/// `session send` under test has already seen the session not ready, so it
/// cannot slip past the wait by checking after the release.
#[cfg(feature = "test-handoff-delay")]
pub(crate) fn note_not_ready_status_served() {
    if let Some(path) = std::env::var_os("ARCHDUCTOR_TEST_NOT_READY_STATUS_SEEN_PATH") {
        let _ = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path);
    }
}

#[cfg(not(feature = "test-handoff-delay"))]
#[inline(always)]
pub(crate) fn note_not_ready_status_served() {}
