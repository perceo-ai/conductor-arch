//! Finding text in a workspace's files.
//!
//! Searches the files the Files panel lists: what git tracks plus what is new
//! and not ignored, so an ignored `.env` or build output is never read.
//!
//! No search may hold the daemon. One attempt to match an expression takes time
//! in step with its size and the length of the line, and cannot be interrupted,
//! so both are limited. Finding every match in a line can take one attempt for
//! each letter, so the clock is read before every line and after every match.
//! And only a few searches run at once: see [`enter`].

use std::collections::HashMap;
use std::fs;
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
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
/// How large an expression may become once compiled, in bytes, and how much of
/// a line one that large is tried on. One attempt takes time in step with both
/// multiplied, so a larger expression gets less of the line and none takes
/// longer than another. `\w` alone is 48 KB, for the letters of every
/// language; `\w{1,50}` needs the last step, and lines of code still fit it.
/// Plain text is looked for in the whole line, which is quick however long.
const EXPRESSION_STEPS: [(usize, usize); 5] = [
    (256 * 1024, 16 * 1024),
    (512 * 1024, 8 * 1024),
    (1024 * 1024, 4 * 1024),
    (2 * 1024 * 1024, 2 * 1024),
    (4 * 1024 * 1024, 1024),
];
/// How large plain text may become once compiled, in bytes.
const PLAIN_BYTES: usize = 256 * 1024;
/// How much of a file too large to search is read to see whether it is text.
const SNIFFED_BYTES: u64 = 8 * 1024;
/// Searches running at once in the whole service.
const SEARCHES: usize = 2;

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
    /// An expression was tried on only the start of a very long line.
    LongLines,
    /// It took too long.
    Time,
    /// A newer search from the same place stopped it.
    Replaced,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextSearchResult {
    /// By path, then line.
    pub lines: Vec<TextSearchLine>,
    /// Set when there may be more than `lines`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cut: Option<TextSearchCut>,
    /// Text files that were not searched: too large, or not UTF-8.
    #[serde(default)]
    pub skipped: u32,
}

impl TextSearchResult {
    /// A search that was stopped before it read anything.
    pub(crate) fn replaced() -> Self {
        Self {
            cut: Some(TextSearchCut::Replaced),
            ..Self::default()
        }
    }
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

/// What to look for, and how much of a line to look in, in bytes.
fn pattern(query: &TextSearchQuery) -> Result<(Regex, usize)> {
    anyhow::ensure!(!query.text.is_empty(), "type something to search for");
    let whole_word = |source: String| {
        if query.whole_word {
            format!(r"\b{{start-half}}{source}\b{{end-half}}")
        } else {
            source
        }
    };
    if !query.regex {
        let source = whole_word(regex::escape(&query.text));
        return match compiled(&source, query.match_case, PLAIN_BYTES)? {
            Some(pattern) => Ok((pattern, usize::MAX)),
            None => Err(anyhow!("this search is too long")),
        };
    }
    // Checked by itself first, so an error names what was typed and an
    // unclosed group cannot swallow the wrapping below.
    compiled(&query.text, true, EXPRESSION_STEPS[0].0)?;
    let source = whole_word(format!("(?:{})", query.text));
    for (bytes, line_bytes) in EXPRESSION_STEPS {
        if let Some(pattern) = compiled(&source, query.match_case, bytes)? {
            return Ok((pattern, line_bytes));
        }
    }
    if query.text.contains(r"\w") {
        Err(anyhow!(
            r"this expression is too long or too complex; \w stands for the letters of every language, and [A-Za-z0-9_] is much simpler"
        ))
    } else {
        Err(anyhow!("this expression is too long or too complex"))
    }
}

/// Nothing when it would be larger than `bytes`.
fn compiled(source: &str, match_case: bool, bytes: usize) -> Result<Option<Regex>> {
    match RegexBuilder::new(source)
        .case_insensitive(!match_case)
        .size_limit(bytes)
        .build()
    {
        Ok(pattern) => Ok(Some(pattern)),
        Err(regex::Error::CompiledTooBig(_)) => Ok(None),
        Err(err) => Err(anyhow!("not a valid regular expression: {err}")),
    }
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
    stop: &AtomicBool,
) -> Result<TextSearchResult> {
    let (pattern, line_bytes) = pattern(query)?;
    let filter = PathFilter::new(query.path_filter.as_deref())?;
    let files: Vec<&String> = files.iter().filter(|path| filter.allows(path)).collect();
    let root = root
        .canonicalize()
        .with_context(|| format!("open {}", root.display()))?;

    let halt = Halt {
        deadline: Instant::now() + limits.time,
        stop,
    };
    let next = AtomicUsize::new(0);
    let found = AtomicUsize::new(0);
    let halted = AtomicBool::new(false);
    let file_cut = AtomicBool::new(false);
    let line_cut = AtomicBool::new(false);
    let skipped = AtomicU32::new(0);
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
                    if halt.due() {
                        halted.store(true, Ordering::Relaxed);
                        break;
                    }
                    let text = match read(&root, path, &mut folders) {
                        Content::Text(text) => text,
                        Content::Skipped => {
                            skipped.fetch_add(1, Ordering::Relaxed);
                            continue;
                        }
                        Content::NotText => continue,
                    };
                    let file = matching_lines(
                        path,
                        &text,
                        &pattern,
                        limits.lines_per_file,
                        line_bytes,
                        &halt,
                    );
                    file_cut.fetch_or(file.more, Ordering::Relaxed);
                    line_cut.fetch_or(file.long_line, Ordering::Relaxed);
                    if !file.lines.is_empty() {
                        found.fetch_add(file.lines.len(), Ordering::Relaxed);
                        lock(&hits).push((index, file.lines));
                    }
                    if file.halted {
                        halted.store(true, Ordering::Relaxed);
                        break;
                    }
                }
            });
        }
    });

    let mut hits = hits.into_inner().unwrap_or_else(PoisonError::into_inner);
    hits.sort_unstable_by_key(|(index, _)| *index);
    let mut lines: Vec<TextSearchLine> = hits.into_iter().flat_map(|(_, lines)| lines).collect();
    let cut = if stop.load(Ordering::Relaxed) {
        Some(TextSearchCut::Replaced)
    } else if lines.len() > limits.lines {
        Some(TextSearchCut::Lines)
    } else if halted.into_inner() {
        Some(TextSearchCut::Time)
    } else if file_cut.into_inner() {
        Some(TextSearchCut::LinesInFile)
    } else if line_cut.into_inner() {
        Some(TextSearchCut::LongLines)
    } else {
        None
    };
    lines.truncate(limits.lines);
    Ok(TextSearchResult {
        lines,
        cut,
        skipped: skipped.into_inner(),
    })
}

/// When a search has to end.
struct Halt<'a> {
    deadline: Instant,
    stop: &'a AtomicBool,
}

impl Halt<'_> {
    fn due(&self) -> bool {
        self.stop.load(Ordering::Relaxed) || Instant::now() >= self.deadline
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The searches of the whole service: those running and those waiting.
#[derive(Default)]
struct Gate {
    entered: Mutex<Vec<Entry>>,
    left: Condvar,
}

struct Entry {
    id: u64,
    place: Option<String>,
    stop: Arc<AtomicBool>,
    running: bool,
}

static GATE: Gate = Gate {
    entered: Mutex::new(Vec::new()),
    left: Condvar::new(),
};

/// A search's turn. Another can have it once this is dropped.
pub struct Turn {
    gate: &'static Gate,
    id: u64,
    /// Set when a newer search from the same place takes over.
    pub stop: Arc<AtomicBool>,
}

/// Wait for a turn to search, at most `patience`. Searches from the same
/// `place`, such as one search box, replace each other: the older one is told
/// to stop, whether it runs or still waits.
pub fn enter(place: Option<&str>, patience: Duration) -> Result<Turn> {
    GATE.enter(place, patience)
}

/// Stop every search: the service is about to stop, and waits for the
/// requests it is answering.
pub fn stop_all() {
    GATE.stop_all();
}

impl Gate {
    fn stop_all(&self) {
        for entry in lock(&self.entered).iter() {
            entry.stop.store(true, Ordering::Relaxed);
        }
        self.left.notify_all();
    }

    fn enter(&'static self, place: Option<&str>, patience: Duration) -> Result<Turn> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let stop = Arc::new(AtomicBool::new(false));
        let deadline = Instant::now() + patience;

        let mut entered = lock(&self.entered);
        for older in entered.iter() {
            if place.is_some() && older.place.as_deref() == place {
                older.stop.store(true, Ordering::Relaxed);
            }
        }
        entered.push(Entry {
            id,
            place: place.map(str::to_owned),
            stop: stop.clone(),
            running: false,
        });
        // From here on, leaving in any way gives the place back.
        let turn = Turn {
            gate: self,
            id,
            stop,
        };
        self.left.notify_all();
        loop {
            // Told to stop while waiting: it "runs" only to say so.
            if turn.stop.load(Ordering::Relaxed)
                || entered.iter().filter(|entry| entry.running).count() < SEARCHES
            {
                if let Some(entry) = entered.iter_mut().find(|entry| entry.id == id) {
                    entry.running = !turn.stop.load(Ordering::Relaxed);
                }
                drop(entered);
                return Ok(turn);
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                // Before `turn` goes, which takes the same lock.
                drop(entered);
                anyhow::bail!("other searches are still running; try again in a moment");
            }
            entered = self
                .left
                .wait_timeout(entered, left)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        lock(&self.gate.entered).retain(|entry| entry.id != self.id);
        self.gate.left.notify_all();
    }
}

/// What a listed file turned out to be.
enum Content {
    Text(String),
    /// Text that is not searched: too large, or not UTF-8.
    Skipped,
    /// Gone, a link, binary, or reached through a folder that now points
    /// outside the workspace. Nothing a person would expect to be searched.
    NotText,
}

fn read(root: &Path, path: &str, folders: &mut HashMap<PathBuf, bool>) -> Content {
    let full = root.join(path);
    let Some(folder) = full.parent() else {
        return Content::NotText;
    };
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
        return Content::NotText;
    }
    let Some(file) = open_without_following(&full) else {
        return Content::NotText;
    };
    // Asked of the open file, so it cannot be swapped after the check.
    let Ok(metadata) = file.metadata() else {
        return Content::NotText;
    };
    if !metadata.is_file() {
        return Content::NotText;
    }
    let large = metadata.len() > MAX_FILE_BYTES;
    // It can still grow while it is read.
    let wanted = if large { SNIFFED_BYTES } else { MAX_FILE_BYTES };
    let mut bytes = Vec::new();
    if file.take(wanted).read_to_end(&mut bytes).is_err() {
        return Content::NotText;
    }
    // UTF-16 is full of zeros, but starts with a mark that says what it is.
    let utf16 = bytes.starts_with(&[0xff, 0xfe]) || bytes.starts_with(&[0xfe, 0xff]);
    if bytes.contains(&0) && !utf16 {
        return Content::NotText;
    }
    if large || utf16 {
        return Content::Skipped;
    }
    String::from_utf8(bytes).map_or(Content::Skipped, Content::Text)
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

/// What one file had.
#[derive(Default)]
struct FileLines {
    lines: Vec<TextSearchLine>,
    /// It has more matching lines than were asked for.
    more: bool,
    /// Only the start of a line was searched.
    long_line: bool,
    /// The search had to end inside this file.
    halted: bool,
}

/// The first `limit` lines of `text` that match.
fn matching_lines(
    path: &str,
    text: &str,
    pattern: &Regex,
    limit: usize,
    line_bytes: usize,
    halt: &Halt,
) -> FileLines {
    let mut file = FileLines::default();
    // A byte order mark is not part of the first line.
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    for (index, line) in text.lines().enumerate() {
        if halt.due() {
            file.halted = true;
            return file;
        }
        let searched = if line.len() > line_bytes {
            file.long_line = true;
            &line[..start_of_char(line, line_bytes)]
        } else {
            line
        };
        let mut ranges = Vec::new();
        for found in pattern.find_iter(searched) {
            // An expression that can match nothing (`x*`) marks nothing.
            if !found.is_empty() {
                ranges.push(found.range());
                if ranges.len() == RANGES_PER_LINE {
                    break;
                }
            }
            if halt.due() {
                file.halted = true;
                break;
            }
        }
        if !ranges.is_empty() {
            if file.lines.len() == limit {
                file.more = true;
                return file;
            }
            file.lines.push(shown_line(path, index, line, &ranges));
        }
        if file.halted {
            return file;
        }
    }
    file
}

/// The start of the character at byte `at`.
fn start_of_char(text: &str, at: usize) -> usize {
    (0..=at)
        .rev()
        .find(|at| text.is_char_boundary(*at))
        .unwrap_or(0)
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

    fn search_files(
        root: &Path,
        files: &[String],
        query: &TextSearchQuery,
        limits: Limits,
    ) -> Result<TextSearchResult> {
        super::search_files(root, files, query, limits, &AtomicBool::new(false))
    }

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
        assert_eq!(result.skipped, 2, "the Latin-1 file and the huge one");
    }

    #[test]
    fn text_in_another_encoding_is_counted_and_a_large_picture_is_not() {
        let (temp, _) = folder(&[]);
        let write = |name: &str, bytes: &[u8]| fs::write(temp.path().join(name), bytes).unwrap();
        write("utf16.txt", b"\xff\xfeh\0i\0t\0");
        write("picture.png", &vec![0; MAX_FILE_BYTES as usize + 1]);
        write("marked.txt", b"\xef\xbb\xbfhit\n");
        let names = ["marked.txt", "picture.png", "utf16.txt"].map(str::to_owned);
        let start = TextSearchQuery {
            regex: true,
            ..query("^hit")
        };
        let result = search_files(temp.path(), &names, &start, Limits::default()).unwrap();
        assert_eq!(places(&result), ["marked.txt:1:1"]);
        assert_eq!(result.skipped, 1);
    }

    /// Both held the service far past the limit: the first tries again from
    /// every letter, the second is one long attempt nothing can interrupt.
    #[test]
    fn an_expression_made_to_be_slow_still_ends_in_time() {
        let limits = Limits {
            time: Duration::from_millis(300),
            ..Limits::default()
        };
        let line = "a".repeat(200 * 1024);
        let (temp, names) = folder(&[("long.txt", &line), ("other.txt", &line)]);
        for text in ["(.*z)?", "(a*z)?|(.*y)?", "a[a-d]{2000}z", "(a|aa)+$z"] {
            let slow = TextSearchQuery {
                regex: true,
                ..query(text)
            };
            let started = Instant::now();
            let result = search_files(temp.path(), &names, &slow, limits).unwrap();
            // Generous: test machines are busy and this build is not optimised.
            assert!(started.elapsed() < Duration::from_secs(4), "{text}");
            assert!(result.cut.is_some(), "{text} says it was cut");
        }
        for text in ["a[a-d]{200000}z", r"(\w{100}){100}"] {
            let huge = TextSearchQuery {
                regex: true,
                ..query(text)
            };
            let refused = search_files(temp.path(), &names, &huge, limits)
                .unwrap_err()
                .to_string();
            assert!(refused.contains("too complex"), "{refused}");
            // What to type instead, when that is what makes it large.
            assert_eq!(
                refused.contains("[A-Za-z0-9_]"),
                text.contains(r"\w"),
                "{refused}"
            );
        }
    }

    /// A larger expression is tried on less of the line, so one attempt, which
    /// nothing can interrupt, takes no longer than a small one's.
    #[test]
    fn a_large_expression_is_tried_on_less_of_a_long_line() {
        let bytes = |text: &str| {
            let expression = TextSearchQuery {
                regex: true,
                ..query(text)
            };
            pattern(&expression).unwrap().1
        };
        assert_eq!(bytes("needle"), 16 * 1024);
        assert_eq!(bytes(r"\w{8}"), 8 * 1024);
        assert_eq!(bytes(r"\w{1,50}"), 1024);
        assert!(bytes("a[a-d]{20000}z") < 4 * 1024);
        for (size, line) in EXPRESSION_STEPS {
            assert_eq!(size * line, 256 * 1024 * 16 * 1024);
        }

        let line = format!("{} abcdefgh", "-".repeat(10_000));
        let (temp, names) = folder(&[("long.txt", &line), ("short.txt", "abcdefgh\n")]);
        let expression = TextSearchQuery {
            regex: true,
            ..query(r"\w{8}")
        };
        let result = search_files(temp.path(), &names, &expression, Limits::default()).unwrap();
        assert_eq!(places(&result), ["short.txt:1:1"]);
        assert_eq!(result.cut, Some(TextSearchCut::LongLines));
    }

    #[test]
    fn ordinary_expressions_are_not_too_complex() {
        for text in [
            r"\bfn\s+\w+\(",
            r"^\s*(pub(\(\w+\))?\s+)?(struct|enum|trait)\s+\w+",
            r"[\w.+-]+@[\w-]+\.[\w.]+",
            r"\d{4}-\d{2}-\d{2}T\d{2}:\d{2}",
            r"\w{8}",
            r"\w{1,10}",
            r"\w{1,50}",
            r"[\w-]{36}",
            r"\w{8}-\w{4}-\w{4}-\w{4}-\w{12}",
        ] {
            let ordinary = TextSearchQuery {
                regex: true,
                whole_word: true,
                ..query(text)
            };
            pattern(&ordinary).unwrap();
        }
    }

    #[test]
    fn plain_text_is_found_far_along_a_long_line_and_an_expression_says_it_was_not_tried() {
        let line = format!("{} needle", "x".repeat(100_000));
        let files = [("min.js", line.as_str())];
        assert_eq!(found(&files, &query("needle")), ["min.js:1:100002"]);
        let (temp, names) = folder(&files);
        let expression = TextSearchQuery {
            regex: true,
            ..query("needle")
        };
        let result = search_files(temp.path(), &names, &expression, Limits::default()).unwrap();
        assert_eq!(result.cut, Some(TextSearchCut::LongLines));
        assert_eq!(start_of_char("éé", 1), 0);
        assert_eq!(start_of_char("éé", 2), 2);
    }

    fn gate() -> &'static Gate {
        Box::leak(Box::default())
    }

    #[test]
    fn only_a_few_searches_run_at_once() {
        let gate = gate();
        let brief = Duration::from_millis(20);
        let first = gate.enter(None, brief).unwrap();
        let _second = gate.enter(None, brief).unwrap();
        let refused = gate.enter(None, brief).err().unwrap().to_string();
        assert!(refused.starts_with("other searches are still running"));
        drop(first);
        assert!(gate.enter(None, brief).is_ok());
        assert_eq!(lock(&gate.entered).len(), 1, "every other one has left");
    }

    #[test]
    fn a_newer_search_from_the_same_place_stops_the_older_one() {
        let gate = gate();
        let long = Duration::from_secs(30);
        let running = gate.enter(Some("window"), long).unwrap();
        let other = gate.enter(Some("phone"), long).unwrap();
        let waiting = std::thread::spawn(move || gate.enter(Some("window"), long).unwrap());
        while !running.stop.load(Ordering::Relaxed) {
            std::thread::yield_now();
        }
        // Replaced before its turn came: it ends at once.
        let newest = std::thread::spawn(move || gate.enter(Some("window"), long).unwrap());
        assert!(waiting.join().unwrap().stop.load(Ordering::Relaxed));
        drop(running);
        assert!(!newest.join().unwrap().stop.load(Ordering::Relaxed));
        assert!(!other.stop.load(Ordering::Relaxed), "another place goes on");
        gate.stop_all();
        assert!(
            other.stop.load(Ordering::Relaxed),
            "until the service stops"
        );
    }

    #[test]
    fn a_search_told_to_stop_ends_and_says_it_was_replaced() {
        let (temp, names) = folder(&[("a.txt", "hit")]);
        let stop = AtomicBool::new(true);
        let result =
            super::search_files(temp.path(), &names, &query("hit"), Limits::default(), &stop)
                .unwrap();
        assert_eq!(result.cut, Some(TextSearchCut::Replaced));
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
