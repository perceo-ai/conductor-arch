//! Finding text in a workspace's files.
//!
//! Searches the files the Files panel lists: what git tracks plus what is new
//! and not ignored, so an ignored `.env` or build output is never read. The
//! pattern engine runs in time linear in the text, whatever the pattern, so a
//! bad one cannot hold the daemon.

use std::collections::HashMap;
use std::fs;
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use anyhow::{anyhow, Context, Result};
use regex::{Regex, RegexBuilder};
use serde::{Deserialize, Serialize};

/// Files over this are not searched. The same limit as opening one.
const MAX_FILE_BYTES: u64 = 2 * 1024 * 1024;
/// How much of a line is sent, in characters.
const LINE_CHARS: usize = 240;
/// How much of a cut line comes before its first match, in characters.
const LEAD_CHARS: usize = 60;
/// Matches marked in one line. A minified file can have thousands.
const RANGES_PER_LINE: usize = 50;
const THREADS: usize = 2;

/// What to look for.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextSearchQuery {
    pub text: String,
    #[serde(default)]
    pub match_case: bool,
    #[serde(default)]
    pub whole_word: bool,
    /// `text` is a regular expression, matched within one line.
    #[serde(default)]
    pub regex: bool,
    /// Only files whose path matches this glob (`src/**/*.rs`) or, without
    /// any glob signs, contains it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path_filter: Option<String>,
}

/// One line that matched.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextSearchLine {
    /// The file, relative to the workspace.
    pub path: String,
    /// From 1.
    pub line: u32,
    /// Where the first match starts in the whole line, in characters, from 1.
    pub column: u32,
    /// The line, or the part of a long one around its first match.
    pub text: String,
    /// Each match as `[start, end)` in `text`, in characters.
    pub ranges: Vec<[u32; 2]>,
}

/// Why a search did not cover everything.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextSearchCut {
    /// Enough lines were found.
    Lines,
    /// One file or more had further lines that are not sent.
    LinesInFile,
    /// It took too long.
    Time,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextSearchResult {
    /// By path, then line.
    pub lines: Vec<TextSearchLine>,
    /// Set when there may be more than `lines`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cut: Option<TextSearchCut>,
}

#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub lines: usize,
    pub lines_per_file: usize,
    pub time: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            lines: 1000,
            lines_per_file: 50,
            time: Duration::from_secs(5),
        }
    }
}

fn pattern(query: &TextSearchQuery) -> Result<Regex> {
    anyhow::ensure!(!query.text.is_empty(), "type something to search for");
    let mut source = if query.regex {
        // Checked by itself first, so an error names what was typed and an
        // unclosed group cannot swallow the wrapping below.
        Regex::new(&query.text).map_err(|err| anyhow!("not a valid regular expression: {err}"))?;
        format!("(?:{})", query.text)
    } else {
        regex::escape(&query.text)
    };
    if query.whole_word {
        source = format!(r"\b{{start-half}}{source}\b{{end-half}}");
    }
    RegexBuilder::new(&source)
        .case_insensitive(!query.match_case)
        .build()
        .map_err(|err| anyhow!("not a valid regular expression: {err}"))
}

enum PathFilter {
    Any,
    Contains(String),
    Glob(globset::GlobMatcher),
}

impl PathFilter {
    fn new(filter: Option<&str>) -> Result<Self> {
        let Some(filter) = filter.map(str::trim).filter(|filter| !filter.is_empty()) else {
            return Ok(Self::Any);
        };
        if !filter.contains(['*', '?', '[', '{']) {
            return Ok(Self::Contains(filter.to_lowercase()));
        }
        // `*.rs` means any Rust file, in any folder.
        let glob = if filter.contains('/') {
            filter.to_owned()
        } else {
            format!("**/{filter}")
        };
        let glob = globset::GlobBuilder::new(&glob)
            .literal_separator(true)
            .case_insensitive(true)
            .build()
            .with_context(|| format!("not a valid path filter: {filter}"))?;
        Ok(Self::Glob(glob.compile_matcher()))
    }

    fn allows(&self, path: &str) -> bool {
        match self {
            Self::Any => true,
            Self::Contains(part) => path.to_lowercase().contains(part),
            Self::Glob(glob) => glob.is_match(path),
        }
    }
}

/// Search `files`, paths relative to `root`, in the order given.
pub fn search_files(
    root: &Path,
    files: &[String],
    query: &TextSearchQuery,
    limits: Limits,
) -> Result<TextSearchResult> {
    let pattern = pattern(query)?;
    let filter = PathFilter::new(query.path_filter.as_deref())?;
    let files: Vec<&String> = files.iter().filter(|path| filter.allows(path)).collect();
    let root = root
        .canonicalize()
        .with_context(|| format!("open {}", root.display()))?;

    let deadline = Instant::now() + limits.time;
    let next = AtomicUsize::new(0);
    let found = AtomicUsize::new(0);
    let late = AtomicBool::new(false);
    let file_cut = AtomicBool::new(false);
    let hits = Mutex::new(Vec::<(usize, Vec<TextSearchLine>)>::new());
    std::thread::scope(|scope| {
        for _ in 0..THREADS {
            scope.spawn(|| {
                let mut folders = HashMap::<PathBuf, bool>::new();
                // One line over the limit is what tells "exactly full" from
                // "there is more".
                while found.load(Ordering::Relaxed) <= limits.lines {
                    let index = next.fetch_add(1, Ordering::Relaxed);
                    let Some(path) = files.get(index) else { break };
                    if Instant::now() >= deadline {
                        late.store(true, Ordering::Relaxed);
                        break;
                    }
                    let Some(text) = read(&root, path, &mut folders) else {
                        continue;
                    };
                    let (lines, more) =
                        matching_lines(path, &text, &pattern, limits.lines_per_file);
                    if more {
                        file_cut.store(true, Ordering::Relaxed);
                    }
                    if !lines.is_empty() {
                        found.fetch_add(lines.len(), Ordering::Relaxed);
                        hits.lock()
                            .unwrap_or_else(std::sync::PoisonError::into_inner)
                            .push((index, lines));
                    }
                }
            });
        }
    });

    let mut hits = hits
        .into_inner()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    hits.sort_unstable_by_key(|(index, _)| *index);
    let mut lines: Vec<TextSearchLine> = hits.into_iter().flat_map(|(_, lines)| lines).collect();
    let cut = if lines.len() > limits.lines {
        Some(TextSearchCut::Lines)
    } else if late.into_inner() {
        Some(TextSearchCut::Time)
    } else if file_cut.into_inner() {
        Some(TextSearchCut::LinesInFile)
    } else {
        None
    };
    lines.truncate(limits.lines);
    Ok(TextSearchResult { lines, cut })
}

/// The text of a file inside `root`, or `None` when it is not one to search:
/// gone, a symbolic link, too large, binary, or reached through a folder that
/// now points outside the workspace.
fn read(root: &Path, path: &str, folders: &mut HashMap<PathBuf, bool>) -> Option<String> {
    let full = root.join(path);
    let folder = full.parent()?;
    let inside = match folders.get(folder) {
        Some(inside) => *inside,
        None => {
            let inside = folder
                .canonicalize()
                .is_ok_and(|folder| folder.starts_with(root));
            folders.insert(folder.to_path_buf(), inside);
            inside
        }
    };
    if !inside {
        return None;
    }
    let file = open_without_following(&full)?;
    // Asked of the open file, so it cannot be swapped after the check.
    let metadata = file.metadata().ok()?;
    if !metadata.is_file() || metadata.len() > MAX_FILE_BYTES {
        return None;
    }
    let mut bytes = Vec::new();
    // It can still grow while it is read.
    file.take(MAX_FILE_BYTES).read_to_end(&mut bytes).ok()?;
    if bytes.contains(&0) {
        return None;
    }
    String::from_utf8(bytes).ok()
}

/// Open a file unless it is a symbolic link. Never waits: a named pipe opens at
/// once and is then refused for not being a regular file.
#[cfg(unix)]
fn open_without_following(path: &Path) -> Option<fs::File> {
    use rustix::fs::{Mode, OFlags};
    let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC;
    rustix::fs::open(path, flags, Mode::empty())
        .ok()
        .map(fs::File::from)
}

#[cfg(not(unix))]
fn open_without_following(path: &Path) -> Option<fs::File> {
    let metadata = fs::symlink_metadata(path).ok()?;
    metadata
        .is_file()
        .then(|| fs::File::open(path).ok())
        .flatten()
}

/// The lines of `text` that match, and whether there were more than `limit`.
fn matching_lines(
    path: &str,
    text: &str,
    pattern: &Regex,
    limit: usize,
) -> (Vec<TextSearchLine>, bool) {
    let mut lines = Vec::new();
    for (index, line) in text.lines().enumerate() {
        // An expression that can match nothing (`x*`) marks nothing.
        let mut matches = pattern.find_iter(line).filter(|found| !found.is_empty());
        let Some(first) = matches.next() else {
            continue;
        };
        if lines.len() == limit {
            return (lines, true);
        }
        let ranges: Vec<_> = std::iter::once(first)
            .chain(matches)
            .take(RANGES_PER_LINE)
            .map(|found| found.range())
            .collect();
        lines.push(shown_line(path, index, line, &ranges));
    }
    (lines, false)
}

fn shown_line(
    path: &str,
    index: usize,
    line: &str,
    ranges: &[std::ops::Range<usize>],
) -> TextSearchLine {
    let chars = |bytes: usize| line[..bytes].chars().count();
    let first = chars(ranges[0].start);
    let whole = line.chars().count();
    let from = if whole <= LINE_CHARS {
        0
    } else {
        first.saturating_sub(LEAD_CHARS).min(whole - LINE_CHARS)
    };
    let to = whole.min(from + LINE_CHARS);
    let number = |value: usize| u32::try_from(value).unwrap_or(u32::MAX);
    TextSearchLine {
        path: path.to_owned(),
        line: number(index + 1),
        column: number(first + 1),
        text: line.chars().skip(from).take(to - from).collect(),
        ranges: ranges
            .iter()
            .map(|range| (chars(range.start), chars(range.end)))
            .take_while(|(start, _)| *start < to)
            .map(|(start, end)| [number(start - from), number(end.min(to) - from)])
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(files: &[(&str, &str)]) -> (tempfile::TempDir, Vec<String>) {
        let temp = tempfile::tempdir().unwrap();
        for (path, text) in files {
            let full = temp.path().join(path);
            fs::create_dir_all(full.parent().unwrap()).unwrap();
            fs::write(full, text).unwrap();
        }
        let names = files.iter().map(|(path, _)| (*path).to_owned()).collect();
        (temp, names)
    }

    fn query(text: &str) -> TextSearchQuery {
        TextSearchQuery {
            text: text.to_owned(),
            ..TextSearchQuery::default()
        }
    }

    fn places(result: &TextSearchResult) -> Vec<String> {
        result
            .lines
            .iter()
            .map(|line| format!("{}:{}:{}", line.path, line.line, line.column))
            .collect()
    }

    fn found(files: &[(&str, &str)], query: &TextSearchQuery) -> Vec<String> {
        let (temp, names) = folder(files);
        places(&search_files(temp.path(), &names, query, Limits::default()).unwrap())
    }

    #[test]
    fn finds_every_line_in_file_order_with_its_place() {
        let files = [
            ("a.txt", "one\r\nTwo two\n"),
            ("b/c.txt", "none\n\n  two\n"),
        ];
        assert_eq!(found(&files, &query("two")), ["a.txt:2:1", "b/c.txt:3:3"]);

        let (temp, names) = folder(&files);
        let result = search_files(temp.path(), &names, &query("two"), Limits::default()).unwrap();
        assert_eq!(result.lines[0].text, "Two two");
        assert_eq!(result.lines[0].ranges, [[0, 3], [4, 7]]);
        assert_eq!(result.cut, None);
    }

    #[test]
    fn case_words_and_expressions_are_choices() {
        let files = [("a.txt", "Cat\ncat\nconcat\na.c\nabc\n")];
        assert_eq!(found(&files, &query("cat")).len(), 3);
        let cased = TextSearchQuery {
            match_case: true,
            ..query("cat")
        };
        assert_eq!(found(&files, &cased), ["a.txt:2:1", "a.txt:3:4"]);
        let word = TextSearchQuery {
            whole_word: true,
            ..query("cat")
        };
        assert_eq!(found(&files, &word), ["a.txt:1:1", "a.txt:2:1"]);
        assert_eq!(found(&files, &query("a.c")), ["a.txt:4:1"], "plain text");
        let regex = TextSearchQuery {
            regex: true,
            ..query("a.c")
        };
        assert_eq!(found(&files, &regex), ["a.txt:4:1", "a.txt:5:1"]);
        let either = TextSearchQuery {
            regex: true,
            whole_word: true,
            ..query("cat|abc")
        };
        assert_eq!(
            found(&files, &either),
            ["a.txt:1:1", "a.txt:2:1", "a.txt:5:1"],
            "whole word covers both sides of the choice"
        );
    }

    #[test]
    fn whole_word_works_for_text_that_starts_with_a_sign() {
        let word = TextSearchQuery {
            whole_word: true,
            ..query("--json")
        };
        assert_eq!(
            found(&[("a.txt", "use --json now\n--jsonl\n")], &word),
            ["a.txt:1:5"]
        );
    }

    #[test]
    fn a_bad_query_is_refused_in_words() {
        let bad = |query: TextSearchQuery| {
            search_files(Path::new("/"), &[], &query, Limits::default())
                .unwrap_err()
                .to_string()
        };
        assert_eq!(bad(query("")), "type something to search for");
        // Balanced only once wrapped, so the wrapping must not hide it.
        for text in ["(", "a)(b"] {
            let message = bad(TextSearchQuery {
                regex: true,
                ..query(text)
            });
            assert!(message.starts_with("not a valid regular expression"));
        }
        let message = bad(TextSearchQuery {
            path_filter: Some("[".to_owned()),
            ..query("a")
        });
        assert_eq!(message, "not a valid path filter: [");
    }

    #[test]
    fn an_expression_that_matches_nothing_marks_nothing() {
        let empty = TextSearchQuery {
            regex: true,
            ..query("x*")
        };
        assert_eq!(found(&[("a.txt", "abc\nax\n")], &empty), ["a.txt:2:2"]);
    }

    #[test]
    fn a_path_filter_is_a_glob_or_a_part_of_the_path() {
        let files = [
            ("README.md", "hit"),
            ("src/a.rs", "hit"),
            ("src/deep/b.rs", "hit"),
        ];
        let within = |filter: &str| {
            let filtered = TextSearchQuery {
                path_filter: Some(filter.to_owned()),
                ..query("hit")
            };
            found(&files, &filtered)
        };
        assert_eq!(within("*.rs"), ["src/a.rs:1:1", "src/deep/b.rs:1:1"]);
        assert_eq!(within("src/*.rs"), ["src/a.rs:1:1"]);
        assert_eq!(within("DEEP"), ["src/deep/b.rs:1:1"]);
        assert_eq!(within("  ").len(), 3);
    }

    #[test]
    fn a_long_line_is_cut_around_its_first_match() {
        let line = format!("{}é needle {}", "ü".repeat(500), "z".repeat(500));
        let (temp, names) = folder(&[("a.txt", &line)]);
        let result =
            search_files(temp.path(), &names, &query("needle"), Limits::default()).unwrap();
        let found = &result.lines[0];
        assert_eq!(found.column, 503);
        assert_eq!(found.text.chars().count(), LINE_CHARS);
        let [start, end] = found.ranges[0];
        let marked: String = found
            .text
            .chars()
            .skip(start as usize)
            .take((end - start) as usize)
            .collect();
        assert_eq!(marked, "needle");
    }

    #[test]
    fn a_search_that_stops_early_says_why() {
        let many = "hit\n".repeat(10);
        let (temp, names) = folder(&[("a", &many), ("b", &many), ("c", &many)]);
        let run = |lines, lines_per_file, time| {
            let limits = Limits {
                lines,
                lines_per_file,
                time,
            };
            search_files(temp.path(), &names, &query("hit"), limits).unwrap()
        };
        let long = Duration::from_secs(60);

        let whole = run(30, 10, long);
        assert_eq!((whole.lines.len(), whole.cut), (30, None), "exactly full");

        let cut = run(15, 10, long);
        assert_eq!(cut.cut, Some(TextSearchCut::Lines));
        assert_eq!(cut.lines.len(), 15);
        assert_eq!(cut.lines[14].path, "b", "the first files, not any files");

        let per_file = run(30, 4, long);
        assert_eq!(per_file.cut, Some(TextSearchCut::LinesInFile));
        assert_eq!(per_file.lines.len(), 12);

        let late = run(30, 10, Duration::ZERO);
        assert_eq!((late.lines.len(), late.cut), (0, Some(TextSearchCut::Time)));
    }

    #[test]
    fn files_that_are_not_text_are_passed_over() {
        let (temp, mut names) = folder(&[("a.txt", "hit"), ("b.bin", "hit\0")]);
        fs::write(temp.path().join("latin.txt"), b"hit \xe9").unwrap();
        fs::write(
            temp.path().join("huge.txt"),
            "hit\n".repeat(MAX_FILE_BYTES as usize / 4 + 1),
        )
        .unwrap();
        names.extend(["latin.txt", "huge.txt", "gone.txt"].map(str::to_owned));
        let result = search_files(temp.path(), &names, &query("hit"), Limits::default()).unwrap();
        assert_eq!(places(&result), ["a.txt:1:1"]);
    }

    #[cfg(unix)]
    #[test]
    fn links_are_never_followed_and_a_pipe_does_not_wait() {
        use std::os::unix::fs::symlink;
        let (outside, _) = folder(&[("secret.txt", "hit")]);
        let (temp, _) = folder(&[("real/a.txt", "hit")]);
        let at = |path: &str| temp.path().join(path);
        symlink(outside.path().join("secret.txt"), at("file-link")).unwrap();
        symlink(outside.path(), at("folder-link")).unwrap();
        symlink(at("real/a.txt"), at("inside-link")).unwrap();
        let made = std::process::Command::new("mkfifo")
            .arg(at("pipe"))
            .status()
            .unwrap();
        assert!(made.success());

        let names = [
            "file-link",
            "folder-link/secret.txt",
            "../secret.txt",
            "inside-link",
            "pipe",
            "real/a.txt",
        ]
        .map(str::to_owned);
        let result = search_files(temp.path(), &names, &query("hit"), Limits::default()).unwrap();
        assert_eq!(places(&result), ["real/a.txt:1:1"]);
    }
}
