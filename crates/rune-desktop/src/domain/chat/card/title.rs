//! The verb and the target of a card, read from its title.
//!
//! Providers title a tool call with the tool's own name (`Bash ls`,
//! `Edit src/a.rs`) or with a ready sentence (`Ran ls`). Neither is a typed
//! field, so this is the one place that reads them.

use super::super::row::RowKind;
use super::{Verb, is_terminal, shell};
use crate::domain::text::base_name;

/// Tool names providers put first in a title, and what each one does.
const TOOL_VERBS: [(&str, Verb); 15] = [
    ("bash", Verb::Ran),
    ("shell", Verb::Ran),
    ("exec", Verb::Ran),
    ("exec_command", Verb::Ran),
    ("read", Verb::Read),
    ("ls", Verb::Read),
    ("glob", Verb::Read),
    ("grep", Verb::Searched),
    ("search", Verb::Searched),
    ("write", Verb::Wrote),
    ("create", Verb::Wrote),
    ("edit", Verb::Edited),
    ("multiedit", Verb::Edited),
    ("notebookedit", Verb::Edited),
    ("apply_patch", Verb::Edited),
];

/// Titles that already start with what was done.
const SENTENCE_VERBS: [(&str, Verb); 9] = [
    ("Asked", Verb::Asked),
    ("Ran", Verb::Ran),
    ("Read", Verb::Read),
    ("Used", Verb::Used),
    ("Opened", Verb::Opened),
    ("Added", Verb::Added),
    ("Edited", Verb::Edited),
    ("Deleted", Verb::Deleted),
    ("Searched", Verb::Searched),
];

/// The tool whose card is the agent's checklist.
const TODO_TOOL: &str = "TodoWrite";

/// Whether `title` names the to-do tool.
#[must_use]
pub fn is_todo_tool(title: &str) -> bool {
    split_head(title.trim()).0 == TODO_TOOL
}

/// The verb when nothing in the title says one.
const fn default_verb(kind: RowKind) -> Verb {
    match kind {
        RowKind::Command | RowKind::Process => Verb::Ran,
        RowKind::Background => Verb::Background,
        RowKind::Error => Verb::Error,
        RowKind::Retry => Verb::Retrying,
        RowKind::File => Verb::Read,
        RowKind::Diff => Verb::Edited,
        RowKind::HookFeedback => Verb::Hook,
        _ => Verb::Used,
    }
}

/// The first word of a title and everything after it.
fn split_head(title: &str) -> (&str, &str) {
    match title.split_once(' ') {
        Some((head, rest)) => (head, rest.trim()),
        None => (title, ""),
    }
}

/// A provider's tool name is capitalised (`Bash`, `LS`) or snake case
/// (`apply_patch`). A program typed at a shell is neither, so a bare `ls`
/// keeps its name.
fn tool_verb(head: &str) -> Option<Verb> {
    let named = head.starts_with(|first: char| first.is_ascii_uppercase()) || head.contains('_');
    if !named {
        return None;
    }
    let lower = head.to_ascii_lowercase();
    let lower = if lower == "patch" {
        "apply_patch"
    } else {
        lower.as_str()
    };
    TOOL_VERBS
        .iter()
        .find(|(name, _)| *name == lower)
        .map(|(_, verb)| *verb)
}

fn sentence_verb(head: &str) -> Option<Verb> {
    SENTENCE_VERBS
        .iter()
        .find(|(word, _)| *word == head)
        .map(|(_, verb)| *verb)
}

/// A card about one file shows the file's name, not its whole path: the
/// workspace is the same for every row. Anything with a space is not a lone
/// path and is left alone.
fn file_target(kind: RowKind, target: &str) -> String {
    let target = target.trim();
    let one_file = matches!(kind, RowKind::File | RowKind::Diff);
    if !one_file || target.is_empty() || target.contains(char::is_whitespace) {
        return target.to_owned();
    }
    base_name(target).to_owned()
}

/// What a card of `kind` titled `title` did, and to what.
#[must_use]
pub fn verb_and_target(kind: RowKind, title: &str) -> (Verb, String) {
    // The daemon's title only says what the verb does. Why is in the body.
    if kind == RowKind::Retry {
        return (Verb::Retrying, String::new());
    }
    let title = title.trim();
    let (head, rest) = split_head(title);
    let tool = tool_verb(head);
    let sentence = sentence_verb(head);
    if is_terminal(kind) {
        // The command decides whether it was a read, so the tool's name or
        // a leading "Ran" comes off before the command is looked at.
        let command = if tool.is_some() || sentence == Some(Verb::Ran) {
            rest
        } else {
            title
        };
        if let Some(read) = shell::read_only_target(command) {
            return (Verb::Read, read);
        }
        if let Some(verb) = tool {
            return (verb, command.to_owned());
        }
    }
    match sentence.or(tool) {
        Some(verb) => (verb, file_target(kind, rest)),
        None => (default_verb(kind), title.to_owned()),
    }
}
