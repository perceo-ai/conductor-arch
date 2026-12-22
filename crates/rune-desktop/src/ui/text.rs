//! Text in a theme style and colour.

use rune::{El, text};

use crate::theme::{Rgba, TextStyle};

/// One line of text. Add `.wrap()` or `.truncate()` at the call site.
#[must_use]
pub fn label(content: &str, style: TextStyle, color: Rgba) -> El {
    let content = if style.uppercase {
        content.to_uppercase()
    } else {
        content.to_owned()
    };
    text(content).font(style.into()).color(color.into())
}
