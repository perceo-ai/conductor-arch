//! The parity sweep (WP-30A), second pass: timeline behavior in PARITY.md
//! §1.4 that no test drove yet. Each test names the row it proves in
//! `docs/rune/WP-30-CHECKLIST.md`.

use rune::{Key, Mods};

use super::{THREAD, conversation, keys, open};

const PRIMARY: Mods = Mods {
    cmd: true,
    ..Mods::NONE
};

/// Message rail, "hover preview": a tick says which message it goes to and
/// how that message starts, and the tick of the message on show is selected.
#[test]
fn a_rail_tick_says_which_message_it_goes_to() {
    let harness = open(&conversation(30));
    let tree = harness.tree();
    let tick = tree.find(&keys::rail_tick(THREAD, 4)).expect("the fifth tick");
    assert_eq!(tick.role, "button");
    let name = tick.name.as_deref().unwrap_or_default();
    assert!(name.starts_with("Message 5 of 30: Question 5"), "{name:?}");
    let selected = (0..30)
        .filter_map(|mark| tree.find(&keys::rail_tick(THREAD, mark)))
        .filter(|tick| tick.has_state("selected"))
        .count();
    assert_eq!(selected, 1, "one tick is the message on show");
}

/// Find in chat, "Mod+F": the shortcut itself opens the bar, and Escape
/// closes it.
#[test]
fn the_find_shortcut_opens_the_bar_and_escape_closes_it() {
    let mut harness = open(&conversation(3));
    assert!(!harness.has(&keys::find(THREAD)));
    harness.press(Key::Command('f'), PRIMARY);
    assert!(harness.has(&keys::find(THREAD)), "{:?}", harness.keys());
    harness.press(Key::Escape, Mods::NONE);
    assert!(!harness.has(&keys::find(THREAD)), "{:?}", harness.keys());
}
