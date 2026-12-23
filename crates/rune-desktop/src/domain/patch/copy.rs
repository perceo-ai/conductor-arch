//! Diff lines as text a person can paste: each with its sign, as `git diff`
//! writes them, so a pasted removal still reads as a removal.

use rune_kit::diff::{FileDiff, Line, LineKind, LineRef, Side};

const fn sign(kind: LineKind) -> char {
    match kind {
        LineKind::Added => '+',
        LineKind::Removed => '-',
        LineKind::Context => ' ',
    }
}

fn is_at(line: &Line, at: LineRef) -> bool {
    let number = match at.side {
        Side::Old => line.old,
        Side::New => line.new,
    };
    number == Some(at.line)
}

/// The lines of `file` from `start` to `end`, in file order whichever end
/// was picked first, one per line with its sign. `None` when either end is
/// not a line of this file.
#[must_use]
pub fn signed_text(file: &FileDiff, start: LineRef, end: LineRef) -> Option<String> {
    let lines: Vec<&Line> = file.hunks.iter().flat_map(|hunk| &hunk.lines).collect();
    let first = lines.iter().position(|line| is_at(line, start))?;
    let last = lines.iter().position(|line| is_at(line, end))?;
    let (first, last) = (first.min(last), first.max(last));
    let text = lines
        .iter()
        .skip(first)
        .take(last - first + 1)
        .map(|line| format!("{}{}", sign(line.kind), line.text))
        .collect::<Vec<_>>()
        .join("\n");
    Some(text)
}
