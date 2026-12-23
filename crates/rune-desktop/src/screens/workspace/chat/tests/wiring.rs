//! The parity sweep (WP-30A): two places where the chat hands off to
//! another part of the app (PARITY.md §1.4 "Markdown" and "Interactions").

use archductor_core::archcar::harness_contract::ProviderInteractionKind;

use super::{THREAD, keys, open};
use crate::testing::chat::{FakeChat, interaction};
use crate::testing::fixtures;

const WORKSPACE: &str = fixtures::FIRST_WORKSPACE;

/// Markdown, "Links": a web link in an answer goes to the system's browser
/// and opens nothing in the app.
#[test]
fn a_web_link_in_an_answer_goes_to_the_browser() {
    let chat = FakeChat::new(WORKSPACE, THREAD);
    chat.user("Where is the runbook?");
    chat.agent("See [the runbook](https://example.com/runbook) before a deploy.");
    let mut harness = open(&chat);
    harness.click_role("link", "the runbook");
    harness.settle();
    assert_eq!(harness.runtime().take_url_requests(), ["https://example.com/runbook"]);
    let tabs = &harness.state().screens.workspace.file_tab;
    assert!(tabs.tab(WORKSPACE).open.is_none(), "a web link is not a file");
}

/// Interactions, plan approval: a chat with nothing in it but a plan
/// waiting shows the plan, not the new chat's first screen.
#[test]
fn a_chat_with_only_a_plan_waiting_shows_the_plan() {
    let chat = FakeChat::new(WORKSPACE, THREAD);
    let kind = ProviderInteractionKind::PlanApproval;
    let _ = chat.ask(interaction("ask-1", WORKSPACE, THREAD, kind, "Plan", "1. Persist the timer."));
    let harness = open(&chat);
    assert!(harness.has(&keys::plan(THREAD)), "{:?}", harness.keys());
    assert!(!harness.has(&format!("chat-intro-{THREAD}")), "{:?}", harness.keys());
}
