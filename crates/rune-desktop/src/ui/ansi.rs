//! Terminal colours for ANSI output drawn outside a terminal.

use rune::Color;
use rune_kit::AnsiPalette;

use crate::theme::Theme;

/// How strongly SGR 2 (faint) text is drawn.
const FAINT: f32 = 0.6;

/// The theme's sixteen terminal colours as the kit's palette, so command
/// output in a chat card matches the terminal panel in every theme.
#[must_use]
pub fn palette(theme: &Theme) -> AnsiPalette {
    let mut colors = [Color::from(theme.terminal.foreground); 16];
    let named = theme
        .ansi
        .normal
        .in_order()
        .into_iter()
        .chain(theme.ansi.bright.in_order());
    for (slot, color) in colors.iter_mut().zip(named) {
        *slot = color.into();
    }
    AnsiPalette {
        colors,
        default_fg: theme.terminal.foreground.into(),
        default_bg: theme.terminal.background.into(),
        dim_alpha: FAINT,
    }
}
