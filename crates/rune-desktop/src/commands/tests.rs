//! The command table, the keymap built from it, and shortcuts pressed in
//! the running app.

use std::collections::BTreeSet;

use rune::{Chord, Key, KeyBindings, KeySequence, Mods};

use super::keymap::{self, RebindError};
use super::{COMMANDS, CommandId};
use crate::settings::{Keymap as Overrides, PrefsStore};
use crate::state::Route;
use crate::testing::Harness;
use crate::update::{Msg, flush_prefs};

/// The primary modifier: Command on macOS, Ctrl elsewhere.
const PRIMARY: Mods = Mods {
    cmd: true,
    ..Mods::NONE
};
const PRIMARY_SHIFT: Mods = Mods {
    shift: true,
    ..PRIMARY
};

fn chord(keys: &str) -> Chord {
    keys.parse().unwrap()
}

/// A preferences file of this test's own, empty to start with.
fn scratch(name: &str) -> PrefsStore {
    let path = std::env::temp_dir().join(format!(
        "archductor-rune-keymap-{name}-{}.json",
        std::process::id()
    ));
    let _ = std::fs::remove_file(&path);
    PrefsStore::file_without_timer(path)
}

#[test]
fn every_command_has_one_row_and_a_unique_id() {
    let mut ids = BTreeSet::new();
    for &id in CommandId::ALL {
        let rows = COMMANDS.iter().filter(|command| command.id == id).count();
        assert_eq!(rows, 1, "{id:?} has {rows} rows in the table");
        assert!(ids.insert(id.id()), "{} is used twice", id.id());
        assert_eq!(CommandId::parse(id.id()), Some(id));
        assert_ne!(id.spec().label, "");
        assert!(id.saved().is_some(), "{} cannot be saved", id.id());
    }
    assert_eq!(COMMANDS.len(), CommandId::ALL.len());
}

#[test]
fn default_shortcuts_parse_and_do_not_conflict() {
    let defaults = Overrides::default();
    let mut listing = Vec::new();
    for command in COMMANDS {
        if !command.keys.is_empty() {
            let parsed = KeyBindings::parse_alternatives(command.keys);
            assert!(parsed.is_ok(), "{:?} does not parse", command.keys);
        }
        let keys = keymap::keys(&defaults, command.id);
        assert_eq!(
            keys.is_empty(),
            command.keys.is_empty(),
            "{:?} lost its shortcuts",
            command.id
        );
        for sequence in &keys {
            assert!(
                !sequence.types_character(),
                "{} for {:?} would fire while typing",
                sequence.label(),
                command.id
            );
        }
        let labels: Vec<String> = keys.iter().map(KeySequence::label).collect();
        listing.push(format!("{:<28}{}", command.id.id(), labels.join("  ")));
    }
    let conflicts = keymap::conflicts(&defaults);
    assert!(
        conflicts.is_empty(),
        "conflicts: {conflicts:?}\n{}",
        listing.join("\n")
    );
    // What the Electron app's table bound by default, less the duplicate
    // and theme rows this package drops, and the one shortcut that is new
    // here: going to the next chat that needs someone.
    let bound = COMMANDS.iter().filter(|command| !command.keys.is_empty());
    assert_eq!(bound.count(), 49, "{}", listing.join("\n"));
}

#[test]
fn a_shortcut_runs_its_command() {
    let mut harness = Harness::new();
    harness.press(Key::Command(','), PRIMARY);
    assert_eq!(*harness.state().nav.current(), Route::Settings);
    assert!(harness.state().shell.sidebar.is_open());
    harness.press(Key::Command('b'), PRIMARY);
    assert!(!harness.state().shell.sidebar.is_open());
    harness.press(Key::Command('['), PRIMARY);
    assert_ne!(*harness.state().nav.current(), Route::Settings);
    harness.press(Key::Command('2'), PRIMARY);
    let second = super::workspace_order(harness.state()).into_iter().nth(1);
    assert_eq!(harness.state().nav.workspace(), second.as_deref());
}

#[test]
fn a_shortcut_typed_in_a_text_field_fires_only_if_the_command_allows_it() {
    assert!(!CommandId::NavigateBack.spec().while_typing);
    assert!(CommandId::ToggleSidebar.spec().while_typing);
    let mut harness = Harness::new();
    harness.dispatch(Msg::Navigate(Route::Settings));
    harness.type_into("settings-search", "pay");
    harness.press(Key::Command('['), PRIMARY);
    assert_eq!(
        *harness.state().nav.current(),
        Route::Settings,
        "Back must not fire from a text field"
    );
    harness.press(Key::Command('b'), PRIMARY);
    assert!(
        !harness.state().shell.sidebar.is_open(),
        "Toggle sidebar opts in to firing while typing"
    );
}

#[test]
fn a_rebound_shortcut_takes_effect_and_survives_a_restart() {
    let store = scratch("rebind");
    let mut harness = Harness::builder().prefs(store.clone()).start();
    harness.change_with(|app, tx| {
        let keys = vec![chord("mod+shift+j")];
        assert_eq!(
            keymap::rebind(app, tx, CommandId::ToggleSidebar, keys),
            Ok(())
        );
    });
    harness.press(Key::Command('b'), PRIMARY);
    assert!(harness.state().shell.sidebar.is_open(), "old keys are gone");
    harness.press(Key::Command('j'), PRIMARY_SHIFT);
    assert!(!harness.state().shell.sidebar.is_open(), "new keys work");

    // Saving waits a moment for more changes; quitting writes at once.
    harness.change(flush_prefs);
    let saved = store.clone().load().prefs.keymap;
    let id = CommandId::ToggleSidebar.saved().unwrap();
    assert_eq!(saved.chords(&id), Some([chord("mod+shift+j")].as_slice()));
    // The sidebar was left closed, and that is remembered too.
    let mut restarted = Harness::builder().prefs(store.clone()).start();
    assert!(!restarted.state().shell.sidebar.is_open());
    restarted.press(Key::Command('j'), PRIMARY_SHIFT);
    assert!(restarted.state().shell.sidebar.is_open());

    restarted.change_with(|app, tx| keymap::reset(app, tx, CommandId::ToggleSidebar));
    restarted.press(Key::Command('b'), PRIMARY);
    assert!(!restarted.state().shell.sidebar.is_open());
    restarted.change(flush_prefs);
    assert!(store.clone().load().prefs.keymap.is_default());
    if let Some(path) = store.path() {
        let _ = std::fs::remove_file(path);
    }
}

#[test]
fn rebinding_refuses_taken_keys_and_keys_that_type() {
    let mut harness = Harness::new();
    harness.change_with(|app, tx| {
        assert_eq!(
            keymap::rebind(app, tx, CommandId::NewChat, vec![chord("mod+k")]),
            Err(RebindError::Taken(CommandId::OpenPalette))
        );
        assert_eq!(
            keymap::rebind(app, tx, CommandId::NewChat, vec![chord("a")]),
            Err(RebindError::NeedsModifier)
        );
        assert!(app.prefs.keymap.is_default(), "a refusal changes nothing");
        // Freeing the keys first makes them available.
        assert_eq!(
            keymap::rebind(app, tx, CommandId::OpenPalette, vec![chord("mod+p")]),
            Ok(())
        );
        assert_eq!(
            keymap::rebind(app, tx, CommandId::NewChat, vec![chord("mod+k")]),
            Ok(())
        );
        assert_eq!(keymap::conflicts(&app.prefs.keymap), Vec::new());
    });
}
