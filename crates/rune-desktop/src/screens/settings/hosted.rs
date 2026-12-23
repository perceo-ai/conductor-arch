//! What a section shows until the package that owns it lands. Appearance
//! is WP-25, Machines is WP-26, Agents and Usage are WP-27: each replaces
//! its arm in `view::section` with its own view.

use rune::El;

use super::Section;
use crate::strings::settings as copy;
use crate::ui::{Ui, empty_state};

pub fn view(ui: &Ui, section: Section) -> El {
    empty_state(ui, section.icon(), copy::NOT_BUILT_TITLE, copy::NOT_BUILT_DETAIL)
        .key("settings-not-built")
}
