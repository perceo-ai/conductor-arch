//! Accent palettes. One accent is active at a time; each restates itself for
//! light mode, because the dark values measure 1.3-2.4:1 on white.

use serde::{Deserialize, Serialize};

use super::Mode;
use super::color::Rgba;

/// The accent presets Settings offers, in swatch order. Champagne is the default.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Accent {
    #[default]
    Champagne,
    Ivory,
    Sage,
    Steel,
    Mauve,
}

impl Accent {
    pub const ALL: [Self; 5] = [
        Self::Champagne,
        Self::Ivory,
        Self::Sage,
        Self::Steel,
        Self::Mauve,
    ];

    /// The preset a saved `accent_color` names, case-insensitively.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        let name = name.trim();
        Self::ALL
            .into_iter()
            .find(|accent| accent.name().eq_ignore_ascii_case(name))
    }

    /// The value stored in settings.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Champagne => "champagne",
            Self::Ivory => "ivory",
            Self::Sage => "sage",
            Self::Steel => "steel",
            Self::Mauve => "mauve",
        }
    }

    /// The accent fill for a mode.
    #[must_use]
    pub const fn fill(self, mode: Mode) -> Rgba {
        match (self, mode) {
            (Self::Champagne, Mode::Dark) => Rgba::rgb(205, 184, 143),
            (Self::Ivory, Mode::Dark) => Rgba::rgb(232, 228, 218),
            (Self::Sage, Mode::Dark) => Rgba::rgb(163, 187, 168),
            (Self::Steel, Mode::Dark) => Rgba::rgb(151, 169, 198),
            (Self::Mauve, Mode::Dark) => Rgba::rgb(187, 163, 198),
            (Self::Champagne, Mode::Light) => Rgba::rgb(125, 102, 56),
            (Self::Ivory, Mode::Light) => Rgba::rgb(116, 103, 72),
            (Self::Sage, Mode::Light) => Rgba::rgb(82, 112, 88),
            (Self::Steel, Mode::Light) => Rgba::rgb(80, 106, 146),
            (Self::Mauve, Mode::Light) => Rgba::rgb(128, 90, 145),
        }
    }
}

/// What sits on the accent fill: one near-black serves every dark accent, and
/// white serves the darkened light ones.
const ON_ACCENT_DARK: Rgba = Rgba::rgb(11, 16, 32);
const ON_ACCENT_LIGHT: Rgba = Rgba::rgb(255, 255, 255);

/// The accent and everything derived from it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AccentTokens {
    /// Filled buttons, the selection marker, focus.
    pub fill: Rgba,
    /// Text and icons on `fill`.
    pub on_fill: Rgba,
    /// A tinted background behind accent-coloured content.
    pub wash: Rgba,
    /// Text and icons on `wash`. In light mode the fill itself is too pale
    /// against its own tint, so this is a deeper shade of it.
    pub on_wash: Rgba,
    /// A quieter wash, for hover.
    pub wash_soft: Rgba,
    /// The keyboard focus ring.
    pub ring: Rgba,
    /// A border around a washed surface.
    pub edge: Rgba,
}

impl AccentTokens {
    /// Derive the tokens from a fill and the mode it will sit in.
    #[must_use]
    pub const fn from_fill(fill: Rgba, mode: Mode) -> Self {
        Self {
            fill,
            on_fill: match mode {
                Mode::Dark => ON_ACCENT_DARK,
                Mode::Light => ON_ACCENT_LIGHT,
            },
            wash: fill.with_alpha(0.14),
            on_wash: match mode {
                Mode::Dark => fill,
                Mode::Light => fill.mix(ON_ACCENT_DARK, 0.3),
            },
            wash_soft: fill.with_alpha(0.08),
            ring: fill.with_alpha(0.32),
            edge: fill.with_alpha(0.42),
        }
    }

    /// Derive the tokens from a colour the person chose. It is used as
    /// written in both modes, so the text on it is picked by contrast, not
    /// by mode: a dark custom accent in dark mode still gets light text.
    #[must_use]
    pub fn custom(fill: Rgba, mode: Mode) -> Self {
        Self {
            on_fill: fill.readable(ON_ACCENT_DARK, ON_ACCENT_LIGHT),
            ..Self::from_fill(fill, mode)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Accent, AccentTokens};
    use crate::theme::Mode;

    #[test]
    fn every_accent_carries_its_text_at_aa_contrast_in_both_modes() {
        for accent in Accent::ALL {
            for mode in [Mode::Dark, Mode::Light] {
                let tokens = AccentTokens::from_fill(accent.fill(mode), mode);
                let ratio = tokens.fill.contrast(tokens.on_fill);
                assert!(ratio >= 4.5, "{accent:?} {mode:?}: {ratio:.2}:1");
            }
        }
    }

    #[test]
    fn a_custom_accent_gets_whichever_text_reads_on_it() {
        use crate::theme::Rgba;
        for fill in [
            Rgba::rgb(16, 32, 64),
            Rgba::rgb(240, 230, 140),
            Rgba::rgb(200, 30, 30),
            Rgba::rgb(40, 160, 90),
        ] {
            let tokens = AccentTokens::custom(fill, Mode::Dark);
            let ratio = tokens.fill.contrast(tokens.on_fill);
            assert!(ratio >= 4.5, "{fill:?}: {ratio:.2}:1");
        }
    }

    #[test]
    fn names_round_trip_and_ignore_case() {
        for accent in Accent::ALL {
            assert_eq!(Accent::from_name(accent.name()), Some(accent));
        }
        assert_eq!(Accent::from_name(" Champagne "), Some(Accent::Champagne));
        assert_eq!(Accent::from_name("blue"), None);
    }
}
