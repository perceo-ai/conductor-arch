//! The lines a search found, arranged for a narrow panel: grouped under
//! their files, each cut so its first match can be seen.

use std::ops::Range;

use archductor_core::text_search::{TextSearchCut, TextSearchLine, TextSearchResult};

/// How much of a line comes before its first match when the start had to be
/// cut, in characters. A panel shows about fifty.
const LEAD_CHARS: usize = 14;

/// One found line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hit {
    pub path: String,
    /// From 1.
    pub line: u32,
    /// Where the first match starts in the file's line, in characters, from 1.
    pub column: u32,
    /// How long the first match is, in characters.
    pub length: u32,
    /// The part of the line to show.
    pub text: String,
    /// The matches in `text`, in bytes.
    pub ranges: Vec<Range<usize>>,
}

/// One row of the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Row {
    /// A file, over its lines.
    File { path: String, lines: usize },
    /// The line at this index of [`Found::hits`].
    Hit(usize),
}

/// What a search found, ready to list.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Found {
    pub hits: Vec<Hit>,
    pub rows: Vec<Row>,
    pub files: usize,
    /// Why there may be more than `hits`.
    pub cut: Option<TextSearchCut>,
    /// Text files that were not searched.
    pub skipped: u32,
}

impl Found {
    #[must_use]
    pub fn new(result: TextSearchResult) -> Self {
        let mut rows = Vec::with_capacity(result.lines.len());
        let mut files = 0;
        let mut start = 0;
        for file in result.lines.chunk_by(|a, b| a.path == b.path) {
            let Some(first) = file.first() else {
                continue;
            };
            files += 1;
            rows.push(Row::File {
                path: first.path.clone(),
                lines: file.len(),
            });
            rows.extend((start..start + file.len()).map(Row::Hit));
            start += file.len();
        }
        Self {
            hits: result.lines.into_iter().map(hit).collect(),
            rows,
            files,
            cut: result.cut,
            skipped: result.skipped,
        }
    }
}

fn hit(line: TextSearchLine) -> Hit {
    let first = line.ranges.first().copied().unwrap_or_default();
    let (text, ranges) = shown(&line.text, &line.ranges);
    Hit {
        path: line.path,
        line: line.line,
        column: line.column,
        length: first[1].saturating_sub(first[0]),
        text,
        ranges,
    }
}

/// `text` without its indentation and, when its first match is far along,
/// without what comes long before it. `ranges` are in characters.
fn shown(text: &str, ranges: &[[u32; 2]]) -> (String, Vec<Range<usize>>) {
    let first = ranges.first().map_or(0, |range| range[0] as usize);
    let indent = text.chars().take_while(|c| c.is_whitespace()).count();
    // A match may be in the indentation itself.
    let indent = indent.min(first);
    let cut = if first - indent > LEAD_CHARS {
        first - LEAD_CHARS
    } else {
        indent
    };
    let mut shown = String::from(if cut > indent { "\u{2026}" } else { "" });
    let lead = shown.len();
    // Where each character kept starts, and where the last one ends.
    let mut starts = Vec::with_capacity(text.len() + 1);
    let kept = text
        .char_indices()
        .nth(cut)
        .map_or(text.len(), |(at, _)| at);
    let kept = text.get(kept..).unwrap_or_default();
    starts.extend(kept.char_indices().map(|(at, _)| at + lead));
    starts.push(kept.len() + lead);
    shown.push_str(kept);
    let byte = |chars: u32| {
        let at = (chars as usize).saturating_sub(cut);
        starts.get(at).or(starts.last()).copied().unwrap_or(lead)
    };
    let ranges = ranges
        .iter()
        .map(|range| byte(range[0])..byte(range[1]))
        .filter(|range| !range.is_empty())
        .collect();
    (shown, ranges)
}

#[cfg(test)]
mod tests {
    use archductor_core::text_search::{TextSearchLine, TextSearchResult};

    use super::{Found, Row};

    fn line(path: &str, number: u32, text: &str, ranges: &[[u32; 2]]) -> TextSearchLine {
        TextSearchLine {
            path: path.to_owned(),
            line: number,
            column: ranges[0][0] + 1,
            text: text.to_owned(),
            ranges: ranges.to_vec(),
        }
    }

    fn found(lines: Vec<TextSearchLine>) -> Found {
        Found::new(TextSearchResult {
            lines,
            cut: None,
            skipped: 0,
        })
    }

    fn marked(text: &str, ranges: &[[u32; 2]]) -> (String, Vec<String>) {
        let hit = found(vec![line("a", 1, text, ranges)]).hits.remove(0);
        let marks = hit.ranges.iter().map(|at| hit.text[at.clone()].to_owned());
        let marks = marks.collect();
        (hit.text, marks)
    }

    #[test]
    fn lines_are_grouped_under_their_files() {
        let found = found(vec![
            line("a.rs", 1, "x", &[[0, 1]]),
            line("a.rs", 9, "x", &[[0, 1]]),
            line("b.rs", 2, "x", &[[0, 1]]),
        ]);
        let file = |path: &str, lines| Row::File {
            path: path.to_owned(),
            lines,
        };
        assert_eq!(
            found.rows,
            [
                file("a.rs", 2),
                Row::Hit(0),
                Row::Hit(1),
                file("b.rs", 1),
                Row::Hit(2)
            ]
        );
        assert_eq!(found.files, 2);
        assert_eq!(
            (
                found.hits[2].line,
                found.hits[2].column,
                found.hits[2].length
            ),
            (2, 1, 1)
        );
    }

    #[test]
    fn a_line_loses_its_indentation_and_keeps_its_marks() {
        let (text, marks) = marked("\t    let caf\u{e9} = wait(wait);", &[[16, 20], [21, 25]]);
        assert_eq!(text, "let caf\u{e9} = wait(wait);");
        assert_eq!(marks, ["wait", "wait"]);
        // A search for spaces marks the spaces.
        assert_eq!(
            marked("    x", &[[2, 4]]),
            ("  x".to_owned(), vec!["  ".to_owned()])
        );
    }

    #[test]
    fn a_match_far_along_is_brought_to_where_it_can_be_seen() {
        let text = format!("{}\u{e9} needle after", "word ".repeat(30));
        let (text, marks) = marked(&text, &[[152, 158]]);
        assert_eq!(text, "\u{2026}d word word \u{e9} needle after");
        assert_eq!(marks, ["needle"]);
    }

    #[test]
    fn marks_outside_the_text_do_no_harm() {
        assert_eq!(marked("ab", &[[1, 90]]).1, ["b"]);
        assert_eq!(marked("ab", &[[50, 90]]).1.len(), 0);
        assert_eq!(marked("", &[[0, 0]]).1.len(), 0);
    }
}
