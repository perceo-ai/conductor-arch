use super::super::Panel;
use super::super::tests::{Store, WORKSPACE, open, snapshots};
use crate::strings::timeline as copy;

#[test]
fn renders_empty_and_populated_in_dark_and_light() {
    snapshots(Store::empty, Panel::Timeline, "timeline-empty");
    snapshots(Store::busy, Panel::Timeline, "timeline");
}

#[test]
fn events_are_newest_first_and_named_for_people() {
    let (harness, _) = open(Store::busy(), Panel::Timeline, true);
    let tree = harness.dump_tree("timeline");
    let list = tree.find("timeline").expect("the list");
    assert_eq!(list.role, "list");
    let keys: Vec<&str> = list.children.iter().filter_map(|row| row.key.as_deref()).collect();
    assert_eq!(keys.first(), Some(&"timeline-event-5"), "{keys:?}");
    assert_eq!(keys.last(), Some(&"timeline-event-1"));
    let pushed = tree.find("timeline-event-4").expect("the push");
    assert_eq!(pushed.role, "list-item");
    assert_eq!(
        pushed.name.as_deref(),
        Some(copy::row(copy::BRANCH, "Pushed work/payments-retry").as_str())
    );
    // An event this build has no name for is still listed.
    let unknown = tree.find("timeline-event-5").expect("the unknown event");
    assert!(unknown.name.as_deref().is_some_and(|name| name.starts_with(copy::OTHER)));
    let texts = harness.texts();
    assert!(
        !texts.iter().any(|text| text.contains("branch.pushed") || text.contains("1766400000")),
        "no event names or raw times: {texts:?}"
    );
    let events = harness.state().screens.workspace.panels.of(WORKSPACE).timeline.events.value();
    assert_eq!(events.map(Vec::len), Some(5));
}
