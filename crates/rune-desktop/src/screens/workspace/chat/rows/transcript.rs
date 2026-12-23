//! What copying across many rows puts on the clipboard.
//!
//! A selection inside a few rows copies the text as drawn, exactly. One
//! that spans more rows than `COPY_FROM_SOURCE_ROWS` would have to build
//! every row between its ends to do that, so it copies whole rows from
//! their source instead: a message as written, a card as its one line.

use std::rc::Rc;

use rune::VirtualDocumentCopyRange;

use crate::domain::chat::card::{self as facts, Card};
use crate::domain::chat::tunables::COPY_FROM_SOURCE_ROWS;
use crate::domain::chat::{Row, RowShape};
use crate::strings::chat_cards as copy;

/// Each row's text, in list order. Cheap to hand to a view.
pub type Transcript = Rc<[Box<str>]>;

/// One row as text.
#[must_use]
pub fn of(row: &Row) -> String {
    match row.kind.shape() {
        Some(RowShape::UserMessage | RowShape::AssistantMessage) => row.body.clone(),
        Some(RowShape::Reasoning) => facts::thought(&row.body),
        Some(RowShape::Event) | None => {
            let card = Card::of(row);
            copy::card_title(card.verb, &card.target)
        }
    }
}

/// The text of every row.
pub fn build<'a>(rows: impl Iterator<Item = &'a Row>) -> Transcript {
    rows.map(|row| of(row).into_boxed_str()).collect()
}

/// What to copy for `range`, or `None` to copy the text as drawn.
#[must_use]
pub fn copied(rows: &[Box<str>], range: &VirtualDocumentCopyRange) -> Option<String> {
    between(rows, range.start().row_index(), range.end().row_index())
}

fn between(rows: &[Box<str>], first: usize, last: usize) -> Option<String> {
    if last.saturating_sub(first) < COPY_FROM_SOURCE_ROWS {
        return None;
    }
    let taken = rows.get(first..=last)?;
    Some(taken.join("\n\n"))
}

#[cfg(test)]
mod tests {
    use super::{between, build, of};
    use crate::domain::chat::Row;
    use crate::domain::chat::tunables::COPY_FROM_SOURCE_ROWS;
    use crate::testing::chat::item;

    #[test]
    fn a_long_copy_takes_whole_rows_and_a_short_one_is_left_to_the_drawn_text() {
        let rows: Vec<Row> = (0..=COPY_FROM_SOURCE_ROWS)
            .map(|index| Row::local(format!("row-{index}"), &format!("Message {index}")))
            .collect();
        let texts = build(rows.iter());
        assert_eq!(between(&texts, 0, 3), None);
        let copied = between(&texts, 0, COPY_FROM_SOURCE_ROWS).unwrap();
        assert!(copied.starts_with("Message 0\n\nMessage 1\n\n"));
        assert!(copied.ends_with(&format!("Message {COPY_FROM_SOURCE_ROWS}")));
        assert_eq!(between(&texts, 0, COPY_FROM_SOURCE_ROWS + 5), None, "past the end");
    }

    #[test]
    fn a_card_copies_as_its_line() {
        let mut command = item("a", "command_card", "");
        command.title = "cargo test".to_owned();
        assert_eq!(of(&Row::from_item(command)), "Ran cargo test");
    }
}
