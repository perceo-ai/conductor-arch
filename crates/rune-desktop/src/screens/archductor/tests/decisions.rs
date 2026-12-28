//! The cards of what an Archductor asks the person to decide.

use archductor_core::archcar::protocol::{ArchcarEvent, ArchcarRequest};
use archductor_core::archductor_decisions::{ArchductorDecision, DecisionReply};
use rune::{Key, Mods};

use super::fake::Served;
use super::{FIRST, INPUT, daemon};
use crate::state::Route;
use crate::strings::decisions as copy;
use crate::testing::Harness;

fn decision(id: i64, question: &str) -> ArchductorDecision {
    ArchductorDecision {
        id,
        question: question.to_owned(),
        detail: None,
        options: Vec::new(),
        created_at: "1766400000".to_owned(),
    }
}

fn merge() -> ArchductorDecision {
    ArchductorDecision {
        detail: Some(
            "The checks are green except the slow one, which has failed on main all day. \
             Waiting costs about an hour."
                .to_owned(),
        ),
        options: vec!["Merge now".to_owned(), "Wait for the slow check".to_owned()],
        ..decision(4, "Merge the sidebar branch before the slow check is done?")
    }
}

fn asked(decisions: Vec<ArchductorDecision>, light: bool) -> (Harness, Served) {
    let (daemon, served) = daemon();
    served.edit(FIRST, |archductor| archductor.decisions = decisions);
    let builder = Harness::builder()
        .daemon(daemon)
        .route(Route::Archductor { id: FIRST });
    let builder = if light { builder.light() } else { builder };
    (builder.start(), served)
}

fn replies(app: &Harness) -> Vec<(i64, DecisionReply)> {
    app.daemon
        .requests()
        .into_iter()
        .filter_map(|request| match request {
            ArchcarRequest::ReplyToDecision { decision_id, reply } => Some((decision_id, reply)),
            _ => None,
        })
        .collect()
}

#[test]
fn a_decision_stands_on_a_card() {
    for (light, name) in [(false, "archductor-decision-dark"), (true, "archductor-decision-light")] {
        let (mut app, _) = asked(vec![merge(), decision(5, "Which name?")], light);
        assert!(app.has_text(&merge().question), "{:?}", app.texts());
        assert!(app.has_text(&copy::count(0, 2)));
        assert!(app.snapshot(name).exists());
        app.assert_accessible();
    }
    let (app, _) = asked(Vec::new(), false);
    assert!(!app.has_text(copy::DECIDE));
}

#[test]
fn an_option_answers_it_and_the_next_one_shows() {
    let (mut app, served) = asked(vec![merge(), decision(5, "Which name?")], false);
    app.click("decision-4-option-1");
    app.settle();
    let answer = DecisionReply::Answer {
        text: "Wait for the slow check".to_owned(),
    };
    assert_eq!(replies(&app), [(4, answer)]);
    assert_eq!(served.get(FIRST).decisions.len(), 1);
    assert!(!app.has("decision-4"));
    assert!(app.has("decision-5"));
}

#[test]
fn own_words_answer_or_comment() {
    let (mut app, _) = asked(vec![merge()], false);
    app.type_into("decision-4-own", "What does it check?");
    app.click("decision-4-comment");
    app.settle();
    assert!(app.has("decision-4"), "a comment leaves it open");
    app.type_into("decision-4-own", "Merge");
    app.press(Key::Enter, Mods::default());
    app.settle();
    assert_eq!(
        replies(&app),
        [
            (
                4,
                DecisionReply::Comment {
                    text: "What does it check?".to_owned()
                }
            ),
            (
                4,
                DecisionReply::Answer {
                    text: "Merge".to_owned()
                }
            )
        ]
    );
    assert!(!app.has("decision-4"));
    let focused = app.focused().unwrap_or_default();
    assert!(focused.ends_with(INPUT), "back to writing, not {focused}");
}

#[test]
fn it_can_be_ignored() {
    let (mut app, _) = asked(vec![merge()], false);
    app.click("decision-4-ignore");
    app.settle();
    assert_eq!(replies(&app), [(4, DecisionReply::Ignore {})]);
    assert!(!app.has("decision-4"));
}

/// Paging keeps what was begun on each.
#[test]
fn several_are_paged_through() {
    let (mut app, _) = asked(vec![merge(), decision(5, "Which name?")], false);
    app.type_into("decision-4-own", "Half an");
    app.click("decision-next");
    assert!(app.has("decision-5"));
    app.click("decision-previous");
    assert!(app.has("decision-4"));
    app.click("decision-4-comment");
    app.settle();
    let half = DecisionReply::Comment {
        text: "Half an".to_owned(),
    };
    assert_eq!(replies(&app), [(4, half)]);
}

/// Answered on the phone while the card was still here.
#[test]
fn a_reply_that_comes_too_late_says_so() {
    let (mut app, served) = asked(vec![merge()], false);
    app.type_into("decision-4-own", "Merge");
    served.edit(FIRST, |archductor| archductor.decisions.clear());
    app.click("decision-4-answer");
    app.settle();
    assert!(app.has("decision-4-error"), "{:?}", app.texts());
    app.emit(ArchcarEvent::ArchductorsChanged {});
    app.settle();
    assert!(!app.has("decision-4"));
}

#[test]
fn its_row_says_it_needs_you() {
    let (app, _) = asked(vec![merge()], false);
    let archductor = app.state().inventory.archductor(FIRST).expect("it is listed");
    assert!(app.state().inventory.archductor_needs_input(archductor));
}
