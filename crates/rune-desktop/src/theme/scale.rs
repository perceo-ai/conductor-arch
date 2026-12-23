//! Mode-independent scales: spacing, radii, control sizes and motion.
//!
//! Electron's stylesheet had no spacing scale (137 uses of `8px`, 126 of
//! `6px`, 51 of `5px`, 30 of `7px`, ...). The Rune app uses this one; a screen
//! that needs a step that is missing adds it here, with a name.

/// Spacing, in points. Used for padding, gaps and margins.
pub mod space {
    /// A hairline gap between tightly packed glyphs.
    pub const HAIR: f32 = 2.0;
    pub const XS: f32 = 4.0;
    pub const SM: f32 = 6.0;
    pub const MD: f32 = 8.0;
    /// The sidebar's horizontal inset.
    pub const RAIL: f32 = 10.0;
    pub const LG: f32 = 12.0;
    pub const XL: f32 = 16.0;
    /// The inset of a full page's content.
    pub const PAGE: f32 = 22.0;
    pub const XXL: f32 = 32.0;
}

/// Corner radii, assigned by element size so curvature looks constant.
pub mod radius {
    /// Chips, inline code, tiny badges.
    pub const XS: f32 = 4.0;
    /// Buttons, inputs, list rows.
    pub const SM: f32 = 6.0;
    /// Cards, code blocks, panels.
    pub const MD: f32 = 8.0;
    /// Dialogs, popovers, the composer.
    pub const LG: f32 = 12.0;
    /// Fully rounded ends.
    pub const PILL: f32 = 999.0;
}

/// Fixed dimensions of controls and chrome.
pub mod size {
    /// A hairline border.
    pub const BORDER: f32 = 1.0;
    /// The keyboard focus ring.
    pub const FOCUS_RING: f32 = 2.0;
    /// Buttons, inputs and selects.
    pub const CONTROL: f32 = 30.0;
    /// An icon-only button.
    pub const ICON_BUTTON: f32 = 24.0;
    /// A glyph inside a row or button.
    pub const ICON: f32 = 14.0;
    /// A small status glyph.
    pub const ICON_SM: f32 = 12.0;
    /// The glyph in an empty state.
    pub const ICON_LARGE: f32 = 28.0;
    /// Where the macOS window buttons sit, from the window's top left.
    pub const TRAFFIC_LIGHTS: (f32, f32) = (16.0, 25.0);
    /// Gap between the window edge and the panels inside it.
    pub const FRAME_INSET: f32 = 8.0;
    /// The live-activity dot.
    pub const DOT: f32 = 6.0;
    /// A project avatar.
    pub const AVATAR: f32 = 16.0;
    /// The strip the window controls sit in.
    pub const TITLEBAR: f32 = 38.0;
    pub const SIDEBAR_DEFAULT: f32 = 280.0;
    pub const SIDEBAR_MIN: f32 = 220.0;
    pub const SIDEBAR_MAX: f32 = 420.0;
    /// The narrowest the main column may get.
    pub const CONTENT_MIN: f32 = 360.0;
    /// The widest the chat's column of rows grows.
    pub const CHAT_COLUMN: f32 = 820.0;
    /// The widest a line of chat prose runs: about 72 characters.
    pub const CHAT_MEASURE: f32 = 620.0;
    /// The measure of quieter running text, such as the agent's reasoning.
    pub const CHAT_MEASURE_QUIET: f32 = 540.0;
    /// The widest a sent message's bubble grows.
    pub const CHAT_BUBBLE: f32 = 560.0;
    /// A one-line event row in the chat, and the estimate for a row that
    /// has not been measured.
    pub const CHAT_EVENT_ROW: f32 = 26.0;
    /// The line down the side of the agent's reasoning.
    pub const QUOTE_RULE: f32 = 2.0;
    /// The column the chat's message rail sits in.
    pub const RAIL: f32 = 18.0;
    /// Centre-to-centre distance between two rail ticks: a tick plus enough
    /// air that ticks stay countable instead of merging into a scroll bar.
    pub const RAIL_PITCH: f32 = 6.0;
    /// A rail tick, `(length, thickness)`.
    pub const RAIL_TICK: (f32, f32) = (11.0, 2.0);
    /// The tick for the message being read.
    pub const RAIL_TICK_ACTIVE: (f32, f32) = (16.0, 3.0);
    /// One cell of the generation loader's dot grid, and the dot in it.
    pub const LOADER_CELL: f32 = 6.0;
    pub const LOADER_DOT: f32 = 3.5;
    /// The loader's grid, `(rows, columns)`.
    pub const LOADER_GRID: (usize, usize) = (4, 14);
    pub const WINDOW_DEFAULT: (f32, f32) = (1280.0, 820.0);
    pub const WINDOW_MIN: (f32, f32) = (900.0, 560.0);
}

/// Durations, in seconds, and the easing they pair with.
pub mod motion {
    /// A press or toggle acknowledging itself.
    pub const INSTANT: f32 = 0.08;
    /// Hover and focus changes.
    pub const FAST: f32 = 0.14;
    /// Panels, rows and menus arriving.
    pub const BASE: f32 = 0.22;
    /// Dialogs and page changes.
    pub const SLOW: f32 = 0.38;
    /// The delay between staggered list items.
    pub const STAGGER: f32 = 0.018;
    /// One cycle of a looping indicator.
    pub const LOOP: f32 = 1.8;
    pub const LOOP_FAST: f32 = 1.2;
    pub const LOOP_SLOW: f32 = 2.6;
    /// The generation loader's wave: `(fraction of the loop, opacity)`. One
    /// crest per loop, with a long quiet tail so the crest reads as moving.
    pub const LOADER_WAVE: &[(f32, f32)] = &[(0.0, 0.22), (0.18, 1.0), (0.5, 0.22), (1.0, 0.22)];
    /// A loader dot's opacity when motion is reduced.
    pub const LOADER_STILL: f32 = 0.55;
    /// How much of one loop is spread across the loader's grid. At `1.0`
    /// the first and last dots are in phase and the wave disappears.
    pub const LOADER_SPREAD: f32 = 0.62;
    /// Row-to-row phase offset, as a share of the column step. `0.0` gives
    /// vertical bars marching sideways; more tilts the crest.
    pub const LOADER_SKEW: f32 = 0.55;
    /// Overshoot for the spring used on things that arrive, `0.0` for none.
    pub const BOUNCE: f32 = 0.18;
}

/// How much room rows and controls take. Compact is the default.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "lowercase")]
pub enum Density {
    #[default]
    Compact,
    Cozy,
    Comfortable,
}

/// The measurements that change with [`Density`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DensityScale {
    /// The height of a sidebar or list row.
    pub row: f32,
    /// The height of a sidebar navigation button.
    pub nav_row: f32,
    /// The height of a section header.
    pub section_header: f32,
    /// Padding inside cards and detail rows.
    pub card_padding: f32,
    /// Padding around a page body.
    pub page_padding: (f32, f32),
}

impl Density {
    #[must_use]
    pub const fn scale(self) -> DensityScale {
        match self {
            Self::Compact => DensityScale {
                row: 26.0,
                nav_row: 26.0,
                section_header: 26.0,
                card_padding: 8.0,
                page_padding: (22.0, 18.0),
            },
            Self::Cozy => DensityScale {
                row: 30.0,
                nav_row: 30.0,
                section_header: 28.0,
                card_padding: 10.0,
                page_padding: (22.0, 22.0),
            },
            Self::Comfortable => DensityScale {
                row: 40.0,
                nav_row: 40.0,
                section_header: 32.0,
                card_padding: 14.0,
                page_padding: (32.0, 32.0),
            },
        }
    }
}
