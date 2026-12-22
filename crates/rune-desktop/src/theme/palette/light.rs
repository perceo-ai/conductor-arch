//! The light palette. Every hue is restated, not inverted: the dark values
//! measure 1.3 to 2.4:1 on white.

use super::{
    AnsiColors, AnsiSet, Borders, CodeColors, DiffColors, DiffSide, GitStateHues, Overlays,
    Palette, Shadow, Shadows, StatusColors, Surfaces, SyntaxColors, TextColors, TierHues, Tint,
    Tints, WHITE, layer, shadow,
};
use crate::theme::color::Rgba;

/// The near-black every light-mode translucent is cut from.
const INK: Rgba = Rgba::rgb(15, 15, 20);

const SUCCESS: Rgba = Rgba::rgb(22, 117, 74);
const WARNING: Rgba = Rgba::rgb(138, 93, 10);
const ERROR: Rgba = Rgba::rgb(183, 54, 45);
const HEADING: Rgba = Rgba::rgb(23, 23, 28);
const BODY: Rgba = Rgba::rgb(61, 61, 69);
/// Electron's `#67676f` fell to 4.0:1 on a selected row.
const LABEL: Rgba = Rgba::rgb(92, 92, 100);
const FAINT: Rgba = Rgba::rgb(154, 154, 164);
const WINDOW: Rgba = Rgba::rgb(243, 243, 245);
const CODE: Rgba = Rgba::rgb(246, 246, 248);
const DIFF_TEXT: Rgba = Rgba::rgb(31, 35, 40);
const BLUE: Rgba = Rgba::rgb(31, 95, 168);
const VIOLET: Rgba = Rgba::rgb(107, 63, 160);
const TEAL: Rgba = Rgba::rgb(23, 107, 107);

pub(in crate::theme) const LIGHT: Palette = Palette {
    surface: Surfaces {
        window: WINDOW,
        panel: Rgba::rgb(250, 250, 250),
        content: WHITE,
        raised: Rgba::rgb(238, 238, 241),
        overlay: WHITE,
        code: CODE,
        muted: WINDOW,
    },
    text: TextColors {
        heading: HEADING,
        body: BODY,
        label: LABEL,
        faint: FAINT,
    },
    border: Borders {
        hairline: INK.with_alpha(0.10),
        strong: INK.with_alpha(0.16),
        lit: WHITE.with_alpha(0.9),
    },
    overlay: Overlays {
        hover: INK.with_alpha(0.05),
        hover_soft: INK.with_alpha(0.035),
        selected: INK.with_alpha(0.09),
        scrim: INK.with_alpha(0.32),
    },
    status: StatusColors {
        success: SUCCESS,
        warning: WARNING,
        error: ERROR,
    },
    tint: Tints {
        positive: Tint {
            background: Rgba::translucent(22, 143, 79, 0.12),
            foreground: Rgba::rgb(18, 108, 68),
        },
        negative: Tint {
            background: Rgba::translucent(190, 48, 48, 0.10),
            foreground: Rgba::rgb(176, 52, 52),
        },
        warning: Tint {
            background: Rgba::translucent(180, 115, 10, 0.13),
            foreground: Rgba::rgb(124, 83, 8),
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
            foreground: DIFF_TEXT,
            word: Rgba::translucent(22, 143, 79, 0.22),
        },
        removed: DiffSide {
            accent: Rgba::rgb(193, 69, 69),
            background: Rgba::rgb(253, 236, 236),
            foreground: DIFF_TEXT,
            word: Rgba::translucent(190, 48, 48, 0.18),
        },
        header_background: CODE,
        hunk_background: Rgba::rgb(241, 241, 244),
        hunk_foreground: Rgba::rgb(87, 96, 106),
    },
    syntax: SyntaxColors {
        keyword: VIOLET,
        string: Rgba::rgb(47, 107, 58),
        number: Rgba::rgb(138, 83, 32),
        function: BLUE,
        type_name: TEAL,
        comment: FAINT,
        punctuation: LABEL,
    },
    code: CodeColors {
        foreground: Rgba::rgb(38, 38, 44),
        gutter: FAINT,
        border: Rgba::rgb(217, 224, 232),
        active_line: INK.with_alpha(0.05),
    },
    // Electron never restated these for light mode, so its sidebar glyphs
    // sat at about 2:1 on white. These are the same hues, darkened to AA.
    git: GitStateHues {
        no_pull_request: Rgba::rgb(125, 98, 32),
        running: BLUE,
        behind: Rgba::rgb(86, 98, 124),
        failing: ERROR,
        ready: SUCCESS,
        merged: VIOLET,
    },
    tier: TierHues {
        copper: Rgba::rgb(154, 85, 36),
        gold: Rgba::rgb(125, 95, 14),
        diamond: Rgba::rgb(15, 106, 128),
        olympian: Rgba::rgb(122, 63, 168),
    },
    // "White" is a readable grey here: programs print it as plain text.
    ansi: AnsiColors {
        normal: AnsiSet {
            black: HEADING,
            red: ERROR,
            green: SUCCESS,
            yellow: WARNING,
            blue: BLUE,
            magenta: VIOLET,
            cyan: TEAL,
            white: LABEL,
        },
        bright: AnsiSet {
            black: Rgba::rgb(74, 74, 82),
            red: Rgba::rgb(159, 42, 34),
            green: Rgba::rgb(15, 95, 59),
            yellow: Rgba::rgb(115, 76, 5),
            blue: Rgba::rgb(23, 76, 136),
            magenta: Rgba::rgb(87, 48, 136),
            cyan: Rgba::rgb(15, 87, 87),
            white: BODY,
        },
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
