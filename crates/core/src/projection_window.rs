//! Serving only the newest part of a chat's projected timeline.
//!
//! A projection is built over the whole thread — it has to be, because a record
//! arriving late can change an earlier item and turn durations are computed
//! across the whole set — but a client does not read the whole thread. The
//! desktop timeline mounts a window of the newest rows (`TIMELINE_WINDOW_SIZE`)
//! and extends it when the reader scrolls back, so shipping every row made the
//! transfer the length of the history.
//!
//! An early uncontrolled run on a real 19,260-item thread measured one
//! `GetChatProjection` at 38MB and 39 seconds; a later controlled run on a
//! 3,253-row projection measured 1,781 ms for the same unwindowed request
//! (see PR #284's Validation). The two runs differ in row count and
//! environment, so neither figure bounds any given thread's cost — and the
//! desktop still fires this request on every refresh tick of a streaming
//! turn. Windowing aims to make a long chat's transfer cost track its window
//! rather than its full length, but the server still processes the whole
//! projection before selecting the tail, so the measured gain here is on
//! transfer size more than server latency.
//!
//! The window counts *top-level* rows, the same unit the client windows by, and
//! always carries a kept row's nested rows with it. A subagent's rows name the
//! Agent card that spawned them; cutting a parent loose from its children would
//! not shrink the payload meaningfully and would promote the orphans to
//! top-level rows in the client, which nests by "is my parent in this set".

use std::collections::HashSet;

use crate::archcar::protocol::ArchcarProjectionItem;
use crate::provider_projection::ProviderProjectionItem;

trait WindowItem {
    fn id(&self) -> &str;
    fn parent_id(&self) -> Option<&str>;
    fn render_class(&self) -> &str;
    fn status(&self) -> &str;
    fn background_agent(&self) -> bool;
}

impl WindowItem for ArchcarProjectionItem {
    fn id(&self) -> &str {
        &self.id
    }
    fn parent_id(&self) -> Option<&str> {
        self.parent_id.as_deref()
    }
    fn render_class(&self) -> &str {
        &self.render_class
    }
    fn status(&self) -> &str {
        &self.status
    }
    fn background_agent(&self) -> bool {
        self.background_agent
    }
}

impl WindowItem for ProviderProjectionItem {
    fn id(&self) -> &str {
        &self.id
    }
    fn parent_id(&self) -> Option<&str> {
        self.parent_id.as_deref()
    }
    fn render_class(&self) -> &str {
        self.render_class.as_str()
    }
    fn status(&self) -> &str {
        self.status.as_str()
    }
    fn background_agent(&self) -> bool {
        self.background_agent
    }
}

pub(crate) fn window_provider_items(
    items: Vec<ProviderProjectionItem>,
    limit: Option<usize>,
) -> (Vec<ProviderProjectionItem>, usize, usize, bool) {
    let total = count_items(&items);
    let active = count_active_subagents(&items);
    let leading = limit
        .map(|limit| has_leading_user_turn(&items, limit))
        .unwrap_or(false);
    let items = match limit {
        Some(limit) => tail_items(items, limit),
        None => items,
    };
    (items, total, active, leading)
}

/// Rows with no parent in the set — what the client draws as the timeline.
///
/// A row whose `parent_id` names something absent is top-level here for the
/// same reason it is there: nesting it under a card nobody has would hide it.
pub fn count_top_level(items: &[ArchcarProjectionItem]) -> usize {
    count_items(items)
}

fn count_items<T: WindowItem>(items: &[T]) -> usize {
    let ids: HashSet<&str> = items.iter().map(WindowItem::id).collect();
    items.iter().filter(|item| !is_nested(*item, &ids)).count()
}

pub fn active_subagent_count(items: &[ArchcarProjectionItem]) -> usize {
    count_active_subagents(items)
}

fn count_active_subagents<T: WindowItem>(items: &[T]) -> usize {
    items
        .iter()
        .filter(|item| {
            item.status() == "running"
                && (item.background_agent()
                    || (item.render_class() == "nested_transcript_card")
                    || (item.render_class() == "subagent_card"
                        && item.parent_id().unwrap_or_default().is_empty()))
        })
        .count()
}

pub fn leading_user_turn(items: &[ArchcarProjectionItem], limit: usize) -> bool {
    has_leading_user_turn(items, limit)
}

fn has_leading_user_turn<T: WindowItem>(items: &[T], limit: usize) -> bool {
    if limit == 0 {
        return false;
    }
    let ids: HashSet<&str> = items.iter().map(WindowItem::id).collect();
    let omitted = count_items(items).saturating_sub(limit);
    items
        .iter()
        .filter(|item| !is_nested(*item, &ids))
        .take(omitted)
        .any(|item| item.render_class() == "user_chat")
}

/// The last `limit` top-level rows, with every row nested under them.
///
/// Order is preserved, and a kept parent's children are kept wherever they sit
/// — a card whose children were written before it is unusual but must not lose
/// them. `limit` of zero yields nothing; a `limit` at or above the top-level
/// count yields the whole set unchanged.
pub fn tail_top_level(
    items: Vec<ArchcarProjectionItem>,
    limit: usize,
) -> Vec<ArchcarProjectionItem> {
    tail_items(items, limit)
}

fn tail_items<T: WindowItem>(items: Vec<T>, limit: usize) -> Vec<T> {
    let ids: HashSet<&str> = items.iter().map(WindowItem::id).collect();
    let mut keep: HashSet<String> = HashSet::new();
    let mut seen = 0usize;
    for item in items.iter().rev() {
        if is_nested(item, &ids) {
            continue;
        }
        if seen == limit {
            break;
        }
        seen += 1;
        keep.insert(item.id().to_owned());
    }
    if seen == 0 {
        return Vec::new();
    }
    // Descendants of kept rows, transitively: a subagent card inside a kept
    // card has rows of its own.
    let mut changed = true;
    while changed {
        changed = false;
        for item in &items {
            if keep.contains(item.id()) {
                continue;
            }
            let Some(parent) = item.parent_id() else {
                continue;
            };
            if parent != item.id() && keep.contains(parent) {
                keep.insert(item.id().to_owned());
                changed = true;
            }
        }
    }
    items
        .into_iter()
        .filter(|item| keep.contains(item.id()))
        .collect()
}

fn is_nested<T: WindowItem>(item: &T, ids: &HashSet<&str>) -> bool {
    match item.parent_id() {
        Some(parent) => parent != item.id() && ids.contains(parent),
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(id: &str, parent: Option<&str>) -> ArchcarProjectionItem {
        ArchcarProjectionItem {
            id: id.to_owned(),
            sequence: 0,
            render_class: "assistant_chat".to_owned(),
            role_label: "assistant".to_owned(),
            title: String::new(),
            body: String::new(),
            status: "complete".to_owned(),
            stream_state: "complete".to_owned(),
            timeline_seq: None,
            parent_id: parent.map(|p| p.to_owned()),
            background_agent: false,
            images: Vec::new(),
            origin: None,
            unread: false,
            exit_code: None,
            background_task: None,
        }
    }

    fn ids(items: &[ArchcarProjectionItem]) -> Vec<&str> {
        items.iter().map(|item| item.id.as_str()).collect()
    }

    #[test]
    fn counts_only_rows_the_client_draws_as_top_level() {
        let items = vec![
            item("a", None),
            item("a1", Some("a")),
            item("b", None),
            // Parent absent from the set, so the client shows it top-level.
            item("orphan", Some("gone")),
        ];
        assert_eq!(count_top_level(&items), 3);
    }

    #[test]
    fn activity_and_turn_boundary_include_omitted_rows() {
        let mut user = item("user", None);
        user.render_class = "user_chat".to_owned();
        let mut agent = item("agent", None);
        agent.render_class = "subagent_card".to_owned();
        agent.status = "running".to_owned();
        let mut prompt = item("prompt", Some("agent"));
        prompt.render_class = "subagent_card".to_owned();
        prompt.status = "running".to_owned();
        let mut command = item("command", None);
        command.render_class = "background_card".to_owned();
        command.status = "running".to_owned();
        let items = vec![user, agent, prompt, command, item("answer", None)];
        assert_eq!(active_subagent_count(&items), 1);
        assert!(leading_user_turn(&items, 1));
        assert!(!leading_user_turn(&items, 4));
        assert!(!leading_user_turn(&items, 0));
    }

    #[test]
    fn keeps_the_newest_top_level_rows_with_their_children() {
        let items = vec![
            item("a", None),
            item("a1", Some("a")),
            item("b", None),
            item("b1", Some("b")),
            item("c", None),
        ];
        let kept = tail_top_level(items, 2);
        assert_eq!(ids(&kept), vec!["b", "b1", "c"]);
    }

    #[test]
    fn keeps_nested_rows_transitively() {
        let items = vec![
            item("old", None),
            item("card", None),
            item("sub", Some("card")),
            item("sub-tool", Some("sub")),
        ];
        let kept = tail_top_level(items, 1);
        assert_eq!(ids(&kept), vec!["card", "sub", "sub-tool"]);
    }

    #[test]
    fn keeps_a_child_written_before_its_parent() {
        let items = vec![
            item("old", None),
            item("early-child", Some("card")),
            item("card", None),
        ];
        let kept = tail_top_level(items, 1);
        assert_eq!(ids(&kept), vec!["early-child", "card"]);
    }

    #[test]
    fn a_limit_past_the_end_changes_nothing() {
        let items = vec![item("a", None), item("a1", Some("a")), item("b", None)];
        let kept = tail_top_level(items.clone(), 50);
        assert_eq!(ids(&kept), ids(&items));
    }

    #[test]
    fn a_zero_limit_yields_nothing() {
        let items = vec![item("a", None)];
        assert!(tail_top_level(items, 0).is_empty());
    }

    #[test]
    fn an_item_naming_itself_as_parent_stays_top_level() {
        let items = vec![item("a", None), item("self", Some("self"))];
        assert_eq!(count_top_level(&items), 2);
        assert_eq!(ids(&tail_top_level(items, 1)), vec!["self"]);
    }
}
