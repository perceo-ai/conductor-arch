//! Keyboard shortcuts the person changed on this device.
//!
//! Only changes are saved: a command that is not listed here keeps its
//! default shortcuts, so a new default reaches everyone who never touched
//! that command.

use std::collections::BTreeMap;

use rune::KeySequence;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::commands::CommandId;

/// The saved shortcuts of each rebound command. An empty list means the
/// person removed the command's shortcuts.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KeymapOverrides(BTreeMap<CommandId, Vec<KeySequence>>);

impl KeymapOverrides {
    /// What the person chose for `command`, or `None` for its defaults.
    #[must_use]
    pub fn get(&self, command: CommandId) -> Option<&[KeySequence]> {
        self.0.get(&command).map(Vec::as_slice)
    }

    pub fn set(&mut self, command: CommandId, keys: Vec<KeySequence>) {
        self.0.insert(command, keys);
    }

    /// Go back to the defaults for `command`.
    pub fn reset(&mut self, command: CommandId) {
        self.0.remove(&command);
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

// On disk this is `{ "<command id>": ["mod+k", ...] }`. Ids and key
// sequences are text there and typed everywhere else. A command or a key
// this build does not know is skipped rather than failing the whole file.

impl Serialize for KeymapOverrides {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let saved: BTreeMap<&str, Vec<String>> = self
            .0
            .iter()
            .map(|(command, keys)| (command.id(), keys.iter().map(ToString::to_string).collect()))
            .collect();
        saved.serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for KeymapOverrides {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let saved = BTreeMap::<String, Vec<String>>::deserialize(deserializer)?;
        let known = saved.into_iter().filter_map(|(id, keys)| {
            let keys = keys
                .iter()
                .filter_map(|keys| KeySequence::parse(keys).ok())
                .collect();
            Some((CommandId::parse(&id)?, keys))
        });
        Ok(Self(known.collect()))
    }
}

#[cfg(test)]
mod tests {
    use rune::KeySequence;

    use super::KeymapOverrides;
    use crate::commands::CommandId;

    #[test]
    fn saved_shortcuts_are_read_back() {
        let mut overrides = KeymapOverrides::default();
        overrides.set(
            CommandId::ToggleSidebar,
            vec![KeySequence::new("mod+shift+b")],
        );
        overrides.set(CommandId::NewChat, Vec::new());
        let text = serde_json::to_string(&overrides).unwrap();
        assert_eq!(
            text,
            r#"{"chat.new":[],"view.toggle-sidebar":["mod+shift+b"]}"#
        );
        assert_eq!(
            serde_json::from_str::<KeymapOverrides>(&text).unwrap(),
            overrides
        );
    }

    #[test]
    fn unknown_commands_and_keys_are_skipped_not_fatal() {
        let text = r#"{"from.a.newer.build":["mod+k"],"chat.new":["not a key","mod+y"]}"#;
        let overrides: KeymapOverrides = serde_json::from_str(text).unwrap();
        assert_eq!(
            overrides.get(CommandId::NewChat),
            Some([KeySequence::new("mod+y")].as_slice())
        );
        assert_eq!(overrides.get(CommandId::ToggleSidebar), None);
    }
}
