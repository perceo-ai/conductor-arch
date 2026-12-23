//! Mentions: what `@` and `/` offer while a person types.
//!
//! One description of a mention serves files and commands, so the two menus
//! cannot drift apart in how they open, move or pick.

use std::ops::Range;

use archductor_core::skills::Skill;

use super::document::{Chip, file_name};
use super::limits::{DESCRIPTION_QUERY_MIN, MENU_ROWS, PATHS_SEARCHED};
use crate::domain::fuzzy;

/// Which menu a mention opens.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    /// `@`: a file in the workspace.
    File,
    /// `/`: a command or skill.
    Command,
}

/// A mention being typed: its sign and the letters after it, up to the caret.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Trigger {
    pub kind: Kind,
    pub query: String,
    /// The sign and the query, as bytes of the text.
    pub range: Range<usize>,
}

/// The mention the caret is at the end of, if there is one. A mention starts
/// the text or follows white space.
#[must_use]
pub fn trigger(text: &str, caret: usize) -> Option<Trigger> {
    let before = text.get(..caret)?;
    let start = before
        .char_indices()
        .rev()
        .find(|(_, found)| found.is_whitespace())
        .map_or(0, |(at, found)| at + found.len_utf8());
    let word = before.get(start..)?;
    let mut letters = word.chars();
    let kind = match letters.next()? {
        '@' => Kind::File,
        '/' => Kind::Command,
        _ => return None,
    };
    let query = letters.as_str();
    let fits = match kind {
        Kind::File => !query.contains(['{', '}']),
        Kind::Command => query
            .chars()
            .all(|letter| letter.is_ascii_alphanumeric() || matches!(letter, '_' | '-')),
    };
    fits.then(|| Trigger {
        kind,
        query: query.to_owned(),
        range: start..caret,
    })
}

/// One row of a mention menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    pub chip: Chip,
    /// The row's first line.
    pub title: String,
    /// The row's second line: a file's path, a command's description.
    pub detail: String,
}

/// The files to offer for `query`, best first. Only the first
/// [`PATHS_SEARCHED`] paths are looked at, so a huge workspace stays quick.
#[must_use]
pub fn files(paths: &[String], query: &str) -> Vec<Choice> {
    let mut ranked: Vec<(u32, &String)> = paths
        .iter()
        .take(PATHS_SEARCHED)
        .filter_map(|path| Some((fuzzy::score(query, path)?, path)))
        .collect();
    ranked.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.len().cmp(&b.1.len())));
    ranked
        .into_iter()
        .take(MENU_ROWS)
        .map(|(_, path)| Choice {
            chip: Chip::File { path: path.clone() },
            title: file_name(path).to_owned(),
            detail: path.clone(),
        })
        .collect()
}

/// The commands `agent` has to offer for `query`: names that match first,
/// then, for a query long enough to mean something, descriptions that
/// contain it.
#[must_use]
pub fn commands(skills: &[Skill], agent: &str, query: &str) -> Vec<Choice> {
    let offered = skills
        .iter()
        .filter(|skill| skill.providers.iter().any(|provider| provider == agent));
    let lowered = query.to_lowercase();
    let mut ranked: Vec<((u8, u32), &Skill)> = offered
        .filter_map(|skill| {
            if let Some(score) = fuzzy::score(query, &skill.name) {
                return Some(((0, score), skill));
            }
            let described = query.chars().count() >= DESCRIPTION_QUERY_MIN
                && skill.description.to_lowercase().contains(&lowered);
            described.then_some(((1, 0), skill))
        })
        .collect();
    if !query.is_empty() {
        ranked.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.name.cmp(&b.1.name)));
    }
    ranked
        .into_iter()
        .take(MENU_ROWS)
        .map(|(_, skill)| Choice {
            chip: Chip::Command {
                name: skill.name.clone(),
            },
            title: format!("/{}", skill.name),
            detail: skill.description.clone(),
        })
        .collect()
}

/// Move a menu cursor by `step` rows, wrapping at both ends.
#[must_use]
pub fn step(cursor: usize, step: isize, rows: usize) -> usize {
    if rows == 0 {
        return 0;
    }
    let rows_signed = isize::try_from(rows).unwrap_or(isize::MAX);
    let cursor = isize::try_from(cursor).unwrap_or_default();
    usize::try_from((cursor + step).rem_euclid(rows_signed)).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use archductor_core::skills::Skill;

    use super::{Kind, PATHS_SEARCHED, commands, files, step, trigger};

    fn skill(name: &str, description: &str, providers: &[&str]) -> Skill {
        Skill {
            name: name.to_owned(),
            description: description.to_owned(),
            providers: providers.iter().map(|&provider| provider.to_owned()).collect(),
            plugin: false,
        }
    }

    #[test]
    fn a_mention_starts_the_text_or_follows_white_space() {
        let found = trigger("see @src/ma", 11).expect("a file mention");
        assert_eq!((found.kind, found.query.as_str(), found.range), (Kind::File, "src/ma", 4..11));
        assert_eq!(trigger("/rev", 4).map(|found| found.kind), Some(Kind::Command));
        assert_eq!(trigger("@", 1).map(|found| found.query), Some(String::new()));
        assert!(trigger("mail@example", 12).is_none(), "an address is not a mention");
        assert!(trigger("a/b", 3).is_none(), "a path is not a command");
        assert!(trigger("/a.b", 4).is_none(), "commands have no dots");
        assert!(trigger("@a{b", 4).is_none());
        assert!(trigger("@abc def", 8).is_none(), "the caret has left the mention");
    }

    #[test]
    fn the_caret_decides_how_much_of_the_word_is_the_query() {
        let found = trigger("@readme", 4).expect("a mention");
        assert_eq!(found.query, "rea");
        assert_eq!(found.range, 0..4);
    }

    #[test]
    fn files_rank_by_match_then_by_length_and_stop_at_eight() {
        let paths: Vec<String> = (0..20)
            .map(|n| format!("src/deep/module_{n}/main.rs"))
            .chain(["src/main.rs".to_owned(), "README.md".to_owned()])
            .collect();
        let offered = files(&paths, "main");
        assert_eq!(offered.len(), 8);
        assert_eq!(offered[0].detail, "src/main.rs");
        assert_eq!(offered[0].title, "main.rs");
        assert_eq!(files(&paths, "").first().map(|row| row.detail.as_str()), Some("README.md"));
        assert_eq!(files(&paths, "zzz"), Vec::new());
    }

    /// Mentions, "the first 1,000 paths": a path past the limit is not
    /// looked at, however well it matches.
    #[test]
    fn only_the_first_thousand_paths_are_searched() {
        let mut paths: Vec<String> = (0..PATHS_SEARCHED).map(|n| format!("src/file_{n}.rs")).collect();
        paths.push("docs/zebra.md".to_owned());
        assert_eq!(files(&paths, "zebra"), Vec::new());
        paths.swap(PATHS_SEARCHED - 1, PATHS_SEARCHED);
        let offered = files(&paths, "zebra");
        assert_eq!(offered.len(), 1);
        assert_eq!(offered[0].detail, "docs/zebra.md");
    }

    #[test]
    fn commands_are_the_agents_own_and_names_outrank_descriptions() {
        let skills = [
            skill("review", "Read a diff", &["claude", "codex"]),
            skill("deploy", "Ship after review", &["claude"]),
            skill("codex-only", "Review it", &["codex"]),
        ];
        let offered = commands(&skills, "claude", "rev");
        let names: Vec<&str> = offered.iter().map(|row| row.title.as_str()).collect();
        assert_eq!(names, ["/review", "/deploy"]);
        assert_eq!(commands(&skills, "claude", "re").len(), 1, "two letters search names only");
        assert_eq!(commands(&skills, "claude", "").len(), 2);
        assert_eq!(commands(&skills, "shell", ""), Vec::new());
    }

    #[test]
    fn the_cursor_wraps() {
        assert_eq!(step(0, -1, 3), 2);
        assert_eq!(step(2, 1, 3), 0);
        assert_eq!(step(1, 1, 3), 2);
        assert_eq!(step(5, 1, 0), 0);
    }
}
