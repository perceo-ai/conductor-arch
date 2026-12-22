//! The attention screen. Not built yet: see PARITY.md for its work package.

use crate::state::Route;
use crate::strings;

placeholder_screen!(Route::Attention, |_| strings::sidebar::ATTENTION.to_owned());
