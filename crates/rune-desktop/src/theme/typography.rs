//! The type scale. Electron used fourteen font sizes and eight weights; these
//! named styles are the ones the Rune app may use.

/// Which family a style is set in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Family {
    /// Interface text.
    Sans,
    /// Branches, paths, code and terminal output.
    Mono,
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

/// One named text style.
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
            Family::Mono => 0.6,
        };
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let characters = (width / (self.size * advance)).floor() as usize;
        characters.max(1)
    }
}

/// The families the app ships and sets all text in. The files are in
/// `packaging/assets/fonts`, shared with the Electron app.
pub const SANS_FAMILY: &str = "Mona Sans";
pub const MONO_FAMILY: &str = "Commit Mono";

/// A page title.
pub const DISPLAY: TextStyle = sans(22.0, Weight::Semibold);
/// A dialog or section title.
pub const TITLE: TextStyle = sans(16.0, Weight::Semibold);
/// A card or panel heading.
pub const HEADING: TextStyle = sans(14.0, Weight::Semibold);
/// Body copy and control labels.
pub const BODY: TextStyle = sans(13.0, Weight::Regular);
/// Body copy with emphasis: a selected row, a primary button.
pub const BODY_STRONG: TextStyle = sans(13.0, Weight::Medium);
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
/// The smallest legible text: keyboard hints.
pub const MICRO: TextStyle = sans(10.0, Weight::Medium);
/// Code blocks, diffs and the editor.
pub const CODE: TextStyle = mono(12.5);
/// Inline mono: branch names, paths, diff counts.
pub const CODE_SMALL: TextStyle = mono(11.0);
