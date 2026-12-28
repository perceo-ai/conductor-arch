//! Every user-facing string, in one place, so copy is reviewed in one place.
//!
//! Rules (see `docs/rune/QUALITY.md`, "UI copy"):
//! - Sentence case for labels, buttons, menu items, tooltips and messages.
//! - Title Case only for proper nouns and product names: Archductor,
//!   Archductors, Claude, GitHub.
//! - One word per thing: "workspace", "repository", "chat", "pull request".
//! - No developer jargon: no RPC names, no enum names, no raw error codes.
//!
//! Each screen keeps its copy in its own file, `strings/<screen>.rs`, and adds
//! one `pub mod <screen>;` line to the sorted list below. Nothing else in this
//! file changes when a screen is added.

pub mod achievements;
pub mod alerts;
pub mod appearance;
pub mod archductor;
pub mod attention;
pub mod changes;
pub mod chat;
pub mod chat_cards;
pub mod chat_tabs;
pub mod checkpoints;
pub mod commands;
pub mod composer;
pub mod connection;
pub mod context;
pub mod copied;
pub mod cut_off;
pub mod dashboard;
pub mod decisions;
pub mod dialog;
pub mod dialogs;
pub mod diff;
pub mod diff_viewer;
pub mod files;
pub mod find;
pub mod gallery;
pub mod history;
pub mod host_setup;
pub mod machines;
pub mod os;
pub mod palette;
pub mod panels;
pub mod prefs;
pub mod processes;
pub mod prompts;
pub mod pull_request;
pub mod schedules;
pub mod search;
pub mod settings;
pub mod shell;
pub mod shortcuts;
pub mod sidebar;
pub mod sidebar_arrange;
pub mod sidebar_menus;
pub mod sidebar_peeks;
pub mod summary;
pub mod terminal;
pub mod time;
pub mod timeline;
pub mod toast;
pub mod todos;
pub mod updates;
pub mod usage;
pub mod usage_limit;
pub mod window;
pub mod workbench;
pub mod workspace;
pub mod workspaces;

/// The product.
pub const APP_NAME: &str = "Archductor";

/// Formats a count with its noun: `1 agent session`, `3 agent sessions`.
#[must_use]
pub fn count(n: usize, singular: &str, plural: &str) -> String {
    format!("{n} {}", if n == 1 { singular } else { plural })
}
