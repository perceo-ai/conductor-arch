//! Presentation of daemon names.

/// A workspace's display name: `rune-foundation` reads as `Rune Foundation`.
/// The stored name stays the identifier; this is only how it is shown.
#[must_use]
pub fn workspace_title(name: &str) -> String {
    let mut title = String::with_capacity(name.len());
    for part in name.split(['-', '_']).filter(|part| !part.is_empty()) {
        if !title.is_empty() {
            title.push(' ');
        }
        let mut chars = part.chars();
        if let Some(first) = chars.next() {
            title.extend(first.to_uppercase());
            title.push_str(chars.as_str());
        }
    }
    title
}

/// The capital a project's fallback avatar shows.
#[must_use]
pub fn monogram(name: &str) -> String {
    name.chars()
        .find(|c| c.is_alphanumeric())
        .map_or_else(|| "?".to_owned(), |c| c.to_uppercase().collect())
}

/// The last part of a path: `src/a.rs` is `a.rs`. Both separators count,
/// and a trailing one is ignored.
#[must_use]
pub fn base_name(path: &str) -> &str {
    path.rsplit(['/', '\\'])
        .find(|part| !part.is_empty())
        .unwrap_or(path)
}

#[cfg(test)]
mod tests {
    use super::{monogram, workspace_title};

    #[test]
    fn separators_become_spaces_and_words_are_capitalised() {
        assert_eq!(workspace_title("rune-foundation"), "Rune Foundation");
        assert_eq!(workspace_title("fix_login--flow"), "Fix Login Flow");
        assert_eq!(workspace_title("helix"), "Helix");
        assert_eq!(workspace_title(""), "");
    }

    #[test]
    fn monogram_is_the_first_letter_or_a_question_mark() {
        assert_eq!(monogram("conductor-arch"), "C");
        assert_eq!(monogram("@archductors"), "A");
        assert_eq!(monogram("--"), "?");
    }
}
