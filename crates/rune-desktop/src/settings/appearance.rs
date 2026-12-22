//! The look a person chose, as typed values.
//!
//! Appearance is saved by Archductor's background service, in
//! `[customization.view]` and `[customization.view.colors]`, and shared with
//! the CLI. This is the one place those free strings become types; nothing
//! downstream compares a string.

use archductor_core::settings::ViewSettings;
use serde::{Deserialize, Serialize};

use crate::theme::typography::{BASE_SIZE, DEFAULT_MONO, DEFAULT_SANS, SIZE_RANGE};
use crate::theme::{
    Accent, AccentChoice, ColorOverrides, Density, ModePreference, Rgba, System, Theme, TypeScale,
    intern_family,
};

/// Lines a new terminal keeps, and the range Settings accepts.
pub const DEFAULT_SCROLLBACK: u32 = 5000;
pub const SCROLLBACK_RANGE: (u32, u32) = (100, 100_000);

/// One font setting: a family list a person typed, and a size in points.
/// `family` is `None` until they set one, so the default can change without
/// rewriting anyone's settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Font {
    pub family: Option<String>,
    pub size: u16,
}

impl Default for Font {
    fn default() -> Self {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let size = BASE_SIZE as u16;
        Self { family: None, size }
    }
}

impl Font {
    fn from_saved(family: Option<&str>, size: Option<u16>) -> Self {
        let (smallest, largest) = SIZE_RANGE;
        Self {
            family: family
                .map(str::trim)
                .filter(|list| !list.is_empty())
                .map(str::to_owned),
            size: size.map_or(Self::default().size, |size| size.clamp(smallest, largest)),
        }
    }

    /// The family list to hand Rune: the person's choice first, then the
    /// default, so a font that is not installed falls back to ours and not
    /// to whatever the system picks.
    fn families(&self, default: &str) -> String {
        match &self.family {
            Some(list) => format!("{list}, {default}"),
            None => default.to_owned(),
        }
    }
}

/// The three fonts Settings offers.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Fonts {
    pub ui: Font,
    pub code: Font,
    pub terminal: Font,
}

impl Fonts {
    /// The family lists for Rune's two font slots: interface, then code.
    #[must_use]
    pub fn slots(&self) -> (String, String) {
        (
            self.ui.families(DEFAULT_SANS),
            self.code.families(DEFAULT_MONO),
        )
    }

    /// The sizes, and the terminal's family when it has one of its own.
    #[must_use]
    pub fn type_scale(&self) -> TypeScale {
        TypeScale {
            ui_size: f32::from(self.ui.size),
            code_size: f32::from(self.code.size),
            terminal_size: f32::from(self.terminal.size),
            terminal_family: self
                .terminal
                .family
                .as_ref()
                .and_then(|_| intern_family(&self.terminal.families(DEFAULT_MONO))),
        }
    }
}

/// Everything about the look that is saved: mode, accent, density, the
/// colours a person set, fonts, and terminal options. The defaults are the
/// product's: follow the system, Champagne, compact, nothing overridden.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Appearance {
    pub mode: ModePreference,
    pub accent: AccentChoice,
    pub density: Density,
    pub colors: ColorOverrides,
    pub fonts: Fonts,
    /// Lines kept in each new terminal.
    pub terminal_scrollback: u32,
}

impl Default for Appearance {
    fn default() -> Self {
        Self {
            mode: ModePreference::default(),
            accent: AccentChoice::default(),
            density: Density::default(),
            colors: ColorOverrides::default(),
            fonts: Fonts::default(),
            terminal_scrollback: DEFAULT_SCROLLBACK,
        }
    }
}

impl Appearance {
    /// Parse the saved view settings. Anything unset or unreadable falls
    /// back to the default for that field alone.
    ///
    /// Pass the settings *source*, not the effective settings: core fills
    /// unset fields with values no surface draws (`docs/rune/CLEANUP.md`).
    #[must_use]
    pub fn from_view(view: &ViewSettings) -> Self {
        let (fewest, most) = SCROLLBACK_RANGE;
        Self {
            mode: view
                .theme
                .as_deref()
                .and_then(ModePreference::from_name)
                .unwrap_or_default(),
            accent: view
                .accent_color
                .as_deref()
                .and_then(accent)
                .unwrap_or_default(),
            density: view
                .density
                .as_deref()
                .and_then(Density::from_name)
                .unwrap_or_default(),
            colors: ColorOverrides::from_saved(&view.colors),
            fonts: Fonts {
                ui: Font::from_saved(view.ui_font.as_deref(), view.ui_font_size),
                code: Font::from_saved(view.code_font.as_deref(), view.code_font_size),
                terminal: Font::from_saved(view.terminal_font.as_deref(), view.terminal_font_size),
            },
            terminal_scrollback: view
                .terminal_scrollback
                .map_or(DEFAULT_SCROLLBACK, |lines| lines.clamp(fewest, most)),
        }
    }

    /// The tokens to draw with on this computer, right now.
    ///
    /// A set `colors.accent` wins over `accent_color` because colours are
    /// painted after the accent is resolved: the order is the rule.
    #[must_use]
    pub fn theme(&self, system: System) -> Theme {
        Theme::resolve(self.mode.resolve(system.dark), self.accent, self.density)
            .with_colors(&self.colors)
            .with_type_scale(self.fonts.type_scale())
            .with_reduced_motion(system.reduced_motion)
    }
}

/// `accent_color` holds a preset name or a hex colour. A name that is
/// neither (the retired blue, green, amber and rose) means the default.
fn accent(value: &str) -> Option<AccentChoice> {
    let value = value.trim();
    Accent::from_name(value)
        .map(AccentChoice::Preset)
        .or_else(|| Rgba::from_hex(value).map(AccentChoice::Custom))
}

#[cfg(test)]
mod live_tests;
#[cfg(test)]
mod tests;
