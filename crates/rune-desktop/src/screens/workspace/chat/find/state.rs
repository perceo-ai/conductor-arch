//! What a chat remembers about its find bar. Lives in each
//! [`Chat`](super::super::Chat), as `find`.

use std::sync::Arc;

use rune::TextEdit;

use crate::domain::chat::search::{Index, Match};
use crate::domain::chat::tunables::FIND_RESCAN;
use crate::state::Deadline;

/// A row inside a card that has to be scrolled to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Bring {
    /// The row's element key.
    pub row: String,
    /// The card has been drawn since this was asked for.
    pub drawn: bool,
}

// Four flags that change on their own: none of them rules another out.
#[allow(clippy::struct_excessive_bools)]
#[derive(Default)]
pub struct State {
    pub open: bool,
    pub query: TextEdit,
    /// The query `matches` are for.
    pub(super) searched: String,
    pub(super) matches: Vec<Match>,
    /// Which of `matches` the reader is on.
    pub(super) current: Option<usize>,
    /// The id of the row of the match the reader is on.
    pub(super) current_row: Option<String>,
    /// The ids from that row down to the row that matched.
    pub(super) current_path: Vec<String>,
    /// A nested row to bring into view once its card is drawn open.
    pub(super) bring: Option<Bring>,
    /// The chat's whole history, as last read. Dropped when the bar closes.
    pub(super) index: Option<Arc<Index>>,
    /// The chat has changed since `index` was read.
    pub(super) stale: bool,
    /// A search is running off the UI thread.
    pub(super) searching: bool,
    /// The wait between the last keystroke and the search.
    pub(super) typing: Deadline,
    /// The wait before a changed chat is read again.
    pub(super) rescan: Deadline,
    /// A match whose row is older than the rows held: jump there once it
    /// has been read.
    pub(super) awaiting_row: Option<String>,
    /// The row the reader was on when the bar closed. It keeps the keyboard
    /// until the bar opens again.
    pub(super) landed: Option<String>,
    /// Why the last search did not run.
    pub failed: Option<String>,
    /// Say the match on show aloud on the next frame.
    pub(super) announce: bool,
}

impl std::fmt::Debug for State {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("State")
            .field("open", &self.open)
            .field("query", &self.query.text)
            .field("matches", &self.matches.len())
            .field("current", &self.current)
            .field("searching", &self.searching)
            .finish_non_exhaustive()
    }
}

impl State {
    /// The daemon announced that the chat's rows changed: what was indexed
    /// is behind. With the bar open, read it again before long.
    pub fn rows_changed(&mut self) {
        if self.index.is_some() {
            self.stale = true;
            self.rescan.set_once(FIND_RESCAN);
        }
    }

    /// The reader's place among the matches, and how many there are.
    #[must_use]
    pub const fn place(&self) -> (Option<usize>, usize) {
        (self.current, self.matches.len())
    }

    /// A search is running, or older rows are being read to reach a match.
    #[must_use]
    pub const fn is_searching(&self) -> bool {
        self.searching || self.awaiting_row.is_some() || self.typing.is_set()
    }

    /// Whether the row with this id holds the match the reader is on.
    #[must_use]
    pub fn is_current(&self, row_id: &str) -> bool {
        self.open && self.current_row.as_deref() == Some(row_id)
    }

    /// Whether the row with this id is where the reader left the bar.
    #[must_use]
    pub fn is_landing(&self, row_id: &str) -> bool {
        self.landed.as_deref() == Some(row_id)
    }

    /// A little of the text around the match the reader is on.
    #[must_use]
    pub fn snippet(&self) -> Option<String> {
        let index = self.index.as_ref()?;
        let found = *self.matches.get(self.current?)?;
        Some(index.snippet(found, &self.searched)).filter(|snippet| !snippet.is_empty())
    }
}
