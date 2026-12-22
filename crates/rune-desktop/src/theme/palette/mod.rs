//! The colour tokens, by role, for dark and light.
//!
//! Ported from the *computed* values of `desktop/src/styles` (the Electron
//! stylesheet resolves through several override passes, so the source files
//! alone give the wrong answer). The Electron names for the same value
//! (`--lc-surface`, `--ui-panel`, `--el-1`, `--surface-panel`) collapse into
//! one token here.
//!
//! The types are here; the values are in [`dark`] and [`light`].

mod dark;
mod light;

use super::color::Rgba;

pub(super) use dark::DARK;
pub(super) use light::LIGHT;

/// Background surfaces, furthest from the viewer first. The main content is
/// lighter than the chrome framing it, so the work sits forward.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Surfaces {
    /// The window background.
    pub window: Rgba,
    /// Sidebar, docked panels, tab bars.
    pub panel: Rgba,
    /// The main content area.
    pub content: Rgba,
    /// Cards, inputs, buttons, chips.
    pub raised: Rgba,
    /// Popovers, menus, dialogs.
    pub overlay: Rgba,
    /// Code blocks, recessed below the content.
    pub code: Rgba,
    /// A quiet well: the track behind a segmented control, an inset note.
    pub muted: Rgba,
}

/// The four text colours. `faint` is below AA contrast and is only for line
/// numbers and timestamps, never for anything that carries meaning alone.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TextColors {
    pub heading: Rgba,
    pub body: Rgba,
    pub label: Rgba,
    pub faint: Rgba,
}

/// Hairlines. Translucent, so one value works on every surface.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Borders {
    pub hairline: Rgba,
    pub strong: Rgba,
    /// The lit top edge that gives a raised surface a thickness.
    pub lit: Rgba,
}

/// Interaction overlays, painted over whatever surface the row sits on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Overlays {
    pub hover: Rgba,
    /// Hover for a row that already sits on a raised or tinted surface.
    pub hover_soft: Rgba,
    pub selected: Rgba,
    /// The dimmer behind a modal dialog.
    pub scrim: Rgba,
}

/// One colour per meaning. Info is the accent, so there is no fourth hue.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StatusColors {
    pub success: Rgba,
    pub warning: Rgba,
    pub error: Rgba,
}

/// A chip or status row: a tinted background and the text that sits on it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tint {
    pub background: Rgba,
    pub foreground: Rgba,
}

impl Tint {
    /// A tint cut from one colour: the colour as text, a wash of it behind.
    #[must_use]
    pub const fn of(color: Rgba) -> Self {
        Self {
            background: color.with_alpha(0.14),
            foreground: color,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tints {
    pub positive: Tint,
    pub negative: Tint,
    pub warning: Tint,
    pub info: Tint,
}

/// One side of a diff.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DiffSide {
    /// The gutter marker and the `+12` / `-3` counts.
    pub accent: Rgba,
    pub background: Rgba,
    pub foreground: Rgba,
    /// The changed-word highlight inside a changed line.
    pub word: Rgba,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DiffColors {
    pub added: DiffSide,
    pub removed: DiffSide,
    pub header_background: Rgba,
    pub hunk_background: Rgba,
    pub hunk_foreground: Rgba,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SyntaxColors {
    pub keyword: Rgba,
    pub string: Rgba,
    pub number: Rgba,
    pub function: Rgba,
    pub type_name: Rgba,
    pub comment: Rgba,
    pub punctuation: Rgba,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CodeColors {
    pub foreground: Rgba,
    pub gutter: Rgba,
    pub border: Rgba,
    pub active_line: Rgba,
}

/// The hues that say where a branch stands, apart from the two that follow
/// other tokens (see [`super::GitStateColors`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GitStateHues {
    pub no_pull_request: Rgba,
    pub running: Rgba,
    pub behind: Rgba,
    pub failing: Rgba,
    pub ready: Rgba,
    pub merged: Rgba,
}

/// The achievement tiers with a hue of their own.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TierHues {
    pub copper: Rgba,
    pub gold: Rgba,
    pub diamond: Rgba,
    pub olympian: Rgba,
}

/// Eight terminal colours, in the order every terminal numbers them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AnsiSet {
    pub black: Rgba,
    pub red: Rgba,
    pub green: Rgba,
    pub yellow: Rgba,
    pub blue: Rgba,
    pub magenta: Rgba,
    pub cyan: Rgba,
    pub white: Rgba,
}

impl AnsiSet {
    /// The colours in index order, 0 to 7.
    #[must_use]
    pub const fn in_order(self) -> [Rgba; 8] {
        [
            self.black,
            self.red,
            self.green,
            self.yellow,
            self.blue,
            self.magenta,
            self.cyan,
            self.white,
        ]
    }
}

/// The 16 colours terminal and log output can ask for by number.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AnsiColors {
    pub normal: AnsiSet,
    pub bright: AnsiSet,
}

impl AnsiColors {
    /// The colour for an SGR palette index: 0 to 7 normal, 8 to 15 bright.
    /// `None` above 15, where the fixed 256-colour cube takes over.
    #[must_use]
    pub fn indexed(self, index: u8) -> Option<Rgba> {
        let (set, offset) = if index < 8 {
            (self.normal, index)
        } else {
            (self.bright, index.checked_sub(8)?)
        };
        set.in_order().get(usize::from(offset)).copied()
    }
}

/// One layer of a drop shadow.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ShadowLayer {
    pub offset_y: f32,
    pub blur: f32,
    pub color: Rgba,
}

/// Two layers: a tight contact shadow and a wide ambient one.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shadow {
    pub contact: ShadowLayer,
    pub ambient: Option<ShadowLayer>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shadows {
    /// Buttons and chips.
    pub low: Shadow,
    /// Cards.
    pub card: Shadow,
    /// Popovers and menus.
    pub popover: Shadow,
    /// Dialogs.
    pub dialog: Shadow,
}

/// Every mode-dependent colour except the accent.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Palette {
    pub surface: Surfaces,
    pub text: TextColors,
    pub border: Borders,
    pub overlay: Overlays,
    pub status: StatusColors,
    pub tint: Tints,
    pub diff: DiffColors,
    pub syntax: SyntaxColors,
    pub code: CodeColors,
    pub git: GitStateHues,
    pub tier: TierHues,
    pub ansi: AnsiColors,
    pub shadow: Shadows,
}

const fn layer(offset_y: f32, blur: f32, color: Rgba) -> ShadowLayer {
    ShadowLayer {
        offset_y,
        blur,
        color,
    }
}

const fn shadow(contact: ShadowLayer, ambient: ShadowLayer) -> Shadow {
    Shadow {
        contact,
        ambient: Some(ambient),
    }
}

const BLACK: Rgba = Rgba::rgb(0, 0, 0);
const WHITE: Rgba = Rgba::rgb(255, 255, 255);
