//! The colour half of the token sheet.

use rune::{El, col, el, row};

use super::{label, legend, sample, section, swatch};
use crate::theme::overrides::ColorKey;
use crate::theme::{Theme, Tint, radius, size, space, typography};

pub(super) fn surfaces(theme: &Theme) -> El {
    let surface = theme.surface;
    let window = surface.window;
    let mut rows: Vec<El> = [
        ("surface.window", surface.window),
        ("surface.panel", surface.panel),
        ("surface.content", surface.content),
        ("surface.raised", surface.raised),
        ("surface.overlay", surface.overlay),
        ("surface.code", surface.code),
        ("surface.muted", surface.muted),
    ]
    .into_iter()
    .map(|(name, color)| swatch(theme, name, color, window))
    .collect();
    rows.extend(
        [
            ("overlay.hover", theme.overlay.hover),
            ("overlay.hover_soft", theme.overlay.hover_soft),
            ("overlay.selected", theme.overlay.selected),
            ("border.hairline", theme.border.hairline),
            ("border.strong", theme.border.strong),
        ]
        .into_iter()
        .map(|(name, color)| swatch(theme, name, color, surface.panel)),
    );
    section(theme, "Surfaces, overlays, borders", rows)
}

pub(super) fn text_ramp(theme: &Theme) -> El {
    let rows = [
        theme.surface.panel,
        theme.surface.content,
        theme.surface.raised,
    ]
    .into_iter()
    .flat_map(|backdrop| {
        [
            ("text.heading", theme.text.heading),
            ("text.body", theme.text.body),
            ("text.label", theme.text.label),
            ("text.faint", theme.text.faint),
        ]
        .map(|(name, color)| sample(theme, name, color, backdrop))
    })
    .collect();
    section(theme, "Text on panel, content, raised", rows)
}

pub(super) fn accent(theme: &Theme) -> El {
    let accent = theme.accent;
    let panel = theme.surface.panel;
    section(
        theme,
        "Accent",
        vec![
            sample(
                theme,
                "accent.on_fill on accent.fill",
                accent.on_fill,
                accent.fill,
            ),
            sample(theme, "accent.fill on surface.panel", accent.fill, panel),
            sample(
                theme,
                "accent.on_wash on accent.wash",
                accent.on_wash,
                accent.wash.over(panel),
            ),
            swatch(theme, "accent.wash_soft", accent.wash_soft, panel),
            swatch(theme, "accent.ring", accent.ring, panel),
            swatch(theme, "accent.edge", accent.edge, panel),
        ],
    )
}

fn chip(theme: &Theme, name: &str, tint: Tint) -> El {
    row()
        .px(space::MD)
        .py(space::XS)
        .radius(radius::PILL)
        .fill(tint.background.over(theme.surface.content).into())
        .child(label(name, typography::SMALL_STRONG, tint.foreground))
        .key(format!("token-{name}"))
}

pub(super) fn status(theme: &Theme) -> El {
    let chips = row()
        .gap(space::MD)
        .child(chip(theme, "tint.positive", theme.tint.positive))
        .child(chip(theme, "tint.warning", theme.tint.warning))
        .child(chip(theme, "tint.negative", theme.tint.negative))
        .child(chip(theme, "tint.info", theme.tint.info));
    let mut rows = legend(&[
        ("status.success", theme.status.success),
        ("status.warning", theme.status.warning),
        ("status.error", theme.status.error),
    ]);
    rows.push(chips);
    section(theme, "Status and tints", rows)
}

pub(super) fn git_states(theme: &Theme) -> El {
    let git = theme.git;
    section(
        theme,
        "Branch state",
        legend(&[
            ("git.idle", git.idle),
            ("git.no_pull_request", git.no_pull_request),
            ("git.local", git.local),
            ("git.running", git.running),
            ("git.behind", git.behind),
            ("git.failing", git.failing),
            ("git.ready", git.ready),
            ("git.merged", git.merged),
        ]),
    )
}

pub(super) fn tiers(theme: &Theme) -> El {
    let tier = theme.tier;
    section(
        theme,
        "Achievement tiers",
        legend(&[
            ("tier.none", tier.none),
            ("tier.copper", tier.copper),
            ("tier.silver", tier.silver),
            ("tier.gold", tier.gold),
            ("tier.diamond", tier.diamond),
            ("tier.olympian", tier.olympian),
        ]),
    )
}

pub(super) fn workspace_states(theme: &Theme) -> El {
    let workspace = theme.workspace;
    section(
        theme,
        "Workspace status",
        legend(&[
            ("workspace.blocked", workspace.blocked),
            ("workspace.running", workspace.running),
            ("workspace.working", workspace.working),
            ("workspace.review", workspace.review),
            ("workspace.changes", workspace.changes),
            ("workspace.idle", workspace.idle),
            ("workspace.archived", workspace.archived),
        ]),
    )
}

pub(super) fn diff(theme: &Theme) -> El {
    let diff = theme.diff;
    let content = theme.surface.content;
    let line = |name: &str, side: crate::theme::DiffSide| {
        row()
            .gap(space::MD)
            .px(space::MD)
            .py(space::HAIR)
            .fill(side.background.over(content).into())
            .child(label(name, typography::CODE, side.accent))
            .child(label("let total = ", typography::CODE, side.foreground))
            .child(
                el().px(space::HAIR)
                    .radius(radius::XS)
                    .fill(side.word.over(content).into())
                    .child(label("sum(rows)", typography::CODE, side.foreground)),
            )
    };
    section(
        theme,
        "Diff",
        vec![
            row()
                .px(space::MD)
                .py(space::HAIR)
                .fill(diff.hunk_background.into())
                .child(label(
                    "@@ -12,4 +12,6 @@",
                    typography::CODE_SMALL,
                    diff.hunk_foreground,
                )),
            line("-", diff.removed),
            line("+", diff.added),
        ],
    )
}

pub(super) fn syntax(theme: &Theme) -> El {
    let syntax = theme.syntax;
    let words = [
        ("fn ", syntax.keyword),
        ("resolve", syntax.function),
        ("(", syntax.punctuation),
        ("mode", theme.code.foreground),
        (": ", syntax.punctuation),
        ("Mode", syntax.type_name),
        (") ", syntax.punctuation),
        ("\"dark\" ", syntax.string),
        ("42 ", syntax.number),
        ("// note", syntax.comment),
    ];
    let line = row().children(
        words
            .into_iter()
            .map(|(word, color)| label(word, typography::CODE, color)),
    );
    section(
        theme,
        "Syntax on surface.code",
        vec![
            col()
                .padding(space::MD)
                .radius(radius::MD)
                .fill(theme.surface.code.into())
                .border(size::BORDER, theme.code.border.into())
                .child(line),
        ],
    )
}

pub(super) fn terminal(theme: &Theme) -> El {
    let names = [
        "black", "red", "green", "yellow", "blue", "magenta", "cyan", "white",
    ];
    let strip = |set: crate::theme::AnsiSet| {
        row().gap(space::MD).children(
            names
                .into_iter()
                .zip(set.in_order())
                .map(|(name, color)| label(name, typography::TERMINAL, color)),
        )
    };
    let body = col()
        .padding(space::MD)
        .gap(space::XS)
        .radius(radius::MD)
        .fill(theme.terminal.background.into())
        .border(size::BORDER, theme.border.hairline.into())
        .child(label(
            "$ cargo test",
            typography::TERMINAL,
            theme.terminal.foreground,
        ))
        .child(strip(theme.ansi.normal))
        .child(strip(theme.ansi.bright));
    let editable = ColorKey::ALL.len();
    section(
        theme,
        "Terminal and ANSI",
        vec![
            body,
            label(
                &format!("{editable} colours can be set in settings"),
                typography::CAPTION,
                theme.text.label,
            ),
        ],
    )
}
