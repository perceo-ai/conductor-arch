//! Tests for `row`.

use super::{CLASSES, Row, RowKind, RowShape, RowStatus, StreamState};
use crate::domain::chat::timeline::tests::item;

#[test]
fn every_class_core_can_send_decodes_to_a_known_kind() {
    for class in CLASSES {
        assert_ne!(
            RowKind::from_wire(class.as_str()),
            RowKind::Unknown,
            "{}",
            class.as_str()
        );
    }
    assert_eq!(RowKind::from_wire("hologram_card"), RowKind::Unknown);
    assert_eq!(RowKind::from_wire("delegation_card"), RowKind::Unknown);
}

#[test]
fn only_designed_kinds_have_a_shape() {
    assert_eq!(RowKind::User.shape(), Some(RowShape::UserMessage));
    assert_eq!(RowKind::Command.shape(), Some(RowShape::Event));
    assert_eq!(RowKind::Status.shape(), None);
    assert_eq!(RowKind::Unknown.shape(), None);
}

#[test]
fn statuses_and_stream_states_decode_with_an_unknown_arm() {
    assert_eq!(RowStatus::from_wire("running"), RowStatus::Running);
    assert_eq!(RowStatus::from_wire("paused"), RowStatus::Unknown);
    assert_eq!(StreamState::from_wire("complete"), StreamState::Complete);
    assert_eq!(StreamState::from_wire(""), StreamState::Unknown);
}

#[test]
fn an_answer_shows_only_once_it_is_whole() {
    let mut streaming = item("a", "assistant_chat", "Half an ans");
    streaming.stream_state = "streaming".into();
    assert!(!Row::from_item(streaming).is_shown());
    assert!(Row::from_item(item("a", "assistant_chat", "An answer")).is_shown());
    let mut thinking = item("r", "reasoning_card", "Hmm");
    thinking.stream_state = "streaming".into();
    assert!(Row::from_item(thinking).is_shown());
}

#[test]
fn the_revision_follows_what_a_view_reads() {
    let first = Row::from_item(item("a", "command_card", "ls"));
    let same = Row::from_item(item("a", "command_card", "ls"));
    let longer = Row::from_item(item("a", "command_card", "ls -la"));
    assert_eq!(first.revision, same.revision);
    assert_ne!(first.revision, longer.revision);
}
