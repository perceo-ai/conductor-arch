//! What an event row says: the verb, the target, the icon and the body.
//!
//! The daemon sends a card as a class, a title and a body, all written for
//! people. Everything this app recovers from that text is recovered here
//! and nowhere else, behind typed values, so the views never look inside a
//! title. Each submodule is one heuristic with its tests. CLEANUP.md §5
//! asks the daemon for the typed fields that would retire them.
//!
//! - [`title`]: the verb and the target from a card's title.
//! - [`shell`]: whether a command only reads, and which files it names.
//! - [`subagent`]: which cards delegate, and the report inside the frame.
//! - [`todo`]: the checklist a to-do card carries.
//! - [`watch`]: an Archductor watch digest.
//! - [`marker`]: `{file.ext}` markers in a sent message.

pub mod marker;
mod sed;
pub mod shell;
pub mod subagent;
pub mod title;
pub mod todo;
pub mod watch;

use super::row::{Row, RowKind};
use todo::Todo;

/// What the agent did, as the word in front of a card's target.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Verb {
    Ran,
    Read,
    Searched,
    Wrote,
    Edited,
    Asked,
    Used,
    Opened,
    Added,
    Deleted,
    /// A task running behind the turn.
    Background,
    Error,
    /// Waiting to ask the provider's API again.
    Retrying,
    Hook,
    /// Work handed to another agent.
    Subagent,
    /// The agent's own checklist.
    Todos,
}

/// Which picture a card carries. The view maps each to an icon.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Glyph {
    Terminal,
    File,
    Diff,
    Tool,
    Hook,
    Subagent,
    Delegation,
    Error,
    Retry,
    Todos,
}

/// How an open card's body is drawn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Body {
    /// Nothing to open.
    None,
    /// Terminal output, colour codes and all.
    Output(String),
    /// Plain text, as produced.
    Text(String),
    /// A unified diff.
    Diff(String),
    /// A subagent's report, or what a subagent said: markdown.
    Report(String),
    Todos(Vec<Todo>),
}

/// The header of an event row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Card {
    pub verb: Verb,
    /// What the verb was done to. One line; may be empty.
    pub target: String,
    pub glyph: Glyph,
    /// The card handed work to a subagent, and its rows are that agent's.
    pub delegation: bool,
    /// For a to-do card: how many items are done, of how many.
    pub progress: Option<(usize, usize)>,
}

impl Card {
    /// Read the header out of `row`.
    #[must_use]
    pub fn of(row: &Row) -> Self {
        if subagent::delegates(row) {
            return Self {
                verb: Verb::Subagent,
                target: subagent::task(&row.title),
                glyph: Glyph::Delegation,
                delegation: true,
                progress: None,
            };
        }
        if let Some(todos) = todos(row) {
            let done = todos
                .iter()
                .filter(|item| item.state == todo::State::Done)
                .count();
            return Self {
                verb: Verb::Todos,
                target: String::new(),
                glyph: Glyph::Todos,
                delegation: false,
                progress: Some((done, todos.len())),
            };
        }
        let (verb, target) = title::verb_and_target(row.kind, &row.title);
        Self {
            verb,
            target,
            glyph: glyph(row.kind),
            delegation: false,
            progress: None,
        }
    }
}

/// A thought as plain text. Providers mark headings in their reasoning
/// with `**`; a thought is not drawn as markdown, so the marks go.
#[must_use]
pub fn thought(body: &str) -> String {
    body.replace("**", "").trim().to_owned()
}

/// How many backticks fence `text` as a code block: one more than the
/// longest run inside it, and never fewer than three.
#[must_use]
pub fn fence_length(text: &str) -> usize {
    let mut longest = 0;
    let mut run = 0;
    for character in text.chars() {
        run = if character == '`' { run + 1 } else { 0 };
        longest = longest.max(run);
    }
    (longest + 1).max(3)
}

/// Whether there is anything to open the card for.
#[must_use]
pub fn opens(row: &Row) -> bool {
    !row.body.trim().is_empty() || !row.children.is_empty()
}

/// The body of an open card. Parsed on demand: closed cards never pay.
#[must_use]
pub fn body(row: &Row) -> Body {
    if row.body.trim().is_empty() {
        return Body::None;
    }
    if !row.children.is_empty() || row.kind == RowKind::NestedTranscript {
        return Body::Report(subagent::report(&row.body));
    }
    if let Some(todos) = todos(row) {
        return Body::Todos(todos);
    }
    match row.kind {
        RowKind::Diff => Body::Diff(row.body.clone()),
        kind if is_terminal(kind) => Body::Output(row.body.clone()),
        _ => Body::Text(row.body.clone()),
    }
}

/// Cards whose body is what a terminal printed.
#[must_use]
pub const fn is_terminal(kind: RowKind) -> bool {
    matches!(
        kind,
        RowKind::Command | RowKind::Process | RowKind::Background
    )
}

fn todos(row: &Row) -> Option<Vec<Todo>> {
    (row.kind == RowKind::Tool && title::is_todo_tool(&row.title))
        .then(|| todo::parse(&row.body))
        .flatten()
}

const fn glyph(kind: RowKind) -> Glyph {
    match kind {
        RowKind::Command | RowKind::Process | RowKind::Background => Glyph::Terminal,
        RowKind::File => Glyph::File,
        RowKind::Diff => Glyph::Diff,
        RowKind::HookFeedback => Glyph::Hook,
        RowKind::Subagent | RowKind::NestedTranscript => Glyph::Subagent,
        RowKind::Error => Glyph::Error,
        RowKind::Retry => Glyph::Retry,
        _ => Glyph::Tool,
    }
}

#[cfg(test)]
mod tests;
