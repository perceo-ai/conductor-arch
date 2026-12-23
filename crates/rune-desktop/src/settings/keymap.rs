//! The shortcuts a person changed on this device.
//!
//! Only the changes are kept: a command that is not here uses its default
//! chords, and a command mapped to no chords is unbound. The command list,
//! its defaults and conflict handling belong to the commands module; this is
//! only what is remembered.
//!
//! In the file it is a map from a command's id to its chords, each chord in
//! Rune's canonical spelling:
//!
//! ```json
//! "keymap": { "open-palette": ["mod+p"], "toggle-sidebar": [] }
//! ```
//!
//! The Electron app kept one string in a language of its own
//! (`"palette=ctrl+p; focus=ctrl+j"`) and re-read it on every key press.
//! Here every chord is a [`Chord`] from the moment the file is loaded.

use std::collections::BTreeMap;

use rune::Chord;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// The stable id of a command: lowercase words joined by hyphens, as in
/// `open-palette`. It is what a binding is saved under, so it must not
/// change when the command's label does.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CommandId(String);

impl CommandId {
    /// `None` unless `id` is lowercase ASCII letters and digits in
    /// hyphen-separated words.
    #[must_use]
    pub fn new(id: &str) -> Option<Self> {
        let word = |word: &str| {
            !word.is_empty()
                && word
                    .bytes()
                    .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
        };
        id.split('-').all(word).then(|| Self(id.to_owned()))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Shortcut changes, by command.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Keymap {
    changed: BTreeMap<CommandId, Vec<Chord>>,
}

impl Keymap {
    /// The chords a person chose for `command`: `None` when they left the
    /// default alone, and an empty list when they unbound it.
    #[must_use]
    pub fn chords(&self, command: &CommandId) -> Option<&[Chord]> {
        self.changed.get(command).map(Vec::as_slice)
    }

    /// Replace the chords for `command`. An empty list unbinds it. A chord
    /// listed twice is kept once.
    pub fn bind(&mut self, command: CommandId, chords: impl IntoIterator<Item = Chord>) {
        self.changed.insert(command, distinct(chords));
    }

    /// Go back to the default chords for `command`. Returns whether there was
    /// a change to drop.
    pub fn reset(&mut self, command: &CommandId) -> bool {
        self.changed.remove(command).is_some()
    }

    /// Go back to every default.
    pub fn reset_all(&mut self) {
        self.changed.clear();
    }

    /// Whether every command uses its defaults.
    #[must_use]
    pub fn is_default(&self) -> bool {
        self.changed.is_empty()
    }

    /// Every changed command with its chords, in id order.
    pub fn changes(&self) -> impl Iterator<Item = (&CommandId, &[Chord])> {
        self.changed
            .iter()
            .map(|(command, chords)| (command, chords.as_slice()))
    }
}

fn distinct(chords: impl IntoIterator<Item = Chord>) -> Vec<Chord> {
    let mut kept: Vec<Chord> = Vec::new();
    for chord in chords {
        if !kept.contains(&chord) {
            kept.push(chord);
        }
    }
    kept
}

impl Serialize for Keymap {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_map(self.changed.iter().map(|(command, chords)| {
            let chords: Vec<String> = chords.iter().map(ToString::to_string).collect();
            (command.as_str(), chords)
        }))
    }
}

/// Reads what it can. A hand-edited entry with a misspelt id or chord is
/// dropped on its own; it does not cost the person the rest of their
/// settings. An entry whose chords were all unreadable is dropped whole,
/// which restores the default rather than unbinding the command.
impl<'de> Deserialize<'de> for Keymap {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let written = BTreeMap::<String, Vec<String>>::deserialize(deserializer)?;
        let mut keymap = Self::default();
        for (id, spelled) in written {
            let Some(command) = CommandId::new(&id) else {
                continue;
            };
            let chords = distinct(spelled.iter().filter_map(|chord| chord.parse().ok()));
            if chords.is_empty() && !spelled.is_empty() {
                continue;
            }
            keymap.changed.insert(command, chords);
        }
        Ok(keymap)
    }
}

#[cfg(test)]
mod tests {
    use rune::Chord;

    use super::{CommandId, Keymap};

    fn command(id: &str) -> CommandId {
        CommandId::new(id).unwrap()
    }

    fn chord(spelled: &str) -> Chord {
        spelled.parse().unwrap()
    }

    #[test]
    fn a_command_id_is_hyphenated_lowercase_words() {
        assert!(CommandId::new("open-palette").is_some());
        assert!(CommandId::new("switch-workspace-9").is_some());
        for bad in [
            "",
            "Open-Palette",
            "open palette",
            "open--palette",
            "-open",
            "open=x",
        ] {
            assert!(CommandId::new(bad).is_none(), "{bad:?}");
        }
    }

    #[test]
    fn unchanged_unbound_and_rebound_are_three_different_things() {
        let mut keymap = Keymap::default();
        assert!(keymap.is_default());
        assert_eq!(keymap.chords(&command("open-palette")), None);

        keymap.bind(command("open-palette"), [chord("mod+p"), chord("mod+p")]);
        keymap.bind(command("toggle-sidebar"), []);
        assert_eq!(
            keymap.chords(&command("open-palette")),
            Some([chord("mod+p")].as_slice()),
            "a repeated chord is kept once"
        );
        assert_eq!(
            keymap.chords(&command("toggle-sidebar")),
            Some([].as_slice())
        );

        assert!(keymap.reset(&command("toggle-sidebar")));
        assert!(!keymap.reset(&command("toggle-sidebar")));
        keymap.reset_all();
        assert!(keymap.is_default());
    }

    #[test]
    fn it_is_written_as_a_map_of_canonical_chords_and_read_back() {
        let mut keymap = Keymap::default();
        keymap.bind(
            command("next-panel"),
            [chord("Shift+Mod+]"), chord("mod+alt+arrowright")],
        );
        keymap.bind(command("toggle-sidebar"), []);
        let written = serde_json::to_string(&keymap).unwrap();
        assert_eq!(
            written,
            r#"{"next-panel":["mod+shift+]","mod+alt+right"],"toggle-sidebar":[]}"#
        );
        assert_eq!(serde_json::from_str::<Keymap>(&written).unwrap(), keymap);
    }

    #[test]
    fn one_bad_entry_does_not_cost_the_others() {
        let read: Keymap = serde_json::from_str(
            r#"{
                "open-palette": ["mod+p", "not a chord at all"],
                "Bad Id": ["mod+k"],
                "focus-composer": ["nonsense+"],
                "toggle-sidebar": []
            }"#,
        )
        .unwrap();
        let changed: Vec<_> = read.changes().map(|(id, _)| id.as_str()).collect();
        assert_eq!(changed, ["open-palette", "toggle-sidebar"]);
        assert_eq!(
            read.chords(&command("open-palette")),
            Some([chord("mod+p")].as_slice())
        );
        assert_eq!(
            read.chords(&command("focus-composer")),
            None,
            "unreadable chords mean the default, not unbound"
        );
    }
}
