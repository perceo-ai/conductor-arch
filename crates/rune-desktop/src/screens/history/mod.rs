//! The history screen. Not built yet: see PARITY.md for its work package.

use crate::state::Route;
use crate::strings;

placeholder_screen!(Route::History, |_| strings::sidebar::HISTORY.to_owned());
