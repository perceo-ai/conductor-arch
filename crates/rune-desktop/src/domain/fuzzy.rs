//! Subsequence matching for the sidebar filter and the command palette.

/// Whether every character of `query` appears in `text`, in order, ignoring
/// case. An empty query matches everything.
#[must_use]
pub fn matches(query: &str, text: &str) -> bool {
    score(query, text).is_some()
}

/// A rank for a match, lower is better: earlier and more contiguous matches
/// win, then shorter text. `None` when `query` is not a subsequence of `text`.
#[must_use]
pub fn score(query: &str, text: &str) -> Option<u32> {
    // Walks `text` once and keeps nothing: the palette and the composer score
    // every path of a workspace on every letter typed.
    let mut haystack = text.chars().flat_map(char::to_lowercase);
    let mut length = 0_usize;
    let mut last_hit: Option<usize> = None;
    let mut gaps = 0_usize;
    let mut needles = 0_usize;
    for needle in query.chars().flat_map(char::to_lowercase) {
        needles += 1;
        let skipped = haystack.position(|c| c == needle)?;
        let found = length + skipped;
        gaps += skipped;
        if last_hit.is_some_and(|hit| found != hit + 1) {
            gaps += 1;
        }
        last_hit = Some(found);
        length = found + 1;
    }
    length += haystack.count();
    // Gaps dominate; unmatched length only breaks ties.
    let rank = gaps * 1000 + length.saturating_sub(needles);
    Some(u32::try_from(rank).unwrap_or(u32::MAX))
}

#[cfg(test)]
mod tests {
    use super::{matches, score};

    #[test]
    fn subsequences_match_in_order_only() {
        assert!(matches("rnf", "rune-foundation"));
        assert!(matches("RUNE", "rune-foundation"));
        assert!(!matches("fnr", "rune-foundation"));
        assert!(matches("", "anything"));
        assert!(!matches("x", ""));
    }

    #[test]
    fn contiguous_and_earlier_matches_rank_first() {
        assert!(score("rune", "rune-foundation") < score("rune", "r-u-n-e"));
        assert!(score("fo", "foundation") < score("fo", "rune-foundation"));
        assert!(score("abc", "abc") < score("abc", "abcdef"));
    }
}
