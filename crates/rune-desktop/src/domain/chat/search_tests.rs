//! Tests for `search`.

use std::time::Instant;

use archductor_core::archcar::protocol::ArchcarProjectionItem;

use super::{Index, SNIPPET_CONTEXT, step};
use crate::testing::chat::item;

fn child(id: &str, class: &str, parent: &str, body: &str) -> ArchcarProjectionItem {
    ArchcarProjectionItem {
        parent_id: Some(parent.to_owned()),
        ..item(id, class, body)
    }
}

fn chat() -> Index {
    Index::build(
        vec![
            item("u1", "user_chat", "Why does the retry queue stall?"),
            item("s", "status_card", "queue session started"),
            item("agent", "subagent_card", "Look around"),
            child("c1", "command_card", "agent", "rg QUEUE crates/"),
            item(
                "a1",
                "assistant_chat",
                "The timer restarts.\n\nNothing about a  queue here? Yes: queue, queue.",
            ),
            item("u2", "user_chat", "Thanks"),
        ],
        None,
    )
}

/// No row matched.
const NONE: [&str; 0] = [];

fn rows(index: &Index, query: &str) -> Vec<String> {
    index
        .search(query)
        .into_iter()
        .filter_map(|found| index.row_id(found).map(str::to_owned))
        .collect()
}

#[test]
fn one_match_per_row_whatever_the_case_and_however_often() {
    let index = chat();
    assert_eq!(rows(&index, "queue"), ["u1", "agent", "a1"]);
    assert_eq!(rows(&index, "  QUEUE "), ["u1", "agent", "a1"]);
    assert_eq!(rows(&index, ""), NONE);
    assert_eq!(rows(&index, "   "), NONE);
    assert_eq!(rows(&index, "absent"), NONE);
}

#[test]
fn rows_the_timeline_does_not_show_are_not_searched() {
    let index = chat();
    assert_eq!(rows(&index, "session started"), NONE);
    assert_eq!(index.len(), 4);
}

#[test]
fn a_nested_match_scrolls_to_the_row_that_holds_it() {
    let index = chat();
    assert_eq!(rows(&index, "rg queue"), ["agent"]);
}

#[test]
fn a_match_knows_how_many_rows_must_be_held_to_reach_it() {
    let index = chat();
    let found = index.search("retry")[0];
    // Five top-level rows in the daemon's count: the status row is one.
    assert_eq!(index.rows_needed(found), 5);
    let found = index.search("thanks")[0];
    assert_eq!(index.rows_needed(found), 1);
}

#[test]
fn the_answer_a_pending_plan_was_lifted_from_is_not_searched() {
    let items = vec![
        item("u", "user_chat", "Plan it"),
        item("a", "assistant_chat", "Step one: migrate"),
    ];
    assert_eq!(rows(&Index::build(items.clone(), None), "migrate"), ["a"]);
    let index = Index::build(items, Some("Step one: migrate"));
    assert_eq!(rows(&index, "migrate"), NONE);
}

#[test]
fn a_snippet_is_centred_on_the_hit_and_cut_on_characters() {
    let long = format!("{} needle {}", "é".repeat(200), "ü".repeat(200));
    let index = Index::build(vec![item("a", "assistant_chat", &long)], None);
    let found = index.search("NEEDLE")[0];
    let snippet = index.snippet(found, "NEEDLE");
    assert!(
        snippet.starts_with('…') && snippet.ends_with('…'),
        "{snippet}"
    );
    assert!(snippet.contains(" needle "), "{snippet}");
    assert_eq!(
        snippet.chars().count(),
        SNIPPET_CONTEXT * 2 + "needle".len() + 2
    );

    let index = Index::build(vec![item("a", "assistant_chat", "a needle")], None);
    let found = index.search("needle")[0];
    assert_eq!(index.snippet(found, "needle"), "a needle");
}

#[test]
fn a_search_starts_from_where_the_reader_is() {
    let index = chat();
    let matches = index.search("queue");
    assert_eq!(index.nearest(&matches, Some("u1")), Some(0));
    assert_eq!(index.nearest(&matches, Some("agent")), Some(1));
    assert_eq!(
        index.nearest(&matches, Some("u2")),
        Some(2),
        "all earlier: the last"
    );
    assert_eq!(
        index.nearest(&matches, None),
        Some(2),
        "at the end: the newest"
    );
    assert_eq!(index.nearest(&[], Some("u1")), None);
}

#[test]
fn a_held_match_is_found_again_by_its_row() {
    let index = chat();
    let matches = index.search("queue");
    assert_eq!(index.position_of(&matches, &["a1".to_owned()]), Some(2));
    assert_eq!(index.position_of(&matches, &["u2".to_owned()]), None);
    assert_eq!(index.position_of(&matches, &["gone".to_owned()]), None);
}

#[test]
fn stepping_wraps_at_both_ends() {
    assert_eq!(step(None, 0, true), None);
    assert_eq!(step(None, 3, true), Some(0));
    assert_eq!(step(None, 3, false), Some(2));
    assert_eq!(step(Some(2), 3, true), Some(0));
    assert_eq!(step(Some(0), 3, false), Some(2));
    assert_eq!(step(Some(1), 3, true), Some(2));
}

/// The owner's bar: 100,000 rows. The work runs off the UI thread, so this
/// only has to show it is seconds at worst, and what it costs.
#[test]
fn a_hundred_thousand_rows_are_indexed_and_searched() {
    let items: Vec<_> = (0..100_000)
        .map(|n| {
            let class = if n % 2 == 0 { "user_chat" } else { "assistant_chat" };
            let body = format!(
                "Row {n}. The retry queue drains on a timer, so a deploy that resets it looks like a stall."
            );
            item(&format!("item-{n}"), class, &body)
        })
        .collect();
    let started = Instant::now();
    let index = Index::build(items, None);
    let built = started.elapsed();
    let started = Instant::now();
    let all = index.search("retry queue");
    let one = index.search("row 4242.");
    let searched = started.elapsed() / 2;
    assert_eq!(all.len(), 100_000);
    assert_eq!(one.len(), 1);
    assert_eq!(index.row_id(one[0]), Some("item-4242"));
    assert_eq!(index.rows_needed(one[0]), 100_000 - 4_242);
    let report = format!(
        "rows | build | one search\n{} | {built:?} | {searched:?}\n",
        index.len()
    );
    let path = crate::testing::Harness::new().write_report("chat-find-bench", &report);
    assert!(path.exists());
}

#[test]
fn a_match_says_which_rows_hold_it_and_whether_a_closed_card_hides_it() {
    let nested = ArchcarProjectionItem {
        title: "rg zygote crates/".to_owned(),
        ..child("c1", "command_card", "agent", "found in embryo.rs")
    };
    let index = Index::build(vec![item("agent", "subagent_card", "Look"), nested], None);
    let title = index.search("zygote")[0];
    assert_eq!(index.path(title), ["agent", "c1"]);
    assert_eq!(index.row_id(title), Some("agent"));
    assert!(!index.in_body(title, "zygote"), "the card's line says it");
    let body = index.search("embryo")[0];
    assert!(index.in_body(body, "embryo"));
    assert!(index.in_body(index.search("crates/ found")[0], "crates/ found"));
}

#[test]
fn a_held_match_is_the_same_nested_row_when_it_still_matches() {
    let index = Index::build(
        vec![
            item("agent", "subagent_card", "Look"),
            child("c1", "command_card", "agent", "queue one"),
            child("c2", "command_card", "agent", "queue two"),
        ],
        None,
    );
    let matches = index.search("queue");
    let held = |id: &str| index.position_of(&matches, &["agent".to_owned(), id.to_owned()]);
    assert_eq!(held("c2"), Some(1));
    assert_eq!(held("gone"), Some(0), "another in the same row");
}
