//! An Archductor: a manager chat that watches workspaces and chats. Not
//! built yet: see PARITY.md for its work package.

use crate::state::Route;
use crate::strings;

placeholder_screen!(Route::Archductor { .. }, |app| {
    let Route::Archductor { id } = app.nav.current() else {
        return String::new();
    };
    app.inventory.archductor(*id).map_or_else(
        || strings::sidebar::ARCHDUCTORS.to_owned(),
        |archductor| archductor.name.clone(),
    )
});
