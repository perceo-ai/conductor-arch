//! A daemon that is slow, away, or refusing: the saved layouts are extra,
//! so reading them must cost the person nothing they can see.

use archductor_core::archcar::protocol::ArchcarRequest;

use super::super::state::Catalog;
use super::super::sync::loaded;
use super::{Msg, copy, open, send};
use crate::daemon::DaemonError;
use crate::testing::Harness;

fn asked(harness: &Harness, wanted: impl Fn(&ArchcarRequest) -> bool) -> usize {
    harness.daemon.requests().iter().filter(|request| wanted(request)).count()
}

fn lists(harness: &Harness) -> usize {
    asked(harness, |request| matches!(request, ArchcarRequest::ListLayoutPresets))
}

fn said(harness: &Harness) -> usize {
    harness.texts().iter().filter(|text| *text == copy::NOT_LOADED).count()
}

fn catalog(harness: &Harness) -> Catalog {
    harness.state().screens.workspace.workbench.catalog
}

#[test]
fn a_read_the_daemon_was_too_slow_for_is_retried_without_a_word() {
    let (mut harness, _) = open();
    let before = lists(&harness);
    harness.change(|app| loaded(app, Err(DaemonError::TimedOut)));
    assert_eq!(said(&harness), 0, "slowness is not an error to show");
    assert_eq!(catalog(&harness), Catalog::Unread);

    // Coming back to the workspace, or an inventory read, does not send it
    // early: the wait is the retry.
    send(&mut harness, Msg::Enter);
    send(&mut harness, Msg::Enter);
    harness.advance(3.0);
    assert_eq!(lists(&harness), before);

    harness.advance(3.0);
    assert_eq!(lists(&harness), before + 1, "asked again once the wait was over");
    assert_eq!(catalog(&harness), Catalog::Ready);
    assert_eq!(said(&harness), 0);
}

#[test]
fn each_miss_in_a_row_waits_longer() {
    let (mut harness, _) = open();
    let before = lists(&harness);
    harness.change(|app| loaded(app, Err(DaemonError::TimedOut)));
    harness.change(|app| loaded(app, Err(DaemonError::Unreachable("gone".to_owned()))));
    // The second miss waits ten seconds, not five.
    harness.advance(7.0);
    assert_eq!(lists(&harness), before);
    harness.advance(4.0);
    assert_eq!(lists(&harness), before + 1);
    assert_eq!(harness.state().screens.workspace.workbench.misses, 0, "a good read starts over");
}

#[test]
fn a_refusal_is_said_once_and_not_on_every_visit() {
    let (mut harness, _) = open();
    let refused = || Err(DaemonError::Refused("no such table: layout_presets".to_owned()));
    harness.change(|app| loaded(app, refused()));
    assert_eq!(said(&harness), 1, "a real error is shown");
    assert!(harness.has_text("no such table: layout_presets"));

    // The next visit reads again, as before; the same refusal says nothing new.
    harness.change(|app| loaded(app, refused()));
    harness.change(|app| loaded(app, refused()));
    assert_eq!(said(&harness), 1);

    // A different failure is news. The toast host folds it into the one on
    // show, so look at what it says rather than count.
    harness.change(|app| loaded(app, Err(DaemonError::UnexpectedResponse)));
    assert!(harness.has_text(&DaemonError::UnexpectedResponse.to_string()));

    // And a good read forgets what was said, so a later failure is too.
    harness.change(|app| loaded(app, Ok(Vec::new())));
    assert_eq!(harness.state().screens.workspace.workbench.told, None);
}

#[test]
fn coming_back_after_a_gap_does_not_sit_out_the_wait() {
    let (mut harness, _) = open();
    let before = lists(&harness);
    harness.change(|app| loaded(app, Err(DaemonError::TimedOut)));
    harness.change(super::super::resync);
    assert_eq!(lists(&harness), before + 1);
    assert_eq!(catalog(&harness), Catalog::Ready);
}

#[test]
fn a_repository_default_is_asked_for_once_while_its_answer_is_out() {
    let (mut harness, _) = open();
    let defaults = |harness: &Harness| {
        asked(harness, |request| matches!(request, ArchcarRequest::GetSettings { repository: Some(_) }))
    };
    let before = defaults(&harness);
    harness.change(|app| {
        app.screens.workspace.workbench.defaults.clear();
        app.daemon.park();
    });
    // What every inventory read does while the workspace is on show.
    for _ in 0..3 {
        send(&mut harness, Msg::Enter);
    }
    while harness.state().daemon.release_newest() {}
    harness.settle();
    assert_eq!(defaults(&harness), before + 1);
    assert!(harness.state().screens.workspace.workbench.defaults_asked.is_empty());
}

#[test]
fn a_default_asked_for_before_a_gap_is_not_the_one_believed() {
    let (mut harness, presets) = open();
    let repository = super::super::workspace(harness.state()).map(|facts| facts.repository.clone());
    let repository = repository.expect("the workspace on show");
    harness.change(|app| {
        app.screens.workspace.workbench.defaults.clear();
        app.daemon.park();
    });
    // The read goes out, then the event stream drops and comes back, and
    // the read sent on coming back is the second one held.
    send(&mut harness, Msg::Enter);
    harness.change(super::super::resync);
    send(&mut harness, Msg::Enter);

    // The older read lands first. Whatever it says, it is not kept.
    assert!(harness.state().daemon.release_oldest());
    harness.settle();
    let defaults = |harness: &Harness| harness.state().screens.workspace.workbench.defaults.clone();
    assert!(!defaults(&harness).contains_key(&repository), "the answer from before the gap");

    // Another app chose a default during the gap; the newer read sees it.
    presets.set_default(&repository, super::presets::WATCH);
    while harness.state().daemon.release_oldest() {}
    harness.settle();
    let kept = defaults(&harness).get(&repository).cloned().flatten();
    assert_eq!(kept.map(|id| id.0).as_deref(), Some(super::presets::WATCH));
}
