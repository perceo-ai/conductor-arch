//! The switch that lets chats continue by themselves after a usage limit.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse};

use super::fake::{Files, daemon, reveal};
use super::general::{general, says};
use crate::strings::settings::general as copy;
use crate::testing::Harness;

const SWITCH: &str = "switch-always-continue";

fn changes(harness: &Harness) -> Vec<bool> {
    let set = |request: ArchcarRequest| match request {
        ArchcarRequest::SetAlwaysContinue { enabled } => Some(enabled),
        _ => None,
    };
    harness.daemon.requests().into_iter().filter_map(set).collect()
}

fn is_on(harness: &Harness) -> bool {
    let tree = harness.tree();
    tree.find(SWITCH).expect("the switch").has_state("checked")
}

#[test]
fn chats_ask_after_a_usage_limit_until_the_switch_says_otherwise() {
    for (dark, mode) in [(true, "dark"), (false, "light")] {
        let mut harness = super::fake::settings(dark, &Files::default());
        reveal(&mut harness, SWITCH);
        assert!(!is_on(&harness));
        harness.click(SWITCH);
        assert_eq!(changes(&harness), [true]);
        assert!(is_on(&harness));
        harness.snapshot(&format!("settings-general-always-continue-{mode}"));
        harness.assert_accessible();
        harness.click(SWITCH);
        assert_eq!(changes(&harness), [true, false]);
        assert!(!is_on(&harness));
    }
}

#[test]
fn a_change_the_service_refuses_leaves_the_switch_as_it_was() {
    let daemon = daemon(&Files::default());
    daemon.respond(|request| {
        matches!(request, ArchcarRequest::SetAlwaysContinue { .. }).then(|| {
            ArchcarResponse::Error {
                message: "the disk is full".to_owned(),
            }
        })
    });
    let mut harness = general(daemon);
    reveal(&mut harness, SWITCH);
    harness.click(SWITCH);
    assert!(!is_on(&harness));
    assert!(says(&harness, copy::ALWAYS_CONTINUE_NOT_SAVED), "{:?}", harness.texts());
    assert!(says(&harness, "the disk is full"));
}

#[test]
fn an_older_service_is_told_apart_in_plain_words() {
    let daemon = daemon(&Files::default());
    let old = Arc::new(AtomicBool::new(true));
    let answers = Arc::clone(&old);
    daemon.respond(move |request| {
        (matches!(request, ArchcarRequest::GetAlwaysContinue) && answers.load(Ordering::SeqCst))
            .then(|| ArchcarResponse::Error {
                message: "unknown variant `get_always_continue`, expected one of".to_owned(),
            })
    });
    let mut harness = general(daemon);
    reveal(&mut harness, "always-continue-retry");
    assert!(says(&harness, copy::ALWAYS_CONTINUE_FAILED));
    assert!(!says(&harness, "unknown variant"));
    old.store(false, Ordering::SeqCst);
    harness.click("always-continue-retry");
    assert!(!is_on(&harness));
}
