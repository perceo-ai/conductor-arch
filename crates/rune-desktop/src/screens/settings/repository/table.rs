//! The rows of the Repository behavior section, as data: where each one
//! lives in the settings file, what kind of value it holds, and its words.
//! The page, the search index and the save are all driven from this table,
//! so adding a setting is one new entry.

use crate::settings::SettingKey;
use crate::strings::settings::repository as copy;

/// The headings the rows are gathered under, in page order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Group {
    Prompts,
    Commands,
    Workspaces,
    Git,
}

impl Group {
    pub const ALL: [Self; 4] = [Self::Prompts, Self::Commands, Self::Workspaces, Self::Git];

    #[must_use]
    pub const fn title(self) -> &'static str {
        match self {
            Self::Prompts => copy::PROMPTS,
            Self::Commands => copy::COMMANDS,
            Self::Workspaces => copy::WORKSPACES,
            Self::Git => copy::GIT,
        }
    }
}

/// One value a choice row offers: what the file holds, and what it is called.
#[derive(Debug, PartialEq, Eq)]
pub struct Choice {
    pub value: &'static str,
    pub label: &'static str,
}

/// What a row holds, which decides its control.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Text,
    Integer,
    Choice(&'static [Choice]),
    Flag,
}

#[derive(Debug)]
pub struct Row {
    /// Stable, unique, and part of the row's key on the page.
    pub id: &'static str,
    pub group: Group,
    pub key: SettingKey,
    pub kind: Kind,
    pub title: &'static str,
    pub detail: &'static str,
    /// Shown in an empty field when nothing is inherited.
    pub example: &'static str,
}

const RUN_MODES: &[Choice] = &[
    Choice { value: "concurrent", label: copy::RUN_TOGETHER },
    Choice { value: "nonconcurrent", label: copy::RUN_ONE },
];

/// The tabs the daemon accepts here. The previous app offered "files" and
/// "intel", which the daemon refuses, so choosing either made Save fail.
const TABS: &[Choice] = &[
    Choice { value: "chats", label: copy::TAB_CHATS },
    Choice { value: "changes", label: copy::TAB_CHANGES },
    Choice { value: "review", label: copy::TAB_REVIEW },
    Choice { value: "checks", label: copy::TAB_CHECKS },
    Choice { value: "todos", label: copy::TAB_TODOS },
    Choice { value: "processes", label: copy::TAB_PROCESSES },
    Choice { value: "terminal", label: copy::TAB_TERMINAL },
    Choice { value: "checkpoints", label: copy::TAB_CHECKPOINTS },
];

const PROMPTS: &[&str] = &["prompts"];
const SCRIPTS: &[&str] = &["scripts"];
const DEFAULTS: &[&str] = &["customization", "workspace_defaults"];
const GIT: &[&str] = &["git"];

#[allow(clippy::too_many_arguments)]
const fn row(
    id: &'static str,
    group: Group,
    tables: &'static [&'static str],
    key: &'static str,
    kind: Kind,
    title: &'static str,
    detail: &'static str,
    example: &'static str,
) -> Row {
    Row {
        id,
        group,
        key: SettingKey::new(tables, key),
        kind,
        title,
        detail,
        example,
    }
}

use Group as G;
use Kind as K;

#[rustfmt::skip]
pub const ROWS: &[Row] = &[
    row("general-prompt", G::Prompts, PROMPTS, "general", K::Text, copy::GENERAL_PROMPT, copy::GENERAL_PROMPT_DETAIL, copy::GENERAL_PROMPT_EXAMPLE),
    row("review-prompt", G::Prompts, PROMPTS, "code_review", K::Text, copy::REVIEW_PROMPT, copy::REVIEW_PROMPT_DETAIL, ""),
    row("setup-command", G::Commands, SCRIPTS, "setup", K::Text, copy::SETUP, copy::SETUP_DETAIL, copy::SETUP_EXAMPLE),
    row("run-command", G::Commands, SCRIPTS, "run", K::Text, copy::RUN, copy::RUN_DETAIL, copy::RUN_EXAMPLE),
    row("run-mode", G::Commands, SCRIPTS, "run_mode", K::Choice(RUN_MODES), copy::RUN_MODE, copy::RUN_MODE_DETAIL, ""),
    row("test-command", G::Commands, SCRIPTS, "test", K::Text, copy::TEST, copy::CHECK_DETAIL, copy::TEST_EXAMPLE),
    row("lint-command", G::Commands, SCRIPTS, "lint", K::Text, copy::LINT, copy::CHECK_DETAIL, ""),
    row("typecheck-command", G::Commands, SCRIPTS, "typecheck", K::Text, copy::TYPECHECK, copy::CHECK_DETAIL, ""),
    row("build-command", G::Commands, SCRIPTS, "build", K::Text, copy::BUILD, copy::CHECK_DETAIL, ""),
    row("base-branch", G::Workspaces, DEFAULTS, "base_branch", K::Text, copy::BASE_BRANCH, copy::BASE_BRANCH_DETAIL, copy::BASE_BRANCH_EXAMPLE),
    row("branch-prefix", G::Workspaces, DEFAULTS, "branch_prefix", K::Text, copy::BRANCH_PREFIX, copy::BRANCH_PREFIX_DETAIL, copy::BRANCH_PREFIX_EXAMPLE),
    row("workspace-folder", G::Workspaces, DEFAULTS, "workspace_parent", K::Text, copy::PARENT, copy::PARENT_DETAIL, copy::PARENT_EXAMPLE),
    row("ports", G::Workspaces, DEFAULTS, "port_block_size", K::Integer, copy::PORTS, copy::PORTS_DETAIL, copy::PORTS_EXAMPLE),
    row("first-tab", G::Workspaces, DEFAULTS, "default_visible_tab", K::Choice(TABS), copy::FIRST_TAB, copy::FIRST_TAB_DETAIL, ""),
    row("delete-branch", G::Git, GIT, "delete_branch_on_archive", K::Flag, copy::DELETE_BRANCH, copy::DELETE_BRANCH_DETAIL, ""),
    row("archive-on-merge", G::Git, GIT, "archive_on_merge", K::Flag, copy::ARCHIVE_ON_MERGE, copy::ARCHIVE_ON_MERGE_DETAIL, ""),
    row("push-setup", G::Git, GIT, "worktree_push_auto_setup_remote", K::Flag, copy::PUSH_SETUP, copy::PUSH_SETUP_DETAIL, ""),
];

/// The row with this id.
#[cfg(test)]
#[must_use]
pub fn find(id: &str) -> Option<&'static Row> {
    ROWS.iter().find(|row| row.id == id)
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use archductor_core::settings::{repository_settings_from_toml, repository_settings_to_toml};

    use super::{Kind, ROWS};
    use crate::settings::{SettingValue, SettingsSource, Stored};

    #[test]
    fn ids_and_keys_are_unique() {
        let ids: HashSet<_> = ROWS.iter().map(|row| row.id).collect();
        let keys: HashSet<_> = ROWS.iter().map(|row| row.key).collect();
        assert_eq!(ids.len(), ROWS.len());
        assert_eq!(keys.len(), ROWS.len());
    }

    /// CLI parity: `archductor archcar save-settings` and the daemon read
    /// settings through core's parser. Every value a row can write must be
    /// one that parser accepts and keeps under the same key.
    #[test]
    fn every_value_a_row_writes_is_one_the_cli_and_the_daemon_read() {
        for row in ROWS {
            let values: Vec<SettingValue> = match row.kind {
                Kind::Text => vec![SettingValue::Text("make it so".to_owned())],
                Kind::Integer => vec![SettingValue::Integer(12)],
                Kind::Flag => vec![SettingValue::Flag(true), SettingValue::Flag(false)],
                Kind::Choice(choices) => choices
                    .iter()
                    .map(|choice| SettingValue::Text(choice.value.to_owned()))
                    .collect(),
            };
            for value in values {
                let mut written = SettingsSource::parse("").unwrap();
                written.set(&row.key, value.clone()).unwrap();
                let settings = repository_settings_from_toml(&written.text())
                    .unwrap_or_else(|error| panic!("{} = {value:?} is refused: {error}", row.id));
                let read = SettingsSource::parse(&repository_settings_to_toml(&settings).unwrap())
                    .unwrap();
                assert_eq!(
                    read.read(&row.key),
                    Stored::Value(value),
                    "{} is kept under the key the page writes",
                    row.id
                );
            }
        }
    }
}
