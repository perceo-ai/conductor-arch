//! Names from the apps this one replaces must not come along: the Electron
//! stylesheet's `lc-` prefix, comments about matching the GTK app, and the
//! Electron component names the screens were ported from. A comment that
//! cites one sends the reader to code that is going away.
//! See the WP-30 section of `docs/rune/PARITY.md`.

use crate::support::{report, sources};

/// Lower case, because the check ignores case.
const OLD_NAMES: &[(&str, &str)] = &[
    ("--lc-", "an Electron stylesheet variable"),
    (".lc-", "an Electron stylesheet class"),
    ("\"lc-", "an Electron stylesheet class"),
    ("gtk parity", "the removed GTK app"),
    ("commandcenter", "the Electron dashboard component"),
    ("command_center", "the Electron dashboard component"),
    ("workspacetabs", "the Electron tab strip component"),
    ("workspace_tabs", "the Electron tab strip component"),
];

#[test]
fn no_name_from_the_old_apps_is_left() {
    let mut found = Vec::new();
    for source in sources() {
        for (index, line) in source.text.lines().enumerate() {
            let lower = line.to_lowercase();
            for (needle, what) in OLD_NAMES {
                if lower.contains(needle) {
                    found.push(format!(
                        "  {}:{}: {what} ({needle:?}): {}",
                        source.path,
                        index + 1,
                        line.trim()
                    ));
                }
            }
        }
    }
    report(
        "A name from the Electron or GTK app. Say what the thing is instead.",
        &found,
    );
}
