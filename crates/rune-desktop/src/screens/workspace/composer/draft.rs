//! One chat's unsent message: the editor and the chips in it.
//!
//! A chip is a pill in the editor's text. The pill carries only a number;
//! what it stands for is kept here, typed, so nothing is ever parsed back
//! out of the text a person sees.

use std::ops::Range;

use rune::TextEdit;

use super::document::{Chip, Document, Node};
use super::mention::{self, Trigger};

/// What follows a chip so the next word does not touch it: one space,
/// spelled by its code so it is not taken for a sentence left in a view.
const AFTER_A_CHIP: &str = "\u{20}";

#[derive(Clone, Default)]
pub struct Draft {
    pub edit: TextEdit,
    /// Every chip ever put in this draft, by pill number. A chip deleted
    /// from the text stays here so that undo can bring it back.
    chips: Vec<Chip>,
}

impl Draft {
    /// The chip behind the pill `id`.
    #[must_use]
    pub fn chip(&self, id: &str) -> Option<&Chip> {
        self.chips.get(id.parse::<usize>().ok()?)
    }

    /// The draft as text and chips, in order.
    #[must_use]
    pub fn document(&self) -> Document {
        let text = &self.edit.text;
        let mut nodes = Vec::new();
        let mut at = 0;
        let push_text = |nodes: &mut Vec<Node>, range: Range<usize>| {
            if let Some(run) = text.get(range).filter(|run| !run.is_empty()) {
                nodes.push(Node::Text(run.to_owned()));
            }
        };
        for (range, id) in self.edit.pills() {
            let Some(chip) = self.chip(id) else {
                continue;
            };
            push_text(&mut nodes, at..range.start);
            nodes.push(Node::Chip(chip.clone()));
            at = range.end;
        }
        push_text(&mut nodes, at..text.len());
        Document(nodes)
    }

    #[must_use]
    pub fn is_blank(&self) -> bool {
        self.document().is_blank()
    }

    /// The mention being typed at the caret. None while text is selected,
    /// while an input method is composing, or when the word is a chip.
    #[must_use]
    pub fn trigger(&self) -> Option<Trigger> {
        let (start, end) = self.edit.range();
        if start != end || self.edit.is_composing() {
            return None;
        }
        let found = mention::trigger(&self.edit.text, end)?;
        let in_chip = self
            .edit
            .pills()
            .any(|(pill, _)| pill.start < found.range.end && found.range.start < pill.end);
        (!in_chip).then_some(found)
    }

    /// Put `chip` at the caret, or in place of `range`, with a space after
    /// it. A space already there is reused.
    pub fn insert_chip(&mut self, range: Option<Range<usize>>, chip: Chip) {
        let range = range.unwrap_or_else(|| {
            let (start, end) = self.edit.range();
            start..end
        });
        let spaced = self.edit.text.get(range.end..).is_some_and(|rest| rest.starts_with(' '));
        let end = if spaced { range.end + 1 } else { range.end };
        let label = chip.label();
        self.chips.push(chip);
        let id = (self.chips.len() - 1).to_string();
        self.edit.replace_with_pill(range.start..end, id, &label);
        self.edit.insert(AFTER_A_CHIP);
    }

    /// Take the text in `range` out and leave the caret there.
    pub fn remove(&mut self, range: Range<usize>) {
        self.edit.set_selection(range.start, range.end);
        self.edit.insert("");
    }

    /// Add `document` to the end.
    pub fn append(&mut self, document: &Document) {
        self.edit.set_caret(self.edit.text.len());
        for node in &document.0 {
            match node {
                Node::Text(text) => self.edit.insert(text),
                Node::Chip(chip) => {
                    let label = chip.label();
                    self.chips.push(chip.clone());
                    self.edit
                        .insert_pill((self.chips.len() - 1).to_string(), &label);
                }
            }
        }
    }

    /// Put back a message that could not be sent, ahead of anything typed
    /// since.
    pub fn restore(&mut self, mut unsent: Self) {
        let newer = self.document();
        if !newer.is_blank() {
            unsent.append(&Document(vec![Node::Text("\n".to_owned())]));
            unsent.append(&newer);
        }
        unsent.edit.focused = self.edit.focused;
        *self = unsent;
    }
}

#[cfg(test)]
mod tests {
    use super::Draft;
    use crate::screens::workspace::composer::document::{Chip, Node};
    use crate::screens::workspace::composer::mention::Kind;

    fn typed(text: &str) -> Draft {
        let mut draft = Draft::default();
        draft.edit.insert(text);
        draft
    }

    fn file(path: &str) -> Chip {
        Chip::File {
            path: path.to_owned(),
        }
    }

    #[test]
    fn a_picked_mention_becomes_a_chip_with_one_space_after_it() {
        let mut draft = typed("see @ret now");
        draft.edit.set_caret(8);
        let trigger = draft.trigger().expect("a mention");
        assert_eq!(trigger.kind, Kind::File);
        draft.insert_chip(Some(trigger.range), file("src/retry.rs"));
        assert_eq!(draft.edit.text, "see retry.rs now");
        assert_eq!(draft.document().for_agent(), "see @src/retry.rs now");
        assert_eq!(draft.document().for_reader(), "see {retry.rs} now");
        assert_eq!(draft.edit.range(), (13, 13), "the caret is after the space");
    }

    #[test]
    fn a_chip_is_not_a_mention_and_a_deleted_chip_is_gone() {
        let mut draft = Draft::default();
        draft.insert_chip(None, Chip::Command { name: "review".to_owned() });
        draft.edit.set_caret(7);
        assert!(draft.trigger().is_none(), "the caret sits right after the chip");
        draft.edit.replace_text("");
        assert!(draft.is_blank());
        assert_eq!(draft.document().0, Vec::new());
    }

    #[test]
    fn an_unsent_message_comes_back_ahead_of_newer_text() {
        let mut unsent = typed("first ");
        unsent.insert_chip(None, file("a/b.rs"));
        let mut draft = typed("second");
        draft.restore(unsent.clone());
        assert_eq!(draft.document().for_agent(), "first @a/b.rs \nsecond");
        let mut empty = Draft::default();
        empty.restore(unsent);
        assert_eq!(
            empty.document().0.last(),
            Some(&Node::Text(" ".to_owned())),
            "nothing is added to an empty draft"
        );
    }
}
