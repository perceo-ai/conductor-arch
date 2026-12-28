//! Tests for `timeline`.

use archductor_core::archcar::protocol::{
    ArchcarBackgroundTask, ArchcarProjectionItem, ArchcarTurnTiming,
};
use archductor_core::session_state::AgentSessionState;

use super::{Spacing, Timeline, ends_turn, is_running, spacing, turn_ends};
use crate::domain::chat::{Row, RowShape, SessionFacts};

pub(crate) use crate::testing::chat::item;

fn child(id: &str, class: &str, parent: &str) -> ArchcarProjectionItem {
    ArchcarProjectionItem {
        parent_id: Some(parent.to_owned()),
        ..item(id, class, id)
    }
}

fn ids(rows: &[Row]) -> Vec<&str> {
    rows.iter().map(|row| row.id.as_str()).collect()
}

#[test]
fn rows_the_timeline_does_not_show_are_dropped() {
    let timeline = Timeline::build(
        vec![
            item("u", "user_chat", "hi"),
            item("s", "status_card", "session started"),
            item("x", "hologram_card", "?"),
            item("a", "assistant_chat", "hello"),
        ],
        None,
    );
    assert_eq!(ids(&timeline.rows), ["u", "a"]);
    assert_eq!(timeline.fetched_top_level, 4);
}

#[test]
fn rows_nest_under_the_row_that_spawned_them() {
    let timeline = Timeline::build(
        vec![
            item("u", "user_chat", "go"),
            item("agent", "subagent_card", "explore"),
            child("c1", "command_card", "agent"),
            item("a", "assistant_chat", "done"),
            child("inner", "subagent_card", "agent"),
            child("c2", "file_card", "inner"),
        ],
        None,
    );
    assert_eq!(ids(&timeline.rows), ["u", "agent", "a"]);
    let agent = &timeline.rows[1];
    assert_eq!(ids(&agent.children), ["c1", "inner"]);
    assert_eq!(ids(&agent.children[1].children), ["c2"]);
    assert_eq!(timeline.fetched_top_level, 3);
}

#[test]
fn an_orphan_stays_top_level() {
    let timeline = Timeline::build(
        vec![
            child("c", "command_card", "missing"),
            child("own", "command_card", "own"),
            child("hidden-child", "command_card", "status"),
            item("status", "status_card", ""),
        ],
        None,
    );
    assert_eq!(ids(&timeline.rows), ["c", "own", "hidden-child"]);
}

#[test]
fn rows_that_name_each_other_are_kept() {
    let timeline = Timeline::build(
        vec![
            child("a", "command_card", "b"),
            child("b", "command_card", "a"),
        ],
        None,
    );
    assert_eq!(ids(&timeline.rows), ["a", "b"]);
}

#[test]
fn a_nested_change_changes_the_parents_revision() {
    let build = |body: &str| {
        let mut nested = child("c", "command_card", "agent");
        nested.body = body.to_owned();
        Timeline::build(vec![item("agent", "subagent_card", ""), nested], None)
    };
    assert_ne!(
        build("ls").rows[0].revision,
        build("ls -la").rows[0].revision
    );
    assert_eq!(build("ls").rows[0].revision, build("ls").rows[0].revision);
}

#[test]
fn the_answer_a_pending_plan_was_lifted_from_is_dropped_once() {
    let items = || {
        vec![
            item("a1", "assistant_chat", "The plan"),
            item("u", "user_chat", "again"),
            item("a2", "assistant_chat", " The plan\n"),
        ]
    };
    assert_eq!(
        ids(&Timeline::build(items(), Some("The plan")).rows),
        ["a1", "u"]
    );
    assert_eq!(
        ids(&Timeline::build(items(), Some("Another plan")).rows).len(),
        3
    );
    assert_eq!(ids(&Timeline::build(items(), Some("  ")).rows).len(), 3);
}

#[test]
fn spacing_groups_event_rows_into_runs() {
    use RowShape::{AssistantMessage, Event, Reasoning, UserMessage};
    assert_eq!(spacing(None, UserMessage), Spacing::None);
    assert_eq!(spacing(Some(UserMessage), Event), Spacing::EventRun);
    assert_eq!(spacing(Some(Event), Event), Spacing::EventStack);
    assert_eq!(spacing(Some(Event), Reasoning), Spacing::ThoughtAfterEvent);
    assert_eq!(spacing(Some(Event), AssistantMessage), Spacing::Prose);
    assert_eq!(spacing(Some(Reasoning), Reasoning), Spacing::Prose);
}

#[test]
fn a_running_row_stops_when_the_agent_is_idle_unless_it_is_in_the_background() {
    let running = |class: &str| {
        let mut item = item("r", class, "");
        item.status = "running".to_owned();
        Row::from_item(item)
    };
    let session = |ready| SessionFacts {
        id: 1,
        runtime: AgentSessionState::Running,
        ready,
    };
    let command = running("command_card");
    assert!(is_running(&command, Some(&session(false))));
    assert!(!is_running(&command, Some(&session(true))));
    assert!(!is_running(&command, None));
    let background = running("background_card");
    assert!(is_running(&background, Some(&session(true))));
    assert!(!is_running(&background, None));
    let done = Row::from_item(item("d", "command_card", ""));
    assert!(!is_running(&done, Some(&session(false))));

    // Work that says whose it is runs only as long as that agent does.
    let of = |session_id| {
        let mut item = item("r", "background_card", "");
        item.status = "running".to_owned();
        item.background_task = Some(ArchcarBackgroundTask {
            id: "task".to_owned(),
            started_at_ms: 0,
            session_id,
        });
        Row::from_item(item)
    };
    assert!(is_running(&of(Some(1)), Some(&session(true))));
    assert!(!is_running(&of(Some(2)), Some(&session(true))));
    assert!(!is_running(&of(None), Some(&session(true))));
}

#[test]
fn a_turn_ends_at_its_last_whole_answer() {
    let rows: Vec<Row> = [
        ("u1", "user_chat"),
        ("a1", "assistant_chat"),
        ("c1", "command_card"),
        ("a2", "assistant_chat"),
        ("u2", "user_chat"),
        ("a3", "assistant_chat"),
    ]
    .into_iter()
    .map(|(id, class)| Row::from_item(item(id, class, id)))
    .collect();
    assert_eq!(turn_ends(&rows, false, false), [3]);
    assert_eq!(turn_ends(&rows, true, false), [3, 5]);
}

#[test]
fn rows_before_the_first_message_end_a_turn_only_when_the_window_starts_mid_turn() {
    let rows: Vec<Row> = [("a0", "assistant_chat"), ("u1", "user_chat")]
        .into_iter()
        .map(|(id, class)| Row::from_item(item(id, class, id)))
        .collect();
    assert_eq!(turn_ends(&rows, true, false), Vec::<usize>::new());
    assert_eq!(turn_ends(&rows, true, true), [0]);
}

#[test]
fn asking_one_row_agrees_with_listing_every_turn_end() {
    let rows: Vec<Row> = [
        ("a0", "assistant_chat"),
        ("u1", "user_chat"),
        ("a1", "assistant_chat"),
        ("c1", "command_card"),
        ("a2", "assistant_chat"),
        ("u2", "user_chat"),
        ("c2", "command_card"),
        ("a3", "assistant_chat"),
        ("c3", "command_card"),
    ]
    .into_iter()
    .map(|(id, class)| Row::from_item(item(id, class, id)))
    .collect();
    for idle in [false, true] {
        for leading in [false, true] {
            let listed = turn_ends(&rows, idle, leading);
            let asked: Vec<usize> = (0..=rows.len())
                .filter(|index| ends_turn(&rows, *index, idle, leading))
                .collect();
            assert_eq!(asked, listed, "idle {idle}, leading {leading}");
        }
    }
}

#[test]
fn an_answer_says_how_long_its_turn_took() {
    let at = |id: &str, class: &str, seq: i64| ArchcarProjectionItem {
        timeline_seq: Some(seq),
        ..item(id, class, id)
    };
    let mut timeline = Timeline::build(
        vec![
            at("u1", "user_chat", 1),
            at("a1", "assistant_chat", 2),
            at("t1", "command_card", 3),
            at("a2", "assistant_chat", 4),
            at("u2", "user_chat", 6),
            // Answered twice: again once a background task was done.
            at("a3", "assistant_chat", 7),
            at("a4", "assistant_chat", 9),
            at("u3", "user_chat", 11),
            at("t2", "command_card", 12),
        ],
        None,
    );
    let turns = [(5, 1_000), (8, 200), (10, 30), (13, 4)];
    let turns = turns.map(|(ended_seq, duration_ms)| ArchcarTurnTiming {
        ended_seq,
        duration_ms,
        ended_at_ms: Some(ended_seq * 60_000),
        model: Some(if ended_seq == 10 { "small" } else { "large" }.to_owned()),
    });
    let before = timeline.rows.clone();
    timeline.time_turns(&turns, |at| Some(at + 1));
    let took: Vec<_> = timeline
        .rows
        .iter()
        .filter_map(|row| Some((row.id.as_str(), row.took_ms?)))
        .collect();
    // The last turn ended without an answer to put it under.
    assert_eq!(took, [("a2", 1_000), ("a4", 230)]);
    let worked: Vec<_> = timeline
        .rows
        .iter()
        .filter_map(|row| row.worked.as_ref())
        .map(|worked| (worked.started.at, worked.ended.at, worked.model.as_deref()))
        .collect();
    // Two turns under one answer, on two models: which one is not certain.
    assert_eq!(worked, [(299, 300, Some("large")), (479, 600, None)]);
    let changed = before
        .iter()
        .zip(&timeline.rows)
        .filter(|(before, after)| before.revision != after.revision);
    assert_eq!(changed.count(), 2, "only a timed row is drawn again");
}
