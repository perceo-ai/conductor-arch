//! The attention page against a fake daemon: what it draws, when it reads,
//! and where its rows lead.

use std::sync::{Arc, Mutex};

use archductor_core::archcar::protocol::{ArchcarEvent, ArchcarRequest, ArchcarResponse};
use archductor_core::attention::{AttentionItem, AttentionKind, AttentionQueue};

use super::model::pace;
use crate::daemon::DaemonId;
use crate::daemon::fake::FakeDaemon;
use crate::domain::{ChatId, WorkspaceId};
use crate::state::Route;
use crate::strings::attention as copy;
use crate::testing::{Harness, fixtures};
use crate::update::Msg as ShellMsg;

/// When the fixture queue was worked out, and five minutes later.
const GENERATED: &str = "2025-12-22T00:00:00Z";
const FIVE_MINUTES_ON: i64 = 1_766_361_600 + 300;

fn item(kind: AttentionKind, rank: u8, workspace: &str, headline: &str) -> AttentionItem {
    AttentionItem {
        kind,
        workspace: workspace.to_owned(),
        repository: "conductor".to_owned(),
        thread_id: None,
        session_id: None,
        headline: headline.to_owned(),
        detail: None,
        rank,
    }
}

/// Rows in every tier, one of every kind, and one that leads nowhere.
fn full_queue() -> Vec<AttentionItem> {
    vec![
        AttentionItem {
            thread_id: Some(41),
            detail: Some("Waiting 12m".to_owned()),
            ..item(
                AttentionKind::AgentAsked,
                0,
                "sidebar-polish",
                "Which breakpoint should the rail collapse at?",
            )
        },
        item(
            AttentionKind::SessionFailed,
            1,
            fixtures::FIRST_WORKSPACE,
            "Claude exited before finishing the turn",
        ),
        item(
            AttentionKind::Stalled,
            1,
            "fix-flaky-sync",
            "No progress for 14m",
        ),
        AttentionItem {
            detail: Some("Finished 3m ago".to_owned()),
            ..item(
                AttentionKind::TaskFinished,
                2,
                "conductor",
                "Nightly dependency audit",
            )
        },
        AttentionItem {
            detail: Some("2 of 12 failing".to_owned()),
            ..item(
                AttentionKind::ChecksFailed,
                3,
                "daemon-logs",
                "Checks failed on pull request 311",
            )
        },
        item(
            AttentionKind::PrOpen,
            4,
            "fix-flaky-sync",
            "Pull request 318 is waiting for review",
        ),
        item(
            AttentionKind::DiffReady,
            5,
            fixtures::FIRST_WORKSPACE,
            "4 files changed and not committed",
        ),
        item(AttentionKind::Idle, 6, "old-experiment", "Idle for 3d"),
    ]
}

/// A daemon that answers `list_attention` with whatever `items` holds.
fn daemon_with(items: Vec<AttentionItem>) -> (FakeDaemon, Arc<Mutex<Vec<AttentionItem>>>) {
    let daemon = FakeDaemon::with_inventory(fixtures::inventory());
    let items = Arc::new(Mutex::new(items));
    let served = Arc::clone(&items);
    daemon.respond(move |request| match request {
        ArchcarRequest::ListAttention {} => Some(ArchcarResponse::Attention {
            queue: AttentionQueue {
                generated_at: GENERATED.to_owned(),
                items: served.lock().unwrap().clone(),
            },
        }),
        _ => None,
    });
    (daemon, items)
}

fn open(daemon: FakeDaemon, dark: bool) -> Harness {
    let builder = Harness::builder().daemon(daemon).route(Route::Attention);
    let builder = if dark { builder } else { builder.light() };
    let mut app = builder.start();
    // Pin "now" so "as of" reads the same on every run.
    app.change(|state| state.screens.attention.now = FIVE_MINUTES_ON);
    app
}

fn reads(app: &Harness) -> usize {
    app.daemon
        .requests()
        .iter()
        .filter(|request| matches!(request, ArchcarRequest::ListAttention {}))
        .count()
}

fn turn_completed() -> ArchcarEvent {
    ArchcarEvent::TurnCompleted {
        session_id: 1,
        thread_id: 1,
        status: None,
        duration_ms: None,
    }
}

#[test]
fn renders_every_tier_dark_and_light() {
    for (dark, mode) in [(true, "dark"), (false, "light")] {
        let (daemon, _) = daemon_with(full_queue());
        let mut app = open(daemon, dark);
        assert!(app.has_text(&copy::as_of(crate::domain::Age::Minutes(5))));
        app.snapshot(&format!("attention-tiers-{mode}"));
        app.assert_accessible();
    }
}

#[test]
fn renders_empty_dark_and_light() {
    for (dark, mode) in [(true, "dark"), (false, "light")] {
        let (daemon, _) = daemon_with(Vec::new());
        let mut app = open(daemon, dark);
        assert!(app.has("attention-empty"));
        assert!(app.has_text(copy::NOTHING_TITLE));
        app.snapshot(&format!("attention-empty-{mode}"));
        app.assert_accessible();
    }
}

#[test]
fn a_failed_refresh_keeps_the_list_under_a_banner() {
    for (dark, mode) in [(true, "dark"), (false, "light")] {
        let (daemon, _) = daemon_with(full_queue());
        let mut app = open(daemon, dark);
        app.daemon.set_unreachable(Some("connection refused"));
        app.click("attention-refresh");
        app.change(|state| state.screens.attention.now = FIVE_MINUTES_ON);

        assert!(app.has("attention-error"));
        assert!(app.has("attention-row-0"), "the last good list stays");
        let tree = app.tree();
        let banner = tree.find("attention-error").unwrap();
        assert_eq!(banner.role, "alert");
        assert_eq!(banner.name.as_deref(), Some(copy::REFRESH_FAILED));
        assert!(
            app.texts()
                .iter()
                .any(|text| text.contains("Still showing the list from 5m ago.")),
            "{:?}",
            app.texts()
        );
        app.snapshot(&format!("attention-stale-{mode}"));
        app.assert_accessible();

        // Trying again once the daemon is back clears the banner.
        app.daemon.set_unreachable(None);
        app.click("attention-retry");
        assert!(!app.has("attention-error"));
    }
}

#[test]
fn a_failure_with_nothing_read_claims_nothing() {
    let daemon = FakeDaemon::with_inventory(fixtures::inventory());
    daemon.respond(|request| match request {
        ArchcarRequest::ListAttention {} => Some(ArchcarResponse::Error {
            message: "the queue could not be built".to_owned(),
        }),
        _ => None,
    });
    let app = open(daemon, true);
    assert!(app.has("attention-error"));
    assert!(app.has_text("the queue could not be built"));
    assert!(!app.has("attention-empty"), "unknown is not empty");
    assert!(!app.has("attention-checking"));
    // A reply this build cannot read is a sentence, not a type name.
    let daemon = FakeDaemon::with_inventory(fixtures::inventory());
    daemon.respond(|request| match request {
        ArchcarRequest::ListAttention {} => Some(ArchcarResponse::Workspaces {
            workspaces: Vec::new(),
        }),
        _ => None,
    });
    let app = open(daemon, true);
    assert!(app.has_text(crate::strings::connection::NOT_UNDERSTOOD));
}

#[test]
fn tiers_are_headed_groups_named_in_words() {
    let (daemon, _) = daemon_with(full_queue());
    let app = open(daemon, true);
    let tree = app.dump_tree("attention");

    for (key, name, rows) in [
        ("attention-tier-now-0", copy::NEEDS_YOU_NOW, 3),
        ("attention-tier-soon-1", copy::WORTH_A_LOOK, 3),
        ("attention-tier-later-2", copy::WHEN_YOU_HAVE_A_MOMENT, 2),
    ] {
        let group = tree.find(key).unwrap_or_else(|| panic!("no {key}"));
        assert_eq!(group.role, "group");
        assert_eq!(group.name.as_deref(), Some(name));
        let heading = group
            .walk()
            .find(|node| node.role == "heading")
            .unwrap_or_else(|| panic!("{key} has no heading"));
        assert_eq!(heading.name.as_deref(), Some(name));
        let list = group.walk().find(|node| node.role == "list").unwrap();
        let items = list
            .walk()
            .filter(|node| node.role == "listitem")
            .count();
        assert_eq!(items, rows, "{key}");
    }

    // A row says its kind in words, not only in its icon.
    let asked = tree.find("attention-row-0").unwrap();
    assert_eq!(
        asked.name.as_deref(),
        Some("sidebar-polish: Which breakpoint should the rail collapse at?")
    );
    assert_eq!(
        asked.description.as_deref(),
        Some("Agent asked a question · Waiting 12m")
    );
    assert!(asked.can("click"));
    assert!(app.has_text("Might be stuck"));
    let refresh = tree.find("attention-refresh").unwrap();
    assert_eq!(refresh.role, "button");
    assert_eq!(refresh.name.as_deref(), Some(copy::REFRESH));
    app.assert_accessible();
}

#[test]
fn a_row_opens_its_workspace_and_remembers_its_chat() {
    let (daemon, _) = daemon_with(full_queue());
    let mut app = open(daemon, true);
    app.click("attention-row-0");
    assert_eq!(
        app.state().nav.current(),
        &Route::Workspace {
            name: "sidebar-polish".to_owned()
        }
    );
    assert_eq!(
        app.state()
            .prefs
            .view(&DaemonId::Local)
            .last_chats
            .get(&WorkspaceId(2)),
        Some(&ChatId(41)),
        "the chat the row is about is the one the workspace opens on"
    );

    // Return works like a click, and a row with no chat just opens.
    app.dispatch(ShellMsg::Back);
    app.focus_by_role(
        "listitem",
        "payments-retry: Claude exited before finishing the turn",
    );
    app.press(rune::Key::Enter, rune::Mods::default());
    assert_eq!(
        app.state().nav.current(),
        &Route::Workspace {
            name: fixtures::FIRST_WORKSPACE.to_owned()
        }
    );
}

#[test]
fn a_row_with_nowhere_to_go_says_why_and_cannot_be_pressed() {
    let (daemon, _) = daemon_with(full_queue());
    let mut app = open(daemon, true);
    let tree = app.tree();
    // A background task with no workspace, listed under its repository.
    let task = tree.find("attention-row-3").unwrap();
    assert!(!task.can("click"));
    assert_eq!(
        task.description.as_deref(),
        Some(
            format!(
                "Background task finished · Finished 3m ago · {}",
                copy::NO_WORKSPACE
            )
            .as_str()
        )
    );
    assert!(
        app.texts()
            .iter()
            .any(|text| text.ends_with(copy::NO_WORKSPACE)),
        "the reason is on screen, not only in a tooltip"
    );
    let (x, y) = app.center("attention-row-3");
    app.click_at(x, y);
    assert_eq!(app.state().nav.current(), &Route::Attention);
}

#[test]
fn a_burst_of_events_costs_one_read_after_the_window() {
    let (daemon, items) = daemon_with(Vec::new());
    let mut app = open(daemon, true);
    assert_eq!(reads(&app), 1, "opening the page reads once");

    *items.lock().unwrap() = full_queue();
    for _ in 0..5 {
        app.emit(turn_completed());
    }
    app.emit(ArchcarEvent::ArchductorsChanged {});
    assert_eq!(reads(&app), 1, "nothing is read inside the window");
    assert!(
        app.has("attention-checking"),
        "a list known to be behind is not called empty"
    );

    app.advance(f64::from(pace::DEBOUNCE) / 2.0);
    app.emit(turn_completed());
    assert_eq!(reads(&app), 1, "a later event rides along, it does not push the window");
    app.advance(f64::from(pace::DEBOUNCE) / 2.0);
    assert_eq!(reads(&app), 2, "the burst cost one read");
    assert!(app.has("attention-row-0"));

    app.advance(f64::from(pace::DEBOUNCE) * 2.0);
    assert_eq!(reads(&app), 2, "and no more");
}

#[test]
fn an_event_that_cannot_change_the_queue_reads_nothing() {
    let (daemon, _) = daemon_with(Vec::new());
    let mut app = open(daemon, true);
    app.emit(ArchcarEvent::ArchductorsChanged {});
    app.advance(f64::from(pace::DEBOUNCE) * 2.0);
    assert_eq!(reads(&app), 1);
}

#[test]
fn an_open_page_polls_and_a_closed_one_does_not() {
    let (daemon, _) = daemon_with(Vec::new());
    let mut app = open(daemon, true);
    assert_eq!(reads(&app), 1);
    app.advance(f64::from(pace::POLL) + 1.0);
    assert_eq!(reads(&app), 2, "nothing prompted it but the clock");
    app.advance(f64::from(pace::POLL) + 1.0);
    assert_eq!(reads(&app), 3);

    app.dispatch(ShellMsg::Navigate(Route::Dashboard));
    app.emit(turn_completed());
    app.advance(f64::from(pace::POLL) * 3.0);
    assert_eq!(reads(&app), 3, "closed: no poll, no debounce");

    app.dispatch(ShellMsg::Navigate(Route::Attention));
    assert_eq!(reads(&app), 4, "opening always reads again");
}

#[test]
fn refresh_reads_now_and_answers_the_pending_window() {
    let (daemon, _) = daemon_with(Vec::new());
    let mut app = open(daemon, true);
    app.emit(turn_completed());
    app.click("attention-refresh");
    assert_eq!(reads(&app), 2);
    app.advance(f64::from(pace::DEBOUNCE) * 2.0);
    assert_eq!(reads(&app), 2, "the window was answered by the refresh");
}

#[test]
fn a_gap_in_the_event_stream_reads_again() {
    let (daemon, _) = daemon_with(Vec::new());
    let mut app = open(daemon, true);
    app.dispatch(ShellMsg::Resync);
    assert_eq!(reads(&app), 2);
}

#[test]
fn another_machine_starts_from_nothing() {
    let (daemon, items) = daemon_with(full_queue());
    let mut app = open(daemon, true);
    assert!(app.has("attention-row-0"));
    items.lock().unwrap().clear();
    app.dispatch(ShellMsg::SwitchMachine(DaemonId::Saved("devbox".into())));
    assert!(app.state().screens.attention.queue.value().is_none());
}
