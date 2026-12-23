//! The parity sweep (WP-30A): what the chat tabs say when the daemon will
//! not do what was asked. Electron said nothing for most of these; Rune
//! says why (`docs/rune/WP-30-CHECKLIST.md`, row 1.4.01).

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use archductor_core::archcar::protocol::{ArchcarChatThread, ArchcarRequest, ArchcarResponse};

use super::super::closed_menu;
use super::{TALKED, WORKSPACE, daemon, open, shown, thread};
use crate::state::Route;
use crate::strings::chat_tabs as copy;
use crate::testing::{Harness, fixtures};

fn two() -> Vec<ArchcarChatThread> {
    vec![thread(TALKED, "Retry queue"), thread(8, "Flaky sync test")]
}

fn refused() -> ArchcarResponse {
    ArchcarResponse::Error {
        message: "the daemon is busy".to_owned(),
    }
}

/// Chat tabs, "Create": a chat the daemon will not make says so, and the
/// reader stays on the chat they were in.
#[test]
fn a_chat_that_cannot_be_made_says_so() {
    let (mut harness, chats) = open(two());
    harness.daemon.respond(|request| {
        matches!(request, ArchcarRequest::CreateChatThread { .. }).then(refused)
    });
    harness.click("chat-new-1");
    let toasts = harness.state().overlays.toasts.messages().join("|");
    assert!(toasts.contains(copy::START_FAILED), "{toasts}");
    assert_eq!(chats.open(), [TALKED, 8]);
    assert_eq!(shown(&harness), Some(TALKED));
}

/// Chat tabs, "Reopen closed chats menu": a list that has never been read
/// and cannot be says so, and offers to read it again. (A list read once
/// stays on show when a later read fails.)
#[test]
fn closed_chats_that_cannot_be_read_say_so_and_can_be_read_again() {
    let closed = ArchcarChatThread {
        status: "closed".to_owned(),
        ..thread(8, "Flaky sync test")
    };
    let (daemon, _chats) = daemon(vec![thread(TALKED, "Retry queue"), closed]);
    let failing = Arc::new(AtomicBool::new(true));
    let fails = Arc::clone(&failing);
    daemon.respond(move |request| {
        let asked = matches!(request, ArchcarRequest::ListClosedChatThreads { .. });
        (asked && fails.load(Ordering::SeqCst)).then(refused)
    });
    let name = fixtures::FIRST_WORKSPACE.to_owned();
    let route = Route::Workspace { name };
    let mut harness = Harness::builder().daemon(daemon).route(route).start();

    let menu = closed_menu::key(WORKSPACE);
    harness.click(&format!("{menu}-trigger"));
    assert!(harness.has_text(copy::CLOSED_FAILED), "{:?}", harness.texts());
    assert!(!harness.has(&format!("{menu}-8")));

    failing.store(false, Ordering::SeqCst);
    harness.click(&format!("{menu}-retry"));
    harness.settle();
    if !harness.state().overlays.is_open(&menu) {
        harness.click(&format!("{menu}-trigger"));
        harness.settle();
    }
    assert!(harness.has(&format!("{menu}-8")), "{:?}", harness.keys());
}

/// Chat tabs, "Reopen closed chats menu": a chat the daemon will not
/// reopen stays closed and the reader is told which chat it was.
#[test]
fn a_closed_chat_that_cannot_be_reopened_says_so() {
    let (mut harness, chats) = open(two());
    harness.click("chat-tab-close-8");
    harness.daemon.respond(|request| {
        matches!(request, ArchcarRequest::ReopenChatThread { .. }).then(refused)
    });
    let menu = closed_menu::key(WORKSPACE);
    harness.click(&format!("{menu}-trigger"));
    harness.click(&format!("{menu}-8"));
    let toasts = harness.state().overlays.toasts.messages().join("|");
    assert!(toasts.contains(&copy::reopen_failed("Flaky sync test")), "{toasts}");
    assert_eq!(chats.open(), [TALKED]);
    assert_eq!(shown(&harness), Some(TALKED));
}
