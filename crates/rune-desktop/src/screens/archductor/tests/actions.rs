//! The status of an Archductor, and behind it what it did lately.

use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse};
use archductor_core::archductor_actions::{ArchductorAction, ArchductorActionKind as Kind};

use super::fake::Served;
use super::{FIRST, page};
use crate::state::Route;
use crate::strings::archductor as copy;
use crate::testing::Harness;
use crate::ui;

const TRIGGER: &str = "archductor-status-trigger";

fn action(id: i64, kind: Kind) -> ArchductorAction {
    ArchductorAction {
        id,
        kind,
        workspace: None,
        thread_id: None,
        chat_title: None,
        detail: None,
        at: (ui::now() - 300 * (10 - id)).to_string(),
    }
}

fn some_actions() -> Vec<ArchductorAction> {
    let daemon_logs = |id, kind| ArchductorAction {
        workspace: Some("daemon-logs".to_owned()),
        ..action(id, kind)
    };
    vec![
        ArchductorAction {
            thread_id: Some(21),
            chat_title: Some("Rotate the logs".to_owned()),
            detail: Some("Please rebase onto main, then run the tests again.".to_owned()),
            ..daemon_logs(9, Kind::SentMessage)
        },
        ArchductorAction {
            thread_id: Some(21),
            chat_title: Some("Rotate the logs".to_owned()),
            ..daemon_logs(8, Kind::InterruptedAgent)
        },
        daemon_logs(7, Kind::CreatedWorkspace),
        ArchductorAction {
            workspace: Some("old-spike".to_owned()),
            ..action(6, Kind::DeletedWorkspace)
        },
        ArchductorAction {
            detail: Some("logs".to_owned()),
            ..daemon_logs(5, Kind::RenamedWorkspace)
        },
    ]
}

fn opened(actions: Vec<ArchductorAction>) -> (Harness, Served) {
    let (mut app, served) = page(FIRST);
    served.did(actions);
    app.click(TRIGGER);
    (app, served)
}

#[test]
fn its_status_opens_the_latest_actions() {
    let (mut app, _) = opened(some_actions());
    assert!(app.has_text(copy::ACTIONS));
    for kind in [Kind::SentMessage, Kind::InterruptedAgent, Kind::DeletedWorkspace] {
        assert!(app.has_text(kind.words()), "{:?}", app.texts());
    }
    let tree = app.dump_tree("archductor-actions");
    let said = tree.find("archductor-status-9").expect("the message").clone();
    let detail = said.description.unwrap_or_default();
    assert!(detail.contains("Rotate the logs"), "{detail}");
    assert!(detail.contains("Please rebase onto main"), "{detail}");
    let renamed = tree.find("archductor-status-5").expect("the rename").clone();
    let detail = renamed.description.unwrap_or_default();
    assert!(detail.contains(&copy::renamed_from("logs")), "{detail}");
    assert!(app.snapshot("archductor-actions-dark").exists());
    app.assert_accessible();
}

#[test]
fn an_action_leads_to_where_it_was_done() {
    let (mut app, _) = opened(some_actions());
    app.click("archductor-status-7");
    let daemon_logs = Route::Workspace {
        name: "daemon-logs".to_owned(),
    };
    assert_eq!(*app.state().nav.current(), daemon_logs);

    let (mut app, _) = opened(some_actions());
    app.click("archductor-status-9");
    assert_eq!(*app.state().nav.current(), daemon_logs, "to its chat there");

    // What it deleted is told and leads nowhere.
    let (mut app, _) = opened(some_actions());
    app.click("archductor-status-6");
    assert_eq!(*app.state().nav.current(), Route::Archductor { id: FIRST });
}

#[test]
fn it_is_read_anew_each_time_it_opens() {
    let (mut app, served) = opened(Vec::new());
    assert!(app.has_text(copy::ACTIONS_NONE), "{:?}", app.texts());
    app.click(TRIGGER);
    assert!(!app.has_text(copy::ACTIONS_NONE), "it closed");
    served.did(some_actions());
    app.click(TRIGGER);
    assert!(app.has_text(Kind::SentMessage.words()));
    let reads = app.daemon.requests().into_iter().filter(|request| {
        matches!(request, ArchcarRequest::ListArchductorActions { .. })
    });
    assert_eq!(reads.count(), 2, "once per opening, none for closing");
}

#[test]
fn a_service_that_cannot_say_is_told_plainly() {
    let (mut app, _) = page(FIRST);
    app.daemon.respond(|request| {
        matches!(request, ArchcarRequest::ListArchductorActions { .. }).then(|| {
            ArchcarResponse::Error {
                message: "too old".to_owned(),
            }
        })
    });
    app.click(TRIGGER);
    assert!(app.has_text(copy::ACTIONS_FAILED), "{:?}", app.texts());
}
