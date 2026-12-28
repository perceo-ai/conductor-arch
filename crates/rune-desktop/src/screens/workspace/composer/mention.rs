//! Mentions: what `@`, `/` and `#` offer while a person types.
//!
//! One description of a mention serves everything offered, so the menus
//! cannot drift apart in how they open, move or pick.

use std::cmp::Reverse;
use std::ops::Range;

use archductor_core::skills::Skill;

use super::document::{Chip, file_name};
use super::limits::{DESCRIPTION_QUERY_MIN, MENU_ROWS, TERMINAL_QUERY_MIN};
use crate::domain::workspace::PullRequest;
use crate::domain::{GitStateKind, fuzzy};
use crate::screens::workspace::terminal::{Output, TerminalId};
use crate::strings::{chat_cards, terminal as terminal_copy};

/// What is typed after `@` for a terminal, with or without its number.
const TERMINAL_WORD: &str = "terminal";

/// Which menu a mention opens.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    /// `@`: a file in the workspace, or what one of its terminals shows.
    File,
    /// `/`: a command or skill.
    Command,
    /// `#`: the pull request of a workspace.
    PullRequest,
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
        '#' => Kind::PullRequest,
        _ => return None,
    };
    let query = letters.as_str();
    let fits = match kind {
        Kind::File => !query.contains(['{', '}']),
        Kind::Command | Kind::PullRequest => query
            .chars()
            .all(|letter| letter.is_ascii_alphanumeric() || matches!(letter, '_' | '-')),
    };
    fits.then(|| Trigger {
        kind,
        query: query.to_owned(),
        range: start..caret,
    })
}

/// What picking a row does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Pick {
    /// The chip goes in the mention's place.
    Chip(Chip),
    /// What this terminal shows is saved as a file, whose chip goes in.
    Terminal(TerminalId),
}

/// One row of a mention menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    pub pick: Pick,
    /// The row's first line.
    pub title: String,
    /// The row's second line: a file's path, a command's description,
    /// a pull request's workspace, a terminal's last line.
    pub detail: String,
}

/// The files to offer for `query`, best first.
#[must_use]
pub fn files(paths: &[String], query: &str) -> Vec<Choice> {
    let mut ranked: Vec<(u32, &String)> = paths
        .iter()
        .filter_map(|path| Some((fuzzy::score(query, path)?, path)))
        .collect();
    ranked.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.len().cmp(&b.1.len())));
    ranked
        .into_iter()
        .take(MENU_ROWS)
        .map(|(_, path)| Choice {
            pick: Pick::Chip(Chip::File { path: path.clone() }),
            title: file_name(path).to_owned(),
            detail: path.clone(),
        })
        .collect()
}

/// The terminals to offer for `query`: all of them while the word itself is
/// being typed, and one by its number after it.
#[must_use]
pub fn terminals(open: &[Output<'_>], query: &str) -> Vec<Choice> {
    let query = query.to_lowercase();
    let word = query.trim_end_matches(|letter: char| letter.is_ascii_digit());
    let number = query.get(word.len()..).unwrap_or_default();
    let named = word.len() >= TERMINAL_QUERY_MIN
        && TERMINAL_WORD.starts_with(word)
        && (number.is_empty() || word == TERMINAL_WORD);
    if !named {
        return Vec::new();
    }
    open.iter()
        .filter(|terminal| number.is_empty() || terminal.number.to_string() == number)
        .map(|terminal| Choice {
            pick: Pick::Terminal(terminal.id),
            title: terminal_copy::terminal(terminal.number),
            detail: terminal.last_line.trim().to_owned(),
        })
        .collect()
}

/// A pull request that can be mentioned.
#[derive(Debug, Clone, Copy)]
pub struct Mentionable<'a> {
    pub pull_request: &'a PullRequest,
    pub url: &'a str,
    pub workspace: &'a str,
    /// It is of the repository the chat works in.
    pub is_own: bool,
}

/// Whether `query` is a pull request's number, or the start of one.
fn is_number(query: &str) -> bool {
    !query.is_empty() && query.chars().all(|letter| letter.is_ascii_digit())
}

/// Whether `query` is a number that no pull request of the chat's own
/// repository has. It may be an issue's, so any pull request offered for it
/// is a guess, and the same number in another repository is one too.
#[must_use]
pub fn is_unknown_number(known: &[Mentionable<'_>], query: &str) -> bool {
    is_number(query)
        && !known
            .iter()
            .any(|found| found.is_own && found.pull_request.number.to_string() == query)
}

/// The pull requests to offer for `query`, a number or a workspace's name.
/// The chat's own repository goes first. In each, the very number that was
/// typed is ahead of longer ones, and then the newest is.
#[must_use]
pub fn pull_requests(known: &[Mentionable<'_>], query: &str) -> Vec<Choice> {
    let by_number = is_number(query);
    let mut ranked: Vec<((bool, u32), &Mentionable<'_>)> = known
        .iter()
        .filter_map(|found| {
            let score = if by_number {
                let number = found.pull_request.number.to_string();
                number
                    .starts_with(query)
                    .then_some(u32::from(number != query))
            } else {
                fuzzy::score(query, found.workspace)
            };
            // Without a query every match is as good as the next.
            let score = if query.is_empty() { 0 } else { score? };
            Some(((!found.is_own, score), found))
        })
        .collect();
    ranked.sort_by_key(|(rank, found)| (*rank, Reverse(found.pull_request.number)));
    let mut offered: Vec<Choice> = Vec::new();
    for (_, found) in ranked {
        let number = found.pull_request.number;
        let pick = Pick::Chip(Chip::PullRequest {
            number,
            url: found.url.to_owned(),
        });
        // Two workspaces can be on one pull request.
        if offered.len() < MENU_ROWS && offered.iter().all(|choice| choice.pick != pick) {
            offered.push(Choice {
                pick,
                title: chat_cards::pull_request(
                    number,
                    GitStateKind::of_pull_request(found.pull_request),
                ),
                detail: found.workspace.to_owned(),
            });
        }
    }
    offered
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
            pick: Pick::Chip(Chip::Command {
                name: skill.name.clone(),
            }),
            title: format!("/{}", skill.name),
            detail: skill.description.clone(),
        })
        .collect()
}

/// Move a menu cursor by `step` rows, wrapping at both ends. With no row
/// highlighted, down goes to the first and up to the last.
#[must_use]
pub fn step(cursor: Option<usize>, step: isize, rows: usize) -> usize {
    if rows == 0 {
        return 0;
    }
    let Some(cursor) = cursor else {
        return if step < 0 { rows - 1 } else { 0 };
    };
    let rows_signed = isize::try_from(rows).unwrap_or(isize::MAX);
    let cursor = isize::try_from(cursor).unwrap_or_default();
    usize::try_from((cursor + step).rem_euclid(rows_signed)).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use archductor_core::skills::Skill;

    use super::{Kind, Mentionable, commands, files, is_unknown_number, pull_requests, step, terminals, trigger};
    use crate::domain::workspace::{CheckVerdict, PullRequest, PullRequestState};
    use crate::screens::workspace::terminal::{Output, TerminalId};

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
        assert_eq!(trigger("see #31", 7).map(|found| found.kind), Some(Kind::PullRequest));
        assert!(trigger("## Plan", 2).is_none(), "a heading is not a mention");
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

    /// The daemon says how many paths there are to search; Electron looked at
    /// the first 1,000 only, so later files could not be mentioned.
    #[test]
    fn a_file_far_down_the_list_is_offered() {
        let mut paths: Vec<String> = (0..5000).map(|n| format!("src/file_{n}.rs")).collect();
        paths.push("docs/zebra.md".to_owned());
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
    fn terminals_are_offered_by_their_word_and_number() {
        let open = [1, 2].map(|number| Output {
            id: TerminalId(7),
            number,
            last_line: "  $ make  ",
        });
        let titles = |query: &str| {
            let offered = terminals(&open, query).into_iter();
            offered.map(|choice| choice.title).collect::<Vec<_>>()
        };
        assert_eq!(titles("ter"), ["Terminal 1", "Terminal 2"]);
        assert_eq!(titles("Terminal2"), ["Terminal 2"]);
        assert_eq!(terminals(&open, "term")[0].detail, "$ make");
        for other in ["", "te", "ter2", "terminals", "terminal3", "test"] {
            assert_eq!(titles(other), Vec::<String>::new(), "{other}");
        }
    }

    #[test]
    fn pull_requests_are_found_by_number_and_by_workspace() {
        let numbered = |number| PullRequest {
            number,
            state: PullRequestState::Open,
            checks: CheckVerdict::Passed,
            counts: None,
        };
        let (a, b, c) = (numbered(41), numbered(412), numbered(900));
        let of = |pull_request, url, workspace, is_own| Mentionable {
            pull_request,
            url,
            workspace,
            is_own,
        };
        let known = [
            of(&a, "u/41", "retry-queue", true),
            of(&b, "u/412", "sidebar", true),
            of(&b, "u/412", "sidebar-copy", true),
            of(&c, "u/900", "elsewhere", false),
        ];
        let found = |query: &str| {
            let offered = pull_requests(&known, query).into_iter();
            offered.map(|choice| choice.detail).collect::<Vec<_>>()
        };
        assert_eq!(found(""), ["sidebar", "retry-queue", "elsewhere"], "own first, newest first");
        assert_eq!(found("41"), ["retry-queue", "sidebar"], "the number that was typed first");
        assert_eq!(found("4"), ["sidebar", "retry-queue"], "newest first");
        let unknown = |query| is_unknown_number(&known, query);
        assert!(!unknown("41") && !unknown("retry") && !unknown(""));
        assert!(unknown("4"));
        assert!(unknown("900"), "another repository's number is not this one's");
        assert_eq!(found("retry"), ["retry-queue"]);
        assert_eq!(found("7"), Vec::<String>::new());
    }

    #[test]
    fn the_cursor_wraps() {
        assert_eq!(step(Some(0), -1, 3), 2);
        assert_eq!(step(Some(2), 1, 3), 0);
        assert_eq!(step(Some(1), 1, 3), 2);
        assert_eq!(step(Some(5), 1, 0), 0);
        assert_eq!((step(None, 1, 3), step(None, -1, 3)), (0, 2));
    }
}
