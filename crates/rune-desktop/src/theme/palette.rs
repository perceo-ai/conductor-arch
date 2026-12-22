//! The colour tokens, by role, for dark and light.
//!
//! Ported from the *computed* values of `desktop/src/styles` (the Electron
//! stylesheet resolves through several override passes, so the source files
//! alone give the wrong answer). The Electron names for the same value
//! (`--lc-surface`, `--ui-panel`, `--el-1`, `--surface-panel`) collapse into
//! one token here.

use super::color::Rgba;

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

/// The terminal and the run log. The sixteen colours are the ones programs
/// ask for by number: black, red, green, yellow, blue, magenta, cyan and
/// white, then the bright eight. The chromatic ones meet AA on `background`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TerminalColors {
    pub background: Rgba,
    pub foreground: Rgba,
    pub cursor: Rgba,
    pub selection: Rgba,
    pub ansi: [Rgba; 16],
    /// How strongly "faint" text is drawn, as an opacity.
    pub faint_opacity: f32,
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
    pub terminal: TerminalColors,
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
/// The near-black every light-mode translucent is cut from.
const INK: Rgba = Rgba::rgb(15, 15, 20);

const DARK_SUCCESS: Rgba = Rgba::rgb(95, 185, 138);
const DARK_WARNING: Rgba = Rgba::rgb(217, 164, 65);
const DARK_ERROR: Rgba = Rgba::rgb(229, 103, 107);
const DARK_BODY: Rgba = Rgba::rgb(201, 201, 206);
const DARK_LABEL: Rgba = Rgba::rgb(157, 157, 166);
const DARK_FAINT: Rgba = Rgba::rgb(112, 112, 122);
const DARK_RAISED: Rgba = Rgba::rgb(35, 35, 39);
const DARK_CODE: Rgba = Rgba::rgb(20, 20, 22);

pub(super) const DARK: Palette = Palette {
    surface: Surfaces {
        window: Rgba::rgb(15, 15, 17),
        panel: Rgba::rgb(22, 22, 24),
        content: Rgba::rgb(28, 28, 31),
        raised: DARK_RAISED,
        overlay: Rgba::rgb(42, 42, 47),
        code: DARK_CODE,
    },
    text: TextColors {
        heading: Rgba::rgb(237, 237, 239),
        body: DARK_BODY,
        label: DARK_LABEL,
        faint: DARK_FAINT,
    },
    border: Borders {
        hairline: WHITE.with_alpha(0.08),
        strong: WHITE.with_alpha(0.14),
        lit: WHITE.with_alpha(0.045),
    },
    overlay: Overlays {
        hover: WHITE.with_alpha(0.05),
        selected: WHITE.with_alpha(0.08),
        scrim: BLACK.with_alpha(0.5),
    },
    status: StatusColors {
        success: DARK_SUCCESS,
        warning: DARK_WARNING,
        error: DARK_ERROR,
    },
    tint: Tints {
        positive: Tint {
            background: DARK_SUCCESS.with_alpha(0.14),
            foreground: DARK_SUCCESS,
        },
        negative: Tint {
            background: DARK_ERROR.with_alpha(0.14),
            foreground: DARK_ERROR,
        },
        warning: Tint {
            background: DARK_WARNING.with_alpha(0.14),
            foreground: DARK_WARNING,
        },
        info: Tint {
            background: WHITE.with_alpha(0.08),
            foreground: DARK_BODY,
        },
    },
    diff: DiffColors {
        added: DiffSide {
            accent: DARK_SUCCESS,
            background: DARK_SUCCESS.with_alpha(0.10),
            foreground: DARK_BODY,
            word: DARK_SUCCESS.with_alpha(0.22),
        },
        removed: DiffSide {
            accent: DARK_ERROR,
            background: DARK_ERROR.with_alpha(0.10),
            foreground: DARK_BODY,
            word: DARK_ERROR.with_alpha(0.22),
        },
        header_background: DARK_RAISED,
        hunk_background: DARK_RAISED,
        hunk_foreground: DARK_LABEL,
    },
    syntax: SyntaxColors {
        keyword: Rgba::rgb(185, 164, 232),
        string: Rgba::rgb(156, 207, 154),
        number: Rgba::rgb(224, 185, 124),
        function: Rgba::rgb(143, 180, 240),
        type_name: Rgba::rgb(127, 200, 200),
        comment: DARK_FAINT,
        punctuation: DARK_LABEL,
    },
    code: CodeColors {
        foreground: DARK_BODY,
        gutter: DARK_FAINT,
        border: WHITE.with_alpha(0.08),
        active_line: WHITE.with_alpha(0.05),
    },
    terminal: TerminalColors {
        background: DARK_CODE,
        foreground: DARK_BODY,
        cursor: DARK_BODY,
        selection: WHITE.with_alpha(0.16),
        ansi: [
            DARK_FAINT,
            DARK_ERROR,
            DARK_SUCCESS,
            DARK_WARNING,
            Rgba::rgb(122, 162, 247),
            Rgba::rgb(187, 154, 247),
            Rgba::rgb(125, 207, 207),
            DARK_BODY,
            Rgba::rgb(138, 138, 148),
            Rgba::rgb(244, 135, 138),
            Rgba::rgb(128, 208, 165),
            Rgba::rgb(236, 190, 104),
            Rgba::rgb(152, 186, 250),
            Rgba::rgb(208, 180, 250),
            Rgba::rgb(160, 224, 224),
            Rgba::rgb(237, 237, 239),
        ],
        faint_opacity: 0.6,
    },
    shadow: Shadows {
        low: Shadow {
            contact: layer(1.0, 2.0, BLACK.with_alpha(0.40)),
            ambient: None,
        },
        card: shadow(
            layer(2.0, 4.0, BLACK.with_alpha(0.32)),
            layer(8.0, 20.0, BLACK.with_alpha(0.34)),
        ),
        popover: shadow(
            layer(4.0, 10.0, BLACK.with_alpha(0.36)),
            layer(20.0, 48.0, BLACK.with_alpha(0.46)),
        ),
        dialog: shadow(
            layer(8.0, 18.0, BLACK.with_alpha(0.40)),
            layer(36.0, 88.0, BLACK.with_alpha(0.56)),
        ),
    },
};

const LIGHT_SUCCESS: Rgba = Rgba::rgb(22, 117, 74);
const LIGHT_WARNING: Rgba = Rgba::rgb(138, 93, 10);
const LIGHT_ERROR: Rgba = Rgba::rgb(183, 54, 45);
const LIGHT_LABEL: Rgba = Rgba::rgb(103, 103, 111);
const LIGHT_FAINT: Rgba = Rgba::rgb(154, 154, 164);
const LIGHT_CODE: Rgba = Rgba::rgb(246, 246, 248);
const LIGHT_DIFF_TEXT: Rgba = Rgba::rgb(31, 35, 40);

pub(super) const LIGHT: Palette = Palette {
    surface: Surfaces {
        window: Rgba::rgb(243, 243, 245),
        panel: Rgba::rgb(250, 250, 250),
        content: WHITE,
        raised: Rgba::rgb(238, 238, 241),
        overlay: WHITE,
        code: LIGHT_CODE,
    },
    text: TextColors {
        heading: Rgba::rgb(23, 23, 28),
        body: Rgba::rgb(61, 61, 69),
        label: LIGHT_LABEL,
        faint: LIGHT_FAINT,
    },
    border: Borders {
        hairline: INK.with_alpha(0.10),
        strong: INK.with_alpha(0.16),
        lit: WHITE.with_alpha(0.9),
    },
    overlay: Overlays {
        hover: INK.with_alpha(0.05),
        selected: INK.with_alpha(0.09),
        scrim: INK.with_alpha(0.32),
    },
    status: StatusColors {
        success: LIGHT_SUCCESS,
        warning: LIGHT_WARNING,
        error: LIGHT_ERROR,
    },
    tint: Tints {
        positive: Tint {
            background: Rgba::translucent(22, 143, 79, 0.12),
            foreground: LIGHT_SUCCESS,
        },
        negative: Tint {
            background: Rgba::translucent(190, 48, 48, 0.10),
            foreground: Rgba::rgb(176, 52, 52),
        },
        warning: Tint {
            background: Rgba::translucent(180, 115, 10, 0.13),
            foreground: Rgba::rgb(150, 102, 12),
        },
        info: Tint {
            background: INK.with_alpha(0.06),
            foreground: Rgba::rgb(90, 90, 99),
        },
    },
    diff: DiffColors {
        added: DiffSide {
            accent: Rgba::rgb(46, 139, 87),
            background: Rgba::rgb(231, 246, 236),
            foreground: LIGHT_DIFF_TEXT,
            word: Rgba::translucent(22, 143, 79, 0.22),
        },
        removed: DiffSide {
            accent: Rgba::rgb(193, 69, 69),
            background: Rgba::rgb(253, 236, 236),
            foreground: LIGHT_DIFF_TEXT,
            word: Rgba::translucent(190, 48, 48, 0.18),
        },
        header_background: LIGHT_CODE,
        hunk_background: Rgba::rgb(241, 241, 244),
        hunk_foreground: Rgba::rgb(87, 96, 106),
    },
    syntax: SyntaxColors {
        keyword: Rgba::rgb(107, 63, 160),
        string: Rgba::rgb(47, 107, 58),
        number: Rgba::rgb(138, 83, 32),
        function: Rgba::rgb(31, 95, 168),
        type_name: Rgba::rgb(23, 107, 107),
        comment: LIGHT_FAINT,
        punctuation: LIGHT_LABEL,
    },
    code: CodeColors {
        foreground: Rgba::rgb(38, 38, 44),
        gutter: LIGHT_FAINT,
        border: Rgba::rgb(217, 224, 232),
        active_line: INK.with_alpha(0.05),
    },
    terminal: TerminalColors {
        background: LIGHT_CODE,
        foreground: LIGHT_DIFF_TEXT,
        cursor: LIGHT_DIFF_TEXT,
        selection: INK.with_alpha(0.14),
        ansi: [
            LIGHT_DIFF_TEXT,
            LIGHT_ERROR,
            LIGHT_SUCCESS,
            LIGHT_WARNING,
            Rgba::rgb(38, 92, 186),
            Rgba::rgb(130, 64, 170),
            Rgba::rgb(14, 112, 124),
            LIGHT_LABEL,
            Rgba::rgb(86, 86, 94),
            Rgba::rgb(160, 40, 34),
            Rgba::rgb(16, 100, 62),
            Rgba::rgb(116, 78, 6),
            Rgba::rgb(28, 74, 160),
            Rgba::rgb(108, 48, 148),
            Rgba::rgb(10, 94, 104),
            LIGHT_FAINT,
        ],
        faint_opacity: 0.7,
    },
    shadow: Shadows {
        low: Shadow {
            contact: layer(1.0, 2.0, INK.with_alpha(0.07)),
            ambient: None,
        },
        card: shadow(
            layer(1.0, 2.0, INK.with_alpha(0.06)),
            layer(6.0, 16.0, INK.with_alpha(0.07)),
        ),
        popover: shadow(
            layer(2.0, 6.0, INK.with_alpha(0.07)),
            layer(16.0, 36.0, INK.with_alpha(0.10)),
        ),
        dialog: shadow(
            layer(4.0, 12.0, INK.with_alpha(0.08)),
            layer(28.0, 68.0, INK.with_alpha(0.14)),
        ),
    },
};
