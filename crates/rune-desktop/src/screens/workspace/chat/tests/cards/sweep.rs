//! The parity sweep (WP-30A), second pass: card bodies in PARITY.md §1.4
//! "Card details" that were drawn in a snapshot but not asserted.

use super::{builder, keys, kinds, open_in, toggle};

/// Card details, "ANSI output": an opened command card shows what the
/// command printed, with the color codes read and not shown.
#[test]
fn command_output_is_shown_without_its_color_codes() {
    let (chat, ids) = kinds();
    let mut harness = open_in(&chat, builder(false));
    let tested = &ids[0];
    assert!(!harness.has(&keys::card_body(tested)), "collapsed by default");
    toggle(&mut harness, tested);
    let texts = harness.texts().join("\n");
    for expected in ["Compiling", "payments v0.4.1", "running 3 tests", "FAILED"] {
        assert!(texts.contains(expected), "missing {expected:?} in:\n{texts}");
    }
    assert!(!texts.contains('\u{1b}'), "an escape code is on show:\n{texts}");
    assert!(!texts.contains("[32m"), "a color code is on show:\n{texts}");
}

/// Card details, "diff body": a diff card is closed until asked for, and
/// then shows the lines taken out and put in.
#[test]
fn a_diff_card_opens_to_the_lines_that_changed() {
    let (chat, ids) = kinds();
    let mut harness = open_in(&chat, builder(false));
    let diff = &ids[5];
    assert!(!harness.has(&keys::card_body(diff)), "collapsed by default");
    toggle(&mut harness, diff);
    assert!(harness.has(&keys::card_body(diff)), "{:?}", harness.keys());
    let texts = harness.texts().join("\n");
    for expected in [
        "self.next_fire = Instant::now() + self.interval;",
        "let saved = self.store.next_fire();",
    ] {
        assert!(texts.contains(expected), "missing {expected:?} in:\n{texts}");
    }
}
