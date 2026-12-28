//! The cards that say more about a sidebar row.

use archductor_core::archcar::harness_contract::ProviderInteractionKind;
use archductor_core::archcar::protocol::{
    ArchcarEvent, ArchcarRequest, ArchcarResponse, ArchcarWaiting,
};
use archductor_core::provider_interactions::ProviderInteractionRecord;

use crate::daemon::{DaemonError, DaemonId};
use crate::strings::sidebar_peeks as copy;
use crate::testing::chat::{interaction, question};
use crate::testing::{FakeDaemon, Harness, fixtures};

#[test]
fn a_remote_saved_machine_with_an_unreadable_list_does_not_claim_to_be_local() {
    let daemon = FakeDaemon::with_inventory(fixtures::inventory());
    daemon.set_identity(DaemonId::Saved("ghost".into()));
    daemon.fail_machines(Some(DaemonError::Unreachable("no such file".into())));
    let mut app = Harness::builder().daemon(daemon).start();
    app.hover("machine-switcher-trigger");
    app.advance(1.0);
    app.snapshot("sidebar-machine-peek-unknown-address-dark");
    assert!(
        !app.has_text(copy::ON_THIS_COMPUTER),
        "must not claim locality it can't back up"
    );
    assert!(
        app.has_text(copy::REMOTE_MACHINE),
        "Place still says remote"
    );
    assert!(
        app.has_text(copy::CONNECTION_UNKNOWN),
        "Connection agrees it doesn't know the address"
    );
}

fn asked() -> ProviderInteractionRecord {
    let kind = ProviderInteractionKind::UserQuestion;
    let name = fixtures::SECOND_WORKSPACE;
    ProviderInteractionRecord {
        questions: vec![question(
            "q",
            "Which timer should the queue keep?",
            &["The old one"],
        )],
        ..interaction("ask-1", name, 9, kind, "Agent question", "")
    }
}

fn waiting_daemon(kind: ProviderInteractionKind) -> FakeDaemon {
    let daemon = FakeDaemon::with_inventory(fixtures::inventory());
    daemon.update_inventory(|inventory| {
        for workspace in &mut inventory.workspaces {
            if workspace.name == fixtures::SECOND_WORKSPACE {
                workspace.waiting = Some(ArchcarWaiting { thread_id: 9, kind });
            }
        }
    });
    daemon
}

fn peek(app: &mut Harness) {
    app.hover("workspace-sidebar-polish");
    app.advance(1.0);
}

/// Asked before the app started: read once, when the list says so.
#[test]
fn the_card_quotes_a_question_from_before_the_app_started() {
    for dark in [true, false] {
        let daemon = waiting_daemon(ProviderInteractionKind::UserQuestion);
        daemon.respond(|request| {
            matches!(
                request,
                ArchcarRequest::ListProviderInteractions {
                    thread_id: None,
                    ..
                }
            )
            .then(|| ArchcarResponse::ProviderInteractions {
                interactions: vec![asked()],
            })
        });
        let builder = Harness::builder().daemon(daemon);
        let builder = if dark { builder } else { builder.light() };
        let mut app = builder.start();
        app.settle();
        peek(&mut app);
        assert!(app.has_text(copy::QUESTION));
        assert!(app.has_text("Which timer should the queue keep?"));
        let theme = if dark { "dark" } else { "light" };
        app.snapshot(&format!("sidebar-peek-question-{theme}"));
    }
}

#[test]
fn the_card_quotes_an_announced_plan_until_it_is_answered() {
    let mut app = Harness::builder()
        .daemon(waiting_daemon(ProviderInteractionKind::PlanApproval))
        .start();
    let kind = ProviderInteractionKind::PlanApproval;
    let plan = "# Persist the retry timer\n\n1. Store it";
    let plan = interaction("plan-1", fixtures::SECOND_WORKSPACE, 9, kind, "Plan", plan);
    app.emit(ArchcarEvent::ProviderInteractionRequested {
        interaction: plan.clone(),
    });
    app.settle();
    peek(&mut app);
    assert!(app.has_text(copy::PLAN));
    assert!(app.has_text("Persist the retry timer"));
    app.emit(ArchcarEvent::ProviderInteractionResolved { interaction: plan });
    app.settle();
    assert!(!app.has_text("Persist the retry timer"));
}
