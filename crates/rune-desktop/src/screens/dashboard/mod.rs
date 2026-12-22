//! The dashboard screen. Not built yet: see PARITY.md for its work package.

use crate::state::Route;
use crate::strings;

placeholder_screen!(Route::Dashboard, |_| strings::sidebar::DASHBOARD.to_owned());
