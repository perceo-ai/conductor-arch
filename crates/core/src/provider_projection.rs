use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};

use serde_json::Value;

use crate::archcar::protocol::ArchcarBackgroundTask;
use crate::provider_events::{ProviderEventKind, ProviderEventPhase, ProviderEventRecord};
use crate::redaction::redact_sensitive_text;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProviderProjectionCategory {
    UserMessage,
    AssistantMessage,
    Plan,
    Reasoning,
    Command,
    // Forward-compatible categories kept so new provider subtypes can map to
    // stable render classes without reshaping the public projection model.
    Process,
    FileRead,
    FileWrite,
    FilePatch,
    FileDiff,
    SearchOutput,
    McpTool,
    NativeTool,
    Skill,
    Plugin,
    Hook,
    /// What a hook said back into the conversation, as opposed to the hook
    /// lifecycle records above.
    HookFeedback,
    Subagent,
    NestedTranscript,
    BackgroundTerminal,
    BackgroundTask,
    Approval,
    Question,
    Web,
    Image,
    Usage,
    Cost,
    Context,
    RateLimit,
    /// The provider is waiting to ask its API again.
    Retry,
    Error,
    Status,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProviderProjectionStatus {
    Pending,
    Running,
    Complete,
    Failed,
    Canceled,
}

impl ProviderProjectionStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Running => "running",
            Self::Complete => "complete",
            Self::Failed => "failed",
            Self::Canceled => "canceled",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProviderProjectionStreamState {
    Snapshot,
    Streaming,
    Complete,
}

impl ProviderProjectionStreamState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Snapshot => "snapshot",
            Self::Streaming => "streaming",
            Self::Complete => "complete",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectionRenderClass {
    UserChat,
    AssistantChat,
    PlanCard,
    ReasoningCard,
    CommandCard,
    ProcessCard,
    FileCard,
    DiffCard,
    ToolCard,
    SkillCard,
    PluginCard,
    HookCard,
    HookFeedbackCard,
    SubagentCard,
    NestedTranscriptCard,
    BackgroundCard,
    PromptCard,
    WebCard,
    ImageCard,
    UsageCard,
    WarningCard,
    /// Shown only while it is the newest thing in the chat; see
    /// [`drop_settled_retries`].
    RetryCard,
    ErrorCard,
    StatusCard,
    FallbackCard,
}

impl ProjectionRenderClass {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::UserChat => "user_chat",
            Self::AssistantChat => "assistant_chat",
            Self::PlanCard => "plan_card",
            Self::ReasoningCard => "reasoning_card",
            Self::CommandCard => "command_card",
            Self::ProcessCard => "process_card",
            Self::FileCard => "file_card",
            Self::DiffCard => "diff_card",
            Self::ToolCard => "tool_card",
            Self::SkillCard => "skill_card",
            Self::PluginCard => "plugin_card",
            Self::HookCard => "hook_card",
            Self::HookFeedbackCard => "hook_feedback_card",
            Self::SubagentCard => "subagent_card",
            Self::NestedTranscriptCard => "nested_transcript_card",
            Self::BackgroundCard => "background_card",
            Self::PromptCard => "prompt_card",
            Self::WebCard => "web_card",
            Self::ImageCard => "image_card",
            Self::UsageCard => "usage_card",
            Self::WarningCard => "warning_card",
            Self::RetryCard => "retry_card",
            Self::ErrorCard => "error_card",
            Self::StatusCard => "status_card",
            Self::FallbackCard => "fallback_card",
        }
    }

    pub fn role_label(self) -> &'static str {
        match self {
            Self::UserChat => "user",
            Self::AssistantChat => "assistant",
            Self::PlanCard => "plan",
            Self::ReasoningCard => "reasoning",
            Self::CommandCard => "command",
            Self::ProcessCard => "process",
            Self::FileCard => "file",
            Self::DiffCard => "diff",
            Self::ToolCard => "tool",
            Self::SkillCard => "skill",
            Self::PluginCard => "plugin",
            Self::HookCard => "hook",
            Self::HookFeedbackCard => "hook",
            Self::SubagentCard => "subagent",
            Self::NestedTranscriptCard => "nested",
            Self::BackgroundCard => "background",
            Self::PromptCard => "prompt",
            Self::WebCard => "web",
            Self::ImageCard => "image",
            Self::UsageCard => "usage",
            Self::WarningCard => "warning",
            Self::RetryCard => "retry",
            Self::ErrorCard => "error",
            Self::StatusCard => "status",
            Self::FallbackCard => "unknown",
        }
    }
}

/// Provider subtype for a background task that is a subagent rather than a
/// shell command. Still contains `background_task`, so it projects to the same
/// background card.
pub const BACKGROUND_AGENT_TASK_SUBTYPE: &str = "background_task:agent";

/// What a backgrounded `Agent` card says in place of claude's launch receipt.
/// True only while the subagent works; once its task ends, the task's own
/// report replaces it.
pub const BACKGROUND_AGENT_LAUNCH_BODY: &str = "Working in the background.";

/// An image a provider event carries, named by what it is rather than by its
/// bytes.
///
/// A screenshot arrives as base64 inside the tool result, so a projection that
/// inlined it would push megabytes through every timeline refresh during a
/// streaming turn. The item carries this description instead; a client that
/// wants to draw the image asks for the bytes by index.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectionImage {
    /// MIME type the provider declared, e.g. `image/png`.
    pub media_type: String,
    /// Size of the decoded image in bytes, for a client that wants to warn
    /// before fetching a large one.
    pub bytes: usize,
}

/// Every image block anywhere inside a provider event, in document order.
///
/// Walked rather than read from a fixed path: claude nests images under
/// `message.content[].content[]` for a tool result but sends them at
/// `message.content[]` when a human attaches one, and MCP tools wrap theirs
/// another level down again. The shape that matters is the block itself —
/// `type: "image"` with base64 in `source.data`.
pub fn projection_images(value: &Value) -> Vec<ProjectionImage> {
    let mut found = Vec::new();
    collect_image_blocks(value, &mut found);
    found
        .into_iter()
        .map(|(media_type, data)| ProjectionImage {
            media_type: media_type.to_owned(),
            bytes: base64_decoded_len(data),
        })
        .collect()
}

/// The base64 payload and media type of one image inside a provider event,
/// indexed the way [`projection_images`] ordered them.
pub fn projection_image_data(value: &Value, index: usize) -> Option<(String, String)> {
    let mut found = Vec::new();
    collect_image_blocks(value, &mut found);
    found
        .get(index)
        .map(|(media_type, data)| ((*media_type).to_owned(), (*data).to_owned()))
}

fn collect_image_blocks<'a>(value: &'a Value, out: &mut Vec<(&'a str, &'a str)>) {
    match value {
        Value::Object(entries) => {
            if entries.get("type").and_then(Value::as_str) == Some("image") {
                let media_type = value
                    .pointer("/source/media_type")
                    .and_then(Value::as_str)
                    .unwrap_or("image/png");
                if let Some(data) = value.pointer("/source/data").and_then(Value::as_str) {
                    out.push((media_type, data));
                    return;
                }
            }
            for nested in entries.values() {
                collect_image_blocks(nested, out);
            }
        }
        Value::Array(values) => {
            for nested in values {
                collect_image_blocks(nested, out);
            }
        }
        _ => {}
    }
}

/// Decoded size of a base64 string, without decoding it.
fn base64_decoded_len(data: &str) -> usize {
    let len = data.trim_end().len();
    let padding = data
        .trim_end()
        .bytes()
        .rev()
        .take_while(|b| *b == b'=')
        .count();
    len / 4 * 3 - padding.min(2)
}

#[derive(Debug, Clone, PartialEq)]
pub struct ProviderProjectionEvent {
    pub canonical_id: String,
    pub sequence: u64,
    pub timeline_seq: Option<i64>,
    pub category: ProviderProjectionCategory,
    pub title: String,
    pub body: String,
    pub status: ProviderProjectionStatus,
    pub stream_state: ProviderProjectionStreamState,
    pub parent_id: Option<String>,
    pub nested_thread_id: Option<String>,
    pub raw_payload: Option<Value>,
    /// Images this event carries, described but not inlined.
    pub images: Vec<ProjectionImage>,
    pub background_agent: bool,
    /// Who wrote a user message, when it was not the person.
    pub origin: Option<String>,
    /// For a background *agent* task record: the canonical id of the `Agent`
    /// tool card that started it. The task and the tool call are one piece of
    /// work, so the card for the task folds into the tool's card.
    pub background_agent_card_for: Option<String>,
    /// How a command ended, when the provider says.
    pub exit_code: Option<i32>,
    /// The background work this card stands for, when it is that.
    pub background_task: Option<ArchcarBackgroundTask>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderProjectionItem {
    pub id: String,
    pub sequence: u64,
    pub timeline_seq: Option<i64>,
    pub category: ProviderProjectionCategory,
    pub render_class: ProjectionRenderClass,
    pub title: String,
    pub body: String,
    pub status: ProviderProjectionStatus,
    pub stream_state: ProviderProjectionStreamState,
    pub parent_id: Option<String>,
    pub nested_thread_id: Option<String>,
    pub raw_payload: Option<String>,
    pub inspectable: bool,
    /// Images the tool result held, in the order a client should draw them.
    /// The bytes are fetched by index; see [`ProjectionImage`].
    pub images: Vec<ProjectionImage>,
    /// A background card for a subagent, not a shell command.
    pub background_agent: bool,
    /// Who wrote a user message, when it was not the person.
    pub origin: Option<String>,
    /// How a command ended, when the provider says.
    pub exit_code: Option<i32>,
    /// The background work this card stands for, when it is that.
    pub background_task: Option<ArchcarBackgroundTask>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderProjection {
    pub items: Vec<ProviderProjectionItem>,
    pub signature: ProviderProjectionSignature,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderProjectionSignature {
    pub item_ids: Vec<String>,
    pub items: Vec<ProviderProjectionItemSignature>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderProjectionItemSignature {
    pub id: String,
    pub category: ProviderProjectionCategory,
    pub render_class: ProjectionRenderClass,
    pub status: ProviderProjectionStatus,
    pub stream_state: ProviderProjectionStreamState,
    pub parent_id: Option<String>,
    pub nested_thread_id: Option<String>,
    pub content_hash: u64,
}

pub fn provider_projection_from_records(records: &[ProviderEventRecord]) -> ProviderProjection {
    let items = provider_projection_items_from_records(records.iter(), true);
    let signature = projection_signature(&items);
    ProviderProjection { items, signature }
}

pub(crate) fn provider_chat_projection_from_records(
    records: &[ProviderEventRecord],
) -> Vec<ProviderProjectionItem> {
    provider_projection_items_from_records(records.iter(), false)
}

pub(crate) fn provider_chat_projection_from_iter<'a>(
    records: impl Iterator<Item = &'a ProviderEventRecord> + Clone,
) -> Vec<ProviderProjectionItem> {
    provider_projection_items_from_records(records, false)
}

fn provider_projection_items_from_records<'a>(
    records: impl Iterator<Item = &'a ProviderEventRecord> + Clone,
    include_raw_payload: bool,
) -> Vec<ProviderProjectionItem> {
    let turn_durations = provider_turn_durations(records.clone());
    render_provider_event_projection_items(
        records
            .map(|record| {
                provider_projection_event_from_record(
                    record,
                    turn_durations
                        .get(&provider_projection_canonical_id(record))
                        .copied(),
                    include_raw_payload,
                )
            })
            .collect(),
    )
}

pub fn render_provider_event_projection(
    events: Vec<ProviderProjectionEvent>,
) -> ProviderProjection {
    let items = render_provider_event_projection_items(events);
    let signature = projection_signature(&items);
    ProviderProjection { items, signature }
}

fn render_provider_event_projection_items(
    events: Vec<ProviderProjectionEvent>,
) -> Vec<ProviderProjectionItem> {
    finish_projection(merge_projection_events(events))
}

/// A background task card that folds into the `Agent` card that started it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct BackgroundFold {
    /// The task card's id.
    pub task: String,
    /// The `Agent` card it folds into.
    pub agent: String,
    /// Sequence of the first event that named the fold. Folds apply in
    /// `(sequence, task)` order, the order the merge meets them in.
    pub sequence: u64,
}

/// Every card merged from its events, before background folds are applied.
///
/// A card's merged state depends only on the events that share its id, which
/// is what lets the chat projection index rebuild one card at a time.
#[derive(Debug, Clone, Default)]
pub(crate) struct MergedProjection {
    /// Merged cards, in the order their first event was met.
    pub items: Vec<ProviderProjectionItem>,
    pub folds: Vec<BackgroundFold>,
}

pub(crate) fn merge_projection_events(events: Vec<ProviderProjectionEvent>) -> MergedProjection {
    let mut events = events;
    events.sort_by(|left, right| {
        left.sequence
            .cmp(&right.sequence)
            .then_with(|| left.canonical_id.cmp(&right.canonical_id))
    });

    let mut items = Vec::<ProviderProjectionItem>::new();
    let mut positions = HashMap::<String, usize>::new();
    // Background card id → the `Agent` card it duplicates. Insertion order is
    // preserved because folds are applied in order and a later fold can append
    // to a card an earlier one already wrote.
    let mut folds = Vec::<BackgroundFold>::new();
    // Which card ids already fold. A linear scan of `folds` per event made this
    // quadratic in the number of background cards, which is the bulk of the
    // projection cost on a long multi-agent chat.
    let mut background_agent_folded = HashSet::<String>::new();

    for event in events {
        let id = canonical_projection_id(&event);
        if let Some(agent_id) = event.background_agent_card_for.clone() {
            if background_agent_folded.insert(id.clone()) {
                folds.push(BackgroundFold {
                    task: id.clone(),
                    agent: agent_id,
                    sequence: event.sequence,
                });
            }
        }
        let mut item = projection_item_from_event(id.clone(), event);
        if let Some(index) = positions.get(&id).copied() {
            if item.body.trim().is_empty() && !items[index].body.trim().is_empty() {
                item.body = items[index].body.clone();
            }
            // A tool result carries the image; a later status update for the
            // same card does not, and must not erase it.
            if item.images.is_empty() {
                item.images = items[index].images.clone();
            }
            items[index] = ProviderProjectionItem {
                sequence: items[index].sequence,
                timeline_seq: items[index].timeline_seq.or(item.timeline_seq),
                background_agent: items[index].background_agent || item.background_agent,
                origin: items[index].origin.take().or(item.origin),
                exit_code: item.exit_code.or(items[index].exit_code),
                background_task: merge_background_task(
                    items[index].background_task.take(),
                    item.background_task,
                ),
                ..item
            };
        } else {
            positions.insert(id, items.len());
            items.push(item);
        }
    }
    for item in &mut items {
        explain_empty_error(item);
    }
    MergedProjection { items, folds }
}

/// The first record says when the work started, the newest whose it is.
fn merge_background_task(
    first: Option<ArchcarBackgroundTask>,
    next: Option<ArchcarBackgroundTask>,
) -> Option<ArchcarBackgroundTask> {
    match (first, next) {
        (Some(first), Some(next)) => Some(ArchcarBackgroundTask {
            session_id: next.session_id.or(first.session_id),
            ..first
        }),
        (first, next) => first.or(next),
    }
}

/// What an error card says when the provider sent an error and no reason.
pub const NO_REASON_BODY: &str = "The agent gave no reason.";

/// Titles that say only that something went wrong.
const BARE_ERROR_TITLES: [&str; 2] = ["Error", "Provider event"];

/// An error with nothing to read would leave the reader looking for more.
fn explain_empty_error(item: &mut ProviderProjectionItem) {
    if item.category == ProviderProjectionCategory::Error
        && item.body.trim().is_empty()
        && BARE_ERROR_TITLES.contains(&item.title.as_str())
    {
        item.body = NO_REASON_BODY.to_owned();
    }
}

/// Apply background folds and put the cards in timeline order.
pub(crate) fn finish_projection(merged: MergedProjection) -> Vec<ProviderProjectionItem> {
    let MergedProjection { mut items, folds } = merged;
    let positions = items
        .iter()
        .enumerate()
        .map(|(index, item)| (item.id.clone(), index))
        .collect::<HashMap<_, _>>();
    let folds = folds
        .into_iter()
        .map(|fold| (fold.task, fold.agent))
        .collect::<Vec<_>>();
    fold_background_agent_cards(&mut items, &positions, &folds);

    items.sort_by(|left, right| {
        left.sequence
            .cmp(&right.sequence)
            .then_with(|| left.id.cmp(&right.id))
    });
    items
}

/// The merged chat cards and folds for a set of records, with no raw payloads.
pub(crate) fn merge_chat_projection_records<'a>(
    records: impl Iterator<Item = &'a ProviderEventRecord> + Clone,
) -> MergedProjection {
    let turn_durations = provider_turn_durations(records.clone());
    merge_projection_events(
        records
            .map(|record| {
                provider_projection_event_from_record(
                    record,
                    turn_durations
                        .get(&provider_projection_canonical_id(record))
                        .copied(),
                    false,
                )
            })
            .collect(),
    )
}

/// The id of the card a record lands on.
pub(crate) fn provider_projection_item_id(record: &ProviderEventRecord) -> String {
    let id = provider_projection_canonical_id(record);
    let trimmed = id.trim();
    if trimmed.is_empty() {
        format!(
            "missing-canonical-id-{}",
            record.received_sequence.max(0) as u64
        )
    } else {
        trimmed.to_owned()
    }
}

/// Fold a background subagent's task card into the `Agent` card that started it.
///
/// Claude reports a backgrounded subagent twice: the `Agent` tool call gets a
/// card — the one the subagent's own commands and messages nest under — and the
/// task records for the same `tool_use_id` get a second, bare card saying the
/// same thing. Since `Agent` runs in the background by default, that was every
/// subagent shown twice.
///
/// The task records are still what says whether the subagent is *running*: the
/// `Agent` call itself returns a launch receipt at once. So the task card's
/// status and its agent mark move onto the `Agent` card — which keeps the chat
/// reading as busy while the subagent works — and the duplicate is dropped. A
/// backgrounded shell command keeps its own card: nothing else reports it.
///
/// Once the task ends, its report — the subagent's summary and the path its
/// output went to — moves over too, replacing the launch placeholder that is no
/// longer true (or following any other text the card had). While it runs the
/// card keeps its own body: the task's progress line would only repeat the
/// latest action the card's nested rows already show.
fn fold_background_agent_cards(
    items: &mut Vec<ProviderProjectionItem>,
    positions: &HashMap<String, usize>,
    folds: &[(String, String)],
) {
    let mut dropped = HashSet::<usize>::new();
    for (card_id, agent_id) in folds {
        let Some(card_index) = positions.get(card_id).copied() else {
            continue;
        };
        let Some(agent_index) = positions.get(agent_id).copied() else {
            // No `Agent` card for this task — a trimmed history, or a task the
            // provider started without one. The task card is all there is.
            continue;
        };
        let task = items[card_index].clone();
        apply_background_fold(&mut items[agent_index], &task);
        dropped.insert(card_index);
    }
    if dropped.is_empty() {
        return;
    }
    let mut index = 0;
    items.retain(|_| {
        let keep = !dropped.contains(&index);
        index += 1;
        keep
    });
}

/// Move a background task card's state onto the `Agent` card it duplicates.
pub(crate) fn apply_background_fold(
    agent: &mut ProviderProjectionItem,
    task: &ProviderProjectionItem,
) {
    let (status, stream_state) = (task.status, task.stream_state);
    let report = (!matches!(
        status,
        ProviderProjectionStatus::Pending | ProviderProjectionStatus::Running
    ))
    .then(|| task.body.trim().to_owned())
    .filter(|report| !report.is_empty());
    agent.background_agent = true;
    agent.background_task = task.background_task.clone();
    agent.status = status;
    agent.stream_state = stream_state;
    if let Some(report) = report {
        let body = agent.body.trim();
        agent.body = if body.is_empty() || body == BACKGROUND_AGENT_LAUNCH_BODY {
            report
        } else if body.contains(&report) {
            agent.body.clone()
        } else {
            format!("{body}\n\n{report}")
        };
    }
}

/// Drop user messages the provider echoes back to us.
///
/// Archcar records a user event the moment it writes an input — that is what
/// makes a sent message appear instantly. Claude, run with
/// `--replay-user-messages`, then echoes the same text back as its own user
/// record, so the timeline would show the message twice. Two user messages with
/// the same body inside one turn (no assistant reply between them) are that
/// echo; a genuine repeat send lands after the agent has answered.
pub fn drop_echoed_user_messages(
    items: Vec<ProviderProjectionItem>,
) -> Vec<ProviderProjectionItem> {
    let mut kept: Vec<ProviderProjectionItem> = Vec::with_capacity(items.len());
    let mut turn_user_bodies: Vec<String> = Vec::new();
    for item in items {
        match item.render_class {
            ProjectionRenderClass::UserChat => {
                let body = item.body.trim().to_owned();
                if !body.is_empty() && turn_user_bodies.contains(&body) {
                    continue;
                }
                turn_user_bodies.push(body);
            }
            ProjectionRenderClass::AssistantChat => turn_user_bodies.clear(),
            _ => {}
        }
        kept.push(item);
    }
    kept
}

/// Drop every retry notice that something newer has followed.
///
/// A notice says what the chat is waiting for. When the next attempt is
/// under way, has answered or has given up, that shows as a row of its own
/// and the wait is over. `items` are the rows the chat shows, in order.
pub fn drop_settled_retries(items: Vec<ProviderProjectionItem>) -> Vec<ProviderProjectionItem> {
    let last = items.len().saturating_sub(1);
    items
        .into_iter()
        .enumerate()
        .filter(|(index, item)| {
            *index == last || item.render_class != ProjectionRenderClass::RetryCard
        })
        .map(|(_, item)| item)
        .collect()
}

pub fn provider_projection_item_is_relevant_chat_event(item: &ProviderProjectionItem) -> bool {
    provider_projection_item_is_relevant_transcript_event(item)
        && !provider_projection_item_is_empty_user_message(item)
}

/// A user message with no text and no picture. Claude, run with
/// `--replay-user-messages`, replays a background task's
/// `<task-notification>` as a user record whose content is a bare string, so
/// it carries no text block and projects to a bubble with nothing in it. The
/// task's own card already says what happened; nobody typed this.
fn provider_projection_item_is_empty_user_message(item: &ProviderProjectionItem) -> bool {
    item.render_class == ProjectionRenderClass::UserChat
        && item.body.trim().is_empty()
        && item.images.is_empty()
}

/// What the text transcript keeps: every chat row, and the empty user
/// messages too, which it lists as background task updates.
pub fn provider_projection_item_is_relevant_transcript_event(
    item: &ProviderProjectionItem,
) -> bool {
    if provider_projection_item_is_parser_noise(item) {
        return false;
    }

    match item.render_class {
        ProjectionRenderClass::FallbackCard => false,
        ProjectionRenderClass::StatusCard => {
            matches!(
                item.status,
                ProviderProjectionStatus::Failed | ProviderProjectionStatus::Canceled
            ) || (item.title == "Turn" && !item.body.trim().is_empty())
        }
        // An assistant message whose content was only tool calls, or a thinking
        // block the provider withheld, projects to a bubble with nothing in it.
        // Empty prose is never worth a row.
        ProjectionRenderClass::AssistantChat
        | ProjectionRenderClass::ReasoningCard
        | ProjectionRenderClass::NestedTranscriptCard => !item.body.trim().is_empty(),
        _ => true,
    }
}

fn provider_projection_item_is_parser_noise(item: &ProviderProjectionItem) -> bool {
    match item.category {
        ProviderProjectionCategory::Skill | ProviderProjectionCategory::FileDiff => true,
        ProviderProjectionCategory::McpTool => {
            matches!(item.title.trim(), "MCP loading" | "MCP loaded")
        }
        _ => false,
    }
}

pub fn provider_projection_item_is_pending_interaction_event(
    item: &ProviderProjectionItem,
) -> bool {
    matches!(
        item.category,
        ProviderProjectionCategory::Approval | ProviderProjectionCategory::Question
    ) && matches!(
        item.status,
        ProviderProjectionStatus::Pending | ProviderProjectionStatus::Running
    )
}

pub fn provider_projection_item_text(item: &ProviderProjectionItem) -> String {
    match item.render_class {
        ProjectionRenderClass::UserChat | ProjectionRenderClass::AssistantChat => item.body.clone(),
        _ => {
            let mut text = item.title.clone();
            if !item.body.trim().is_empty() {
                if !text.is_empty() {
                    text.push('\n');
                }
                text.push_str(&item.body);
            }
            text
        }
    }
}

fn provider_projection_event_from_record(
    record: &ProviderEventRecord,
    turn_duration_ms: Option<u64>,
    include_raw_payload: bool,
) -> ProviderProjectionEvent {
    let category = provider_projection_category(record.kind, record.provider_subtype.as_deref());
    let raw_payload = (include_raw_payload
        && provider_projection_category_uses_raw_payload(category))
    .then(|| record.raw_json.clone());
    let body = provider_projection_record_body(record, turn_duration_ms);
    let background_agent =
        record.provider_subtype.as_deref() == Some(BACKGROUND_AGENT_TASK_SUBTYPE);
    ProviderProjectionEvent {
        canonical_id: provider_projection_canonical_id(record),
        images: projection_images(&record.raw_json),
        sequence: record.received_sequence.max(0) as u64,
        timeline_seq: record.timeline_seq,
        category,
        title: record
            .normalized_payload
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        body,
        status: command_status(record).unwrap_or_else(|| provider_projection_status(record.phase)),
        exit_code: provider_projection_exit_code(record),
        background_task: background_task(record),
        stream_state: provider_projection_stream_state(record.phase),
        parent_id: provider_projection_parent_id(record),
        nested_thread_id: record.parent_provider_thread_id.clone(),
        raw_payload,
        background_agent,
        origin: record
            .normalized_payload
            .get("origin")
            .and_then(Value::as_str)
            .filter(|_| record.kind == ProviderEventKind::UserInput)
            .map(str::to_owned),
        background_agent_card_for: background_agent
            .then(|| record.raw_json.get("tool_use_id").and_then(Value::as_str))
            .flatten()
            .map(|tool_use_id| provider_projection_item_canonical_id(record, tool_use_id)),
    }
}

/// How a Codex command ended. Codex reports every command that is over as
/// `item/completed`, and says on the item whether it worked.
fn command_status(record: &ProviderEventRecord) -> Option<ProviderProjectionStatus> {
    if record.kind != ProviderEventKind::CommandProcess {
        return None;
    }
    match record.raw_json.pointer("/params/item/status")?.as_str()? {
        "failed" => Some(ProviderProjectionStatus::Failed),
        "declined" => Some(ProviderProjectionStatus::Canceled),
        _ => None,
    }
}

/// The background work a record is about. Only Claude names its own, with a
/// `task_id` that [`HarnessControl::StopTask`] takes.
///
/// [`HarnessControl::StopTask`]: crate::archcar::harness_contract::HarnessControl::StopTask
fn background_task(record: &ProviderEventRecord) -> Option<ArchcarBackgroundTask> {
    let subtype = record.provider_subtype.as_deref()?;
    if record.kind != ProviderEventKind::GoalTask || !subtype.contains("background_task") {
        return None;
    }
    Some(ArchcarBackgroundTask {
        id: record.raw_json.get("task_id")?.as_str()?.to_owned(),
        started_at_ms: record.occurred_at_ms,
        session_id: record.process_id,
    })
}

/// The exit code of the command a record is about.
///
/// Codex sends it as a number. Claude writes it into the text: a failed
/// command's result starts with `Exit code 1`, and the notice that a
/// background command is over ends with `(exit code 0)` or `exit code 1`.
fn provider_projection_exit_code(record: &ProviderEventRecord) -> Option<i32> {
    let raw = &record.raw_json;
    let sent = ["/params/item/exitCode", "/params/exitCode"]
        .iter()
        .find_map(|pointer| raw.pointer(pointer)?.as_i64());
    if let Some(code) = sent {
        return i32::try_from(code).ok();
    }
    let is_background = record
        .provider_subtype
        .as_deref()
        .is_some_and(|subtype| subtype.contains("background_task"));
    if is_background {
        let summary = raw.get("summary")?.as_str()?.trim_end();
        let (_, code) = summary.trim_end_matches(')').rsplit_once("exit code ")?;
        return code.parse().ok();
    }
    if record.kind != ProviderEventKind::CommandProcess
        || record.phase != ProviderEventPhase::Failed
    {
        return None;
    }
    let body = record.normalized_payload.get("body")?.as_str()?;
    let first = body.trim_start().lines().next()?;
    first.strip_prefix("Exit code ")?.trim_end().parse().ok()
}

/// The canonical id a record with this provider item id would project to.
/// Two records that name the same item land on the same card.
fn provider_projection_item_canonical_id(record: &ProviderEventRecord, item_id: &str) -> String {
    let thread_id = record
        .provider_thread_id
        .as_deref()
        .or(record.parent_provider_thread_id.as_deref())
        .unwrap_or("-");
    format!("{}:{thread_id}:{item_id}", record.provider)
}

pub fn provider_projection_canonical_id(record: &ProviderEventRecord) -> String {
    let thread_id = record
        .provider_thread_id
        .as_deref()
        .or(record.parent_provider_thread_id.as_deref())
        .unwrap_or("-");
    if record.kind == ProviderEventKind::Turn {
        if let Some(turn_id) = record.provider_turn_id.as_deref() {
            return format!("{}:{thread_id}:turn:{turn_id}", record.provider);
        }
    }
    if let Some(item_id) = record.provider_item_id.as_deref() {
        return provider_projection_item_canonical_id(record, item_id);
    }
    if let Some(event_id) = record.provider_event_id.as_deref() {
        return format!("{}:{thread_id}:event:{event_id}", record.provider);
    }
    record.identity_key.clone()
}

fn provider_projection_record_body(
    record: &ProviderEventRecord,
    turn_duration_ms: Option<u64>,
) -> String {
    let body = record
        .normalized_payload
        .get("body")
        .or_else(|| record.normalized_payload.get("text"))
        .and_then(Value::as_str)
        .unwrap_or_default();
    if record.kind == ProviderEventKind::Turn && provider_event_phase_is_terminal(record.phase) {
        if let Some(duration_ms) = turn_duration_ms {
            let ended = format!(
                "{} in {}",
                provider_turn_terminal_label(record.phase),
                format_provider_turn_duration(duration_ms)
            );
            // How long a failed turn took must not hide why it failed.
            return if record.phase == ProviderEventPhase::Failed && !body.trim().is_empty() {
                format!("{ended}: {}", body.trim())
            } else {
                ended
            };
        }
    }
    body.to_owned()
}

fn provider_turn_durations<'a>(
    records: impl Iterator<Item = &'a ProviderEventRecord>,
) -> HashMap<String, u64> {
    let mut starts = HashMap::<String, u64>::new();
    let mut durations = HashMap::<String, u64>::new();
    let mut turn_records = records
        .filter(|record| record.kind == ProviderEventKind::Turn)
        .collect::<Vec<_>>();
    turn_records.sort_by(|left, right| provider_projection_record_order(left, right));
    for record in turn_records {
        let key = provider_projection_canonical_id(record);
        if provider_event_phase_is_active(record.phase) {
            starts
                .entry(key)
                .and_modify(|started_at| *started_at = (*started_at).min(record.occurred_at_ms))
                .or_insert(record.occurred_at_ms);
        } else if provider_event_phase_is_terminal(record.phase) {
            if let Some(started_at) = starts.get(&key).copied() {
                durations.insert(key, record.occurred_at_ms.saturating_sub(started_at));
            }
        }
    }
    durations
}

fn provider_projection_record_order(
    left: &ProviderEventRecord,
    right: &ProviderEventRecord,
) -> std::cmp::Ordering {
    provider_projection_record_sequence(left)
        .cmp(&provider_projection_record_sequence(right))
        .then_with(|| {
            provider_projection_canonical_id(left).cmp(&provider_projection_canonical_id(right))
        })
}

fn provider_projection_record_sequence(record: &ProviderEventRecord) -> u64 {
    record
        .provider_sequence
        .unwrap_or(record.received_sequence)
        .max(0) as u64
}

fn provider_event_phase_is_active(phase: ProviderEventPhase) -> bool {
    matches!(
        phase,
        ProviderEventPhase::Started | ProviderEventPhase::Delta | ProviderEventPhase::Progress
    )
}

fn provider_event_phase_is_terminal(phase: ProviderEventPhase) -> bool {
    matches!(
        phase,
        ProviderEventPhase::Completed
            | ProviderEventPhase::Failed
            | ProviderEventPhase::Declined
            | ProviderEventPhase::Interrupted
    )
}

fn provider_turn_terminal_label(phase: ProviderEventPhase) -> &'static str {
    match phase {
        ProviderEventPhase::Failed => "Failed",
        ProviderEventPhase::Declined => "Declined",
        ProviderEventPhase::Interrupted => "Interrupted",
        _ => "Completed",
    }
}

/// "840ms", "18.3s", "4m 12s". Shared with notifications, so a banner and the
/// turn row in the chat read the same duration.
pub fn format_provider_turn_duration(duration_ms: u64) -> String {
    if duration_ms < 1_000 {
        return format!("{duration_ms}ms");
    }
    if duration_ms < 60_000 {
        let seconds = duration_ms as f64 / 1_000.0;
        return format!("{seconds:.1}s");
    }
    let total_seconds = duration_ms / 1_000;
    let minutes = total_seconds / 60;
    let seconds = total_seconds % 60;
    format!("{minutes}m {seconds:02}s")
}

fn provider_projection_parent_id(record: &ProviderEventRecord) -> Option<String> {
    record.parent_provider_item_id.as_ref().map(|parent| {
        let thread_id = record
            .parent_provider_thread_id
            .as_deref()
            .or(record.provider_thread_id.as_deref())
            .unwrap_or("-");
        format!("{}:{thread_id}:{parent}", record.provider)
    })
}

fn provider_projection_category(
    kind: ProviderEventKind,
    provider_subtype: Option<&str>,
) -> ProviderProjectionCategory {
    let subtype = provider_subtype
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    match kind {
        ProviderEventKind::UserInput => ProviderProjectionCategory::UserMessage,
        ProviderEventKind::AssistantOutput => ProviderProjectionCategory::AssistantMessage,
        ProviderEventKind::PlanningReasoning if subtype.contains("plan") => {
            ProviderProjectionCategory::Plan
        }
        ProviderEventKind::PlanningReasoning => ProviderProjectionCategory::Reasoning,
        ProviderEventKind::CommandProcess
            if subtype_contains_any(&subtype, &["process/", "local_shell_call"]) =>
        {
            ProviderProjectionCategory::Process
        }
        ProviderEventKind::CommandProcess => ProviderProjectionCategory::Command,
        ProviderEventKind::TerminalRuntime => ProviderProjectionCategory::BackgroundTerminal,
        ProviderEventKind::FileSystem if subtype_contains_any(&subtype, &["write", "create"]) => {
            ProviderProjectionCategory::FileWrite
        }
        ProviderEventKind::FileSystem if subtype_contains_any(&subtype, &["patch", "edit"]) => {
            ProviderProjectionCategory::FilePatch
        }
        ProviderEventKind::FileSystem => ProviderProjectionCategory::FileRead,
        ProviderEventKind::DiffFileChange => ProviderProjectionCategory::FileDiff,
        ProviderEventKind::Tool => ProviderProjectionCategory::NativeTool,
        ProviderEventKind::Mcp => ProviderProjectionCategory::McpTool,
        ProviderEventKind::SkillPluginHook if subtype.contains("plugin") => {
            ProviderProjectionCategory::Plugin
        }
        ProviderEventKind::SkillPluginHook if subtype.contains("hook_feedback") => {
            ProviderProjectionCategory::HookFeedback
        }
        ProviderEventKind::SkillPluginHook if subtype.contains("hook") => {
            ProviderProjectionCategory::Hook
        }
        ProviderEventKind::SkillPluginHook => ProviderProjectionCategory::Skill,
        ProviderEventKind::ApprovalPermission => ProviderProjectionCategory::Approval,
        ProviderEventKind::SubagentCollaboration if subtype.contains("nested_transcript") => {
            ProviderProjectionCategory::NestedTranscript
        }
        ProviderEventKind::SubagentCollaboration => ProviderProjectionCategory::Subagent,
        ProviderEventKind::WebBrowserMedia
            if subtype_contains_any(&subtype, &["tool_search", "search_output"]) =>
        {
            ProviderProjectionCategory::SearchOutput
        }
        // Claude's own "[Image: original …]" note after an image tool result is
        // provider metadata about an image the read already showed, so it lands
        // in the timeline as status and never as a chat row.
        ProviderEventKind::WebBrowserMedia if subtype.contains("image_note") => {
            ProviderProjectionCategory::Status
        }
        ProviderEventKind::WebBrowserMedia
            if subtype_contains_any(&subtype, &["image", "media"]) =>
        {
            ProviderProjectionCategory::Image
        }
        ProviderEventKind::WebBrowserMedia => ProviderProjectionCategory::Web,
        ProviderEventKind::LimitFailure if subtype == "api_retry" => {
            ProviderProjectionCategory::Retry
        }
        ProviderEventKind::LimitFailure if subtype_contains_any(&subtype, &["rate", "limit"]) => {
            ProviderProjectionCategory::RateLimit
        }
        ProviderEventKind::LimitFailure if subtype.contains("usage") => {
            ProviderProjectionCategory::Usage
        }
        ProviderEventKind::LimitFailure => ProviderProjectionCategory::Error,
        ProviderEventKind::GoalTask if subtype.contains("background_task") => {
            ProviderProjectionCategory::BackgroundTask
        }
        ProviderEventKind::ThreadSession
        | ProviderEventKind::GoalTask
        | ProviderEventKind::Turn
        | ProviderEventKind::AccountAuth
        | ProviderEventKind::EnvironmentConfigModel => ProviderProjectionCategory::Status,
        ProviderEventKind::Unknown => ProviderProjectionCategory::Unknown,
    }
}

fn subtype_contains_any(subtype: &str, needles: &[&str]) -> bool {
    needles.iter().any(|needle| subtype.contains(needle))
}

fn provider_projection_category_uses_raw_payload(category: ProviderProjectionCategory) -> bool {
    matches!(
        category,
        ProviderProjectionCategory::Command
            | ProviderProjectionCategory::Process
            | ProviderProjectionCategory::FileRead
            | ProviderProjectionCategory::FileWrite
            | ProviderProjectionCategory::FilePatch
            | ProviderProjectionCategory::FileDiff
            | ProviderProjectionCategory::SearchOutput
            | ProviderProjectionCategory::McpTool
            | ProviderProjectionCategory::NativeTool
            | ProviderProjectionCategory::Skill
            | ProviderProjectionCategory::Plugin
            | ProviderProjectionCategory::Hook
            | ProviderProjectionCategory::Subagent
            | ProviderProjectionCategory::NestedTranscript
            | ProviderProjectionCategory::BackgroundTerminal
            | ProviderProjectionCategory::BackgroundTask
            | ProviderProjectionCategory::Approval
            | ProviderProjectionCategory::Question
            | ProviderProjectionCategory::Web
            | ProviderProjectionCategory::Image
            | ProviderProjectionCategory::RateLimit
            | ProviderProjectionCategory::Retry
            | ProviderProjectionCategory::Error
            | ProviderProjectionCategory::Unknown
    )
}

fn provider_projection_status(phase: ProviderEventPhase) -> ProviderProjectionStatus {
    match phase {
        ProviderEventPhase::Started | ProviderEventPhase::Progress | ProviderEventPhase::Delta => {
            ProviderProjectionStatus::Running
        }
        ProviderEventPhase::Completed => ProviderProjectionStatus::Complete,
        ProviderEventPhase::Failed => ProviderProjectionStatus::Failed,
        ProviderEventPhase::Declined | ProviderEventPhase::Interrupted => {
            ProviderProjectionStatus::Canceled
        }
        ProviderEventPhase::Unknown => ProviderProjectionStatus::Pending,
    }
}

fn provider_projection_stream_state(phase: ProviderEventPhase) -> ProviderProjectionStreamState {
    match phase {
        ProviderEventPhase::Started | ProviderEventPhase::Progress | ProviderEventPhase::Delta => {
            ProviderProjectionStreamState::Streaming
        }
        ProviderEventPhase::Completed
        | ProviderEventPhase::Failed
        | ProviderEventPhase::Declined
        | ProviderEventPhase::Interrupted => ProviderProjectionStreamState::Complete,
        ProviderEventPhase::Unknown => ProviderProjectionStreamState::Snapshot,
    }
}

fn canonical_projection_id(event: &ProviderProjectionEvent) -> String {
    let id = event.canonical_id.trim();
    if id.is_empty() {
        format!("missing-canonical-id-{}", event.sequence)
    } else {
        id.to_owned()
    }
}

/// Turn a file tool call's own arguments into something worth reading.
///
/// A provider streams a tool call's input as JSON fragments, which the store
/// concatenates, so a finished Write card's body is
/// `{"file_path": "…", "content": "…"}` and an Edit card's is the two strings it
/// swapped — one escaped line, with the interesting part buried in it. The
/// title already names the file; what the reader wants is the change. So show
/// the written text, or the replacement as a two-sided diff, and show nothing
/// at all for a read whose arguments are only the path it already displays.
///
/// Only a body that parses as a JSON object of known argument keys is touched:
/// a tool *result* ("The file … has been updated successfully.") and a body
/// still mid-stream are left exactly as they came.
fn readable_file_tool_arguments(
    category: ProviderProjectionCategory,
    body: &str,
) -> Option<String> {
    if !matches!(
        category,
        ProviderProjectionCategory::FileRead
            | ProviderProjectionCategory::FileWrite
            | ProviderProjectionCategory::FilePatch
    ) {
        return None;
    }
    let arguments = serde_json::from_str::<Value>(body.trim()).ok()?;
    let arguments = arguments.as_object()?;
    if !arguments.contains_key("file_path") && !arguments.contains_key("notebook_path") {
        return None;
    }
    let text = |key: &str| arguments.get(key).and_then(Value::as_str);

    if let Some(content) = text("content").or_else(|| text("new_source")) {
        return Some(content.to_owned());
    }
    if let Some(replacement) = replacement_diff(arguments) {
        return Some(replacement);
    }
    if let Some(edits) = arguments.get("edits").and_then(Value::as_array) {
        let blocks = edits
            .iter()
            .filter_map(|edit| replacement_diff(edit.as_object()?))
            .collect::<Vec<_>>();
        if !blocks.is_empty() {
            return Some(blocks.join("\n\n"));
        }
    }
    // A read's arguments are the path, an offset and a limit: the title says
    // the first and the card is about to show the file itself.
    Some(String::new())
}

/// `- old` / `+ new`, the way a diff reads, for one string swap.
fn replacement_diff(arguments: &serde_json::Map<String, Value>) -> Option<String> {
    let old = arguments.get("old_string").and_then(Value::as_str)?;
    let new = arguments.get("new_string").and_then(Value::as_str)?;
    let sided = |sign: char, text: &str| {
        text.lines()
            .map(|line| format!("{sign} {line}"))
            .collect::<Vec<_>>()
            .join("\n")
    };
    let mut out = sided('-', old);
    if !out.is_empty() && !new.is_empty() {
        out.push('\n');
    }
    out.push_str(&sided('+', new));
    Some(out)
}

fn projection_item_from_event(
    id: String,
    event: ProviderProjectionEvent,
) -> ProviderProjectionItem {
    let render_class = render_class_for_category(event.category);
    let mut title_source = event.title;
    let mut body = event.body;
    if event.category == ProviderProjectionCategory::Reasoning
        && body.trim().is_empty()
        && !title_source.trim().is_empty()
        && title_source.trim() != "Reasoning"
    {
        body = title_source;
        title_source = String::new();
    }
    if let Some(readable) = readable_file_tool_arguments(event.category, &body) {
        body = readable;
    }
    let title = projection_title(event.category, &title_source);
    let raw_payload = event
        .raw_payload
        .as_ref()
        .map(redacted_payload_display)
        .filter(|payload| !payload.trim().is_empty());
    let inspectable = raw_payload.is_some()
        || matches!(
            render_class,
            ProjectionRenderClass::FallbackCard
                | ProjectionRenderClass::ToolCard
                | ProjectionRenderClass::CommandCard
                | ProjectionRenderClass::FileCard
                | ProjectionRenderClass::DiffCard
                | ProjectionRenderClass::SubagentCard
                | ProjectionRenderClass::NestedTranscriptCard
        );

    ProviderProjectionItem {
        id,
        sequence: event.sequence,
        timeline_seq: event.timeline_seq,
        category: event.category,
        render_class,
        title,
        body,
        status: event.status,
        stream_state: event.stream_state,
        parent_id: event.parent_id,
        nested_thread_id: event.nested_thread_id,
        raw_payload,
        inspectable,
        images: event.images,
        background_agent: event.background_agent,
        origin: event.origin,
        exit_code: event.exit_code,
        background_task: event.background_task,
    }
}

fn render_class_for_category(category: ProviderProjectionCategory) -> ProjectionRenderClass {
    match category {
        ProviderProjectionCategory::UserMessage => ProjectionRenderClass::UserChat,
        ProviderProjectionCategory::AssistantMessage => ProjectionRenderClass::AssistantChat,
        ProviderProjectionCategory::Plan => ProjectionRenderClass::PlanCard,
        ProviderProjectionCategory::Reasoning => ProjectionRenderClass::ReasoningCard,
        ProviderProjectionCategory::Command => ProjectionRenderClass::CommandCard,
        ProviderProjectionCategory::Process => ProjectionRenderClass::ProcessCard,
        ProviderProjectionCategory::FileRead
        | ProviderProjectionCategory::FileWrite
        | ProviderProjectionCategory::FilePatch => ProjectionRenderClass::FileCard,
        ProviderProjectionCategory::FileDiff => ProjectionRenderClass::DiffCard,
        ProviderProjectionCategory::SearchOutput => ProjectionRenderClass::ToolCard,
        ProviderProjectionCategory::McpTool | ProviderProjectionCategory::NativeTool => {
            ProjectionRenderClass::ToolCard
        }
        ProviderProjectionCategory::Skill => ProjectionRenderClass::SkillCard,
        ProviderProjectionCategory::Plugin => ProjectionRenderClass::PluginCard,
        ProviderProjectionCategory::Hook => ProjectionRenderClass::HookCard,
        ProviderProjectionCategory::HookFeedback => ProjectionRenderClass::HookFeedbackCard,
        ProviderProjectionCategory::Subagent => ProjectionRenderClass::SubagentCard,
        ProviderProjectionCategory::NestedTranscript => ProjectionRenderClass::NestedTranscriptCard,
        ProviderProjectionCategory::BackgroundTerminal
        | ProviderProjectionCategory::BackgroundTask => ProjectionRenderClass::BackgroundCard,
        ProviderProjectionCategory::Approval | ProviderProjectionCategory::Question => {
            ProjectionRenderClass::PromptCard
        }
        ProviderProjectionCategory::Web => ProjectionRenderClass::WebCard,
        ProviderProjectionCategory::Image => ProjectionRenderClass::ImageCard,
        ProviderProjectionCategory::Usage
        | ProviderProjectionCategory::Cost
        | ProviderProjectionCategory::Context => ProjectionRenderClass::UsageCard,
        ProviderProjectionCategory::RateLimit => ProjectionRenderClass::WarningCard,
        ProviderProjectionCategory::Retry => ProjectionRenderClass::RetryCard,
        ProviderProjectionCategory::Error => ProjectionRenderClass::ErrorCard,
        ProviderProjectionCategory::Status => ProjectionRenderClass::StatusCard,
        ProviderProjectionCategory::Unknown => ProjectionRenderClass::FallbackCard,
    }
}

fn projection_title(category: ProviderProjectionCategory, title: &str) -> String {
    let title = title.trim();
    if !title.is_empty() {
        return title.to_owned();
    }

    match category {
        ProviderProjectionCategory::UserMessage => "User".to_owned(),
        ProviderProjectionCategory::AssistantMessage => "Assistant".to_owned(),
        ProviderProjectionCategory::Plan => "Plan".to_owned(),
        ProviderProjectionCategory::Reasoning => "Reasoning".to_owned(),
        ProviderProjectionCategory::Command => "Command".to_owned(),
        ProviderProjectionCategory::Process => "Process".to_owned(),
        ProviderProjectionCategory::FileRead => "File read".to_owned(),
        ProviderProjectionCategory::FileWrite => "File write".to_owned(),
        ProviderProjectionCategory::FilePatch => "Patch".to_owned(),
        ProviderProjectionCategory::FileDiff => "Diff".to_owned(),
        ProviderProjectionCategory::SearchOutput => "Search output".to_owned(),
        ProviderProjectionCategory::McpTool => "MCP tool".to_owned(),
        ProviderProjectionCategory::NativeTool => "Native tool".to_owned(),
        ProviderProjectionCategory::Skill => "Skill".to_owned(),
        ProviderProjectionCategory::Plugin => "Plugin".to_owned(),
        ProviderProjectionCategory::Hook => "Hook".to_owned(),
        ProviderProjectionCategory::HookFeedback => "Hook feedback".to_owned(),
        ProviderProjectionCategory::Subagent => "Subagent".to_owned(),
        ProviderProjectionCategory::NestedTranscript => "Nested transcript".to_owned(),
        ProviderProjectionCategory::BackgroundTerminal => "Background terminal".to_owned(),
        ProviderProjectionCategory::BackgroundTask => "Background task".to_owned(),
        ProviderProjectionCategory::Approval => "Approval".to_owned(),
        ProviderProjectionCategory::Question => "Question".to_owned(),
        ProviderProjectionCategory::Web => "Web".to_owned(),
        ProviderProjectionCategory::Image => "Image".to_owned(),
        ProviderProjectionCategory::Usage => "Usage".to_owned(),
        ProviderProjectionCategory::Cost => "Cost".to_owned(),
        ProviderProjectionCategory::Context => "Context".to_owned(),
        ProviderProjectionCategory::RateLimit => "Rate limit".to_owned(),
        ProviderProjectionCategory::Retry => "API retry".to_owned(),
        ProviderProjectionCategory::Error => "Error".to_owned(),
        ProviderProjectionCategory::Status => "Status".to_owned(),
        ProviderProjectionCategory::Unknown => "Unknown provider event".to_owned(),
    }
}

fn projection_signature(items: &[ProviderProjectionItem]) -> ProviderProjectionSignature {
    ProviderProjectionSignature {
        item_ids: items.iter().map(|item| item.id.clone()).collect(),
        items: items
            .iter()
            .map(|item| ProviderProjectionItemSignature {
                id: item.id.clone(),
                category: item.category,
                render_class: item.render_class,
                status: item.status,
                stream_state: item.stream_state,
                parent_id: item.parent_id.clone(),
                nested_thread_id: item.nested_thread_id.clone(),
                content_hash: projection_item_content_hash(item),
            })
            .collect(),
    }
}

fn projection_item_content_hash(item: &ProviderProjectionItem) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    item.title.hash(&mut hasher);
    item.body.hash(&mut hasher);
    item.raw_payload.hash(&mut hasher);
    item.images.hash(&mut hasher);
    hasher.finish()
}

fn redacted_payload_display(payload: &Value) -> String {
    serde_json::to_string_pretty(&redact_json_value(payload)).unwrap_or_default()
}

fn redact_json_value(value: &Value) -> Value {
    match value {
        Value::Object(entries) => Value::Object(
            entries
                .iter()
                .map(|(key, value)| {
                    let redacted = if secret_like_key(key) {
                        Value::String("[redacted]".to_owned())
                    } else {
                        redact_json_value(value)
                    };
                    (key.clone(), redacted)
                })
                .collect(),
        ),
        Value::Array(values) => Value::Array(values.iter().map(redact_json_value).collect()),
        Value::String(value) => Value::String(redact_sensitive_text(value)),
        other => other.clone(),
    }
}

fn secret_like_key(key: &str) -> bool {
    let key = key.trim().replace(['-', '.'], "_").to_ascii_lowercase();
    key.contains("token")
        || key.contains("secret")
        || key.contains("password")
        || key.contains("api_key")
        || key.contains("apikey")
        || key.contains("access_key")
        || key.contains("private_key")
        || key.contains("credential")
        || key == "auth"
        || key.ends_with("_auth")
        || matches!(
            key.as_str(),
            "authorization"
                | "proxy_authorization"
                | "www_authorization"
                | "authorization_header"
                | "auth_header"
                | "bearer"
        )
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::provider_adapters::claude_stream::parse_claude_stream_json_lines;
    use crate::provider_events::{ProviderEventKind, ProviderEventPhase};
    use serde_json::json;

    fn record(
        kind: ProviderEventKind,
        phase: ProviderEventPhase,
        subtype: &str,
    ) -> ProviderEventRecord {
        ProviderEventRecord {
            id: 1,
            identity_key: "codex:thread-1:item-1".to_owned(),
            provider: "codex".to_owned(),
            provider_event_id: None,
            provider_item_id: Some("item-1".to_owned()),
            provider_thread_id: Some("thread-1".to_owned()),
            provider_turn_id: None,
            parent_provider_item_id: None,
            parent_provider_thread_id: None,
            workspace_id: None,
            chat_thread_id: Some(7),
            process_id: Some(9),
            phase,
            kind,
            provider_subtype: Some(subtype.to_owned()),
            provider_sequence: Some(1),
            received_sequence: 1,
            timeline_seq: Some(1),
            occurred_at_ms: 1,
            normalized_payload: json!({
                "title": "Event",
                "body": "body"
            }),
            raw_json: json!({ "id": 1 }),
            schema_version: 1,
            adapter_version: "test".to_owned(),
            created_at: "now".to_owned(),
            updated_at: "now".to_owned(),
        }
    }

    #[test]
    fn completed_empty_update_preserves_previous_streaming_body() {
        let mut streaming = record(
            ProviderEventKind::AssistantOutput,
            ProviderEventPhase::Delta,
            "assistant",
        );
        streaming.normalized_payload = json!({
            "title": "Assistant",
            "body": "streamed answer"
        });
        let mut completed = streaming.clone();
        completed.identity_key = "codex:thread-1:item-1:complete".to_owned();
        completed.phase = ProviderEventPhase::Completed;
        completed.received_sequence = 2;
        completed.normalized_payload = json!({
            "title": "Assistant",
            "body": ""
        });

        let projection = provider_projection_from_records(&[streaming, completed]);

        assert_eq!(projection.items.len(), 1);
        assert_eq!(projection.items[0].body, "streamed answer");
        assert_eq!(
            projection.items[0].status,
            ProviderProjectionStatus::Complete
        );
    }

    /// The one card of a record of `kind`.
    fn card(
        kind: ProviderEventKind,
        edit: impl FnOnce(&mut ProviderEventRecord),
    ) -> ProviderProjectionItem {
        let mut only = record(kind, ProviderEventPhase::Completed, "command");
        edit(&mut only);
        provider_projection_from_records(&[only]).items.remove(0)
    }

    #[test]
    fn a_failed_codex_command_reads_as_failed_with_its_exit_code() {
        let command = |status: &str, code: Value| {
            let card = card(ProviderEventKind::CommandProcess, |record| {
                record.raw_json = json!({"method": "item/completed", "params": {"item": {
                    "type": "commandExecution", "status": status, "exitCode": code,
                }}});
            });
            (card.status, card.exit_code)
        };
        use ProviderProjectionStatus::{Canceled, Complete, Failed};
        assert_eq!(command("failed", json!(101)), (Failed, Some(101)));
        assert_eq!(command("failed", Value::Null), (Failed, None));
        assert_eq!(command("completed", json!(0)), (Complete, Some(0)));
        assert_eq!(command("declined", Value::Null), (Canceled, None));
    }

    #[test]
    fn claude_writes_the_exit_code_into_the_text() {
        let code = |body: &str, phase| {
            let card = card(ProviderEventKind::CommandProcess, |record| {
                record.phase = phase;
                record.normalized_payload = json!({"title": "Bash make", "body": body});
            });
            card.exit_code
        };
        use ProviderEventPhase::{Completed, Failed};
        assert_eq!(code("Exit code 2\nmake: no rule", Failed), Some(2));
        assert_eq!(code("Command timed out", Failed), None);
        // Printed by a command that worked: not its own exit code.
        assert_eq!(code("Exit code 2\nis what we expect", Completed), None);

        let notice = |summary: &str| {
            let card = card(ProviderEventKind::GoalTask, |record| {
                record.provider_subtype = Some("background_task".to_owned());
                record.raw_json = json!({"subtype": "task_notification", "summary": summary});
            });
            card.exit_code
        };
        assert_eq!(
            notice(r#"Background command "make" completed (exit code 0)"#),
            Some(0)
        );
        assert_eq!(
            notice(r#"Background command "make" failed with exit code 143"#),
            Some(143)
        );
        assert_eq!(
            notice(r#"Background command "echo exit code 3" was stopped"#),
            None
        );
    }

    #[test]
    fn background_work_keeps_its_id_and_the_time_it_started() {
        let items = chat_items_for_claude_fixture(BACKGROUND_AGENT_AND_COMMAND);
        let tasks: Vec<_> = items
            .iter()
            .filter_map(|item| item.background_task.as_ref())
            .collect();
        let ids: Vec<_> = tasks.iter().map(|task| task.id.as_str()).collect();
        assert_eq!(ids, ["agent_task", "bash_task"]);
        // Nothing here says which session it was, so none can claim it.
        assert!(tasks.iter().all(|task| task.session_id.is_none()));
        // The sub-agent reported progress later; it still started when it did.
        let started: Vec<_> = tasks.iter().map(|task| task.started_at_ms).collect();
        assert!(started[0] < started[1], "{started:?}");
    }

    #[test]
    fn background_work_belongs_to_the_newest_session_that_reported_it() {
        let task = |started_at_ms, session_id| {
            Some(ArchcarBackgroundTask {
                id: "task".to_owned(),
                started_at_ms,
                session_id,
            })
        };
        assert_eq!(
            merge_background_task(task(10, Some(1)), task(20, Some(2))),
            task(10, Some(2))
        );
        assert_eq!(
            merge_background_task(task(10, Some(1)), task(20, None)),
            task(10, Some(1))
        );
        assert_eq!(merge_background_task(None, task(20, None)), task(20, None));

        let card = card(ProviderEventKind::GoalTask, |record| {
            record.provider_subtype = Some("background_task".to_owned());
            record.process_id = Some(7);
            record.raw_json = json!({"subtype": "task_started", "task_id": "task"});
        });
        assert_eq!(card.background_task.unwrap().session_id, Some(7));
    }

    #[test]
    fn an_error_without_a_reason_says_so() {
        let error = |title: &str, body: &str| {
            let card = card(ProviderEventKind::LimitFailure, |record| {
                record.provider_subtype = Some("error".to_owned());
                record.normalized_payload = json!({"title": title, "body": body});
            });
            card.body
        };
        assert_eq!(error("Provider event", " "), NO_REASON_BODY);
        assert_eq!(error("", ""), NO_REASON_BODY);
        assert_eq!(error("", "overloaded"), "overloaded");
        assert_eq!(error("The model is overloaded", ""), "");
    }

    #[test]
    fn pending_interaction_events_are_detectable_for_dedicated_cards() {
        let pending = record(
            ProviderEventKind::ApprovalPermission,
            ProviderEventPhase::Started,
            "permission_request",
        );
        let mut completed = record(
            ProviderEventKind::ApprovalPermission,
            ProviderEventPhase::Completed,
            "permission_result",
        );
        completed.identity_key = "codex:thread-1:item-2".to_owned();
        completed.provider_item_id = Some("item-2".to_owned());

        let projection = provider_projection_from_records(&[pending, completed]);
        let pending_item = projection
            .items
            .iter()
            .find(|item| item.status == ProviderProjectionStatus::Running)
            .unwrap();
        let completed_item = projection
            .items
            .iter()
            .find(|item| item.status == ProviderProjectionStatus::Complete)
            .unwrap();

        assert!(provider_projection_item_is_pending_interaction_event(
            pending_item
        ));
        assert!(!provider_projection_item_is_pending_interaction_event(
            completed_item
        ));
    }

    #[test]
    fn turn_projection_merges_lifecycle_events_and_shows_elapsed_time() {
        let mut started = record(
            ProviderEventKind::Turn,
            ProviderEventPhase::Started,
            "turn/started",
        );
        started.provider_item_id = None;
        started.provider_event_id = Some("event-turn-started".to_owned());
        started.provider_turn_id = Some("turn-1".to_owned());
        started.provider_sequence = Some(1);
        started.received_sequence = 1;
        started.timeline_seq = Some(1);
        started.occurred_at_ms = 1_000;
        started.normalized_payload = json!({"title": "Turn", "body": "Working"});

        let mut completed = started.clone();
        completed.identity_key = "codex:event:event-turn-completed".to_owned();
        completed.provider_event_id = Some("event-turn-completed".to_owned());
        completed.phase = ProviderEventPhase::Completed;
        completed.provider_sequence = Some(2);
        completed.received_sequence = 2;
        completed.timeline_seq = Some(2);
        completed.occurred_at_ms = 13_345;
        completed.normalized_payload = json!({"title": "Turn", "body": ""});

        let projection = provider_projection_from_records(&[started, completed]);
        let turn = projection
            .items
            .iter()
            .find(|item| item.category == ProviderProjectionCategory::Status)
            .unwrap();

        assert_eq!(turn.id, "codex:thread-1:turn:turn-1");
        assert_eq!(turn.status, ProviderProjectionStatus::Complete);
        assert_eq!(turn.body, "Completed in 12.3s");
    }

    #[test]
    fn turn_projection_elapsed_time_uses_projection_order_for_reversed_lifecycle_records() {
        let mut started = record(
            ProviderEventKind::Turn,
            ProviderEventPhase::Started,
            "turn/started",
        );
        started.provider_item_id = None;
        started.provider_event_id = Some("event-turn-started".to_owned());
        started.provider_turn_id = Some("turn-1".to_owned());
        started.provider_sequence = Some(1);
        started.received_sequence = 1;
        started.timeline_seq = Some(1);
        started.occurred_at_ms = 1_000;
        started.normalized_payload = json!({"title": "Turn", "body": "Working"});

        let mut completed = started.clone();
        completed.identity_key = "codex:event:event-turn-completed".to_owned();
        completed.provider_event_id = Some("event-turn-completed".to_owned());
        completed.phase = ProviderEventPhase::Completed;
        completed.provider_sequence = Some(2);
        completed.received_sequence = 2;
        completed.timeline_seq = Some(2);
        completed.occurred_at_ms = 13_345;
        completed.normalized_payload = json!({"title": "Turn", "body": ""});

        let projection = provider_projection_from_records(&[completed, started]);
        let turn = projection
            .items
            .iter()
            .find(|item| item.category == ProviderProjectionCategory::Status)
            .unwrap();

        assert_eq!(turn.body, "Completed in 12.3s");
    }

    #[test]
    fn chat_projection_hides_codex_parser_noise_events() {
        let cases = [
            (
                ProviderEventKind::Mcp,
                "mcpServer/startupStatus/updated",
                "MCP loaded",
                "github: ready",
            ),
            (
                ProviderEventKind::SkillPluginHook,
                "skill",
                "superpowers:test-driven-development",
                "Read SKILL.md",
            ),
            (
                ProviderEventKind::DiffFileChange,
                "file_change",
                "File changes",
                "changed crates/core/src/lib.rs",
            ),
        ];

        for (kind, subtype, title, body) in cases {
            let mut event = record(kind, ProviderEventPhase::Completed, subtype);
            event.normalized_payload = json!({
                "title": title,
                "body": body,
            });
            let item = provider_projection_from_records(&[event])
                .items
                .into_iter()
                .next()
                .unwrap();

            assert!(
                !provider_projection_item_is_relevant_chat_event(&item),
                "{title} should not render in normal chat"
            );
        }
    }

    #[test]
    fn a_replayed_task_notification_is_not_a_chat_row() {
        // What claude replays when a background task ends: a user record whose
        // content is a bare string, so the adapter finds no text in it.
        let mut event = record(
            ProviderEventKind::UserInput,
            ProviderEventPhase::Started,
            "user",
        );
        event.normalized_payload = json!({ "title": "User input", "body": "" });
        event.raw_json = json!({
            "type": "user",
            "isReplay": true,
            "origin": { "kind": "task-notification" },
            "message": {
                "role": "user",
                "content": "<task-notification>\n<task-id>b1</task-id>\n<status>completed</status>\n</task-notification>"
            }
        });
        let item = provider_projection_from_records(&[event])
            .items
            .into_iter()
            .next()
            .unwrap();
        assert_eq!(item.render_class, ProjectionRenderClass::UserChat);
        assert!(item.body.trim().is_empty(), "{:?}", item.body);

        assert!(!provider_projection_item_is_relevant_chat_event(&item));
        // The text transcript still lists it, as a background task update.
        assert!(provider_projection_item_is_relevant_transcript_event(&item));

        // A message that is only a picture was sent by a person.
        let mut picture = item.clone();
        picture.images = vec![ProjectionImage {
            media_type: "image/png".to_owned(),
            bytes: 4,
        }];
        assert!(provider_projection_item_is_relevant_chat_event(&picture));

        let mut said = item;
        said.body = "run the tests".to_owned();
        assert!(provider_projection_item_is_relevant_chat_event(&said));
    }

    #[test]
    fn chat_projection_keeps_real_tool_events_visible() {
        let mut event = record(
            ProviderEventKind::Mcp,
            ProviderEventPhase::Completed,
            "item/mcpToolCall/completed",
        );
        event.normalized_payload = json!({
            "title": "get_wiki_page",
            "body": "Project Context",
        });
        let item = provider_projection_from_records(&[event])
            .items
            .into_iter()
            .next()
            .unwrap();

        assert!(provider_projection_item_is_relevant_chat_event(&item));
    }

    #[test]
    fn reasoning_projection_renders_title_only_summary_as_body_text() {
        let mut event = record(
            ProviderEventKind::PlanningReasoning,
            ProviderEventPhase::Delta,
            "item/reasoning/summaryTextDelta",
        );
        event.normalized_payload = json!({
            "title": "Acknowledging ambiguous queue message",
            "body": "",
        });

        let item = provider_projection_from_records(&[event])
            .items
            .into_iter()
            .next()
            .unwrap();

        assert_eq!(item.render_class, ProjectionRenderClass::ReasoningCard);
        assert_eq!(item.title, "Reasoning");
        assert_eq!(item.body, "Acknowledging ambiguous queue message");
        assert!(provider_projection_item_is_relevant_chat_event(&item));
    }

    #[test]
    fn reasoning_projection_prefers_body_summary_over_generic_title() {
        let mut event = record(
            ProviderEventKind::PlanningReasoning,
            ProviderEventPhase::Completed,
            "item/reasoning/completed",
        );
        event.normalized_payload = json!({
            "title": "Reasoning",
            "body": "**Acknowledging ambiguous queue message**\n**Preparing status update**",
        });

        let item = provider_projection_from_records(&[event])
            .items
            .into_iter()
            .next()
            .unwrap();

        assert_eq!(item.render_class, ProjectionRenderClass::ReasoningCard);
        assert_eq!(
            item.body,
            "**Acknowledging ambiguous queue message**\n**Preparing status update**"
        );
    }

    #[test]
    fn chat_projection_drops_the_provider_echo_of_a_sent_user_message() {
        let mut sent = record(
            ProviderEventKind::UserInput,
            ProviderEventPhase::Started,
            "user_send",
        );
        sent.identity_key = "claude:7:archcar-session-9-user_send:input-1:stream".to_owned();
        sent.provider_item_id = Some("archcar-session-9-user_send:input-1".to_owned());
        sent.normalized_payload = json!({ "title": "User input", "body": "run the tests" });
        let mut echo = record(
            ProviderEventKind::UserInput,
            ProviderEventPhase::Completed,
            "user",
        );
        echo.identity_key = "claude:7:claude-echo-1:completed".to_owned();
        echo.provider_item_id = Some("claude-echo-1".to_owned());
        echo.provider_sequence = Some(2);
        echo.received_sequence = 2;
        echo.timeline_seq = Some(2);
        echo.normalized_payload = json!({ "title": "User", "body": "run the tests" });

        let items =
            drop_echoed_user_messages(provider_projection_from_records(&[sent, echo]).items);

        let user_bodies = items
            .iter()
            .filter(|item| item.render_class == ProjectionRenderClass::UserChat)
            .map(|item| item.body.clone())
            .collect::<Vec<_>>();
        assert_eq!(user_bodies, vec!["run the tests".to_owned()]);
    }

    #[test]
    fn chat_projection_keeps_a_repeated_prompt_sent_after_the_agent_replied() {
        let mut first = record(
            ProviderEventKind::UserInput,
            ProviderEventPhase::Started,
            "user_send",
        );
        first.identity_key = "claude:7:archcar-session-9-user_send:input-1:stream".to_owned();
        first.provider_item_id = Some("archcar-session-9-user_send:input-1".to_owned());
        first.normalized_payload = json!({ "title": "User input", "body": "continue" });
        let mut reply = record(
            ProviderEventKind::AssistantOutput,
            ProviderEventPhase::Completed,
            "assistant",
        );
        reply.identity_key = "claude:7:assistant-1:completed".to_owned();
        reply.provider_item_id = Some("assistant-1".to_owned());
        reply.provider_sequence = Some(2);
        reply.received_sequence = 2;
        reply.timeline_seq = Some(2);
        reply.normalized_payload = json!({ "title": "Assistant", "body": "done" });
        let mut second = record(
            ProviderEventKind::UserInput,
            ProviderEventPhase::Started,
            "user_send",
        );
        second.identity_key = "claude:7:archcar-session-9-user_send:input-2:stream".to_owned();
        second.provider_item_id = Some("archcar-session-9-user_send:input-2".to_owned());
        second.provider_sequence = Some(3);
        second.received_sequence = 3;
        second.timeline_seq = Some(3);
        second.normalized_payload = json!({ "title": "User input", "body": "continue" });

        let items = drop_echoed_user_messages(
            provider_projection_from_records(&[first, reply, second]).items,
        );

        let user_bodies = items
            .iter()
            .filter(|item| item.render_class == ProjectionRenderClass::UserChat)
            .map(|item| item.body.clone())
            .collect::<Vec<_>>();
        assert_eq!(
            user_bodies,
            vec!["continue".to_owned(), "continue".to_owned()]
        );
    }

    #[test]
    fn projection_maps_search_outputs_to_search_category() {
        let mut event = record(
            ProviderEventKind::WebBrowserMedia,
            ProviderEventPhase::Completed,
            "rawResponseItem/tool_search_output/completed",
        );
        event.normalized_payload = json!({
            "title": "Search output",
            "body": "Cargo.toml\ncrates\nprogress.md",
        });
        let item = provider_projection_from_records(&[event])
            .items
            .into_iter()
            .next()
            .unwrap();

        assert_eq!(item.category, ProviderProjectionCategory::SearchOutput);
        assert_eq!(item.render_class, ProjectionRenderClass::ToolCard);
        assert!(provider_projection_item_is_relevant_chat_event(&item));
    }

    #[test]
    fn claude_projection_combines_streaming_deltas_and_final_assistant_body() {
        let native = r#"{"type":"stream_event","session_id":"claude-session","event":{"type":"message_start","message":{"id":"claude-message","role":"assistant","content":[]}}}
{"type":"stream_event","session_id":"claude-session","event":{"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}}
{"type":"stream_event","session_id":"claude-session","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Complete "}}}
{"type":"stream_event","session_id":"claude-session","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"answer"}}}
{"type":"assistant","session_id":"claude-session","message":{"id":"claude-message","role":"assistant","content":[{"type":"text","text":"Complete answer"}]}}"#;
        let temp = tempfile::tempdir().unwrap();
        let store = crate::provider_events::ProviderEventStore::new(temp.path().join("state.db"));
        let mut records = Vec::new();

        for (sequence, event) in parse_claude_stream_json_lines(native)
            .unwrap()
            .into_iter()
            .enumerate()
        {
            let mut draft =
                event.into_provider_event_draft(crate::provider_events::ProviderEventContext {
                    workspace_id: None,
                    chat_thread_id: None,
                    process_id: None,
                    occurred_at_ms: sequence as u64,
                    schema_version: 1,
                    adapter_version: "claude-projection-test".to_owned(),
                });
            draft.provider_sequence = Some(sequence as i64);
            records.push(store.upsert_event(&draft).unwrap());
        }

        let projection = provider_projection_from_records(&records);
        let assistant = projection
            .items
            .iter()
            .filter(|item| item.category == ProviderProjectionCategory::AssistantMessage)
            .collect::<Vec<_>>();

        assert_eq!(assistant.len(), 1);
        assert_eq!(assistant[0].body, "Complete answer");
        assert_eq!(assistant[0].status, ProviderProjectionStatus::Complete);
    }

    #[test]
    fn claude_projection_full_fixture_keeps_non_message_events_out_of_assistant_identity() {
        let native = include_str!("../tests/fixtures/claude_stream/basic_turn.jsonl");
        let temp = tempfile::tempdir().unwrap();
        let store = crate::provider_events::ProviderEventStore::new(temp.path().join("state.db"));
        let mut latest = BTreeMap::new();

        for (sequence, event) in parse_claude_stream_json_lines(native)
            .unwrap()
            .into_iter()
            .enumerate()
        {
            let mut draft =
                event.into_provider_event_draft(crate::provider_events::ProviderEventContext {
                    workspace_id: None,
                    chat_thread_id: None,
                    process_id: None,
                    occurred_at_ms: sequence as u64,
                    schema_version: 1,
                    adapter_version: "claude-projection-test".to_owned(),
                });
            draft.provider_sequence = Some(sequence as i64);
            let record = store.upsert_event(&draft).unwrap();
            latest.insert(record.identity_key.clone(), record);
        }

        let projection = provider_projection_from_records(
            &latest.into_values().collect::<Vec<ProviderEventRecord>>(),
        );
        let assistant = projection
            .items
            .iter()
            .find(|item| item.category == ProviderProjectionCategory::AssistantMessage)
            .unwrap();

        assert_eq!(assistant.body, "Fixture complete.");
        assert_eq!(assistant.status, ProviderProjectionStatus::Complete);
        assert!(projection
            .items
            .iter()
            .any(|item| item.category == ProviderProjectionCategory::Status
                && item.id != assistant.id));
        assert!(projection
            .items
            .iter()
            .any(|item| item.category == ProviderProjectionCategory::Unknown
                && item.id != assistant.id));
    }

    #[test]
    fn a_skill_invocation_shows_the_call_and_never_the_skill_body() {
        // Real claude 2.1.278 stream-json: the skill body comes back as a
        // synthetic `type: "user"` record, which read literally puts the whole
        // SKILL.md in the transcript as if the human had pasted it.
        let native = include_str!("../tests/fixtures/claude_stream/skill_invocation.jsonl");
        let temp = tempfile::tempdir().unwrap();
        let store = crate::provider_events::ProviderEventStore::new(temp.path().join("state.db"));
        let mut latest = BTreeMap::new();

        for (sequence, event) in parse_claude_stream_json_lines(native)
            .unwrap()
            .into_iter()
            .enumerate()
        {
            let mut draft =
                event.into_provider_event_draft(crate::provider_events::ProviderEventContext {
                    workspace_id: None,
                    chat_thread_id: None,
                    process_id: None,
                    occurred_at_ms: sequence as u64,
                    schema_version: 1,
                    adapter_version: "claude-projection-test".to_owned(),
                });
            draft.provider_sequence = Some(sequence as i64);
            let record = store.upsert_event(&draft).unwrap();
            latest.insert(record.identity_key.clone(), record);
        }

        let projection = provider_projection_from_records(
            &latest.into_values().collect::<Vec<ProviderEventRecord>>(),
        );

        assert!(
            !projection
                .items
                .iter()
                .any(|item| item.render_class == ProjectionRenderClass::UserChat),
            "a skill invocation contains no human turn"
        );
        assert_eq!(
            projection
                .items
                .iter()
                .find(|item| item.render_class == ProjectionRenderClass::SkillCard)
                .map(|item| item.title.as_str()),
            Some("Skill: caveman-help")
        );

        // What the chat surface actually shows: the call, and not the body.
        // Skill cards are already filtered out as parser noise.
        let chat = projection
            .items
            .iter()
            .filter(|item| provider_projection_item_is_relevant_chat_event(item))
            .collect::<Vec<_>>();
        assert_eq!(
            chat.iter()
                .map(|item| item.title.as_str())
                .collect::<Vec<_>>(),
            vec!["Skill caveman:caveman-help"]
        );
        assert!(
            chat.iter()
                .all(|item| !item.body.contains("# Caveman Help")),
            "the skill body never reaches the transcript"
        );
    }

    #[test]
    fn a_file_tool_calls_arguments_read_as_the_change_they_make() {
        // Claude streams tool input as JSON fragments, so a finished card's body
        // was the raw call — `{"file_path": …, "old_string": …}` on one escaped
        // line — which says nothing about what changed.
        assert_eq!(
            readable_file_tool_arguments(
                ProviderProjectionCategory::FileWrite,
                r#"{"file_path": "/ws/a.rs", "content": "fn main() {}\n"}"#,
            )
            .as_deref(),
            Some("fn main() {}\n")
        );
        assert_eq!(
            readable_file_tool_arguments(
                ProviderProjectionCategory::FilePatch,
                r#"{"file_path": "/ws/a.rs", "old_string": "let a = 1;", "new_string": "let a = 2;\nlet b = 3;"}"#,
            )
            .as_deref(),
            Some("- let a = 1;\n+ let a = 2;\n+ let b = 3;")
        );
        // A read's arguments are the path the title already shows.
        assert_eq!(
            readable_file_tool_arguments(
                ProviderProjectionCategory::FileRead,
                r#"{"file_path": "/ws/a.rs", "offset": 10, "limit": 40}"#,
            )
            .as_deref(),
            Some("")
        );
        // The tool's own answer, and a body still mid-stream, are left alone.
        assert_eq!(
            readable_file_tool_arguments(
                ProviderProjectionCategory::FileWrite,
                "File created successfully at: /ws/a.rs",
            ),
            None
        );
        assert_eq!(
            readable_file_tool_arguments(
                ProviderProjectionCategory::FileWrite,
                r#"{"file_path": "/ws/a.rs", "content": "fn ma"#,
            ),
            None
        );
        // Another card's body is none of this function's business.
        assert_eq!(
            readable_file_tool_arguments(
                ProviderProjectionCategory::Command,
                r#"{"file_path": "/ws/a.rs", "content": "x"}"#,
            ),
            None
        );
    }

    #[test]
    fn stop_hook_feedback_is_its_own_card_and_not_the_humans_turn() {
        // A Stop hook that blocks arrives as a synthetic `type: "user"` record,
        // so the chat credited the hook's demand to the person — and the next
        // agent reading the thread saw an instruction nobody gave.
        let native = concat!(
            r#"{"type":"user","session_id":"s1","uuid":"u1","message":{"role":"user","content":[{"type":"text","text":"ship it"}]}}"#,
            "\n",
            r#"{"type":"user","session_id":"s1","uuid":"u2","isSynthetic":true,"message":{"role":"user","content":[{"type":"text","text":"Stop hook feedback:\nRecord this work before finishing."}]}}"#,
            "\n",
        );
        let temp = tempfile::tempdir().unwrap();
        let store = crate::provider_events::ProviderEventStore::new(temp.path().join("state.db"));
        let mut latest = BTreeMap::new();

        for (sequence, event) in parse_claude_stream_json_lines(native)
            .unwrap()
            .into_iter()
            .enumerate()
        {
            let mut draft =
                event.into_provider_event_draft(crate::provider_events::ProviderEventContext {
                    workspace_id: None,
                    chat_thread_id: None,
                    process_id: None,
                    occurred_at_ms: sequence as u64,
                    schema_version: 1,
                    adapter_version: "claude-projection-test".to_owned(),
                });
            draft.provider_sequence = Some(sequence as i64);
            let record = store.upsert_event(&draft).unwrap();
            latest.insert(record.identity_key.clone(), record);
        }

        let projection = provider_projection_from_records(
            &latest.into_values().collect::<Vec<ProviderEventRecord>>(),
        );

        // Only what the person typed is a user turn.
        assert_eq!(
            projection
                .items
                .iter()
                .filter(|item| item.render_class == ProjectionRenderClass::UserChat)
                .map(|item| item.body.as_str())
                .collect::<Vec<_>>(),
            vec!["ship it"]
        );
        let hook = projection
            .items
            .iter()
            .find(|item| item.render_class == ProjectionRenderClass::HookFeedbackCard)
            .expect("the hook's words land on a card of their own");
        assert_eq!(hook.title, "Stop hook");
        assert_eq!(hook.body, "Record this work before finishing.");
        // Every surface labels the row by who spoke; the hook is not the human.
        assert_eq!(hook.render_class.role_label(), "hook");
        assert!(
            provider_projection_item_is_relevant_chat_event(hook),
            "a hook that blocked the turn is worth showing"
        );
    }

    #[test]
    fn reading_an_image_shows_the_tool_card_and_no_human_turn() {
        // Real claude 2.1.278 records: the dimensions note that follows an image
        // tool result is a `type: "user"` record, which read literally puts
        // "[Image: original …]" in the transcript as something the human typed.
        let native = include_str!("../tests/fixtures/claude_stream/image_read.jsonl");
        let temp = tempfile::tempdir().unwrap();
        let store = crate::provider_events::ProviderEventStore::new(temp.path().join("state.db"));
        let mut latest = BTreeMap::new();

        for (sequence, event) in parse_claude_stream_json_lines(native)
            .unwrap()
            .into_iter()
            .enumerate()
        {
            let mut draft =
                event.into_provider_event_draft(crate::provider_events::ProviderEventContext {
                    workspace_id: None,
                    chat_thread_id: None,
                    process_id: None,
                    occurred_at_ms: sequence as u64,
                    schema_version: 1,
                    adapter_version: "claude-projection-test".to_owned(),
                });
            draft.provider_sequence = Some(sequence as i64);
            let record = store.upsert_event(&draft).unwrap();
            latest.insert(record.identity_key.clone(), record);
        }

        let projection = provider_projection_from_records(
            &latest.into_values().collect::<Vec<ProviderEventRecord>>(),
        );

        assert!(
            !projection
                .items
                .iter()
                .any(|item| item.render_class == ProjectionRenderClass::UserChat),
            "an agent reading an image contains no human turn"
        );

        let chat = projection
            .items
            .iter()
            .filter(|item| provider_projection_item_is_relevant_chat_event(item))
            .collect::<Vec<_>>();
        assert!(
            chat.iter()
                .any(|item| item.title.contains("01-home-light.png")),
            "the read itself is what the chat shows: {:?}",
            chat.iter()
                .map(|item| item.title.as_str())
                .collect::<Vec<_>>()
        );
        assert!(
            chat.iter()
                .all(|item| !item.body.contains("[Image:") && !item.title.contains("[Image:")),
            "the dimensions note never reaches the transcript"
        );
    }

    #[test]
    fn an_image_tool_result_names_its_image_without_inlining_the_bytes() {
        // The desktop draws the image from these refs; the base64 never rides
        // along in the projection, which refreshes on every streamed token.
        let native = include_str!("../tests/fixtures/claude_stream/image_read.jsonl");
        let temp = tempfile::tempdir().unwrap();
        let store = crate::provider_events::ProviderEventStore::new(temp.path().join("state.db"));
        let mut latest = BTreeMap::new();

        for (sequence, event) in parse_claude_stream_json_lines(native)
            .unwrap()
            .into_iter()
            .enumerate()
        {
            let mut draft =
                event.into_provider_event_draft(crate::provider_events::ProviderEventContext {
                    workspace_id: None,
                    chat_thread_id: None,
                    process_id: None,
                    occurred_at_ms: sequence as u64,
                    schema_version: 1,
                    adapter_version: "claude-projection-test".to_owned(),
                });
            draft.provider_sequence = Some(sequence as i64);
            let record = store.upsert_event(&draft).unwrap();
            latest.insert(record.identity_key.clone(), record);
        }
        let records = latest.into_values().collect::<Vec<ProviderEventRecord>>();
        let projection = provider_projection_from_records(&records);

        let card = projection
            .items
            .iter()
            .find(|item| !item.images.is_empty())
            .expect("the read that produced the image carries it");
        assert!(
            card.title.contains("01-home-light.png"),
            "the image belongs to the read card: {}",
            card.title
        );
        assert_eq!(
            card.images,
            vec![ProjectionImage {
                media_type: "image/png".to_owned(),
                bytes: 16,
            }]
        );

        // What the fetch RPC hands back for that card, found by canonical id
        // the same way the daemon finds it.
        let bytes = records
            .iter()
            .filter(|record| provider_projection_canonical_id(record) == card.id)
            .find_map(|record| projection_image_data(&record.raw_json, 0))
            .expect("the bytes stay available on the stored event");
        assert_eq!(bytes.0, "image/png");
        assert_eq!(bytes.1, "iVBORw0KGgoAAAANSUhEUg==");
    }

    #[test]
    fn claude_projection_authoritative_final_repairs_partial_delta_before_empty_stops() {
        let native = r#"{"type":"stream_event","session_id":"claude-session","event":{"type":"message_start","message":{"id":"claude-message","role":"assistant","content":[]}}}
{"type":"stream_event","session_id":"claude-session","event":{"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}}
{"type":"stream_event","session_id":"claude-session","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Complete "}}}
{"type":"assistant","session_id":"claude-session","message":{"id":"claude-message","role":"assistant","content":[{"type":"text","text":"Complete answer"}]}}
{"type":"stream_event","session_id":"claude-session","event":{"type":"content_block_stop","index":0}}
{"type":"stream_event","session_id":"claude-session","event":{"type":"message_stop"}}"#;
        let temp = tempfile::tempdir().unwrap();
        let store = crate::provider_events::ProviderEventStore::new(temp.path().join("state.db"));
        let mut latest = BTreeMap::new();

        for (sequence, event) in parse_claude_stream_json_lines(native)
            .unwrap()
            .into_iter()
            .enumerate()
        {
            let draft =
                event.into_provider_event_draft(crate::provider_events::ProviderEventContext {
                    workspace_id: None,
                    chat_thread_id: None,
                    process_id: None,
                    occurred_at_ms: sequence as u64,
                    schema_version: 1,
                    adapter_version: "claude-projection-test".to_owned(),
                });
            let record = store.upsert_event(&draft).unwrap();
            latest.insert(record.identity_key.clone(), record);
        }

        let projection = provider_projection_from_records(
            &latest.into_values().collect::<Vec<ProviderEventRecord>>(),
        );
        let assistant = projection
            .items
            .iter()
            .filter(|item| item.category == ProviderProjectionCategory::AssistantMessage)
            .collect::<Vec<_>>();

        assert_eq!(assistant.len(), 1);
        assert_eq!(assistant[0].body, "Complete answer");
        assert_eq!(assistant[0].status, ProviderProjectionStatus::Complete);
    }

    #[test]
    fn claude_projection_mixed_final_snapshot_keeps_assistant_and_reasoning_rows_distinct() {
        let native = r#"{"type":"assistant","session_id":"claude-session","uuid":"mixed-final-1","message":{"id":"claude-message","role":"assistant","content":[{"type":"thinking","thinking":"Private reasoning"},{"type":"text","text":"Public answer"}]}}"#;
        let temp = tempfile::tempdir().unwrap();
        let store = crate::provider_events::ProviderEventStore::new(temp.path().join("state.db"));
        let event = parse_claude_stream_json_lines(native)
            .unwrap()
            .pop()
            .unwrap();
        let records = event
            .into_provider_event_drafts(crate::provider_events::ProviderEventContext {
                workspace_id: None,
                chat_thread_id: None,
                process_id: None,
                occurred_at_ms: 1,
                schema_version: 1,
                adapter_version: "claude-projection-test".to_owned(),
            })
            .iter()
            .map(|draft| store.upsert_event(draft).unwrap())
            .collect::<Vec<_>>();

        let projection = provider_projection_from_records(&records);
        let assistant = projection
            .items
            .iter()
            .find(|item| item.category == ProviderProjectionCategory::AssistantMessage)
            .unwrap();
        let reasoning = projection
            .items
            .iter()
            .find(|item| item.category == ProviderProjectionCategory::Reasoning)
            .unwrap();

        assert_eq!(assistant.body, "Public answer");
        assert_eq!(reasoning.body, "Private reasoning");
        assert_ne!(assistant.id, reasoning.id);
    }

    #[test]
    fn projection_dedupes_in_sequence_order_before_latest_update_wins() {
        let mut streaming = record(
            ProviderEventKind::AssistantOutput,
            ProviderEventPhase::Delta,
            "assistant",
        );
        streaming.normalized_payload = json!({
            "title": "Assistant",
            "body": "streamed answer"
        });
        let mut completed = streaming.clone();
        completed.identity_key = "codex:thread-1:item-1:complete".to_owned();
        completed.phase = ProviderEventPhase::Completed;
        completed.received_sequence = 2;
        completed.normalized_payload = json!({
            "title": "Assistant",
            "body": ""
        });

        let projection = provider_projection_from_records(&[completed, streaming]);

        assert_eq!(projection.items.len(), 1);
        assert_eq!(projection.items[0].body, "streamed answer");
        assert_eq!(
            projection.items[0].status,
            ProviderProjectionStatus::Complete
        );
    }

    #[test]
    fn chat_projection_skips_unused_raw_payload_materialization() {
        let raw = record(
            ProviderEventKind::AssistantOutput,
            ProviderEventPhase::Completed,
            "assistant",
        );

        let projection = provider_projection_from_records(&[raw]);

        assert_eq!(
            projection.items[0].render_class,
            ProjectionRenderClass::AssistantChat
        );
        assert_eq!(projection.items[0].raw_payload, None);
        assert!(!projection.items[0].inspectable);
    }

    #[test]
    fn server_chat_projection_omits_raw_payload_but_preserves_rendered_fields() {
        let mut tool = record(
            ProviderEventKind::Tool,
            ProviderEventPhase::Started,
            "tool_call",
        );
        tool.raw_json = json!({
            "api-key": "secret-value",
            "content": [{"type": "image", "source": {
                "media_type": "image/png", "data": "YWJjZA=="
            }}]
        });
        let mut complete = tool.clone();
        complete.phase = ProviderEventPhase::Completed;
        complete.received_sequence = 2;
        complete.normalized_payload = json!({"title": "Tool", "body": ""});
        complete.raw_json = json!({"token": "another-secret"});
        let records = vec![complete, tool];

        let full = provider_projection_from_records(&records);
        assert!(full.items[0].raw_payload.is_some());
        let mut expected = full.items;
        for item in &mut expected {
            item.raw_payload = None;
        }
        let chat = provider_chat_projection_from_records(&records);
        assert_eq!(chat, expected);
        assert_eq!(chat[0].images[0].bytes, 4);
        assert!(!format!("{chat:?}").contains("secret-value"));
        assert!(!format!("{chat:?}").contains("another-secret"));
    }

    #[test]
    fn projection_canonicalizes_parent_item_ids() {
        let mut child = record(
            ProviderEventKind::Tool,
            ProviderEventPhase::Completed,
            "tool_call",
        );
        child.provider_item_id = Some("tool-1".to_owned());
        child.parent_provider_item_id = Some("msg-1".to_owned());
        child.parent_provider_thread_id = Some("thread-parent".to_owned());

        let projection = provider_projection_from_records(&[child]);

        assert_eq!(
            projection.items[0].parent_id.as_deref(),
            Some("codex:thread-parent:msg-1")
        );
    }

    #[test]
    fn projection_classifies_plan_and_usage_before_generic_fallbacks() {
        let plan = record(
            ProviderEventKind::PlanningReasoning,
            ProviderEventPhase::Completed,
            "plan_update",
        );
        let usage = record(
            ProviderEventKind::LimitFailure,
            ProviderEventPhase::Completed,
            "usage",
        );
        let mut usage = usage;
        usage.identity_key = "codex:thread-1:item-2".to_owned();
        usage.provider_item_id = Some("item-2".to_owned());

        let projection = provider_projection_from_records(&[plan, usage]);

        assert!(projection
            .items
            .iter()
            .any(|item| item.category == ProviderProjectionCategory::Plan));
        assert!(projection
            .items
            .iter()
            .any(|item| item.category == ProviderProjectionCategory::Usage));
    }

    #[test]
    fn raw_payload_redacts_hyphenated_secret_keys() {
        let mut raw = record(
            ProviderEventKind::Unknown,
            ProviderEventPhase::Completed,
            "future",
        );
        raw.provider_item_id = Some("raw-1".to_owned());
        raw.raw_json = json!({
            "api-key": "abc123",
            "access-key": "def456",
            "private-key": "ghi789",
            "Proxy-Authorization": "Bearer proxy-secret",
            "authorization-url": "https://example.test/auth"
        });

        let projection = provider_projection_from_records(&[raw]);
        let payload = projection.items[0].raw_payload.as_deref().unwrap();

        assert!(!payload.contains("abc123"));
        assert!(!payload.contains("def456"));
        assert!(!payload.contains("ghi789"));
        assert!(!payload.contains("proxy-secret"));
        assert!(payload.contains("authorization-url"));
    }

    fn chat_items_for_claude_fixture(native: &str) -> Vec<ProviderProjectionItem> {
        let temp = tempfile::tempdir().unwrap();
        let store = crate::provider_events::ProviderEventStore::new(temp.path().join("state.db"));
        let mut records = Vec::new();
        for (sequence, event) in parse_claude_stream_json_lines(native)
            .unwrap()
            .into_iter()
            .enumerate()
        {
            let mut draft =
                event.into_provider_event_draft(crate::provider_events::ProviderEventContext {
                    workspace_id: None,
                    chat_thread_id: None,
                    process_id: None,
                    occurred_at_ms: sequence as u64,
                    schema_version: 1,
                    adapter_version: "claude-projection-test".to_owned(),
                });
            draft.provider_sequence = Some(sequence as i64);
            records.push(store.upsert_event(&draft).unwrap());
        }
        provider_projection_from_records(&records)
            .items
            .into_iter()
            .filter(provider_projection_item_is_relevant_chat_event)
            .collect()
    }

    const SUBAGENTS_AND_BACKGROUND_TASKS: &str =
        include_str!("../tests/fixtures/claude_stream/subagents_and_background_tasks.jsonl");

    const BACKGROUND_SUBAGENT: &str =
        include_str!("../tests/fixtures/claude_stream/background_subagent.jsonl");

    #[test]
    fn server_chat_projection_matches_full_projection_for_claude_fixtures() {
        for native in [
            BACKGROUND_SUBAGENT,
            SUBAGENTS_AND_BACKGROUND_TASKS,
            include_str!("../tests/fixtures/claude_stream/image_read.jsonl"),
            include_str!("../tests/fixtures/claude_stream/tools_hooks_limits.jsonl"),
        ] {
            let temp = tempfile::tempdir().unwrap();
            let store =
                crate::provider_events::ProviderEventStore::new(temp.path().join("state.db"));
            let mut records = Vec::new();
            for (sequence, event) in parse_claude_stream_json_lines(native)
                .unwrap()
                .into_iter()
                .enumerate()
            {
                let mut draft =
                    event.into_provider_event_draft(crate::provider_events::ProviderEventContext {
                        workspace_id: None,
                        chat_thread_id: None,
                        process_id: None,
                        occurred_at_ms: sequence as u64,
                        schema_version: 1,
                        adapter_version: "claude-projection-test".to_owned(),
                    });
                draft.provider_sequence = Some(sequence as i64);
                records.push(store.upsert_event(&draft).unwrap());
            }
            let mut full = provider_projection_from_records(&records).items;
            let mut chat = provider_chat_projection_from_records(&records);
            assert!(chat.iter().all(|item| item.raw_payload.is_none()));
            for item in full.iter_mut().chain(chat.iter_mut()) {
                item.raw_payload = None;
                item.inspectable = false;
            }
            assert_eq!(chat, full);
        }
    }

    const BACKGROUND_AGENT_AND_COMMAND: &str = concat!(
        r#"{"type":"system","subtype":"init","session_id":"sess_bg","uuid":"init_1","cwd":"/w","model":"claude-fixture","tools":["Bash","Agent"],"mcp_servers":[],"plugins":[]}"#,
        "\n",
        r#"{"type":"system","subtype":"task_started","session_id":"sess_bg","uuid":"agent_start","task_id":"agent_task","tool_use_id":"toolu_agent","description":"Audit the renderer","task_type":"local_agent","is_backgrounded":true}"#,
        "\n",
        r#"{"type":"system","subtype":"task_started","session_id":"sess_bg","uuid":"bash_start","task_id":"bash_task","tool_use_id":"toolu_bash","description":"Serve the app","task_type":"local_bash","is_backgrounded":true}"#,
        "\n",
        r#"{"type":"result","subtype":"success","session_id":"sess_bg","uuid":"result_1","is_error":false,"result":"Both are running.","duration_ms":10,"num_turns":1}"#,
        "\n",
        r#"{"type":"system","subtype":"task_progress","session_id":"sess_bg","uuid":"agent_progress","task_id":"agent_task","tool_use_id":"toolu_agent","description":"Reading files","usage":{"tool_uses":2}}"#,
        "\n",
    );

    const BACKGROUND_AGENT_DONE: &str = r#"{"type":"system","subtype":"task_notification","session_id":"sess_bg","uuid":"agent_done","task_id":"agent_task","tool_use_id":"toolu_agent","status":"completed","summary":"Audit the renderer","output_file":""}"#;

    fn background_cards(native: &str) -> Vec<(String, ProviderProjectionStatus, bool)> {
        chat_items_for_claude_fixture(native)
            .into_iter()
            .filter(|item| item.render_class == ProjectionRenderClass::BackgroundCard)
            .map(|item| (item.title, item.status, item.background_agent))
            .collect()
    }

    #[test]
    fn a_background_agent_card_is_marked_as_an_agent_and_a_background_command_is_not() {
        assert_eq!(
            background_cards(BACKGROUND_AGENT_AND_COMMAND),
            vec![
                (
                    "Audit the renderer".to_owned(),
                    ProviderProjectionStatus::Running,
                    true
                ),
                (
                    "Serve the app".to_owned(),
                    ProviderProjectionStatus::Running,
                    false
                ),
            ]
        );

        // Neither task has an `Agent` tool card in this fixture, so the agent
        // task keeps a card of its own; see
        // `a_backgrounded_subagent_gets_one_card_not_two` for the fold.
        //
        // Finishing keeps the mark: the notification record merges into the
        // same card, and the agent card stops running while the command runs on.
        let finished = format!("{BACKGROUND_AGENT_AND_COMMAND}{BACKGROUND_AGENT_DONE}\n");
        assert_eq!(
            background_cards(&finished),
            vec![
                (
                    "Audit the renderer".to_owned(),
                    ProviderProjectionStatus::Complete,
                    true
                ),
                (
                    "Serve the app".to_owned(),
                    ProviderProjectionStatus::Running,
                    false
                ),
            ]
        );
    }

    #[test]
    fn a_backgrounded_command_gets_a_card_that_follows_it_to_the_end() {
        let chat = chat_items_for_claude_fixture(SUBAGENTS_AND_BACKGROUND_TASKS);
        let background = chat
            .iter()
            .filter(|item| item.render_class == ProjectionRenderClass::BackgroundCard)
            .collect::<Vec<_>>();

        // Only the backgrounded command. The foreground subagent already has
        // its Agent card; a task card for it would say the same thing twice.
        assert_eq!(background.len(), 1, "{background:?}");
        assert_eq!(background[0].title, "Run the test suite");
        assert_eq!(background[0].status, ProviderProjectionStatus::Failed);
        assert!(
            background[0]
                .body
                .contains("Output: /tmp/tasks/bg_task.output"),
            "{}",
            background[0].body
        );
    }

    const RUNNING_BACKGROUND_SUBAGENT: &str = concat!(
        r#"{"type":"system","subtype":"init","session_id":"sess_run","uuid":"init_1","cwd":"/w","model":"claude-fixture","tools":["Agent"],"mcp_servers":[],"plugins":[]}"#,
        "\n",
        r#"{"type":"assistant","session_id":"sess_run","uuid":"call_1","message":{"id":"msg_1","role":"assistant","type":"message","content":[{"type":"tool_use","id":"toolu_agent","name":"Agent","input":{"description":"Audit the renderer","run_in_background":true,"prompt":"Audit it."}}]}}"#,
        "\n",
        r#"{"type":"system","subtype":"task_started","session_id":"sess_run","uuid":"task_1","task_id":"task_agent","tool_use_id":"toolu_agent","description":"Audit the renderer","task_type":"local_agent","is_backgrounded":true}"#,
        "\n",
        r#"{"type":"user","session_id":"sess_run","uuid":"receipt_1","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"toolu_agent","content":"Async agent launched successfully.\nThe agent is working in the background."}]}}"#,
        "\n",
        r#"{"type":"result","subtype":"success","session_id":"sess_run","uuid":"result_1","is_error":false,"result":"Launched.","duration_ms":10,"num_turns":1}"#,
        "\n",
        r#"{"type":"system","subtype":"task_progress","session_id":"sess_run","uuid":"task_2","task_id":"task_agent","tool_use_id":"toolu_agent","description":"Reading files","usage":{"tool_uses":2}}"#,
        "\n",
    );

    #[test]
    fn a_backgrounded_subagent_gets_one_card_not_two() {
        let chat = chat_items_for_claude_fixture(BACKGROUND_SUBAGENT);

        // The task card for the same `tool_use_id` folded into the Agent card:
        // one piece of work, one card, and it is the card the subagent's own
        // commands and messages nest under.
        let background = chat
            .iter()
            .filter(|item| item.render_class == ProjectionRenderClass::BackgroundCard)
            .collect::<Vec<_>>();
        assert!(background.is_empty(), "{background:?}");

        let agent = chat
            .iter()
            .find(|item| item.title == "Agent two step")
            .expect("an Agent card");
        assert!(agent.background_agent);
        assert_eq!(agent.status, ProviderProjectionStatus::Complete);

        // The dropped task card held what the subagent reported and where its
        // output went; the surviving card keeps both instead of the launch
        // placeholder, which stopped being true when the task ended.
        assert_eq!(
            agent.body,
            "`one.txt` has 2 lines.\nOutput: /tmp/claude/sess/tasks/aea5a10fd8ec72dec.output"
        );
    }

    #[test]
    fn a_backgrounded_subagents_agent_card_runs_until_the_task_ends() {
        let chat = chat_items_for_claude_fixture(RUNNING_BACKGROUND_SUBAGENT);
        let agent = chat
            .iter()
            .find(|item| item.title == "Agent Audit the renderer")
            .expect("an Agent card");

        // The Agent call returns a launch receipt at once, so without the task
        // records the card would read complete while the subagent still works —
        // and the chat would ding as finished mid-flight.
        assert_eq!(agent.status, ProviderProjectionStatus::Running);
        assert!(agent.background_agent);
        // While it runs, the card keeps its own text; the task's progress line
        // does not replace it (the live latest action comes from nested rows).
        assert_eq!(agent.body, "Working in the background.");
        assert!(
            !chat
                .iter()
                .any(|item| item.render_class == ProjectionRenderClass::BackgroundCard),
            "{chat:?}"
        );
    }

    #[test]
    fn a_todo_list_card_shows_the_list_not_the_tools_receipt() {
        let chat = chat_items_for_claude_fixture(SUBAGENTS_AND_BACKGROUND_TASKS);
        let todos = chat
            .iter()
            .find(|item| item.title == "TodoWrite")
            .expect("a TodoWrite card");

        assert_eq!(
            todos.body,
            "[x] Map the pipeline\n[~] Fix the parser\n[ ] Verify in the app"
        );
    }

    #[test]
    fn an_agent_card_carries_the_subagents_report() {
        let chat = chat_items_for_claude_fixture(SUBAGENTS_AND_BACKGROUND_TASKS);
        let agent = chat
            .iter()
            .find(|item| item.title == "Agent Audit the renderer")
            .expect("an Agent card");

        assert_eq!(agent.status, ProviderProjectionStatus::Complete);
        assert!(agent
            .body
            .starts_with("The allowlist lives in chatFormat.ts."));
    }

    #[test]
    fn a_backgrounded_subagents_work_nests_under_its_agent_card() {
        let chat = chat_items_for_claude_fixture(BACKGROUND_SUBAGENT);
        let agent = chat
            .iter()
            .find(|item| item.title == "Agent two step")
            .expect("an Agent card");

        // The launch receipt is addressed to the model — it carries the
        // internal resume handle and says never to quote it — so the row says
        // what the reader needs instead: once the task ends, what the subagent
        // reported and where its output went.
        assert!(
            agent
                .body
                .contains("Output: /tmp/claude/sess/tasks/aea5a10fd8ec72dec.output"),
            "{}",
            agent.body
        );
        assert!(
            !agent.body.contains("Async agent launched"),
            "{}",
            agent.body
        );

        let children = chat
            .iter()
            .filter(|item| item.parent_id.as_deref() == Some(agent.id.as_str()))
            .map(|item| (item.render_class, item.title.as_str(), item.body.as_str()))
            .collect::<Vec<_>>();
        assert_eq!(
            children,
            vec![
                (
                    ProjectionRenderClass::CommandCard,
                    "Bash ls",
                    "notes.md\none.txt"
                ),
                (
                    ProjectionRenderClass::NestedTranscriptCard,
                    "Subagent",
                    "The directory holds two files, `notes.md` and `one.txt`."
                ),
                (
                    ProjectionRenderClass::CommandCard,
                    "Bash wc -l one.txt",
                    "       2 one.txt"
                ),
                (
                    ProjectionRenderClass::NestedTranscriptCard,
                    "Subagent",
                    "`one.txt` has 2 lines."
                ),
            ]
        );
    }

    #[test]
    fn a_backgrounded_subagents_thinking_leaves_the_main_agents_reasoning_alone() {
        let chat = chat_items_for_claude_fixture(BACKGROUND_SUBAGENT);

        // A subagent's thinking-only message arrives whole, with no
        // `message_start` of its own. Keyed on the main thread's open message
        // it merged into the main agent's reasoning card and dragged that card
        // inside the subagent's; both now stay where they belong.
        let reasoning = chat
            .iter()
            .filter(|item| item.render_class == ProjectionRenderClass::ReasoningCard)
            .map(|item| (item.body.as_str(), item.parent_id.is_some()))
            .collect::<Vec<_>>();
        assert_eq!(
            reasoning,
            vec![
                ("Thought for ~311 tokens", false),
                ("Thought for ~210 tokens", false),
            ]
        );
    }

    #[test]
    fn a_subagents_conversation_nests_under_its_agent_card() {
        let chat = chat_items_for_claude_fixture(SUBAGENTS_AND_BACKGROUND_TASKS);
        let agent = chat
            .iter()
            .find(|item| item.title == "Agent Audit the renderer")
            .expect("an Agent card");

        // The subagent's prompt is not something the human typed, and its
        // report is not the main agent's answer.
        let users = chat
            .iter()
            .filter(|item| item.render_class == ProjectionRenderClass::UserChat)
            .count();
        assert_eq!(users, 0);
        let answers = chat
            .iter()
            .filter(|item| item.render_class == ProjectionRenderClass::AssistantChat)
            .map(|item| item.body.as_str())
            .collect::<Vec<_>>();
        assert_eq!(answers, vec!["Tests are running in the background."]);

        let children = chat
            .iter()
            .filter(|item| item.parent_id.as_deref() == Some(agent.id.as_str()))
            .map(|item| (item.render_class, item.title.as_str(), item.body.as_str()))
            .collect::<Vec<_>>();
        assert_eq!(
            children,
            vec![
                (
                    ProjectionRenderClass::SubagentCard,
                    "Asked subagent",
                    "Find where the timeline drops items."
                ),
                (
                    ProjectionRenderClass::CommandCard,
                    "Bash rg render_class desktop/src",
                    "desktop/src/lib/chatFormat.ts:9"
                ),
                (
                    ProjectionRenderClass::NestedTranscriptCard,
                    "Subagent",
                    "The allowlist lives in chatFormat.ts."
                ),
            ]
        );
    }
}
