//! The achievements screen. Not built yet: see PARITY.md for its work package.

use crate::state::Route;
use crate::strings;

placeholder_screen!(Route::Achievements, |_| strings::sidebar::ACHIEVEMENTS.to_owned());
