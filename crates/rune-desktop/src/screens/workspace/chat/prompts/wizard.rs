//! The answers to a batch of questions, while the reader works through it.
//!
//! One question shows at a time. Nothing is sent until every question has
//! an answer: a partial reply would hand the agent silence for the
//! questions it still needs.

use archductor_core::archcar::harness_contract::{InteractionAnswer, InteractionQuestion};
use rune::TextEdit;

/// What has been picked and typed so far.
#[derive(Clone, Default, PartialEq)]
pub struct Wizard {
    index: usize,
    /// Per question, the options picked, by position.
    picked: Vec<Vec<usize>>,
    /// Per question, the reader's own answer.
    pub other: Vec<TextEdit>,
}

impl std::fmt::Debug for Wizard {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Wizard")
            .field("index", &self.index)
            .field("picked", &self.picked)
            .finish_non_exhaustive()
    }
}

impl Wizard {
    #[must_use]
    pub fn new(questions: usize) -> Self {
        Self {
            index: 0,
            picked: vec![Vec::new(); questions],
            other: vec![TextEdit::default(); questions],
        }
    }

    /// The question on show.
    #[must_use]
    pub fn index(&self, questions: &[InteractionQuestion]) -> usize {
        self.index.min(questions.len().saturating_sub(1))
    }

    /// The page the reader is on, for telling whether a step moved it.
    #[must_use]
    pub const fn page(&self) -> usize {
        self.index
    }

    #[must_use]
    pub fn is_last(&self, questions: &[InteractionQuestion]) -> bool {
        self.index(questions) + 1 >= questions.len()
    }

    #[must_use]
    pub fn is_picked(&self, question: usize, option: usize) -> bool {
        self.picked
            .get(question)
            .is_some_and(|picked| picked.contains(&option))
    }

    /// Pick `option` of the question on show, or let go of it. A question
    /// that takes one answer swaps; one that takes several adds.
    pub fn toggle(&mut self, questions: &[InteractionQuestion], option: usize) {
        let index = self.index(questions);
        let Some(question) = questions.get(index) else {
            return;
        };
        if option >= question.options.len() {
            return;
        }
        let Some(picked) = self.picked.get_mut(index) else {
            return;
        };
        if let Some(at) = picked.iter().position(|have| *have == option) {
            picked.remove(at);
        } else {
            if !question.multi_select {
                picked.clear();
            }
            picked.push(option);
            picked.sort_unstable();
        }
    }

    /// Show the next question, or the one before.
    pub fn go(&mut self, questions: &[InteractionQuestion], forward: bool) {
        let index = self.index(questions);
        // The field leaves the screen with its question. It must not take
        // the keyboard back when the reader pages to it again.
        if let Some(edit) = self.other.get_mut(index) {
            edit.focused = false;
        }
        self.index = if forward {
            (index + 1).min(questions.len().saturating_sub(1))
        } else {
            index.saturating_sub(1)
        };
    }

    /// The answer to question `index`: the labels picked, in the order the
    /// options are listed, then anything typed.
    #[must_use]
    pub fn values(&self, questions: &[InteractionQuestion], index: usize) -> Vec<String> {
        let Some(question) = questions.get(index) else {
            return Vec::new();
        };
        let picked = self.picked.get(index).map(Vec::as_slice).unwrap_or_default();
        let mut values: Vec<String> = picked
            .iter()
            .filter_map(|option| question.options.get(*option))
            .map(|option| option.label.clone())
            .collect();
        let typed = self.other.get(index).map_or("", |edit| edit.text.trim());
        if question.allow_other && !typed.is_empty() {
            values.push(typed.to_owned());
        }
        values
    }

    #[must_use]
    pub fn is_answered(&self, questions: &[InteractionQuestion], index: usize) -> bool {
        !self.values(questions, index).is_empty()
    }

    /// The first question with no answer yet.
    #[must_use]
    pub fn first_gap(&self, questions: &[InteractionQuestion]) -> Option<usize> {
        (0..questions.len()).find(|index| !self.is_answered(questions, *index))
    }

    /// "Next" or "Submit" was pressed. Returns every answer once there is
    /// one for each question; until then it moves to the next question, or
    /// from the last one to the first gap.
    pub fn advance(&mut self, questions: &[InteractionQuestion]) -> Option<Vec<InteractionAnswer>> {
        let index = self.index(questions);
        if !self.is_answered(questions, index) {
            return None;
        }
        if !self.is_last(questions) {
            self.go(questions, true);
            return None;
        }
        if let Some(gap) = self.first_gap(questions) {
            self.index = gap;
            return None;
        }
        Some(
            questions
                .iter()
                .enumerate()
                .map(|(index, question)| InteractionAnswer {
                    question_id: question.id.clone(),
                    values: self.values(questions, index),
                })
                .collect(),
        )
    }
}
