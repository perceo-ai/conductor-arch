//! The settings screen. Not built yet: see PARITY.md for its work package.

use crate::state::Route;
use crate::strings;

placeholder_screen!(Route::Settings, |_| strings::sidebar::SETTINGS.to_owned());
