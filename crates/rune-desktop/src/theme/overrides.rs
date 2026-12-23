//! The colours a person may set themselves, and where each one lands.
//!
//! Settings stores them as `[customization.view.colors]`. A colour that is
//! set is used as written in dark and in light: only the built-in palette
//! adapts to the mode.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::Theme;
use super::accent::AccentTokens;
use super::color::Rgba;
use super::palette::Tint;

/// The sixteen editable colours, in the order Settings lists them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ColorKey {
    Background,
    Surface,
    SurfaceRaised,
    SurfaceMuted,
    Hover,
    HoverSoft,
    Border,
    BorderStrong,
    Text,
    TextStrong,
    TextMuted,
    Accent,
    AccentFg,
    Success,
    Warning,
    Danger,
}

impl ColorKey {
    pub const ALL: [Self; 16] = [
        Self::Background,
        Self::Surface,
        Self::SurfaceRaised,
        Self::SurfaceMuted,
        Self::Hover,
        Self::HoverSoft,
        Self::Border,
        Self::BorderStrong,
        Self::Text,
        Self::TextStrong,
        Self::TextMuted,
        Self::Accent,
        Self::AccentFg,
        Self::Success,
        Self::Warning,
        Self::Danger,
    ];

    /// The key in `[customization.view.colors]`.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Background => "background",
            Self::Surface => "surface",
            Self::SurfaceRaised => "surface_raised",
            Self::SurfaceMuted => "surface_muted",
            Self::Hover => "hover",
            Self::HoverSoft => "hover_soft",
            Self::Border => "border",
            Self::BorderStrong => "border_strong",
            Self::Text => "text",
            Self::TextStrong => "text_strong",
            Self::TextMuted => "text_muted",
            Self::Accent => "accent",
            Self::AccentFg => "accent_fg",
            Self::Success => "success",
            Self::Warning => "warning",
            Self::Danger => "danger",
        }
    }

    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|key| key.name() == name.trim())
    }

    /// What this key shows when nothing is set: the token it replaces.
    #[must_use]
    pub const fn current(self, theme: &Theme) -> Rgba {
        match self {
            Self::Background => theme.surface.window,
            Self::Surface => theme.surface.panel,
            Self::SurfaceRaised => theme.surface.raised,
            Self::SurfaceMuted => theme.surface.muted,
            Self::Hover => theme.overlay.hover,
            Self::HoverSoft => theme.overlay.hover_soft,
            Self::Border => theme.border.hairline,
            Self::BorderStrong => theme.border.strong,
            Self::Text => theme.text.body,
            Self::TextStrong => theme.text.heading,
            Self::TextMuted => theme.text.label,
            Self::Accent => theme.accent.fill,
            Self::AccentFg => theme.accent.on_fill,
            Self::Success => theme.status.success,
            Self::Warning => theme.status.warning,
            Self::Danger => theme.status.error,
        }
    }
}

/// The colours a person set. Unset keys keep the palette's value.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ColorOverrides(BTreeMap<ColorKey, Rgba>);

impl ColorOverrides {
    #[must_use]
    pub fn get(&self, key: ColorKey) -> Option<Rgba> {
        self.0.get(&key).copied()
    }

    pub fn set(&mut self, key: ColorKey, color: Rgba) {
        self.0.insert(key, color);
    }

    pub fn clear(&mut self, key: ColorKey) {
        self.0.remove(&key);
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Read the saved table. Unknown keys and values that are not hex
    /// colours are skipped, each on its own: one typo must not cost a person
    /// the rest of their palette.
    #[must_use]
    pub fn from_saved<'a>(saved: impl IntoIterator<Item = (&'a String, &'a String)>) -> Self {
        Self(
            saved
                .into_iter()
                .filter_map(|(key, value)| {
                    Some((ColorKey::from_name(key)?, Rgba::from_hex(value.trim())?))
                })
                .collect(),
        )
    }

    /// Paint the set colours onto `theme`. The accent keys go first, because
    /// a set accent re-derives its wash, ring and text, and a set accent text
    /// must then win over the derived one.
    pub(super) fn apply(&self, theme: &mut Theme) {
        if let Some(fill) = self.get(ColorKey::Accent) {
            theme.accent = AccentTokens::custom(fill, theme.mode);
        }
        for (&key, &color) in &self.0 {
            match key {
                ColorKey::Background => theme.surface.window = color,
                ColorKey::Surface => theme.surface.panel = color,
                ColorKey::SurfaceRaised => theme.surface.raised = color,
                ColorKey::SurfaceMuted => theme.surface.muted = color,
                ColorKey::Hover => theme.overlay.hover = color,
                ColorKey::HoverSoft => theme.overlay.hover_soft = color,
                ColorKey::Border => theme.border.hairline = color,
                ColorKey::BorderStrong => theme.border.strong = color,
                ColorKey::Text => theme.text.body = color,
                ColorKey::TextStrong => theme.text.heading = color,
                ColorKey::TextMuted => theme.text.label = color,
                ColorKey::Accent => {}
                ColorKey::AccentFg => theme.accent.on_fill = color,
                // A status colour is one colour per meaning, so the chip
                // and the diff marker that mean the same thing follow it.
                ColorKey::Success => {
                    theme.status.success = color;
                    theme.tint.positive = Tint::of(color);
                    theme.diff.added.accent = color;
                }
                ColorKey::Warning => {
                    theme.status.warning = color;
                    theme.tint.warning = Tint::of(color);
                }
                ColorKey::Danger => {
                    theme.status.error = color;
                    theme.tint.negative = Tint::of(color);
                    theme.diff.removed.accent = color;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::{ColorKey, ColorOverrides};
    use crate::theme::{Accent, AccentChoice, Density, Mode, Rgba, Theme};

    fn saved(pairs: &[(&str, &str)]) -> ColorOverrides {
        let table: BTreeMap<String, String> = pairs
            .iter()
            .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
            .collect();
        ColorOverrides::from_saved(&table)
    }

    fn base(mode: Mode) -> Theme {
        Theme::resolve(
            mode,
            AccentChoice::Preset(Accent::Champagne),
            Density::Compact,
        )
    }

    #[test]
    fn names_round_trip_and_are_the_settings_keys() {
        for key in ColorKey::ALL {
            assert_eq!(ColorKey::from_name(key.name()), Some(key));
        }
        assert_eq!(
            ColorKey::from_name("surface_raised"),
            Some(ColorKey::SurfaceRaised)
        );
        assert_eq!(ColorKey::from_name("panel"), None);
    }

    #[test]
    fn bad_entries_are_skipped_one_at_a_time() {
        let overrides = saved(&[
            ("background", "#101418"),
            ("text", "rgba(255,255,255,.5)"),
            ("sidebar", "#ffffff"),
            ("danger", " #F00 "),
        ]);
        assert_eq!(
            overrides.get(ColorKey::Background),
            Some(Rgba::rgb(16, 20, 24))
        );
        assert_eq!(overrides.get(ColorKey::Text), None);
        assert_eq!(overrides.get(ColorKey::Danger), Some(Rgba::rgb(255, 0, 0)));
    }

    #[test]
    fn every_key_changes_the_token_it_names_and_nothing_is_set_by_default() {
        let probe = Rgba::rgb(1, 2, 3);
        for key in ColorKey::ALL {
            let mut overrides = ColorOverrides::default();
            assert!(overrides.is_empty());
            overrides.set(key, probe);
            let theme = base(Mode::Dark).with_colors(&overrides);
            assert_eq!(key.current(&theme), probe, "{key:?}");
            overrides.clear(key);
            assert_eq!(base(Mode::Dark).with_colors(&overrides), base(Mode::Dark));
        }
    }

    #[test]
    fn a_set_colour_is_the_same_in_dark_and_light() {
        let overrides = saved(&[("surface", "#223344")]);
        for mode in [Mode::Dark, Mode::Light] {
            let theme = base(mode).with_colors(&overrides);
            assert_eq!(theme.surface.panel, Rgba::rgb(0x22, 0x33, 0x44));
        }
    }

    #[test]
    fn a_set_accent_rederives_and_a_set_accent_text_still_wins() {
        let overrides = saved(&[("accent", "#102040"), ("accent_fg", "#fefefe")]);
        let theme = base(Mode::Dark).with_colors(&overrides);
        assert_eq!(theme.accent.fill, Rgba::rgb(0x10, 0x20, 0x40));
        assert_eq!(theme.accent.wash, theme.accent.fill.with_alpha(0.14));
        assert_eq!(theme.accent.on_fill, Rgba::rgb(254, 254, 254));
        assert_eq!(theme.git.local, theme.accent.fill, "derived tokens follow");
    }

    #[test]
    fn a_status_colour_carries_to_its_chip_and_diff_marker() {
        let theme = base(Mode::Light).with_colors(&saved(&[("danger", "#aa0000")]));
        let red = Rgba::rgb(170, 0, 0);
        assert_eq!(theme.status.error, red);
        assert_eq!(theme.tint.negative.foreground, red);
        assert_eq!(theme.diff.removed.accent, red);
    }
}
