//! What a selection in a message quotes: its markdown, so that a table, a
//! code block or a list is still one in the message it is quoted into.
//!
//! What is drawn names the block it is in, and the block is found again in
//! what was written. A part of a block is quoted as markdown only when it is
//! sure which part that is; anything else is quoted as the words on screen.

use std::ops::Range;

use rune_markdown::{CodeBlockKind, Event, Options, Parser, Tag};

/// One text that is selected inside a block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Piece {
    /// The selected words, without what copying puts around them.
    pub words: String,
    /// The table row it is a cell of.
    pub line: Option<Line>,
}

/// A row of a drawn table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Line {
    Heading,
    /// A row under the heading, from 0.
    Body(usize),
}

/// The outermost blocks of one message, in order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Blocks<'a> {
    source: &'a str,
    blocks: Vec<Block>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Block {
    range: Range<usize>,
    kind: Kind,
    /// Everything it says, without spaces.
    words: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Kind {
    Table,
    /// Its language, empty when none is given.
    Code(String),
    Other,
}

impl<'a> Blocks<'a> {
    #[must_use]
    pub fn read(source: &'a str) -> Self {
        // What the kit draws with.
        let options = Options::ENABLE_TABLES
            | Options::ENABLE_STRIKETHROUGH
            | Options::ENABLE_TASKLISTS
            | Options::TABLES_INTERRUPT_PARAGRAPH;
        let mut blocks: Vec<Block> = Vec::new();
        let mut depth = 0_usize;
        for (event, range) in Parser::new_ext(source, options).into_offset_iter() {
            if depth == 0 && !matches!(event, Event::End(_)) {
                let kind = match &event {
                    Event::Start(Tag::Table(_)) => Kind::Table,
                    Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(info))) => Kind::Code(
                        info.split_whitespace()
                            .next()
                            .unwrap_or_default()
                            .to_owned(),
                    ),
                    Event::Start(Tag::CodeBlock(CodeBlockKind::Indented)) => {
                        Kind::Code(String::new())
                    }
                    _ => Kind::Other,
                };
                // The first line keeps the indent that makes it what it is.
                let before = source.get(..range.start).unwrap_or_default();
                let start = before.rfind('\n').map_or(0, |end| end + 1);
                blocks.push(Block {
                    range: start..range.end,
                    kind,
                    words: String::new(),
                });
            }
            match event {
                Event::Start(_) => depth += 1,
                Event::End(_) => depth = depth.saturating_sub(1),
                Event::Text(text)
                | Event::Code(text)
                | Event::Html(text)
                | Event::InlineHtml(text) => {
                    if let Some(block) = blocks.last_mut() {
                        block
                            .words
                            .extend(text.chars().filter(|c| !c.is_whitespace()));
                    }
                }
                _ => {}
            }
        }
        Self { source, blocks }
    }

    /// The markdown of what is selected in block `index`. `drawn` is the
    /// same as copying takes it, with its line breaks. `None` when it is
    /// best quoted as `drawn`.
    #[must_use]
    pub fn quote(&self, index: usize, pieces: &[Piece], drawn: &str) -> Option<String> {
        let block = self.blocks.get(index)?;
        let source = self.source.get(block.range.clone())?.trim_end();
        let selected: String = pieces
            .iter()
            .flat_map(|piece| piece.words.chars())
            .collect();
        let selected: String = selected.chars().filter(|c| !c.is_whitespace()).collect();
        if selected.is_empty() || !block.words.contains(&selected) {
            return None;
        }
        if selected == block.words {
            return Some(source.to_owned());
        }
        match &block.kind {
            Kind::Table => part_of_table(source, pieces),
            Kind::Code(language) => Some(part_of_code(language, drawn)),
            Kind::Other => None,
        }
    }
}

/// The rows that are selected, whole, under the heading they belong to.
/// Words out of a single cell are only words.
fn part_of_table(source: &str, pieces: &[Piece]) -> Option<String> {
    if pieces.len() < 2 {
        return None;
    }
    let mut lines = source.lines();
    let mut kept = vec![lines.next()?, lines.next()?];
    let rows: Vec<&str> = lines.collect();
    let mut last = None;
    for piece in pieces {
        let Line::Body(row) = piece.line? else {
            continue;
        };
        if last != Some(row) {
            kept.push(rows.get(row)?);
            last = Some(row);
        }
    }
    Some(kept.join("\n"))
}

/// Lines out of a code block are a code block, and words out of a line are
/// code in a sentence.
fn part_of_code(language: &str, drawn: &str) -> String {
    let drawn = drawn.trim_matches('\n');
    let longest = longest_run_of_backticks(drawn);
    if drawn.contains('\n') {
        let fence = "`".repeat(longest.max(2) + 1);
        format!("{fence}{language}\n{drawn}\n{fence}")
    } else if longest == 0 {
        format!("`{}`", drawn.trim())
    } else {
        let fence = "`".repeat(longest + 1);
        format!("{fence} {} {fence}", drawn.trim())
    }
}

fn longest_run_of_backticks(text: &str) -> usize {
    text.split(|c| c != '`').map(str::len).max().unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::{Blocks, Line, Piece};

    const TABLE: &str = "| Name | Ms |\n| --- | ---: |\n| `a` | 1 |\n| **b** | 2 |\n| c | 3 |";

    fn words(words: &str) -> Piece {
        Piece {
            words: words.to_owned(),
            line: None,
        }
    }

    fn cell(words: &str, line: Line) -> Piece {
        Piece {
            words: words.to_owned(),
            line: Some(line),
        }
    }

    #[test]
    fn a_whole_block_is_quoted_as_it_was_written() {
        let list = "1. Read **this**\n   - then `that`\n2. Rest";
        let message = format!("Before.\n\n{list}\n\nThen:\n\n    indented code\n\nAfter.");
        let blocks = Blocks::read(&message);
        let selected = [words("Read this"), words("then that"), words("Rest")];
        assert_eq!(blocks.quote(1, &selected, "drawn").as_deref(), Some(list));
        let code = blocks.quote(3, &[words("indented code")], "indented code");
        assert_eq!(code.as_deref(), Some("    indented code"));
    }

    #[test]
    fn part_of_a_text_or_a_list_is_quoted_as_drawn() {
        let blocks = Blocks::read("Some **bold** words\n\n- One\n- Two");
        assert_eq!(blocks.quote(0, &[words("bold wo")], "bold wo"), None);
        assert_eq!(blocks.quote(1, &[words("Two")], "- Two"), None);
        assert_eq!(
            blocks.quote(7, &[words("Two")], "Two"),
            None,
            "no such block"
        );
    }

    #[test]
    fn rows_of_a_table_come_with_their_heading() {
        let blocks = Blocks::read(TABLE);
        let part = [
            cell("b", Line::Body(1)),
            cell("2", Line::Body(1)),
            cell("c", Line::Body(2)),
        ];
        let quoted = blocks.quote(0, &part, "b\t2\nc");
        assert_eq!(
            quoted.as_deref(),
            Some("| Name | Ms |\n| --- | ---: |\n| **b** | 2 |\n| c | 3 |")
        );

        let all = ["Name", "Ms", "a", "1", "b", "2", "c", "3"].map(words);
        assert_eq!(blocks.quote(0, &all, "drawn").as_deref(), Some(TABLE));
        assert_eq!(
            blocks.quote(0, &[cell("Nam", Line::Heading)], "Nam"),
            None,
            "words of one cell"
        );
    }

    #[test]
    fn lines_of_code_stay_code() {
        let blocks = Blocks::read("```rust\nlet a = 1;\nlet b = 2;\nlet c = 3;\n```");
        let lines = "let a = 1;\nlet b = 2;";
        let quoted = blocks.quote(0, &[words(lines)], lines);
        assert_eq!(
            quoted.as_deref(),
            Some("```rust\nlet a = 1;\nlet b = 2;\n```")
        );
        let word = blocks.quote(0, &[words("b = 2")], "b = 2");
        assert_eq!(word.as_deref(), Some("`b = 2`"));
    }

    #[test]
    fn a_fence_is_longer_than_the_backticks_inside_it() {
        let blocks = Blocks::read("````md\n```sh\nls\n```\nend\n````");
        let quoted = blocks.quote(0, &[words("```sh\nls\n```")], "```sh\nls\n```");
        assert_eq!(quoted.as_deref(), Some("````md\n```sh\nls\n```\n````"));
        let word = blocks.quote(0, &[words("```sh")], "```sh");
        assert_eq!(word.as_deref(), Some("```` ```sh ````"));
    }

    #[test]
    fn words_that_are_not_in_the_block_are_never_guessed() {
        assert_eq!(
            Blocks::read(TABLE).quote(0, &[words("other"), words("words")], "other"),
            None
        );
    }
}
