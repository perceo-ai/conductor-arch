//! Find in chat: searching a chat's whole stored history.
//!
//! The timeline holds only the newest rows, so a search of what is on
//! screen would miss most of a long chat. An [`Index`] is built from the
//! chat's whole projection instead, off the UI thread, and searched there
//! too. A [`Match`] names the top-level row to scroll to, and how far from
//! the end that row is, so the timeline knows how many rows to ask for
//! before it can go there. It also names the rows on the way down to the one
//! that matched, so the cards that hide it can be opened.
//!
//! One match per row, not per occurrence: the unit a reader steps through
//! is the message, and an answer that says a word nine times should not
//! cost nine presses of "next".

use std::collections::{HashMap, HashSet};

use archductor_core::archcar::protocol::ArchcarProjectionItem;

use super::row::Row;
use super::timeline::Timeline;

/// Characters of context kept either side of a hit in a snippet.
pub const SNIPPET_CONTEXT: usize = 48;

/// A top-level row of the chat.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Top {
    id: String,
    /// The daemon's top-level rows from this one to the newest, this one
    /// included: how many rows a read must ask for to hold it.
    from_end: usize,
}

/// The searchable text of one row, nested rows included as their own entry.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Entry {
    top: usize,
    /// The ids from the top-level row down to the row itself.
    path: Vec<String>,
    /// Title and body on one line.
    text: String,
    /// How much of `folded` is the title, in bytes.
    title: usize,
    /// `text` in lower case, which is what is searched.
    folded: String,
}

/// Every row of a chat that the timeline can show, ready to search.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Index {
    tops: Vec<Top>,
    entries: Vec<Entry>,
    by_id: HashMap<String, usize>,
}

/// One row whose text holds the query.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Match {
    top: usize,
    entry: usize,
}

impl Index {
    /// Index a whole projection. `plan` is the text of a plan waiting for
    /// approval: the answer it was lifted from is not a row, so it is not
    /// searched either.
    #[must_use]
    pub fn build(items: Vec<ArchcarProjectionItem>, plan: Option<&str>) -> Self {
        let ids: HashSet<&str> = items.iter().map(|item| item.id.as_str()).collect();
        // The daemon counts a row as top-level when its parent is not in
        // the list; `limit` on a read counts the same way.
        let order: Vec<String> = items
            .iter()
            .filter(|item| {
                item.parent_id
                    .as_deref()
                    .is_none_or(|parent| parent == item.id || !ids.contains(parent))
            })
            .map(|item| item.id.clone())
            .collect();
        let total = order.len();
        let from_end: HashMap<String, usize> = order
            .into_iter()
            .enumerate()
            .map(|(index, id)| (id, total - index))
            .collect();

        let mut index = Self::default();
        for row in Timeline::build(items, plan).rows {
            let top = index.tops.len();
            index.by_id.insert(row.id.clone(), top);
            index.tops.push(Top {
                from_end: from_end.get(&row.id).copied().unwrap_or(total),
                id: row.id.clone(),
            });
            index.add(top, &[], &row);
        }
        index
    }

    fn add(&mut self, top: usize, above: &[String], row: &Row) {
        let path: Vec<String> = above.iter().chain([&row.id]).cloned().collect();
        let text = searchable(&row.title, &row.body);
        if !text.is_empty() {
            self.entries.push(Entry {
                top,
                path: path.clone(),
                title: searchable(&row.title, "").to_lowercase().len(),
                folded: text.to_lowercase(),
                text,
            });
        }
        for child in &row.children {
            self.add(top, &path, child);
        }
    }

    /// How many top-level rows are indexed.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.tops.len()
    }

    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.tops.is_empty()
    }

    /// Every row holding `query`, oldest first. Case is ignored. An empty
    /// query matches nothing.
    #[must_use]
    pub fn search(&self, query: &str) -> Vec<Match> {
        let needle = query.trim().to_lowercase();
        if needle.is_empty() {
            return Vec::new();
        }
        self.entries
            .iter()
            .enumerate()
            .filter(|(_, entry)| entry.folded.contains(&needle))
            .map(|(index, entry)| Match {
                top: entry.top,
                entry: index,
            })
            .collect()
    }

    /// The id of the top-level row to scroll to for `found`.
    #[must_use]
    pub fn row_id(&self, found: Match) -> Option<&str> {
        self.tops.get(found.top).map(|top| top.id.as_str())
    }

    /// The ids of the rows from the top-level one down to the row that
    /// matched, which is the last.
    #[must_use]
    pub fn path(&self, found: Match) -> &[String] {
        self.entries
            .get(found.entry)
            .map_or(&[], |entry| &entry.path)
    }

    /// Whether `query` is only in the body of the row that matched, which a
    /// closed card does not show.
    #[must_use]
    pub fn in_body(&self, found: Match, query: &str) -> bool {
        let needle = query.trim().to_lowercase();
        self.entries.get(found.entry).is_some_and(|entry| {
            entry
                .folded
                .find(&needle)
                .is_some_and(|at| at + needle.len() > entry.title)
        })
    }

    /// How many of the chat's newest top-level rows must be held for the
    /// row of `found` to be among them.
    #[must_use]
    pub fn rows_needed(&self, found: Match) -> usize {
        self.tops.get(found.top).map_or(0, |top| top.from_end)
    }

    /// A little of the matched text, centred on where `query` is.
    #[must_use]
    pub fn snippet(&self, found: Match, query: &str) -> String {
        let Some(entry) = self.entries.get(found.entry) else {
            return String::new();
        };
        let needle = query.trim().to_lowercase();
        let Some(at) = entry.folded.find(&needle) else {
            return String::new();
        };
        // Counted in characters: lower-casing can change a character's
        // length in bytes, and a byte offset could land inside one.
        let before = entry
            .folded
            .get(..at)
            .map_or(0, |head| head.chars().count());
        let length = needle.chars().count();
        let from = before.saturating_sub(SNIPPET_CONTEXT);
        let kept = before - from + length + SNIPPET_CONTEXT;
        let total = entry.text.chars().count();
        let middle: String = entry.text.chars().skip(from).take(kept).collect();
        let head = if from > 0 { "…" } else { "" };
        let tail = if from + kept < total { "…" } else { "" };
        format!("{head}{middle}{tail}")
    }

    /// The first match at or after the row with id `reading`, so a search
    /// carries on from where the reader is and not from the start of the
    /// chat. The last match when every one is earlier.
    #[must_use]
    pub fn nearest(&self, matches: &[Match], reading: Option<&str>) -> Option<usize> {
        let last = matches.len().checked_sub(1)?;
        let Some(from) = reading.and_then(|id| self.by_id.get(id)) else {
            return Some(last);
        };
        Some(
            matches
                .iter()
                .position(|found| found.top >= *from)
                .unwrap_or(last),
        )
    }

    /// Where `held`, a match from an earlier search of an earlier index, is
    /// among `matches`, given as its path: the same row by id, or else
    /// another in the same top-level row.
    #[must_use]
    pub fn position_of(&self, matches: &[Match], held: &[String]) -> Option<usize> {
        let top = *self.by_id.get(held.first()?)?;
        let same = matches.iter().position(|found| self.path(*found) == held);
        same.or_else(|| matches.iter().position(|found| found.top == top))
    }
}

/// A row's title (a command, a path) and body on one line.
fn searchable(title: &str, body: &str) -> String {
    title
        .split_whitespace()
        .chain(body.split_whitespace())
        .collect::<Vec<_>>()
        .join(" ")
}

/// One step from `current` among `total` matches, forward or back, wrapping
/// at both ends. `None` when there are no matches.
#[must_use]
pub fn step(current: Option<usize>, total: usize, forward: bool) -> Option<usize> {
    if total == 0 {
        return None;
    }
    Some(match (current, forward) {
        (None, true) => 0,
        (None, false) => total - 1,
        (Some(current), true) => (current + 1) % total,
        (Some(current), false) => (current + total - 1) % total,
    })
}

#[cfg(test)]
#[path = "search_tests.rs"]
mod tests;
