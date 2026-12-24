//! The iOS app's theme file, written from these tokens.
//!
//! The phone draws with the same colours, spacing, radii and type as this
//! app. Its `Theme.swift` is this module's output, checked in, and the test
//! below fails when the two differ, so a token changed here cannot leave the
//! phone behind. `make ios-theme` rewrites the file.

use std::fmt::Write as _;
use std::path::PathBuf;

use super::typography::{self, Family, TextStyle};
use super::{
    Accent, AccentChoice, Density, Mode, Motion, Rgba, Theme, radius, sidebar, size, space,
};

/// Set to rewrite the file instead of checking it.
const UPDATE: &str = "ARCHDUCTOR_UPDATE_IOS_THEME";

fn target() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../ios/ArchcarKit/Sources/ArchcarKit/Theme/Theme.swift")
}

/// Every colour the phone can name, in the order the file lists them.
fn colors(theme: &Theme) -> Vec<(&'static str, Rgba)> {
    let Theme {
        surface,
        text,
        border,
        overlay,
        accent,
        status,
        tint,
        diff,
        syntax,
        code,
        git,
        workspace,
        terminal,
        ..
    } = *theme;
    vec![
        ("surfaceWindow", surface.window),
        ("surfacePanel", surface.panel),
        ("surfaceContent", surface.content),
        ("surfaceRaised", surface.raised),
        ("surfaceOverlay", surface.overlay),
        ("surfaceCode", surface.code),
        ("surfaceMuted", surface.muted),
        ("textHeading", text.heading),
        ("textBody", text.body),
        ("textLabel", text.label),
        ("textFaint", text.faint),
        ("borderHairline", border.hairline),
        ("borderStrong", border.strong),
        ("borderLit", border.lit),
        ("overlayHover", overlay.hover),
        ("overlayHoverSoft", overlay.hover_soft),
        ("overlaySelected", overlay.selected),
        ("overlayScrim", overlay.scrim),
        ("accentFill", accent.fill),
        ("accentOnFill", accent.on_fill),
        ("accentWash", accent.wash),
        ("accentOnWash", accent.on_wash),
        ("accentWashSoft", accent.wash_soft),
        ("accentRing", accent.ring),
        ("accentEdge", accent.edge),
        ("statusSuccess", status.success),
        ("statusWarning", status.warning),
        ("statusError", status.error),
        ("tintPositiveBackground", tint.positive.background),
        ("tintPositiveForeground", tint.positive.foreground),
        ("tintNegativeBackground", tint.negative.background),
        ("tintNegativeForeground", tint.negative.foreground),
        ("tintWarningBackground", tint.warning.background),
        ("tintWarningForeground", tint.warning.foreground),
        ("tintInfoBackground", tint.info.background),
        ("tintInfoForeground", tint.info.foreground),
        ("diffAddedAccent", diff.added.accent),
        ("diffAddedBackground", diff.added.background),
        ("diffAddedForeground", diff.added.foreground),
        ("diffAddedWord", diff.added.word),
        ("diffRemovedAccent", diff.removed.accent),
        ("diffRemovedBackground", diff.removed.background),
        ("diffRemovedForeground", diff.removed.foreground),
        ("diffRemovedWord", diff.removed.word),
        ("diffHeaderBackground", diff.header_background),
        ("diffHunkBackground", diff.hunk_background),
        ("diffHunkForeground", diff.hunk_foreground),
        ("syntaxKeyword", syntax.keyword),
        ("syntaxString", syntax.string),
        ("syntaxNumber", syntax.number),
        ("syntaxFunction", syntax.function),
        ("syntaxTypeName", syntax.type_name),
        ("syntaxComment", syntax.comment),
        ("syntaxPunctuation", syntax.punctuation),
        ("codeForeground", code.foreground),
        ("codeGutter", code.gutter),
        ("codeBorder", code.border),
        ("codeActiveLine", code.active_line),
        ("gitIdle", git.idle),
        ("gitNoPullRequest", git.no_pull_request),
        ("gitLocal", git.local),
        ("gitRunning", git.running),
        ("gitBehind", git.behind),
        ("gitFailing", git.failing),
        ("gitReady", git.ready),
        ("gitMerged", git.merged),
        ("workspaceBlocked", workspace.blocked),
        ("workspaceRunning", workspace.running),
        ("workspaceWorking", workspace.working),
        ("workspaceReview", workspace.review),
        ("workspaceChanges", workspace.changes),
        ("workspaceIdle", workspace.idle),
        ("workspaceArchived", workspace.archived),
        ("terminalBackground", terminal.background),
        ("terminalForeground", terminal.foreground),
        ("terminalCursor", terminal.cursor),
        ("terminalSelection", terminal.selection),
    ]
}

const SPACE: [(&str, f32); 9] = [
    ("hair", space::HAIR),
    ("xs", space::XS),
    ("sm", space::SM),
    ("md", space::MD),
    ("rail", space::RAIL),
    ("lg", space::LG),
    ("xl", space::XL),
    ("page", space::PAGE),
    ("xxl", space::XXL),
];

const RADIUS: [(&str, f32); 5] = [
    ("xs", radius::XS),
    ("sm", radius::SM),
    ("md", radius::MD),
    ("lg", radius::LG),
    ("pill", radius::PILL),
];

const SIDEBAR: [(&str, f32); 4] = [
    ("sectionAbove", sidebar::SECTION_ABOVE),
    ("sectionBelow", sidebar::SECTION_BELOW),
    ("repositoryAbove", sidebar::REPOSITORY_ABOVE),
    ("repositoryBelow", sidebar::REPOSITORY_BELOW),
];

/// The control and chrome sizes the phone draws. Add one here when a screen
/// there needs it.
const SIZE: [(&str, f32); 44] = [
    ("border", size::BORDER),
    ("focusRing", size::FOCUS_RING),
    ("control", size::CONTROL),
    ("iconButton", size::ICON_BUTTON),
    ("icon", size::ICON),
    ("iconSmall", size::ICON_SM),
    ("rowIcon", size::ROW_ICON),
    ("iconLarge", size::ICON_LARGE),
    ("dot", size::DOT),
    ("avatar", size::AVATAR),
    ("titlebar", size::TITLEBAR),
    ("sidebarDefault", size::SIDEBAR_DEFAULT),
    ("sidebarMin", size::SIDEBAR_MIN),
    ("sidebarMax", size::SIDEBAR_MAX),
    ("contentMin", size::CONTENT_MIN),
    ("chatColumn", size::CHAT_COLUMN),
    ("chatMeasure", size::CHAT_MEASURE),
    ("chatMeasureQuiet", size::CHAT_MEASURE_QUIET),
    ("chatBubble", size::CHAT_BUBBLE),
    ("chatEventRow", size::CHAT_EVENT_ROW),
    ("quoteRule", size::QUOTE_RULE),
    ("chatCardIndent", size::CHAT_CARD_INDENT),
    ("chatCardBodyMax", size::CHAT_CARD_BODY_MAX),
    ("chatCardDot", size::CHAT_CARD_DOT),
    ("chatChipMax", size::CHAT_CHIP_MAX),
    ("loaderCell", size::LOADER_CELL),
    ("loaderDot", size::LOADER_DOT),
    ("diffFileHeader", size::DIFF_FILE_HEADER),
    ("chatTabBar", size::CHAT_TAB_BAR),
    ("chatTabMax", size::CHAT_TAB_MAX),
    ("chatTabRule", size::CHAT_TAB_RULE),
    ("paneBar", size::PANE_BAR),
    ("panePanels", size::PANE_PANELS),
    ("dockBar", size::DOCK_BAR),
    ("dock", size::DOCK),
    ("dockTab", size::DOCK_TAB),
    ("dialog", size::DIALOG),
    ("dialogWide", size::DIALOG_WIDE),
    ("treeIndent", size::TREE_INDENT),
    ("readable", size::READABLE),
    ("factName", size::FACT_NAME),
    ("meter", size::METER),
    ("settingsRail", size::SETTINGS_RAIL),
    ("colorChip", size::COLOR_CHIP),
];

fn motion() -> [(&'static str, f32); 5] {
    let motion = Motion::STANDARD;
    [
        ("instant", motion.instant),
        ("fast", motion.fast),
        ("base", motion.base),
        ("slow", motion.slow),
        ("cycle", motion.cycle),
    ]
}

/// `SIDEBAR_SECTION` as Swift spells a name: `sidebarSection`.
fn camel(name: &str) -> String {
    let mut out = String::new();
    for (index, word) in name.split('_').enumerate() {
        let lower = word.to_lowercase();
        let mut letters = lower.chars();
        match letters.next() {
            Some(first) if index > 0 => {
                out.extend(first.to_uppercase());
                out.push_str(letters.as_str());
            }
            _ => out.push_str(&lower),
        }
    }
    out
}

fn color_literal(color: Rgba) -> String {
    let Rgba { r, g, b, a } = color;
    if a >= 1.0 {
        format!("rgb({r}, {g}, {b})")
    } else {
        format!("rgb({r}, {g}, {b}, {a})")
    }
}

fn palette(out: &mut String, name: &str, mode: Mode) {
    let theme = Theme::resolve(
        mode,
        AccentChoice::Preset(Accent::default()),
        Density::default(),
    );
    let _ = writeln!(out, "    public static let {name} = Palette(");
    let colors = colors(&theme);
    for (index, (field, color)) in colors.iter().enumerate() {
        let comma = if index + 1 == colors.len() { "" } else { "," };
        let _ = writeln!(out, "        {field}: {}{comma}", color_literal(*color));
    }
    out.push_str("    )\n");
}

fn scale(out: &mut String, name: &str, about: &str, values: &[(&str, f32)]) {
    let _ = writeln!(out, "\n    /// {about}");
    let _ = writeln!(out, "    public enum {name} {{");
    for (field, value) in values {
        let _ = writeln!(out, "        public static let {field}: Double = {value}");
    }
    out.push_str("    }\n");
}

fn text_style(style: TextStyle) -> String {
    let family = match style.family {
        Family::Sans => "sans",
        Family::Mono => "mono",
        Family::Terminal => "terminal",
    };
    format!(
        "TextStyleToken(family: .{family}, size: {}, weight: {}, lineHeight: {}, tracking: {}, uppercase: {})",
        style.size,
        style.weight.value(),
        style.line_height,
        style.tracking,
        style.uppercase,
    )
}

/// The whole file.
fn render() -> String {
    let mut out = String::from(
        "// Generated from crates/rune-desktop/src/theme by `make ios-theme`.\n\
         // Do not edit by hand: the desktop's tests fail when this file and its\n\
         // tokens differ.\n\
         import Foundation\n\n\
         /// Every colour the app draws with, by role, for one mode.\n\
         public struct Palette: Sendable, Equatable {\n",
    );
    for (field, _) in colors(&Theme::default()) {
        let _ = writeln!(out, "    public let {field}: ColorComponents");
    }
    out.push_str("}\n\npublic enum Theme {\n");
    palette(&mut out, "dark", Mode::Dark);
    out.push('\n');
    palette(&mut out, "light", Mode::Light);

    scale(
        &mut out,
        "Space",
        "Padding, gaps and margins, in points.",
        &SPACE,
    );
    scale(
        &mut out,
        "Radius",
        "Corner radii, by element size.",
        &RADIUS,
    );
    scale(
        &mut out,
        "Sidebar",
        "The room around the sidebar's headings.",
        &SIDEBAR,
    );
    scale(&mut out, "Size", "Controls and chrome.", &SIZE);
    scale(&mut out, "Motion", "Durations, in seconds.", &motion());

    out.push_str("\n    /// Row heights and padding for each density setting.\n");
    out.push_str("    public enum Density {\n");
    for density in Density::ALL {
        let scale = density.scale();
        let _ = writeln!(
            out,
            "        public static let {} = DensityToken(row: {}, navRow: {}, sectionHeader: {}, cardPadding: {})",
            density.name(),
            scale.row,
            scale.nav_row,
            scale.section_header,
            scale.card_padding,
        );
    }
    out.push_str("    }\n");

    out.push_str("\n    /// The type scale, written at the default font size.\n");
    out.push_str("    public enum TypeScale {\n");
    let _ = writeln!(
        out,
        "        public static let baseSize: Double = {}",
        typography::BASE_SIZE
    );
    for (name, style) in typography::ALL {
        let _ = writeln!(
            out,
            "        public static let {} = {}",
            camel(name),
            text_style(style)
        );
    }
    out.push_str("    }\n}\n\n");
    out.push_str(
        "private func rgb(_ red: Double, _ green: Double, _ blue: Double, _ alpha: Double = 1) -> ColorComponents {\n    \
         ColorComponents(red: red / 255, green: green / 255, blue: blue / 255, alpha: alpha)\n\
         }\n",
    );
    out
}

#[test]
fn the_ios_theme_file_is_these_tokens() {
    let wanted = render();
    let path = target();
    if std::env::var_os(UPDATE).is_some() {
        std::fs::write(&path, &wanted).unwrap();
        return;
    }
    let found = std::fs::read_to_string(&path).unwrap_or_default();
    assert!(
        found == wanted,
        "{} is out of date with the theme tokens. Run `make ios-theme` and commit the result.",
        path.display()
    );
}

/// Where the phone keeps the desktop's glyphs: one image set per icon.
fn icons_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../ios/Archductor/Assets.xcassets/Icons")
}

/// The catalog entry that makes a set a tintable vector.
const ICON_CONTENTS: &str = r#"{
  "images" : [
    {
      "filename" : "icon.svg",
      "idiom" : "universal"
    }
  ],
  "info" : {
    "author" : "xcode",
    "version" : 1
  },
  "properties" : {
    "preserves-vector-representation" : true,
    "template-rendering-intent" : "template"
  }
}
"#;

/// The folder's own entry: icons are named `Icons/<id>`.
const ICONS_FOLDER_CONTENTS: &str = r#"{
  "info" : {
    "author" : "xcode",
    "version" : 1
  },
  "properties" : {
    "provides-namespace" : true
  }
}
"#;

/// The desktop names an icon `archductor-<id>`; the phone drops the prefix.
fn icon_id(icon: &rune::Icon) -> &str {
    icon.name.strip_prefix("archductor-").unwrap_or(icon.name)
}

/// One glyph as a standalone file. Xcode's reader has no `currentColor`;
/// the catalog tints the template, so any solid colour does.
fn icon_svg(icon: &rune::Icon) -> String {
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{view}\" height=\"{view}\" viewBox=\"0 0 {view} {view}\">{body}</svg>\n",
        view = icon.view,
        body = icon.body.replace("currentColor", "#000000"),
    )
}

/// Every file the icon folder should hold, by path under it.
fn icon_files() -> Vec<(String, String)> {
    let mut files = vec![("Contents.json".to_owned(), ICONS_FOLDER_CONTENTS.to_owned())];
    for icon in crate::ui::icons::ALL {
        let set = format!("{}.imageset", icon_id(icon));
        files.push((format!("{set}/Contents.json"), ICON_CONTENTS.to_owned()));
        files.push((format!("{set}/icon.svg"), icon_svg(icon)));
    }
    files
}

#[test]
fn the_ios_icons_are_these_glyphs() {
    let dir = icons_dir();
    let files = icon_files();
    if std::env::var_os(UPDATE).is_some() {
        // Rewritten whole, so an icon dropped from the desktop leaves too.
        let _ = std::fs::remove_dir_all(&dir);
        for (path, text) in &files {
            let path = dir.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, text).unwrap();
        }
        return;
    }
    for (path, text) in &files {
        let found = std::fs::read_to_string(dir.join(path)).unwrap_or_default();
        assert!(
            found == *text,
            "ios icon {path} is stale: run `make ios-theme` and commit the result"
        );
    }
    let sets = std::fs::read_dir(&dir).map_or(0, |entries| {
        entries
            .filter_map(Result::ok)
            .filter(|entry| entry.path().is_dir())
            .count()
    });
    assert_eq!(
        sets,
        crate::ui::icons::ALL.len(),
        "the ios icon folder holds a set the desktop no longer has: run `make ios-theme`"
    );
}

#[test]
fn an_icon_is_named_without_the_prefix_and_carries_no_current_colour() {
    let icon = &crate::ui::icons::SEARCH;
    assert_eq!(icon_id(icon), "search");
    let svg = icon_svg(icon);
    assert!(svg.starts_with("<svg xmlns"));
    assert!(svg.contains("viewBox=\"0 0 24 24\""));
    assert!(!svg.contains("currentColor"));
}

#[test]
fn names_are_spelled_the_way_swift_spells_them() {
    assert_eq!(camel("BODY"), "body");
    assert_eq!(camel("SIDEBAR_SECTION"), "sidebarSection");
    assert_eq!(color_literal(Rgba::rgb(15, 15, 17)), "rgb(15, 15, 17)");
    assert_eq!(
        color_literal(Rgba::rgb(255, 255, 255).with_alpha(0.08)),
        "rgb(255, 255, 255, 0.08)"
    );
}
