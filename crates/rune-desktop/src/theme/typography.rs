//! The type scale: named styles, all derived from one base size.
//!
//! Electron wrote `font-size` as a pixel literal about 420 times, so its
//! "UI font size" setting moved only the rules that happened to read the
//! variable. Here a style is written once, at the default base, and every
//! style is scaled together when it becomes a Rune style (see
//! `bridge.rs`). There is no way to draw text that ignores the setting.

use std::cell::Cell;

/// Which family a style is set in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Family {
    /// Interface text.
    Sans,
    /// Branches, paths, code and diffs.
    Mono,
    /// Terminal output, which has a font and size setting of its own.
    Terminal,
}

/// Font weights in use. Electron's 550/560/650/750 round to the nearest of these.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Weight {
    Regular,
    Medium,
    Semibold,
    Bold,
}

impl Weight {
    /// The CSS-style numeric weight.
    #[must_use]
    pub const fn value(self) -> u16 {
        match self {
            Self::Regular => 400,
            Self::Medium => 500,
            Self::Semibold => 600,
            Self::Bold => 700,
        }
    }
}

/// One named text style, written at the default base size.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TextStyle {
    pub family: Family,
    /// Font size in points.
    pub size: f32,
    pub weight: Weight,
    /// Line height as a multiple of the size.
    pub line_height: f32,
    /// Extra letter spacing in points.
    pub tracking: f32,
    /// Whether the text is set in capitals (section headers).
    pub uppercase: bool,
}

impl TextStyle {
    /// This style at the sizes a person chose. Line height is a ratio, so it
    /// follows; tracking is in points, so it is scaled too.
    #[must_use]
    pub fn scaled(self, scale: TypeScale) -> Self {
        let factor = scale.factor(self.family);
        Self {
            size: self.size * factor,
            tracking: self.tracking * factor,
            ..self
        }
    }
}

const fn sans(size: f32, weight: Weight) -> TextStyle {
    TextStyle {
        family: Family::Sans,
        size,
        weight,
        line_height: 1.35,
        tracking: 0.0,
        uppercase: false,
    }
}

const fn mono(size: f32) -> TextStyle {
    TextStyle {
        family: Family::Mono,
        size,
        weight: Weight::Regular,
        line_height: 1.5,
        tracking: 0.0,
        uppercase: false,
    }
}

impl TextStyle {
    /// The height of one line, in points.
    #[must_use]
    pub const fn line(self) -> f32 {
        self.size * self.line_height
    }

    /// Roughly how many characters fit on a line `width` points wide. For
    /// estimating the height of text that has not been laid out yet; never
    /// for layout itself.
    #[must_use]
    pub fn characters_in(self, width: f32) -> usize {
        // An average glyph is about half an em wide in a text face, and
        // exactly six tenths in the mono face.
        let advance = match self.family {
            Family::Sans => 0.5,
            Family::Mono | Family::Terminal => 0.6,
        };
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let characters = (width / (self.size * advance)).floor() as usize;
        characters.max(1)
    }
}

/// The size body text, code and terminal output are written at. A person's
/// font size settings are multiples of this.
pub const BASE_SIZE: f32 = 13.0;
/// The range Settings accepts for a font size, in points.
pub const SIZE_RANGE: (u16, u16) = (9, 32);

/// The fonts the app ships, by family name. The files are in
/// `packaging/assets/fonts`.
pub const BUNDLED_SANS: &str = "Mona Sans";
pub const BUNDLED_MONO: &str = "Commit Mono";

/// The default families, as CSS lists: this computer's own interface and
/// fixed-width fonts, then the bundled faces for a machine that has neither
/// (a bare CI runner). To ship the bundled faces as the default instead,
/// swap the order here; nothing else changes.
pub const DEFAULT_SANS: &str = "system-ui, Mona Sans";
pub const DEFAULT_MONO: &str = "ui-monospace, Commit Mono";

/// A page title.
pub const DISPLAY: TextStyle = sans(22.0, Weight::Semibold);
/// A dialog or section title.
pub const TITLE: TextStyle = sans(16.0, Weight::Semibold);
/// A card or panel heading.
pub const HEADING: TextStyle = sans(14.0, Weight::Semibold);
/// Body copy and control labels.
pub const BODY: TextStyle = sans(BASE_SIZE, Weight::Regular);
/// Body copy with emphasis: a selected row, a primary button.
pub const BODY_STRONG: TextStyle = sans(BASE_SIZE, Weight::Medium);
/// Secondary text beside body copy.
pub const SMALL: TextStyle = sans(12.0, Weight::Regular);
pub const SMALL_STRONG: TextStyle = sans(12.0, Weight::Medium);
/// Counts, badges and timestamps.
pub const CAPTION: TextStyle = sans(11.0, Weight::Regular);
pub const CAPTION_STRONG: TextStyle = sans(11.0, Weight::Semibold);
/// The capitals over a sidebar section.
pub const OVERLINE: TextStyle = TextStyle {
    tracking: 0.6,
    uppercase: true,
    ..sans(11.0, Weight::Semibold)
};
/// The sidebar's list, largest first: a section heading ("Workspaces"),
/// a repository's heading under it, and a row, which is set in the kit's
/// body style ([`BODY`]'s size, regular weight).
pub const SIDEBAR_SECTION: TextStyle = sans(BASE_SIZE, Weight::Semibold);
pub const SIDEBAR_REPOSITORY: TextStyle = sans(11.0, Weight::Semibold);
/// The smallest legible text: keyboard hints.
pub const MICRO: TextStyle = sans(10.0, Weight::Medium);
/// Code blocks, diffs and the editor.
pub const CODE: TextStyle = mono(BASE_SIZE);
/// Inline mono: branch names, paths, diff counts.
pub const CODE_SMALL: TextStyle = mono(11.0);
/// Terminal output.
pub const TERMINAL: TextStyle = TextStyle {
    family: Family::Terminal,
    line_height: 1.25,
    ..mono(BASE_SIZE)
};

/// Every named style, for the token sheet and the tests.
pub const ALL: [(&str, TextStyle); 16] = [
    ("DISPLAY", DISPLAY),
    ("TITLE", TITLE),
    ("HEADING", HEADING),
    ("BODY", BODY),
    ("BODY_STRONG", BODY_STRONG),
    ("SMALL", SMALL),
    ("SMALL_STRONG", SMALL_STRONG),
    ("CAPTION", CAPTION),
    ("CAPTION_STRONG", CAPTION_STRONG),
    ("OVERLINE", OVERLINE),
    ("SIDEBAR_SECTION", SIDEBAR_SECTION),
    ("SIDEBAR_REPOSITORY", SIDEBAR_REPOSITORY),
    ("MICRO", MICRO),
    ("CODE", CODE),
    ("CODE_SMALL", CODE_SMALL),
    ("TERMINAL", TERMINAL),
];

/// The font sizes a person chose, and the terminal's own family.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TypeScale {
    /// The size of body text, in points.
    pub ui_size: f32,
    /// The size of code, in points.
    pub code_size: f32,
    /// The size of terminal output, in points.
    pub terminal_size: f32,
    /// The terminal's family list when it differs from the code font.
    pub terminal_family: Option<&'static str>,
}

impl TypeScale {
    pub const DEFAULT: Self = Self {
        ui_size: BASE_SIZE,
        code_size: BASE_SIZE,
        terminal_size: BASE_SIZE,
        terminal_family: None,
    };

    /// How much larger than written a style in `family` is drawn.
    #[must_use]
    pub fn factor(self, family: Family) -> f32 {
        let size = match family {
            Family::Sans => self.ui_size,
            Family::Mono => self.code_size,
            Family::Terminal => self.terminal_size,
        };
        let (smallest, largest) = SIZE_RANGE;
        size.clamp(f32::from(smallest), f32::from(largest)) / BASE_SIZE
    }
}

impl Default for TypeScale {
    fn default() -> Self {
        Self::DEFAULT
    }
}

thread_local! {
    /// The scale text is being drawn at on this thread. The app has one UI
    /// thread; each test has its own, so tests cannot see each other's.
    static ACTIVE: Cell<TypeScale> = const { Cell::new(TypeScale::DEFAULT) };
}

/// Draw text at `scale` from now on. `Ui::new` calls this once per frame,
/// with the theme it was given, before any view runs.
pub fn activate(scale: TypeScale) {
    ACTIVE.with(|active| active.set(scale));
}

/// The scale text is being drawn at.
#[must_use]
pub fn active() -> TypeScale {
    ACTIVE.with(Cell::get)
}

#[cfg(test)]
mod tests {
    use super::{ALL, BASE_SIZE, BODY, CODE, Family, TERMINAL, TypeScale, activate, active};

    #[test]
    fn every_style_follows_its_own_size_setting_and_no_other() {
        let scale = TypeScale {
            ui_size: 26.0,
            code_size: 19.5,
            terminal_size: 9.0,
            terminal_family: None,
        };
        for (name, style) in ALL {
            let drawn = style.scaled(scale);
            let factor = match style.family {
                Family::Sans => 2.0,
                Family::Mono => 1.5,
                Family::Terminal => 9.0 / BASE_SIZE,
            };
            assert!((drawn.size - style.size * factor).abs() < 1e-4, "{name}");
            assert!(
                (drawn.line_height - style.line_height).abs() < 1e-6,
                "{name}"
            );
        }
    }

    #[test]
    fn the_defaults_draw_every_style_as_written() {
        for (name, style) in ALL {
            assert_eq!(style.scaled(TypeScale::DEFAULT), style, "{name}");
        }
        assert!((BODY.size - CODE.size).abs() < f32::EPSILON);
        assert!((TERMINAL.size - BASE_SIZE).abs() < f32::EPSILON);
    }

    #[test]
    fn sizes_outside_the_accepted_range_are_clamped() {
        let scale = TypeScale {
            ui_size: 400.0,
            code_size: 1.0,
            ..TypeScale::DEFAULT
        };
        assert!((scale.factor(Family::Sans) - 32.0 / BASE_SIZE).abs() < 1e-6);
        assert!((scale.factor(Family::Mono) - 9.0 / BASE_SIZE).abs() < 1e-6);
    }

    #[test]
    fn the_active_scale_is_what_was_last_activated() {
        let scale = TypeScale {
            ui_size: 15.0,
            ..TypeScale::DEFAULT
        };
        activate(scale);
        assert_eq!(active(), scale);
        activate(TypeScale::DEFAULT);
        assert_eq!(active(), TypeScale::DEFAULT);
    }
}
