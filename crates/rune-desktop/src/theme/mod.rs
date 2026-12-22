//! Design tokens. The one place a colour, size, radius, duration or font
//! value may be spelled. Everything else reads tokens from here.
//!
//! - Colours depend on the mode and accent: get a [`Theme`] with
//!   [`Theme::resolve`] and read `theme.surface.panel`, `theme.text.body`...
//! - Scales do not: use [`space`], [`radius`], [`size`], [`motion`] and the
//!   text styles in [`typography`] directly.
//!
//! See `docs/rune/ARCHITECTURE.md`, "Theme".

mod accent;
mod bridge;
mod color;
mod palette;
mod scale;
pub mod typography;

use serde::{Deserialize, Serialize};

pub use accent::{Accent, AccentTokens};
pub use bridge::{FAMILIES, FONTS};
pub use color::Rgba;
pub use palette::{
    Borders, CodeColors, DiffColors, DiffSide, Overlays, Palette, Shadow, ShadowLayer, Shadows,
    StatusColors, Surfaces, SyntaxColors, TerminalColors, TextColors, Tint, Tints,
};
pub use scale::{Density, DensityScale, motion, radius, size, space};
pub use typography::{Family, TextStyle, Weight};

/// Dark or light, after "follow the system" has been resolved.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum Mode {
    #[default]
    Dark,
    Light,
}

/// The saved appearance choice.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ModePreference {
    #[default]
    System,
    Dark,
    Light,
}

impl ModePreference {
    /// The mode to draw in, given what the OS reports.
    #[must_use]
    pub const fn resolve(self, system_dark: bool) -> Mode {
        match self {
            Self::Dark => Mode::Dark,
            Self::Light => Mode::Light,
            Self::System => {
                if system_dark {
                    Mode::Dark
                } else {
                    Mode::Light
                }
            }
        }
    }
}

/// The accent a user picked: a preset, or their own colour.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum AccentChoice {
    Preset(Accent),
    Custom(Rgba),
}

impl Default for AccentChoice {
    fn default() -> Self {
        Self::Preset(Accent::default())
    }
}

/// Every token a view needs, resolved for one mode, accent and density.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Theme {
    pub mode: Mode,
    pub accent: AccentTokens,
    pub density: DensityScale,
    pub surface: Surfaces,
    pub text: TextColors,
    pub border: Borders,
    pub overlay: Overlays,
    pub status: StatusColors,
    pub tint: Tints,
    pub diff: DiffColors,
    pub syntax: SyntaxColors,
    pub code: CodeColors,
    pub terminal: TerminalColors,
    pub shadow: Shadows,
}

impl Theme {
    #[must_use]
    pub const fn resolve(mode: Mode, accent: AccentChoice, density: Density) -> Self {
        let palette = match mode {
            Mode::Dark => palette::DARK,
            Mode::Light => palette::LIGHT,
        };
        let fill = match accent {
            AccentChoice::Preset(preset) => preset.fill(mode),
            AccentChoice::Custom(color) => color,
        };
        Self {
            mode,
            accent: AccentTokens::from_fill(fill, mode),
            density: density.scale(),
            surface: palette.surface,
            text: palette.text,
            border: palette.border,
            overlay: palette.overlay,
            status: palette.status,
            tint: palette.tint,
            diff: palette.diff,
            syntax: palette.syntax,
            code: palette.code,
            terminal: palette.terminal,
            shadow: palette.shadow,
        }
    }

    /// The default look: dark, Champagne, compact.
    #[must_use]
    pub const fn default_dark() -> Self {
        Self::resolve(
            Mode::Dark,
            AccentChoice::Preset(Accent::Champagne),
            Density::Compact,
        )
    }
}

impl Default for Theme {
    fn default() -> Self {
        Self::default_dark()
    }
}

#[cfg(test)]
mod tests {
    use super::{Accent, AccentChoice, Density, Mode, ModePreference, Theme};

    fn themes() -> impl Iterator<Item = Theme> {
        [Mode::Dark, Mode::Light].into_iter().flat_map(|mode| {
            Accent::ALL.into_iter().map(move |accent| {
                Theme::resolve(mode, AccentChoice::Preset(accent), Density::Compact)
            })
        })
    }

    #[test]
    fn body_and_label_text_meet_aa_on_every_surface() {
        for theme in themes() {
            let surfaces = [
                theme.surface.window,
                theme.surface.panel,
                theme.surface.content,
                theme.surface.raised,
                theme.surface.overlay,
            ];
            for surface in surfaces {
                for (name, text) in [
                    ("heading", theme.text.heading),
                    ("body", theme.text.body),
                    ("label", theme.text.label),
                ] {
                    let ratio = text.contrast(surface);
                    assert!(
                        ratio >= 4.5,
                        "{:?} {name} on {surface:?}: {ratio:.2}",
                        theme.mode
                    );
                }
            }
        }
    }

    #[test]
    fn status_colours_are_readable_on_the_panel_and_content() {
        for theme in themes() {
            for surface in [theme.surface.panel, theme.surface.content] {
                for status in [
                    theme.status.success,
                    theme.status.warning,
                    theme.status.error,
                ] {
                    let ratio = status.contrast(surface);
                    assert!(
                        ratio >= 4.5,
                        "{:?} {status:?} on {surface:?}: {ratio:.2}",
                        theme.mode
                    );
                }
            }
        }
    }

    #[test]
    fn terminal_text_and_its_chromatic_colours_are_readable() {
        for theme in themes() {
            let terminal = theme.terminal;
            let chromatic = terminal
                .ansi
                .iter()
                .enumerate()
                .filter(|(index, _)| matches!(index, 1..=6 | 9..=14))
                .map(|(_, colour)| *colour);
            for colour in chromatic.chain([terminal.foreground, terminal.cursor]) {
                let ratio = colour.contrast(terminal.background);
                assert!(ratio >= 4.5, "{:?} {colour:?}: {ratio:.2}", theme.mode);
            }
        }
    }

    #[test]
    fn system_preference_follows_the_os() {
        assert_eq!(ModePreference::System.resolve(true), Mode::Dark);
        assert_eq!(ModePreference::System.resolve(false), Mode::Light);
        assert_eq!(ModePreference::Light.resolve(true), Mode::Light);
    }

    #[test]
    fn the_default_is_dark_champagne() {
        let theme = Theme::default();
        assert_eq!(theme.mode, Mode::Dark);
        assert_eq!(theme.accent.fill, Accent::Champagne.fill(Mode::Dark));
    }
}
