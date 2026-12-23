//! What the daemon's records mean, as typed values.
//!
//! The archcar protocol carries several facts as free strings (`status`,
//! `pull_request_state`, `pull_request_checks`). They are parsed into enums
//! here, once, so no view compares strings. See `docs/rune/CLEANUP.md`.

pub mod drag;
pub mod fuzzy;
pub mod git_state;
pub mod ids;
pub mod text;
pub mod workspace;

pub use drag::WorkspaceDrag;
pub use git_state::{GitState, GitStateKind, Tone};
pub use ids::{ChatId, LayoutPresetId, WorkspaceId};
pub use workspace::{Activity, Lifecycle, WorkspaceFacts};
