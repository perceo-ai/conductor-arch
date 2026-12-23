//! `icons::ALL` is written by hand next to the icons it lists, so an icon
//! can be added without it. The gallery and the icon tests only see what
//! is in the list.

use regex::Regex;

use crate::support::{crate_root, report};

#[test]
fn every_icon_is_in_the_list_once_and_in_name_order() {
    let source = std::fs::read_to_string(crate_root().join("src/ui/icons.rs")).unwrap();
    let (declarations, list) = source
        .split_once("pub static ALL")
        .expect("src/ui/icons.rs has no `pub static ALL`");
    let declared: Vec<&str> =
        Regex::new(r"outline!\(\s*(?:(?:///[^\n]*|#\[[^\]]*\])\s*)*([A-Z][A-Z0-9_]*)\s*,")
            .unwrap()
            .captures_iter(declarations)
            .map(|found| found.get(1).unwrap().as_str())
            .collect();
    let listed: Vec<&str> = Regex::new(r"&([A-Z][A-Z0-9_]*)\s*,")
        .unwrap()
        .captures_iter(list)
        .map(|found| found.get(1).unwrap().as_str())
        .collect();
    assert!(
        declared.len() > 20,
        "the pattern no longer matches icons.rs ({} icons)",
        declared.len()
    );

    let mut found: Vec<String> = declared
        .iter()
        .filter(|name| !listed.contains(name))
        .map(|name| format!("  {name} is not in icons::ALL"))
        .collect();
    found.extend(
        listed
            .iter()
            .filter(|name| !declared.contains(name))
            .map(|name| format!("  {name} is in icons::ALL but is not an icon above it")),
    );
    found.extend(
        listed
            .windows(2)
            .filter(|pair| pair[0] >= pair[1])
            .map(|pair| format!("  {} comes after {} in icons::ALL", pair[1], pair[0])),
    );
    report(
        "icons::ALL must list every icon once, in name order.",
        &found,
    );
}
