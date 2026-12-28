use std::collections::BTreeMap;
use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};

use archductor_core::text_search::TextSearchQuery;
use rune::TextEdit;

use crate::domain::text_search::Found;
use crate::state::Deadline;

/// How to look for the text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    MatchCase,
    WholeWord,
    Expression,
}

impl Choice {
    pub const ALL: [Self; 3] = [Self::MatchCase, Self::WholeWord, Self::Expression];
}

/// One workspace's search.
#[derive(Default)]
pub struct Search {
    pub text: TextEdit,
    /// Which files to look in: part of a path, or a pattern.
    pub files: TextEdit,
    pub match_case: bool,
    pub whole_word: bool,
    pub expression: bool,
    /// What was typed is searched for when this ends.
    pub(super) typing: Deadline,
    /// The search under way, by number. An answer to any other is about
    /// something no longer asked.
    pub(super) running: Option<u64>,
    /// What the last search was for.
    pub(super) asked: Option<TextSearchQuery>,
    /// What it found, or why it found nothing. The answer before stays until
    /// the next one is here.
    pub found: Option<Result<Found, String>>,
    /// Counts answers, so the list knows when its rows are new ones.
    pub(super) version: u64,
    /// The line the arrow keys are on.
    pub cursor: usize,
}

impl Search {
    /// What the fields ask for. Nothing, while there is nothing to look for.
    pub(super) fn query(&self) -> Option<TextSearchQuery> {
        let files = self.files.text.trim();
        (!self.text.text.is_empty()).then(|| TextSearchQuery {
            text: self.text.text.clone(),
            match_case: self.match_case,
            whole_word: self.whole_word,
            regex: self.expression,
            path_filter: (!files.is_empty()).then(|| files.to_owned()),
        })
    }

    #[must_use]
    pub const fn has(&self, choice: Choice) -> bool {
        match choice {
            Choice::MatchCase => self.match_case,
            Choice::WholeWord => self.whole_word,
            Choice::Expression => self.expression,
        }
    }

    pub(super) const fn toggle(&mut self, choice: Choice) {
        let on = match choice {
            Choice::MatchCase => &mut self.match_case,
            Choice::WholeWord => &mut self.whole_word,
            Choice::Expression => &mut self.expression,
        };
        *on = !*on;
    }

    /// Whether there is text to look for, and so results in place of the
    /// tree.
    #[must_use]
    pub const fn is_open(&self) -> bool {
        !self.text.text.is_empty()
    }

    #[must_use]
    pub const fn is_searching(&self) -> bool {
        self.running.is_some()
    }

    /// The lines on show.
    #[must_use]
    pub fn listed(&self) -> Option<&Found> {
        self.found.as_ref()?.as_ref().ok()
    }
}

pub struct State {
    searches: BTreeMap<String, Search>,
    /// What a workspace that was never searched reads as.
    blank: Search,
    /// Searches asked for so far.
    asked: u64,
    /// Names this window to the service: its newer search stops its older
    /// one, and no other window's.
    pub(super) place: String,
}

impl Default for State {
    fn default() -> Self {
        // The standard library seeds each `RandomState` from the OS.
        let random = RandomState::new().build_hasher().finish();
        Self {
            searches: BTreeMap::new(),
            blank: Search::default(),
            asked: 0,
            place: format!("desktop-{random:016x}"),
        }
    }
}

impl State {
    #[must_use]
    pub fn of(&self, workspace: &str) -> &Search {
        self.searches.get(workspace).unwrap_or(&self.blank)
    }

    pub(super) fn of_mut(&mut self, workspace: &str) -> &mut Search {
        self.searches.entry(workspace.to_owned()).or_default()
    }

    pub(super) fn next_number(&mut self) -> u64 {
        self.asked += 1;
        self.asked
    }

    /// The search numbered `number`, if it is still wanted.
    pub(super) fn running(&mut self, number: u64) -> Option<&mut Search> {
        self.searches
            .values_mut()
            .find(|search| search.running == Some(number))
    }

    pub(in crate::screens::workspace) fn rename(&mut self, from: &str, to: &str) {
        if let Some(search) = self.searches.remove(from) {
            self.searches.insert(to.to_owned(), search);
        }
    }
}
