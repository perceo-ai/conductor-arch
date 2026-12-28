use std::collections::BTreeMap;
use std::collections::{HashMap, HashSet, VecDeque};
use std::time::{Duration, Instant};

use crate::archcar::harness::ClaudeHarnessController;
use crate::archcar::harness_contract::{
    HarnessAdapterContext, HarnessCapability, HarnessControl, HarnessControlPlan,
    HarnessDescriptor, HarnessEffect, HarnessFeature, HarnessInput, HarnessPreflightSpec,
    HarnessRecoveryCause, HarnessRecoveryPlan, HarnessSignal, HarnessTurnStatus, InteractionAnswer,
    InteractionOption, InteractionQuestion, ManagedHarness, ManagedHarnessAdapter, NativeRecord,
    NativeWrite, ProviderInteractionDraft, ProviderInteractionKind, ProviderInteractionResolution,
    SupportMode, CORE_HARNESS_FEATURES, MANAGED_HARNESS_CONTRACT_VERSION,
};
use crate::chat_usage::{claude_context, claude_model, claude_window};
use crate::provider_events::{
    ProviderEventContext, ProviderEventDraft, ProviderEventKind, ProviderEventPhase,
};
use crate::provider_projection::{BACKGROUND_AGENT_LAUNCH_BODY, BACKGROUND_AGENT_TASK_SUBTYPE};
use crate::turn_stop::{
    claude_failed_result, claude_refusal, claude_result_is_429, TurnStop, TurnStopCause,
};
use crate::usage_records::{claude_usage, ClaudeStart, UsageReport};
use crate::workspace::SessionKind;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tracing::{debug, info};

pub const CLAUDE_PROVIDER_NAME: &str = "claude";

const CLAUDE_OPTIONAL_CAPABILITIES: &[(HarnessCapability, SupportMode)] = &[
    (
        HarnessCapability::Goals,
        SupportMode::Unsupported {
            reason: "Claude stream-json does not expose native goals",
        },
    ),
    (
        HarnessCapability::NativeSlashCommands,
        SupportMode::Unsupported {
            reason: "Claude stream-json does not expose interactive slash commands",
        },
    ),
];

/// Claude's stream-json transport covers most of the extended set natively,
/// with two honest exceptions. It sends no per-input acknowledgement frame —
/// the daemon infers receipt from `message_start`, so acknowledgement is an
/// emulation rather than a provider guarantee. And model/effort changes cannot
/// be applied to a live process, so session controls restart and resume.
const CLAUDE_EXTENDED_FEATURES: &[(HarnessFeature, SupportMode)] = &[
    (HarnessFeature::ThreadScopedSession, SupportMode::Native),
    (HarnessFeature::InputAcknowledgement, SupportMode::Emulated),
    (HarnessFeature::Queueing, SupportMode::Native),
    (HarnessFeature::Interrupt, SupportMode::Native),
    (HarnessFeature::Resume, SupportMode::Native),
    (HarnessFeature::CrashRecovery, SupportMode::Native),
    (
        HarnessFeature::SessionControls,
        SupportMode::RestartRequired,
    ),
    (HarnessFeature::ProviderInteractions, SupportMode::Native),
];

pub static CLAUDE_MANAGED_HARNESS_DESCRIPTOR: HarnessDescriptor = HarnessDescriptor {
    contract_version: MANAGED_HARNESS_CONTRACT_VERSION,
    kind: SessionKind::CLAUDE,
    provider_key: CLAUDE_PROVIDER_NAME,
    display_name: "Claude Code",
    default_executable: "claude",
    preflight: HarnessPreflightSpec {
        command: &["claude", "auth", "status"],
        auth_guidance: "Run `claude auth login`.",
    },
    core_features: CORE_HARNESS_FEATURES,
    extended_features: CLAUDE_EXTENDED_FEATURES,
    optional_capabilities: CLAUDE_OPTIONAL_CAPABILITIES,
};

impl ManagedHarness for ClaudeHarnessController {
    fn descriptor(&self) -> &'static HarnessDescriptor {
        &CLAUDE_MANAGED_HARNESS_DESCRIPTOR
    }

    fn create_adapter(
        &self,
        context: HarnessAdapterContext,
    ) -> Result<Box<dyn ManagedHarnessAdapter>> {
        Ok(Box::new(ClaudeManagedAdapter::new(context)))
    }
}

pub(crate) struct ClaudeManagedAdapter {
    context: HarnessAdapterContext,
    parser: ClaudeStreamParser,
    pub(crate) tracker: ClaudeTurnTracker,
    /// `control_request.request_id` → the tool input we were asked about, kept
    /// so an `allow` can echo back the `updatedInput` claude expects.
    pending_interactions: HashMap<String, Value>,
    control_request_seq: u64,
    /// Planning turns must not edit the tree. Claude enforces this itself in
    /// plan mode, but we answer its permission asks, so we must not hand back
    /// an `allow` that would undo that.
    plan_mode: bool,
    /// An interrupt we asked for and whose `result` has not arrived yet. The
    /// CLI ends an interrupted turn with `subtype: "error_during_execution"`,
    /// which is indistinguishable from a crashed turn in the payload itself —
    /// so without this the stop button marked the chat failed and showed
    /// "Claude Code returned a failed result."
    interrupt_pending: bool,
    /// Interrupts we have sent and not yet seen answered, by `request_id`,
    /// each with the inputs that were outstanding when it was sent. The answer
    /// carries `still_queued`, the provider's own account of what it is
    /// holding, which decides what of those inputs may be put back. An input
    /// written after the stop is not the stop's to settle.
    pending_interrupts: HashMap<String, Vec<String>>,
    /// Why the provider refused the running turn, until its `result` arrives
    /// or another turn begins: the `result` may never come.
    refusal: Option<PendingRefusal>,
    /// When a message was last answered with "too many requests" and nothing
    /// else, for a limit that is only named afterwards.
    refused_result: Option<Instant>,
    /// The conversation this process picked up, if it did not begin a new one.
    resumed_session_id: Option<String>,
    /// Whether that conversation has reported its usage in this process.
    resume_reported: bool,
    /// The model claude last said it runs.
    model: Option<String>,
}

/// What the provider's answer to one stop means, in our own ids.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct InterruptSettlement {
    retained: Vec<String>,
    dropped: Vec<String>,
    covered: Vec<String>,
}

#[derive(Debug, Clone)]
struct TrackedClaudeInput {
    local_input_id: String,
    content: String,
    visible_content: Option<String>,
    turn_id: u64,
    acknowledged: bool,
    started: bool,
    /// The agent did something, beyond repeating the message.
    worked: bool,
}

#[derive(Debug, Default)]
pub(crate) struct ClaudeTurnTracker {
    initialized: bool,
    /// `claude --input-format stream-json` withholds `system/init` until it has
    /// read a user message, so the transport being up — not init — is what says
    /// "this session can accept input".
    transport_started: bool,
    next_local_turn: u64,
    written_inputs: VecDeque<TrackedClaudeInput>,
    active_turn: Option<TrackedClaudeInput>,
    completed_result_ids: HashSet<(u64, String)>,
    /// The open turn claude started by itself: a background task finished, or
    /// another session wrote to it. No input of ours stands for it.
    provider_turn: Option<String>,
    next_provider_turn: u64,
}

impl ClaudeTurnTracker {
    pub(crate) fn ready(&self) -> bool {
        (self.initialized || self.transport_started)
            && self.written_inputs.is_empty()
            && self.active_turn.is_none()
            && self.provider_turn.is_none()
    }

    /// Claude sends `system/init` as every turn begins. With no input of ours
    /// outstanding, the turn is one it started by itself.
    ///
    /// The first `init` is not taken as one: it may only say that the session
    /// is up, and a turn that never ends would leave the chat busy for good.
    fn note_initialized(&mut self, effects: &mut Vec<HarnessEffect>) {
        let begins_a_turn = std::mem::replace(&mut self.initialized, true);
        if begins_a_turn && self.ready() {
            self.next_provider_turn += 1;
            let turn_id = format!("provider-turn-{}", self.next_provider_turn);
            self.provider_turn = Some(turn_id.clone());
            effects.push(HarnessEffect::ProviderTurnStarted { turn_id });
        }
    }

    fn note_transport_started(&mut self) {
        self.transport_started = true;
    }

    fn note_input_written(
        &mut self,
        local_input_id: String,
        content: String,
        visible_content: Option<String>,
    ) {
        self.next_local_turn = self.next_local_turn.saturating_add(1);
        self.written_inputs.push_back(TrackedClaudeInput {
            local_input_id,
            content,
            visible_content,
            turn_id: self.next_local_turn,
            acknowledged: false,
            started: false,
            worked: false,
        });
    }

    fn settle_failed_input_write(&mut self, local_input_id: &str) {
        self.written_inputs
            .retain(|pending| pending.local_input_id != local_input_id);
        if self
            .active_turn
            .as_ref()
            .is_some_and(|active| active.local_input_id == local_input_id)
        {
            self.active_turn = None;
        }
    }

    /// The provider let these go on a stop: no turn will take them in, so
    /// nothing would ever settle them here, and the session would read busy
    /// for good. Only inputs still waiting are pruned; the active turn ends by
    /// its own `result`. Returns the ids pruned.
    fn drop_unretained(&mut self, covered: &[String], retained: &[String]) -> Vec<String> {
        let mut dropped = Vec::new();
        self.written_inputs.retain(|written| {
            let lost = covered.contains(&written.local_input_id)
                && !retained.contains(&written.local_input_id);
            if lost {
                dropped.push(written.local_input_id.clone());
            }
            !lost
        });
        dropped
    }

    /// Every input this tracker still expects a turn for, oldest first.
    fn outstanding_input_ids(&self) -> Vec<String> {
        self.active_turn
            .iter()
            .chain(self.written_inputs.iter())
            .map(|input| input.local_input_id.clone())
            .collect()
    }

    fn note_replayed_user(&mut self, text: &str, effects: &mut Vec<HarnessEffect>) {
        if self.active_turn.is_none() && (self.initialized || self.transport_started) {
            let Some(front) = self.written_inputs.front() else {
                return;
            };
            if front.content != text {
                return;
            }
            self.active_turn = self.written_inputs.pop_front();
        }

        let Some(active) = self.active_turn.as_mut() else {
            return;
        };
        // The next written input echoed while this turn is open: claude took
        // it in at a tool boundary, into this turn, whose one `result`
        // answers both. Left queued, it would wait for a turn of its own that
        // never comes.
        let echoes_active = active.content == text && !active.acknowledged;
        if !echoes_active
            && self
                .written_inputs
                .front()
                .is_some_and(|next| next.content == text)
        {
            if let Some(merged) = self.written_inputs.pop_front() {
                effects.push(HarnessEffect::InputAcknowledged {
                    local_input_id: merged.local_input_id,
                });
            }
            return;
        }
        if active.content == text && !active.acknowledged {
            active.acknowledged = true;
            effects.push(HarnessEffect::InputAcknowledged {
                local_input_id: active.local_input_id.clone(),
            });
        }
        if active.content == text && !active.started {
            active.started = true;
            effects.push(HarnessEffect::TurnStarted {
                local_input_id: active.local_input_id.clone(),
            });
        }
    }

    fn visible_content_for_replayed_user(&self, text: &str) -> Option<&str> {
        self.active_turn
            .as_ref()
            .filter(|active| active.content == text)
            .and_then(|active| active.visible_content.as_deref())
            .or_else(|| {
                self.written_inputs
                    .front()
                    .filter(|pending| pending.content == text)
                    .and_then(|pending| pending.visible_content.as_deref())
            })
    }

    fn note_provider_turn_started(&mut self, effects: &mut Vec<HarnessEffect>) {
        // Claude's own turn is under way. It takes a written input in only
        // when it echoes it.
        if self.active_turn.is_none() && self.provider_turn.is_some() {
            return;
        }
        if self.active_turn.is_none() {
            self.active_turn = self.written_inputs.pop_front();
        }
        let Some(active) = self.active_turn.as_mut() else {
            return;
        };
        active.worked = true;
        if !active.started {
            active.started = true;
            effects.push(HarnessEffect::TurnStarted {
                local_input_id: active.local_input_id.clone(),
            });
        }
    }

    /// Whether a message waits for an answer the agent has not begun.
    fn turn_not_begun(&self) -> bool {
        self.active_turn
            .as_ref()
            .or(self.written_inputs.front())
            .is_some_and(|input| !input.worked)
    }

    fn result_completed(&self, result_id: &str) -> bool {
        // Whatever its id, a result ends claude's own turn if one is open.
        if self.active_turn.is_none() && self.provider_turn.is_some() {
            return false;
        }
        if let Some(turn_id) = self
            .active_turn
            .as_ref()
            .map(|active| active.turn_id)
            .or_else(|| self.written_inputs.front().map(|pending| pending.turn_id))
        {
            return self
                .completed_result_ids
                .contains(&(turn_id, result_id.to_owned()));
        }

        self.completed_result_ids
            .iter()
            .any(|(_, completed_id)| completed_id == result_id)
    }

    fn note_terminal_result(
        &mut self,
        result_id: String,
        status: ClaudeResultStatus,
        effects: &mut Vec<HarnessEffect>,
    ) {
        if let Some(turn_id) = self.provider_turn.take() {
            // This ends claude's own turn. An input it did not take in gets a
            // turn of its own; one it did is completed below, for both.
            if self.active_turn.is_none() {
                effects.push(HarnessEffect::ProviderTurnCompleted { turn_id });
                return;
            }
        }
        if self.active_turn.is_none() {
            self.active_turn = self.written_inputs.pop_front();
            if let Some(active) = self.active_turn.as_mut().filter(|active| !active.started) {
                active.started = true;
                effects.push(HarnessEffect::TurnStarted {
                    local_input_id: active.local_input_id.clone(),
                });
            }
        }
        let Some(active) = self.active_turn.take() else {
            return;
        };
        if !self
            .completed_result_ids
            .insert((active.turn_id, result_id))
        {
            return;
        }
        effects.push(HarnessEffect::TurnCompleted {
            local_input_id: active.local_input_id,
            status: claude_result_to_harness_status(status),
        });
    }
}

impl ClaudeManagedAdapter {
    pub(crate) fn new(context: HarnessAdapterContext) -> Self {
        Self {
            resumed_session_id: context.native_session_id.clone(),
            resume_reported: false,
            model: context.controls.model.clone(),
            context,
            parser: ClaudeStreamParser::default(),
            tracker: ClaudeTurnTracker::default(),
            pending_interactions: HashMap::new(),
            control_request_seq: 0,
            plan_mode: false,
            interrupt_pending: false,
            pending_interrupts: HashMap::new(),
            refusal: None,
            refused_result: None,
        }
    }

    fn usage_report(&mut self, event: &ClaudeProviderEventDraft) -> Option<UsageReport> {
        let session = event
            .session_id
            .as_deref()
            .or(self.context.native_session_id.as_deref())?;
        let start = match self.resumed_session_id.as_deref() {
            Some(resumed) if resumed == session && self.resume_reported => ClaudeStart::Resumed,
            Some(resumed) if resumed == session => ClaudeStart::JustResumed,
            _ => ClaudeStart::New,
        };
        let report = claude_usage(&event.raw_json, session, self.model.as_deref(), start)?;
        self.resume_reported |= start == ClaudeStart::JustResumed;
        Some(report)
    }

    fn provider_context(&self) -> ProviderEventContext {
        ProviderEventContext::runtime(
            None,
            Some(self.context.thread_id),
            Some(self.context.session_id),
            "claude-stream-json",
        )
    }

    /// What this ask resolves to without asking the human, if anything.
    ///
    /// Ordinary tool permissions are approved outright in the wide-open default
    /// — every tool call goes through this channel, so a round trip per call
    /// would tax every chat. While planning, tools that would change the tree
    /// are refused instead, because approving them would break the read-only
    /// promise plan mode makes.
    pub(crate) fn auto_resolution_for(
        &self,
        draft: &ProviderInteractionDraft,
    ) -> Option<ProviderInteractionResolution> {
        if draft.kind != ProviderInteractionKind::Permission {
            return None;
        }
        let tool_name =
            string_at(&draft.native_request, &["request", "tool_name"]).unwrap_or_default();
        if self.plan_mode && claude_tool_mutates_workspace(&tool_name) {
            return Some(ProviderInteractionResolution::Deny {
                reason: Some(
                    "Planning, not building yet — propose the change with ExitPlanMode instead."
                        .to_owned(),
                ),
            });
        }
        Some(ProviderInteractionResolution::Approve)
    }

    pub(crate) fn note_plan_mode(&mut self, plan_mode: bool) {
        self.plan_mode = plan_mode;
    }

    /// The transport is up and claude's stdin accepts input. Claude does not
    /// announce this itself in stream-json input mode (it holds `system/init`
    /// back until it has read a message), so the session loop reports it.
    pub(crate) fn note_transport_started(&mut self) {
        self.tracker.note_transport_started();
    }

    /// A `control_request` line, turned into the ask it represents.
    ///
    /// Claude routes tool permission through `can_use_tool` when launched with
    /// `--permission-prompt-tool stdio`; that same channel carries the two
    /// tools that make plan mode work — `AskUserQuestion` and `ExitPlanMode`.
    /// Returns `None` for any other line so the transcript parser handles it.
    fn control_request_interaction(
        &mut self,
        line: &str,
    ) -> Result<Option<ProviderInteractionDraft>> {
        let Ok(value) = serde_json::from_str::<Value>(line) else {
            return Ok(None);
        };
        if string_at(&value, &["type"]).as_deref() != Some("control_request") {
            return Ok(None);
        }
        let Some(request_id) = string_at(&value, &["request_id"]) else {
            return Ok(None);
        };
        if string_at(&value, &["request", "subtype"]).as_deref() != Some("can_use_tool") {
            return Ok(None);
        }
        let tool_name = string_at(&value, &["request", "tool_name"]).unwrap_or_default();
        let tool_input = value
            .pointer("/request/input")
            .cloned()
            .unwrap_or(Value::Null);
        let kind = claude_interaction_kind(&tool_name);
        let (title, detail, questions) = match kind {
            ProviderInteractionKind::PlanApproval => (
                "Plan ready for review".to_owned(),
                string_at(&tool_input, &["plan"]).unwrap_or_default(),
                Vec::new(),
            ),
            ProviderInteractionKind::UserQuestion => {
                let questions = claude_questions(&tool_input);
                let title = questions
                    .first()
                    .map(|question| question.header.clone())
                    .unwrap_or_else(|| "Question".to_owned());
                let detail = questions
                    .iter()
                    .map(|question| question.question.as_str())
                    .collect::<Vec<_>>()
                    .join("\n");
                (title, detail, questions)
            }
            ProviderInteractionKind::Permission => (
                format!("{tool_name} permission"),
                string_at(&value, &["request", "description"]).unwrap_or_default(),
                Vec::new(),
            ),
        };
        self.pending_interactions
            .insert(request_id.clone(), tool_input);
        Ok(Some(ProviderInteractionDraft {
            provider_key: CLAUDE_PROVIDER_NAME.to_owned(),
            workspace: self.context.workspace.clone(),
            thread_id: self.context.thread_id,
            session_id: self.context.session_id,
            native_session_id: self.context.native_session_id.clone(),
            native_id: request_id,
            kind,
            title,
            detail,
            questions,
            auto_resolution_ms: None,
            native_request: value,
        }))
    }

    /// The `control_response` that answers a pending `can_use_tool`.
    ///
    /// Only `allow` lets the tool run, and it cannot carry text back — verified
    /// against claude 2.1.228: answering `AskUserQuestion` with `allow` returns
    /// "The user did not answer the questions" to the model. `deny` + `message`
    /// is the channel that delivers our words, so answers and plan revisions
    /// both go out that way.
    fn control_response_for(
        &mut self,
        native_id: &str,
        resolution: &ProviderInteractionResolution,
    ) -> NativeWrite {
        let tool_input = self
            .pending_interactions
            .remove(native_id)
            .unwrap_or(Value::Null);
        let response = match resolution {
            ProviderInteractionResolution::Approve
            | ProviderInteractionResolution::ApproveForSession => {
                json!({ "behavior": "allow", "updatedInput": tool_input })
            }
            ProviderInteractionResolution::Deny { reason } => json!({
                "behavior": "deny",
                "message": reason.clone().unwrap_or_else(|| "Denied.".to_owned()),
            }),
            ProviderInteractionResolution::Answer { answers } => json!({
                "behavior": "deny",
                "message": format_claude_answers(answers),
            }),
            ProviderInteractionResolution::Defer => json!({
                "behavior": "deny",
                "message": "Deferred — ask again when it matters.",
            }),
        };
        let payload = json!({
            "type": "control_response",
            "response": {
                "subtype": "success",
                "request_id": native_id,
                "response": response,
            },
        });
        claude_native_write(payload)
    }

    /// Switch permission mode without restarting. Verified against claude
    /// 2.1.228: this overrides the launch `--permission-mode` mid-session and
    /// the CLI answers with a `control_response` carrying the new mode.
    fn set_permission_mode_write(&mut self, mode: &str) -> NativeWrite {
        self.control_request_seq = self.control_request_seq.saturating_add(1);
        let payload = json!({
            "type": "control_request",
            "request_id": format!("archcar-mode-{}-{}", self.context.session_id, self.control_request_seq),
            "request": { "subtype": "set_permission_mode", "mode": mode },
        });
        claude_native_write(payload)
    }

    /// Cancel the running turn without taking the session down with it.
    ///
    /// Verified against claude 2.1.329: SIGINT to the process group ends the
    /// whole CLI (exit 0), so the chat's transport died with the turn and every
    /// later steer hit a broken pipe. This control request cancels the turn in
    /// place — the CLI answers `{"still_queued": []}`, stays up, and takes the
    /// next input normally. The capability list it prints at init advertises
    /// it (`interrupt_receipt_v1`, `interrupt_cancel_queued_v1`).
    fn interrupt_write(&mut self) -> NativeWrite {
        self.control_request_seq = self.control_request_seq.saturating_add(1);
        self.interrupt_pending = true;
        let request_id = format!(
            "archcar-interrupt-{}-{}",
            self.context.session_id, self.control_request_seq
        );
        self.pending_interrupts
            .insert(request_id.clone(), self.tracker.outstanding_input_ids());
        let payload = json!({
            "type": "control_request",
            "request_id": request_id,
            "request": { "subtype": "interrupt" },
        });
        claude_native_write(payload)
    }

    /// Stop one background task.
    ///
    /// Verified against claude 2.1.358: the CLI kills that task alone, then
    /// reports it with a `task_notification` of status `stopped`, which is
    /// what moves its card. It answers `success` for an id it does not know
    /// too, so the answer itself says nothing.
    fn stop_task_write(&mut self, task_id: &str) -> NativeWrite {
        self.control_request_seq = self.control_request_seq.saturating_add(1);
        claude_native_write(json!({
            "type": "control_request",
            "request_id": format!(
                "archcar-stop-task-{}-{}",
                self.context.session_id, self.control_request_seq
            ),
            "request": { "subtype": "stop_task", "task_id": task_id },
        }))
    }

    /// The answer to one of our interrupts, read as "what is still mine to
    /// deliver". `None` for any other line.
    ///
    /// The ids in `still_queued` are the provider's, not ours, and their shape
    /// is not something we can rely on: only the texts are matchable. So an
    /// entry we cannot place falls back to naming every input we have written
    /// and claude has not taken into a turn. That errs towards the provider
    /// keeping the message, because the cost of being wrong the other way is
    /// delivering the user's words twice.
    ///
    /// Each entry claims a distinct written input: two steers with the same
    /// text are two messages, and claude holding both must keep both ours.
    /// Only inputs the stop covered are candidates, and only they can be
    /// dropped: one written after the stop is still on its way.
    fn interrupt_settlement(&mut self, line: &str) -> Result<Option<InterruptSettlement>> {
        let Ok(value) = serde_json::from_str::<Value>(line) else {
            return Ok(None);
        };
        if string_at(&value, &["type"]).as_deref() != Some("control_response") {
            return Ok(None);
        }
        let Some(request_id) = string_at(&value, &["response", "request_id"]) else {
            return Ok(None);
        };
        let Some(covered) = self.pending_interrupts.remove(&request_id) else {
            return Ok(None);
        };
        let entries = value
            .pointer("/response/response/still_queued")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let mut retained = Vec::new();
        for entry in &entries {
            let placed = claude_user_message_text(entry).and_then(|text| {
                self.tracker
                    .written_inputs
                    .iter()
                    .find(|written| {
                        written.content == text
                            && covered.contains(&written.local_input_id)
                            && !retained.contains(&written.local_input_id)
                    })
                    .map(|written| written.local_input_id.clone())
            });
            match placed {
                Some(local_input_id) => retained.push(local_input_id),
                None => {
                    return Ok(Some(InterruptSettlement {
                        retained: self.written_input_ids(),
                        dropped: Vec::new(),
                        covered,
                    }))
                }
            }
        }
        let dropped = self.tracker.drop_unretained(&covered, &retained);
        Ok(Some(InterruptSettlement {
            retained,
            dropped,
            covered,
        }))
    }

    fn written_input_ids(&self) -> Vec<String> {
        self.tracker
            .written_inputs
            .iter()
            .map(|written| written.local_input_id.clone())
            .collect()
    }

    pub(crate) fn settle_failed_input_write(&mut self, local_input_id: &str) {
        self.tracker.settle_failed_input_write(local_input_id);
    }
}

fn claude_result_to_harness_status(status: ClaudeResultStatus) -> HarnessTurnStatus {
    match status {
        ClaudeResultStatus::Success => HarnessTurnStatus::Success,
        ClaudeResultStatus::Failed | ClaudeResultStatus::Declined => HarnessTurnStatus::Failed,
        ClaudeResultStatus::Interrupted => HarnessTurnStatus::Interrupted,
        ClaudeResultStatus::Deferred => HarnessTurnStatus::Deferred,
    }
}

impl ManagedHarnessAdapter for ClaudeManagedAdapter {
    fn encode_input(&mut self, input: HarnessInput) -> Result<NativeWrite> {
        // Whatever fails after this may be the new input's doing.
        self.refusal = None;
        self.refused_result = None;
        let payload = encode_claude_user_message(&input.content);
        let mut native_payload =
            serde_json::to_vec(&payload).context("serialize Claude stream-json input")?;
        native_payload.push(b'\n');
        self.tracker.note_input_written(
            input.local_input_id.clone(),
            input.content,
            input.visible_content,
        );

        Ok(NativeWrite {
            provider_key: CLAUDE_PROVIDER_NAME,
            local_input_id: Some(input.local_input_id),
            payload: native_payload,
        })
    }

    fn observe_native(&mut self, record: NativeRecord) -> Result<Vec<HarnessEffect>> {
        anyhow::ensure!(
            record.provider_key == CLAUDE_PROVIDER_NAME,
            "Claude adapter received native record for {}",
            record.provider_key,
        );
        let input = std::str::from_utf8(&record.payload).context("decode Claude stream-json")?;
        let mut effects = Vec::new();

        let lines = input
            .lines()
            .filter(|line| !line.trim().is_empty())
            .flat_map(split_parallel_tool_results);
        for line in lines {
            let line = line.as_ref();
            // Control requests are the provider asking *us* something
            // (`can_use_tool`), not transcript content. They carry a
            // `request_id` that must be answered on stdin before the tool runs,
            // so they are handled before the transcript parser sees them.
            if let Some(draft) = self.control_request_interaction(line)? {
                effects.push(HarnessEffect::InteractionRequested(draft));
                continue;
            }
            // The answer to a stop we asked for: it says what claude is still
            // holding, which is what decides whether a written input may be
            // put back or must be left to the provider.
            if let Some(settlement) = self.interrupt_settlement(line)? {
                let pruned = !settlement.dropped.is_empty();
                effects.push(HarnessEffect::InterruptSettled {
                    retained_local_input_ids: settlement.retained,
                    dropped_local_input_ids: settlement.dropped,
                    covered_local_input_ids: settlement.covered,
                });
                // The stopped turn's `result` may have come first and found
                // the dropped inputs still waiting; nothing else would say
                // the session is free again.
                if pruned && self.tracker.ready() {
                    effects.push(HarnessEffect::Ready);
                }
                continue;
            }
            let Some(event) = self.parser.parse_line(line)? else {
                continue;
            };
            let event_kind = event.kind;
            let lifecycle_signal = event.lifecycle_signal();
            log_claude_stream_event(&event, lifecycle_signal.as_ref());
            let terminal_result_id = matches!(event_kind, ClaudeProviderEventKind::Result)
                .then(|| claude_terminal_result_id(&event));
            if terminal_result_id
                .as_deref()
                .is_some_and(|result_id| self.tracker.result_completed(result_id))
            {
                continue;
            }
            let replayed_input = matches!(
                &lifecycle_signal,
                Some(ClaudeLifecycleSignal::UserInputReplayed { .. })
            );
            let visible_replayed_input = if let Some(ClaudeLifecycleSignal::UserInputReplayed {
                text,
            }) = &lifecycle_signal
            {
                self.tracker.visible_content_for_replayed_user(text)
            } else {
                None
            }
            .map(str::to_owned);
            let retry_message = string_at(&event.raw_json, &["error"]);
            let retry_delay_ms = number_at(&event.raw_json, &["retry_delay_ms"]);
            let limit_message = rate_limit_message(&event.raw_json);
            let limit_retry_after_ms = rate_limit_retry_after_ms(&event.raw_json);
            let limit_is_silent = rate_limit_is_silent(&event.raw_json);
            let limit_rejects_request = rate_limit_rejects_request(&event.raw_json);
            let mut provider_event_drafts = event
                .clone()
                .into_provider_event_drafts(self.provider_context());
            if let Some(visible_input) = visible_replayed_input.as_deref() {
                for draft in provider_event_drafts.iter_mut() {
                    if draft.kind == ProviderEventKind::UserInput {
                        draft.normalized_payload["body"] = json!(visible_input);
                    }
                }
            }
            if !(event_kind == ClaudeProviderEventKind::RateLimit && limit_is_silent) {
                effects.extend(
                    provider_event_drafts
                        .into_iter()
                        .map(HarnessEffect::ProviderEvent),
                );
            }

            if let Some(fill) = claude_context(&event.raw_json) {
                effects.push(HarnessEffect::ContextMeasured(fill));
            }

            match lifecycle_signal {
                Some(ClaudeLifecycleSignal::Initialized(init)) => {
                    // Claude says this at the start of every turn.
                    self.refusal = None;
                    self.refused_result = None;
                    self.tracker.note_initialized(&mut effects);
                    self.context.native_session_id = Some(init.session_id.clone());
                    if let Some(model) = init.model.as_deref() {
                        effects.push(HarnessEffect::ContextMeasured(claude_model(model)));
                        self.model.clone_from(&init.model);
                    }
                    effects.push(HarnessEffect::Initialized {
                        native_session_id: init.session_id,
                        model: init.model,
                    });
                    effects.push(HarnessEffect::CapabilitiesObserved(init.capabilities));
                    if self.tracker.ready() {
                        effects.push(HarnessEffect::Ready);
                    }
                }
                Some(ClaudeLifecycleSignal::UserInputReplayed { text }) => {
                    self.tracker.note_replayed_user(&text, &mut effects);
                }
                Some(ClaudeLifecycleSignal::TurnFinished { status, .. }) => {
                    // An interrupt we asked for ends the turn as
                    // `error_during_execution`. That is the turn stopping on
                    // request, not the session breaking: it must not surface as
                    // a fatal, and the turn's own status is `interrupted`.
                    let interrupted_on_request = std::mem::take(&mut self.interrupt_pending);
                    let status = if interrupted_on_request && status == ClaudeResultStatus::Failed {
                        ClaudeResultStatus::Interrupted
                    } else {
                        status
                    };
                    if let Some(report) = self.usage_report(&event) {
                        effects.push(HarnessEffect::UsageReported(report));
                    }
                    if let Some(window) = claude_window(&event.raw_json, self.model.as_deref()) {
                        effects.push(HarnessEffect::ContextMeasured(window));
                    }
                    let refusal = self.refusal.take();
                    let unexplained = refusal.is_none() && self.tracker.turn_not_begun();
                    // Not when it was interrupted: that the person stopped a
                    // refused turn does not mean it had gone on.
                    if status == ClaudeResultStatus::Success {
                        effects.push(HarnessEffect::TurnStopLifted);
                    }
                    let stop = (status == ClaudeResultStatus::Failed).then(|| {
                        let failed = claude_failed_result(&event.raw_json);
                        match refusal {
                            Some(refusal) => refusal.explain(
                                failed,
                                claude_result_is_429(&event.raw_json),
                                Instant::now(),
                            ),
                            None => failed,
                        }
                    });
                    self.refused_result = stop
                        .as_ref()
                        .filter(|stop| unexplained && stop.cause == TurnStopCause::Unclear)
                        .filter(|_| claude_result_is_429(&event.raw_json))
                        .map(|_| Instant::now());
                    let result_id = terminal_result_id
                        .unwrap_or_else(|| claude_fallback_event_id(&event.raw_json));
                    if !interrupted_on_request {
                        if let Some(message) = claude_terminal_failure_message(&event) {
                            // At a usage limit nothing is wrong with the
                            // session: it takes what waits after the reset.
                            let limited = stop
                                .as_ref()
                                .is_some_and(|stop| stop.cause == TurnStopCause::UsageLimit);
                            effects.push(if limited {
                                HarnessEffect::TurnFailed {
                                    id: result_id.clone(),
                                    message,
                                }
                            } else {
                                HarnessEffect::Fatal(message)
                            });
                        }
                    }
                    let before = effects.len();
                    self.tracker
                        .note_terminal_result(result_id, status, &mut effects);
                    if let Some(stop) = stop {
                        insert_turn_stop(&mut effects, before, stop);
                    }
                    if self.tracker.ready() {
                        effects.push(HarnessEffect::Ready);
                    }
                }
                // Nothing to do until the hook can register a pending
                // interaction and resume the tool; the event is still
                // persisted for the timeline.
                Some(ClaudeLifecycleSignal::DeferredTool { .. }) => {}
                None => {}
            }

            if matches!(
                event_kind,
                ClaudeProviderEventKind::UserMessage | ClaudeProviderEventKind::MessageStart
            ) && !replayed_input
            {
                let before = effects.len();
                self.tracker.note_provider_turn_started(&mut effects);
                let another_turn = effects[before..]
                    .iter()
                    .any(|effect| matches!(effect, HarnessEffect::TurnStarted { .. }));
                let from_sub_agent = string_at(&event.raw_json, &["parent_tool_use_id"]).is_some();
                if another_turn {
                    self.refusal = None;
                    self.refused_result = None;
                } else if !from_sub_agent && self.refusal.take().is_some() {
                    // The refused turn is carrying on.
                    effects.push(HarnessEffect::TurnStopLifted);
                }
            }

            if event_kind == ClaudeProviderEventKind::ApiRetry {
                effects.push(HarnessEffect::Retry {
                    message: retry_message.unwrap_or_else(|| "Claude API retry".to_owned()),
                    delay_ms: retry_delay_ms,
                });
            } else if event_kind == ClaudeProviderEventKind::RateLimit && !limit_is_silent {
                effects.push(HarnessEffect::RateLimited {
                    message: limit_message,
                    retry_after_ms: limit_retry_after_ms,
                });
                if limit_rejects_request {
                    // The `result` that usually follows says less than this
                    // event does, so the reason is kept for it.
                    // Or it came first, and the turn is over already.
                    let over = self
                        .refused_result
                        .take()
                        .is_some_and(|at| at.elapsed() < REFUSAL_RESULT_WINDOW);
                    let refusal = TurnStop {
                        nothing_done: over,
                        not_begun: self.tracker.turn_not_begun(),
                        ..claude_refusal(&event.raw_json)
                    };
                    self.refusal = Some(PendingRefusal {
                        stop: TurnStop {
                            nothing_done: refusal.not_begun,
                            not_begun: false,
                            ..refusal.clone()
                        },
                        at: Instant::now(),
                    });
                    let before = effects.len();
                    self.tracker.note_terminal_result(
                        claude_fallback_event_id(&event.raw_json),
                        ClaudeResultStatus::Failed,
                        &mut effects,
                    );
                    insert_turn_stop(&mut effects, before, refusal);
                    if self.tracker.ready() {
                        effects.push(HarnessEffect::Ready);
                    }
                }
            }
        }

        Ok(effects)
    }

    fn plan_control(&mut self, control: HarnessControl) -> HarnessControlPlan {
        match control {
            HarnessControl::Kill => {
                HarnessControlPlan::Signal(HarnessSignal::TerminateProcessGroup)
            }
            HarnessControl::Interrupt => HarnessControlPlan::NativeWrite(self.interrupt_write()),
            HarnessControl::StopTask(task_id) => {
                HarnessControlPlan::NativeWrite(self.stop_task_write(&task_id))
            }
            HarnessControl::SetModel(model) => {
                self.context.controls.model = model;
                HarnessControlPlan::RestartRequired(self.context.controls.clone())
            }
            HarnessControl::SetEffort(effort) => {
                self.context.controls.effort = effort;
                HarnessControlPlan::RestartRequired(self.context.controls.clone())
            }
            HarnessControl::SetFastMode(fast_mode) => {
                self.context.controls.fast_mode = Some(fast_mode);
                HarnessControlPlan::RestartRequired(self.context.controls.clone())
            }
            HarnessControl::SetPermissionMode(permission_mode) => {
                self.context.controls.permission_mode = permission_mode.clone();
                self.plan_mode = permission_mode.as_deref() == Some(CLAUDE_PLAN_MODE);
                match permission_mode {
                    // In-band, no restart: the CLI takes `set_permission_mode`
                    // over the same stdin the transcript rides on.
                    Some(mode) => {
                        HarnessControlPlan::NativeWrite(self.set_permission_mode_write(&mode))
                    }
                    None => HarnessControlPlan::RestartRequired(self.context.controls.clone()),
                }
            }
            HarnessControl::ResolveInteraction {
                native_id,
                resolution,
            } => {
                HarnessControlPlan::NativeWrite(self.control_response_for(&native_id, &resolution))
            }
        }
    }

    fn recovery_plan(&self, _cause: HarnessRecoveryCause) -> HarnessRecoveryPlan {
        match self.context.native_session_id.clone() {
            Some(native_session_id) => HarnessRecoveryPlan::RestartAndResume {
                native_session_id,
                controls: self.context.controls.clone(),
            },
            None => HarnessRecoveryPlan::Fail {
                message: "Claude session has no native session id to resume".to_owned(),
            },
        }
    }
}

fn claude_terminal_result_id(event: &ClaudeProviderEventDraft) -> String {
    event
        .provider_event_id
        .clone()
        .unwrap_or_else(|| claude_fallback_event_id(&event.raw_json))
}

fn log_claude_stream_event(
    event: &ClaudeProviderEventDraft,
    lifecycle_signal: Option<&ClaudeLifecycleSignal>,
) {
    match lifecycle_signal {
        Some(ClaudeLifecycleSignal::Initialized(init)) => {
            info!(
                native_session_id = %init.session_id,
                model = init.model.as_deref().unwrap_or("unknown"),
                capabilities = ?init.capabilities,
                "claude stream initialized"
            );
        }
        Some(ClaudeLifecycleSignal::UserInputReplayed { text }) => {
            info!(
                provider_event_id = event.provider_event_id.as_deref().unwrap_or("unknown"),
                chars = text.chars().count(),
                "claude stream replayed user input"
            );
        }
        Some(ClaudeLifecycleSignal::TurnFinished {
            status,
            stop_reason,
        }) => {
            info!(
                provider_event_id = event.provider_event_id.as_deref().unwrap_or("unknown"),
                status = ?status,
                stop_reason = stop_reason.as_deref().unwrap_or("none"),
                result_chars = event
                    .content_delta
                    .as_ref()
                    .map(|text| text.chars().count())
                    .unwrap_or(0),
                "claude stream turn finished"
            );
        }
        Some(ClaudeLifecycleSignal::DeferredTool { .. }) => {
            info!(
                provider_event_id = event.provider_event_id.as_deref().unwrap_or("unknown"),
                "claude stream deferred tool result"
            );
        }
        None => {}
    }

    if event.kind == ClaudeProviderEventKind::Reasoning {
        info!(
            provider_event_id = event.provider_event_id.as_deref().unwrap_or("unknown"),
            provider_message_id = event.provider_message_id.as_deref().unwrap_or("unknown"),
            content_block_index = ?event.content_block_index,
            subtype = event.subtype.as_deref().unwrap_or("unknown"),
            chars = event
                .content_delta
                .as_ref()
                .map(|text| text.chars().count())
                .unwrap_or(0),
            "claude stream thinking trace observed"
        );
    } else if let Some(thinking_tokens) = event.usage.thinking_tokens {
        info!(
            provider_event_id = event.provider_event_id.as_deref().unwrap_or("unknown"),
            kind = ?event.kind,
            thinking_tokens,
            "claude stream thinking token usage"
        );
    } else if event.kind != ClaudeProviderEventKind::Hook {
        debug!(
            provider_event_id = event.provider_event_id.as_deref().unwrap_or("unknown"),
            kind = ?event.kind,
            subtype = event.subtype.as_deref().unwrap_or("unknown"),
            content_chars = event
                .content_delta
                .as_ref()
                .map(|text| text.chars().count())
                .unwrap_or(0),
            "claude stream event"
        );
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ClaudeStreamLaunchConfig {
    pub persistent_input: bool,
    pub replay_user_messages: bool,
    pub resume: Option<String>,
    pub permission_mode: Option<String>,
    /// Name of the tool claude asks for permission with. `stdio` routes asks to
    /// our stdin as `can_use_tool` control requests.
    pub permission_prompt_tool: Option<String>,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub append_system_prompt: Option<String>,
    pub settings_json: Option<String>,
}

/// Which tools are asks for the human rather than permission checks. Claude
/// exposes `AskUserQuestion` / `ExitPlanMode` only when a permission prompt
/// tool is configured, and routes both through `can_use_tool`.
pub(crate) const CLAUDE_PLAN_MODE: &str = "plan";

/// Tools that write to the workspace. Read/search/inspect tools are fine while
/// planning; these are not.
fn claude_tool_mutates_workspace(tool_name: &str) -> bool {
    matches!(
        tool_name,
        "Write" | "Edit" | "MultiEdit" | "NotebookEdit" | "ApplyPatch" | "apply_patch"
    )
}

fn claude_interaction_kind(tool_name: &str) -> ProviderInteractionKind {
    match tool_name {
        "ExitPlanMode" => ProviderInteractionKind::PlanApproval,
        "AskUserQuestion" => ProviderInteractionKind::UserQuestion,
        _ => ProviderInteractionKind::Permission,
    }
}

fn claude_questions(tool_input: &Value) -> Vec<InteractionQuestion> {
    tool_input
        .get("questions")
        .and_then(Value::as_array)
        .map(|questions| {
            questions
                .iter()
                .enumerate()
                .map(|(index, question)| InteractionQuestion {
                    id: string_at(question, &["id"])
                        .unwrap_or_else(|| format!("question-{}", index + 1)),
                    header: string_at(question, &["header"]).unwrap_or_default(),
                    question: string_at(question, &["question"]).unwrap_or_default(),
                    options: question
                        .get("options")
                        .and_then(Value::as_array)
                        .map(|options| {
                            options
                                .iter()
                                .map(|option| InteractionOption {
                                    label: string_at(option, &["label"]).unwrap_or_default(),
                                    description: string_at(option, &["description"])
                                        .unwrap_or_default(),
                                })
                                .collect()
                        })
                        .unwrap_or_default(),
                    allow_other: question
                        .get("isOther")
                        .and_then(Value::as_bool)
                        .unwrap_or(true),
                    multi_select: question
                        .get("multiSelect")
                        .and_then(Value::as_bool)
                        .unwrap_or(false),
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Answers as a line per question, matching what the model reads back as the
/// tool result.
fn format_claude_answers(answers: &[InteractionAnswer]) -> String {
    if answers.is_empty() {
        return "The user gave no answer.".to_owned();
    }
    let body = answers
        .iter()
        .map(|answer| format!("{}: {}", answer.question_id, answer.values.join(", ")))
        .collect::<Vec<_>>()
        .join("\n");
    format!("User answered —\n{body}")
}

fn claude_native_write(payload: Value) -> NativeWrite {
    let mut bytes = serde_json::to_vec(&payload).unwrap_or_else(|_| b"{}".to_vec());
    bytes.push(b'\n');
    NativeWrite {
        provider_key: CLAUDE_PROVIDER_NAME,
        local_input_id: None,
        payload: bytes,
    }
}

/// The prose of a user message in any of the shapes claude uses for one: a
/// bare string, `{text}`, or a message whose content blocks carry the text.
/// `None` when the value is not a user message we can read.
fn claude_user_message_text(value: &Value) -> Option<String> {
    if let Some(text) = value.as_str() {
        return Some(text.to_owned());
    }
    if let Some(text) = string_at(value, &["text"]) {
        return Some(text);
    }
    for path in [&["message", "content"][..], &["content"][..]] {
        let blocks = match value.pointer(&format!("/{}", path.join("/"))) {
            Some(Value::Array(blocks)) => blocks,
            Some(Value::String(text)) => return Some(text.clone()),
            _ => continue,
        };
        let text = blocks
            .iter()
            .filter_map(|block| string_at(block, &["text"]))
            .collect::<Vec<_>>()
            .join("");
        if !text.is_empty() {
            return Some(text);
        }
    }
    None
}

pub fn encode_claude_user_message(input: &str) -> Value {
    json!({
        "type": "user",
        "message": {
            "role": "user",
            "content": [{"type": "text", "text": input}],
        },
        "parent_tool_use_id": null,
    })
}

pub fn build_claude_stream_args(config: &ClaudeStreamLaunchConfig) -> Vec<String> {
    let mut args = vec![
        "-p".to_owned(),
        "--output-format".to_owned(),
        "stream-json".to_owned(),
        "--verbose".to_owned(),
        "--include-partial-messages".to_owned(),
    ];

    if config.persistent_input {
        args.push("--input-format".to_owned());
        args.push("stream-json".to_owned());
        if config.replay_user_messages {
            args.push("--replay-user-messages".to_owned());
        }
    }
    push_optional_arg(
        &mut args,
        "--permission-prompt-tool",
        config.permission_prompt_tool.as_deref(),
    );
    push_optional_arg(&mut args, "--resume", config.resume.as_deref());
    push_optional_arg(
        &mut args,
        "--permission-mode",
        config.permission_mode.as_deref(),
    );
    if config.permission_mode.as_deref() == Some("bypassPermissions") {
        args.push("--dangerously-skip-permissions".to_owned());
    }
    push_optional_arg(&mut args, "--model", config.model.as_deref());
    push_optional_arg(&mut args, "--effort", config.effort.as_deref());
    push_optional_arg(
        &mut args,
        "--append-system-prompt",
        config.append_system_prompt.as_deref(),
    );
    push_optional_arg(&mut args, "--settings", config.settings_json.as_deref());

    args
}

fn push_optional_arg(args: &mut Vec<String>, flag: &str, value: Option<&str>) {
    if let Some(value) = value.and_then(non_empty) {
        args.push(flag.to_owned());
        args.push(value.to_owned());
    }
}

fn non_empty(value: &str) -> Option<&str> {
    let trimmed = value.trim();
    (!trimmed.is_empty()).then_some(trimmed)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClaudeProviderEventKind {
    Initialization,
    Session,
    UserMessage,
    AssistantMessage,
    MessageStart,
    MessageDelta,
    MessageStop,
    ContentBlockStart,
    ContentBlockDelta,
    ContentBlockStop,
    ToolUse,
    ToolInputDelta,
    ToolResult,
    Permission,
    Hook,
    /// A skill body claude injected into the conversation on its own behalf.
    SkillInjection,
    /// Feedback a hook sent back into the conversation, e.g. a Stop hook that
    /// refused to let the turn end.
    HookFeedback,
    /// The dimensions note claude appends after an image tool result.
    ImageCompanionNote,
    Subagent,
    /// A `system/task_*` record about work claude moved to the background: a
    /// backgrounded command or a background agent.
    BackgroundTask,
    Usage,
    ApiRetry,
    RateLimit,
    PromptSuggestion,
    Reasoning,
    DeferredResult,
    Result,
    Error,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClaudeInitMetadata {
    pub session_id: String,
    pub model: Option<String>,
    pub capabilities: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClaudeResultStatus {
    Success,
    Failed,
    Interrupted,
    Declined,
    Deferred,
}

#[derive(Debug, Clone, PartialEq)]
enum ClaudeLifecycleSignal {
    Initialized(ClaudeInitMetadata),
    UserInputReplayed {
        text: String,
    },
    TurnFinished {
        status: ClaudeResultStatus,
        stop_reason: Option<String>,
    },
    DeferredTool {
        tool_use: Value,
    },
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClaudeUsageDraft {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_tokens: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_tokens: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thinking_tokens: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_creation_input_tokens: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_read_input_tokens: Option<u64>,
}

impl ClaudeUsageDraft {
    fn is_empty(&self) -> bool {
        self.input_tokens.is_none()
            && self.output_tokens.is_none()
            && self.thinking_tokens.is_none()
            && self.cache_creation_input_tokens.is_none()
            && self.cache_read_input_tokens.is_none()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct ClaudeReasoningBlockDraft {
    content_block_index: u64,
    thinking: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ClaudeProviderEventDraft {
    pub provider: String,
    pub kind: ClaudeProviderEventKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_event_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_tool_use_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_message_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_tool_use_id: Option<String>,
    /// What the tool call was aimed at (path, command, pattern).
    pub tool_target: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_block_index: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_delta: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_usd: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subtype: Option<String>,
    #[serde(default, skip_serializing_if = "ClaudeUsageDraft::is_empty")]
    pub usage: ClaudeUsageDraft,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    reasoning_blocks: Vec<ClaudeReasoningBlockDraft>,
    /// A background task record for a subagent (`task_type: local_agent`),
    /// as opposed to a backgrounded shell command. Clients need the
    /// difference: an agent still working means the chat is not done; a dev
    /// server still running does not.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub background_agent: bool,
    pub raw_json: Value,
}

impl ClaudeProviderEventDraft {
    fn lifecycle_signal(&self) -> Option<ClaudeLifecycleSignal> {
        match self.kind {
            ClaudeProviderEventKind::Initialization => {
                Some(ClaudeLifecycleSignal::Initialized(ClaudeInitMetadata {
                    session_id: self.session_id.clone()?,
                    model: string_at(&self.raw_json, &["model"]),
                    capabilities: string_array_at(&self.raw_json, &["capabilities"]),
                }))
            }
            ClaudeProviderEventKind::UserMessage
                if self
                    .raw_json
                    .get("isReplay")
                    .and_then(Value::as_bool)
                    .unwrap_or(false) =>
            {
                Some(ClaudeLifecycleSignal::UserInputReplayed {
                    text: message_content_text(&self.raw_json, "text", "text")?,
                })
            }
            ClaudeProviderEventKind::Result => Some(ClaudeLifecycleSignal::TurnFinished {
                status: self.result_status()?,
                stop_reason: string_at(&self.raw_json, &["stop_reason"]),
            }),
            ClaudeProviderEventKind::DeferredResult => Some(ClaudeLifecycleSignal::DeferredTool {
                tool_use: self.raw_json.get("tool_use_result")?.clone(),
            }),
            _ => None,
        }
    }

    pub fn result_status(&self) -> Option<ClaudeResultStatus> {
        if self.kind == ClaudeProviderEventKind::DeferredResult {
            return Some(ClaudeResultStatus::Deferred);
        }
        if self.kind != ClaudeProviderEventKind::Result {
            return None;
        }
        Some(claude_result_status_from_json(&self.raw_json))
    }

    pub fn into_provider_event_drafts(
        mut self,
        context: ProviderEventContext,
    ) -> Vec<ProviderEventDraft> {
        let reasoning_blocks = std::mem::take(&mut self.reasoning_blocks);
        let reasoning_base = self.clone();
        let mut drafts = vec![self.into_provider_event_draft(context.clone())];
        drafts.extend(reasoning_blocks.into_iter().map(|block| {
            ClaudeProviderEventDraft {
                provider: reasoning_base.provider.clone(),
                kind: ClaudeProviderEventKind::Reasoning,
                provider_event_id: reasoning_base
                    .provider_event_id
                    .as_ref()
                    .map(|event_id| format!("{event_id}:reasoning:{}", block.content_block_index)),
                session_id: reasoning_base.session_id.clone(),
                parent_tool_use_id: reasoning_base.parent_tool_use_id.clone(),
                provider_message_id: reasoning_base.provider_message_id.clone(),
                provider_tool_use_id: None,
                tool_target: None,
                content_block_index: Some(block.content_block_index),
                tool_name: None,
                content_delta: Some(block.thinking),
                cost_usd: reasoning_base.cost_usd,
                duration_ms: reasoning_base.duration_ms,
                subtype: Some("thinking".to_owned()),
                usage: ClaudeUsageDraft::default(),
                reasoning_blocks: Vec::new(),
                background_agent: false,
                raw_json: reasoning_base.raw_json.clone(),
            }
            .into_provider_event_draft(context.clone())
        }));
        drafts
    }

    pub fn into_provider_event_draft(self, context: ProviderEventContext) -> ProviderEventDraft {
        let subagent_message = self
            .parent_tool_use_id
            .as_ref()
            .and_then(|_| claude_subagent_message(self.kind));
        let (kind, provider_subtype) = match subagent_message {
            Some((subtype, _)) => (
                ProviderEventKind::SubagentCollaboration,
                Some(subtype.to_owned()),
            ),
            None => claude_canonical_kind_and_subtype(
                self.kind,
                self.tool_name.as_deref(),
                self.subtype,
                self.background_agent,
            ),
        };
        let phase = claude_phase_for(self.kind, &self.raw_json);
        let provider_event_id = self.provider_event_id.clone();
        let provider_item_id = match self.kind {
            ClaudeProviderEventKind::ToolUse
            | ClaudeProviderEventKind::ToolInputDelta
            | ClaudeProviderEventKind::ToolResult
            | ClaudeProviderEventKind::DeferredResult => self.provider_tool_use_id.clone(),
            ClaudeProviderEventKind::Reasoning => {
                self.provider_message_id.as_ref().map(|message_id| {
                    format!(
                        "{message_id}:reasoning:{}",
                        self.content_block_index.unwrap_or_default()
                    )
                })
            }
            ClaudeProviderEventKind::AssistantMessage
            | ClaudeProviderEventKind::MessageStart
            | ClaudeProviderEventKind::MessageDelta
            | ClaudeProviderEventKind::MessageStop
            | ClaudeProviderEventKind::ContentBlockStart
            | ClaudeProviderEventKind::ContentBlockDelta
            | ClaudeProviderEventKind::ContentBlockStop
            | ClaudeProviderEventKind::UserMessage => self.provider_message_id.clone(),
            ClaudeProviderEventKind::BackgroundTask => {
                string_at(&self.raw_json, &["task_id"]).map(|task_id| format!("task:{task_id}"))
            }
            _ => None,
        };
        let body = if self.kind == ClaudeProviderEventKind::ImageCompanionNote {
            // The note only restates the image's dimensions; the chat shows the
            // read that produced it, so the text stays in the raw payload.
            String::new()
        } else if self.kind == ClaudeProviderEventKind::Hook {
            claude_hook_body(&self.raw_json).unwrap_or_default()
        } else if let Some(thinking_tokens) = claude_thinking_token_count(&self.raw_json) {
            // Claude does not send thinking text over stream-json — the deltas
            // arrive empty even at high effort — so the honest signal is how
            // much thinking happened, not a blank card.
            format!("Thought for ~{thinking_tokens} tokens")
        } else {
            self.content_delta
                .clone()
                .or_else(|| string_at(&self.raw_json, &["result"]))
                .unwrap_or_default()
        };
        let stream_delta = (phase == ProviderEventPhase::Delta)
            .then(|| self.content_delta.clone())
            .flatten();
        ProviderEventDraft {
            provider: self.provider,
            provider_event_id,
            provider_item_id,
            provider_thread_id: self.session_id,
            provider_turn_id: None,
            parent_provider_item_id: self.parent_tool_use_id,
            parent_provider_thread_id: None,
            workspace_id: context.workspace_id,
            chat_thread_id: context.chat_thread_id,
            process_id: context.process_id,
            phase,
            kind,
            provider_subtype,
            provider_sequence: self
                .content_block_index
                .and_then(|value| i64::try_from(value).ok()),
            occurred_at_ms: context.occurred_at_ms,
            normalized_payload: json!({
                "title": subagent_message.map(|(_, title)| title.to_owned()).unwrap_or_else(|| {
                    claude_event_title(
                        self.kind,
                        self.tool_name.as_deref(),
                        self.tool_target.as_deref(),
                        &self.raw_json,
                    )
                }),
                "body": body,
                "stream_delta": stream_delta,
                "tool_name": self.tool_name,
                "cost_usd": self.cost_usd,
                "duration_ms": self.duration_ms,
                "usage": self.usage,
            }),
            raw_json: self.raw_json,
            schema_version: context.schema_version,
            adapter_version: context.adapter_version,
        }
    }
}

#[derive(Debug, Default)]
pub struct ClaudeStreamParser {
    current_message_id: Option<String>,
    tool_use_by_block: BTreeMap<u64, ToolBlockState>,
    /// tool_use_id → tool name, kept for the life of the session. Results
    /// arrive in a later message than the call, and the per-message block map
    /// is cleared between them, so without this a tool result has no idea what
    /// tool produced it and renders as a nameless card.
    tool_names_by_use_id: HashMap<String, String>,
    /// tool_use_id → what the call was aimed at (path, command, pattern), so a
    /// card reads "Read cli.py" rather than just "Read".
    tool_targets_by_use_id: HashMap<String, String>,
    reasoning_blocks: HashSet<u64>,
    /// task_id → what claude said the task is, and whether it runs in the
    /// background. Only the start record carries the description, and a
    /// foreground task's records restate the tool card it belongs to.
    tasks: HashMap<String, ClaudeTaskState>,
    /// tool_use_id → the checklist a TodoWrite call set, shown in place of the
    /// tool's "Todos have been modified" reply.
    todo_lists_by_use_id: HashMap<String, String>,
}

#[derive(Debug, Clone, Default)]
struct ClaudeTaskState {
    description: Option<String>,
    backgrounded: bool,
    /// `task_type: local_agent`: the task is a subagent, not a shell command.
    agent: bool,
}

#[derive(Debug, Clone)]
struct ToolBlockState {
    id: Option<String>,
    name: Option<String>,
}

impl ClaudeStreamParser {
    pub fn parse_line(&mut self, line: &str) -> Result<Option<ClaudeProviderEventDraft>> {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            return Ok(None);
        }

        let raw_json: Value =
            serde_json::from_str(trimmed).context("parse claude stream-json line")?;
        Ok(Some(self.map_value(raw_json)))
    }

    fn map_value(&mut self, raw_json: Value) -> ClaudeProviderEventDraft {
        let top_type = string_at(&raw_json, &["type"]);
        self.observe_tasks(&raw_json);
        let kind = self.kind_for(&raw_json);
        let mut draft = ClaudeProviderEventDraft {
            provider: CLAUDE_PROVIDER_NAME.to_owned(),
            kind,
            provider_event_id: string_at(&raw_json, &["uuid"])
                .or_else(|| string_at(&raw_json, &["event", "uuid"]))
                .or_else(|| string_at(&raw_json, &["event", "id"])),
            session_id: string_at(&raw_json, &["session_id"]),
            parent_tool_use_id: string_at(&raw_json, &["parent_tool_use_id"]),
            provider_message_id: None,
            provider_tool_use_id: None,
            tool_target: None,
            content_block_index: number_at(&raw_json, &["event", "index"]),
            tool_name: None,
            content_delta: None,
            cost_usd: raw_json.get("total_cost_usd").and_then(Value::as_f64),
            duration_ms: number_at(&raw_json, &["duration_ms"]),
            subtype: string_at(&raw_json, &["subtype"])
                .or_else(|| string_at(&raw_json, &["event", "delta", "type"]))
                .or_else(|| string_at(&raw_json, &["event", "content_block", "type"]))
                .or(top_type),
            usage: usage_from(&raw_json),
            reasoning_blocks: if kind == ClaudeProviderEventKind::AssistantMessage {
                reasoning_blocks_from(&raw_json)
            } else {
                Vec::new()
            },
            background_agent: false,
            raw_json,
        };

        self.apply_identity_state(&mut draft);
        if draft.provider_event_id.is_none() {
            draft.provider_event_id = Some(claude_fallback_event_id(&draft.raw_json));
        }
        draft
    }

    fn observe_tasks(&mut self, value: &Value) {
        if string_at(value, &["type"]).as_deref() != Some("system") {
            return;
        }
        match string_at(value, &["subtype"]).as_deref() {
            Some("task_started") => {
                let Some(task_id) = string_at(value, &["task_id"]) else {
                    return;
                };
                let task = self.tasks.entry(task_id).or_default();
                task.description = string_at(value, &["description"]).or(task.description.take());
                task.backgrounded |= value
                    .get("is_backgrounded")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                task.agent |= claude_task_is_agent(value);
            }
            Some("task_updated") => {
                if value
                    .pointer("/patch/is_backgrounded")
                    .and_then(Value::as_bool)
                    == Some(true)
                {
                    if let Some(task_id) = string_at(value, &["task_id"]) {
                        self.tasks.entry(task_id).or_default().backgrounded = true;
                    }
                }
            }
            Some("background_tasks_changed") => {
                for task in value
                    .get("tasks")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                {
                    let Some(task_id) = string_at(task, &["task_id"]) else {
                        continue;
                    };
                    let state = self.tasks.entry(task_id).or_default();
                    state.backgrounded = true;
                    state.agent |= claude_task_is_agent(task);
                    if state.description.is_none() {
                        state.description = string_at(task, &["description"]);
                    }
                }
            }
            _ => {}
        }
    }

    /// True for a task record claude has put in the background. A foreground
    /// task (a long Bash call, a subagent the turn is waiting on) already has
    /// its tool card; a second card for it would say the same thing twice.
    fn is_background_task_record(&self, value: &Value) -> bool {
        string_at(value, &["type"]).as_deref() == Some("system")
            && matches!(
                string_at(value, &["subtype"]).as_deref(),
                Some("task_started" | "task_progress" | "task_notification" | "task_updated")
            )
            && string_at(value, &["task_id"])
                .and_then(|task_id| self.tasks.get(&task_id))
                .is_some_and(|task| task.backgrounded)
    }

    fn kind_for(&self, value: &Value) -> ClaudeProviderEventKind {
        if claude_system_hook_event(value) {
            return ClaudeProviderEventKind::Hook;
        }
        if self.is_background_task_record(value) {
            return ClaudeProviderEventKind::BackgroundTask;
        }
        let top_type = string_at(value, &["type"]);
        let subtype = string_at(value, &["subtype"]);
        if top_type.as_deref() == Some("system") && subtype.as_deref() == Some("init") {
            return ClaudeProviderEventKind::Initialization;
        }
        if top_type.as_deref() == Some("system") && subtype.as_deref() == Some("api_retry") {
            return ClaudeProviderEventKind::ApiRetry;
        }
        if matches!(
            (top_type.as_deref(), subtype.as_deref()),
            (Some("prompt_suggestion"), _) | (Some("system"), Some("prompt_suggestion"))
        ) {
            return ClaudeProviderEventKind::PromptSuggestion;
        }
        if matches!(
            top_type.as_deref(),
            Some("rate_limit_event" | "rate_limit" | "context_limit")
        ) {
            return ClaudeProviderEventKind::RateLimit;
        }
        if top_type.as_deref() == Some("user") && deferred_tool_result(value).is_some() {
            return ClaudeProviderEventKind::DeferredResult;
        }
        if top_type.as_deref() == Some("user") && message_has_block_type(value, "tool_result") {
            return ClaudeProviderEventKind::ToolResult;
        }
        if top_type.as_deref() == Some("user") && claude_skill_injection_name(value).is_some() {
            return ClaudeProviderEventKind::SkillInjection;
        }
        if top_type.as_deref() == Some("user") && claude_hook_feedback_event(value).is_some() {
            return ClaudeProviderEventKind::HookFeedback;
        }
        if top_type.as_deref() == Some("user") && claude_image_companion_note(value) {
            return ClaudeProviderEventKind::ImageCompanionNote;
        }
        if top_type.as_deref() == Some("assistant")
            && message_has_block_type(value, "thinking")
            && !message_has_block_type(value, "text")
        {
            return ClaudeProviderEventKind::Reasoning;
        }
        if string_at(value, &["type"]).as_deref() == Some("system")
            && string_at(value, &["subtype"]).as_deref() == Some("thinking_tokens")
        {
            return ClaudeProviderEventKind::Reasoning;
        }
        match string_at(value, &["type"]).as_deref() {
            Some("system") => ClaudeProviderEventKind::Session,
            Some("user") => ClaudeProviderEventKind::UserMessage,
            Some("assistant") => ClaudeProviderEventKind::AssistantMessage,
            Some("result") => ClaudeProviderEventKind::Result,
            Some("error") => ClaudeProviderEventKind::Error,
            Some("hook_event") | Some("hook") => ClaudeProviderEventKind::Hook,
            Some("permission_request") | Some("permission") | Some("user_input_request") => {
                ClaudeProviderEventKind::Permission
            }
            Some("stream_event") => match string_at(value, &["event", "type"]).as_deref() {
                Some("message_start") => ClaudeProviderEventKind::MessageStart,
                Some("message_delta") => ClaudeProviderEventKind::MessageDelta,
                Some("message_stop") => ClaudeProviderEventKind::MessageStop,
                Some("content_block_start") => {
                    match string_at(value, &["event", "content_block", "type"]).as_deref() {
                        Some("tool_use") => ClaudeProviderEventKind::ToolUse,
                        Some("thinking") => ClaudeProviderEventKind::Reasoning,
                        _ => ClaudeProviderEventKind::ContentBlockStart,
                    }
                }
                Some("content_block_delta") => {
                    match string_at(value, &["event", "delta", "type"]).as_deref() {
                        Some("input_json_delta") => ClaudeProviderEventKind::ToolInputDelta,
                        Some("thinking_delta") => ClaudeProviderEventKind::Reasoning,
                        _ => ClaudeProviderEventKind::ContentBlockDelta,
                    }
                }
                Some("content_block_stop") => {
                    let index = number_at(value, &["event", "index"]);
                    if index.is_some_and(|index| self.tool_use_by_block.contains_key(&index)) {
                        ClaudeProviderEventKind::ToolResult
                    } else if index.is_some_and(|index| self.reasoning_blocks.contains(&index)) {
                        ClaudeProviderEventKind::Reasoning
                    } else {
                        ClaudeProviderEventKind::ContentBlockStop
                    }
                }
                Some("error") => ClaudeProviderEventKind::Error,
                _ => ClaudeProviderEventKind::Unknown,
            },
            Some("tool_result") => ClaudeProviderEventKind::ToolResult,
            Some("subagent") | Some("task") => ClaudeProviderEventKind::Subagent,
            Some("usage") => ClaudeProviderEventKind::Usage,
            _ => ClaudeProviderEventKind::Unknown,
        }
    }

    fn apply_identity_state(&mut self, draft: &mut ClaudeProviderEventDraft) {
        match draft.kind {
            ClaudeProviderEventKind::Initialization => {
                self.current_message_id = None;
                self.tool_use_by_block.clear();
                self.reasoning_blocks.clear();
            }
            ClaudeProviderEventKind::MessageStart => {
                draft.provider_message_id = string_at(&draft.raw_json, &["event", "message", "id"]);
                self.current_message_id = draft.provider_message_id.clone();
                self.tool_use_by_block.clear();
                self.reasoning_blocks.clear();
            }
            ClaudeProviderEventKind::AssistantMessage
            | ClaudeProviderEventKind::UserMessage
            | ClaudeProviderEventKind::ToolResult
            | ClaudeProviderEventKind::DeferredResult => {
                draft.provider_message_id = string_at(&draft.raw_json, &["message", "id"]);
            }
            ClaudeProviderEventKind::MessageDelta
            | ClaudeProviderEventKind::MessageStop
            | ClaudeProviderEventKind::ContentBlockStart
            | ClaudeProviderEventKind::ContentBlockDelta
            | ClaudeProviderEventKind::ContentBlockStop
            | ClaudeProviderEventKind::Reasoning => {
                // A thinking-only assistant message is reasoning, and a
                // subagent's arrives whole — no `message_start`, so
                // `current_message_id` is still the main thread's message.
                // Keyed on that, the subagent's thinking merged into the main
                // agent's own reasoning card and dragged it inside the
                // subagent's card. The message's own id keeps them apart.
                draft.provider_message_id = string_at(&draft.raw_json, &["message", "id"])
                    .or_else(|| self.current_message_id.clone());
            }
            _ => {}
        }

        if let Some(index) = draft.content_block_index {
            if draft.kind == ClaudeProviderEventKind::ToolUse {
                let state = ToolBlockState {
                    id: string_at(&draft.raw_json, &["event", "content_block", "id"]),
                    name: string_at(&draft.raw_json, &["event", "content_block", "name"]),
                };
                draft.provider_tool_use_id = state.id.clone();
                draft.tool_name = state.name.clone();
                if let (Some(id), Some(name)) = (state.id.clone(), state.name.clone()) {
                    self.tool_names_by_use_id.insert(id, name);
                }
                self.tool_use_by_block.insert(index, state);
            } else if draft.kind == ClaudeProviderEventKind::Reasoning
                && string_at(&draft.raw_json, &["event", "type"]).as_deref()
                    == Some("content_block_start")
            {
                self.reasoning_blocks.insert(index);
            } else if let Some(state) = self.tool_use_by_block.get(&index) {
                draft.provider_tool_use_id = state.id.clone();
                draft.tool_name = state.name.clone();
            }
        }

        if matches!(
            draft.kind,
            ClaudeProviderEventKind::ToolResult | ClaudeProviderEventKind::DeferredResult
        ) {
            let message_tool_use_id = draft
                .raw_json
                .pointer("/message/content")
                .and_then(Value::as_array)
                .and_then(|content| {
                    content.iter().find_map(|block| {
                        (block.get("type").and_then(Value::as_str) == Some("tool_result"))
                            .then(|| {
                                block
                                    .get("tool_use_id")
                                    .and_then(Value::as_str)
                                    .map(ToOwned::to_owned)
                            })
                            .flatten()
                    })
                });
            if message_tool_use_id.is_some() {
                draft.provider_tool_use_id = message_tool_use_id;
            }
            // The tool_use_id is authoritative. A content-block index is only
            // meaningful inside the message it came from, so an index-derived
            // name here would be whatever tool happened to occupy that slot in
            // a different message — a Read labelled "Bash".
            if let Some(name) = draft
                .provider_tool_use_id
                .as_ref()
                .and_then(|id| self.tool_names_by_use_id.get(id))
            {
                draft.tool_name = Some(name.clone());
            }
        }

        // Non-streaming assistant messages carry their tool calls inline; learn
        // the names there too, or a session without partial messages never sees
        // a name at all.
        for (id, todos) in assistant_todo_lists(&draft.raw_json) {
            self.todo_lists_by_use_id.insert(id, todos);
        }
        for (id, name, target) in assistant_tool_calls(&draft.raw_json) {
            self.tool_names_by_use_id.insert(id.clone(), name);
            if let Some(target) = target {
                self.tool_targets_by_use_id.insert(id, target);
            }
        }
        if let Some(target) = draft
            .provider_tool_use_id
            .as_ref()
            .and_then(|id| self.tool_targets_by_use_id.get(id))
        {
            draft.tool_target = Some(target.clone());
        }

        draft.content_delta = match draft.kind {
            ClaudeProviderEventKind::ToolInputDelta => {
                string_at(&draft.raw_json, &["event", "delta", "partial_json"])
            }
            ClaudeProviderEventKind::ContentBlockDelta => {
                string_at(&draft.raw_json, &["event", "delta", "text"])
            }
            ClaudeProviderEventKind::Reasoning => {
                string_at(&draft.raw_json, &["event", "delta", "thinking"])
                    .or_else(|| message_content_text(&draft.raw_json, "thinking", "thinking"))
            }
            ClaudeProviderEventKind::AssistantMessage => {
                message_content_text(&draft.raw_json, "text", "text")
            }
            ClaudeProviderEventKind::UserMessage => {
                message_content_text(&draft.raw_json, "text", "text")
            }
            ClaudeProviderEventKind::HookFeedback => claude_hook_feedback_body(&draft.raw_json),
            ClaudeProviderEventKind::ToolResult | ClaudeProviderEventKind::DeferredResult => draft
                .provider_tool_use_id
                .as_ref()
                .filter(|_| string_at(&draft.raw_json, &["type"]).as_deref() == Some("user"))
                .and_then(|id| self.todo_lists_by_use_id.get(id).cloned())
                .or_else(|| tool_result_text(&draft.raw_json))
                // Only an `Agent` call's result is a launch receipt; a Read of
                // a saved receipt, or any other tool's output, is shown as is.
                .map(|text| match draft.tool_name.as_deref() {
                    Some("Agent") => claude_async_agent_launch_body(&text).unwrap_or(text),
                    _ => text,
                }),
            ClaudeProviderEventKind::BackgroundTask => claude_task_body(&draft.raw_json),
            ClaudeProviderEventKind::Result => string_at(&draft.raw_json, &["result"]),
            _ => None,
        };

        if draft.kind == ClaudeProviderEventKind::BackgroundTask {
            let task = string_at(&draft.raw_json, &["task_id"]).and_then(|id| self.tasks.get(&id));
            draft.tool_target = task.and_then(|task| task.description.clone());
            draft.background_agent = task.is_some_and(|task| task.agent);
        }

        if string_at(&draft.raw_json, &["event", "type"]).as_deref() == Some("content_block_stop") {
            if let Some(index) = draft.content_block_index {
                self.tool_use_by_block.remove(&index);
                self.reasoning_blocks.remove(&index);
            }
        }
    }
}

pub fn parse_claude_stream_json_lines(input: &str) -> Result<Vec<ClaudeProviderEventDraft>> {
    let mut parser = ClaudeStreamParser::default();
    let mut events = Vec::new();
    for line in input.lines().flat_map(split_parallel_tool_results) {
        if let Some(event) = parser.parse_line(&line)? {
            events.push(event);
        }
    }
    Ok(events)
}

/// One record per tool result.
///
/// The message format lets one user record answer several parallel tool calls
/// at once. Everything downstream (the tool name, the target, the card a result
/// lands on) keys a record by a single `tool_use_id`, so such a record would
/// hang every result on the first call and show one tool's output under
/// another. Split it into one record per result; each keeps the rest of the
/// record, and its uuid gains the tool id so the copies stay distinct events.
/// Claude Code emits a record per result today; this keeps that assumption
/// from being load-bearing.
fn split_parallel_tool_results(line: &str) -> Vec<std::borrow::Cow<'_, str>> {
    use std::borrow::Cow;
    let single = || vec![Cow::Borrowed(line)];
    if !line.contains("tool_result") {
        return single();
    }
    let Ok(value) = serde_json::from_str::<Value>(line.trim()) else {
        return single();
    };
    let Some(blocks) = value.pointer("/message/content").and_then(Value::as_array) else {
        return single();
    };
    let is_result =
        |block: &Value| block.get("type").and_then(Value::as_str) == Some("tool_result");
    if blocks.iter().filter(|block| is_result(block)).count() < 2 {
        return single();
    }
    blocks
        .iter()
        .filter(|block| is_result(block))
        .map(|block| {
            let mut record = value.clone();
            record["message"]["content"] = Value::Array(vec![block.clone()]);
            if let (Some(uuid), Some(tool_use_id)) = (
                value.get("uuid").and_then(Value::as_str),
                block.get("tool_use_id").and_then(Value::as_str),
            ) {
                record["uuid"] = Value::String(format!("{uuid}:{tool_use_id}"));
            }
            Cow::Owned(record.to_string())
        })
        .collect()
}

fn usage_from(value: &Value) -> ClaudeUsageDraft {
    let usage = value
        .get("usage")
        .or_else(|| value.pointer("/message/usage"))
        .or_else(|| value.pointer("/event/message/usage"))
        .or_else(|| value.pointer("/event/usage"));

    let Some(usage) = usage else {
        return ClaudeUsageDraft::default();
    };

    ClaudeUsageDraft {
        input_tokens: number_at(usage, &["input_tokens"]),
        output_tokens: number_at(usage, &["output_tokens"]),
        thinking_tokens: number_at(usage, &["output_tokens_details", "thinking_tokens"])
            .or_else(|| number_at(usage, &["thinking_tokens"])),
        cache_creation_input_tokens: number_at(usage, &["cache_creation_input_tokens"]),
        cache_read_input_tokens: number_at(usage, &["cache_read_input_tokens"]),
    }
}

fn string_at(value: &Value, path: &[&str]) -> Option<String> {
    path.iter()
        .try_fold(value, |current, key| current.get(*key))
        .and_then(Value::as_str)
        .map(ToOwned::to_owned)
}

fn number_at(value: &Value, path: &[&str]) -> Option<u64> {
    path.iter()
        .try_fold(value, |current, key| current.get(*key))
        .and_then(|value| {
            value.as_u64().or_else(|| {
                value.as_f64().and_then(|number| {
                    (number.is_finite() && number >= 0.0 && number <= u64::MAX as f64)
                        .then_some(number as u64)
                })
            })
        })
}

fn claude_fallback_event_id(value: &Value) -> String {
    let hash = value
        .to_string()
        .bytes()
        .fold(0xcbf29ce484222325_u64, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x100000001b3)
        });
    let native_type = string_at(value, &["type"]).unwrap_or_else(|| "unknown".to_owned());
    let subtype = string_at(value, &["subtype"]);
    match subtype {
        Some(subtype) => format!("{native_type}:{subtype}:{hash:016x}"),
        None => format!("{native_type}:{hash:016x}"),
    }
}

fn string_array_at(value: &Value, path: &[&str]) -> Vec<String> {
    path.iter()
        .try_fold(value, |current, key| current.get(*key))
        .and_then(Value::as_array)
        .map(|values| {
            values
                .iter()
                .filter_map(Value::as_str)
                .map(ToOwned::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

fn message_content_text(value: &Value, block_type: &str, field: &str) -> Option<String> {
    let text = value
        .pointer("/message/content")?
        .as_array()?
        .iter()
        .filter(|block| block.get("type").and_then(Value::as_str) == Some(block_type))
        .filter_map(|block| block.get(field).and_then(Value::as_str))
        .collect::<String>();
    (!text.is_empty()).then_some(text)
}

/// The receipt claude hands back when an `Agent` call was backgrounded. It is
/// addressed to the model, not to a reader: it says never to quote it, carries
/// the internal `agentId` resume handle and the task's output path, and says
/// nothing about the work. The card's own nested rows and the task card carry
/// that, so the row says only that the agent is working.
fn claude_async_agent_launch_body(text: &str) -> Option<String> {
    text.trim_start()
        .starts_with("Async agent launched successfully")
        .then(|| BACKGROUND_AGENT_LAUNCH_BODY.to_owned())
}

/// The text of every tool result in a user record. `content` is a plain
/// string for most built-in tools but an array of blocks for MCP tools, Agent
/// reports, and tool searches; reading only strings left those cards showing
/// the call's input instead of what came back.
fn tool_result_text(value: &Value) -> Option<String> {
    let text = value
        .pointer("/message/content")?
        .as_array()?
        .iter()
        .filter(|block| block.get("type").and_then(Value::as_str) == Some("tool_result"))
        .filter_map(|block| tool_result_content_text(block.get("content")?))
        .collect::<Vec<_>>()
        .join("\n");
    (!text.is_empty()).then_some(text)
}

fn tool_result_content_text(content: &Value) -> Option<String> {
    match content {
        Value::String(text) => Some(text.clone()),
        Value::Array(blocks) => {
            let text = blocks
                .iter()
                .filter_map(|block| match block.get("type").and_then(Value::as_str) {
                    Some("text") => string_at(block, &["text"]),
                    Some("tool_reference") => {
                        string_at(block, &["tool_name"]).map(|name| format!("Loaded {name}"))
                    }
                    // An image result has no text; the card's own title names
                    // what was read.
                    _ => None,
                })
                .collect::<Vec<_>>()
                .join("\n");
            (!text.is_empty()).then_some(text)
        }
        _ => None,
    }
}

/// What a background task record says: live progress while it runs, the
/// summary and where its output went once it ends.
fn claude_task_body(value: &Value) -> Option<String> {
    let mut lines = Vec::new();
    match string_at(value, &["subtype"]).as_deref() {
        Some("task_progress") => {
            let mut line = string_at(value, &["description"]).unwrap_or_default();
            if let Some(uses) = number_at(value, &["usage", "tool_uses"]) {
                let plural = if uses == 1 { "" } else { "s" };
                line = if line.is_empty() {
                    format!("{uses} tool use{plural}")
                } else {
                    format!("{line} ({uses} tool use{plural})")
                };
            }
            lines.push(line);
        }
        Some("task_notification") => {
            lines.push(string_at(value, &["summary"]).unwrap_or_default());
            if let Some(output) = string_at(value, &["output_file"]) {
                if !output.trim().is_empty() {
                    lines.push(format!("Output: {output}"));
                }
            }
        }
        _ => {}
    }
    let body = lines
        .into_iter()
        .filter(|line| !line.trim().is_empty())
        .collect::<Vec<_>>()
        .join("\n");
    (!body.is_empty()).then_some(body)
}

fn claude_task_phase(value: &Value) -> ProviderEventPhase {
    let status = match string_at(value, &["subtype"]).as_deref() {
        Some("task_started") => return ProviderEventPhase::Started,
        Some("task_progress") => return ProviderEventPhase::Progress,
        Some("task_notification") => string_at(value, &["status"]),
        Some("task_updated") => string_at(value, &["patch", "status"]),
        _ => None,
    };
    match status.as_deref() {
        Some("completed") => ProviderEventPhase::Completed,
        Some("failed") => ProviderEventPhase::Failed,
        Some("stopped" | "killed") => ProviderEventPhase::Interrupted,
        _ => ProviderEventPhase::Progress,
    }
}

/// `(tool_use_id, checklist)` for every TodoWrite call in an assistant
/// message. The list is the point of the call; the tool's reply only says it
/// was saved.
fn assistant_todo_lists(raw_json: &Value) -> Vec<(String, String)> {
    raw_json
        .pointer("/message/content")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|block| {
            block.get("type").and_then(Value::as_str) == Some("tool_use")
                && block.get("name").and_then(Value::as_str) == Some("TodoWrite")
        })
        .filter_map(|block| {
            let todos = block.pointer("/input/todos")?.as_array()?;
            let list = todos
                .iter()
                .filter_map(|todo| {
                    let content = string_at(todo, &["content"])?;
                    let mark = match string_at(todo, &["status"]).as_deref() {
                        Some("completed") => "[x]",
                        Some("in_progress") => "[~]",
                        _ => "[ ]",
                    };
                    Some(format!("{mark} {content}"))
                })
                .collect::<Vec<_>>()
                .join("\n");
            Some((block.get("id")?.as_str()?.to_owned(), list))
        })
        .collect()
}

fn tool_result_is_error(value: &Value) -> bool {
    value
        .pointer("/message/content")
        .and_then(Value::as_array)
        .is_some_and(|content| {
            content.iter().any(|block| {
                block.get("type").and_then(Value::as_str) == Some("tool_result")
                    && block.get("is_error").and_then(Value::as_bool) == Some(true)
            })
        })
}

fn reasoning_blocks_from(value: &Value) -> Vec<ClaudeReasoningBlockDraft> {
    value
        .pointer("/message/content")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .enumerate()
        .filter_map(|(index, block)| {
            (block.get("type").and_then(Value::as_str) == Some("thinking"))
                .then(|| {
                    block
                        .get("thinking")
                        .and_then(Value::as_str)
                        .filter(|thinking| !thinking.is_empty())
                        .map(|thinking| ClaudeReasoningBlockDraft {
                            content_block_index: index as u64,
                            thinking: thinking.to_owned(),
                        })
                })
                .flatten()
        })
        .collect()
}

fn message_has_block_type(value: &Value, block_type: &str) -> bool {
    value
        .pointer("/message/content")
        .and_then(Value::as_array)
        .is_some_and(|content| {
            content
                .iter()
                .any(|block| block.get("type").and_then(Value::as_str) == Some(block_type))
        })
}

fn deferred_tool_result(value: &Value) -> Option<&Value> {
    value
        .get("tool_use_result")
        .filter(|result| result.get("type").and_then(Value::as_str) == Some("tool_deferred"))
}

/// How soon after a refusal its own `result` arrives, generously.
const REFUSAL_RESULT_WINDOW: Duration = Duration::from_secs(10);

/// A refusal waiting for the `result` that goes with it.
#[derive(Debug, Clone)]
struct PendingRefusal {
    stop: TurnStop,
    at: Instant,
}

impl PendingRefusal {
    /// The reason a failed turn gives, with this refusal before it.
    ///
    /// Only "too many requests" without a reason of its own can be the refusal
    /// speaking, and only right after it or before the limit resets. Later, a
    /// `result` may belong to another turn, whose start we did not see; until
    /// the reset it would be the same limit all the same.
    fn explain(self, failed: TurnStop, is_429: bool, now: Instant) -> TurnStop {
        let fresh = now.duration_since(self.at) < REFUSAL_RESULT_WINDOW;
        let lasts = self
            .stop
            .resets_at
            .is_some_and(|at| crate::turn_stop::epoch_now() < at);
        if is_429 && (fresh || lasts) && failed.cause == TurnStopCause::Unclear {
            self.stop.confirmed_by(failed)
        } else {
            failed
        }
    }
}

/// Put the reason in front of the completion it explains, which is among the
/// effects from `from` on when this message completed a turn.
fn insert_turn_stop(effects: &mut Vec<HarnessEffect>, from: usize, stop: TurnStop) {
    let at = effects[from..]
        .iter()
        .position(|effect| matches!(effect, HarnessEffect::TurnCompleted { .. }))
        .map_or(effects.len(), |offset| from + offset);
    effects.insert(at, HarnessEffect::TurnStopped(stop));
}

fn rate_limit_message(value: &Value) -> String {
    let status = string_at(value, &["rate_limit_info", "status"])
        .unwrap_or_else(|| "rate limited".to_owned());
    let limit_type = string_at(value, &["rate_limit_info", "rateLimitType"]);
    match limit_type {
        Some(limit_type) => format!("Claude {limit_type} limit: {status}"),
        None => format!("Claude rate limit: {status}"),
    }
}

fn rate_limit_retry_after_ms(value: &Value) -> Option<u64> {
    number_at(value, &["rate_limit_info", "retry_after_ms"])
        .or_else(|| number_at(value, &["retry_after_ms"]))
}

/// `allowed` is the quiet case: the request went through with room to spare,
/// and there is nothing for the chat to show.
fn rate_limit_is_silent(value: &Value) -> bool {
    string_at(value, &["rate_limit_info", "status"])
        .is_some_and(|status| status.eq_ignore_ascii_case("allowed"))
}

/// Only a status that actually refused the request ends the turn.
///
/// `allowed_warning` means the request was served while the account sits near
/// a limit: Claude keeps streaming the same turn straight through it, so
/// treating it as a rejection failed turns that were still running. A
/// `rate_limit_event` with no status at all stays terminal, since we cannot
/// tell that the request was served.
fn rate_limit_rejects_request(value: &Value) -> bool {
    !string_at(value, &["rate_limit_info", "status"])
        .is_some_and(|status| status.to_ascii_lowercase().starts_with("allowed"))
}

fn claude_result_defers_a_tool(value: &Value) -> bool {
    value
        .get("deferred_tool_use")
        .is_some_and(|tool| !tool.is_null())
        || ["stop_reason", "terminal_reason"]
            .iter()
            .any(|key| string_at(value, &[key]).is_some_and(|reason| reason == "tool_deferred"))
}

fn claude_result_status_from_json(value: &Value) -> ClaudeResultStatus {
    let subtype = value
        .get("subtype")
        .and_then(Value::as_str)
        .unwrap_or_default();
    if matches!(subtype, "interrupted" | "cancelled" | "canceled") {
        ClaudeResultStatus::Interrupted
    } else if matches!(subtype, "declined" | "denied" | "rejected") {
        ClaudeResultStatus::Declined
    } else if matches!(subtype, "deferred" | "tool_deferred") || claude_result_defers_a_tool(value)
    {
        // A turn that ends on a deferred tool carries `subtype: "success"` and
        // `is_error: false`; only `stop_reason`/`terminal_reason` (or the
        // `deferred_tool_use` payload) says the turn is paused, not finished.
        ClaudeResultStatus::Deferred
    } else if value
        .get("is_error")
        .and_then(Value::as_bool)
        .unwrap_or(false)
        || matches!(subtype, "error" | "failed" | "error_during_execution")
    {
        ClaudeResultStatus::Failed
    } else {
        ClaudeResultStatus::Success
    }
}

fn claude_terminal_failure_message(event: &ClaudeProviderEventDraft) -> Option<String> {
    if event.kind != ClaudeProviderEventKind::Result {
        return None;
    }
    if event.result_status()? != ClaudeResultStatus::Failed {
        return None;
    }
    let message = string_at(&event.raw_json, &["result"])
        .or_else(|| string_at(&event.raw_json, &["error"]))
        .unwrap_or_else(|| "Claude Code returned a failed result.".to_owned());
    if claude_auth_failure(&event.raw_json) {
        return Some(format!(
            "Claude is not logged in. Run `claude auth login`, then try again. {message}"
        ));
    }
    Some(message)
}

fn claude_auth_failure(value: &Value) -> bool {
    number_at(value, &["api_error_status"]) == Some(401)
        || number_at(value, &["error_status"]) == Some(401)
        || string_at(value, &["error"]).is_some_and(|error| {
            let error = error.to_ascii_lowercase();
            error.contains("authentication")
                || error.contains("unauthorized")
                || error.contains("auth")
        })
}

fn claude_system_hook_event(value: &Value) -> bool {
    string_at(value, &["subtype"]).is_some_and(|subtype| subtype.starts_with("hook_"))
        || string_at(value, &["hook_event"]).is_some()
        || string_at(value, &["hook_name"]).is_some()
        || string_at(value, &["hook_event_name"]).is_some()
}

/// The two openings claude uses for a skill it injected, verbatim: the first
/// carries the whole `SKILL.md`, the second is the note it sends instead when
/// the same skill is invoked twice in a thread.
const CLAUDE_SKILL_BODY_PREFIX: &str = "Base directory for this skill:";
const CLAUDE_SKILL_RELOAD_PREFIX: &str = "Skill /";

/// The skill claude injected on its own behalf, if this record is one.
///
/// Claude delivers a skill body as a `type: "user"` record — flagged
/// `isSynthetic` over stream-json, `isMeta` in the transcript on disk — so read
/// literally it claims the human pasted the whole skill into the chat.
fn claude_skill_injection_name(value: &Value) -> Option<String> {
    let synthetic = ["isSynthetic", "isMeta"]
        .into_iter()
        .any(|key| value.get(key).and_then(Value::as_bool).unwrap_or(false));
    if !synthetic || message_has_block_type(value, "tool_result") {
        return None;
    }
    let text = message_content_text(value, "text", "text")?;
    let first_line = text.trim_start().lines().next()?.trim();

    if let Some(path) = first_line.strip_prefix(CLAUDE_SKILL_BODY_PREFIX) {
        // "Base directory for this skill: <…>/skills/systematic-debugging"
        let name = path.trim().rsplit('/').find(|part| !part.is_empty())?;
        return Some(name.to_owned());
    }
    // "Skill /caveman:caveman-help is already loaded above; instructions unchanged."
    let rest = first_line.strip_prefix(CLAUDE_SKILL_RELOAD_PREFIX)?;
    let name = rest.split_whitespace().next()?;
    (!name.is_empty()).then(|| name.to_owned())
}

/// How claude heads feedback a hook sent back into the conversation, verbatim:
/// "Stop hook feedback:", "PreToolUse:Bash hook feedback:".
const CLAUDE_HOOK_FEEDBACK_SUFFIX: &str = "hook feedback:";

/// The hook event whose feedback this record carries, if it is one.
///
/// A hook that blocks or comments arrives as a `type: "user"` record — flagged
/// `isSynthetic` over stream-json, `isMeta` in the transcript on disk — so read
/// literally it claims the human typed the hook's own words. The chat then
/// shows a user bubble nobody sent, which is exactly the misreading the skill
/// and image-note cases below already correct.
fn claude_hook_feedback_event(value: &Value) -> Option<String> {
    let synthetic = ["isSynthetic", "isMeta"]
        .into_iter()
        .any(|key| value.get(key).and_then(Value::as_bool).unwrap_or(false));
    if !synthetic || message_has_block_type(value, "tool_result") {
        return None;
    }
    let text = claude_message_plain_text(value)?;
    let first_line = text.trim_start().lines().next()?.trim();
    let event = first_line.strip_suffix(CLAUDE_HOOK_FEEDBACK_SUFFIX)?.trim();
    // "Stop", "PreToolUse:Bash" — one token. Anything wordier is prose that
    // happens to end in the same phrase, not claude's own header.
    (!event.is_empty() && !event.contains(char::is_whitespace)).then(|| event.to_owned())
}

/// What the hook actually said, with claude's header line dropped — the card
/// title already carries the event name.
fn claude_hook_feedback_body(value: &Value) -> Option<String> {
    let text = claude_message_plain_text(value)?;
    let rest = text.trim_start().split_once('\n').map(|(_, rest)| rest);
    Some(rest.unwrap_or_default().trim().to_owned())
}

/// The note claude appends to its own turn after an image tool result, verbatim.
const CLAUDE_IMAGE_NOTE_PREFIX: &str = "[Image:";

/// True if this record is claude's own companion note for an image it just read.
///
/// Claude sends the note as a `type: "user"` record — `isMeta` plus
/// `turnCompanion` in the transcript on disk, `isSynthetic` over stream-json —
/// whose whole content is the string "[Image: original 2560x1800, displayed at
/// …]". Read literally it claims the human typed that line; the image itself is
/// already accounted for by the tool result that precedes it.
fn claude_image_companion_note(value: &Value) -> bool {
    let synthetic = ["isSynthetic", "isMeta", "turnCompanion"]
        .into_iter()
        .any(|key| value.get(key).and_then(Value::as_bool).unwrap_or(false));
    if !synthetic || message_has_block_type(value, "tool_result") {
        return false;
    }
    claude_message_plain_text(value)
        .is_some_and(|text| text.trim_start().starts_with(CLAUDE_IMAGE_NOTE_PREFIX))
}

/// `message.content` when claude wrote it as a bare string rather than blocks.
fn claude_message_plain_text(value: &Value) -> Option<String> {
    value
        .pointer("/message/content")
        .and_then(Value::as_str)
        .map(ToOwned::to_owned)
        .or_else(|| message_content_text(value, "text", "text"))
}

/// `(subtype, title)` for a message a subagent sent or received. Claude streams
/// a subagent's conversation inline, tagged with the Agent call that spawned
/// it; read as ordinary messages, its prompt became a user bubble and its
/// report an answer from the main agent.
fn claude_subagent_message(kind: ClaudeProviderEventKind) -> Option<(&'static str, &'static str)> {
    match kind {
        ClaudeProviderEventKind::UserMessage => Some(("subagent_prompt", "Asked subagent")),
        ClaudeProviderEventKind::AssistantMessage => Some(("nested_transcript", "Subagent")),
        _ => None,
    }
}

fn claude_task_is_agent(value: &Value) -> bool {
    string_at(value, &["task_type"]).as_deref() == Some("local_agent")
}

fn claude_canonical_kind_and_subtype(
    kind: ClaudeProviderEventKind,
    tool_name: Option<&str>,
    subtype: Option<String>,
    background_agent: bool,
) -> (ProviderEventKind, Option<String>) {
    if kind == ClaudeProviderEventKind::SkillInjection {
        return (ProviderEventKind::SkillPluginHook, Some("skill".to_owned()));
    }
    if kind == ClaudeProviderEventKind::HookFeedback {
        return (
            ProviderEventKind::SkillPluginHook,
            Some("hook_feedback".to_owned()),
        );
    }
    if kind == ClaudeProviderEventKind::ImageCompanionNote {
        return (
            ProviderEventKind::WebBrowserMedia,
            Some("image_note".to_owned()),
        );
    }
    if kind == ClaudeProviderEventKind::BackgroundTask {
        let subtype = if background_agent {
            BACKGROUND_AGENT_TASK_SUBTYPE
        } else {
            "background_task"
        };
        return (ProviderEventKind::GoalTask, Some(subtype.to_owned()));
    }
    if matches!(
        kind,
        ClaudeProviderEventKind::ToolUse
            | ClaudeProviderEventKind::ToolInputDelta
            | ClaudeProviderEventKind::ToolResult
            | ClaudeProviderEventKind::DeferredResult
    ) {
        if let Some((provider_kind, provider_subtype)) =
            claude_local_tool_action_kind_and_subtype(tool_name)
        {
            return (provider_kind, Some(provider_subtype.to_owned()));
        }
    }

    (
        claude_kind_to_provider_kind(kind),
        subtype.or_else(|| Some(format!("{kind:?}").to_ascii_lowercase())),
    )
}

fn claude_local_tool_action_kind_and_subtype(
    tool_name: Option<&str>,
) -> Option<(ProviderEventKind, &'static str)> {
    let normalized = tool_name?.trim().to_ascii_lowercase();
    match normalized.as_str() {
        "bash" | "shell" | "exec" | "exec_command" => {
            Some((ProviderEventKind::CommandProcess, "command"))
        }
        "read" | "ls" | "glob" | "grep" => Some((ProviderEventKind::FileSystem, "read")),
        "edit" | "multiedit" | "notebookedit" | "apply_patch" | "patch" => {
            Some((ProviderEventKind::FileSystem, "edit"))
        }
        "write" | "create" => Some((ProviderEventKind::FileSystem, "write")),
        _ => None,
    }
}

fn claude_kind_to_provider_kind(kind: ClaudeProviderEventKind) -> ProviderEventKind {
    match kind {
        ClaudeProviderEventKind::Initialization | ClaudeProviderEventKind::Session => {
            ProviderEventKind::ThreadSession
        }
        ClaudeProviderEventKind::UserMessage => ProviderEventKind::UserInput,
        ClaudeProviderEventKind::AssistantMessage
        | ClaudeProviderEventKind::MessageStart
        | ClaudeProviderEventKind::MessageDelta
        | ClaudeProviderEventKind::MessageStop
        | ClaudeProviderEventKind::ContentBlockStart
        | ClaudeProviderEventKind::ContentBlockDelta
        | ClaudeProviderEventKind::ContentBlockStop => ProviderEventKind::AssistantOutput,
        ClaudeProviderEventKind::ToolUse
        | ClaudeProviderEventKind::ToolInputDelta
        | ClaudeProviderEventKind::ToolResult => ProviderEventKind::Tool,
        ClaudeProviderEventKind::Permission => ProviderEventKind::ApprovalPermission,
        ClaudeProviderEventKind::Hook
        | ClaudeProviderEventKind::SkillInjection
        | ClaudeProviderEventKind::HookFeedback => ProviderEventKind::SkillPluginHook,
        ClaudeProviderEventKind::ImageCompanionNote => ProviderEventKind::WebBrowserMedia,
        ClaudeProviderEventKind::Subagent => ProviderEventKind::SubagentCollaboration,
        ClaudeProviderEventKind::BackgroundTask => ProviderEventKind::GoalTask,
        ClaudeProviderEventKind::Usage
        | ClaudeProviderEventKind::ApiRetry
        | ClaudeProviderEventKind::RateLimit
        | ClaudeProviderEventKind::Error => ProviderEventKind::LimitFailure,
        ClaudeProviderEventKind::PromptSuggestion => ProviderEventKind::GoalTask,
        ClaudeProviderEventKind::Reasoning => ProviderEventKind::PlanningReasoning,
        ClaudeProviderEventKind::DeferredResult => ProviderEventKind::Tool,
        ClaudeProviderEventKind::Result => ProviderEventKind::Turn,
        ClaudeProviderEventKind::Unknown => ProviderEventKind::Unknown,
    }
}

fn claude_phase_for(kind: ClaudeProviderEventKind, raw_json: &Value) -> ProviderEventPhase {
    match kind {
        ClaudeProviderEventKind::MessageStart
        | ClaudeProviderEventKind::ContentBlockStart
        | ClaudeProviderEventKind::ToolUse
        | ClaudeProviderEventKind::Initialization
        | ClaudeProviderEventKind::Session
        | ClaudeProviderEventKind::UserMessage => ProviderEventPhase::Started,
        ClaudeProviderEventKind::MessageDelta
        | ClaudeProviderEventKind::ContentBlockDelta
        | ClaudeProviderEventKind::ToolInputDelta => ProviderEventPhase::Delta,
        ClaudeProviderEventKind::Reasoning
            if string_at(raw_json, &["event", "type"]).as_deref()
                == Some("content_block_delta") =>
        {
            ProviderEventPhase::Delta
        }
        ClaudeProviderEventKind::Reasoning
            if string_at(raw_json, &["event", "type"]).as_deref() == Some("content_block_stop") =>
        {
            ProviderEventPhase::Completed
        }
        ClaudeProviderEventKind::Reasoning
            if string_at(raw_json, &["type"]).as_deref() == Some("assistant") =>
        {
            ProviderEventPhase::Completed
        }
        ClaudeProviderEventKind::Reasoning
            if string_at(raw_json, &["subtype"]).as_deref() == Some("thinking_tokens") =>
        {
            ProviderEventPhase::Completed
        }
        ClaudeProviderEventKind::Reasoning => ProviderEventPhase::Started,
        ClaudeProviderEventKind::Permission
        | ClaudeProviderEventKind::Hook
        | ClaudeProviderEventKind::Subagent
        | ClaudeProviderEventKind::Usage
        | ClaudeProviderEventKind::ApiRetry
        | ClaudeProviderEventKind::PromptSuggestion => ProviderEventPhase::Progress,
        ClaudeProviderEventKind::RateLimit
            if string_at(raw_json, &["rate_limit_info", "status"])
                .is_some_and(|status| status.contains("allowed")) =>
        {
            ProviderEventPhase::Progress
        }
        ClaudeProviderEventKind::RateLimit => ProviderEventPhase::Failed,
        // The end of a streamed tool_use block is the end of the call's
        // arguments, not of the tool: it has not run yet. Completing the card
        // here meant a long command never read as running.
        ClaudeProviderEventKind::ToolResult
            if string_at(raw_json, &["event", "type"]).as_deref() == Some("content_block_stop") =>
        {
            ProviderEventPhase::Progress
        }
        ClaudeProviderEventKind::ToolResult if tool_result_is_error(raw_json) => {
            ProviderEventPhase::Failed
        }
        ClaudeProviderEventKind::MessageStop
        | ClaudeProviderEventKind::ContentBlockStop
        | ClaudeProviderEventKind::ToolResult
        | ClaudeProviderEventKind::SkillInjection
        | ClaudeProviderEventKind::HookFeedback
        | ClaudeProviderEventKind::ImageCompanionNote
        | ClaudeProviderEventKind::AssistantMessage => ProviderEventPhase::Completed,
        ClaudeProviderEventKind::DeferredResult => ProviderEventPhase::Declined,
        ClaudeProviderEventKind::Result => match claude_result_status_from_json(raw_json) {
            ClaudeResultStatus::Success => ProviderEventPhase::Completed,
            ClaudeResultStatus::Failed => ProviderEventPhase::Failed,
            ClaudeResultStatus::Interrupted => ProviderEventPhase::Interrupted,
            ClaudeResultStatus::Declined | ClaudeResultStatus::Deferred => {
                ProviderEventPhase::Declined
            }
        },
        ClaudeProviderEventKind::BackgroundTask => claude_task_phase(raw_json),
        ClaudeProviderEventKind::Error => ProviderEventPhase::Failed,
        ClaudeProviderEventKind::Unknown => ProviderEventPhase::Unknown,
    }
}

fn claude_title_for(
    kind: ClaudeProviderEventKind,
    tool_name: Option<&str>,
    tool_target: Option<&str>,
) -> String {
    match kind {
        ClaudeProviderEventKind::ToolUse
        | ClaudeProviderEventKind::ToolInputDelta
        | ClaudeProviderEventKind::ToolResult => {
            let name = tool_name.unwrap_or("Tool");
            match tool_target {
                // "Read cli.py" reads as a sentence; "Read Read" does not.
                Some(target) if !target.is_empty() => format!("{name} {}", first_line(target)),
                _ => name.to_owned(),
            }
        }
        ClaudeProviderEventKind::UserMessage => "User input".to_owned(),
        ClaudeProviderEventKind::AssistantMessage
        | ClaudeProviderEventKind::MessageStart
        | ClaudeProviderEventKind::MessageDelta
        | ClaudeProviderEventKind::MessageStop
        | ClaudeProviderEventKind::ContentBlockStart
        | ClaudeProviderEventKind::ContentBlockDelta
        | ClaudeProviderEventKind::ContentBlockStop => "Assistant output".to_owned(),
        ClaudeProviderEventKind::Permission => "Permission request".to_owned(),
        ClaudeProviderEventKind::Hook => "Hook".to_owned(),
        ClaudeProviderEventKind::HookFeedback => "Hook feedback".to_owned(),
        ClaudeProviderEventKind::SkillInjection => "Skill".to_owned(),
        ClaudeProviderEventKind::ImageCompanionNote => "Image".to_owned(),
        ClaudeProviderEventKind::Subagent => "Subagent".to_owned(),
        ClaudeProviderEventKind::BackgroundTask => tool_target
            .filter(|target| !target.trim().is_empty())
            .map(first_line)
            .unwrap_or_else(|| "Background task".to_owned()),
        ClaudeProviderEventKind::Usage => "Usage".to_owned(),
        ClaudeProviderEventKind::ApiRetry => "API retry".to_owned(),
        ClaudeProviderEventKind::RateLimit => "Rate limit".to_owned(),
        ClaudeProviderEventKind::PromptSuggestion => "Prompt suggestion".to_owned(),
        ClaudeProviderEventKind::Reasoning => "Reasoning".to_owned(),
        ClaudeProviderEventKind::DeferredResult => "Deferred tool".to_owned(),
        ClaudeProviderEventKind::Result => "Turn result".to_owned(),
        ClaudeProviderEventKind::Initialization => "Session initialized".to_owned(),
        ClaudeProviderEventKind::Session => "Session".to_owned(),
        ClaudeProviderEventKind::Error => "Provider error".to_owned(),
        ClaudeProviderEventKind::Unknown => "Unknown provider event".to_owned(),
    }
}

/// The running thinking-token count from a `system/thinking_tokens` record.
fn claude_thinking_token_count(raw_json: &Value) -> Option<u64> {
    (string_at(raw_json, &["subtype"]).as_deref() == Some("thinking_tokens"))
        .then(|| number_at(raw_json, &["estimated_tokens"]))
        .flatten()
}

/// Tool targets can be multi-line (a heredoc command); a card shows one line.
fn first_line(value: &str) -> String {
    value.lines().next().unwrap_or(value).trim().to_owned()
}

/// What a tool call is aimed at, in the order claude names them.
fn claude_tool_target(input: &Value) -> Option<String> {
    for key in [
        "file_path",
        "path",
        "command",
        "pattern",
        "query",
        "url",
        "notebook_path",
        "skill",
        "subject",
        "description",
    ] {
        if let Some(value) = input.get(key).and_then(Value::as_str) {
            let trimmed = value.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_owned());
            }
        }
    }
    None
}

/// `(tool_use_id, tool_name, target)` for every tool call inside an assistant
/// message. The streamed `content_block_start` carries an empty input — the
/// arguments arrive as later deltas — so the assembled message is where a
/// call's target can actually be read.
pub fn assistant_tool_calls(raw_json: &Value) -> Vec<(String, String, Option<String>)> {
    raw_json
        .pointer("/message/content")
        .and_then(Value::as_array)
        .map(|blocks| {
            blocks
                .iter()
                .filter(|block| block.get("type").and_then(Value::as_str) == Some("tool_use"))
                .filter_map(|block| {
                    Some((
                        block.get("id").and_then(Value::as_str)?.to_owned(),
                        block.get("name").and_then(Value::as_str)?.to_owned(),
                        block.get("input").and_then(claude_tool_target),
                    ))
                })
                .collect()
        })
        .unwrap_or_default()
}

fn claude_event_title(
    kind: ClaudeProviderEventKind,
    tool_name: Option<&str>,
    tool_target: Option<&str>,
    raw_json: &Value,
) -> String {
    if kind == ClaudeProviderEventKind::Hook {
        return string_at(raw_json, &["hook_event_name"])
            .or_else(|| string_at(raw_json, &["hook_name"]))
            .or_else(|| string_at(raw_json, &["hook_event"]))
            .or_else(|| string_at(raw_json, &["hook", "name"]))
            .or_else(|| string_at(raw_json, &["event", "hook_event_name"]))
            .unwrap_or_else(|| claude_title_for(kind, tool_name, tool_target));
    }

    if kind == ClaudeProviderEventKind::HookFeedback {
        return claude_hook_feedback_event(raw_json)
            .map(|event| format!("{event} hook"))
            .unwrap_or_else(|| claude_title_for(kind, tool_name, tool_target));
    }

    if kind == ClaudeProviderEventKind::SkillInjection {
        return claude_skill_injection_name(raw_json)
            .map(|name| format!("Skill: {name}"))
            .unwrap_or_else(|| claude_title_for(kind, tool_name, tool_target));
    }

    claude_title_for(kind, tool_name, tool_target)
}

fn claude_hook_body(raw_json: &Value) -> Option<String> {
    let mut parts = Vec::new();
    if let Some(tool_name) = string_at(raw_json, &["tool_name"]) {
        if !tool_name.trim().is_empty() {
            parts.push(tool_name);
        }
    }
    if let Some(message) = string_at(raw_json, &["message"])
        .or_else(|| string_at(raw_json, &["event", "message"]))
        .or_else(|| string_at(raw_json, &["output"]))
        .or_else(|| string_at(raw_json, &["result"]))
    {
        if !message.trim().is_empty() {
            parts.push(message);
        }
    }
    if let Some(input) = raw_json
        .get("tool_input")
        .or_else(|| raw_json.pointer("/event/tool_input"))
        .or_else(|| raw_json.pointer("/hook/tool_input"))
    {
        if let Ok(display) = serde_json::to_string_pretty(input) {
            if !display.trim().is_empty() {
                parts.push(display);
            }
        }
    }

    (!parts.is_empty()).then(|| parts.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASIC_TURN_FIXTURE: &str =
        include_str!("../../tests/fixtures/claude_stream/basic_turn.jsonl");
    const TOOLS_HOOKS_LIMITS_FIXTURE: &str =
        include_str!("../../tests/fixtures/claude_stream/tools_hooks_limits.jsonl");
    const DEFERRED_AND_FAILED_RESULTS_FIXTURE: &str =
        include_str!("../../tests/fixtures/claude_stream/deferred_and_failed_results.jsonl");

    fn fixture_values(name: &str, input: &str) -> Result<Vec<Value>> {
        input
            .lines()
            .enumerate()
            .map(|(index, line)| {
                serde_json::from_str(line)
                    .with_context(|| format!("parse {name} fixture line {}", index + 1))
            })
            .collect()
    }

    fn validate_fixture_contract(
        basic: &[Value],
        tools: &[Value],
        results: &[Value],
    ) -> Result<()> {
        let init_index = basic
            .iter()
            .position(|record| record["type"] == "system" && record["subtype"] == "init")
            .context("basic fixture missing system/init")?;
        anyhow::ensure!(
            init_index > 0,
            "basic fixture needs startup records before init"
        );
        anyhow::ensure!(
            basic[..init_index]
                .iter()
                .all(|record| record["type"].is_string() && record["subtype"].is_string()),
            "startup records need string type and subtype"
        );
        let init = &basic[init_index];
        anyhow::ensure!(
            init["session_id"].is_string(),
            "init session_id must be string"
        );
        anyhow::ensure!(init["model"].is_string(), "init model must be string");
        anyhow::ensure!(
            init["tools"]
                .as_array()
                .is_some_and(|values| values.iter().all(Value::is_string)),
            "init tools must be an array of strings"
        );
        anyhow::ensure!(
            init["mcp_servers"].as_array().is_some_and(|servers| {
                servers
                    .iter()
                    .all(|server| server["name"].is_string() && server["status"].is_string())
            }),
            "init mcp_servers must contain string name/status fields"
        );
        anyhow::ensure!(
            init["plugins"].as_array().is_some_and(|plugins| {
                plugins
                    .iter()
                    .all(|plugin| plugin["name"].is_string() && plugin["path"].is_string())
            }),
            "init plugins must contain string name/path fields"
        );
        if let Some(capabilities) = init.get("capabilities") {
            anyhow::ensure!(
                capabilities
                    .as_array()
                    .is_some_and(|values| values.iter().all(Value::is_string)),
                "optional init capabilities must be an array of strings"
            );
        }

        let replay = basic
            .iter()
            .find(|record| record["type"] == "user" && record["isReplay"] == true)
            .context("basic fixture missing replayed user input")?;
        anyhow::ensure!(
            replay["session_id"].is_string(),
            "replay session_id must be string"
        );
        anyhow::ensure!(replay["parent_tool_use_id"].is_null());
        anyhow::ensure!(replay["message"]["role"] == "user");
        anyhow::ensure!(
            replay["message"]["content"]
                .as_array()
                .is_some_and(|content| content
                    .iter()
                    .any(|block| { block["type"] == "text" && block["text"].is_string() })),
            "replayed user content needs a text block"
        );
        anyhow::ensure!(basic.iter().any(|record| {
            record["type"] == "stream_event"
                && record["event"]["type"] == "content_block_delta"
                && record["event"]["delta"]["type"] == "text_delta"
                && record["event"]["delta"]["text"].is_string()
        }));
        anyhow::ensure!(basic.iter().any(|record| {
            record["type"] == "assistant"
                && record["message"]["role"] == "assistant"
                && record["message"]["content"].is_array()
        }));
        anyhow::ensure!(basic.iter().any(|record| {
            record["type"] == "result"
                && record["subtype"] == "success"
                && record["is_error"].is_boolean()
                && record["result"].is_string()
                && record["duration_ms"].is_u64()
                && record["usage"]["input_tokens"].is_u64()
                && record["usage"]["output_tokens"].is_u64()
        }));
        anyhow::ensure!(basic.iter().any(|record| {
            record["type"].is_string() && record["type"] == "future_fixture_record"
        }));

        anyhow::ensure!(tools.iter().any(|record| {
            record["event"]["delta"]["type"] == "input_json_delta"
                && record["event"]["delta"]["partial_json"]
                    .as_str()
                    .is_some_and(|partial| serde_json::from_str::<Value>(partial).is_ok())
        }));
        anyhow::ensure!(tools.iter().any(|record| {
            record["type"] == "user"
                && record["message"]["content"]
                    .as_array()
                    .is_some_and(|content| {
                        content.iter().any(|block| {
                            block["type"] == "tool_result"
                                && block["tool_use_id"].is_string()
                                && block["is_error"].is_boolean()
                        })
                    })
        }));
        for subtype in ["hook_started", "hook_response"] {
            let hook = tools
                .iter()
                .find(|record| record["type"] == "system" && record["subtype"] == subtype)
                .with_context(|| format!("tools fixture missing {subtype}"))?;
            anyhow::ensure!(hook["hook_id"].is_string());
            anyhow::ensure!(hook["hook_name"].is_string());
            anyhow::ensure!(hook["hook_event"].is_string());
        }
        let retry = tools
            .iter()
            .find(|record| record["type"] == "system" && record["subtype"] == "api_retry")
            .context("tools fixture missing api_retry")?;
        anyhow::ensure!(retry["attempt"].is_u64());
        anyhow::ensure!(retry["max_retries"].is_u64());
        anyhow::ensure!(retry["retry_delay_ms"].is_u64());
        anyhow::ensure!(retry["error"].is_string());
        let rate_limit = tools
            .iter()
            .find(|record| record["type"] == "rate_limit_event")
            .context("tools fixture missing rate_limit_event")?;
        anyhow::ensure!(rate_limit["rate_limit_info"]["status"].is_string());
        anyhow::ensure!(rate_limit["rate_limit_info"]["resetsAt"].is_u64());
        anyhow::ensure!(rate_limit["rate_limit_info"]["rateLimitType"].is_string());
        anyhow::ensure!(rate_limit["rate_limit_info"]["isUsingOverage"].is_boolean());

        anyhow::ensure!(results.iter().any(|record| {
            record["type"] == "user"
                && record["tool_use_result"]["type"] == "tool_deferred"
                && record["message"]["content"]
                    .as_array()
                    .is_some_and(|content| {
                        content.iter().any(|block| {
                            block["type"] == "tool_result" && block["tool_use_id"].is_string()
                        })
                    })
        }));
        for subtype in ["error_during_execution", "interrupted"] {
            let result = results
                .iter()
                .find(|record| record["type"] == "result" && record["subtype"] == subtype)
                .with_context(|| format!("results fixture missing {subtype}"))?;
            anyhow::ensure!(result["is_error"].is_boolean());
            anyhow::ensure!(result["result"].is_string());
            anyhow::ensure!(result["duration_ms"].is_u64());
        }
        Ok(())
    }

    #[test]
    fn claude_stream_contract_launches_persistent_native_stream_with_settings() {
        let args = build_claude_stream_args(&ClaudeStreamLaunchConfig {
            persistent_input: true,
            replay_user_messages: true,
            settings_json: Some(r#"{"hooks":{}}"#.to_owned()),
            ..ClaudeStreamLaunchConfig::default()
        });

        assert!(args
            .windows(2)
            .any(|v| v == ["--input-format", "stream-json"]));
        assert!(args.iter().any(|v| v == "--replay-user-messages"));
        assert!(args.windows(2).any(|v| v[0] == "--settings"));
        assert!(!args.iter().any(|v| v == "--bare"));
    }

    #[test]
    fn claude_stream_launches_supervised_without_the_skip_permissions_flag() {
        // An opted-in thread asks for approvals, which the flag would suppress.
        let args = build_claude_stream_args(&ClaudeStreamLaunchConfig {
            permission_mode: Some("default".to_owned()),
            ..ClaudeStreamLaunchConfig::default()
        });

        assert!(args
            .windows(2)
            .any(|v| v == ["--permission-mode", "default"]));
        assert!(!args.iter().any(|v| v == "--dangerously-skip-permissions"));
    }

    #[test]
    fn claude_stream_contract_omits_replay_without_persistent_input() {
        let args = build_claude_stream_args(&ClaudeStreamLaunchConfig {
            persistent_input: false,
            replay_user_messages: true,
            ..ClaudeStreamLaunchConfig::default()
        });

        assert!(!args.iter().any(|v| v == "--replay-user-messages"));
    }

    #[test]
    fn claude_stream_contract_encodes_native_user_input_through_adapter() {
        assert_eq!(encode_claude_user_message("hello")["type"], "user");
        assert_eq!(
            encode_claude_user_message("hello")["parent_tool_use_id"],
            Value::Null
        );

        let mut adapter = ClaudeManagedAdapter::new(HarnessAdapterContext {
            session_id: 7,
            thread_id: 11,
            workspace: "fixture-workspace".to_owned(),
            native_session_id: None,
            controls: Default::default(),
        });
        let input = HarnessInput {
            local_input_id: "local-input-fixture".to_owned(),
            content: "hello".to_owned(),
            visible_content: None,
            kind: crate::archcar::protocol::ArchcarInputKind::User,
            delivery: crate::archcar::protocol::ArchcarInputDelivery::Auto,
        };
        let write = adapter.encode_input(input).unwrap();

        assert_eq!(write.provider_key, "claude");
        assert_eq!(write.local_input_id.as_deref(), Some("local-input-fixture"));
        assert_eq!(
            serde_json::from_slice::<Value>(&write.payload).unwrap(),
            encode_claude_user_message("hello")
        );
        assert_eq!(write.payload.last(), Some(&b'\n'));
    }

    #[test]
    fn claude_failed_input_write_settles_pending_and_active_correlation() {
        let mut pending_adapter = ClaudeManagedAdapter::new(HarnessAdapterContext {
            session_id: 7,
            thread_id: 11,
            workspace: "fixture-workspace".to_owned(),
            native_session_id: None,
            controls: Default::default(),
        });
        pending_adapter
            .encode_input(HarnessInput {
                local_input_id: "pending-input".to_owned(),
                content: "pending".to_owned(),
                visible_content: None,
                kind: crate::archcar::protocol::ArchcarInputKind::User,
                delivery: crate::archcar::protocol::ArchcarInputDelivery::Auto,
            })
            .unwrap();

        pending_adapter.settle_failed_input_write("pending-input");

        assert!(pending_adapter.tracker.written_inputs.is_empty());
        assert!(pending_adapter.tracker.active_turn.is_none());

        let mut active_adapter = ClaudeManagedAdapter::new(HarnessAdapterContext {
            session_id: 7,
            thread_id: 11,
            workspace: "fixture-workspace".to_owned(),
            native_session_id: None,
            controls: Default::default(),
        });
        active_adapter
            .encode_input(HarnessInput {
                local_input_id: "active-input".to_owned(),
                content: "active".to_owned(),
                visible_content: None,
                kind: crate::archcar::protocol::ArchcarInputKind::User,
                delivery: crate::archcar::protocol::ArchcarInputDelivery::Auto,
            })
            .unwrap();
        active_adapter
            .observe_native(NativeRecord {
                provider_key: "claude",
                payload: br#"{"type":"stream_event","session_id":"fixture-session","event":{"type":"message_start","message":{"id":"fixture-message"}}}
"#
                .to_vec(),
            })
            .unwrap();

        active_adapter.settle_failed_input_write("active-input");

        assert!(active_adapter.tracker.written_inputs.is_empty());
        assert!(active_adapter.tracker.active_turn.is_none());
    }

    fn interaction_adapter() -> ClaudeManagedAdapter {
        ClaudeManagedAdapter::new(HarnessAdapterContext {
            session_id: 7,
            thread_id: 11,
            workspace: "berlin".to_owned(),
            native_session_id: Some("fixture-session".to_owned()),
            controls: Default::default(),
        })
    }

    fn only_interaction(effects: Vec<HarnessEffect>) -> ProviderInteractionDraft {
        effects
            .into_iter()
            .find_map(|effect| match effect {
                HarnessEffect::InteractionRequested(draft) => Some(draft),
                _ => None,
            })
            .expect("expected an interaction request")
    }

    #[test]
    fn exit_plan_mode_request_becomes_a_plan_approval_carrying_the_plan() {
        let mut adapter = interaction_adapter();
        // Shape recorded from claude 2.1.228 with --permission-prompt-tool stdio.
        let record = br##"{"type":"control_request","request_id":"req-plan-1","request":{"subtype":"can_use_tool","tool_name":"ExitPlanMode","input":{"plan":"# Plan\n\n- step one"},"tool_use_id":"toolu_1"}}
"##;
        let draft = only_interaction(
            adapter
                .observe_native(NativeRecord {
                    provider_key: "claude",
                    payload: record.to_vec(),
                })
                .unwrap(),
        );

        assert_eq!(draft.kind, ProviderInteractionKind::PlanApproval);
        assert_eq!(draft.native_id, "req-plan-1");
        assert_eq!(draft.detail, "# Plan\n\n- step one");
        assert_eq!(draft.thread_id, 11);
    }

    #[test]
    fn ask_user_question_request_becomes_a_question_with_its_options() {
        let mut adapter = interaction_adapter();
        let record = br#"{"type":"control_request","request_id":"req-q-1","request":{"subtype":"can_use_tool","tool_name":"AskUserQuestion","input":{"questions":[{"question":"Which language?","header":"Language","options":[{"label":"Rust","description":"Memory safe"},{"label":"Go","description":"Simple"}],"multiSelect":false}]},"tool_use_id":"toolu_2"}}
"#;
        let draft = only_interaction(
            adapter
                .observe_native(NativeRecord {
                    provider_key: "claude",
                    payload: record.to_vec(),
                })
                .unwrap(),
        );

        assert_eq!(draft.kind, ProviderInteractionKind::UserQuestion);
        assert_eq!(draft.title, "Language");
        assert_eq!(draft.questions.len(), 1);
        let question = &draft.questions[0];
        assert_eq!(question.question, "Which language?");
        assert_eq!(
            question
                .options
                .iter()
                .map(|option| option.label.as_str())
                .collect::<Vec<_>>(),
            vec!["Rust", "Go"]
        );
        assert!(!question.multi_select);
    }

    #[test]
    fn ordinary_tool_permission_requests_stay_permission_asks() {
        let mut adapter = interaction_adapter();
        let record = br#"{"type":"control_request","request_id":"req-w-1","request":{"subtype":"can_use_tool","tool_name":"Write","description":"notes.txt","input":{"file_path":"/tmp/notes.txt","content":"hi"},"tool_use_id":"toolu_3"}}
"#;
        let draft = only_interaction(
            adapter
                .observe_native(NativeRecord {
                    provider_key: "claude",
                    payload: record.to_vec(),
                })
                .unwrap(),
        );

        assert_eq!(draft.kind, ProviderInteractionKind::Permission);
        // Routine permissions resolve without the human; plan and question asks
        // never do.
        assert!(adapter.auto_resolution_for(&draft).is_some());
    }

    #[test]
    fn planning_refuses_tools_that_would_edit_the_tree() {
        let mut adapter = interaction_adapter();
        adapter.note_plan_mode(true);
        let write_request = br#"{"type":"control_request","request_id":"req-w-9","request":{"subtype":"can_use_tool","tool_name":"Write","input":{"file_path":"/tmp/a.txt"},"tool_use_id":"t1"}}
"#;
        let read_request = br#"{"type":"control_request","request_id":"req-r-9","request":{"subtype":"can_use_tool","tool_name":"Read","input":{"file_path":"/tmp/a.txt"},"tool_use_id":"t2"}}
"#;

        let write_draft = only_interaction(
            adapter
                .observe_native(NativeRecord {
                    provider_key: "claude",
                    payload: write_request.to_vec(),
                })
                .unwrap(),
        );
        let read_draft = only_interaction(
            adapter
                .observe_native(NativeRecord {
                    provider_key: "claude",
                    payload: read_request.to_vec(),
                })
                .unwrap(),
        );

        // Planning is read-only; approving a write here would break the promise
        // plan mode makes, and researching must stay friction-free.
        assert!(matches!(
            adapter.auto_resolution_for(&write_draft),
            Some(ProviderInteractionResolution::Deny { .. })
        ));
        assert!(matches!(
            adapter.auto_resolution_for(&read_draft),
            Some(ProviderInteractionResolution::Approve)
        ));
    }

    #[test]
    fn plan_and_question_asks_always_reach_the_human() {
        let mut adapter = interaction_adapter();
        let record = br##"{"type":"control_request","request_id":"req-plan-3","request":{"subtype":"can_use_tool","tool_name":"ExitPlanMode","input":{"plan":"# Plan"},"tool_use_id":"t3"}}
"##;
        let draft = only_interaction(
            adapter
                .observe_native(NativeRecord {
                    provider_key: "claude",
                    payload: record.to_vec(),
                })
                .unwrap(),
        );

        assert!(adapter.auto_resolution_for(&draft).is_none());
    }

    #[test]
    fn approving_replays_the_tool_input_claude_asked_about() {
        let mut adapter = interaction_adapter();
        let record = br#"{"type":"control_request","request_id":"req-w-2","request":{"subtype":"can_use_tool","tool_name":"Write","input":{"file_path":"/tmp/a.txt","content":"hi"},"tool_use_id":"toolu_4"}}
"#;
        adapter
            .observe_native(NativeRecord {
                provider_key: "claude",
                payload: record.to_vec(),
            })
            .unwrap();

        let plan = adapter.plan_control(HarnessControl::ResolveInteraction {
            native_id: "req-w-2".to_owned(),
            resolution: ProviderInteractionResolution::Approve,
        });
        let HarnessControlPlan::NativeWrite(write) = plan else {
            panic!("expected a native write");
        };
        let payload: Value = serde_json::from_slice(&write.payload).unwrap();

        assert_eq!(payload["type"], "control_response");
        assert_eq!(payload["response"]["request_id"], "req-w-2");
        assert_eq!(payload["response"]["response"]["behavior"], "allow");
        assert_eq!(
            payload["response"]["response"]["updatedInput"]["file_path"],
            "/tmp/a.txt"
        );
    }

    #[test]
    fn answers_ride_the_deny_channel_because_allow_cannot_carry_them() {
        // Verified against claude 2.1.228: answering AskUserQuestion with
        // `allow` returns "The user did not answer the questions" to the model,
        // while `deny` + `message` is delivered as the tool result verbatim.
        let mut adapter = interaction_adapter();
        let plan = adapter.plan_control(HarnessControl::ResolveInteraction {
            native_id: "req-q-9".to_owned(),
            resolution: ProviderInteractionResolution::Answer {
                answers: vec![InteractionAnswer {
                    question_id: "Language".to_owned(),
                    values: vec!["Rust".to_owned()],
                }],
            },
        });
        let HarnessControlPlan::NativeWrite(write) = plan else {
            panic!("expected a native write");
        };
        let payload: Value = serde_json::from_slice(&write.payload).unwrap();

        assert_eq!(payload["response"]["response"]["behavior"], "deny");
        let message = payload["response"]["response"]["message"].as_str().unwrap();
        assert!(message.contains("Language: Rust"), "message was {message}");
    }

    #[test]
    fn revising_a_plan_denies_with_the_reviewer_feedback() {
        let mut adapter = interaction_adapter();
        let plan = adapter.plan_control(HarnessControl::ResolveInteraction {
            native_id: "req-plan-2".to_owned(),
            resolution: ProviderInteractionResolution::Deny {
                reason: Some("Add a testing section.".to_owned()),
            },
        });
        let HarnessControlPlan::NativeWrite(write) = plan else {
            panic!("expected a native write");
        };
        let payload: Value = serde_json::from_slice(&write.payload).unwrap();

        assert_eq!(payload["response"]["response"]["behavior"], "deny");
        assert_eq!(
            payload["response"]["response"]["message"],
            "Add a testing section."
        );
    }

    #[test]
    fn permission_mode_switches_in_band_instead_of_restarting() {
        let mut adapter = interaction_adapter();
        let plan = adapter.plan_control(HarnessControl::SetPermissionMode(Some("plan".to_owned())));
        let HarnessControlPlan::NativeWrite(write) = plan else {
            panic!("plan mode must not need a restart");
        };
        let payload: Value = serde_json::from_slice(&write.payload).unwrap();

        assert_eq!(payload["type"], "control_request");
        assert_eq!(payload["request"]["subtype"], "set_permission_mode");
        assert_eq!(payload["request"]["mode"], "plan");
    }

    #[test]
    fn permission_prompt_tool_is_launched_so_plan_tools_exist() {
        // Without it claude drops AskUserQuestion / EnterPlanMode / ExitPlanMode
        // from the tool list entirely, and plan mode has no way to propose.
        let args = build_claude_stream_args(&ClaudeStreamLaunchConfig {
            persistent_input: true,
            replay_user_messages: true,
            permission_prompt_tool: Some("stdio".to_owned()),
            resume: None,
            permission_mode: Some("plan".to_owned()),
            model: None,
            effort: None,
            append_system_prompt: None,
            settings_json: None,
        });

        assert!(args
            .windows(2)
            .any(|pair| pair == ["--permission-prompt-tool", "stdio"]));
        assert!(args
            .windows(2)
            .any(|pair| pair == ["--permission-mode", "plan"]));
    }

    #[test]
    fn parallel_tool_results_in_one_record_each_land_on_their_own_call() {
        let native = concat!(
            r#"{"type":"assistant","session_id":"s1","message":{"id":"m1","role":"assistant","content":[{"type":"tool_use","id":"toolu_a","name":"Bash","input":{"command":"cargo test"}},{"type":"tool_use","id":"toolu_b","name":"Read","input":{"file_path":"/repo/cli.py"}}]}}"#,
            "\n",
            r#"{"type":"user","session_id":"s1","uuid":"u1","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"toolu_a","content":"3 tests passed"},{"type":"tool_result","tool_use_id":"toolu_b","content":"1\timport argparse"}]}}"#,
            "\n",
        );

        let results = provider_events_for(native)
            .into_iter()
            .filter(|draft| {
                draft.kind == ProviderEventKind::Tool
                    || draft.kind == ProviderEventKind::CommandProcess
                    || draft.kind == ProviderEventKind::FileSystem
            })
            .filter(|draft| {
                draft
                    .provider_item_id
                    .as_deref()
                    .is_some_and(|id| id.starts_with("toolu_"))
            })
            .map(|draft| {
                (
                    draft.provider_item_id.clone().unwrap(),
                    draft.normalized_payload["title"]
                        .as_str()
                        .unwrap_or_default()
                        .to_owned(),
                    draft.normalized_payload["body"]
                        .as_str()
                        .unwrap_or_default()
                        .to_owned(),
                    draft.provider_event_id.clone(),
                )
            })
            .collect::<Vec<_>>();

        let a = results
            .iter()
            .find(|r| r.0 == "toolu_a")
            .expect("bash result");
        let b = results
            .iter()
            .find(|r| r.0 == "toolu_b")
            .expect("read result");
        assert_eq!(a.1, "Bash cargo test");
        assert_eq!(a.2, "3 tests passed");
        assert_eq!(b.1, "Read /repo/cli.py");
        assert_eq!(b.2, "1\timport argparse");
        assert_ne!(a.3, b.3, "each result is its own event");
    }

    #[test]
    fn tool_results_keep_the_name_of_the_tool_that_produced_them() {
        // The call and its result arrive in different messages, and the
        // per-message block map is cleared between them; without a session-long
        // correlation the result renders as a nameless "Tool" card.
        let native = concat!(
            r#"{"type":"stream_event","session_id":"s1","event":{"type":"content_block_start","index":0,"content_block":{"type":"tool_use","id":"toolu_1","name":"Bash","input":{}}}}"#,
            "\n",
            r#"{"type":"user","session_id":"s1","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"toolu_1","content":"3 tests passed"}]}}"#,
            "\n",
        );

        let drafts = parse_claude_stream_json_lines(native).unwrap();
        let result = drafts
            .iter()
            .find(|draft| draft.kind == ClaudeProviderEventKind::ToolResult)
            .expect("expected a tool result");

        assert_eq!(result.tool_name.as_deref(), Some("Bash"));
    }

    #[test]
    fn tool_cards_name_what_the_call_was_aimed_at() {
        // The streamed content_block_start carries an empty input, so the
        // target has to come from the assembled assistant message.
        let native = concat!(
            r#"{"type":"stream_event","session_id":"s1","event":{"type":"content_block_start","index":0,"content_block":{"type":"tool_use","id":"toolu_1","name":"Read","input":{}}}}"#,
            "\n",
            r#"{"type":"assistant","session_id":"s1","message":{"role":"assistant","content":[{"type":"tool_use","id":"toolu_1","name":"Read","input":{"file_path":"/repo/cli.py"}}]}}"#,
            "\n",
            r#"{"type":"user","session_id":"s1","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"toolu_1","content":"1\timport argparse"}]}}"#,
            "\n",
        );

        let drafts = parse_claude_stream_json_lines(native).unwrap();
        let result = drafts
            .iter()
            .find(|draft| draft.kind == ClaudeProviderEventKind::ToolResult)
            .expect("expected a tool result");
        let event = result
            .clone()
            .into_provider_event_draft(ProviderEventContext::runtime(
                None,
                Some(1),
                Some(2),
                "claude",
            ));

        assert_eq!(event.normalized_payload["title"], "Read /repo/cli.py");
    }

    fn provider_events_for(native: &str) -> Vec<ProviderEventDraft> {
        parse_claude_stream_json_lines(native)
            .unwrap()
            .into_iter()
            .map(|draft| {
                draft.into_provider_event_draft(ProviderEventContext::runtime(
                    None,
                    Some(1),
                    Some(2),
                    "claude",
                ))
            })
            .collect()
    }

    #[test]
    fn array_tool_results_carry_their_text() {
        // Real claude 2.1.283 records: Agent reports and MCP results arrive as
        // an array of blocks, not a string. Reading only strings left the card
        // showing the call's input JSON instead of what came back.
        let native = concat!(
            r#"{"type":"user","session_id":"s1","parent_tool_use_id":null,"message":{"role":"user","content":[{"tool_use_id":"toolu_agent","type":"tool_result","content":[{"type":"text","text":"Found three drop points."},{"type":"text","text":"agentId: a1"}]}]}}"#,
            "\n",
            r#"{"type":"user","session_id":"s1","parent_tool_use_id":null,"message":{"role":"user","content":[{"tool_use_id":"toolu_search","type":"tool_result","content":[{"tool_name":"mcp__archivum__record_work","type":"tool_reference"}]}]}}"#,
            "\n",
        );

        let events = provider_events_for(native);

        assert_eq!(
            events[0].normalized_payload["body"],
            "Found three drop points.\nagentId: a1"
        );
        assert_eq!(
            events[1].normalized_payload["body"],
            "Loaded mcp__archivum__record_work"
        );
    }

    #[test]
    fn only_an_agent_result_is_replaced_as_a_launch_receipt() {
        // Reading a saved launch receipt returns the receipt's own text. That
        // is the file the user asked for, not a backgrounded agent, so the card
        // keeps it verbatim; only the Agent call's own result is summarized.
        let receipt =
            "Async agent launched successfully.\\nagentId: a1\\noutput_file: /tmp/a1.output";
        let native = format!(
            concat!(
                r#"{{"type":"assistant","session_id":"s1","message":{{"role":"assistant","content":[{{"type":"tool_use","id":"toolu_read","name":"Read","input":{{"file_path":"/tmp/receipt.txt"}}}},{{"type":"tool_use","id":"toolu_agent","name":"Agent","input":{{"description":"two step","run_in_background":true}}}}]}}}}"#,
                "\n",
                r#"{{"type":"user","session_id":"s1","message":{{"role":"user","content":[{{"type":"tool_result","tool_use_id":"toolu_read","content":"{receipt}"}}]}}}}"#,
                "\n",
                r#"{{"type":"user","session_id":"s1","message":{{"role":"user","content":[{{"type":"tool_result","tool_use_id":"toolu_agent","content":[{{"type":"text","text":"{receipt}"}}]}}]}},"tool_use_result":{{"isAsync":true,"status":"async_launched"}}}}"#,
                "\n",
            ),
            receipt = receipt,
        );

        let drafts = parse_claude_stream_json_lines(&native).unwrap();
        let results = drafts
            .iter()
            .filter(|draft| draft.kind == ClaudeProviderEventKind::ToolResult)
            .map(|draft| (draft.tool_name.as_deref(), draft.content_delta.as_deref()))
            .collect::<Vec<_>>();

        assert_eq!(
            results,
            [
                (
                    Some("Read"),
                    Some("Async agent launched successfully.\nagentId: a1\noutput_file: /tmp/a1.output"),
                ),
                (Some("Agent"), Some("Working in the background.")),
            ]
        );
    }

    #[test]
    fn a_tool_result_marked_as_an_error_is_a_failed_card() {
        let native = concat!(
            r#"{"type":"user","session_id":"s1","message":{"role":"user","content":[{"content":"Exit code 1","is_error":true,"tool_use_id":"toolu_1","type":"tool_result"}]}}"#,
            "\n",
        );

        let events = provider_events_for(native);

        assert_eq!(events[0].phase, ProviderEventPhase::Failed);
        assert_eq!(events[0].normalized_payload["body"], "Exit code 1");
    }

    #[test]
    fn a_tool_call_runs_until_its_result_arrives() {
        // content_block_stop closes the call's arguments; the tool has not run
        // yet, so the card must still read as running.
        let native = concat!(
            r#"{"type":"stream_event","session_id":"s1","event":{"type":"content_block_start","index":0,"content_block":{"type":"tool_use","id":"toolu_1","name":"Bash","input":{}}}}"#,
            "\n",
            r#"{"type":"stream_event","session_id":"s1","event":{"type":"content_block_stop","index":0}}"#,
            "\n",
            r#"{"type":"user","session_id":"s1","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"toolu_1","content":"ok"}]}}"#,
            "\n",
        );

        let phases = provider_events_for(native)
            .into_iter()
            .map(|event| event.phase)
            .collect::<Vec<_>>();

        assert_eq!(
            phases,
            vec![
                ProviderEventPhase::Started,
                ProviderEventPhase::Progress,
                ProviderEventPhase::Completed
            ]
        );
    }

    #[test]
    fn thinking_tokens_stand_in_for_thinking_text_claude_withholds() {
        // Verified against claude 2.1.228: thinking_delta records arrive with an
        // empty `thinking` string even at --effort high, so the count is the
        // only honest signal of how much reasoning happened.
        let native = r#"{"type":"system","subtype":"thinking_tokens","session_id":"s1","estimated_tokens":165,"estimated_tokens_delta":15}"#;

        let drafts = parse_claude_stream_json_lines(native).unwrap();
        let draft = drafts.first().expect("expected an event");
        let event = draft
            .clone()
            .into_provider_event_draft(ProviderEventContext::runtime(
                None,
                Some(1),
                Some(2),
                "claude",
            ));

        assert_eq!(draft.kind, ClaudeProviderEventKind::Reasoning);
        assert_eq!(event.normalized_payload["body"], "Thought for ~165 tokens");
    }

    /// Captured from claude 2.1.278 stream-json: invoking a skill emits the
    /// whole SKILL.md as a `type: "user"` record flagged `isSynthetic`.
    const SKILL_INJECTION: &str = concat!(
        r#"{"type":"user","session_id":"s1","uuid":"u1","isSynthetic":true,"parent_tool_use_id":null,"#,
        r#""message":{"role":"user","content":[{"type":"text","text":"#,
        r#""Base directory for this skill: /home/k/.claude/plugins/cache/superpowers/6.4.1/skills/systematic-debugging"#,
        r#"\n\n# Systematic Debugging\n\nALWAYS find root cause before attempting fixes."}]}}"#,
    );

    #[test]
    fn an_injected_skill_body_is_a_skill_card_not_a_user_message() {
        // Claude hands a skill's SKILL.md back as a synthetic user turn. Read
        // literally that makes the transcript claim the human pasted the whole
        // skill into the chat.
        let drafts = parse_claude_stream_json_lines(SKILL_INJECTION).unwrap();
        let draft = drafts.first().expect("expected an event");
        let event = draft
            .clone()
            .into_provider_event_draft(ProviderEventContext::runtime(
                None,
                Some(1),
                Some(2),
                "claude",
            ));

        assert_eq!(draft.kind, ClaudeProviderEventKind::SkillInjection);
        assert_eq!(event.kind, ProviderEventKind::SkillPluginHook);
        assert_eq!(event.provider_subtype.as_deref(), Some("skill"));
        assert_eq!(
            event.normalized_payload["title"],
            "Skill: systematic-debugging"
        );
        // The body belongs in the inspectable payload, not inline in the chat.
        assert_eq!(event.normalized_payload["body"], "");
    }

    #[test]
    fn a_replayed_skill_body_is_recognised_by_the_transcripts_own_flag() {
        // The stream flags these `isSynthetic`; the session transcript on disk
        // spells the same thing `isMeta`.
        let transcript = SKILL_INJECTION.replace("\"isSynthetic\":true", "\"isMeta\":true");
        let drafts = parse_claude_stream_json_lines(&transcript).unwrap();

        assert_eq!(
            drafts.first().map(|draft| draft.kind),
            Some(ClaudeProviderEventKind::SkillInjection)
        );
    }

    #[test]
    fn re_invoking_a_loaded_skill_is_a_skill_card_too() {
        // Captured from a live session: the second invocation in a thread sends
        // this note instead of the body, and it is synthetic in the same way.
        let native = concat!(
            r#"{"type":"user","session_id":"s1","uuid":"u2","isSynthetic":true,"message":{"role":"user","#,
            r#""content":[{"type":"text","text":"Skill /caveman:caveman-help is already loaded above; instructions unchanged."}]}}"#,
        );

        let drafts = parse_claude_stream_json_lines(native).unwrap();
        let draft = drafts.first().expect("expected an event");
        let event = draft
            .clone()
            .into_provider_event_draft(ProviderEventContext::runtime(
                None,
                Some(1),
                Some(2),
                "claude",
            ));

        assert_eq!(draft.kind, ClaudeProviderEventKind::SkillInjection);
        assert_eq!(
            event.normalized_payload["title"],
            "Skill: caveman:caveman-help"
        );
    }

    /// Captured from a live Archductor session (claude 2.1.x): a Stop hook that
    /// blocks the end of a turn arrives as a `type: "user"` record flagged
    /// `isSynthetic`, headed by the event's name.
    const STOP_HOOK_FEEDBACK: &str = concat!(
        r#"{"type":"user","session_id":"s1","uuid":"u4","isSynthetic":true,"parent_tool_use_id":null,"#,
        r#""message":{"role":"user","content":[{"type":"text","text":"Stop hook feedback:"#,
        r#"\nBefore finishing: this session changed files, and nothing has been recorded."}]}}"#,
    );

    #[test]
    fn stop_hook_feedback_is_a_hook_card_not_a_user_message() {
        // Read literally the record claims the human typed the hook's words, so
        // the chat showed a user bubble nobody sent.
        let drafts = parse_claude_stream_json_lines(STOP_HOOK_FEEDBACK).unwrap();
        let draft = drafts.first().expect("expected an event");
        let event = draft
            .clone()
            .into_provider_event_draft(ProviderEventContext::runtime(
                None,
                Some(1),
                Some(2),
                "claude",
            ));

        assert_eq!(draft.kind, ClaudeProviderEventKind::HookFeedback);
        assert_eq!(event.kind, ProviderEventKind::SkillPluginHook);
        assert_eq!(event.provider_subtype.as_deref(), Some("hook_feedback"));
        assert_eq!(event.normalized_payload["title"], "Stop hook");
        // The card title already names the event, so the header line goes.
        assert_eq!(
            event.normalized_payload["body"],
            "Before finishing: this session changed files, and nothing has been recorded."
        );
    }

    #[test]
    fn a_per_tool_hooks_feedback_keeps_its_event_name() {
        let native =
            STOP_HOOK_FEEDBACK.replace("Stop hook feedback:", "PreToolUse:Bash hook feedback:");
        let drafts = parse_claude_stream_json_lines(&native).unwrap();
        let draft = drafts.first().expect("expected an event");
        let event = draft
            .clone()
            .into_provider_event_draft(ProviderEventContext::runtime(
                None,
                Some(1),
                Some(2),
                "claude",
            ));

        assert_eq!(draft.kind, ClaudeProviderEventKind::HookFeedback);
        assert_eq!(event.normalized_payload["title"], "PreToolUse:Bash hook");
    }

    #[test]
    fn prose_that_ends_in_the_same_phrase_stays_a_user_message() {
        // A human asking about hook feedback is still a human talking; only
        // claude's own one-token header marks an injected record.
        let native = STOP_HOOK_FEEDBACK
            .replace("\"isSynthetic\":true", "\"isSynthetic\":false")
            .replace("Stop hook feedback:", "please read the stop hook feedback:");

        let drafts = parse_claude_stream_json_lines(&native).unwrap();

        assert_eq!(
            drafts.first().map(|draft| draft.kind),
            Some(ClaudeProviderEventKind::UserMessage)
        );
    }

    /// Captured from claude 2.1.278: reading an image sends the bytes as a
    /// `tool_result`, then appends a `type: "user"` record — flagged `isMeta`
    /// and `turnCompanion` — whose whole content is the dimensions note.
    const IMAGE_COMPANION_NOTE: &str = concat!(
        r#"{"type":"user","session_id":"s1","uuid":"u3","isMeta":true,"turnCompanion":true,"#,
        r#""message":{"role":"user","content":"[Image: original 2560x1800, displayed at 2000x1406."#,
        r#" Multiply coordinates by 1.28 to map to original image.]"}}"#,
    );

    #[test]
    fn an_image_dimensions_note_is_not_a_user_message() {
        // The note describes an image the Read tool card already accounts for.
        // Read literally it claims the human typed "[Image: original …]".
        let drafts = parse_claude_stream_json_lines(IMAGE_COMPANION_NOTE).unwrap();
        let draft = drafts.first().expect("expected an event");
        let event = draft
            .clone()
            .into_provider_event_draft(ProviderEventContext::runtime(
                None,
                Some(1),
                Some(2),
                "claude",
            ));

        assert_eq!(draft.kind, ClaudeProviderEventKind::ImageCompanionNote);
        assert_eq!(event.kind, ProviderEventKind::WebBrowserMedia);
        assert_eq!(event.provider_subtype.as_deref(), Some("image_note"));
        assert_eq!(event.normalized_payload["title"], "Image");
        // The note stays in the inspectable payload, never in the chat body.
        assert_eq!(event.normalized_payload["body"], "");
    }

    #[test]
    fn the_stream_json_spelling_of_the_image_note_is_recognised_too() {
        // Over stream-json the same record is flagged `isSynthetic`.
        let native = IMAGE_COMPANION_NOTE.replace(
            "\"isMeta\":true,\"turnCompanion\":true",
            "\"isSynthetic\":true",
        );
        let drafts = parse_claude_stream_json_lines(&native).unwrap();

        assert_eq!(
            drafts.first().map(|draft| draft.kind),
            Some(ClaudeProviderEventKind::ImageCompanionNote)
        );
    }

    #[test]
    fn a_human_typing_an_image_note_is_still_a_user_message() {
        let native = concat!(
            r#"{"type":"user","session_id":"s1","message":{"role":"user","#,
            r#""content":"[Image: original 10x10] is what your parser writes"}}"#,
        );
        let drafts = parse_claude_stream_json_lines(native).unwrap();

        assert_eq!(
            drafts.first().map(|draft| draft.kind),
            Some(ClaudeProviderEventKind::UserMessage)
        );
    }

    #[test]
    fn a_real_user_turn_is_still_a_user_message() {
        let native = r#"{"type":"user","session_id":"s1","message":{"role":"user","content":[{"type":"text","text":"Base directory for this skill: is a weird thing to type"}]}}"#;
        let drafts = parse_claude_stream_json_lines(native).unwrap();

        assert_eq!(
            drafts.first().map(|draft| draft.kind),
            Some(ClaudeProviderEventKind::UserMessage)
        );
    }

    #[test]
    fn the_skill_tool_call_stays_a_tool_card_naming_the_skill() {
        let native = concat!(
            r#"{"type":"stream_event","session_id":"s1","event":{"type":"content_block_start","index":0,"content_block":{"type":"tool_use","id":"toolu_1","name":"Skill","input":{}}}}"#,
            "\n",
            r#"{"type":"assistant","session_id":"s1","message":{"role":"assistant","content":[{"type":"tool_use","id":"toolu_1","name":"Skill","input":{"skill":"superpowers:systematic-debugging"}}]}}"#,
            "\n",
            r#"{"type":"user","session_id":"s1","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"toolu_1","content":"Launching skill: superpowers:systematic-debugging"}]}}"#,
            "\n",
        );

        let drafts = parse_claude_stream_json_lines(native).unwrap();
        let result = drafts
            .iter()
            .find(|draft| draft.kind == ClaudeProviderEventKind::ToolResult)
            .expect("expected a tool result");
        let event = result
            .clone()
            .into_provider_event_draft(ProviderEventContext::runtime(
                None,
                Some(1),
                Some(2),
                "claude",
            ));

        // Core drops Skill-category items as parser noise, so the call itself
        // has to stay a tool card or nothing would say the skill ran.
        assert_eq!(event.kind, ProviderEventKind::Tool);
        assert_eq!(
            event.normalized_payload["title"],
            "Skill superpowers:systematic-debugging"
        );
    }

    #[test]
    fn transport_start_makes_claude_ready_before_system_init() {
        let mut adapter = ClaudeManagedAdapter::new(HarnessAdapterContext {
            session_id: 7,
            thread_id: 11,
            workspace: "fixture-workspace".to_owned(),
            native_session_id: None,
            controls: Default::default(),
        });

        // `claude --input-format stream-json` holds `system/init` back until it
        // reads a user message, so gating readiness on init strands the first
        // queued message forever.
        assert!(!adapter.tracker.ready());
        adapter.note_transport_started();
        assert!(adapter.tracker.ready());

        // A written input still makes the session busy until its turn settles.
        adapter
            .encode_input(HarnessInput {
                local_input_id: "first-input".to_owned(),
                content: "hello".to_owned(),
                visible_content: None,
                kind: crate::archcar::protocol::ArchcarInputKind::User,
                delivery: crate::archcar::protocol::ArchcarInputDelivery::Auto,
            })
            .unwrap();
        assert!(!adapter.tracker.ready());
    }

    /// Build an adapter with one written input, mid-turn, ready to be stopped.
    fn adapter_mid_turn() -> ClaudeManagedAdapter {
        let mut adapter = ClaudeManagedAdapter::new(HarnessAdapterContext {
            session_id: 7,
            thread_id: 11,
            workspace: "fixture-workspace".to_owned(),
            native_session_id: Some("fixture-session".to_owned()),
            controls: Default::default(),
        });
        adapter.tracker.initialized = true;
        adapter
            .encode_input(HarnessInput {
                local_input_id: "active-input".to_owned(),
                content: "work on it".to_owned(),
                visible_content: None,
                kind: crate::archcar::protocol::ArchcarInputKind::User,
                delivery: crate::archcar::protocol::ArchcarInputDelivery::Auto,
            })
            .unwrap();
        adapter
    }

    /// The `result` claude ends an interrupted turn with, which carries no sign
    /// of having been asked for: `is_error` is true and the subtype is the same
    /// one a crashed turn uses.
    const INTERRUPTED_RESULT: &[u8] = br#"{"type":"result","subtype":"error_during_execution","is_error":true,"session_id":"fixture-session","uuid":"result-interrupted","duration_ms":1200,"result":"Request interrupted by user"}
"#;

    #[test]
    fn stopping_a_background_task_names_it_and_leaves_the_turn_alone() {
        let mut adapter = adapter_mid_turn();
        let plan = adapter.plan_control(HarnessControl::StopTask("bash_task".to_owned()));
        let HarnessControlPlan::NativeWrite(write) = plan else {
            panic!("expected an in-band request, got {plan:?}");
        };
        let sent: Value = serde_json::from_slice(&write.payload).unwrap();
        assert_eq!(sent["type"], "control_request");
        assert_eq!(
            sent["request"],
            json!({"subtype": "stop_task", "task_id": "bash_task"})
        );
        assert!(!adapter.interrupt_pending);
    }

    #[test]
    fn a_stopped_turn_reads_as_interrupted_and_not_as_a_broken_session() {
        let mut adapter = adapter_mid_turn();

        // The stop goes in band, so the CLI survives it; see
        // `claude_interrupt_is_in_band_and_keeps_resume_recovery`.
        let plan = adapter.plan_control(HarnessControl::Interrupt);
        assert!(matches!(plan, HarnessControlPlan::NativeWrite(_)));

        let effects = adapter
            .observe_native(NativeRecord {
                provider_key: "claude",
                payload: INTERRUPTED_RESULT.to_vec(),
            })
            .unwrap();

        // A fatal here is what marked the chat failed with "Claude Code
        // returned a failed result" every time the user pressed stop.
        assert!(
            !effects
                .iter()
                .any(|effect| matches!(effect, HarnessEffect::Fatal(_))),
            "a stop the user asked for is not a session failure: {effects:?}"
        );
        assert!(
            effects.iter().any(|effect| matches!(
                effect,
                HarnessEffect::TurnCompleted {
                    local_input_id,
                    status: HarnessTurnStatus::Interrupted,
                } if local_input_id == "active-input"
            )),
            "the stopped turn should settle as interrupted: {effects:?}"
        );
        // The session takes the next steer; nothing restarts, nothing resumes.
        assert!(adapter.tracker.ready());
    }

    #[test]
    fn a_failed_result_we_did_not_ask_for_is_still_fatal() {
        let mut adapter = adapter_mid_turn();

        let effects = adapter
            .observe_native(NativeRecord {
                provider_key: "claude",
                payload: INTERRUPTED_RESULT.to_vec(),
            })
            .unwrap();

        assert!(
            effects
                .iter()
                .any(|effect| matches!(effect, HarnessEffect::Fatal(_))),
            "an unrequested failure must still surface: {effects:?}"
        );
    }

    #[test]
    fn each_stop_is_consumed_by_the_turn_it_stopped() {
        let mut adapter = adapter_mid_turn();
        adapter.plan_control(HarnessControl::Interrupt);
        adapter
            .observe_native(NativeRecord {
                provider_key: "claude",
                payload: INTERRUPTED_RESULT.to_vec(),
            })
            .unwrap();

        // A later turn that fails on its own must not be excused by the stop
        // the previous turn consumed.
        adapter
            .encode_input(HarnessInput {
                local_input_id: "second-input".to_owned(),
                content: "again".to_owned(),
                visible_content: None,
                kind: crate::archcar::protocol::ArchcarInputKind::User,
                delivery: crate::archcar::protocol::ArchcarInputDelivery::Auto,
            })
            .unwrap();
        let effects = adapter
            .observe_native(NativeRecord {
                provider_key: "claude",
                payload: br#"{"type":"result","subtype":"error_during_execution","is_error":true,"session_id":"fixture-session","uuid":"result-crash","duration_ms":30,"result":"boom"}
"#
                .to_vec(),
            })
            .unwrap();

        assert!(
            effects
                .iter()
                .any(|effect| matches!(effect, HarnessEffect::Fatal(_))),
            "the stop must not carry over to the next turn: {effects:?}"
        );
    }

    /// The keep-list the stop is answered with, in our own terms.
    fn settlement_for(response: &str, written: &[(&str, &str)]) -> Vec<String> {
        let mut adapter = adapter_mid_turn();
        for (local_input_id, content) in written {
            adapter
                .encode_input(HarnessInput {
                    local_input_id: (*local_input_id).to_owned(),
                    content: (*content).to_owned(),
                    visible_content: None,
                    kind: crate::archcar::protocol::ArchcarInputKind::User,
                    delivery: crate::archcar::protocol::ArchcarInputDelivery::Immediate,
                })
                .unwrap();
        }
        let HarnessControlPlan::NativeWrite(write) =
            adapter.plan_control(HarnessControl::Interrupt)
        else {
            panic!("the stop should be written");
        };
        let request_id = serde_json::from_slice::<Value>(&write.payload).unwrap()["request_id"]
            .as_str()
            .unwrap()
            .to_owned();
        let line = response.replace("REQUEST_ID", &request_id);
        let effects = adapter
            .observe_native(NativeRecord {
                provider_key: "claude",
                payload: format!("{line}\n").into_bytes(),
            })
            .unwrap();
        effects
            .into_iter()
            .find_map(|effect| match effect {
                HarnessEffect::InterruptSettled {
                    retained_local_input_ids,
                    ..
                } => Some(retained_local_input_ids),
                _ => None,
            })
            .expect("the stop's answer should settle it")
    }

    #[test]
    fn a_stop_that_kept_nothing_leaves_every_written_input_ours_to_put_back() {
        // What the live CLI answers once it has already read the steers:
        // claude 2.1.329 drains stdin eagerly, so this is the common case.
        let retained = settlement_for(
            r#"{"type":"control_response","response":{"subtype":"success","request_id":"REQUEST_ID","response":{"still_queued":[]}}}"#,
            &[("steer-one", "one"), ("steer-two", "two")],
        );

        assert!(
            retained.is_empty(),
            "nothing kept means nothing is the provider's to deliver: {retained:?}"
        );
    }

    #[test]
    fn a_stop_that_kept_a_steer_names_it_so_it_is_not_sent_twice() {
        let retained = settlement_for(
            r#"{"type":"control_response","response":{"subtype":"success","request_id":"REQUEST_ID","response":{"still_queued":[{"message":{"role":"user","content":[{"type":"text","text":"two"}]}}]}}}"#,
            &[("steer-one", "one"), ("steer-two", "two")],
        );

        assert_eq!(retained, vec!["steer-two".to_owned()]);
    }

    #[test]
    fn a_kept_steer_we_cannot_place_keeps_every_written_input() {
        // The entries are claude's own records and their shape is not ours to
        // depend on. Something held but unreadable must not be put back: the
        // user would get the same steer twice.
        let retained = settlement_for(
            r#"{"type":"control_response","response":{"subtype":"success","request_id":"REQUEST_ID","response":{"still_queued":[{"opaque_queue_entry":17}]}}}"#,
            &[("steer-one", "one"), ("steer-two", "two")],
        );

        // Every input written and not yet taken into a turn, the fixture's
        // first one included.
        assert_eq!(
            retained,
            vec![
                "active-input".to_owned(),
                "steer-one".to_owned(),
                "steer-two".to_owned()
            ]
        );
    }

    fn write_user_input(adapter: &mut ClaudeManagedAdapter, local_input_id: &str, content: &str) {
        adapter
            .encode_input(HarnessInput {
                local_input_id: local_input_id.to_owned(),
                content: content.to_owned(),
                visible_content: None,
                kind: crate::archcar::protocol::ArchcarInputKind::User,
                delivery: crate::archcar::protocol::ArchcarInputDelivery::Immediate,
            })
            .unwrap();
    }

    /// Sends a stop and returns the line claude answers it with, given what it
    /// says it still holds.
    fn stop_answered_with(adapter: &mut ClaudeManagedAdapter, still_queued: &str) -> String {
        let HarnessControlPlan::NativeWrite(write) =
            adapter.plan_control(HarnessControl::Interrupt)
        else {
            panic!("the stop should be written");
        };
        let request_id = serde_json::from_slice::<Value>(&write.payload).unwrap()["request_id"]
            .as_str()
            .unwrap()
            .to_owned();
        format!(
            r#"{{"type":"control_response","response":{{"subtype":"success","request_id":"{request_id}","response":{{"still_queued":{still_queued}}}}}}}"#
        )
    }

    fn observe_line(adapter: &mut ClaudeManagedAdapter, line: &str) -> Vec<HarnessEffect> {
        adapter
            .observe_native(NativeRecord {
                provider_key: "claude",
                payload: format!("{line}\n").into_bytes(),
            })
            .unwrap()
    }

    fn settled(effects: &[HarnessEffect]) -> (Vec<String>, Vec<String>, Vec<String>) {
        effects
            .iter()
            .find_map(|effect| match effect {
                HarnessEffect::InterruptSettled {
                    retained_local_input_ids,
                    dropped_local_input_ids,
                    covered_local_input_ids,
                } => Some((
                    retained_local_input_ids.clone(),
                    dropped_local_input_ids.clone(),
                    covered_local_input_ids.clone(),
                )),
                _ => None,
            })
            .expect("the stop's answer should settle it")
    }

    /// A steer claude let go on a stop is put back on the queue by the
    /// session; left in the tracker, it waited for a turn that never comes and
    /// the chat read busy for good.
    #[test]
    fn claude_adapter_ready_after_dropped_steer_is_pruned_from_tracker() {
        let mut adapter = adapter_mid_turn();
        observe_line(
            &mut adapter,
            r#"{"type":"user","session_id":"fixture-session","isReplay":true,"message":{"role":"user","content":[{"type":"text","text":"work on it"}]}}"#,
        );
        write_user_input(&mut adapter, "steer-one", "use the other file");
        let answer = stop_answered_with(&mut adapter, "[]");

        // The stopped turn's own `result` first, then the stop's answer.
        let result_effects = adapter
            .observe_native(NativeRecord {
                provider_key: "claude",
                payload: INTERRUPTED_RESULT.to_vec(),
            })
            .unwrap();
        assert!(
            !adapter.tracker.ready(),
            "the steer is still outstanding until the stop says otherwise: {result_effects:?}"
        );
        let effects = observe_line(&mut adapter, &answer);

        let (retained, dropped, _) = settled(&effects);
        assert!(retained.is_empty());
        assert_eq!(dropped, ["steer-one"]);
        assert!(adapter.tracker.written_inputs.is_empty());
        assert!(adapter.tracker.ready());
        assert!(
            effects
                .iter()
                .any(|effect| matches!(effect, HarnessEffect::Ready)),
            "nothing else would say the session is free again: {effects:?}"
        );
    }

    /// Two steers with the same words are two messages. Claude holding both
    /// must keep both ours to leave alone, or one of them is delivered twice.
    #[test]
    fn interrupt_settlement_matches_each_duplicate_steer_to_a_distinct_input() {
        let held = r#"{"message":{"role":"user","content":[{"type":"text","text":"continue"}]}}"#;
        let retained = settlement_for(
            &format!(
                r#"{{"type":"control_response","response":{{"subtype":"success","request_id":"REQUEST_ID","response":{{"still_queued":[{held},{held}]}}}}}}"#
            ),
            &[("continue-one", "continue"), ("continue-two", "continue")],
        );

        assert_eq!(retained, ["continue-one", "continue-two"]);
    }

    /// More held entries than inputs with those words: one cannot be placed,
    /// so nothing is put back rather than risk sending a held message twice.
    #[test]
    fn an_extra_duplicate_held_entry_keeps_every_written_input() {
        let held = r#"{"message":{"role":"user","content":[{"type":"text","text":"continue"}]}}"#;
        let retained = settlement_for(
            &format!(
                r#"{{"type":"control_response","response":{{"subtype":"success","request_id":"REQUEST_ID","response":{{"still_queued":[{held},{held}]}}}}}}"#
            ),
            &[("continue-one", "continue")],
        );

        assert_eq!(retained, ["active-input", "continue-one"]);
    }

    /// The stop's answer describes claude's queue at the stop. A message
    /// written after it is not in that answer, and is not the stop's to put
    /// back: claude may well still read it.
    #[test]
    fn interrupt_settled_does_not_replay_input_written_after_the_interrupt() {
        let mut adapter = adapter_mid_turn();
        write_user_input(&mut adapter, "before-stop", "never mind");
        let answer = stop_answered_with(&mut adapter, "[]");
        write_user_input(&mut adapter, "after-stop", "do this instead");

        let (retained, dropped, covered) = settled(&observe_line(&mut adapter, &answer));

        assert!(retained.is_empty());
        assert_eq!(covered, ["active-input", "before-stop"]);
        assert_eq!(dropped, ["active-input", "before-stop"]);
        assert_eq!(
            adapter
                .tracker
                .written_inputs
                .iter()
                .map(|written| written.local_input_id.as_str())
                .collect::<Vec<_>>(),
            ["after-stop"],
            "the later message is still on its way to claude"
        );
    }

    #[test]
    fn a_control_response_for_something_else_settles_no_stop() {
        let mut adapter = adapter_mid_turn();
        adapter.plan_control(HarnessControl::Interrupt);

        let effects = adapter
            .observe_native(NativeRecord {
                provider_key: "claude",
                payload: br#"{"type":"control_response","response":{"subtype":"success","request_id":"archcar-mode-7-1","response":{"mode":"plan"}}}
"#
                .to_vec(),
            })
            .unwrap();

        assert!(
            !effects
                .iter()
                .any(|effect| matches!(effect, HarnessEffect::InterruptSettled { .. })),
            "only our own interrupt's answer settles it: {effects:?}"
        );
    }

    #[test]
    fn terminal_rate_limit_waits_for_all_inputs_before_ready() {
        let mut adapter = ClaudeManagedAdapter::new(HarnessAdapterContext {
            session_id: 7,
            thread_id: 11,
            workspace: "fixture-workspace".to_owned(),
            native_session_id: Some("fixture-session".to_owned()),
            controls: Default::default(),
        });
        adapter.tracker.initialized = true;
        adapter
            .encode_input(HarnessInput {
                local_input_id: "active-input".to_owned(),
                content: "active".to_owned(),
                visible_content: None,
                kind: crate::archcar::protocol::ArchcarInputKind::User,
                delivery: crate::archcar::protocol::ArchcarInputDelivery::Auto,
            })
            .unwrap();
        adapter
            .encode_input(HarnessInput {
                local_input_id: "queued-input".to_owned(),
                content: "queued".to_owned(),
                visible_content: None,
                kind: crate::archcar::protocol::ArchcarInputKind::User,
                delivery: crate::archcar::protocol::ArchcarInputDelivery::Auto,
            })
            .unwrap();

        let effects = adapter
            .observe_native(NativeRecord {
                provider_key: "claude",
                payload: br#"{"type":"rate_limit_event","session_id":"fixture-session","uuid":"rate_limit_terminal","rate_limit_info":{"status":"blocked","rateLimitType":"five_hour"}}
"#
                .to_vec(),
            })
            .unwrap();

        assert!(effects
            .iter()
            .any(|effect| matches!(effect, HarnessEffect::RateLimited { .. })));
        assert!(effects.iter().any(|effect| matches!(
            effect,
            HarnessEffect::TurnCompleted {
                local_input_id,
                status: HarnessTurnStatus::Failed,
            } if local_input_id == "active-input"
        )));
        assert!(!effects
            .iter()
            .any(|effect| matches!(effect, HarnessEffect::Ready)));
        assert_eq!(adapter.tracker.written_inputs.len(), 1);
    }

    #[test]
    fn claude_auth_failure_result_emits_fatal_session_error() {
        let mut adapter = ClaudeManagedAdapter::new(HarnessAdapterContext {
            session_id: 7,
            thread_id: 11,
            workspace: "fixture-workspace".to_owned(),
            native_session_id: Some("fixture-session".to_owned()),
            controls: Default::default(),
        });
        adapter.tracker.initialized = true;
        adapter
            .encode_input(HarnessInput {
                local_input_id: "auth-input".to_owned(),
                content: "hello".to_owned(),
                visible_content: None,
                kind: crate::archcar::protocol::ArchcarInputKind::User,
                delivery: crate::archcar::protocol::ArchcarInputDelivery::Auto,
            })
            .unwrap();

        let effects = adapter
            .observe_native(NativeRecord {
                provider_key: "claude",
                payload: br#"{"type":"result","subtype":"success","is_error":true,"api_error_status":401,"error":"authentication_failed","result":"Failed to authenticate. API Error: 401 OAuth access token has expired. Re-authenticate to continue.","session_id":"fixture-session","uuid":"auth-result"}
"#
                .to_vec(),
            })
            .unwrap();

        assert!(effects.iter().any(|effect| matches!(
            effect,
            HarnessEffect::Fatal(message)
                if message.contains("Claude is not logged in")
                    && message.contains("claude auth login")
                    && message.contains("Failed to authenticate")
                    && message.contains("Re-authenticate")
        )));
        assert!(effects.iter().any(|effect| matches!(
            effect,
            HarnessEffect::TurnCompleted {
                local_input_id,
                status: HarnessTurnStatus::Failed,
            } if local_input_id == "auth-input"
        )));
    }

    #[test]
    fn claude_api_retry_accepts_fractional_retry_delay_ms() {
        let mut adapter = ClaudeManagedAdapter::new(HarnessAdapterContext {
            session_id: 7,
            thread_id: 11,
            workspace: "fixture-workspace".to_owned(),
            native_session_id: Some("fixture-session".to_owned()),
            controls: Default::default(),
        });

        let effects = adapter
            .observe_native(NativeRecord {
                provider_key: "claude",
                payload: br#"{"type":"system","subtype":"api_retry","attempt":1,"max_retries":10,"retry_delay_ms":562.276368885656,"error_status":401,"error":"authentication_failed","session_id":"fixture-session","uuid":"retry-1"}
"#
                .to_vec(),
            })
            .unwrap();

        assert!(effects.iter().any(|effect| matches!(
            effect,
            HarnessEffect::Retry {
                message,
                delay_ms: Some(562),
            } if message == "authentication_failed"
        )));
    }

    #[test]
    fn claude_stream_contract_fixtures_cover_native_record_families_losslessly() {
        let basic = parse_claude_stream_json_lines(BASIC_TURN_FIXTURE).unwrap();
        let tools = parse_claude_stream_json_lines(TOOLS_HOOKS_LIMITS_FIXTURE).unwrap();
        let results = parse_claude_stream_json_lines(DEFERRED_AND_FAILED_RESULTS_FIXTURE).unwrap();

        assert_eq!(basic.len(), BASIC_TURN_FIXTURE.lines().count());
        assert_eq!(tools.len(), TOOLS_HOOKS_LIMITS_FIXTURE.lines().count());
        assert_eq!(
            results.len(),
            DEFERRED_AND_FAILED_RESULTS_FIXTURE.lines().count()
        );
        assert_eq!(basic[0].raw_json["subtype"], "hook_started");
        assert_eq!(basic[1].raw_json["subtype"], "init");
        assert_eq!(basic[1].raw_json["mcp_servers"][0]["name"], "fixture-mcp");
        assert!(basic.iter().any(|event| event.raw_json["isReplay"] == true));
        assert!(basic.iter().any(|event| {
            event.raw_json["type"] == "assistant"
                && event.raw_json["message"]["content"][0]["text"] == "Fixture complete."
        }));
        assert!(basic
            .iter()
            .any(|event| event.kind == ClaudeProviderEventKind::Unknown));
        assert!(tools
            .iter()
            .any(|event| { event.raw_json["message"]["content"][0]["type"] == "tool_result" }));
        assert!(tools
            .iter()
            .any(|event| event.raw_json["subtype"] == "hook_response"));
        assert!(tools
            .iter()
            .any(|event| event.raw_json["subtype"] == "api_retry"));
        assert!(tools
            .iter()
            .any(|event| event.raw_json["type"] == "rate_limit_event"));
        assert!(results
            .iter()
            .any(|event| event.raw_json["tool_use_result"]["type"] == "tool_deferred"));
        assert!(results.iter().any(|event| {
            event.raw_json["type"] == "result" && event.raw_json["is_error"] == true
        }));
        assert!(results
            .iter()
            .any(|event| event.raw_json["subtype"] == "interrupted"));
    }

    #[test]
    fn claude_fixture_classifies_native_lifecycle_and_output_records() {
        let basic = parse_claude_stream_json_lines(BASIC_TURN_FIXTURE).unwrap();
        let tools = parse_claude_stream_json_lines(TOOLS_HOOKS_LIMITS_FIXTURE).unwrap();
        let results = parse_claude_stream_json_lines(DEFERRED_AND_FAILED_RESULTS_FIXTURE).unwrap();

        let init = basic
            .iter()
            .find(|event| event.raw_json["subtype"] == "init")
            .unwrap();
        assert!(matches!(
            init.lifecycle_signal(),
            Some(ClaudeLifecycleSignal::Initialized(ClaudeInitMetadata {
                ref session_id,
                ref model,
                ref capabilities,
            })) if session_id == "session_fixture_basic"
                && model.as_deref() == Some("claude-sonnet-fixture")
                && capabilities == &["streaming"]
        ));

        let rate_limit = tools
            .iter()
            .find(|event| event.raw_json["type"] == "rate_limit_event")
            .unwrap();
        let api_retry = tools
            .iter()
            .find(|event| event.raw_json["subtype"] == "api_retry")
            .unwrap();
        let deferred = results
            .iter()
            .find(|event| event.raw_json["tool_use_result"]["type"] == "tool_deferred")
            .unwrap();
        let final_assistant = basic
            .iter()
            .find(|event| event.kind == ClaudeProviderEventKind::AssistantMessage)
            .unwrap();
        let unknown = parse_claude_stream_json_lines(
            r#"{"type":"future_record","session_id":"future-session","future_field":42}"#,
        )
        .unwrap()
        .pop()
        .unwrap();

        assert_eq!(rate_limit.kind, ClaudeProviderEventKind::RateLimit);
        assert_eq!(api_retry.kind, ClaudeProviderEventKind::ApiRetry);
        assert_eq!(deferred.result_status(), Some(ClaudeResultStatus::Deferred));
        assert_eq!(
            final_assistant.content_delta.as_deref(),
            Some("Fixture complete.")
        );
        assert_eq!(unknown.raw_json["future_field"], 42);
    }

    #[test]
    fn claude_fixture_non_item_records_use_stable_event_identity_only() {
        let input = format!("{BASIC_TURN_FIXTURE}\n{TOOLS_HOOKS_LIMITS_FIXTURE}");
        let events = parse_claude_stream_json_lines(&input).unwrap();

        for event in events.iter().filter(|event| {
            matches!(
                event.kind,
                ClaudeProviderEventKind::Result
                    | ClaudeProviderEventKind::ApiRetry
                    | ClaudeProviderEventKind::RateLimit
                    | ClaudeProviderEventKind::Hook
                    | ClaudeProviderEventKind::Unknown
            )
        }) {
            let canonical = event
                .clone()
                .into_provider_event_draft(ProviderEventContext {
                    workspace_id: None,
                    chat_thread_id: None,
                    process_id: None,
                    occurred_at_ms: 1,
                    schema_version: 1,
                    adapter_version: "test".to_owned(),
                });
            assert!(canonical.provider_item_id.is_none(), "{:?}", event.kind);
            assert!(canonical.provider_event_id.is_some(), "{:?}", event.kind);
        }

        let first = parse_claude_stream_json_lines(
            r#"{"type":"future_record","session_id":"s1","future_field":42}"#,
        )
        .unwrap()
        .pop()
        .unwrap();
        let second = parse_claude_stream_json_lines(
            r#"{"type":"future_record","session_id":"s1","future_field":42}"#,
        )
        .unwrap()
        .pop()
        .unwrap();
        assert_eq!(first.provider_event_id, second.provider_event_id);
    }

    #[test]
    fn claude_fixture_adapter_emits_lossless_common_effects_for_every_record() {
        let mut adapter = ClaudeManagedAdapter::new(HarnessAdapterContext {
            session_id: 7,
            thread_id: 11,
            workspace: "fixture-workspace".to_owned(),
            native_session_id: None,
            controls: Default::default(),
        });
        adapter
            .encode_input(HarnessInput {
                local_input_id: "fixture-input".to_owned(),
                content: "Summarize the fixture.".to_owned(),
                visible_content: None,
                kind: crate::archcar::protocol::ArchcarInputKind::User,
                delivery: crate::archcar::protocol::ArchcarInputDelivery::Auto,
            })
            .unwrap();

        let mut provider_event_count = 0;
        let mut all_effects = Vec::<HarnessEffect>::new();
        for line in BASIC_TURN_FIXTURE
            .lines()
            .chain(TOOLS_HOOKS_LIMITS_FIXTURE.lines())
            .chain(DEFERRED_AND_FAILED_RESULTS_FIXTURE.lines())
        {
            let effects = adapter
                .observe_native(NativeRecord {
                    provider_key: CLAUDE_PROVIDER_NAME,
                    payload: format!("{line}\n").into_bytes(),
                })
                .unwrap();
            provider_event_count += effects
                .iter()
                .filter(|effect| matches!(effect, HarnessEffect::ProviderEvent(_)))
                .count();
            all_effects.extend(effects);
        }

        assert_eq!(
            provider_event_count,
            BASIC_TURN_FIXTURE.lines().count()
                + TOOLS_HOOKS_LIMITS_FIXTURE.lines().count()
                + DEFERRED_AND_FAILED_RESULTS_FIXTURE.lines().count()
        );
        assert!(all_effects.iter().any(|effect| matches!(
            effect,
            HarnessEffect::CapabilitiesObserved(capabilities)
                if capabilities == &["streaming"]
        )));
        assert!(all_effects.iter().any(|effect| matches!(
            effect,
            HarnessEffect::Retry {
                delay_ms: Some(250),
                ..
            }
        )));
        assert!(all_effects
            .iter()
            .any(|effect| matches!(effect, HarnessEffect::RateLimited { .. })));
    }

    #[test]
    fn claude_fixture_same_text_replay_does_not_acknowledge_inactive_pending_input() {
        let mut adapter = ClaudeManagedAdapter::new(HarnessAdapterContext {
            session_id: 7,
            thread_id: 11,
            workspace: "fixture-workspace".to_owned(),
            native_session_id: None,
            controls: Default::default(),
        });
        adapter
            .encode_input(HarnessInput {
                local_input_id: "current-input".to_owned(),
                content: "Current prompt".to_owned(),
                visible_content: None,
                kind: crate::archcar::protocol::ArchcarInputKind::User,
                delivery: crate::archcar::protocol::ArchcarInputDelivery::Auto,
            })
            .unwrap();

        let replay = adapter
            .observe_native(NativeRecord {
                provider_key: CLAUDE_PROVIDER_NAME,
                payload: br#"{"type":"user","session_id":"s1","isReplay":true,"message":{"role":"user","content":[{"type":"text","text":"Historic prompt"}]}}
"#
                .to_vec(),
            })
            .unwrap();
        assert!(!replay.iter().any(|effect| matches!(
            effect,
            HarnessEffect::InputAcknowledged { .. } | HarnessEffect::TurnStarted { .. }
        )));

        let same_text_replay = adapter
            .observe_native(NativeRecord {
                provider_key: CLAUDE_PROVIDER_NAME,
                payload: br#"{"type":"user","session_id":"s1","isReplay":true,"message":{"role":"user","content":[{"type":"text","text":"Current prompt"}]}}
"#
                .to_vec(),
            })
            .unwrap();
        assert!(!same_text_replay.iter().any(|effect| matches!(
            effect,
            HarnessEffect::InputAcknowledged { .. } | HarnessEffect::TurnStarted { .. }
        )));

        let start = adapter
            .observe_native(NativeRecord {
                provider_key: CLAUDE_PROVIDER_NAME,
                payload: br#"{"type":"stream_event","session_id":"s1","event":{"type":"message_start","message":{"id":"m1"}}}
"#
                .to_vec(),
            })
            .unwrap();
        assert!(start.iter().any(|effect| matches!(
            effect,
            HarnessEffect::TurnStarted { local_input_id } if local_input_id == "current-input"
        )));
    }

    #[test]
    fn claude_fixture_mixed_final_snapshot_emits_assistant_and_reasoning_events() {
        let mut adapter = ClaudeManagedAdapter::new(HarnessAdapterContext {
            session_id: 7,
            thread_id: 11,
            workspace: "fixture-workspace".to_owned(),
            native_session_id: None,
            controls: Default::default(),
        });
        let raw = json!({
            "type": "assistant",
            "session_id": "s1",
            "uuid": "mixed-final-1",
            "message": {
                "id": "m1",
                "role": "assistant",
                "content": [
                    {"type": "thinking", "thinking": "Private reasoning"},
                    {"type": "text", "text": "Public answer"}
                ]
            }
        });
        let parsed = parse_claude_stream_json_lines(&format!("{raw}\n"))
            .unwrap()
            .pop()
            .unwrap();
        assert_eq!(parsed.kind, ClaudeProviderEventKind::AssistantMessage);
        assert_eq!(parsed.content_delta.as_deref(), Some("Public answer"));
        assert_eq!(parsed.reasoning_blocks.len(), 1);
        assert_eq!(parsed.reasoning_blocks[0].thinking, "Private reasoning");

        let effects = adapter
            .observe_native(NativeRecord {
                provider_key: CLAUDE_PROVIDER_NAME,
                payload: format!("{raw}\n").into_bytes(),
            })
            .unwrap();
        let events = effects
            .iter()
            .filter_map(|effect| match effect {
                HarnessEffect::ProviderEvent(event) => Some(event),
                _ => None,
            })
            .collect::<Vec<_>>();
        let assistant = events
            .iter()
            .find(|event| event.kind == ProviderEventKind::AssistantOutput)
            .unwrap();
        let reasoning = events
            .iter()
            .find(|event| event.kind == ProviderEventKind::PlanningReasoning)
            .unwrap();

        assert_eq!(assistant.normalized_payload["body"], "Public answer");
        assert_eq!(reasoning.normalized_payload["body"], "Private reasoning");
        assert_ne!(assistant.provider_item_id, reasoning.provider_item_id);
        assert_eq!(assistant.raw_json, raw);
        assert_eq!(reasoning.raw_json, raw);
    }

    #[test]
    fn claude_fixture_replay_acknowledges_matching_active_input() {
        let mut adapter = ClaudeManagedAdapter::new(HarnessAdapterContext {
            session_id: 7,
            thread_id: 11,
            workspace: "fixture-workspace".to_owned(),
            native_session_id: None,
            controls: Default::default(),
        });
        adapter
            .encode_input(HarnessInput {
                local_input_id: "active-input".to_owned(),
                content: "Active prompt".to_owned(),
                visible_content: None,
                kind: crate::archcar::protocol::ArchcarInputKind::User,
                delivery: crate::archcar::protocol::ArchcarInputDelivery::Auto,
            })
            .unwrap();
        adapter
            .observe_native(NativeRecord {
                provider_key: CLAUDE_PROVIDER_NAME,
                payload: br#"{"type":"stream_event","session_id":"s1","event":{"type":"message_start","message":{"id":"m1"}}}
"#
                .to_vec(),
            })
            .unwrap();

        let replay = adapter
            .observe_native(NativeRecord {
                provider_key: CLAUDE_PROVIDER_NAME,
                payload: br#"{"type":"user","session_id":"s1","isReplay":true,"message":{"role":"user","content":[{"type":"text","text":"Active prompt"}]}}
"#
                .to_vec(),
            })
            .unwrap();

        assert!(replay.iter().any(|effect| matches!(
            effect,
            HarnessEffect::InputAcknowledged { local_input_id }
                if local_input_id == "active-input"
        )));
        assert!(!replay
            .iter()
            .any(|effect| matches!(effect, HarnessEffect::TurnStarted { .. })));
    }

    /// Claude takes a message sent during a turn in at that turn's next tool
    /// boundary, echoing it inside the turn, and one `result` answers both.
    /// Left queued, the message would hold back `Ready` for a turn of its own
    /// that never comes.
    #[test]
    fn claude_input_echoed_inside_the_open_turn_finishes_with_it() {
        let mut adapter = ClaudeManagedAdapter::new(HarnessAdapterContext {
            session_id: 7,
            thread_id: 11,
            workspace: "fixture-workspace".to_owned(),
            native_session_id: None,
            controls: Default::default(),
        });
        adapter.note_transport_started();
        for (local_input_id, content, delivery) in [
            (
                "turn-input",
                "Run the tests",
                crate::archcar::protocol::ArchcarInputDelivery::Auto,
            ),
            (
                "immediate-input",
                "Also run clippy",
                crate::archcar::protocol::ArchcarInputDelivery::Immediate,
            ),
        ] {
            adapter
                .encode_input(HarnessInput {
                    local_input_id: local_input_id.to_owned(),
                    content: content.to_owned(),
                    visible_content: None,
                    kind: crate::archcar::protocol::ArchcarInputKind::User,
                    delivery,
                })
                .unwrap();
        }
        let observe = |adapter: &mut ClaudeManagedAdapter, line: &str| {
            adapter
                .observe_native(NativeRecord {
                    provider_key: CLAUDE_PROVIDER_NAME,
                    payload: format!("{line}\n").into_bytes(),
                })
                .unwrap()
        };
        observe(
            &mut adapter,
            r#"{"type":"user","session_id":"s1","isReplay":true,"message":{"role":"user","content":[{"type":"text","text":"Run the tests"}]}}"#,
        );

        let merged = observe(
            &mut adapter,
            r#"{"type":"user","session_id":"s1","isReplay":true,"message":{"role":"user","content":[{"type":"text","text":"Also run clippy"}]}}"#,
        );
        assert!(merged.iter().any(|effect| matches!(
            effect,
            HarnessEffect::InputAcknowledged { local_input_id } if local_input_id == "immediate-input"
        )));
        assert!(!merged
            .iter()
            .any(|effect| matches!(effect, HarnessEffect::TurnStarted { .. })));

        let finished = observe(
            &mut adapter,
            r#"{"type":"result","subtype":"success","session_id":"s1","uuid":"r1","result":"done"}"#,
        );
        assert!(finished.iter().any(|effect| matches!(
            effect,
            HarnessEffect::TurnCompleted { local_input_id, .. } if local_input_id == "turn-input"
        )));
        assert!(finished
            .iter()
            .any(|effect| matches!(effect, HarnessEffect::Ready)));
        assert!(adapter.tracker.ready());
    }

    #[test]
    fn claude_replayed_user_event_uses_visible_input_body() {
        let mut adapter = ClaudeManagedAdapter::new(HarnessAdapterContext {
            session_id: 7,
            thread_id: 11,
            workspace: "fixture-workspace".to_owned(),
            native_session_id: None,
            controls: Default::default(),
        });
        adapter
            .observe_native(NativeRecord {
                provider_key: CLAUDE_PROVIDER_NAME,
                payload: br#"{"type":"system","subtype":"init","session_id":"s1","model":"claude-test","capabilities":[]}
"#
                .to_vec(),
            })
            .unwrap();
        adapter
            .encode_input(HarnessInput {
                local_input_id: "active-input".to_owned(),
                content:
                    "what's up?\n\n<archductor_hidden_instruction>secret</archductor_hidden_instruction>"
                        .to_owned(),
                visible_content: Some("what's up?".to_owned()),
                kind: crate::archcar::protocol::ArchcarInputKind::User,
                delivery: crate::archcar::protocol::ArchcarInputDelivery::Auto,
            })
            .unwrap();

        let replay = adapter
            .observe_native(NativeRecord {
                provider_key: CLAUDE_PROVIDER_NAME,
                payload: br#"{"type":"user","session_id":"s1","isReplay":true,"message":{"role":"user","content":[{"type":"text","text":"what's up?\n\n<archductor_hidden_instruction>secret</archductor_hidden_instruction>"}]}}
"#
                .to_vec(),
            })
            .unwrap();
        let user_event = replay
            .iter()
            .find_map(|effect| match effect {
                HarnessEffect::ProviderEvent(event)
                    if event.kind == ProviderEventKind::UserInput =>
                {
                    Some(event)
                }
                _ => None,
            })
            .unwrap();

        assert_eq!(user_event.normalized_payload["body"], "what's up?");
    }

    #[test]
    fn claude_fixture_terminal_rate_limit_finishes_active_turn_once() {
        let mut adapter = ClaudeManagedAdapter::new(HarnessAdapterContext {
            session_id: 7,
            thread_id: 11,
            workspace: "fixture-workspace".to_owned(),
            native_session_id: None,
            controls: Default::default(),
        });
        adapter.tracker.initialized = true;
        adapter
            .encode_input(HarnessInput {
                local_input_id: "limited-input".to_owned(),
                content: "Trigger limit".to_owned(),
                visible_content: None,
                kind: crate::archcar::protocol::ArchcarInputKind::User,
                delivery: crate::archcar::protocol::ArchcarInputDelivery::Auto,
            })
            .unwrap();
        adapter
            .observe_native(NativeRecord {
                provider_key: CLAUDE_PROVIDER_NAME,
                payload: br#"{"type":"stream_event","session_id":"s1","event":{"type":"message_start","message":{"id":"m1"}}}
"#
                .to_vec(),
            })
            .unwrap();

        let effects = adapter
            .observe_native(NativeRecord {
                provider_key: CLAUDE_PROVIDER_NAME,
                payload: br#"{"type":"rate_limit_event","session_id":"s1","rate_limit_info":{"status":"rejected","rateLimitType":"five_hour"}}
"#
                .to_vec(),
            })
            .unwrap();

        let completed = effects.iter().position(|effect| {
            matches!(
                effect,
                HarnessEffect::TurnCompleted {
                    local_input_id,
                    status: HarnessTurnStatus::Failed,
                } if local_input_id == "limited-input"
            )
        });
        let stopped = effects
            .iter()
            .position(|effect| matches!(effect, HarnessEffect::TurnStopped(_)));
        assert!(stopped.is_some() && stopped < completed);
        assert!(effects
            .iter()
            .any(|effect| matches!(effect, HarnessEffect::Ready)));
    }

    #[test]
    fn a_refused_turn_says_why_before_it_completes_and_the_result_adds_nothing_vaguer() {
        let mut adapter = ClaudeManagedAdapter::new(HarnessAdapterContext {
            session_id: 7,
            thread_id: 11,
            workspace: "fixture-workspace".to_owned(),
            native_session_id: None,
            controls: Default::default(),
        });
        adapter.tracker.initialized = true;
        let mut observe = |payload: &str| {
            adapter
                .observe_native(NativeRecord {
                    provider_key: CLAUDE_PROVIDER_NAME,
                    payload: format!("{payload}\n").into_bytes(),
                })
                .unwrap()
        };
        let stops = |effects: &[HarnessEffect]| {
            effects
                .iter()
                .filter_map(|effect| match effect {
                    HarnessEffect::TurnStopped(stop) => Some(stop.clone()),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        let refused = observe(
            r#"{"type":"rate_limit_event","session_id":"s1","uuid":"r1","rate_limit_info":{"status":"rejected","rateLimitType":"five_hour","resetsAt":1795406400}}"#,
        );
        assert_eq!(stops(&refused).len(), 1);

        // A 429 alone would be unclear; after the refusal it is that limit.
        let result = observe(
            r#"{"type":"result","subtype":"success","is_error":true,"api_error_status":429,"error":"rate_limit","result":"limit","session_id":"s1","uuid":"r2"}"#,
        );
        let stop = stops(&result).remove(0);
        assert_eq!(stop.cause, crate::turn_stop::TurnStopCause::UsageLimit);
        assert_eq!(stop.resets_at, Some(1_795_406_400));
        assert_eq!(stop.shapes.len(), 2);

        // A turn that ends well after all was not stopped.
        observe(
            r#"{"type":"rate_limit_event","session_id":"s1","uuid":"r5","rate_limit_info":{"status":"rejected","rateLimitType":"five_hour"}}"#,
        );
        assert!(observe(
            r#"{"type":"result","subtype":"success","is_error":false,"result":"ok","session_id":"s1","uuid":"r6"}"#,
        )
        .iter()
        .any(|effect| matches!(effect, HarnessEffect::TurnStopLifted)));

        // The reason belonged to that turn only.
        let later = observe(
            r#"{"type":"result","subtype":"success","is_error":true,"api_error_status":429,"error":"rate_limit","result":"limit","session_id":"s1","uuid":"r3"}"#,
        );
        assert_eq!(
            stops(&later).remove(0).cause,
            crate::turn_stop::TurnStopCause::Unclear
        );
        assert!(stops(&observe(
            r#"{"type":"result","subtype":"success","is_error":false,"result":"ok","session_id":"s1","uuid":"r4"}"#,
        ))
        .is_empty());
    }

    #[test]
    fn a_result_reports_usage_before_the_turn_ends() {
        let reports = |resumed: Option<&str>| {
            let mut adapter = ClaudeManagedAdapter::new(HarnessAdapterContext {
                session_id: 7,
                thread_id: 11,
                workspace: "fixture-workspace".to_owned(),
                native_session_id: resumed.map(str::to_owned),
                controls: Default::default(),
            });
            adapter.tracker.initialized = true;
            adapter
                .encode_input(HarnessInput {
                    local_input_id: "i1".to_owned(),
                    content: "hello".to_owned(),
                    visible_content: None,
                    kind: crate::archcar::protocol::ArchcarInputKind::User,
                    delivery: crate::archcar::protocol::ArchcarInputDelivery::Auto,
                })
                .unwrap();
            let effects = adapter
                .observe_native(NativeRecord {
                    provider_key: CLAUDE_PROVIDER_NAME,
                    payload: br#"{"type":"system","subtype":"init","session_id":"s1","model":"fixture"}
{"type":"result","subtype":"success","is_error":false,"result":"ok","session_id":"s1","uuid":"r1","usage":{"input_tokens":2,"output_tokens":1},"modelUsage":{"fixture":{"inputTokens":50,"outputTokens":5,"costUSD":0.5}}}
"#
                    .to_vec(),
                })
                .unwrap();
            let usage = effects
                .iter()
                .position(|effect| matches!(effect, HarnessEffect::UsageReported(_)))
                .expect("usage is reported");
            let ended = effects
                .iter()
                .position(|effect| matches!(effect, HarnessEffect::TurnCompleted { .. }))
                .expect("the turn ends");
            assert!(usage < ended);
            // The model is known before anything the turn measures.
            let measured = effects.iter().find_map(|effect| match effect {
                HarnessEffect::ContextMeasured(fill) => Some(fill.clone()),
                _ => None,
            });
            assert_eq!(measured, Some(claude_model("fixture")));
            match &effects[usage] {
                HarnessEffect::UsageReported(report) => report.clone(),
                _ => unreachable!(),
            }
        };
        let new = reports(None);
        assert_eq!(new.conversation, "s1");
        assert_eq!(new.when_unknown, new.totals);
        assert_eq!(new.totals[0].tokens.input, 50);
        // Picked up where another process left off: the totals include turns
        // this one never saw.
        let resumed = reports(Some("s1"));
        assert_eq!(resumed.totals, new.totals);
        assert_eq!(resumed.when_unknown[0].tokens.input, 2);
        assert_eq!(resumed.when_unknown[0].model.as_deref(), Some("fixture"));
        // `/clear` in a resumed process: another conversation, all of it new.
        assert_eq!(reports(Some("s0")), new);
    }

    /// Feeds a refusal for one turn, then `after`, and returns the last stop.
    fn stop_after_refusal(next_input: bool, after: &[&str]) -> Option<TurnStop> {
        let mut adapter = ClaudeManagedAdapter::new(HarnessAdapterContext {
            session_id: 7,
            thread_id: 11,
            workspace: "fixture-workspace".to_owned(),
            native_session_id: None,
            controls: Default::default(),
        });
        adapter.tracker.initialized = true;
        let write = |adapter: &mut ClaudeManagedAdapter, id: &str| {
            adapter
                .encode_input(HarnessInput {
                    local_input_id: id.to_owned(),
                    content: id.to_owned(),
                    visible_content: None,
                    kind: crate::archcar::protocol::ArchcarInputKind::User,
                    delivery: crate::archcar::protocol::ArchcarInputDelivery::Auto,
                })
                .unwrap();
        };
        let observe = |adapter: &mut ClaudeManagedAdapter, payload: &str| {
            adapter
                .observe_native(NativeRecord {
                    provider_key: CLAUDE_PROVIDER_NAME,
                    payload: format!("{payload}\n").into_bytes(),
                })
                .unwrap()
        };
        write(&mut adapter, "refused");
        let refused = observe(
            &mut adapter,
            r#"{"type":"rate_limit_event","session_id":"s1","uuid":"r1","rate_limit_info":{"status":"rejected","rateLimitType":"five_hour","resetsAt":1795406400}}"#,
        );
        if next_input {
            write(&mut adapter, "next");
        }
        let mut last = refused.into_iter().find_map(|effect| match effect {
            HarnessEffect::TurnStopped(stop) => Some(stop),
            _ => None,
        });
        assert!(last.is_some());
        for payload in after {
            for effect in observe(&mut adapter, payload) {
                match effect {
                    HarnessEffect::TurnStopped(stop) => last = Some(stop),
                    HarnessEffect::TurnStopLifted => last = None,
                    _ => {}
                }
            }
        }
        last
    }

    const SERVER_ERROR: &str = r#"{"type":"result","subtype":"success","is_error":true,"api_error_status":500,"error":"server_error","result":"x","session_id":"s1","uuid":"e1"}"#;
    const TOO_MANY: &str = r#"{"type":"result","subtype":"success","is_error":true,"api_error_status":429,"error":"rate_limit","result":"x","session_id":"s1","uuid":"e2"}"#;
    const MESSAGE_START: &str = r#"{"type":"stream_event","session_id":"s1","event":{"type":"message_start","message":{"id":"m2"}}}"#;

    #[test]
    fn a_refusal_whose_result_never_came_does_not_explain_the_next_turn() {
        use crate::turn_stop::TurnStopCause::Unclear;
        // With and without a sign that the next turn began before it failed.
        for after in [
            &[MESSAGE_START, TOO_MANY][..],
            &[TOO_MANY][..],
            &[SERVER_ERROR][..],
        ] {
            let stop = stop_after_refusal(true, after).unwrap();
            assert_eq!((stop.cause, stop.resets_at), (Unclear, None), "{after:?}");
        }
    }

    #[test]
    fn only_a_429_result_confirms_the_refusal_before_it() {
        use crate::turn_stop::TurnStopCause::{Unclear, UsageLimit};
        let other = stop_after_refusal(false, &[SERVER_ERROR]).unwrap();
        assert_eq!((other.cause, other.resets_at), (Unclear, None));
        let same = stop_after_refusal(false, &[TOO_MANY]).unwrap();
        assert_eq!(
            (same.cause, same.resets_at),
            (UsageLimit, Some(1_795_406_400))
        );
    }

    #[test]
    fn a_429_that_names_another_reason_keeps_it() {
        use crate::turn_stop::TurnStopCause::{SignIn, SpendCap};
        for (error, cause) in [
            ("billing_error", SpendCap),
            ("authentication_failed", SignIn),
        ] {
            let stop =
                stop_after_refusal(false, &[&TOO_MANY.replace("rate_limit", error)]).unwrap();
            assert_eq!((stop.cause, stop.resets_at), (cause, None), "{error}");
        }
    }

    #[test]
    fn a_refused_turn_that_carried_on_is_not_a_limit_when_it_is_interrupted() {
        let interrupted = r#"{"type":"result","subtype":"interrupted","is_error":true,"session_id":"s1","uuid":"i1"}"#;
        assert_eq!(
            stop_after_refusal(false, &[MESSAGE_START, interrupted]),
            None
        );
        // Carrying on is enough: the person may kill it, and then no result comes.
        assert_eq!(stop_after_refusal(false, &[MESSAGE_START]), None);
        // A background sub-agent still talking says nothing about the chat.
        let child = MESSAGE_START.replace(
            r#""session_id":"s1","#,
            r#""session_id":"s1","parent_tool_use_id":"toolu_1","#,
        );
        assert!(stop_after_refusal(false, &[&child]).is_some());
    }

    /// Failure this guards: the person stopped the chat between the refusal and
    /// Claude's own end of the turn, and that ended the stop and its parking.
    #[test]
    fn stopping_a_refused_turn_leaves_the_limit_in_place() {
        let interrupted = r#"{"type":"result","subtype":"interrupted","is_error":true,"session_id":"s1","uuid":"i1"}"#;
        let stop = stop_after_refusal(false, &[interrupted]).unwrap();
        assert_eq!(stop.cause, crate::turn_stop::TurnStopCause::UsageLimit);
    }

    #[test]
    fn a_turn_refused_before_it_began_did_nothing() {
        let refused = stop_after_refusal(false, &[TOO_MANY]).unwrap();
        assert!(refused.nothing_done);
        // The refusal comes in the middle of a turn: work was done.
        let limit = r#"{"type":"rate_limit_event","session_id":"s1","uuid":"r2","rate_limit_info":{"status":"rejected","rateLimitType":"five_hour","resetsAt":1795406400}}"#;
        let midway = stop_after_refusal(true, &[MESSAGE_START, limit, TOO_MANY]).unwrap();
        assert_eq!(midway.cause, crate::turn_stop::TurnStopCause::UsageLimit);
        assert!(!midway.nothing_done);
        // Claude repeats the message before it asks the provider: no work yet.
        let echo = r#"{"type":"user","session_id":"s1","isReplay":true,"uuid":"u2","message":{"role":"user","content":[{"type":"text","text":"next"}]}}"#;
        let echoed = stop_after_refusal(true, &[echo, limit, TOO_MANY]).unwrap();
        assert!(echoed.nothing_done);
        // No message was waiting for an answer: nothing to send again.
        let own = stop_after_refusal(false, &[TOO_MANY, limit, TOO_MANY]).unwrap();
        assert!(!own.nothing_done);
    }

    /// Failure this guards: a refused message only went back to the queue when
    /// the limit and the failed result came in that order.
    #[test]
    fn a_limit_named_alone_or_after_the_result_did_nothing_either() {
        let limit = r#"{"type":"rate_limit_event","session_id":"s1","uuid":"r2","rate_limit_info":{"status":"rejected","rateLimitType":"five_hour","resetsAt":1795406400}}"#;
        let certain = |stop: &TurnStop| (stop.nothing_done, stop.not_begun);
        // Alone, the turn may still go on.
        let alone = stop_after_refusal(false, &[]).unwrap();
        assert_eq!(certain(&alone), (false, true));
        // "next" gets the bare result, and then the limit is named.
        let after = stop_after_refusal(true, &[TOO_MANY, limit]).unwrap();
        assert_eq!(after.cause, TurnStopCause::UsageLimit);
        assert_eq!(certain(&after), (true, false));
        // Not when the agent had begun, or another error ended the turn.
        for result in [
            &[MESSAGE_START, TOO_MANY, limit][..],
            &[SERVER_ERROR, limit],
        ] {
            let stop = stop_after_refusal(true, result).unwrap();
            assert_eq!(certain(&stop), (false, false), "{result:?}");
        }
    }

    #[test]
    fn a_refusal_does_not_join_a_429_of_a_turn_that_left_no_other_trace() {
        use crate::turn_stop::TurnStopCause::{Unclear, UsageLimit};
        let info: Value = serde_json::from_str(
            r#"{"type":"rate_limit_event","rate_limit_info":{"status":"rejected","rateLimitType":"five_hour"}}"#,
        )
        .unwrap();
        let failed = || claude_failed_result(&serde_json::from_str(TOO_MANY).unwrap());
        let now = Instant::now();
        let refusal = PendingRefusal {
            stop: claude_refusal(&info),
            at: now,
        };
        let soon = refusal
            .clone()
            .explain(failed(), true, now + Duration::from_secs(2));
        assert_eq!(soon.cause, UsageLimit);
        let late = refusal
            .clone()
            .explain(failed(), true, now + Duration::from_secs(60));
        assert_eq!(late.cause, Unclear);
        // Before the reset it is the same limit, however slow Claude was. The
        // chat's queue stays held and its session is not marked failed.
        let lasting = PendingRefusal {
            stop: TurnStop {
                resets_at: Some(crate::turn_stop::epoch_now() + 3600),
                ..refusal.stop
            },
            at: now,
        };
        let slow = lasting.explain(failed(), true, now + Duration::from_secs(60));
        assert_eq!(slow.cause, UsageLimit);

        // Claude opens each turn with `init`, also one it starts by itself.
        let init =
            r#"{"type":"system","subtype":"init","session_id":"s1","model":"m","uuid":"n1"}"#;
        let stop = stop_after_refusal(false, &[init, TOO_MANY]).unwrap();
        assert_eq!(stop.cause, Unclear);
    }

    #[test]
    fn a_result_that_succeeds_ends_the_stop() {
        let ok = r#"{"type":"result","subtype":"success","is_error":false,"result":"ok","session_id":"s1","uuid":"o1"}"#;
        assert_eq!(stop_after_refusal(false, &[ok]), None);
        // Also when the turn visibly carried on in between.
        assert_eq!(stop_after_refusal(false, &[MESSAGE_START, ok]), None);
        assert_eq!(stop_after_refusal(false, &[TOO_MANY, ok]), None);
    }

    #[test]
    fn claude_allowed_rate_limit_event_stays_hidden() {
        let mut adapter = ClaudeManagedAdapter::new(HarnessAdapterContext {
            session_id: 7,
            thread_id: 11,
            workspace: "fixture-workspace".to_owned(),
            native_session_id: None,
            controls: Default::default(),
        });

        let effects = adapter
            .observe_native(NativeRecord {
                provider_key: CLAUDE_PROVIDER_NAME,
                payload: br#"{"type":"rate_limit_event","session_id":"s1","rate_limit_info":{"status":"allowed","rateLimitType":"five_hour"}}
"#
                .to_vec(),
            })
            .unwrap();

        assert!(!effects
            .iter()
            .any(|effect| matches!(effect, HarnessEffect::RateLimited { .. })));
        assert!(!effects.iter().any(|effect| matches!(
            effect,
            HarnessEffect::ProviderEvent(event) if event.kind == ProviderEventKind::LimitFailure
        )));
    }

    /// `allowed_warning` means the request went through and the account is
    /// near a limit. Claude keeps streaming the same turn afterwards, so it
    /// must not end the turn: only the real `result` does.
    #[test]
    fn claude_allowed_warning_rate_limit_mid_turn_keeps_the_turn_running() {
        let mut adapter = ClaudeManagedAdapter::new(HarnessAdapterContext {
            session_id: 7,
            thread_id: 11,
            workspace: "fixture-workspace".to_owned(),
            native_session_id: None,
            controls: Default::default(),
        });
        adapter.tracker.initialized = true;
        adapter
            .encode_input(HarnessInput {
                local_input_id: "warned-input".to_owned(),
                content: "Keep working".to_owned(),
                visible_content: None,
                kind: crate::archcar::protocol::ArchcarInputKind::User,
                delivery: crate::archcar::protocol::ArchcarInputDelivery::Auto,
            })
            .unwrap();
        let mut observe = |line: &str| {
            adapter
                .observe_native(NativeRecord {
                    provider_key: CLAUDE_PROVIDER_NAME,
                    payload: format!("{line}\n").into_bytes(),
                })
                .unwrap()
        };
        let mut mid_turn = observe(
            r#"{"type":"stream_event","session_id":"s1","event":{"type":"message_start","message":{"id":"m1"}}}"#,
        );
        let warning = observe(
            r#"{"type":"rate_limit_event","session_id":"s1","uuid":"rl-warn","rate_limit_info":{"status":"allowed_warning","rateLimitType":"seven_day","utilization":0.89,"overageStatus":"rejected","isUsingOverage":false}}"#,
        );
        mid_turn.extend(warning.iter().cloned());
        mid_turn.extend(observe(
            r#"{"type":"stream_event","session_id":"s1","event":{"type":"content_block_start","index":0,"content_block":{"type":"thinking","thinking":""}}}"#,
        ));
        mid_turn.extend(observe(
            r#"{"type":"stream_event","session_id":"s1","event":{"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"still going"}}}"#,
        ));

        assert!(
            !mid_turn.iter().any(|effect| matches!(
                effect,
                HarnessEffect::TurnCompleted { .. }
                    | HarnessEffect::TurnSettled { .. }
                    | HarnessEffect::Fatal(_)
            )),
            "an allowed_warning rate limit must not end the turn: {mid_turn:?}"
        );
        // The warning is still shown, as a non-failing timeline event.
        assert!(warning.iter().any(|effect| matches!(
            effect,
            HarnessEffect::ProviderEvent(event)
                if event.kind == ProviderEventKind::LimitFailure
                    && event.phase != ProviderEventPhase::Failed
        )));

        let finished = observe(
            r#"{"type":"result","subtype":"success","session_id":"s1","uuid":"r-warned","result":"done","duration_ms":5000}"#,
        );
        let completions: Vec<_> = finished
            .iter()
            .filter_map(|effect| match effect {
                HarnessEffect::TurnCompleted {
                    local_input_id,
                    status,
                } => Some((local_input_id.as_str(), *status)),
                _ => None,
            })
            .collect();
        assert_eq!(
            completions,
            vec![("warned-input", HarnessTurnStatus::Success)]
        );
    }

    #[test]
    fn claude_fixture_reasoning_stream_projects_one_canonical_reasoning_item() {
        let native = r#"{"type":"stream_event","session_id":"s1","event":{"type":"message_start","message":{"id":"m1"}}}
{"type":"stream_event","session_id":"s1","event":{"type":"content_block_start","index":1,"content_block":{"type":"thinking","thinking":""}}}
{"type":"stream_event","session_id":"s1","event":{"type":"content_block_delta","index":1,"delta":{"type":"thinking_delta","thinking":"Consider this"}}}
{"type":"stream_event","session_id":"s1","event":{"type":"content_block_stop","index":1}}"#;
        let events = parse_claude_stream_json_lines(native).unwrap();
        let reasoning = events
            .into_iter()
            .skip(1)
            .map(|event| {
                event.into_provider_event_draft(ProviderEventContext {
                    workspace_id: None,
                    chat_thread_id: None,
                    process_id: None,
                    occurred_at_ms: 1,
                    schema_version: 1,
                    adapter_version: "test".to_owned(),
                })
            })
            .collect::<Vec<_>>();

        assert!(reasoning
            .iter()
            .all(|event| event.kind == ProviderEventKind::PlanningReasoning));
        assert_eq!(reasoning[0].phase, ProviderEventPhase::Started);
        assert_eq!(reasoning[1].phase, ProviderEventPhase::Delta);
        assert_eq!(reasoning[2].phase, ProviderEventPhase::Completed);
        assert!(reasoning
            .windows(2)
            .all(|pair| pair[0].provider_item_id == pair[1].provider_item_id));
    }

    #[test]
    fn claude_stream_contract_fixtures_have_required_native_field_shapes() {
        let basic = fixture_values("basic", BASIC_TURN_FIXTURE).unwrap();
        let tools = fixture_values("tools", TOOLS_HOOKS_LIMITS_FIXTURE).unwrap();
        let results = fixture_values("results", DEFERRED_AND_FAILED_RESULTS_FIXTURE).unwrap();

        validate_fixture_contract(&basic, &tools, &results).unwrap();

        let mut malformed_basic = basic.clone();
        let init = malformed_basic
            .iter_mut()
            .find(|record| record["subtype"] == "init")
            .unwrap();
        init["tools"] = Value::String("not-an-array".to_owned());
        assert!(validate_fixture_contract(&malformed_basic, &tools, &results).is_err());
    }

    #[test]
    fn claude_stream_contract_fixtures_drive_common_adapter_effects() {
        let mut adapter = ClaudeManagedAdapter::new(HarnessAdapterContext {
            session_id: 7,
            thread_id: 11,
            workspace: "fixture-workspace".to_owned(),
            native_session_id: None,
            controls: Default::default(),
        });
        adapter
            .encode_input(HarnessInput {
                local_input_id: "fixture-input".to_owned(),
                content: "fixture".to_owned(),
                visible_content: None,
                kind: crate::archcar::protocol::ArchcarInputKind::User,
                delivery: crate::archcar::protocol::ArchcarInputDelivery::Auto,
            })
            .unwrap();

        let effects = adapter
            .observe_native(NativeRecord {
                provider_key: "claude",
                payload: BASIC_TURN_FIXTURE.as_bytes().to_vec(),
            })
            .unwrap();

        assert!(effects.iter().any(|effect| matches!(
            effect,
            HarnessEffect::Initialized { native_session_id, .. }
                if native_session_id == "session_fixture_basic"
        )));
        assert!(effects.iter().any(|effect| matches!(
            effect,
            HarnessEffect::TurnStarted { local_input_id } if local_input_id == "fixture-input"
        )));
        assert!(effects.iter().any(|effect| matches!(
            effect,
            HarnessEffect::TurnCompleted { local_input_id, status: HarnessTurnStatus::Success }
                if local_input_id == "fixture-input"
        )));
        assert!(effects.iter().any(|effect| matches!(
            effect,
            HarnessEffect::ProviderEvent(event)
                if event.kind == ProviderEventKind::Unknown
                    && event.raw_json["type"] == "future_fixture_record"
        )));
        assert!(effects
            .iter()
            .any(|effect| matches!(effect, HarnessEffect::Ready)));

        let edge_effects = adapter
            .observe_native(NativeRecord {
                provider_key: "claude",
                payload: TOOLS_HOOKS_LIMITS_FIXTURE.as_bytes().to_vec(),
            })
            .unwrap();
        assert!(edge_effects.iter().any(|effect| matches!(
            effect,
            HarnessEffect::ProviderEvent(event)
                if event.raw_json["subtype"] == "hook_response"
        )));
        assert!(edge_effects.iter().any(|effect| matches!(
            effect,
            HarnessEffect::ProviderEvent(event)
                if event.raw_json["subtype"] == "api_retry"
        )));
        assert!(edge_effects.iter().any(|effect| matches!(
        effect,
        HarnessEffect::ProviderEvent(event)
            if event.raw_json["type"] == "rate_limit_event"
        )));
    }

    #[test]
    fn claude_turn_tracker_drives_readiness_and_exactly_once_completion() {
        let mut adapter = ClaudeManagedAdapter::new(HarnessAdapterContext {
            session_id: 7,
            thread_id: 11,
            workspace: "fixture-workspace".to_owned(),
            native_session_id: None,
            controls: Default::default(),
        });
        let init = br#"{"type":"system","subtype":"init","session_id":"s1","model":"claude-sonnet-fixture","capabilities":["streaming"]}
"#;
        let replayed_user = br#"{"type":"user","session_id":"s1","isReplay":true,"message":{"role":"user","content":[{"type":"text","text":"hello tracker"}]}}
"#;
        let success_result = br#"{"type":"result","subtype":"success","session_id":"s1","result":"done","duration_ms":1}
"#;

        assert!(!adapter.tracker.ready());
        let init_effects = adapter
            .observe_native(NativeRecord {
                provider_key: CLAUDE_PROVIDER_NAME,
                payload: init.to_vec(),
            })
            .unwrap();
        assert!(init_effects.iter().any(|effect| matches!(
            effect,
            HarnessEffect::Initialized { native_session_id, model }
                if native_session_id == "s1" && model.as_deref() == Some("claude-sonnet-fixture")
        )));
        assert!(init_effects.iter().any(|effect| matches!(
            effect,
            HarnessEffect::CapabilitiesObserved(capabilities) if capabilities == &["streaming"]
        )));
        assert!(init_effects
            .iter()
            .any(|effect| matches!(effect, HarnessEffect::Ready)));
        assert!(adapter.tracker.ready());

        adapter
            .encode_input(HarnessInput {
                local_input_id: "local-input-1".to_owned(),
                content: "hello tracker".to_owned(),
                visible_content: None,
                kind: crate::archcar::protocol::ArchcarInputKind::User,
                delivery: crate::archcar::protocol::ArchcarInputDelivery::Auto,
            })
            .unwrap();
        assert!(!adapter.tracker.ready());

        let replay_effects = adapter
            .observe_native(NativeRecord {
                provider_key: CLAUDE_PROVIDER_NAME,
                payload: replayed_user.to_vec(),
            })
            .unwrap();
        assert!(replay_effects.iter().any(|effect| matches!(
            effect,
            HarnessEffect::InputAcknowledged { local_input_id }
                if local_input_id == "local-input-1"
        )));
        assert!(replay_effects.iter().any(|effect| matches!(
            effect,
            HarnessEffect::TurnStarted { local_input_id } if local_input_id == "local-input-1"
        )));

        let result_effects = adapter
            .observe_native(NativeRecord {
                provider_key: CLAUDE_PROVIDER_NAME,
                payload: success_result.to_vec(),
            })
            .unwrap();
        assert!(result_effects.iter().any(|effect| matches!(
            effect,
            HarnessEffect::TurnCompleted {
                local_input_id,
                status: HarnessTurnStatus::Success,
            } if local_input_id == "local-input-1"
        )));
        assert!(result_effects
            .iter()
            .any(|effect| matches!(effect, HarnessEffect::Ready)));
        assert!(adapter.tracker.ready());

        let duplicate_effects = adapter
            .observe_native(NativeRecord {
                provider_key: CLAUDE_PROVIDER_NAME,
                payload: success_result.to_vec(),
            })
            .unwrap();
        assert!(
            duplicate_effects.is_empty(),
            "duplicate terminal result must not produce lifecycle or provider effects: {duplicate_effects:?}"
        );
    }

    #[test]
    fn claude_turn_tracker_allows_reused_result_payload_for_new_local_turn() {
        let mut adapter = ClaudeManagedAdapter::new(HarnessAdapterContext {
            session_id: 7,
            thread_id: 11,
            workspace: "fixture-workspace".to_owned(),
            native_session_id: None,
            controls: Default::default(),
        });
        adapter
            .observe_native(NativeRecord {
                provider_key: CLAUDE_PROVIDER_NAME,
                payload: br#"{"type":"system","subtype":"init","session_id":"s1","model":"claude-sonnet-fixture"}
"#
                .to_vec(),
            })
            .unwrap();
        let success_result = br#"{"type":"result","subtype":"success","session_id":"s1","result":"done","duration_ms":1}
"#;

        for (local_input_id, content) in [
            ("local-input-1", "first identical result"),
            ("local-input-2", "second identical result"),
        ] {
            adapter
                .encode_input(HarnessInput {
                    local_input_id: local_input_id.to_owned(),
                    content: content.to_owned(),
                    visible_content: None,
                    kind: crate::archcar::protocol::ArchcarInputKind::User,
                    delivery: crate::archcar::protocol::ArchcarInputDelivery::Auto,
                })
                .unwrap();
            let mut start_effects = Vec::new();
            adapter
                .tracker
                .note_provider_turn_started(&mut start_effects);

            let result_effects = adapter
                .observe_native(NativeRecord {
                    provider_key: CLAUDE_PROVIDER_NAME,
                    payload: success_result.to_vec(),
                })
                .unwrap();
            assert!(result_effects.iter().any(|effect| matches!(
                effect,
                HarnessEffect::TurnCompleted {
                    local_input_id: completed_id,
                    status: HarnessTurnStatus::Success,
                } if completed_id == local_input_id
            )));
            assert!(adapter.tracker.ready());
        }
    }

    #[test]
    fn launch_args_use_structured_stream_json_without_bare_mode() {
        let args = build_claude_stream_args(&ClaudeStreamLaunchConfig {
            persistent_input: false,
            ..ClaudeStreamLaunchConfig::default()
        });

        assert_eq!(
            args,
            vec![
                "-p",
                "--output-format",
                "stream-json",
                "--verbose",
                "--include-partial-messages",
            ]
        );
        assert!(!args.iter().any(|arg| arg == "--bare"));
        assert!(!args.iter().any(|arg| arg == "--input-format"));
    }

    #[test]
    fn persistent_streamed_input_adds_stream_json_input_format() {
        let args = build_claude_stream_args(&ClaudeStreamLaunchConfig {
            persistent_input: true,
            permission_prompt_tool: None,
            resume: Some("session-123".to_owned()),
            permission_mode: Some("plan".to_owned()),
            model: None,
            effort: Some("low".to_owned()),
            append_system_prompt: Some("Archductor context".to_owned()),
            replay_user_messages: false,
            settings_json: None,
        });

        assert_eq!(
            args,
            vec![
                "-p",
                "--output-format",
                "stream-json",
                "--verbose",
                "--include-partial-messages",
                "--input-format",
                "stream-json",
                "--resume",
                "session-123",
                "--permission-mode",
                "plan",
                "--effort",
                "low",
                "--append-system-prompt",
                "Archductor context",
            ]
        );
        assert!(!args.iter().any(|arg| arg == "--bare"));
    }

    #[test]
    fn capability_discovery_uses_contract_baseline_and_observed_init_values() {
        assert_eq!(
            CLAUDE_MANAGED_HARNESS_DESCRIPTOR.core_features,
            CORE_HARNESS_FEATURES
        );
        let init = parse_claude_stream_json_lines(
            r#"{"type":"system","subtype":"init","session_id":"s1","capabilities":["streaming","future-capability"]}"#,
        )
        .unwrap()
        .pop()
        .unwrap();
        assert!(matches!(
            init.lifecycle_signal(),
            Some(ClaudeLifecycleSignal::Initialized(ClaudeInitMetadata {
                capabilities,
                ..
            })) if capabilities == ["streaming", "future-capability"]
        ));
    }

    #[test]
    fn parses_stream_json_lines_into_lossless_provider_event_drafts() {
        let input = r#"{"type":"system","subtype":"init","session_id":"s1","cwd":"/repo","tools":["Read","Bash"]}
{"type":"stream_event","uuid":"u1","session_id":"s1","event":{"type":"message_start","message":{"id":"msg_1","role":"assistant","usage":{"input_tokens":7}}}}
{"type":"stream_event","uuid":"u2","session_id":"s1","event":{"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}}
{"type":"stream_event","uuid":"u3","session_id":"s1","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Hello"}}}
{"type":"stream_event","uuid":"u4","session_id":"s1","event":{"type":"content_block_start","index":1,"content_block":{"type":"tool_use","id":"tool_1","name":"Bash","input":{}}}}
{"type":"stream_event","uuid":"u5","session_id":"s1","event":{"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":"{\"command\":\"cargo test\"}"}}}
{"type":"stream_event","uuid":"u6","session_id":"s1","event":{"type":"content_block_stop","index":1}}
{"type":"assistant","session_id":"s1","parent_tool_use_id":null,"message":{"id":"msg_1","role":"assistant","content":[{"type":"text","text":"Hello"},{"type":"tool_use","id":"tool_1","name":"Bash","input":{"command":"cargo test"}}],"usage":{"output_tokens":3}}}
{"type":"result","subtype":"success","session_id":"s1","result":"done","total_cost_usd":0.01,"duration_ms":2500,"usage":{"input_tokens":7,"output_tokens":3}}
{"type":"new_future_type","session_id":"s1","value":42}"#;

        let events = parse_claude_stream_json_lines(input).unwrap();

        assert_eq!(events.len(), 10);
        assert_eq!(events[0].kind, ClaudeProviderEventKind::Initialization);
        assert_eq!(events[1].kind, ClaudeProviderEventKind::MessageStart);
        assert_eq!(events[3].kind, ClaudeProviderEventKind::ContentBlockDelta);
        assert_eq!(events[4].kind, ClaudeProviderEventKind::ToolUse);
        assert_eq!(events[5].kind, ClaudeProviderEventKind::ToolInputDelta);
        assert_eq!(events[7].kind, ClaudeProviderEventKind::AssistantMessage);
        assert_eq!(events[8].kind, ClaudeProviderEventKind::Result);
        assert_eq!(events[9].kind, ClaudeProviderEventKind::Unknown);
        assert_eq!(events[7].provider_message_id.as_deref(), Some("msg_1"));
        assert_eq!(events[4].provider_tool_use_id.as_deref(), Some("tool_1"));
        assert_eq!(events[5].provider_tool_use_id.as_deref(), Some("tool_1"));
        assert_eq!(
            events[5].content_delta.as_deref(),
            Some(r#"{"command":"cargo test"}"#)
        );
        assert_eq!(events[8].usage.input_tokens, Some(7));
        assert_eq!(events[8].usage.output_tokens, Some(3));
        assert_eq!(events[8].cost_usd, Some(0.01));
        assert_eq!(events[9].raw_json["value"], 42);
    }

    #[test]
    fn parses_claude_message_delta_thinking_token_usage() {
        let events = parse_claude_stream_json_lines(
            r#"{"type":"stream_event","uuid":"u1","session_id":"s1","event":{"type":"message_delta","delta":{"stop_reason":"end_turn"},"usage":{"output_tokens":4,"output_tokens_details":{"thinking_tokens":17}}}}"#,
        )
        .unwrap();

        assert_eq!(events.len(), 1);
        assert_eq!(events[0].kind, ClaudeProviderEventKind::MessageDelta);
        assert_eq!(events[0].usage.output_tokens, Some(4));
        assert_eq!(events[0].usage.thinking_tokens, Some(17));

        let canonical = events[0].clone().into_provider_event_draft(
            crate::provider_events::ProviderEventContext {
                workspace_id: None,
                chat_thread_id: Some(7),
                process_id: Some(9),
                occurred_at_ms: 42,
                schema_version: 1,
                adapter_version: "claude-stream-json-test".to_owned(),
            },
        );
        assert_eq!(canonical.normalized_payload["usage"]["thinking_tokens"], 17);

        let direct = parse_claude_stream_json_lines(
            r#"{"type":"stream_event","event":{"type":"message_delta","usage":{"thinking_tokens":18}}}"#,
        )
        .unwrap();
        assert_eq!(direct[0].usage.thinking_tokens, Some(18));
    }

    #[test]
    fn canonical_conversion_keeps_tool_events_out_of_assistant_output() {
        let input = r#"{"type":"stream_event","uuid":"u4","session_id":"s1","event":{"type":"content_block_start","index":1,"content_block":{"type":"tool_use","id":"tool_1","name":"Bash","input":{}}}}
{"type":"stream_event","uuid":"u5","session_id":"s1","event":{"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":"{\"command\":\"cargo test\"}"}}}"#;
        let events = parse_claude_stream_json_lines(input).unwrap();

        let canonical = events[1].clone().into_provider_event_draft(
            crate::provider_events::ProviderEventContext {
                workspace_id: Some(1),
                chat_thread_id: Some(7),
                process_id: Some(9),
                occurred_at_ms: 42,
                schema_version: 1,
                adapter_version: "claude-stream-json-test".to_owned(),
            },
        );

        assert_eq!(
            canonical.kind,
            crate::provider_events::ProviderEventKind::CommandProcess
        );
        assert_eq!(canonical.provider_subtype.as_deref(), Some("command"));
        assert_eq!(
            canonical.phase,
            crate::provider_events::ProviderEventPhase::Delta
        );
        assert_eq!(canonical.provider_item_id.as_deref(), Some("tool_1"));
        assert_eq!(canonical.normalized_payload["tool_name"], "Bash");
        assert_eq!(
            canonical.normalized_payload["body"],
            r#"{"command":"cargo test"}"#
        );
    }

    #[test]
    fn canonical_conversion_maps_local_tool_names_to_action_kinds() {
        let cases = [
            (
                "Bash",
                r#"{"command":"cargo test"}"#,
                crate::provider_events::ProviderEventKind::CommandProcess,
                "command",
            ),
            (
                "Read",
                r#"{"file_path":"src/main.rs"}"#,
                crate::provider_events::ProviderEventKind::FileSystem,
                "read",
            ),
            (
                "Edit",
                r#"{"file_path":"src/main.rs","old_string":"a","new_string":"b"}"#,
                crate::provider_events::ProviderEventKind::FileSystem,
                "edit",
            ),
            (
                "MultiEdit",
                r#"{"file_path":"src/main.rs","edits":[]}"#,
                crate::provider_events::ProviderEventKind::FileSystem,
                "edit",
            ),
            (
                "Write",
                r#"{"file_path":"src/main.rs","content":"x"}"#,
                crate::provider_events::ProviderEventKind::FileSystem,
                "write",
            ),
        ];

        for (tool_name, input_json, expected_kind, expected_subtype) in cases {
            let input_value: serde_json::Value = serde_json::from_str(input_json).unwrap();
            let input = serde_json::json!({
                "type": "stream_event",
                "uuid": "u1",
                "session_id": "s1",
                "event": {
                    "type": "content_block_start",
                    "index": 1,
                    "content_block": {
                        "type": "tool_use",
                        "id": "tool_1",
                        "name": tool_name,
                        "input": input_value,
                    },
                },
            })
            .to_string();
            let events = parse_claude_stream_json_lines(&input).unwrap();
            let canonical = events[0].clone().into_provider_event_draft(
                crate::provider_events::ProviderEventContext {
                    workspace_id: Some(1),
                    chat_thread_id: Some(7),
                    process_id: Some(9),
                    occurred_at_ms: 42,
                    schema_version: 1,
                    adapter_version: "claude-stream-json-test".to_owned(),
                },
            );

            assert_eq!(canonical.kind, expected_kind, "{tool_name}");
            assert_eq!(
                canonical.provider_subtype.as_deref(),
                Some(expected_subtype),
                "{tool_name}"
            );
        }
    }

    #[test]
    fn canonical_conversion_renders_hook_event_details() {
        let events = parse_claude_stream_json_lines(
            r#"{"type":"hook_event","session_id":"s1","hook_event_name":"PreToolUse","tool_name":"Bash","tool_input":{"command":"cargo test"},"message":"approved by hook"}"#,
        )
        .unwrap();

        let canonical = events[0].clone().into_provider_event_draft(
            crate::provider_events::ProviderEventContext {
                workspace_id: Some(1),
                chat_thread_id: Some(7),
                process_id: Some(9),
                occurred_at_ms: 42,
                schema_version: 1,
                adapter_version: "claude-stream-json-test".to_owned(),
            },
        );

        assert_eq!(
            canonical.kind,
            crate::provider_events::ProviderEventKind::SkillPluginHook
        );
        assert_eq!(canonical.provider_subtype.as_deref(), Some("hook_event"));
        assert_eq!(canonical.normalized_payload["title"], "PreToolUse");
        assert_eq!(
            canonical.normalized_payload["body"],
            "Bash\napproved by hook\n{\n  \"command\": \"cargo test\"\n}"
        );
    }

    #[test]
    fn system_hook_events_render_real_sdk_details() {
        let events = parse_claude_stream_json_lines(
            r#"{"type":"system","subtype":"hook_event","session_id":"s1","hook_name":"PreToolUse","tool_name":"Bash","tool_input":{"command":"cargo test"},"output":"approved by hook"}"#,
        )
        .unwrap();

        let canonical = events[0].clone().into_provider_event_draft(
            crate::provider_events::ProviderEventContext {
                workspace_id: Some(1),
                chat_thread_id: Some(7),
                process_id: Some(9),
                occurred_at_ms: 42,
                schema_version: 1,
                adapter_version: "claude-stream-json-test".to_owned(),
            },
        );

        assert_eq!(events[0].kind, ClaudeProviderEventKind::Hook);
        assert_eq!(
            canonical.kind,
            crate::provider_events::ProviderEventKind::SkillPluginHook
        );
        assert_eq!(canonical.provider_subtype.as_deref(), Some("hook_event"));
        assert_eq!(canonical.normalized_payload["title"], "PreToolUse");
        assert_eq!(
            canonical.normalized_payload["body"],
            "Bash\napproved by hook\n{\n  \"command\": \"cargo test\"\n}"
        );
    }

    #[test]
    fn canonical_conversion_preserves_unknown_future_raw_json() {
        let events = parse_claude_stream_json_lines(
            r#"{"type":"new_future_type","session_id":"s1","value":42}"#,
        )
        .unwrap();

        let canonical = events[0].clone().into_provider_event_draft(
            crate::provider_events::ProviderEventContext {
                workspace_id: None,
                chat_thread_id: Some(7),
                process_id: None,
                occurred_at_ms: 42,
                schema_version: 1,
                adapter_version: "claude-stream-json-test".to_owned(),
            },
        );

        assert_eq!(
            canonical.kind,
            crate::provider_events::ProviderEventKind::Unknown
        );
        assert_eq!(canonical.raw_json["value"], 42);
    }

    const DEFERRED_TOOL_RESULT_FIXTURE: &str = r#"{"type":"result","subtype":"success","is_error":false,"stop_reason":"tool_deferred","terminal_reason":"tool_deferred","session_id":"deferred-session","uuid":"deferred-result","result":"","num_turns":1,"deferred_tool_use":{"id":"toolu_deferred","name":"Bash","input":{"command":"git log --oneline -10"}}}"#;

    #[test]
    fn claude_result_deferring_a_tool_is_not_reported_as_success() {
        let event = parse_claude_stream_json_lines(DEFERRED_TOOL_RESULT_FIXTURE)
            .unwrap()
            .pop()
            .unwrap();

        assert_eq!(event.kind, ClaudeProviderEventKind::Result);
        assert_eq!(event.result_status(), Some(ClaudeResultStatus::Deferred));
        assert!(matches!(
            event.lifecycle_signal(),
            Some(ClaudeLifecycleSignal::TurnFinished {
                status: ClaudeResultStatus::Deferred,
                ..
            })
        ));
    }

    #[test]
    fn claude_deferred_result_maps_to_deferred_turn_status() {
        let event = parse_claude_stream_json_lines(DEFERRED_TOOL_RESULT_FIXTURE)
            .unwrap()
            .pop()
            .unwrap();

        assert_eq!(
            claude_result_to_harness_status(event.result_status().unwrap()),
            HarnessTurnStatus::Deferred
        );
    }

    #[test]
    fn claude_plain_success_result_stays_success() {
        let event = parse_claude_stream_json_lines(
            r#"{"type":"result","subtype":"success","is_error":false,"stop_reason":"end_turn","session_id":"s","uuid":"r","result":"done"}"#,
        )
        .unwrap()
        .pop()
        .unwrap();

        assert_eq!(event.result_status(), Some(ClaudeResultStatus::Success));
    }
}
