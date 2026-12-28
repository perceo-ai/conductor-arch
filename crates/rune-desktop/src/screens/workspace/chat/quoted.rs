//! The markdown of a selection in a chat, for quoting it.
//!
//! A selection knows its texts by their place on screen: the row, then the
//! block of the message (`b3`), then the row of a table (`th`, `r2`). Those
//! are the names the kit gives them. `domain::chat::quote` finds the same
//! block in what was written, and decides what of it to quote.

use std::collections::HashMap;

use rune::TextSelection;

use super::rows;
use super::{Chat, keys};
use crate::domain::chat::Row;
use crate::domain::chat::quote::{Blocks, Line, Piece};

/// What is selected inside one block of one message, or a run of what is
/// not a message.
#[derive(Default)]
struct Part<'a> {
    place: Option<(&'a str, usize)>,
    pieces: Vec<Piece>,
    /// Where it is in the selection's own text.
    from: usize,
    to: usize,
}

/// `selection` as markdown: blocks as they were written where it holds
/// them, and the words on screen everywhere else.
#[must_use]
pub fn markdown(chat: &Chat, selection: &TextSelection) -> String {
    let drawn = selection.text();
    written(chat, selection).unwrap_or_else(|| drawn.to_owned())
}

fn written(chat: &Chat, selection: &TextSelection) -> Option<String> {
    let parts = parts(selection)?;
    let messages: HashMap<String, &Row> = (0..chat.len())
        .filter_map(|index| chat.row(index))
        .map(|row| (keys::prose(&row.id), row))
        .collect();
    let mut found = false;
    let mut out: Vec<String> = Vec::new();
    // Parts of one message follow each other, so it is read once.
    let mut at = 0;
    while let Some(first) = parts.get(at) {
        let name = first.place.map(|(name, _)| name);
        let same = |part: &&Part<'_>| part.place.map(|(name, _)| name) == name;
        let of_one: Vec<&Part<'_>> = parts.iter().skip(at).take_while(same).collect();
        at += of_one.len();
        let source = name.and_then(|name| messages.get(name)).and_then(|row| rows::source(row));
        let blocks = source.as_deref().map(Blocks::read);
        for part in of_one {
            let drawn = selection.text().get(part.from..part.to)?.trim_matches('\n');
            let quote = blocks.as_ref().zip(part.place);
            let quote = quote.and_then(|(blocks, (_, block))| blocks.quote(block, &part.pieces, drawn));
            found |= quote.is_some();
            out.push(quote.unwrap_or_else(|| drawn.to_owned()));
        }
    }
    found.then(|| out.join("\n\n"))
}

/// The selection cut up by message and block. `None` when its texts are not
/// where its own text has them.
fn parts(selection: &TextSelection) -> Option<Vec<Part<'_>>> {
    let mut parts: Vec<Part<'_>> = Vec::new();
    let mut end = 0;
    for text in selection.texts().iter().filter(|text| text.is_selected()) {
        let from = end;
        end += selection.text().get(end..)?.find(text.text())? + text.text().len();
        let (place, line) = place(text.path());
        if parts.last().is_none_or(|part| part.place != place) {
            parts.push(Part { place, from, ..Part::default() });
        }
        if let Some(part) = parts.last_mut() {
            part.to = end;
            part.pieces.push(Piece { words: text.text().to_owned(), line });
        }
    }
    Some(parts)
}

/// The message and block the text at `path` is in, and its table row.
fn place(path: &str) -> (Option<(&str, usize)>, Option<Line>) {
    let mut names = path.split('/');
    let message = names.find(|name| name.starts_with("row-") && name.ends_with("-text"));
    let block = names.find_map(|name| numbered(name, 'b'));
    let line = names.find_map(|name| match name {
        "th" => Some(Line::Heading),
        _ => numbered(name, 'r').map(Line::Body),
    });
    (message.zip(block), line)
}

fn numbered(name: &str, kind: char) -> Option<usize> {
    name.strip_prefix(kind)?.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::{Line, place};

    #[test]
    fn a_text_is_placed_by_the_names_on_its_path() {
        assert_eq!(
            place("chat/row-a/row-a-text/g0/c1/b9/scroll/tbc/r2/c1"),
            (Some(("row-a-text", 9)), Some(Line::Body(2)))
        );
        assert_eq!(place("row-a/row-a-text/b0/#0/th/c1"), (Some(("row-a-text", 0)), Some(Line::Heading)));
        assert_eq!(place("row-a/row-a-body/b0"), (None, None), "a card, not a message");
    }
}
