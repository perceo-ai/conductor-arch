//! The card of a chat that a usage limit stopped.

use archductor_core::archcar::protocol::{ArchcarEvent, ArchcarProjectionItem, ArchcarRequest};
use archductor_core::session_state::AgentSessionState;
use archductor_core::turn_stop::{ChatStop, TurnStopCause};
use rune::{Key, Mods};

use super::desk::{Desk, SESSION, THREAD, five_hour_limit};
use super::{control, input, keys, sent};
use crate::strings::composer as composer_copy;
use crate::strings::usage_limit as copy;
use crate::state::Route;
use crate::testing::chat::{FakeChat, item};
use crate::testing::{Harness, fixtures};
use crate::ui;

/// A chat stopped until two hours from now, whose turn failed as it does.
fn stopped() -> (Desk, ChatStop) {
    let desk = Desk::default();
    desk.set_session(Some(AgentSessionState::Failed));
    let stop = five_hour_limit(ui::now() + 7_200);
    desk.set_limit(Some(stop.clone()));
    (desk, stop)
}

fn says(harness: &Harness, words: &str) -> bool {
    harness.texts().iter().any(|text| text.contains(words))
}

fn changed(harness: &mut Harness) {
    harness.emit(ArchcarEvent::ChatStopChanged { thread_id: THREAD });
    harness.settle();
}

/// What the daemon reports when the refused turn ends.
fn turn_failed(harness: &mut Harness) {
    session_error(harness, "the turn failed", true);
}

fn session_error(harness: &mut Harness, message: &str, usage_limit: bool) {
    harness.emit(ArchcarEvent::SessionError {
        session_id: Some(SESSION),
        thread_id: Some(THREAD),
        message: message.to_owned(),
        usage_limit,
    });
    harness.settle();
}

fn answers(harness: &Harness) -> Vec<(i64, bool)> {
    let answer = |request| match request {
        ArchcarRequest::ContinueChat { stop_id, cancel, .. } => Some((stop_id, cancel)),
        _ => None,
    };
    harness.daemon.requests().into_iter().filter_map(answer).collect()
}

#[test]
fn a_limit_is_said_once_with_its_reset_and_what_waits() {
    let (desk, _) = stopped();
    desk.queue(&["Run the linter too", "Then open a pull request"]);
    let mut harness = desk.open();
    turn_failed(&mut harness);
    assert!(harness.snapshot("usage-limit-offer-dark").exists());
    assert!(harness.has_text("5-hour usage limit reached"), "{:?}", harness.texts());
    assert!(says(&harness, "Resets to"), "today or tomorrow: {:?}", harness.texts());
    assert!(harness.has_text(
        "2 queued messages are waiting. They are sent about a minute after the reset."
    ));
    assert!(harness.has_text(copy::QUEUE_HEADING));
    // Not a failure as well.
    assert!(!harness.has(&control(keys::BANNER)));
    assert!(!harness.has_text(composer_copy::SESSION_FAILED));
    harness.assert_accessible();

    let mut light = desk.open_in(Harness::builder().light());
    assert!(light.snapshot("usage-limit-offer-light").exists());
}

/// Whichever of the two is reported first.
#[test]
fn another_failure_shows_beside_the_limit() {
    let (desk, _) = stopped();
    desk.queue(&["Run the linter too"]);
    for limit_first in [true, false] {
        let mut harness = desk.open();
        let mut errors = [("the turn failed", true), ("the agent exited", false)];
        if !limit_first {
            errors.reverse();
        }
        for (message, usage_limit) in errors {
            session_error(&mut harness, message, usage_limit);
        }
        assert!(harness.has(&control(keys::LIMIT)));
        assert!(harness.has(&control(keys::CONTINUE)));
        assert!(harness.has(&control(keys::BANNER)), "limit first: {limit_first}");
        assert!(harness.has_text("the agent exited"), "{:?}", harness.texts());
        assert!(harness.has(&control(keys::RESTART)));
        assert!(!harness.has_text("the turn failed"));
        harness.assert_accessible();
        assert!(harness.snapshot("usage-limit-and-failure-dark").exists());
        // Putting the failure away leaves the limit.
        harness.click(&control(keys::DISMISS));
        harness.settle();
        assert!(!harness.has(&control(keys::BANNER)));
        assert!(harness.has(&control(keys::LIMIT)));
    }
}

/// Failure this guards: the message of a limit that was over came back as a
/// failure once its card had gone.
#[test]
fn a_limit_that_is_over_leaves_no_failure_behind() {
    for failed_before in [false, true] {
        let (desk, _) = stopped();
        let chat = FakeChat::new(fixtures::FIRST_WORKSPACE, THREAD);
        chat.user("Fix the parser");
        let name = fixtures::FIRST_WORKSPACE.to_owned();
        let builder = Harness::builder().daemon(desk.daemon_with(&chat));
        let mut harness = builder.route(Route::Workspace { name }).start();
        let read = |harness: &mut Harness| {
            harness.emit(chat.updated());
            harness.advance(1.0);
        };
        if failed_before {
            // The next message, not read here yet, then runs into the limit.
            session_error(&mut harness, "the agent exited", false);
            chat.user("Again");
        }
        chat.push_item(ArchcarProjectionItem {
            status: "failed".to_owned(),
            ..item("limit-1", "status_card", "limit reached")
        });
        session_error(&mut harness, "limit reached", true);
        read(&mut harness);
        assert!(harness.has(&control(keys::LIMIT)));
        assert!(!harness.has(&control(keys::BANNER)), "{:?}", harness.texts());

        chat.user("Run the linter too");
        read(&mut harness);
        desk.set_limit(None);
        changed(&mut harness);
        assert!(!harness.has(&control(keys::LIMIT)));
        assert!(!harness.has(&control(keys::BANNER)), "{:?}", harness.texts());
    }
}

#[test]
fn continuing_is_answered_and_taken_back() {
    let (desk, stop) = stopped();
    let mut harness = desk.open();
    assert!(harness.has_text(copy::CONTINUE_LATER));
    harness.click(&control(keys::CONTINUE));
    harness.settle();
    assert_eq!(answers(&harness), [(stop.id, false)]);
    assert!(harness.has_text("The agent continues about a minute after the reset."));
    assert!(harness.snapshot("usage-limit-accepted-dark").exists());
    harness.click(&control(keys::TAKE_BACK));
    harness.settle();
    assert_eq!(answers(&harness), [(stop.id, false), (stop.id, true)]);
    assert!(harness.has(&control(keys::CONTINUE)));
}

/// Each answer takes its own button away. The keyboard must not slide to
/// the queue below, where Return would reorder the messages.
#[test]
fn after_an_answer_return_does_not_touch_the_queue() {
    let (desk, stop) = stopped();
    desk.queue(&["Run the linter too", "Then open a pull request"]);
    let mut harness = desk.open();
    let mut expected = Vec::new();
    for (key, cancel) in [(keys::CONTINUE, false), (keys::TAKE_BACK, true)] {
        harness.click(&control(key));
        harness.settle();
        assert!(!harness.has(&control(key)));
        assert_eq!(harness.focused(), Some(input()), "after {key}");
        harness.press(Key::Enter, Mods::NONE);
        harness.settle();
        expected.push((stop.id, cancel));
        assert_eq!(answers(&harness), expected, "Return answered nothing");
    }
    assert_eq!(desk.queued(), ["Run the linter too", "Then open a pull request"]);
    assert!(sent(&harness).is_empty(), "and sent nothing");
}

/// The card says that the agent continues; the list keeps to what the reader
/// wrote, and nothing there can be moved in front of it.
#[test]
fn an_accepted_offer_is_not_listed_as_a_message() {
    let (desk, _) = stopped();
    desk.queue(&["Run the linter too", "Then open a pull request"]);
    let mut harness = desk.open();
    harness.click(&control(keys::CONTINUE));
    harness.settle();
    assert_eq!(desk.queued().len(), 3);
    assert!(!harness.has(&keys::queued(99)), "{:?}", harness.texts());
    assert!(harness.has_text(
        "The agent continues about a minute after the reset. \
         Then your 2 queued messages are sent."
    ));
    assert!(harness.has(&format!("chat-tab-queue-{THREAD}")));
    assert!(!harness.has_text("3"), "the tab counts two as well");
    let tree = harness.dump_tree("usage-limit-accepted-queue");
    let first = tree.find(&keys::queued_action(1, keys::MOVE_UP)).expect("the first message");
    assert!(first.states.iter().any(|state| state == "disabled"), "{:?}", first.states);
    assert!(harness.snapshot("usage-limit-accepted-queue-dark").exists());
}

#[test]
fn a_refused_answer_is_reported_and_the_offer_stays() {
    let (desk, _) = stopped();
    let mut harness = desk.open();
    desk.refuse(true);
    harness.click(&control(keys::CONTINUE));
    harness.settle();
    assert!(harness.has_text(copy::FAILED), "{:?}", harness.texts());
    assert!(harness.has(&control(keys::CONTINUE)));
}

#[test]
fn a_chat_that_would_continue_at_once_says_so() {
    let (desk, stop) = stopped();
    desk.queue(&["Run the linter too"]);
    desk.set_limit(Some(ChatStop {
        resets_at: None,
        sends_at: None,
        continues_at: None,
        ..stop
    }));
    let harness = desk.open();
    assert!(harness.has_text(copy::CONTINUE_NOW));
    assert!(harness.has_text(copy::UNKNOWN_RESET));
    assert!(harness.has_text(
        "1 queued message is waiting. It is sent when you continue or send another."
    ));
}

/// Another chat used up the weekly limit: this one's own reset is not enough.
#[test]
fn a_longer_limit_of_the_account_is_told() {
    let (desk, stop) = stopped();
    let later = ui::now() + 3 * 86_400;
    desk.set_limit(Some(ChatStop {
        sends_at: Some(later),
        continuing: true,
        can_continue: false,
        ..stop
    }));
    let mut harness = desk.open();
    assert!(says(&harness, "because another limit of this account is used up"));
    assert!(harness.snapshot("usage-limit-longer-dark").exists());
}

#[test]
fn the_card_goes_with_the_limit_and_other_stops_have_none() {
    let (desk, stop) = stopped();
    let mut harness = desk.open();
    turn_failed(&mut harness);
    assert!(harness.has(&control(keys::LIMIT)));
    desk.set_limit(Some(ChatStop { cause: TurnStopCause::Unclear, ..stop }));
    changed(&mut harness);
    assert!(!harness.has(&control(keys::LIMIT)));
    assert!(harness.has(&control(keys::BANNER)), "the failure shows as before");
    desk.set_limit(None);
    changed(&mut harness);
    assert!(!harness.has(&control(keys::LIMIT)));
}
