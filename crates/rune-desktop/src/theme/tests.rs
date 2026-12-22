//! Contrast and consistency checks over every built-in theme.
//!
//! "Readable" is WCAG AA for text, 4.5:1, measured on the colour a person
//! actually sees: a translucent token is composited over its surface first.

use super::{
    Accent, AccentChoice, Density, Mode, ModePreference, Rgba, Theme, TypeScale, typography,
};

const AA: f32 = 4.5;

fn themes() -> impl Iterator<Item = (String, Theme)> {
    [Mode::Dark, Mode::Light].into_iter().flat_map(|mode| {
        Accent::ALL.into_iter().map(move |accent| {
            (
                format!("{mode:?}/{accent:?}"),
                Theme::resolve(mode, AccentChoice::Preset(accent), Density::Compact),
            )
        })
    })
}

/// Collects every pair that falls short, so one run names them all.
#[derive(Default)]
struct Report(Vec<String>);

impl Report {
    /// Each item is `(what, text colour, the surface it is drawn on)`.
    fn check(&mut self, pairs: impl IntoIterator<Item = (String, Rgba, Rgba)>) {
        self.0
            .extend(pairs.into_iter().filter_map(|(name, text, surface)| {
                let ratio = text.over(surface).contrast(surface);
                (ratio < AA).then(|| format!("{name}: {ratio:.2}:1"))
            }));
    }

    fn finish(self) {
        assert!(
            self.0.is_empty(),
            "below {AA}:1:\n  {}",
            self.0.join("\n  ")
        );
    }
}

/// The surfaces text is set on directly.
fn grounds(theme: &Theme) -> [(&'static str, Rgba); 7] {
    let surface = theme.surface;
    [
        ("window", surface.window),
        ("panel", surface.panel),
        ("content", surface.content),
        ("raised", surface.raised),
        ("overlay", surface.overlay),
        ("code", surface.code),
        ("muted", surface.muted),
    ]
}

fn on_grounds<'a>(
    theme_name: &'a str,
    theme: &'a Theme,
    colors: &'a [(&'static str, Rgba)],
) -> impl Iterator<Item = (String, Rgba, Rgba)> + 'a {
    grounds(theme)
        .into_iter()
        .flat_map(move |(ground, surface)| {
            colors.iter().map(move |(name, color)| {
                (format!("{theme_name} {name} on {ground}"), *color, surface)
            })
        })
}

#[test]
fn text_meets_aa_on_every_surface_in_every_theme_and_accent() {
    let mut report = Report::default();
    for (name, theme) in themes() {
        let text = [
            ("text.heading", theme.text.heading),
            ("text.body", theme.text.body),
            ("text.label", theme.text.label),
        ];
        report.check(on_grounds(&name, &theme, &text));
    }
    report.finish();
}

#[test]
fn hovered_and_selected_rows_keep_their_text_readable() {
    let mut report = Report::default();
    for (name, theme) in themes() {
        for (ground, surface) in grounds(&theme) {
            for (state, overlay) in [
                ("hover", theme.overlay.hover),
                ("hover_soft", theme.overlay.hover_soft),
                ("selected", theme.overlay.selected),
            ] {
                let row = overlay.over(surface);
                report.check([
                    (
                        format!("{name} body on {state} {ground}"),
                        theme.text.body,
                        row,
                    ),
                    (
                        format!("{name} label on {state} {ground}"),
                        theme.text.label,
                        row,
                    ),
                ]);
            }
        }
    }
    report.finish();
}

#[test]
fn the_accent_reads_as_text_and_carries_text() {
    let mut report = Report::default();
    for (name, theme) in themes() {
        let accent = theme.accent;
        report.check([(
            format!("{name} on_fill on fill"),
            accent.on_fill,
            accent.fill,
        )]);
        report.check(on_grounds(&name, &theme, &[("accent.fill", accent.fill)]));
        for (ground, surface) in grounds(&theme) {
            let wash = accent.wash.over(surface);
            report.check([
                (
                    format!("{name} accent on its wash on {ground}"),
                    accent.on_wash,
                    wash,
                ),
                (
                    format!("{name} body on accent wash on {ground}"),
                    theme.text.body,
                    wash,
                ),
            ]);
        }
    }
    report.finish();
}

#[test]
fn status_branch_tier_and_workspace_colours_read_as_text() {
    let mut report = Report::default();
    for (name, theme) in themes() {
        let (git, tier, workspace) = (theme.git, theme.tier, theme.workspace);
        let colors = [
            ("status.success", theme.status.success),
            ("status.warning", theme.status.warning),
            ("status.error", theme.status.error),
            ("git.idle", git.idle),
            ("git.no_pull_request", git.no_pull_request),
            ("git.local", git.local),
            ("git.running", git.running),
            ("git.behind", git.behind),
            ("git.failing", git.failing),
            ("git.ready", git.ready),
            ("git.merged", git.merged),
            ("tier.none", tier.none),
            ("tier.copper", tier.copper),
            ("tier.silver", tier.silver),
            ("tier.gold", tier.gold),
            ("tier.diamond", tier.diamond),
            ("tier.olympian", tier.olympian),
            ("workspace.blocked", workspace.blocked),
            ("workspace.running", workspace.running),
            ("workspace.review", workspace.review),
            ("workspace.changes", workspace.changes),
            ("workspace.idle", workspace.idle),
        ];
        report.check(on_grounds(&name, &theme, &colors));
    }
    report.finish();
}

#[test]
fn chips_read_on_their_own_tint() {
    let mut report = Report::default();
    for (name, theme) in themes() {
        let tints = [
            ("positive", theme.tint.positive),
            ("negative", theme.tint.negative),
            ("warning", theme.tint.warning),
            ("info", theme.tint.info),
        ];
        for (ground, surface) in grounds(&theme) {
            report.check(tints.map(|(tint_name, tint)| {
                (
                    format!("{name} tint.{tint_name} on {ground}"),
                    tint.foreground,
                    tint.background.over(surface),
                )
            }));
        }
    }
    report.finish();
}

#[test]
fn code_diffs_and_syntax_read_on_the_code_surfaces() {
    let mut report = Report::default();
    for (name, theme) in themes() {
        let (syntax, diff) = (theme.syntax, theme.diff);
        for (ground, surface) in [
            ("code", theme.surface.code),
            ("content", theme.surface.content),
        ] {
            let on = |what: &str| format!("{name} {what} on {ground}");
            report.check([
                (on("code.foreground"), theme.code.foreground, surface),
                (on("syntax.keyword"), syntax.keyword, surface),
                (on("syntax.string"), syntax.string, surface),
                (on("syntax.number"), syntax.number, surface),
                (on("syntax.function"), syntax.function, surface),
                (on("syntax.type_name"), syntax.type_name, surface),
                (on("syntax.punctuation"), syntax.punctuation, surface),
                (on("diff hunk"), diff.hunk_foreground, diff.hunk_background),
            ]);
            for (side_name, side) in [("added", diff.added), ("removed", diff.removed)] {
                let line = side.background.over(surface);
                report.check([
                    (on(&format!("diff.{side_name} text")), side.foreground, line),
                    (
                        on(&format!("diff.{side_name} text in a changed word")),
                        side.foreground,
                        side.word.over(line),
                    ),
                ]);
            }
        }
    }
    report.finish();
}

#[test]
fn every_ansi_colour_reads_on_the_terminal_and_on_log_surfaces() {
    let mut report = Report::default();
    for (name, theme) in themes() {
        let grounds = [
            ("terminal", theme.terminal.background),
            ("code", theme.surface.code),
            ("content", theme.surface.content),
        ];
        for (ground, surface) in grounds {
            report.check((0_u8..16).map(|index| {
                let color = theme.ansi.indexed(index).unwrap();
                (format!("{name} ansi {index} on {ground}"), color, surface)
            }));
            report.check([(
                format!("{name} terminal text on {ground}"),
                theme.terminal.foreground,
                surface,
            )]);
        }
        assert_eq!(theme.ansi.indexed(16), None);
    }
    report.finish();
}

#[test]
fn faint_text_is_the_only_text_below_aa_and_is_still_visible() {
    for (name, theme) in themes() {
        for (ground, surface) in grounds(&theme) {
            let ratio = theme.text.faint.contrast(surface);
            assert!(ratio >= 2.0, "{name} faint on {ground}: {ratio:.2}");
        }
    }
}

#[test]
fn derived_groups_follow_the_tokens_they_are_cut_from() {
    for (_, theme) in themes() {
        assert_eq!(theme.git.local, theme.accent.fill);
        assert_eq!(theme.git.idle, theme.text.label);
        assert_eq!(theme.tier.silver, theme.text.body);
        assert_eq!(theme.workspace.blocked, theme.status.warning);
        assert_eq!(theme.terminal.background, theme.surface.window);
        assert_eq!(theme.terminal.cursor, theme.accent.fill);
    }
}

#[test]
fn larger_text_grows_rows_and_smaller_text_keeps_them() {
    let base = Theme::default();
    let large = base.with_type_scale(TypeScale {
        ui_size: typography::BASE_SIZE * 2.0,
        ..TypeScale::DEFAULT
    });
    assert!((large.density.row - base.density.row * 2.0).abs() < 1e-4);
    assert!((large.density.card_padding - base.density.card_padding).abs() < 1e-6);
    let again = large.with_type_scale(large.type_scale);
    assert_eq!(
        again.density, large.density,
        "applying twice does not compound"
    );
    let small = base.with_type_scale(TypeScale {
        ui_size: 9.0,
        ..TypeScale::DEFAULT
    });
    assert_eq!(small.density, base.density);
}

#[test]
fn reduced_motion_is_part_of_the_theme() {
    let theme = Theme::default();
    assert!(theme.motion.loops && theme.motion.base > 0.0);
    let still = theme.with_reduced_motion(true);
    assert!(!still.motion.loops && still.motion.base.abs() < f32::EPSILON);
    assert_eq!(still.with_reduced_motion(false), theme);
}

#[test]
fn system_preference_follows_the_os() {
    assert_eq!(ModePreference::System.resolve(true), Mode::Dark);
    assert_eq!(ModePreference::System.resolve(false), Mode::Light);
    assert_eq!(ModePreference::Light.resolve(true), Mode::Light);
    for preference in ModePreference::ALL {
        assert_eq!(
            ModePreference::from_name(preference.name()),
            Some(preference)
        );
    }
    assert_eq!(
        ModePreference::from_name(" Light "),
        Some(ModePreference::Light)
    );
    assert_eq!(ModePreference::from_name("sepia"), None);
}

#[test]
fn the_default_is_dark_champagne_compact() {
    let theme = Theme::default();
    assert_eq!(theme.mode, Mode::Dark);
    assert_eq!(theme.accent.fill, Accent::Champagne.fill(Mode::Dark));
    assert_eq!(theme.density.density, Density::Compact);
}
