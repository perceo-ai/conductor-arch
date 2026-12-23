//! UI copy is sentence case: capitals start a sentence or name a product.
//! See `docs/rune/QUALITY.md`, "UI copy".

use crate::support::{crate_root, report};
use regex::Regex;

/// Proper nouns and product names: the only words that keep a capital in
/// the middle of a sentence. Extend it when the product gains a name.
const PROPER_NOUNS: &[&str] = &[
    "Archductor",
    "Archductors",
    "Archductor's",
    "Claude",
    "Codex",
    "GitHub",
    "Linear",
    "MCP",
    "QR",
    "Linux",
    "SSH",
    "Tailscale",
];

/// An example of something a person types, shown as a placeholder or used
/// as a file's name: a path, a branch, a slug. It is one word with `/`, `-`
/// or `.` inside it, and is written the way it would be typed.
fn is_a_typed_example(copy: &str) -> bool {
    let inside = copy.trim_matches(['/', '-', '.']);
    !copy.contains(char::is_whitespace) && inside.contains(['/', '-', '.'])
}

fn breaks_sentence_case(copy: &str) -> Option<String> {
    if is_a_typed_example(copy) {
        return None;
    }
    let mut starts_sentence = true;
    for word in copy.split_whitespace() {
        let letters = word.trim_matches(|c: char| !c.is_alphanumeric() && c != '\'');
        let capital = letters.chars().next().is_some_and(char::is_uppercase);
        if starts_sentence && !capital && letters.chars().next().is_some_and(char::is_alphabetic) {
            return Some(format!("{word:?} should start with a capital"));
        }
        if !starts_sentence && capital && !PROPER_NOUNS.contains(&letters) {
            return Some(format!("{word:?} is capitalised mid-sentence"));
        }
        starts_sentence = word.ends_with(['.', '!', '?', ':']);
    }
    None
}

#[test]
fn every_string_constant_is_sentence_case() {
    // `strings.rs` and every screen's own file under `src/strings/`.
    let mut source = std::fs::read_to_string(crate_root().join("src/strings.rs")).unwrap();
    for entry in std::fs::read_dir(crate_root().join("src/strings")).unwrap() {
        source.push_str(&std::fs::read_to_string(entry.unwrap().path()).unwrap());
    }
    let constant = Regex::new(r#"pub const (\w+): &str\s*=\s*"((?:[^"\\]|\\.)*)""#).unwrap();
    let mut found = Vec::new();
    let mut checked = 0;
    for captures in constant.captures_iter(&source) {
        checked += 1;
        if let Some(problem) = breaks_sentence_case(&captures[2]) {
            found.push(format!(
                "  {} = {:?}: {problem}",
                &captures[1], &captures[2]
            ));
        }
    }
    assert!(
        checked > 20,
        "the pattern no longer matches strings.rs ({checked} constants)"
    );
    report("UI copy that is not sentence case.", &found);
}

#[test]
fn the_check_knows_sentence_case_from_title_case() {
    assert!(breaks_sentence_case("New workspace").is_none());
    assert!(breaks_sentence_case("No Archductors yet").is_none());
    assert!(breaks_sentence_case("Saved. Try again").is_none());
    assert!(breaks_sentence_case("New Workspace").is_some());
    assert!(breaks_sentence_case("add repository").is_some());
}

#[test]
fn an_example_of_what_to_type_is_written_as_typed() {
    assert!(breaks_sentence_case("/home/you/code").is_none());
    assert!(breaks_sentence_case("you/auth-refactor").is_none());
    assert!(breaks_sentence_case("pasted-image.png").is_none());
    // One plain word, a sentence, and a word that only ends in a mark are
    // still copy.
    assert!(breaks_sentence_case("repository").is_some());
    assert!(breaks_sentence_case("add a-b now").is_some());
    assert!(breaks_sentence_case("saving...").is_some());
}
