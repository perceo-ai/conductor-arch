//! Access levels for remote connections.
//!
//! A connection authenticated by a named token carries that token's level;
//! the local socket, the SSH transport, and the legacy shared token are
//! `Full` (filesystem permissions and sshd already gate those). Every
//! request is classified here by an exhaustive match, so adding an RPC
//! without deciding its level fails to compile.
//!
//! The line between the levels, so it can be argued with rather than
//! guessed at: `Read` observes. `Manage` coordinates — it may write stored
//! metadata an agent later reads (a task, a summary) and may *stop* things,
//! but it cannot execute code, put text into an agent's input path,
//! authorize an agent's tools, or touch credentials. Everything that can,
//! plus administration, is `Full`.

use serde::{Deserialize, Serialize};

use super::protocol::ArchcarRequest;

/// What a credential lets its holder do. Ordered: each level includes the
/// ones below it.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum AccessLevel {
    /// Observe: reads and the event stream.
    #[default]
    Read,
    /// Coordinate: lifecycle and metadata, stopping things. No code
    /// execution, no agent input, no credentials.
    Manage,
    /// Everything, including running code and administration.
    Full,
}

impl AccessLevel {
    pub fn parse(value: &str) -> anyhow::Result<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "read" | "read-only" | "readonly" => Ok(Self::Read),
            "manage" => Ok(Self::Manage),
            "full" => Ok(Self::Full),
            other => anyhow::bail!(
                "unknown access level `{other}` (expected `read`, `manage` or `full`)"
            ),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Read => "read",
            Self::Manage => "manage",
            Self::Full => "full",
        }
    }

    pub fn allows(self, needed: AccessLevel) -> bool {
        self >= needed
    }
}

impl std::fmt::Display for AccessLevel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// The level a request needs. Exhaustive on purpose: a new request variant
/// must pick a level here before it compiles.
pub fn required_access(request: &ArchcarRequest) -> AccessLevel {
    use AccessLevel::{Full, Manage, Read};
    use ArchcarRequest as R;
    match request {
        // ---- Observation --------------------------------------------------
        R::GetSessionStatus { .. }
        | R::GetSessionScreen { .. }
        | R::GetSessionMessages { .. }
        | R::GetChatSnapshot { .. }
        | R::ListQueuedChatInputs { .. }
        | R::GetChatPlan { .. }
        | R::GetInventorySnapshot
        | R::ListWorkspaces { .. }
        | R::ListRepositories
        | R::ListSkills { .. }
        | R::ListSkillCatalog
        | R::GetSyncPlan { .. }
        | R::ListChatThreads { .. }
        | R::ListClosedChatThreads { .. }
        | R::GetChatProjection { .. }
        | R::GetChatImage { .. }
        | R::ListChatTranscripts { .. }
        | R::GetChatTranscript { .. }
        | R::ListContextPlans { .. }
        | R::ListWorkspaceFiles { .. }
        | R::ReadWorkspaceFile { .. }
        | R::GetWorkspaceChanges { .. }
        | R::GetWorkspaceDiff { .. }
        | R::ListTodos { .. }
        | R::ListCheckpoints { .. }
        | R::CompareCheckpoint { .. }
        | R::GetWorkspaceProcesses { .. }
        | R::ListWorkspaceTimeline { .. }
        | R::ListWorkspaceConflicts { .. }
        | R::ListLinkedDirectories { .. }
        | R::GetRecentCommits { .. }
        | R::GetCommitMessageDraft { .. }
        | R::GetCommitDiff { .. }
        | R::GetRunLog { .. }
        | R::ListWorkspaceChecks { .. }
        | R::GetCheckLog { .. }
        | R::GetPullRequestReadiness { .. }
        | R::GetWorkspaceGitActionPrompt { .. }
        | R::GetSpotlightStatus { .. }
        | R::GetWorkspaceScriptPrompt { .. }
        | R::GetWorkspaceRunScripts { .. }
        | R::ListReviewComments { .. }
        | R::ListWorkflowRuns { .. }
        | R::GetChecksSummary { .. }
        | R::GetSettings { .. }
        | R::GetAchievements
        | R::ListLayoutPresets { .. }
        | R::ListRepositoryBranches { .. }
        | R::ListAgentProviders
        | R::GetProviderUsage { .. }
        | R::ListPromptPacks { .. }
        | R::GetSettingsSource { .. }
        | R::GetSetupReadiness { .. }
        | R::GetPullRequestDraft { .. }
        | R::GetProviderInteraction { .. }
        | R::ListProviderInteractions { .. }
        | R::GetMcpRegistration
        | R::GetServiceStatus
        | R::GetUpdateStatus
        | R::ServiceDoctor
        | R::DiscoverTailscalePeers { .. }
        | R::ListBackgroundTasks { .. }
        | R::GetBackgroundTask { .. }
        | R::ListTasks { .. }
        | R::ListAttention { .. }
        | R::ListArchductors { .. }
        | R::GetArchductor { .. }
        | R::ListSummaries { .. }
        | R::GetContextBriefing { .. }
        | R::ListContextAttachments { .. }
        | R::ListSessionContributions { .. }
        | R::ListSessionOverlaps { .. }
        | R::ListSessionRuns { .. }
        | R::ListDiffContributions { .. }
        | R::Subscribe => Read,

        // ---- Coordination -------------------------------------------------
        // Stopping things: disruptive, never code execution.
        R::InterruptTurn { .. }
        | R::KillSession { .. }
        | R::StopWorkspaceScript { .. }
        | R::StopSpotlight { .. }
        | R::StopWorkspaceRun { .. }
        | R::CancelBackgroundTask { .. }
        | R::RemoveQueuedChatInput { .. }
        // Session knobs that spend differently but execute nothing new.
        | R::SetSessionModel { .. }
        | R::SetSessionEffort { .. }
        | R::SetSessionFastMode { .. }
        | R::ResizeSession { .. }
        | R::SetChatPlanMode { .. }
        // Stored content an agent may later read; sending it needs `Full`.
        | R::SaveChatPaste { .. }
        | R::SaveChatAttachment { .. }
        | R::MoveQueuedChatInput { .. }
        // Chat and workspace lifecycle.
        | R::CreateChatThread { .. }
        | R::SeedChatThread { .. }
        | R::ForkChatThread { .. }
        | R::CloseChatThread { .. }
        | R::ReopenChatThread { .. }
        | R::CreateWorkspace { .. }
        | R::ArchiveWorkspace { .. }
        | R::RestoreWorkspace { .. }
        | R::RenameWorkspace { .. }
        | R::ApplyAgentContext { .. }
        | R::DuplicateWorkspace { .. }
        | R::DeleteWorkspace { .. }
        | R::UnlinkWorkspaceDirectory { .. }
        // Metadata: todos, tasks, summaries, comments, attachments, presets.
        | R::AddTodo { .. }
        | R::CreateCheckpoint { .. }
        | R::DeleteCheckpoint { .. }
        | R::RefreshPullRequest { .. }
        | R::ResolveReviewThread { .. }
        | R::AddReviewComment { .. }
        | R::SaveLayoutPreset { .. }
        | R::DeleteLayoutPreset { .. }
        | R::SetProjectDefaultPreset { .. }
        | R::SetDefaultAgentProvider { .. }
        | R::RenameArchductor { .. }
        | R::DeleteArchductor { .. }
        | R::SetArchductorWatchPaused { .. }
        | R::CreateTask { .. }
        | R::UpdateTask { .. }
        | R::DeleteTask { .. }
        | R::AssignSessionTask { .. }
        | R::SetSessionIntendedAreas { .. }
        | R::SaveSummary { .. }
        | R::DeleteSummary { .. }
        | R::SyncChatTasks { .. }
        | R::AddContextAttachment { .. }
        | R::RemoveContextAttachment { .. }
        | R::SnapshotDiffContribution { .. }
        | R::RegisterNotificationDevice { .. } => Manage,

        // ---- Code execution, agent input, credentials, administration -----
        R::EnsureWorkspaceDefaultSession { .. }
        | R::EnsureChatThreadSession { .. }
        | R::SpawnSession { .. }
        | R::SendInput { .. }
        | R::QueueChatInput { .. }
        | R::SetChatApprovalMode { .. }
        | R::SetSessionPermissionMode { .. }
        | R::ResolveProviderInteraction { .. }
        | R::ConsumeProviderInteraction { .. }
        | R::RegisterProviderInteraction { .. }
        | R::RunWorkspaceScript { .. }
        | R::RunWorkspaceCheck { .. }
        | R::StartSpotlight { .. }
        | R::StartWorkspaceSetup { .. }
        | R::StartWorkspaceRun { .. }
        | R::RecoverWorkspaceLifecycleJobs { .. }
        | R::StartBackgroundTask { .. }
        | R::TickBackgroundTasks
        // Agent-driven summaries: they run an agent.
        | R::DraftSummary { .. }
        | R::RefreshSummary { .. }
        // Workspace-created-with-a-prompt: the prompt feeds an agent.
        | R::CreateWorkspaceFromPrompt { .. }
        | R::CreateWorkspaceFromIssue { .. }
        | R::CreateWorkspaceFromPullRequest { .. }
        | R::CreateWorkspaceFromLinear { .. }
        | R::CreateArchductor { .. }
        | R::SetArchductorTargets { .. }
        // Writes that code paths later execute (files, hooks, skills, prompts).
        | R::WriteWorkspaceFile { .. }
        | R::RestoreCheckpoint { .. }
        | R::InstallCatalogSkill { .. }
        | R::ApplySync { .. }
        | R::SaveSettings { .. }
        | R::SetActivePromptPack { .. }
        | R::SetMcpRegistration { .. }
        | R::LinkWorkspaceDirectory { .. }
        // Git and GitHub mutations: commit runs hooks; push/PR/merge reach out.
        | R::CommitWorkspaceChanges { .. }
        | R::CreateBranch { .. }
        | R::CheckoutBranch { .. }
        | R::RenameWorkspaceBranch { .. }
        | R::DeleteBranch { .. }
        | R::PushBranch { .. }
        | R::CreatePullRequest { .. }
        | R::MergePullRequest { .. }
        // Repositories.
        | R::AddRepository { .. }
        | R::ImportWorkspaceFromRemote { .. }
        | R::CloneRepository { .. }
        | R::RemoveRepository { .. }
        // Administration and credentials.
        | R::ApplyUpdate { .. }
        | R::SetAutoUpdate { .. }
        | R::InstallService { .. }
        | R::UninstallService
        | R::GetRemoteAccess
        | R::RotateRemoteToken
        | R::ListAccessTokens
        | R::CreateAccessToken { .. }
        | R::RevokeAccessToken { .. } => Full,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn levels_are_ordered_and_inclusive() {
        assert!(AccessLevel::Full.allows(AccessLevel::Read));
        assert!(AccessLevel::Full.allows(AccessLevel::Manage));
        assert!(AccessLevel::Manage.allows(AccessLevel::Read));
        assert!(!AccessLevel::Read.allows(AccessLevel::Manage));
        assert!(!AccessLevel::Manage.allows(AccessLevel::Full));
    }

    #[test]
    fn parse_round_trips_and_rejects_nonsense() {
        for level in [AccessLevel::Read, AccessLevel::Manage, AccessLevel::Full] {
            assert_eq!(AccessLevel::parse(level.as_str()).unwrap(), level);
        }
        assert_eq!(
            AccessLevel::parse("read-only").unwrap(),
            AccessLevel::Read
        );
        assert!(AccessLevel::parse("root").is_err());
    }

    #[test]
    fn the_default_level_is_read() {
        assert_eq!(AccessLevel::default(), AccessLevel::Read);
    }

    #[test]
    fn agent_input_and_execution_need_full() {
        use ArchcarRequest as R;
        for request in [
            R::SendInput {
                session_id: 1,
                input: "rm -rf".into(),
                visible_input: None,
                kind: super::super::protocol::ArchcarInputKind::User,
                delivery: Default::default(),
            },
            R::GetRemoteAccess,
            R::TickBackgroundTasks,
            R::ListAccessTokens,
        ] {
            assert_eq!(required_access(&request), AccessLevel::Full, "{request:?}");
        }
    }

    #[test]
    fn reads_and_subscribe_are_read_level() {
        assert_eq!(
            required_access(&ArchcarRequest::Subscribe),
            AccessLevel::Read
        );
        assert_eq!(
            required_access(&ArchcarRequest::ListRepositories),
            AccessLevel::Read
        );
    }

    #[test]
    fn coordination_without_execution_is_manage() {
        assert_eq!(
            required_access(&ArchcarRequest::AddTodo {
                workspace: "w".into(),
                text: "t".into(),
            }),
            AccessLevel::Manage
        );
    }
}
