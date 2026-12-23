//! The parity sweep (WP-30A): busy-state behavior in PARITY.md §1.4 that
//! the package's own tests did not drive through the app. Each test names
//! the row it proves in `docs/rune/WP-30-CHECKLIST.md`.

use super::{PARKED, WORKING, chat, chimes, finish_turn, mark, open};
use crate::domain::alerts::Mark;

/// Busy state and chime: "Whole-chat busy includes running subagents". The
/// main agent parking is not the finish while a subagent still works.
#[test]
fn a_chat_whose_subagent_still_works_has_not_finished() {
    let chat = chat();
    chat.set_session(WORKING);
    let mut app = open(&chat);
    // Look away, so a finish would leave its mark.
    app.set_window_focused(false);

    chat.set_active_subagents(1);
    finish_turn(&mut app, &chat);
    assert_eq!(chimes(&app), 0, "a subagent is still at work");
    assert_ne!(mark(app.state(), chat.thread_id()), Some(Mark::Finished));

    chat.set_active_subagents(0);
    chat.set_session(PARKED);
    app.emit(chat.updated());
    app.advance(0.5);
    assert_eq!(chimes(&app), 1, "the last subagent stopping is the finish");
    assert_eq!(mark(app.state(), chat.thread_id()), Some(Mark::Finished));
}
