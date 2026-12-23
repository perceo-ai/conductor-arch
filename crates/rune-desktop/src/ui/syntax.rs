//! Syntax colours for code, from the theme.

use rune_kit::syntax::{Syntax, SyntaxTheme};

use super::Ui;
use crate::theme::Theme;

/// The kit's syntax theme with our tokens over it: every code view and
/// editor colours its text with this, so a keyword is one colour everywhere.
#[must_use]
pub fn syntax_theme(ui: &Ui) -> SyntaxTheme {
    syntax_theme_in(&ui.theme, &ui.kit)
}

/// [`syntax_theme`] for a view that holds a theme and a kit and no [`Ui`]:
/// a row built by a virtual list.
#[must_use]
pub fn syntax_theme_in(theme: &Theme, kit: &rune_kit::Kit) -> SyntaxTheme {
    let colors = &theme.syntax;
    SyntaxTheme::from_kit(kit)
        .with(Syntax::Keyword, colors.keyword.into())
        .with(Syntax::String, colors.string.into())
        .with(Syntax::Number, colors.number.into())
        .with(Syntax::Function, colors.function.into())
        .with(Syntax::Type, colors.type_name.into())
        .with(Syntax::Comment, colors.comment.into())
        .with(Syntax::Punctuation, colors.punctuation.into())
}
