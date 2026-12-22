//! The dark palette: neutral charcoal, content lighter than chrome.

use super::{
    AnsiColors, AnsiSet, BLACK, Borders, CodeColors, DiffColors, DiffSide, GitStateHues, Overlays,
    Palette, Shadow, Shadows, StatusColors, Surfaces, SyntaxColors, TextColors, TierHues, Tint,
    Tints, WHITE, layer, shadow,
};
use crate::theme::color::Rgba;

const SUCCESS: Rgba = Rgba::rgb(95, 185, 138);
const WARNING: Rgba = Rgba::rgb(217, 164, 65);
/// Electron's `#e5676b` measured 4.4:1 on a popover; this is the same red,
/// lifted until error text reads on every surface.
const ERROR: Rgba = Rgba::rgb(234, 118, 122);
const HEADING: Rgba = Rgba::rgb(237, 237, 239);
const BODY: Rgba = Rgba::rgb(201, 201, 206);
/// Electron's `#9d9da6` fell to 4.1:1 on a selected menu row.
const LABEL: Rgba = Rgba::rgb(166, 166, 175);
const FAINT: Rgba = Rgba::rgb(112, 112, 122);
const PANEL: Rgba = Rgba::rgb(22, 22, 24);
const RAISED: Rgba = Rgba::rgb(35, 35, 39);
const BLUE: Rgba = Rgba::rgb(123, 167, 212);
const VIOLET: Rgba = Rgba::rgb(185, 164, 232);
const TEAL: Rgba = Rgba::rgb(127, 200, 200);

pub(in crate::theme) const DARK: Palette = Palette {
    surface: Surfaces {
        window: Rgba::rgb(15, 15, 17),
        panel: PANEL,
        content: Rgba::rgb(28, 28, 31),
        raised: RAISED,
        overlay: Rgba::rgb(42, 42, 47),
        code: Rgba::rgb(20, 20, 22),
        muted: PANEL,
    },
    text: TextColors {
        heading: HEADING,
        body: BODY,
        label: LABEL,
        faint: FAINT,
    },
    border: Borders {
        hairline: WHITE.with_alpha(0.08),
        strong: WHITE.with_alpha(0.14),
        lit: WHITE.with_alpha(0.045),
    },
    overlay: Overlays {
        hover: WHITE.with_alpha(0.05),
        hover_soft: WHITE.with_alpha(0.035),
        selected: WHITE.with_alpha(0.08),
        scrim: BLACK.with_alpha(0.5),
    },
    status: StatusColors {
        success: SUCCESS,
        warning: WARNING,
        error: ERROR,
    },
    tint: Tints {
        positive: Tint::of(SUCCESS),
        negative: Tint {
            background: ERROR.with_alpha(0.14),
            foreground: Rgba::rgb(244, 160, 162),
        },
        warning: Tint::of(WARNING),
        info: Tint {
            background: WHITE.with_alpha(0.08),
            foreground: BODY,
        },
    },
    diff: DiffColors {
        added: DiffSide {
            accent: SUCCESS,
            background: SUCCESS.with_alpha(0.10),
            foreground: BODY,
            word: SUCCESS.with_alpha(0.22),
        },
        removed: DiffSide {
            accent: ERROR,
            background: ERROR.with_alpha(0.10),
            foreground: BODY,
            word: ERROR.with_alpha(0.22),
        },
        header_background: RAISED,
        hunk_background: RAISED,
        hunk_foreground: LABEL,
    },
    syntax: SyntaxColors {
        keyword: VIOLET,
        string: Rgba::rgb(156, 207, 154),
        number: Rgba::rgb(224, 185, 124),
        function: Rgba::rgb(143, 180, 240),
        type_name: TEAL,
        comment: FAINT,
        punctuation: LABEL,
    },
    code: CodeColors {
        foreground: BODY,
        gutter: FAINT,
        border: WHITE.with_alpha(0.08),
        active_line: WHITE.with_alpha(0.05),
    },
    git: GitStateHues {
        no_pull_request: Rgba::rgb(185, 154, 85),
        running: BLUE,
        behind: Rgba::rgb(143, 155, 179),
        failing: Rgba::rgb(224, 133, 133),
        ready: Rgba::rgb(114, 194, 147),
        merged: Rgba::rgb(169, 140, 216),
    },
    tier: TierHues {
        copper: Rgba::rgb(204, 131, 78),
        gold: Rgba::rgb(212, 169, 79),
        diamond: Rgba::rgb(127, 212, 232),
        olympian: Rgba::rgb(200, 154, 232),
    },
    // Cut from the status and syntax hues, so log output sits in the same
    // palette as the rest of the window. "Black" is lifted off the
    // background: programs print it expecting to be seen.
    ansi: AnsiColors {
        normal: AnsiSet {
            black: Rgba::rgb(136, 136, 146),
            red: ERROR,
            green: SUCCESS,
            yellow: WARNING,
            blue: BLUE,
            magenta: VIOLET,
            cyan: TEAL,
            white: BODY,
        },
        bright: AnsiSet {
            black: LABEL,
            red: Rgba::rgb(240, 138, 141),
            green: Rgba::rgb(127, 208, 164),
            yellow: Rgba::rgb(232, 189, 106),
            blue: Rgba::rgb(156, 192, 230),
            magenta: Rgba::rgb(205, 188, 242),
            cyan: Rgba::rgb(154, 218, 218),
            white: HEADING,
        },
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
