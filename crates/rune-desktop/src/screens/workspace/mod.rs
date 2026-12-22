//! A workspace: its chats, diff, files and terminal. Not built yet: see
//! PARITY.md for its work packages.

use crate::domain::text;
use crate::state::Route;

placeholder_screen!(Route::Workspace { .. }, |app| {
    app.nav.workspace().map(text::workspace_title).unwrap_or_default()
});
