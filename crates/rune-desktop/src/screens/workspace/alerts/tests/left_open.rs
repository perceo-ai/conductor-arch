//! Questions kept quiet for an Archductor that then went down.

use archductor_core::archcar::protocol::{ArchcarEvent, ArchcarRequest, ArchcarResponse};
use archductor_core::provider_interactions::ProviderInteractionRecord;

use super::looked_after::{WATCHED, running, working};
use super::{ELSEWHERE, QUIET_WORKSPACE, asks, notices, session_started, turn_completed};
use crate::screens::workspace::alerts::left_open::GRACE;
use crate::testing::{Harness, fixtures};
use crate::update::Msg as ShellMsg;

fn question(id: &str, thread_id: i64, workspace: &str) -> ProviderInteractionRecord {
    let ArchcarEvent::ProviderInteractionRequested { mut interaction } = asks(thread_id, workspace)
    else {
        panic!("a question");
    };
    id.clone_into(&mut interaction.id);
    interaction
}

/// What the daemon says is still waiting for an answer.
fn open_questions(app: &Harness, open: Vec<ProviderInteractionRecord>) {
    app.daemon.respond(move |request| {
        matches!(request, ArchcarRequest::ListProviderInteractions { .. }).then(|| {
            ArchcarResponse::ProviderInteractions {
                interactions: open.clone(),
            }
        })
    });
}

fn ask(app: &mut Harness, question: &ProviderInteractionRecord) {
    app.emit(ArchcarEvent::ProviderInteractionRequested {
        interaction: question.clone(),
    });
    app.settle();
}

fn archductor_chat(app: &Harness) -> i64 {
    let archductor = app.state().inventory.archductor(fixtures::FIRST_ARCHDUCTOR);
    archductor.map(|one| one.thread_id).unwrap()
}

/// The Archductor's last turn ends and leaves it down. That turn's own
/// notification is not what these tests count.
fn goes_down(app: &mut Harness) {
    running(app, Some(false));
    app.emit(turn_completed(archductor_chat(app)));
    app.settle();
}

/// The notifications about questions.
fn questions(app: &Harness) -> Vec<String> {
    let said = notices(app).into_iter().map(|notice| notice.id);
    said.filter(|id| id.starts_with("interaction-")).collect()
}

#[test]
fn open_questions_are_announced_once_when_the_archductor_goes_down() {
    let (mut app, _watched) = working();
    let first = question("first", ELSEWHERE, WATCHED);
    let second = question("second", ELSEWHERE, WATCHED);
    // Nobody watches this one, and it was announced when it was asked.
    let other = question("other", 77, QUIET_WORKSPACE);
    open_questions(&app, vec![first.clone(), second.clone(), other.clone()]);
    for each in [&first, &second, &other] {
        ask(&mut app, each);
    }
    assert_eq!(questions(&app), ["interaction-other"]);

    goes_down(&mut app);
    app.advance(GRACE - 1.0);
    assert_eq!(questions(&app).len(), 1, "it may still come back");
    app.advance(2.0);
    let mut said = questions(&app);
    said.sort();
    assert_eq!(said, ["interaction-first", "interaction-other", "interaction-second"]);

    // Down again, and a gap in the events: nothing is said twice.
    goes_down(&mut app);
    app.dispatch(ShellMsg::Resync);
    app.advance(GRACE + 1.0);
    app.advance(GRACE + 1.0);
    assert_eq!(questions(&app).len(), 3);
}

#[test]
fn an_archductor_that_comes_back_in_time_keeps_its_questions() {
    let (mut app, _watched) = working();
    let asked = question("first", ELSEWHERE, WATCHED);
    open_questions(&app, vec![asked.clone()]);
    ask(&mut app, &asked);
    goes_down(&mut app);
    running(&app, Some(true));
    app.advance(GRACE + 1.0);
    assert_eq!(questions(&app), [] as [&str; 0]);

    // The next time it stays down.
    goes_down(&mut app);
    app.advance(GRACE + 1.0);
    assert_eq!(questions(&app), ["interaction-first"]);
}

#[test]
fn an_agent_that_exits_counts_as_going_down() {
    let (mut app, _watched) = working();
    let asked = question("first", ELSEWHERE, WATCHED);
    open_questions(&app, vec![asked.clone()]);
    ask(&mut app, &asked);
    let chat = archductor_chat(&app);
    app.emit(session_started(chat, "archductor-1"));
    running(&app, Some(false));
    app.emit(ArchcarEvent::SessionExited {
        session_id: chat + 1_000,
        exit_code: Some(0),
    });
    app.settle();
    app.advance(GRACE + 1.0);
    assert_eq!(questions(&app), ["interaction-first"]);
}

/// A restart of the service ends every agent and closes the questions they
/// had open, so there is nothing left to announce.
#[test]
fn a_restart_of_the_service_sets_off_nothing() {
    let (mut app, _watched) = working();
    ask(&mut app, &question("first", ELSEWHERE, WATCHED));
    open_questions(&app, Vec::new());
    goes_down(&mut app);
    app.dispatch(ShellMsg::Disconnected(None));
    app.dispatch(ShellMsg::Connected);
    app.advance(GRACE + 1.0);
    assert_eq!(questions(&app), [] as [&str; 0]);
}
