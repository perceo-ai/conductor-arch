//! What the page would save: the look as the person has it now, compared
//! with what the settings file held when it was loaded. Nothing here talks
//! to the daemon or draws.
//!
//! The accent is one choice, a preset or a color of the person's own, though
//! the file spreads it over two keys: `accent_color` (a preset's name, or a
//! hex color) and `colors.accent`. It is read from both here, once, and
//! written to both when it changes, so every reader of the file agrees.

use std::collections::HashMap;

use archductor_core::settings::repository_settings_from_toml;
use rune::TextEdit;

use super::table::{self, CUSTOM_ACCENT_ROW, FIELDS, Field, Value};
use crate::screens::settings::repository::apply;
use crate::settings::{Appearance, SettingKey, SettingValue, SettingsSource, Stored};
use crate::theme::{Accent, Density, ModePreference, Rgba};

/// The look a settings file describes, read the way the app reads it at
/// startup. `None` when the file as a whole cannot be used.
#[must_use]
pub fn look(text: &str) -> Option<Appearance> {
    let settings = repository_settings_from_toml(text).ok()?;
    Some(Appearance::from_view(&settings.customization.view))
}

fn shown(stored: Stored) -> String {
    match stored {
        Stored::Value(SettingValue::Text(text)) => text.trim().to_owned(),
        Stored::Value(SettingValue::Integer(number)) => number.to_string(),
        Stored::Value(SettingValue::Flag(_)) | Stored::Unset | Stored::Other => String::new(),
    }
}

/// What the file holds, in the page's terms.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Saved {
    pub mode: ModePreference,
    pub density: Density,
    /// The preset in force when no custom accent is set.
    pub preset: Accent,
    /// Each field's text, by row id. An unset key is an empty field.
    texts: HashMap<&'static str, String>,
}

impl Saved {
    #[must_use]
    pub fn read(source: &SettingsSource) -> Self {
        let accent_color = shown(source.read(&table::ACCENT));
        let mut texts: HashMap<&'static str, String> = FIELDS
            .iter()
            .map(|field| (field.id, shown(source.read(&field.key))))
            .collect();
        // A color in `accent_color` is a custom accent too.
        if let Some(custom) = texts.get_mut(CUSTOM_ACCENT_ROW)
            && custom.is_empty()
            && Rgba::from_hex(&accent_color).is_some()
        {
            custom.clone_from(&accent_color);
        }
        Self {
            mode: ModePreference::from_name(&shown(source.read(&table::THEME))).unwrap_or_default(),
            density: Density::from_name(&shown(source.read(&table::DENSITY))).unwrap_or_default(),
            preset: Accent::from_name(&accent_color).unwrap_or_default(),
            texts,
        }
    }

    #[must_use]
    pub fn text(&self, id: &str) -> &str {
        self.texts.get(id).map_or("", String::as_str)
    }
}

/// The page as the person has it.
#[derive(Default)]
pub struct Draft {
    pub mode: ModePreference,
    pub density: Density,
    pub preset: Accent,
    pub fields: HashMap<&'static str, TextEdit>,
}

/// How the draft differs from the file.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Changes {
    /// The keys to write. Rows that cannot be saved are left out.
    pub writes: Vec<(SettingKey, Stored)>,
    /// How many rows differ.
    pub rows: usize,
    /// A changed row holds something that cannot be saved.
    pub blocked: bool,
}

fn stored(value: Value) -> Option<Stored> {
    match value {
        Value::Unset => Some(Stored::Unset),
        Value::Set(value) => Some(Stored::Value(value)),
        Value::Invalid => None,
    }
}

impl Draft {
    /// A draft showing what the file holds.
    #[must_use]
    pub fn showing(saved: &Saved) -> Self {
        Self {
            mode: saved.mode,
            density: saved.density,
            preset: saved.preset,
            fields: FIELDS
                .iter()
                .map(|field| (field.id, TextEdit::new(saved.text(field.id))))
                .collect(),
        }
    }

    /// A field's text, without the spaces around it.
    #[must_use]
    pub fn text(&self, id: &str) -> &str {
        self.fields.get(id).map_or("", |field| field.text.trim())
    }

    /// Whether a custom accent is set, valid or not.
    #[must_use]
    pub fn has_custom_accent(&self) -> bool {
        !self.text(CUSTOM_ACCENT_ROW).is_empty()
    }

    /// Whether the accent, preset or custom, differs from the file's.
    #[must_use]
    pub fn accent_changed(&self, saved: &Saved) -> bool {
        let custom = self.text(CUSTOM_ACCENT_ROW);
        custom != saved.text(CUSTOM_ACCENT_ROW) || (custom.is_empty() && self.preset != saved.preset)
    }

    /// Whether a field's text differs from the file's.
    #[must_use]
    pub fn field_changed(&self, saved: &Saved, field: &Field) -> bool {
        self.text(field.id) != saved.text(field.id)
    }

    fn accent_writes(&self, custom: &Field) -> Option<Vec<(SettingKey, Stored)>> {
        Some(match custom.value(self.text(CUSTOM_ACCENT_ROW)) {
            Value::Invalid => return None,
            Value::Unset => vec![
                (
                    table::ACCENT,
                    Stored::Value(SettingValue::Text(self.preset.name().to_owned())),
                ),
                (custom.key, Stored::Unset),
            ],
            Value::Set(color) => vec![
                (table::ACCENT, Stored::Value(color.clone())),
                (custom.key, Stored::Value(color)),
            ],
        })
    }

    /// This draft moved onto a fresh read of the file, `after`: each row
    /// shows what the file holds now, except the rows the person changed
    /// against `before`, which stay as they were typed and still unsaved.
    /// A row whose keys are in `written` was just saved over, so it shows
    /// the file: what was saved is the newer choice.
    #[must_use]
    pub fn rebased(&self, before: &Saved, after: &Saved, written: &[SettingKey]) -> Self {
        let kept = |keys: &[SettingKey]| !keys.iter().any(|key| written.contains(key));
        let mut next = Self::showing(after);
        if self.mode != before.mode && kept(&[table::THEME]) {
            next.mode = self.mode;
        }
        if self.density != before.density && kept(&[table::DENSITY]) {
            next.density = self.density;
        }
        for field in &FIELDS {
            let edited = if field.id == CUSTOM_ACCENT_ROW {
                self.accent_changed(before) && kept(&[table::ACCENT, field.key])
            } else {
                self.field_changed(before, field) && kept(&[field.key])
            };
            if !edited {
                continue;
            }
            if field.id == CUSTOM_ACCENT_ROW {
                next.preset = self.preset;
            }
            if let Some(typed) = self.fields.get(field.id) {
                next.fields.insert(field.id, typed.clone());
            }
        }
        next
    }

    #[must_use]
    pub fn changes(&self, saved: &Saved) -> Changes {
        let mut changes = Changes::default();
        let name = |name: &str| Stored::Value(SettingValue::Text(name.to_owned()));
        if self.mode != saved.mode {
            changes.rows += 1;
            changes.writes.push((table::THEME, name(self.mode.name())));
        }
        if self.density != saved.density {
            changes.rows += 1;
            changes.writes.push((table::DENSITY, name(self.density.name())));
        }
        for field in &FIELDS {
            let writes = if field.id == CUSTOM_ACCENT_ROW {
                if !self.accent_changed(saved) {
                    continue;
                }
                self.accent_writes(field)
            } else if self.field_changed(saved, field) {
                stored(field.value(self.text(field.id))).map(|value| vec![(field.key, value)])
            } else {
                continue;
            };
            changes.rows += 1;
            match writes {
                Some(writes) => changes.writes.extend(writes),
                None => changes.blocked = true,
            }
        }
        changes
    }
}

/// The look `source` would describe with `writes` saved: what the page
/// previews. `None` when the file could not be used even so.
#[must_use]
pub fn preview(source: &SettingsSource, writes: &[(SettingKey, Stored)]) -> Option<Appearance> {
    let mut next = source.clone();
    apply(&mut next, writes).ok()?;
    look(&next.text())
}

#[cfg(test)]
mod tests {
    use super::{Changes, Draft, Saved, look, preview};
    use crate::screens::settings::appearance::table::{self, CUSTOM_ACCENT_ROW};
    use crate::settings::{SettingValue, SettingsSource, Stored};
    use crate::theme::{Accent, AccentChoice, ColorKey, Density, ModePreference, Rgba};

    fn source(text: &str) -> SettingsSource {
        SettingsSource::parse(text).expect("valid TOML")
    }

    fn page(text: &str) -> (SettingsSource, Saved, Draft) {
        let source = source(text);
        let saved = Saved::read(&source);
        let draft = Draft::showing(&saved);
        (source, saved, draft)
    }

    fn typed(draft: &mut Draft, id: &str, text: &str) {
        draft.fields.get_mut(id).expect("a field").text = text.to_owned();
    }

    fn text(value: &str) -> Stored {
        Stored::Value(SettingValue::Text(value.to_owned()))
    }

    #[test]
    fn an_empty_file_is_the_default_look_with_nothing_to_save() {
        let (_, saved, draft) = page("");
        assert_eq!(saved.mode, ModePreference::System);
        assert_eq!(saved.density, Density::Compact);
        assert_eq!(saved.preset, Accent::Champagne);
        assert_eq!(draft.changes(&saved), Changes::default());
    }

    #[test]
    fn the_file_is_read_into_the_page_and_garbage_means_the_default() {
        let (_, saved, draft) = page(
            "[customization.view]\ntheme = \"Light\"\ndensity = \"roomy\"\naccent_color = \"Sage\"\n\
             ui_font = \" Inter \"\nui_font_size = 15\n\n\
             [customization.view.colors]\ndanger = \"#AA0000\"\ntext = \"teal\"\n",
        );
        assert_eq!(saved.mode, ModePreference::Light);
        assert_eq!(saved.density, Density::Compact);
        assert_eq!(saved.preset, Accent::Sage);
        assert_eq!(draft.text("ui-font"), "Inter");
        assert_eq!(draft.text("ui-font-size"), "15");
        assert_eq!(draft.text("color-danger"), "#AA0000");
        assert_eq!(draft.text("color-text"), "teal", "shown as written, to be fixed");
        // Nothing was touched, so nothing is written: not even the bad color.
        assert_eq!(draft.changes(&saved), Changes::default());
    }

    #[test]
    fn a_custom_accent_is_read_from_either_key() {
        for file in [
            "[customization.view]\naccent_color = \"#336699\"\n",
            "[customization.view]\naccent_color = \"sage\"\n[customization.view.colors]\naccent = \"#336699\"\n",
            "[customization.view]\ncolors = { accent = \"#336699\" }\n",
        ] {
            let (_, saved, draft) = page(file);
            assert_eq!(draft.text(CUSTOM_ACCENT_ROW), "#336699", "{file}");
            assert!(draft.has_custom_accent());
            assert_eq!(draft.changes(&saved), Changes::default(), "{file}");
        }
    }

    #[test]
    fn choosing_a_preset_names_it_and_drops_the_custom_color() {
        let (source, saved, mut draft) = page(
            "[customization.view]\naccent_color = \"#336699\"\n\n[customization.view.colors]\naccent = \"#336699\"\n",
        );
        draft.preset = Accent::Steel;
        typed(&mut draft, CUSTOM_ACCENT_ROW, "");
        let changes = draft.changes(&saved);
        assert_eq!(changes.rows, 1);
        assert_eq!(
            changes.writes,
            [
                (table::ACCENT, text("steel")),
                (table::find(CUSTOM_ACCENT_ROW).unwrap().key, Stored::Unset),
            ]
        );
        let look = preview(&source, &changes.writes).expect("a look");
        assert_eq!(look.accent, AccentChoice::Preset(Accent::Steel));
        assert_eq!(look.colors.get(ColorKey::Accent), None);
    }

    #[test]
    fn a_custom_accent_is_written_to_both_keys() {
        let (source, saved, mut draft) = page("");
        typed(&mut draft, CUSTOM_ACCENT_ROW, "#336699");
        let changes = draft.changes(&saved);
        assert_eq!((changes.rows, changes.blocked), (1, false));
        let mut written = source.clone();
        super::apply(&mut written, &changes.writes).unwrap();
        assert_eq!(
            written.text(),
            "[customization.view]\naccent_color = \"#336699\"\n\n\
             [customization.view.colors]\naccent = \"#336699\"\n"
        );
        let color = Rgba::from_hex("#336699").unwrap();
        let look = look(&written.text()).unwrap();
        assert_eq!(look.accent, AccentChoice::Custom(color));
        assert_eq!(look.colors.get(ColorKey::Accent), Some(color));
    }

    #[test]
    fn a_row_that_cannot_be_saved_blocks_and_is_left_out_of_the_preview() {
        let (source, saved, mut draft) = page("");
        draft.mode = ModePreference::Dark;
        typed(&mut draft, "color-background", "navy");
        typed(&mut draft, "ui-font-size", "40");
        typed(&mut draft, CUSTOM_ACCENT_ROW, "#12");
        let changes = draft.changes(&saved);
        assert_eq!(changes.rows, 4);
        assert!(changes.blocked);
        assert_eq!(changes.writes, [(table::THEME, text("dark"))]);
        let look = preview(&source, &changes.writes).unwrap();
        assert_eq!(look.mode, ModePreference::Dark);
        assert!(look.colors.is_empty());
    }

    #[test]
    fn a_file_with_only_the_colors_table_gets_a_header_for_the_rest() {
        // The previous app finds a key only under a literal
        // `[customization.view]` line.
        let (file, saved, mut draft) =
            page("[customization.view.colors]\ndanger = \"#aa0000\"\n");
        draft.density = Density::Cozy;
        let mut written = file.clone();
        super::apply(&mut written, &draft.changes(&saved).writes).unwrap();
        let text = written.text();
        assert!(text.contains("[customization.view]\ndensity = \"cozy\"\n"), "{text}");
        assert!(text.contains("[customization.view.colors]\ndanger = \"#aa0000\"\n"), "{text}");
        let reread = Saved::read(&source(&text));
        assert_eq!(reread.density, Density::Cozy);
        assert_eq!(reread.text("color-danger"), "#aa0000");
    }

    #[test]
    fn a_fresh_read_keeps_the_edits_and_shows_the_rest_of_the_file() {
        let (_, before, mut draft) = page("[customization.view]\nui_font_size = 14\ndensity = \"cozy\"\n");
        typed(&mut draft, "ui-font-size", "16");
        // Saved elsewhere meanwhile: another theme and density. Nothing
        // here touched those rows, so the file's values show.
        let after = Saved::read(&source(
            "[customization.view]\nui_font_size = 14\ndensity = \"comfortable\"\ntheme = \"light\"\n",
        ));
        let next = draft.rebased(&before, &after, &[table::THEME]);
        assert_eq!(next.text("ui-font-size"), "16");
        assert_eq!(next.mode, ModePreference::Light);
        assert_eq!(next.density, Density::Comfortable);
        let changes = next.changes(&after);
        assert_eq!(changes.rows, 1, "the edit is still to be saved");
        assert_eq!(
            changes.writes,
            [(table::find("ui-font-size").unwrap().key, Stored::Value(SettingValue::Integer(16)))]
        );
    }

    #[test]
    fn a_row_just_saved_over_shows_what_was_saved_not_the_edit() {
        let (_, before, mut draft) = page(
            "[customization.view]\naccent_color = \"sage\"\n",
        );
        draft.mode = ModePreference::Dark;
        typed(&mut draft, CUSTOM_ACCENT_ROW, "#336699");
        let after = Saved::read(&source(
            "[customization.view]\naccent_color = \"steel\"\ntheme = \"light\"\n",
        ));
        let custom = table::find(CUSTOM_ACCENT_ROW).unwrap().key;
        // The accent command wrote both accent keys: its choice wins. The
        // theme edit was not among the writes, so it is kept.
        let next = draft.rebased(&before, &after, &[table::ACCENT, custom]);
        assert_eq!(next.text(CUSTOM_ACCENT_ROW), "");
        assert_eq!(next.preset, Accent::Steel);
        assert_eq!(next.mode, ModePreference::Dark);
        assert_eq!(next.changes(&after).rows, 1);
    }

    #[test]
    fn clearing_a_field_unsets_its_key_and_keeps_the_rest_of_the_file() {
        let file = "# Mine.\n[customization.view]\nui_font_size = 15 # big\nterminal_scrollback = 9000\n\n[scripts]\ntest = \"make test\"\n";
        let (source, saved, mut draft) = page(file);
        typed(&mut draft, "scrollback", "");
        typed(&mut draft, "ui-font-size", "16");
        let changes = draft.changes(&saved);
        assert_eq!(changes.rows, 2);
        let mut written = source.clone();
        super::apply(&mut written, &changes.writes).unwrap();
        assert_eq!(
            written.text(),
            "# Mine.\n[customization.view]\nui_font_size = 16 # big\n\n[scripts]\ntest = \"make test\"\n"
        );
    }
}
