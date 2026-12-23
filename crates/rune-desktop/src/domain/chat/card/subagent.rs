//! Cards that hand work to a subagent, and the report that comes back.

use super::super::row::{Row, RowKind};

/// What providers call the tool that starts a subagent. The word is
/// plumbing; what follows it is the task.
const TOOL_NAMES: [&str; 3] = ["Agent", "Task", "Subagent"];

/// How core titles the row holding the prompt a subagent was given.
const PROMPT_TITLE: &str = "Asked subagent";

/// Claude wraps a report in a frame that ends with this line.
const FRAME_START: &str = "[Subagent hand-back]";
const FRAME_END: &str = "The report follows:";

/// A handle for resuming the agent, on the last line of a report.
const HANDLE_PREFIX: &str = "agentId:";
const USAGE_OPEN: &str = "<usage>";
const USAGE_CLOSE: &str = "</usage>";

/// A card delegates when the rows under it are another agent's
/// conversation rather than its own output.
#[must_use]
pub fn delegates(row: &Row) -> bool {
    row.children
        .iter()
        .any(|child| matches!(child.kind, RowKind::Subagent | RowKind::NestedTranscript))
}

/// What the subagent was asked to do: the title without the tool's name.
#[must_use]
pub fn task(title: &str) -> String {
    let title = title.trim();
    match title.split_once(' ') {
        Some((tool, task)) if TOOL_NAMES.contains(&tool) => task.trim().to_owned(),
        _ => title.to_owned(),
    }
}

/// Whether a nested row is something the subagent did, as opposed to
/// something it said or the prompt it was handed.
#[must_use]
pub fn is_action(row: &Row) -> bool {
    match row.kind {
        RowKind::User | RowKind::Assistant | RowKind::Reasoning | RowKind::NestedTranscript => {
            false
        }
        RowKind::Subagent => row.title != PROMPT_TITLE,
        _ => true,
    }
}

/// How many things the subagent did.
#[must_use]
pub fn action_count(row: &Row) -> usize {
    row.children.iter().filter(|child| is_action(child)).count()
}

/// The newest thing the subagent did.
#[must_use]
pub fn latest_action(row: &Row) -> Option<&Row> {
    row.children.iter().rev().find(|child| is_action(child))
}

/// A report without the plumbing around it: the hand-back frame in front,
/// and the resume handle and token counts behind.
///
/// The frame is removed only as a prefix ending at its own marker, so a
/// forged frame further down cannot cut the text above it. The handle is
/// removed only as the last line, so an `agentId:` field in the report
/// itself stays.
#[must_use]
pub fn report(text: &str) -> String {
    let mut body = text;
    if body.trim_start().starts_with(FRAME_START)
        && let Some((_, after)) = body.split_once(FRAME_END)
    {
        body = after.trim_start_matches([' ', '\t']);
        body = body.strip_prefix('\n').unwrap_or(body);
    }
    let mut body = body.trim_end();
    if body.ends_with(USAGE_CLOSE)
        && let Some(open) = body.rfind(USAGE_OPEN)
    {
        body = body.get(..open).unwrap_or(body).trim_end();
    }
    let last_line = body.rfind('\n').map_or(0, |newline| newline + 1);
    if body
        .get(last_line..)
        .is_some_and(|line| line.starts_with(HANDLE_PREFIX))
    {
        body = body.get(..last_line).unwrap_or(body).trim_end();
    }
    super::super::text::visible(body)
}
