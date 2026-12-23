//! What the page would save: each row's value as the person has it now,
//! compared with what the layer held when it was loaded. Nothing here talks
//! to the daemon or draws.

use std::collections::HashMap;

use rune::TextEdit;

use super::table::{Kind, ROWS, Row};
use crate::settings::{SettingKey, SettingValue, SettingsSource, Stored};

/// The layers a value can come from, nearest first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    /// The layer being edited.
    Here,
    /// The repository's shared settings.
    Shared,
    /// The settings for every repository.
    Global,
}

/// Everything loaded for one scope and layer.
#[derive(Debug, Clone)]
pub struct Sources {
    /// The layer being edited, as the daemon last had it.
    pub here: SettingsSource,
    /// The layers under it, nearest first.
    pub below: Vec<(Origin, SettingsSource)>,
    /// Every layer and the built-in defaults merged. `None` when it could
    /// not be read; rows then show no inherited value.
    pub effective: Option<SettingsSource>,
}

/// What the person typed or picked, per row.
#[derive(Default)]
pub struct Edits {
    /// The text and number rows' fields.
    pub fields: HashMap<&'static str, TextEdit>,
    /// The choice and switch rows the person changed.
    pub picks: HashMap<&'static str, Stored>,
}

/// A row's value as it stands on the page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Draft {
    Value(Stored),
    /// A number row holding something that is not a whole number.
    NotANumber,
}

impl Edits {
    /// Fields showing what `here` holds, and no picks.
    #[must_use]
    pub fn showing(here: &SettingsSource) -> Self {
        let fields = ROWS
            .iter()
            .filter(|row| matches!(row.kind, Kind::Text | Kind::Integer))
            .map(|row| {
                let text = match here.read(&row.key) {
                    Stored::Value(SettingValue::Text(text)) => text,
                    Stored::Value(SettingValue::Integer(number)) => number.to_string(),
                    Stored::Value(SettingValue::Flag(_)) | Stored::Unset | Stored::Other => {
                        String::new()
                    }
                };
                (row.id, TextEdit::new(text))
            })
            .collect();
        Self {
            fields,
            picks: HashMap::new(),
        }
    }

    /// The row's value as the page has it.
    #[must_use]
    pub fn draft(&self, here: &SettingsSource, row: &Row) -> Draft {
        let loaded = here.read(&row.key);
        if loaded == Stored::Other {
            return Draft::Value(Stored::Other);
        }
        let typed = self.fields.get(row.id).map_or("", |field| field.text.as_str());
        match row.kind {
            Kind::Text if typed.is_empty() => Draft::Value(match loaded {
                // An empty string in the file stays one unless it is cleared.
                Stored::Value(SettingValue::Text(text)) if text.is_empty() => {
                    Stored::Value(SettingValue::Text(text))
                }
                _ => Stored::Unset,
            }),
            Kind::Text => Draft::Value(Stored::Value(SettingValue::Text(typed.to_owned()))),
            Kind::Integer if typed.trim().is_empty() => Draft::Value(Stored::Unset),
            Kind::Integer => typed.trim().parse().map_or(Draft::NotANumber, |number| {
                Draft::Value(Stored::Value(SettingValue::Integer(number)))
            }),
            Kind::Choice(_) | Kind::Flag => {
                Draft::Value(self.picks.get(row.id).cloned().unwrap_or(loaded))
            }
        }
    }

    /// Whether the row differs from what the layer holds.
    #[must_use]
    pub fn is_changed(&self, here: &SettingsSource, row: &Row) -> bool {
        self.draft(here, row) != Draft::Value(here.read(&row.key))
    }

    /// How many rows differ from what the layer holds.
    #[must_use]
    pub fn changed(&self, here: &SettingsSource) -> usize {
        ROWS.iter().filter(|row| self.is_changed(here, row)).count()
    }

    /// The changes to write, or `None` while a row holds something that
    /// cannot be saved.
    #[must_use]
    pub fn changes(&self, here: &SettingsSource) -> Option<Vec<(SettingKey, Stored)>> {
        ROWS.iter()
            .filter(|row| self.is_changed(here, row))
            .map(|row| match self.draft(here, row) {
                Draft::Value(value) => Some((row.key, value)),
                Draft::NotANumber => None,
            })
            .collect()
    }
}

impl Sources {
    /// The value a row gets from under the layer being edited, and from
    /// where. `None` in the second place means the built-in default.
    #[must_use]
    pub fn inherited(&self, row: &Row) -> Option<(SettingValue, Option<Origin>)> {
        for (origin, layer) in &self.below {
            if let Stored::Value(value) = layer.read(&row.key) {
                return Some((value, Some(*origin)));
            }
        }
        // The merged view includes this layer, so it only says what is
        // inherited while this layer is silent.
        if self.here.read(&row.key) != Stored::Unset {
            return None;
        }
        match self.effective.as_ref()?.read(&row.key) {
            Stored::Value(value) => Some((value, None)),
            Stored::Unset | Stored::Other => None,
        }
    }
}

/// Write `changes` into `source`.
///
/// # Errors
/// When a name on the way to a key is taken by a plain value.
pub fn apply(
    source: &mut SettingsSource,
    changes: &[(SettingKey, Stored)],
) -> Result<(), crate::settings::SourceError> {
    for (key, value) in changes {
        match value {
            Stored::Value(value) => source.set(key, value.clone())?,
            Stored::Unset => {
                source.unset(key);
            }
            Stored::Other => {}
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{Draft, Edits, Origin, Sources, apply};
    use crate::screens::settings::repository::table;
    use crate::settings::{SettingValue, SettingsSource, Stored};

    fn source(text: &str) -> SettingsSource {
        SettingsSource::parse(text).expect("valid TOML")
    }

    fn row(id: &str) -> &'static table::Row {
        table::find(id).expect("a row with that id")
    }

    #[test]
    fn a_freshly_loaded_layer_has_no_changes() {
        let here = source(
            "[prompts]\ngeneral = \"\"\n[scripts]\nrun = { command = \"x\" }\n\
             [customization.workspace_defaults]\nport_block_size = 20\n[git]\narchive_on_merge = true\n",
        );
        let edits = Edits::showing(&here);
        assert_eq!(edits.changed(&here), 0);
        assert_eq!(edits.draft(&here, row("run-command")), Draft::Value(Stored::Other));
    }

    #[test]
    fn typing_changes_one_row_and_clearing_unsets_it() {
        let here = source("[customization.workspace_defaults]\nbase_branch = \"main\"\n");
        let mut edits = Edits::showing(&here);
        edits.fields.get_mut("base-branch").expect("field").text = "develop".to_owned();
        assert_eq!(edits.changed(&here), 1);
        let mut saved = here.clone();
        apply(&mut saved, &edits.changes(&here).expect("savable")).expect("applies");
        assert_eq!(
            saved.text(),
            "[customization.workspace_defaults]\nbase_branch = \"develop\"\n"
        );
        edits.fields.get_mut("base-branch").expect("field").text.clear();
        assert_eq!(edits.draft(&here, row("base-branch")), Draft::Value(Stored::Unset));
    }

    #[test]
    fn a_number_row_refuses_words() {
        let here = source("");
        let mut edits = Edits::showing(&here);
        edits.fields.get_mut("ports").expect("field").text = "ten".to_owned();
        assert_eq!(edits.draft(&here, row("ports")), Draft::NotANumber);
        assert_eq!(edits.changes(&here), None);
    }

    #[test]
    fn inherited_values_name_the_nearest_layer_that_sets_them() {
        let sources = Sources {
            here: source(""),
            below: vec![
                (Origin::Shared, source("[scripts]\ntest = \"cargo test\"\n")),
                (Origin::Global, source("[scripts]\ntest = \"make test\"\nlint = \"make lint\"\n")),
            ],
            effective: Some(source("[git]\narchive_on_merge = false\n")),
        };
        let text = |value: &str| SettingValue::Text(value.to_owned());
        assert_eq!(
            sources.inherited(row("test-command")),
            Some((text("cargo test"), Some(Origin::Shared)))
        );
        assert_eq!(
            sources.inherited(row("lint-command")),
            Some((text("make lint"), Some(Origin::Global)))
        );
        assert_eq!(
            sources.inherited(row("archive-on-merge")),
            Some((SettingValue::Flag(false), None))
        );
        assert_eq!(sources.inherited(row("build-command")), None);
    }
}
