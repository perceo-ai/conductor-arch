//! Text in a theme style and colour.

use rune::text::MiddleTruncateOptions;
use rune::{El, text};

use crate::theme::{Rgba, TextStyle};

/// One line of text. Use [`line`] or [`path`] when it may not fit, or add
/// `.wrap()` at the call site.
#[must_use]
pub fn label(content: &str, style: TextStyle, color: Rgba) -> El {
    let content = if style.uppercase {
        content.to_uppercase()
    } else {
        content.to_owned()
    };
    text(content).font(style.into()).color(color.into())
}

/// One line that ends in "…" when it does not fit. Pointing at it then shows
/// all of it.
#[must_use]
pub fn line(content: &str, style: TextStyle, color: Rgba) -> El {
    label(content, style, color)
        .truncate()
        .help_when_truncated(content)
}

/// A path on one line. What does not fit goes from the middle: the name at
/// the end says the most. Pointing at it then shows all of it.
#[must_use]
pub fn path(content: &str, style: TextStyle, color: Rgba) -> El {
    label(content, style, color)
        .truncate_middle_options(path_cut())
        .help_when_truncated(content)
}

/// How a path is cut: whole folders go first, the file name last.
#[must_use]
pub fn path_cut() -> MiddleTruncateOptions {
    MiddleTruncateOptions::new().path()
}
