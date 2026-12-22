//! Every built screen ships with tests that render it and dump its tree.
//! Placeholders (a `placeholder_screen!` call) are exempt until they are
//! built. See `docs/rune/QUALITY.md`, "Tests".

use std::fs;

use crate::support::{crate_root, report};

#[test]
fn every_built_screen_renders_a_snapshot_and_dumps_a_tree() {
    let screens = crate_root().join("src/screens");
    let mut found = Vec::new();
    let mut built = 0;
    for entry in fs::read_dir(&screens).unwrap() {
        let folder = entry.unwrap().path();
        if !folder.is_dir() {
            continue;
        }
        let name = folder.file_name().unwrap().to_string_lossy().into_owned();
        let registration = fs::read_to_string(folder.join("mod.rs")).unwrap_or_default();
        if registration.contains("placeholder_screen!") {
            continue;
        }
        built += 1;
        let tests = fs::read_to_string(folder.join("tests.rs")).unwrap_or_default();
        if !registration.contains("mod tests;") {
            found.push(format!(
                "  src/screens/{name}/mod.rs: no `#[cfg(test)] mod tests;`"
            ));
        }
        for (call, what) in [
            (".snapshot(", "a PNG snapshot"),
            (".dump_tree(", "a tree dump"),
        ] {
            if !tests.contains(call) {
                found.push(format!(
                    "  src/screens/{name}/tests.rs: no {what} ({call}..))"
                ));
            }
        }
        if !tests.contains(".assert_accessible()") {
            found.push(format!(
                "  src/screens/{name}/tests.rs: no assert_accessible()"
            ));
        }
    }
    report("A screen is missing its headless tests.", &found);
    // Guards the check itself: if the folder layout changes, say so.
    assert!(
        screens.join("mod.rs").exists(),
        "src/screens/mod.rs moved; built screens: {built}"
    );
}
