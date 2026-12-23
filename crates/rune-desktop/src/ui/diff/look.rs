//! The diff view's colours, from the theme.

use rune_kit::diff::DiffLook;
use rune_kit::syntax::{Syntax, SyntaxTheme};

use crate::ui::Ui;

pub(super) fn look(ui: &Ui) -> DiffLook {
    let theme = &ui.theme;
    let (added, removed) = (theme.diff.added, theme.diff.removed);
    DiffLook::from_kit(&ui.kit)
        .bg(theme.surface.content.into())
        .text(theme.code.foreground.into())
        .muted(theme.text.label.into())
        .faint(theme.code.gutter.into())
        .border(theme.border.hairline.into())
        .header(theme.diff.header_background.into())
        .hover(theme.overlay.hover.into())
        .added(
            added.background.into(),
            added.background.into(),
            added.word.into(),
        )
        .added_bar(added.accent.into())
        .added_number(added.foreground.into())
        .added_count(added.accent.into())
        .removed(
            removed.background.into(),
            removed.background.into(),
            removed.word.into(),
        )
        .removed_bar(removed.accent.into())
        .removed_number(removed.foreground.into())
        .removed_count(removed.accent.into())
        .gap(theme.diff.hunk_background.into())
        .selected(theme.accent.wash.into(), theme.accent.wash.into())
        .selection(theme.accent.wash.into())
        .accent(theme.accent.fill.into(), theme.accent.on_fill.into())
}

pub(super) fn syntax(ui: &Ui) -> SyntaxTheme {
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
