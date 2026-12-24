//! Design tokens. The one place a colour, size, radius, duration or font
//! value may be spelled. Everything else reads tokens from here.
//!
//! - Colours depend on the mode, the accent and the colours a person set:
//!   get a [`Theme`] and read `theme.surface.panel`, `theme.text.body`...
//! - Motion depends on whether the system asks for less of it: read
//!   `theme.motion`.
//! - Spacing, radii and control sizes do not change: use [`space`],
//!   [`radius`] and [`size`] directly. Text styles are the constants in
//!   [`typography`]; they are scaled to the chosen font size when drawn.
//!
//! See `docs/rune/ARCHITECTURE.md`, "Theme".

mod accent;
mod bridge;
mod color;
mod derived;
pub mod motion;
mod overrides;
mod palette;
mod scale;
pub mod sheet;
pub mod typography;

use serde::{Deserialize, Serialize};

pub use accent::{Accent, AccentTokens};
pub use bridge::{FAMILIES, FONTS, intern_family};
pub use color::Rgba;
pub use derived::{GitStateColors, TerminalColors, TierColors, WorkspaceStatusColors};
pub use motion::{Easing, Motion};
pub use overrides::{ColorKey, ColorOverrides};
pub use palette::{
    AnsiColors, AnsiSet, Borders, CodeColors, DiffColors, DiffSide, GitStateHues, Overlays,
    Palette, Shadow, ShadowLayer, Shadows, StatusColors, Surfaces, SyntaxColors, TextColors,
    TierHues, Tint, Tints,
};
pub use scale::{Density, DensityScale, radius, sidebar, size, space, timing};
pub use typography::{Family, TextStyle, TypeScale, Weight};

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
    pub const ALL: [Self; 3] = [Self::System, Self::Dark, Self::Light];

    /// The value stored in settings.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Dark => "dark",
            Self::Light => "light",
        }
    }

    /// The preference a saved value names, case-insensitively.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        let name = name.trim();
        Self::ALL
            .into_iter()
            .find(|mode| mode.name().eq_ignore_ascii_case(name))
    }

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
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AccentChoice {
    Preset(Accent),
    Custom(Rgba),
}

impl Default for AccentChoice {
    fn default() -> Self {
        Self::Preset(Accent::default())
    }
}

impl AccentChoice {
    fn tokens(self, mode: Mode) -> AccentTokens {
        match self {
            Self::Preset(preset) => AccentTokens::from_fill(preset.fill(mode), mode),
            Self::Custom(color) => AccentTokens::custom(color, mode),
        }
    }
}

/// What the computer the app runs on asks for.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct System {
    pub dark: bool,
    pub reduced_motion: bool,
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
    pub git: GitStateColors,
    pub tier: TierColors,
    pub workspace: WorkspaceStatusColors,
    pub ansi: AnsiColors,
    pub terminal: TerminalColors,
    pub shadow: Shadows,
    pub motion: Motion,
    /// The chosen font sizes. Views do not read this: the styles in
    /// [`typography`] are scaled by it when they are drawn.
    pub type_scale: TypeScale,
    /// The hues the derived groups are cut from, kept so they can be derived
    /// again after a colour is set.
    hues: (GitStateHues, TierHues),
}

impl Theme {
    /// The built-in look for a mode, accent and density: no colours set,
    /// default font sizes, full motion.
    #[must_use]
    pub fn resolve(mode: Mode, accent: AccentChoice, density: Density) -> Self {
        let palette = match mode {
            Mode::Dark => palette::DARK,
            Mode::Light => palette::LIGHT,
        };
        let accent = accent.tokens(mode);
        let git = GitStateColors::derive(palette.git, palette.text, accent);
        Self {
            mode,
            accent,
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
            git,
            tier: TierColors::derive(palette.tier, palette.text),
            workspace: WorkspaceStatusColors::derive(palette.status, git, palette.text),
            ansi: palette.ansi,
            terminal: TerminalColors::derive(palette.surface, palette.text, accent),
            shadow: palette.shadow,
            motion: Motion::STANDARD,
            type_scale: TypeScale::DEFAULT,
            hues: (palette.git, palette.tier),
        }
    }

    /// The same theme with the colours a person set painted over it, and
    /// everything that follows those colours derived again.
    #[must_use]
    pub fn with_colors(mut self, colors: &ColorOverrides) -> Self {
        if colors.is_empty() {
            return self;
        }
        colors.apply(&mut self);
        let (git, tier) = self.hues;
        self.git = GitStateColors::derive(git, self.text, self.accent);
        self.tier = TierColors::derive(tier, self.text);
        self.workspace = WorkspaceStatusColors::derive(self.status, self.git, self.text);
        self.terminal = TerminalColors::derive(self.surface, self.text, self.accent);
        self
    }

    /// The same theme at the chosen font sizes. Rows grow with larger text.
    #[must_use]
    pub fn with_type_scale(mut self, scale: TypeScale) -> Self {
        self.type_scale = scale;
        self.density = self.density.for_text(scale.factor(Family::Sans));
        self
    }

    /// The same theme with motion as the system asks for it.
    #[must_use]
    pub const fn with_reduced_motion(mut self, reduced: bool) -> Self {
        self.motion = Motion::resolve(reduced);
        self
    }

    /// The default look: dark, Champagne, compact.
    #[must_use]
    pub fn default_dark() -> Self {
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
mod ios_export;
#[cfg(test)]
mod tests;
