//! One layer of the daemon's settings, as the text a person can also edit by
//! hand.
//!
//! The daemon sends and takes each layer (shared defaults, a repository's
//! committed settings, a repository's local overrides) as TOML text. This is
//! the one place that text is read and changed. It keeps the file as written:
//! changing one key leaves every comment, blank line and other key where it
//! was, and a key is found whether its table is written as `[git]`, as
//! `git = { .. }` or as `git.archive_on_merge = true`.
//!
//! The Electron app did this with regular expressions over lines, which could
//! not read arrays, inline tables or multi-line strings.

use toml_edit::{DocumentMut, Item, Table, TableLike, Value};

/// Where one setting lives: the tables to walk, then the key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SettingKey {
    pub tables: &'static [&'static str],
    pub key: &'static str,
}

impl SettingKey {
    #[must_use]
    pub const fn new(tables: &'static [&'static str], key: &'static str) -> Self {
        Self { tables, key }
    }
}

/// A value this app edits as one field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SettingValue {
    Text(String),
    Integer(i64),
    Flag(bool),
}

/// What a layer holds under a key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stored {
    /// The layer does not set it; a lower layer or the built-in default
    /// applies.
    Unset,
    Value(SettingValue),
    /// Set, but to something one field cannot show: a list, a table, a date.
    /// It is left alone.
    Other,
}

/// Why a layer's text could not be read or changed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SourceError {
    /// The text is not valid TOML. Holds the parser's account of where.
    #[error("{0}")]
    Invalid(String),
    /// A name on the way to the key is already used for a plain value, so no
    /// table can go there.
    #[error("{0}")]
    NotATable(String),
}

/// One layer's settings text, ready to read and change key by key.
#[derive(Debug, Clone)]
pub struct SettingsSource {
    document: DocumentMut,
}

impl SettingsSource {
    /// # Errors
    /// [`SourceError::Invalid`] when `text` is not TOML.
    pub fn parse(text: &str) -> Result<Self, SourceError> {
        text.parse::<DocumentMut>()
            .map(|document| Self { document })
            .map_err(|error| SourceError::Invalid(error.to_string()))
    }

    /// What this layer sets `key` to.
    #[must_use]
    pub fn read(&self, key: &SettingKey) -> Stored {
        let mut table: &dyn TableLike = self.document.as_table();
        for name in key.tables {
            match table.get(name).and_then(Item::as_table_like) {
                Some(next) => table = next,
                None => return Stored::Unset,
            }
        }
        match table.get(key.key) {
            None | Some(Item::None) => Stored::Unset,
            Some(Item::Value(Value::String(text))) => {
                Stored::Value(SettingValue::Text(text.value().clone()))
            }
            Some(Item::Value(Value::Integer(number))) => {
                Stored::Value(SettingValue::Integer(*number.value()))
            }
            Some(Item::Value(Value::Boolean(flag))) => {
                Stored::Value(SettingValue::Flag(*flag.value()))
            }
            Some(_) => Stored::Other,
        }
    }

    /// Set `key`, creating its table if the layer has none. A value already
    /// there is replaced in place, so a comment after it stays.
    ///
    /// # Errors
    /// [`SourceError::NotATable`] when a name on the way is a plain value.
    pub fn set(&mut self, key: &SettingKey, value: SettingValue) -> Result<(), SourceError> {
        let mut table: &mut dyn TableLike = self.document.as_table_mut();
        let mut inline = false;
        for (depth, name) in key.tables.iter().enumerate() {
            if table.get(name).is_none() {
                let mut created = Table::new();
                // Only the last table gets a `[header]`; the ones above it
                // exist to hold it and would be empty headers otherwise.
                created.set_implicit(depth + 1 < key.tables.len());
                table.insert(name, Item::Table(created));
            }
            let next = table
                .get_mut(name)
                .ok_or_else(|| SourceError::NotATable((*name).to_owned()))?;
            inline = next.is_inline_table();
            table = next
                .as_table_like_mut()
                .ok_or_else(|| SourceError::NotATable((*name).to_owned()))?;
        }
        let mut next = match value {
            SettingValue::Text(text) => Value::from(text),
            SettingValue::Integer(number) => Value::from(number),
            SettingValue::Flag(flag) => Value::from(flag),
        };
        match table.get_mut(key.key) {
            Some(Item::Value(current)) => {
                *next.decor_mut() = current.decor().clone();
                *current = next;
            }
            _ => {
                table.insert(key.key, Item::Value(next));
                // A key added to `{ .. }` takes over the space before the
                // closing brace; set the commas and spaces straight.
                if inline {
                    table.fmt();
                }
            }
        }
        Ok(())
    }

    /// Remove `key` from this layer, so a lower layer applies again. Returns
    /// whether it was set.
    pub fn unset(&mut self, key: &SettingKey) -> bool {
        let mut table: &mut dyn TableLike = self.document.as_table_mut();
        for name in key.tables {
            match table.get_mut(name).and_then(Item::as_table_like_mut) {
                Some(next) => table = next,
                None => return false,
            }
        }
        table.remove(key.key).is_some()
    }

    /// The layer as text, to send back to the daemon.
    #[must_use]
    pub fn text(&self) -> String {
        self.document.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::{SettingKey, SettingValue, SettingsSource, SourceError, Stored};

    const SETUP: SettingKey = SettingKey::new(&["scripts"], "setup");
    const RUN: SettingKey = SettingKey::new(&["scripts"], "run");
    const ARCHIVE_ON_MERGE: SettingKey = SettingKey::new(&["git"], "archive_on_merge");
    const BASE_BRANCH: SettingKey =
        SettingKey::new(&["customization", "workspace_defaults"], "base_branch");
    const PORT_BLOCK: SettingKey =
        SettingKey::new(&["customization", "workspace_defaults"], "port_block_size");

    const WRITTEN: &str = r#"# Team settings. Ask before changing.
file_include_globs = [".env", "config/*.local"]

[scripts]
# Installs everything.
setup = "pnpm install" # keep in step with CI
test = """
cargo test
"""

[scripts.run.web]
command = "pnpm dev"
default = true

[git]
archive_on_merge = false

[future_section]
unknown_key = { nested = [1, 2, 3] }
"#;

    fn source(text: &str) -> SettingsSource {
        SettingsSource::parse(text).unwrap()
    }

    #[test]
    fn reads_text_numbers_flags_and_what_it_cannot_show() {
        let source = source(WRITTEN);
        assert_eq!(
            source.read(&SETUP),
            Stored::Value(SettingValue::Text("pnpm install".into()))
        );
        assert_eq!(
            source.read(&ARCHIVE_ON_MERGE),
            Stored::Value(SettingValue::Flag(false))
        );
        assert_eq!(source.read(&BASE_BRANCH), Stored::Unset);
        assert_eq!(
            source.read(&RUN),
            Stored::Other,
            "several run scripts are a table, not one command"
        );
        assert_eq!(
            source.read(&SettingKey::new(&["scripts"], "test")),
            Stored::Value(SettingValue::Text("cargo test\n".into())),
            "a multi-line string is read whole"
        );
    }

    #[test]
    fn changing_one_key_changes_only_that_key() {
        let mut source = source(WRITTEN);
        source
            .set(&SETUP, SettingValue::Text("npm ci".into()))
            .unwrap();
        assert_eq!(
            source.text(),
            WRITTEN.replace("\"pnpm install\"", "\"npm ci\""),
            "comments, the trailing comment, unknown keys and order all stay"
        );
    }

    #[test]
    fn a_new_key_joins_its_table_and_a_new_table_gets_one_header() {
        let mut source = source(WRITTEN);
        source
            .set(
                &SettingKey::new(&["git"], "delete_branch_on_archive"),
                SettingValue::Flag(true),
            )
            .unwrap();
        source.set(&PORT_BLOCK, SettingValue::Integer(20)).unwrap();
        let text = source.text();
        assert!(text.starts_with("# Team settings. Ask before changing.\n"));
        assert!(text.contains("archive_on_merge = false\ndelete_branch_on_archive = true\n"));
        assert!(text.contains("[customization.workspace_defaults]\nport_block_size = 20\n"));
        assert!(
            !text.contains("[customization]\n"),
            "no empty header for the table in between: {text}"
        );
        assert!(text.contains("unknown_key = { nested = [1, 2, 3] }"));
        let reread = SettingsSource::parse(&text).unwrap();
        assert_eq!(
            reread.read(&PORT_BLOCK),
            Stored::Value(SettingValue::Integer(20))
        );
    }

    #[test]
    fn removing_a_key_leaves_the_rest() {
        let mut source = source(WRITTEN);
        assert!(source.unset(&ARCHIVE_ON_MERGE));
        assert!(!source.unset(&ARCHIVE_ON_MERGE));
        assert!(!source.unset(&BASE_BRANCH));
        assert_eq!(source.read(&ARCHIVE_ON_MERGE), Stored::Unset);
        assert_eq!(
            source.text(),
            WRITTEN.replace("archive_on_merge = false\n", "")
        );
    }

    #[test]
    fn inline_tables_and_dotted_keys_are_the_same_table() {
        let mut inline = source("git = { archive_on_merge = true }\n");
        assert_eq!(
            inline.read(&ARCHIVE_ON_MERGE),
            Stored::Value(SettingValue::Flag(true))
        );
        inline
            .set(&ARCHIVE_ON_MERGE, SettingValue::Flag(false))
            .unwrap();
        assert_eq!(inline.text(), "git = { archive_on_merge = false }\n");

        inline
            .set(
                &SettingKey::new(&["git"], "delete_branch_on_archive"),
                SettingValue::Flag(true),
            )
            .unwrap();
        assert_eq!(
            inline.text(),
            "git = { archive_on_merge = false, delete_branch_on_archive = true }\n",
            "a new key joins the inline table with its commas in place"
        );

        let dotted = source("customization.workspace_defaults.base_branch = \"develop\"\n");
        assert_eq!(
            dotted.read(&BASE_BRANCH),
            Stored::Value(SettingValue::Text("develop".into()))
        );
    }

    #[test]
    fn text_with_quotes_and_newlines_survives_being_written() {
        let mut source = source("");
        let awkward = "say \"hi\" \\ then\nstop # not a comment";
        source
            .set(&SETUP, SettingValue::Text(awkward.into()))
            .unwrap();
        let reread = SettingsSource::parse(&source.text()).unwrap();
        assert_eq!(
            reread.read(&SETUP),
            Stored::Value(SettingValue::Text(awkward.into()))
        );
    }

    #[test]
    fn bad_text_and_blocked_paths_are_errors_not_guesses() {
        assert!(matches!(
            SettingsSource::parse("[scripts\nsetup ="),
            Err(SourceError::Invalid(_))
        ));
        let mut blocked = source("git = \"no\"\n");
        assert_eq!(
            blocked.set(&ARCHIVE_ON_MERGE, SettingValue::Flag(true)),
            Err(SourceError::NotATable("git".into()))
        );
        assert_eq!(blocked.text(), "git = \"no\"\n");
    }
}
