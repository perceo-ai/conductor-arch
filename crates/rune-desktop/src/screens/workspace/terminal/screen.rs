//! What a terminal shows: the screen the daemon last reported, and the
//! lines that scrolled off it.
//!
//! The daemon runs the emulator and sends the visible screen as plain text,
//! whole, each time it changes. There is no byte stream to keep a history
//! from, so history is recovered here: when a new screen is the old one
//! shifted up, the lines that left the top are kept.

use std::collections::VecDeque;

/// How many lines of the old screen must reappear, shifted, before the change
/// counts as a scroll. One matching line is too easily a coincidence.
const MIN_OVERLAP: usize = 2;

/// What one [`Screen::apply`] did to the rows. Every row that was kept is
/// still in order, so this is all a drawing of the old rows needs to become
/// a drawing of the new ones without starting again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Applied {
    /// How many of the oldest rows were dropped to stay within the limit.
    pub dropped: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Screen {
    /// Lines that scrolled off the top, oldest first.
    history: VecDeque<String>,
    /// The visible screen, top to bottom, without trailing blank lines.
    lines: Vec<String>,
    /// The most history to keep.
    limit: usize,
}

impl Screen {
    #[must_use]
    pub const fn new(limit: usize) -> Self {
        Self {
            history: VecDeque::new(),
            lines: Vec::new(),
            limit,
        }
    }

    /// Replace the visible screen with `snapshot`, keeping what scrolled off.
    /// Returns what that did to the rows, or `None` when nothing changed.
    pub fn apply(&mut self, snapshot: &str) -> Option<Applied> {
        let mut next: Vec<String> = snapshot.lines().map(str::to_owned).collect();
        while next.last().is_some_and(|line| line.trim().is_empty()) {
            next.pop();
        }
        if next == self.lines {
            return None;
        }
        let scrolled = scrolled_off(&self.lines, &next);
        self.history.extend(self.lines.drain(..scrolled));
        let dropped = self.history.len().saturating_sub(self.limit);
        self.history.drain(..dropped);
        self.lines = next;
        Some(Applied { dropped })
    }

    /// Change how much history is kept, dropping the oldest lines if needed.
    pub fn set_limit(&mut self, limit: usize) {
        self.limit = limit;
        while self.history.len() > limit {
            self.history.pop_front();
        }
    }

    /// Every line to draw: history, then the visible screen.
    pub fn rows(&self) -> impl Iterator<Item = &str> {
        self.history
            .iter()
            .chain(&self.lines)
            .map(String::as_str)
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.history.len() + self.lines.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    #[must_use]
    pub fn history_len(&self) -> usize {
        self.history.len()
    }
}

/// How many lines left the top between `old` and `new`: the smallest shift
/// that makes the rest of `old` the start of `new`. Zero when `new` extends
/// `old` (output was appended) or is unrelated to it (the screen was
/// redrawn).
fn scrolled_off(old: &[String], new: &[String]) -> usize {
    (1..old.len())
        .find(|&shift| {
            old.get(shift..).is_some_and(|kept| {
                kept.len() >= MIN_OVERLAP
                    && kept.iter().any(|line| !line.trim().is_empty())
                    && new.starts_with(kept)
            })
        })
        .filter(|_| !new.starts_with(old))
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::{Applied, Screen};

    fn rows(screen: &Screen) -> Vec<&str> {
        screen.rows().collect()
    }

    #[test]
    fn appended_output_extends_the_screen_without_history() {
        let mut screen = Screen::new(100);
        assert!(screen.apply("$ ls\n").is_some());
        assert!(screen.apply("$ ls\nCargo.toml\nsrc\n$ ").is_some());
        assert_eq!(rows(&screen), ["$ ls", "Cargo.toml", "src", "$ "]);
        assert_eq!(screen.history_len(), 0);
    }

    #[test]
    fn the_same_snapshot_twice_is_not_a_change() {
        let mut screen = Screen::new(100);
        assert!(screen.apply("one\ntwo").is_some());
        assert!(screen.apply("one\ntwo\n\n   \n").is_none());
    }

    #[test]
    fn lines_that_scroll_off_the_top_are_kept() {
        let mut screen = Screen::new(100);
        screen.apply("1\n2\n3\n4");
        screen.apply("3\n4\n5\n6");
        assert_eq!(rows(&screen), ["1", "2", "3", "4", "5", "6"]);
        assert_eq!(screen.history_len(), 2);
        screen.apply("4\n5\n6\n7");
        assert_eq!(rows(&screen), ["1", "2", "3", "4", "5", "6", "7"]);
    }

    #[test]
    fn a_redrawn_screen_replaces_what_is_visible_and_keeps_history() {
        let mut screen = Screen::new(100);
        screen.apply("1\n2\n3\n4");
        screen.apply("3\n4\n5\n6");
        screen.apply("top - 10:00 up 3 days\nTasks: 200 total");
        assert_eq!(
            rows(&screen),
            ["1", "2", "top - 10:00 up 3 days", "Tasks: 200 total"]
        );
    }

    #[test]
    fn one_matching_line_is_not_taken_for_a_scroll() {
        let mut screen = Screen::new(100);
        screen.apply("$ make\n$ ");
        screen.apply("$ \n$ ");
        assert_eq!(screen.history_len(), 0);
    }

    #[test]
    fn history_is_capped_at_the_limit() {
        let mut screen = Screen::new(3);
        screen.apply("1\n2\n3\n4");
        screen.apply("3\n4\n5\n6");
        assert_eq!(screen.apply("5\n6\n7\n8"), Some(Applied { dropped: 1 }));
        assert_eq!(screen.history_len(), 3);
        assert_eq!(rows(&screen), ["2", "3", "4", "5", "6", "7", "8"]);
        screen.set_limit(1);
        assert_eq!(rows(&screen), ["4", "5", "6", "7", "8"]);
    }
}
