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
pub mod attention;
pub mod changes;
pub mod chat;
pub mod checkpoints;
pub mod commands;
pub mod connection;
pub mod context;
pub mod dashboard;
pub mod dialog;
pub mod dialogs;
pub mod diff;
pub mod diff_viewer;
pub mod files;
pub mod gallery;
pub mod history;
pub mod host_daemon_update;
pub mod host_mcp;
pub mod host_pairing;
pub mod host_readiness;
pub mod host_service;
pub mod host_setup;
pub mod host_skills;
pub mod host_usage;
pub mod machines;
pub mod os;
pub mod palette;
pub mod panels;
pub mod placeholder;
pub mod prefs;
pub mod processes;
pub mod pull_request;
pub mod settings;
pub mod shell;
pub mod shortcuts;
pub mod sidebar;
pub mod sidebar_menus;
pub mod sidebar_peeks;
pub mod summary;
pub mod terminal;
pub mod time;
pub mod timeline;
pub mod toast;
pub mod todos;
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
