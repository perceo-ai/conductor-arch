//! Subsequence matching for the sidebar filter and the command palette.

use std::cell::RefCell;
use std::ops::Range;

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

/// Where `query` is in `text`, as ranges of bytes, to mark in a result. The
/// letters together when they are together somewhere, or else the ones
/// [`score`] matched. Empty when `query` is not in `text`.
#[must_use]
pub fn marks(query: &str, text: &str) -> Vec<Range<usize>> {
    let needle: Vec<char> = query.chars().flat_map(char::to_lowercase).collect();
    if needle.is_empty() {
        return Vec::new();
    }
    // Each lower-case letter beside the letter of `text` it came from: one
    // letter can become several.
    let letters: Vec<(char, Range<usize>)> = text
        .char_indices()
        .flat_map(|(at, letter)| {
            let from = at..at + letter.len_utf8();
            letter
                .to_lowercase()
                .map(move |lower| (lower, from.clone()))
        })
        .collect();
    let together = letters
        .windows(needle.len())
        .find(|window| window.iter().map(|(letter, _)| letter).eq(needle.iter()));
    let found: Vec<&Range<usize>> = if let Some(window) = together {
        window.iter().map(|(_, from)| from).collect()
    } else {
        let mut rest = letters.iter();
        let apart: Option<Vec<_>> = needle
            .iter()
            .map(|wanted| {
                rest.find(|(letter, _)| letter == wanted)
                    .map(|(_, from)| from)
            })
            .collect();
        apart.unwrap_or_default()
    };
    let mut marks: Vec<Range<usize>> = Vec::new();
    for from in found {
        match marks.last_mut() {
            Some(last) if last.end >= from.start => last.end = from.end,
            _ => marks.push(from.clone()),
        }
    }
    marks
}

#[cfg(test)]
mod tests {
    use super::{Memo, marks, matches, score};

    /// The marked parts of `text`.
    fn marked<'a>(query: &str, text: &'a str) -> Vec<&'a str> {
        marks(query, text)
            .into_iter()
            .filter_map(|range| text.get(range))
            .collect()
    }

    #[test]
    fn marks_the_letters_that_matched() {
        assert_eq!(
            marked("pay", "Display payments"),
            ["pay"],
            "together if it can"
        );
        assert_eq!(marked("rnf", "rune-foundation"), ["r", "n", "f"]);
        assert_eq!(marked("RUNE", "rune"), ["rune"]);
        assert_eq!(marked("zz", "rune"), Vec::<&str>::new());
        assert_eq!(marked("", "rune"), Vec::<&str>::new());
    }

    #[test]
    fn marks_whole_letters_whatever_their_length() {
        assert_eq!(marked("été", "Un Été ici"), ["Été"]);
        // This capital becomes two characters in lower case.
        assert_eq!(marked("i", "\u{130}x"), ["\u{130}"]);
    }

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
