//! The checklist a to-do card carries.
//!
//! Core writes one item per line: `[x] done`, `[~] under way`, `[ ] not
//! started`.

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum State {
    Open,
    Active,
    Done,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Todo {
    pub state: State,
    pub text: String,
}

const MARKS: [(&str, State); 3] = [
    ("[x]", State::Done),
    ("[~]", State::Active),
    ("[ ]", State::Open),
];

/// The items in `body`, or `None` when any line is not an item: a body in
/// some other shape is shown as it came.
#[must_use]
pub fn parse(body: &str) -> Option<Vec<Todo>> {
    let items: Option<Vec<Todo>> = body
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(item)
        .collect();
    items.filter(|items| !items.is_empty())
}

fn item(line: &str) -> Option<Todo> {
    let line = line.trim();
    MARKS.iter().find_map(|(mark, state)| {
        line.strip_prefix(mark).map(|text| Todo {
            state: *state,
            text: text.trim().to_owned(),
        })
    })
}
