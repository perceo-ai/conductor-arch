use std::path::PathBuf;

use anyhow::Result;

use crate::chat_store::ChatStore;
use crate::provider_events::{
    ProviderEventDraft, ProviderEventKind, ProviderEventRecord, ProviderEventStore,
};
use crate::provider_inputs::{ProviderInputInput, ProviderInputRecord, ProviderInputStore};
use crate::provider_interactions::{ProviderInteractionRecord, ProviderInteractionStore};
use crate::session_pipeline::PtyChunkInput;
use crate::workspace::{SessionKind, WorkspaceStore};

#[derive(Debug, Clone)]
pub struct RuntimeSessionStore {
    db_path: PathBuf,
    projections: std::sync::Arc<crate::projection_cache::ProjectionCache>,
    chat_store: ChatStore,
    provider_event_store: ProviderEventStore,
    provider_input_store: ProviderInputStore,
    provider_interaction_store: ProviderInteractionStore,
}

impl RuntimeSessionStore {
    pub fn new(db_path: PathBuf) -> Self {
        let projections = crate::projection_cache::cache_for(&db_path);
        Self {
            projections,
            chat_store: ChatStore::new(db_path.clone()),
            provider_event_store: ProviderEventStore::new(db_path.clone()),
            provider_input_store: ProviderInputStore::new(db_path.clone()),
            provider_interaction_store: ProviderInteractionStore::new(db_path.clone()),
            db_path,
        }
    }

    /// The database every store here points at. Callers that must reach for a
    /// `WorkspaceStore` (the chat queue lives there, not in the runtime stores)
    /// take it from here rather than threading a second path alongside.
    pub fn db_path(&self) -> &std::path::Path {
        &self.db_path
    }

    pub fn append_input_and_audit_log(
        &self,
        thread_id: i64,
        process_id: i64,
        role: &str,
        input: &str,
        source: &str,
        audit_log: &str,
    ) -> Result<()> {
        let store = self.open()?;
        self.chat_store
            .append_message(thread_id, role, input, source)?;
        if !audit_log.is_empty() {
            store.append_session_process_output(process_id, audit_log)?;
        }
        Ok(())
    }

    pub fn append_raw_output(
        &self,
        process_id: i64,
        kind: SessionKind,
        raw: &str,
    ) -> Result<Option<PtyChunkInput>> {
        if raw.is_empty() {
            return Ok(None);
        }
        let store = self.open()?;
        let chunk = store.append_pty_chunk(process_id, "stdout_pty", raw)?;
        store.append_session_process_output(process_id, &format_session_raw_output(kind, raw))?;
        Ok(Some(PtyChunkInput {
            sequence: chunk.sequence,
            text: chunk.text,
        }))
    }

    pub fn append_provider_native_output(
        &self,
        process_id: i64,
        transport: &str,
        raw: &str,
    ) -> Result<()> {
        if raw.is_empty() {
            return Ok(());
        }
        self.open()?.append_session_process_output(
            process_id,
            &format_provider_native_raw_output(transport, raw),
        )
    }

    pub fn append_screen_output(
        &self,
        process_id: i64,
        kind: SessionKind,
        screen: &str,
    ) -> Result<()> {
        self.open()?
            .append_session_process_output(process_id, &format_session_screen_output(kind, screen))
    }

    pub fn append_provider_event(&self, draft: &ProviderEventDraft) -> Result<ProviderEventRecord> {
        let record = self.provider_event_store.upsert_event(draft)?;
        // Fold the row into the thread's cached projection rather than leaving
        // the next pull to re-read the whole thread. This is the single funnel
        // for session-written events; the other writer
        // (interrupt_active_turns_for_process) invalidates instead.
        //
        // The handle is resolved once at construction: this is the hottest
        // write path in the daemon, and looking it up here would take a
        // process-global lock for every streamed provider event.
        self.projections.note_record(&record);
        Ok(record)
    }

    pub fn enqueue_provider_input(&self, input: ProviderInputInput) -> Result<ProviderInputRecord> {
        self.provider_input_store.enqueue(input)
    }

    pub fn mark_provider_input_written(&self, id: &str) -> Result<()> {
        self.provider_input_store.mark_written(id)
    }

    pub fn mark_provider_input_acknowledged(
        &self,
        id: &str,
        acknowledgement: Option<&str>,
    ) -> Result<()> {
        self.provider_input_store
            .mark_acknowledged(id, acknowledgement)
    }

    /// See [`ProviderInputStore::finish`].
    pub fn finish_provider_input(&self, id: &str, process_id: i64, ended: &str) -> Result<()> {
        self.provider_input_store.finish(id, process_id, ended)
    }

    /// See [`ProviderInputStore::is_settled`].
    pub fn provider_input_is_settled(&self, id: &str) -> Result<bool> {
        self.provider_input_store.is_settled(id)
    }

    pub fn mark_provider_input_terminal(&self, id: &str) -> Result<()> {
        self.provider_input_store.mark_terminal(id)
    }

    pub fn mark_provider_input_failed(&self, id: &str, error: &str) -> Result<()> {
        self.provider_input_store.mark_failed(id, error)
    }

    /// Every input this process was handed and the provider has not answered,
    /// so a caller can settle them and put the user's own messages back on the
    /// chat's queue.
    pub fn unsettled_provider_inputs(
        &self,
        process_id: i64,
    ) -> Result<Vec<crate::provider_inputs::ProviderInputRecord>> {
        self.provider_input_store.unsettled_for_process(process_id)
    }

    /// Whether this chat is planning rather than building.
    pub fn chat_thread_plan_mode(&self, thread_id: i64) -> Result<bool> {
        self.open()?.chat_thread_plan_mode(thread_id)
    }

    /// The permission mode a Claude session for this thread should run in.
    /// Thin pass-through to the single source of truth so callers that only
    /// hold a `RuntimeSessionStore` don't open a `WorkspaceStore` inline.
    pub fn claude_permission_mode_for_thread(&self, thread_id: i64) -> Result<String> {
        Ok(crate::archcar::session::claude_permission_mode_for_thread(
            &self.open()?,
            thread_id,
        ))
    }

    /// Write a plan into the workspace checkout and return its workspace-
    /// relative path. `.context` is the workspace's scratch area, so plans live
    /// beside the other agent artifacts instead of in the provider's own state
    /// directory.
    pub fn save_chat_plan(
        &self,
        thread_id: i64,
        interaction_id: &str,
        plan_markdown: &str,
    ) -> Result<String> {
        let store = self.open()?;
        let thread = store.get_chat_thread_record(thread_id)?;
        let workspace = store.get_workspace_record(thread.workspace_id)?;
        let relative = format!(
            ".context/plans/thread-{thread_id}-{}.md",
            interaction_id.split('-').next().unwrap_or("plan")
        );
        let absolute = std::path::Path::new(&workspace.path).join(&relative);
        if let Some(parent) = absolute.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(&absolute, plan_markdown)?;
        store.set_chat_thread_plan_path(thread_id, Some(&relative))?;
        Ok(relative)
    }

    pub fn attach_interaction_plan_path(
        &self,
        interaction_id: &str,
        plan_path: &str,
    ) -> Result<ProviderInteractionRecord> {
        self.provider_interaction_store
            .attach_plan_path(interaction_id, plan_path)
    }

    pub fn register_provider_interaction(
        &self,
        draft: crate::archcar::harness_contract::ProviderInteractionDraft,
    ) -> Result<ProviderInteractionRecord> {
        self.provider_interaction_store.register(draft)
    }

    pub fn max_runtime_input_provider_sequence(&self, process_id: i64) -> Result<u64> {
        Ok(self
            .provider_event_store
            .max_provider_sequence_for_process_subtypes(
                process_id,
                ProviderEventKind::UserInput,
                &[
                    "user_send",
                    "staged_review_send",
                    "control_command",
                    "user_input",
                    "review_prompt",
                ],
            )?
            .unwrap_or(0))
    }

    pub fn resolve_codex_native_thread_id_for_process(
        &self,
        process_id: i64,
    ) -> Result<Option<String>> {
        self.chat_store
            .resolve_codex_native_thread_id_for_process(process_id)
    }

    pub fn update_chat_thread_native_id(
        &self,
        thread_id: i64,
        native_thread_id: &str,
    ) -> Result<()> {
        self.open()?
            .update_chat_thread_native_id(thread_id, native_thread_id)?;
        Ok(())
    }

    pub fn update_session_process_pid(&self, process_id: i64, pid: u32) -> Result<()> {
        self.open()?.update_session_process_pid(process_id, pid)
    }

    /// See [`WorkspaceStore::record_interrupted_turn`]. Only for a message the
    /// agent had taken in.
    pub fn record_interrupted_turn(&self, process_id: i64) -> Result<()> {
        self.open()?.record_interrupted_turn(process_id, false)?;
        Ok(())
    }

    pub fn mark_session_process_exited(
        &self,
        process_id: i64,
        exit_code: Option<i32>,
    ) -> Result<()> {
        self.open()?
            .mark_session_process_exited(process_id, exit_code)?;
        Ok(())
    }

    pub fn mark_session_process_stopped(
        &self,
        process_id: i64,
        exit_code: Option<i32>,
    ) -> Result<()> {
        self.open()?
            .mark_session_process_stopped(process_id, exit_code)?;
        Ok(())
    }

    pub fn update_chat_thread_harness_metadata(
        &self,
        thread_id: i64,
        harness_metadata: Option<&str>,
    ) -> Result<()> {
        self.open()?
            .update_chat_thread_harness_metadata(thread_id, harness_metadata)?;
        Ok(())
    }

    pub fn record_turn_stop(
        &self,
        thread_id: i64,
        stop: &crate::turn_stop::TurnStop,
    ) -> Result<bool> {
        self.open()?.record_turn_stop(thread_id, stop)
    }

    pub fn record_usage(
        &self,
        thread_id: i64,
        report: &crate::usage_records::UsageReport,
    ) -> Result<bool> {
        self.open()?.record_usage(thread_id, report)
    }

    pub fn record_context_fill(
        &self,
        thread_id: i64,
        fill: crate::chat_usage::ContextFill,
    ) -> Result<bool> {
        self.open()?.record_context_fill(thread_id, fill)
    }

    pub fn clear_turn_stop(&self, thread_id: i64) -> Result<bool> {
        self.open()?.clear_turn_stop(thread_id)
    }

    fn open(&self) -> Result<WorkspaceStore> {
        WorkspaceStore::open(&self.db_path)
    }
}

pub(crate) fn format_session_raw_output(kind: SessionKind, raw: &str) -> String {
    match kind {
        SessionKind::CODEX => crate::workspace::format_codex_raw_output(raw),
        _ => raw.to_owned(),
    }
}

pub(crate) fn format_session_screen_output(kind: SessionKind, screen: &str) -> String {
    match kind {
        SessionKind::CODEX => crate::workspace::format_codex_screen_snapshot(screen),
        _ => screen.to_owned(),
    }
}

pub(crate) fn format_provider_native_raw_output(transport: &str, raw: &str) -> String {
    let marker = match transport {
        "codex-app-server" => "codex-app-server jsonl",
        "claude-stream-json" => "claude-stream-json",
        other => other,
    };
    format!("[{marker}]\n{raw}\n[/{marker}]\n")
}

#[cfg(test)]
mod tests {
    #[test]
    fn runtime_session_store_uses_chat_store_boundary_for_chat_and_pipeline_state() {
        let source = include_str!("runtime_session_store.rs");
        let broad_chat_append = concat!("store.", "append_chat_message(");

        assert!(source.contains("ChatStore"));
        assert!(
            !source.contains(broad_chat_append),
            "runtime session persistence should not write chat rows through broad WorkspaceStore"
        );
    }

    #[test]
    fn runtime_provider_semantics_use_provider_event_store_not_legacy_codex_pipeline() {
        let source = include_str!("runtime_session_store.rs");
        let legacy_pipeline = concat!("persist_codex", "_pipeline_update");

        assert!(
            source.contains("ProviderEventStore"),
            "runtime semantic provider persistence should use ProviderEventStore"
        );
        assert!(
            !source.contains(legacy_pipeline),
            "runtime semantic provider persistence must not call the old Codex PTY pipeline"
        );
    }

    #[test]
    fn provider_native_raw_output_uses_non_pty_log_markers() {
        assert_eq!(
            super::format_provider_native_raw_output("codex-app-server", "{\"id\":1}"),
            "[codex-app-server jsonl]\n{\"id\":1}\n[/codex-app-server jsonl]\n"
        );
        assert_eq!(
            super::format_provider_native_raw_output("claude-stream-json", "{\"type\":\"result\"}"),
            "[claude-stream-json]\n{\"type\":\"result\"}\n[/claude-stream-json]\n"
        );
    }
}
