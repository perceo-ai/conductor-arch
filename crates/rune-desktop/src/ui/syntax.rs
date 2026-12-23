//! Syntax colours for code, from the theme.

use rune_kit::syntax::{Syntax, SyntaxTheme};

use super::Ui;

/// The kit's syntax theme with our tokens over it: every code view and
/// editor colours its text with this, so a keyword is one colour everywhere.
#[must_use]
pub fn syntax_theme(ui: &Ui) -> SyntaxTheme {
    let colors = &ui.theme.syntax;
    SyntaxTheme::from_kit(&ui.kit)
        .with(Syntax::Keyword, colors.keyword.into())
        .with(Syntax::String, colors.string.into())
        .with(Syntax::Number, colors.number.into())
        .with(Syntax::Function, colors.function.into())
        .with(Syntax::Type, colors.type_name.into())
        .with(Syntax::Comment, colors.comment.into())
        .with(Syntax::Punctuation, colors.punctuation.into())
}
