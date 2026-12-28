//! The markdown source of the tables in a message, for copying one.

use std::ops::Range;

use rune_markdown::{Event, Options, Parser, Tag, TagEnd};

/// Which table of a message: where the drawn one says it is, and its shape.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Place {
    /// Its block among the message's outermost blocks, from 0.
    pub block: usize,
    /// Its place among the tables of that block, from 0.
    pub within: usize,
    pub columns: usize,
    /// Rows under the heading.
    pub rows: usize,
}

/// The table at `place` in `markdown`, as it was written. `None` when no
/// table there has that shape: a wrong table is worse than none.
#[must_use]
pub fn source(markdown: &str, place: Place) -> Option<String> {
    let (_, range) = tables(markdown).into_iter().find(|(at, _)| *at == place)?;
    let lines = markdown.get(range)?.trim_end().lines();
    // Inside a quote or a list each line after the first still has the mark
    // or the indent of what holds it.
    let lines: Vec<&str> = lines
        .map(|line| line.trim_start_matches([' ', '\t', '>']))
        .collect();
    Some(lines.join("\n"))
}

fn tables(markdown: &str) -> Vec<(Place, Range<usize>)> {
    // What the kit draws with.
    let options = Options::ENABLE_TABLES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::TABLES_INTERRUPT_PARAGRAPH;
    let mut found: Vec<(Place, Range<usize>)> = Vec::new();
    let mut depth = 0_usize;
    let mut blocks = 0_usize;
    let mut within = 0;
    for (event, range) in Parser::new_ext(markdown, options).into_offset_iter() {
        let opens = matches!(event, Event::Start(_));
        if depth == 0 && !matches!(event, Event::End(_)) {
            blocks += 1;
            within = 0;
        }
        match event {
            Event::Start(Tag::Table(columns)) => {
                let place = Place {
                    block: blocks.saturating_sub(1),
                    within,
                    columns: columns.len(),
                    rows: 0,
                };
                within += 1;
                found.push((place, range));
            }
            Event::End(TagEnd::TableRow) => {
                if let Some((place, _)) = found.last_mut() {
                    place.rows += 1;
                }
                depth = depth.saturating_sub(1);
            }
            Event::End(_) => depth = depth.saturating_sub(1),
            _ => {}
        }
        if opens {
            depth += 1;
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::{Place, source};

    const TABLE: &str = "| Name | Ms |\n| --- | ---: |\n| `a` | 1 |\n| **b** | 2 |";

    fn at(block: usize) -> Place {
        Place {
            block,
            within: 0,
            columns: 2,
            rows: 2,
        }
    }

    #[test]
    fn a_table_comes_back_as_it_was_written() {
        let message = format!("Before.\n\n{TABLE}\n\nAfter.");
        assert_eq!(source(&message, at(1)).as_deref(), Some(TABLE));
    }

    #[test]
    fn two_tables_of_one_shape_are_told_apart() {
        let after = TABLE.replace('1', "9");
        let message = format!("# Before\n\n{TABLE}\n\n# After\n\n{after}\n");
        assert_eq!(source(&message, at(1)).as_deref(), Some(TABLE));
        assert_eq!(source(&message, at(3)), Some(after));
    }

    #[test]
    fn a_table_of_another_shape_is_not_offered() {
        assert_eq!(source(TABLE, Place { rows: 3, ..at(0) }), None);
        assert_eq!(source(TABLE, at(4)), None);
        assert_eq!(source(&format!("```\n{TABLE}\n```"), at(0)), None);
    }

    #[test]
    fn a_table_in_a_quote_loses_the_quote_marks() {
        let quoted = TABLE.replace('\n', "\n> ");
        let message = format!("> {quoted}");
        assert_eq!(source(&message, at(0)).as_deref(), Some(TABLE));
    }
}
