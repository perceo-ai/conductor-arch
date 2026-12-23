//! What the daemon's records mean, as typed values.
//!
//! The archcar protocol carries several facts as free strings (`status`,
//! `pull_request_state`, `pull_request_checks`). They are parsed into enums
//! here, once, so no view compares strings. See `docs/rune/CLEANUP.md`.

pub mod background_task;
pub mod changes;
pub mod commits;
pub mod drag;
pub mod fuzzy;
pub mod git_state;
pub mod ids;
pub mod models;
pub mod patch;
pub mod stage;
pub mod text;
pub mod time;
pub mod workspace;

pub use background_task::{BackgroundTaskFacts, TaskStatus};
pub use drag::WorkspaceDrag;
pub use git_state::{GitState, GitStateKind, Tone};
pub use ids::{ChatId, LayoutPresetId, WorkspaceId};
<<<<<<< HEAD
=======
pub use stage::Stage;
>>>>>>> origin/main
pub use time::{Age, Date, parse_timestamp};
pub use workspace::{Activity, Lifecycle, WorkspaceFacts};
