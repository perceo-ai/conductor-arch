//! Enforces `docs/rune/QUALITY.md` by reading the source: design values come
//! from the theme, data is typed, copy lives in `strings.rs`, and a TODO
//! names its issue.

use crate::support::{report, sources};
use regex::Regex;

/// Scan every code line of the files `include` accepts with `pattern`;
/// `allow` can excuse a match.
fn offences(
    pattern: &str,
    include: impl Fn(&crate::support::Source) -> bool,
    allow: impl Fn(&str, &regex::Captures<'_>) -> bool,
) -> Vec<String> {
    let pattern = Regex::new(pattern).unwrap();
    let mut found = Vec::new();
    for source in sources().iter().filter(|source| include(source)) {
        for (number, line) in &source.code {
            for captures in pattern.captures_iter(line) {
                if !allow(line, &captures) {
                    found.push(format!("  {}:{number}: {}", source.path, line.trim()));
                }
            }
        }
    }
    found
}

#[test]
fn colours_are_only_spelled_in_the_theme() {
    let found = offences(
        concat!(
            r##""#[0-9a-fA-F]{3,8}""##,
            r"|\brgba?\(",
            r"|Rgba::(rgb|translucent)\(",
            r"|Color::(srgb|srgba|srgb_u8|srgba_u8)\(",
            r"|\b(hex|oklch)\(",
        ),
        |source| !source.is_under("src/theme/"),
        |_, _| false,
    );
    report(
        "Colour literal outside src/theme/. Use a Theme field, or add a token.",
        &found,
    );
}

#[test]
fn sizes_are_tokens_not_numbers() {
    let methods = [
        "w",
        "h",
        "size",
        "gap",
        "gaps",
        "padding",
        "px",
        "py",
        "pt",
        "pb",
        "pl",
        "pr",
        "mx",
        "my",
        "mt",
        "mb",
        "ml",
        "mr",
        "radius",
        "min_w",
        "max_w",
        "min_h",
        "max_h",
        "height",
        "width",
        "border",
        "opacity",
        "shadow",
        "tracking",
        "lh",
        "frame_inset",
        "inset",
        "header_gap",
        "row_gap",
        "header_padding",
        "row_height",
        "blur",
        "focus_ring",
    ];
    let found = offences(
        &format!(r"\.({})\(\s*(-?\d+(?:\.\d+)?)", methods.join("|")),
        |source| {
            !source.is_under("src/theme/")
                && !source.is_under("src/ui/")
                && !source.is_under("src/testing/")
        },
        |_, captures| matches!(&captures[2], "0" | "0.0" | "1" | "1.0"),
    );
    let styles = offences(
        r"TextStyle::new\(",
        |source| !source.is_under("src/theme/"),
        |_, _| false,
    );
    report(
        "Raw size, spacing, radius or font value. Use theme::{space, size, radius, typography}.",
        &[found, styles].concat(),
    );
}

#[test]
fn json_values_stay_at_the_edge() {
    let found = offences(
        r"serde_json::Value|rune_json::Value",
        |source| {
            !source.is_under("src/daemon/")
                && !source.is_under("src/settings/")
                && source.path != "src/testing/tree.rs"
                // Builds core's own record for a test, and that record has
                // a raw field to fill.
                && source.path != "src/testing/chat.rs"
        },
        |_, _| false,
    );
    report(
        "Untyped JSON outside src/daemon/ and src/settings/. Parse into a struct or enum.",
        &found,
    );
}

#[test]
fn copy_lives_in_the_strings_module() {
    let found = offences(
        r#""(?:[^"\\]|\\.)*""#,
        |source| {
            (source.is_under("src/screens/")
                || source.is_under("src/shell/")
                || source.is_under("src/ui/"))
                && source.path != "src/ui/icons.rs"
        },
        |line, captures| {
            let before = captures
                .get(0)
                .and_then(|literal| line.get(..literal.start()))
                .unwrap_or_default()
                .trim_end();
            let is_key = before.ends_with(".key(") || before.ends_with(".key(format!(");
            // A separator or a space has no words in it to move.
            let has_words = captures[0].chars().any(char::is_alphabetic);
            !captures[0].contains(' ') || !has_words || is_key
        },
    );
    report(
        "User-facing text in a view. Move it to src/strings.rs.",
        &found,
    );
}

#[test]
fn todos_name_their_issue() {
    let pattern = Regex::new(r"\b(TODO|FIXME)\b(\([A-Z]+-\d+\))?").unwrap();
    let mut found = Vec::new();
    for source in sources() {
        for (index, line) in source.text.lines().enumerate() {
            for captures in pattern.captures_iter(line) {
                if captures.get(2).is_none() {
                    found.push(format!("  {}:{}: {}", source.path, index + 1, line.trim()));
                }
            }
        }
    }
    report(
        "TODO without an issue key. Write TODO(PER-123): ...",
        &found,
    );
}
