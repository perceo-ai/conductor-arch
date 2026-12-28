//! What the daemon's records mean, as typed values.
//!
//! The archcar protocol carries several facts as free strings (`status`,
//! `pull_request_state`, `pull_request_checks`). They are parsed into enums
//! here, once, so no view compares strings. See `docs/rune/CLEANUP.md`.

pub mod alerts;
pub mod archductor_watch;
pub mod background_task;
pub mod changes;
pub mod chat;
pub mod commits;
pub mod context;
pub mod drag;
pub mod fuzzy;
pub mod git_state;
pub mod ids;
pub mod language;
pub mod models;
pub mod patch;
pub mod processes;
pub mod pull_request;
pub mod stage;
pub mod text;
pub mod text_search;
pub mod time;
pub mod updates;
pub mod work_items;
pub mod workspace;
pub mod workspace_file;

pub use background_task::{BackgroundTaskFacts, TaskStatus};
pub use drag::WorkspaceDrag;
pub use git_state::{GitState, GitStateKind, Tone};
pub use ids::{ChatId, LayoutPresetId, WorkspaceId};
pub use stage::Stage;
pub use time::{Age, Date, parse_timestamp};
pub use workspace::{Activity, Lifecycle, WorkspaceFacts};
