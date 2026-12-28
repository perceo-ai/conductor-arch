//! Subsequence matching for the sidebar filter and the command palette.

use std::cell::RefCell;

/// The answer to the last query. A menu is drawn many times for each letter
/// typed, and searching a long list for every frame would hold them all up.
/// Kept beside the list it was found in, and cleared with it.
#[derive(Debug, Clone)]
pub struct Memo<T>(RefCell<Option<(String, T)>>);

impl<T> Default for Memo<T> {
    fn default() -> Self {
        Self(RefCell::new(None))
    }
}

impl<T: Clone> Memo<T> {
    /// What `find` found for `query`, looked for only if the query is new.
    pub fn get(&self, query: &str, find: impl FnOnce() -> T) -> T {
        if let Ok(last) = self.0.try_borrow()
            && let Some((asked, found)) = &*last
            && asked == query
        {
            return found.clone();
        }
        let found = find();
        if let Ok(mut last) = self.0.try_borrow_mut() {
            *last = Some((query.to_owned(), found.clone()));
        }
        found
    }
}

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
    use super::{Memo, matches, score};

    #[test]
    fn a_memo_looks_again_only_for_another_query() {
        let memo = Memo::default();
        let looked = std::cell::Cell::new(0);
        let get = |query: &str| {
            memo.get(query, || {
                looked.set(looked.get() + 1);
                query.len()
            })
        };
        assert_eq!((get("ab"), get("ab"), looked.get()), (2, 2, 1));
        assert_eq!((get("abc"), looked.get()), (3, 2));
        assert_eq!(
            (get("ab"), looked.get()),
            (2, 3),
            "only the last one is kept"
        );
    }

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
