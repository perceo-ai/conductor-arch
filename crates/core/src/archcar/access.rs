//! Access levels for remote connections.
//!
//! A connection authenticated by a named token carries that token's level;
//! the local socket, the SSH transport, and the legacy shared token are
//! `Full` (filesystem permissions and sshd already gate those).
//!
//! Classification is **default-deny**: a request is `Read` or `Manage` only
//! because its wire tag is on the explicit list below; anything else —
//! including a request added without classifying it — needs `Full`. A test
//! cross-checks the lists against the `ArchcarRequest` enum itself and
//! against the owner-facing table in `docs/access-levels.md`, so adding a
//! request without classifying and documenting it fails the build.
//!
//! The rules, in order (the first that applies wins):
//!
//! 1. Anything that returns a credential — or a setting, file, log, screen
//!    or config whose *contents* may contain one — is `Full` only. That
//!    includes file reads and diffs (a committed `.env`), run/check logs
//!    (commands echo their environment), terminal screens, raw provider
//!    transcripts, settings in any form, and check/script definitions.
//! 2. Anything that can cause code to run, directly or indirectly, is
//!    `Full` only: starting or prompting an agent (including seeding or
//!    storing prompt material a later send references), approving its
//!    tools or loosening its modes, running scripts and checks, workspace
//!    lifecycle that triggers setup/archive scripts or git hooks
//!    (create/archive/restore/duplicate/delete, checkpoints), git and
//!    GitHub mutations, repository and settings writes, skills and prompt
//!    packs, MCP registration, service and update administration, and file
//!    or path attachments that later land in an agent's context.
//! 3. `Manage` adds exactly two writes: todos and review comments — notes
//!    for the owner that no agent is fed automatically.
//! 4. `Read` is a short allowlist (below, each entry with its reason):
//!    daemon version and health, repository and workspace listings,
//!    session status, check status, and the filtered event stream.
//!    Reviewing a wide surface request-by-request kept finding leaks, so
//!    the third review inverted the approach: instead of classifying ~180
//!    requests, a guest gets a handful, and below `Full` every reply and
//!    event is rebuilt by `guest.rs` from purpose-made shapes holding only
//!    ids, names, status, counts and timestamps — no free text written by
//!    an agent or a person, no prompts, plans, commands, summaries, paths
//!    beyond the repository name, no URLs that can carry credentials.
//!    `docs/access-levels.md` lists what the owner might widen later.

use serde::{Deserialize, Serialize};

use super::protocol::ArchcarRequest;

/// What a credential lets its holder do. Ordered: each level includes the
/// ones below it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AccessLevel {
    /// Observe: listings, statuses, conversation, the event stream.
    #[default]
    Read,
    /// Coordinate: stop things, arrange work. No code execution, no agent
    /// input, no file/log/settings contents, no credentials.
    Manage,
    /// Everything.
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

/// Requests a `read` credential may make — a short allowlist, each entry
/// with its reason. The guest story: see that the daemon is up and what
/// state the work is in, nothing more. Below `full`, replies to these are
/// rebuilt by `guest.rs` from purpose-made shapes holding only ids, names,
/// status, counts and timestamps.
pub const READ_REQUESTS: &[&str] = &[
    // Daemon version and update state (binary path and upgrade command
    // stripped below full).
    "get_update_status",
    // Daemon health: whether the service is installed and running (paths,
    // warnings and detail text stripped below full).
    "get_service_status",
    // Whether the machine is kept awake, why, and the names of the
    // workspaces with an agent mid-turn (`list_workspaces` names them too).
    "get_keep_awake",
    // Repository names and workspace counts (filesystem roots and remote
    // URLs stripped below full: a remote URL can embed credentials).
    "list_repositories",
    // Workspace names, branches, status, diff counts and PR state (the
    // worktree path stripped below full).
    "list_workspaces",
    // One session's status, readiness and pending-interaction count.
    "get_session_status",
    // Run/check/PR rollup for a workspace: statuses and counts only.
    "get_checks_summary",
    // The event stream, filtered below full to the status events in
    // `guest.rs`; events not on that list are not sent.
    "subscribe",
];

/// Requests a `manage` credential may make on top of `READ_REQUESTS`: leave
/// notes for the owner. Todos have no MCP tool, and the one that reads review
/// comments leaves out those written below `full`, so writing one cannot
/// reach an agent's input; reading them back stays `full` because their text
/// is free text. Everything else — including stopping sessions, which can let
/// the next queued prompt start — is `full`.
pub const MANAGE_REQUESTS: &[&str] = &[
    // Leave a todo on a workspace. The reply echoes only the todo's id,
    // status and timestamps, not its text.
    "add_todo",
    // Leave a review comment. Same reply shape rule.
    "add_review_comment",
];

/// The wire tag of a request: the serde `type` field, which is what the
/// lists above name.
pub fn request_tag(request: &ArchcarRequest) -> String {
    serde_json::to_value(request)
        .ok()
        .and_then(|value| {
            value
                .get("type")
                .and_then(|tag| tag.as_str())
                .map(str::to_owned)
        })
        // An unserializable request has no classification: Full.
        .unwrap_or_default()
}

/// The level a request needs. Default-deny: anything not explicitly listed
/// as `Read` or `Manage` — a credential, a file/log/settings read, code
/// execution, administration, or a request someone added without
/// classifying — needs `Full`.
pub fn required_access(request: &ArchcarRequest) -> AccessLevel {
    required_access_for_tag(&request_tag(request))
}

pub fn required_access_for_tag(tag: &str) -> AccessLevel {
    if READ_REQUESTS.contains(&tag) {
        AccessLevel::Read
    } else if MANAGE_REQUESTS.contains(&tag) {
        AccessLevel::Manage
    } else {
        AccessLevel::Full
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
        assert_eq!(AccessLevel::parse("read-only").unwrap(), AccessLevel::Read);
        assert!(AccessLevel::parse("root").is_err());
    }

    #[test]
    fn the_default_level_is_read() {
        assert_eq!(AccessLevel::default(), AccessLevel::Read);
    }

    #[test]
    fn an_unclassified_tag_is_full_by_default() {
        assert_eq!(
            required_access_for_tag("some_future_request"),
            AccessLevel::Full
        );
        assert_eq!(required_access_for_tag(""), AccessLevel::Full);
    }

    /// Everything that can leak a credential or run code must classify as
    /// `Full`. These are the regression anchors for the reported failures:
    /// a read token obtaining the full-access token, and a manage token
    /// causing code to run.
    #[test]
    fn credential_and_execution_tags_are_full() {
        for tag in [
            // Credential or contents that may hold one.
            "get_remote_access",
            "rotate_remote_token",
            "list_access_tokens",
            "create_access_token",
            "revoke_access_token",
            "get_settings",
            "get_settings_source",
            "read_workspace_file",
            "search_workspace_text",
            "get_workspace_diff",
            "get_commit_diff",
            "compare_checkpoint",
            "get_run_log",
            "get_check_log",
            "get_session_screen",
            "get_chat_transcript",
            "get_chat_image",
            "service_doctor",
            "get_sync_plan",
            "list_workspace_checks",
            "get_workspace_script_prompt",
            "get_workspace_run_scripts",
            "get_workspace_git_action_prompt",
            // Chat content, queued prompts and approval details: they can
            // quote private code (second security review).
            "get_chat_snapshot",
            "get_session_messages",
            "get_chat_projection",
            "list_queued_chat_inputs",
            "get_chat_plan",
            "get_provider_interaction",
            "list_provider_interactions",
            // Code execution, direct or indirect.
            "send_input",
            "fork_chat_thread",
            "rename_workspace",
            "apply_agent_context",
            "save_summary",
            "rename_archductor",
            "set_archductor_watch_paused",
            "interrupt_turn",
            "stop_background_task",
            "set_project_default_preset",
            "queue_chat_input",
            "continue_chat",
            "resume_interrupted_chats",
            "edit_queued_chat_input",
            "save_queued_chat_input",
            "get_always_continue",
            "set_always_continue",
            "seed_chat_thread",
            "save_chat_paste",
            "save_chat_attachment",
            "set_chat_plan_mode",
            "set_chat_approval_mode",
            "set_session_permission_mode",
            "resolve_provider_interaction",
            "consume_provider_interaction",
            "register_provider_interaction",
            "ensure_workspace_default_session",
            "ensure_chat_thread_session",
            "spawn_session",
            "run_workspace_script",
            "run_workspace_check",
            "start_spotlight",
            "start_workspace_setup",
            "start_workspace_run",
            "recover_workspace_lifecycle_jobs",
            "start_background_task",
            "tick_background_tasks",
            "draft_summary",
            "refresh_summary",
            "create_workspace",
            "create_workspace_from_prompt",
            "create_workspace_from_issue",
            "create_workspace_from_pull_request",
            "create_workspace_from_linear",
            "archive_workspace",
            "restore_workspace",
            "duplicate_workspace",
            "delete_workspace",
            "create_checkpoint",
            "restore_checkpoint",
            "delete_checkpoint",
            "write_workspace_file",
            "set_file_viewed",
            "resolve_review_comment",
            "commit_workspace_changes",
            "create_branch",
            "checkout_branch",
            "rename_workspace_branch",
            "continue_on_new_branch",
            "delete_branch",
            "push_branch",
            "refresh_pull_request",
            "create_pull_request",
            "merge_pull_request",
            "rerun_check",
            "get_check_failure",
            "resolve_review_thread",
            "add_repository",
            "import_workspace_from_remote",
            "clone_repository",
            "remove_repository",
            "save_settings",
            "set_active_prompt_pack",
            "set_default_agent_provider",
            "install_catalog_skill",
            "apply_sync",
            "set_mcp_registration",
            "link_workspace_directory",
            "unlink_workspace_directory",
            "add_context_attachment",
            "create_archductor",
            "set_archductor_targets",
            "apply_update",
            "set_auto_update",
            "install_service",
            "uninstall_service",
        ] {
            assert_eq!(
                required_access_for_tag(tag),
                AccessLevel::Full,
                "`{tag}` must be full-only"
            );
            assert!(
                !READ_REQUESTS.contains(&tag) && !MANAGE_REQUESTS.contains(&tag),
                "`{tag}` must not be listed below full"
            );
        }
    }

    #[test]
    fn representative_requests_classify_through_their_wire_tag() {
        use ArchcarRequest as R;
        assert_eq!(required_access(&R::Subscribe), AccessLevel::Read);
        assert_eq!(required_access(&R::ListRepositories), AccessLevel::Read);
        assert_eq!(
            required_access(&R::AddTodo {
                workspace: "w".into(),
                text: "t".into(),
            }),
            AccessLevel::Manage
        );
        assert_eq!(required_access(&R::GetRemoteAccess), AccessLevel::Full);
        assert_eq!(
            required_access(&R::SendInput {
                session_id: 1,
                input: "rm -rf".into(),
                visible_input: None,
                kind: super::super::protocol::ArchcarInputKind::User,
                delivery: Default::default(),
            }),
            AccessLevel::Full
        );
    }

    /// Every variant of `ArchcarRequest`, read from the source itself, must
    /// be classified on exactly one list (with `Full` as the explicit
    /// remainder) and documented in `docs/access-levels.md`. Adding a
    /// request without deciding and documenting its level fails here —
    /// while the runtime already refuses the new tag below `full`.
    #[test]
    fn every_request_is_classified_once_and_documented() {
        let variants = request_variant_tags();
        assert!(
            variants.len() > 150,
            "the variant scan found only {} variants, so it is broken",
            variants.len()
        );
        let doc = include_str!("../../../../docs/access-levels.md");
        for tag in &variants {
            let read = READ_REQUESTS.contains(&tag.as_str());
            let manage = MANAGE_REQUESTS.contains(&tag.as_str());
            assert!(
                !(read && manage),
                "`{tag}` is on both the read and manage lists"
            );
            assert!(
                doc.contains(&format!("`{tag}`")),
                "`{tag}` is not documented in docs/access-levels.md"
            );
        }
        // And nothing on the lists is a phantom.
        for tag in READ_REQUESTS.iter().chain(MANAGE_REQUESTS) {
            assert!(
                variants.iter().any(|variant| variant == tag),
                "`{tag}` is listed but is not an ArchcarRequest variant"
            );
        }
    }

    /// The `ArchcarRequest` variant idents, as their serde snake_case tags,
    /// scanned from `protocol.rs`.
    fn request_variant_tags() -> Vec<String> {
        let source = include_str!("protocol.rs");
        let start = source
            .find("pub enum ArchcarRequest {")
            .expect("protocol.rs declares ArchcarRequest");
        let body = &source[start..];
        let end = body.find("\n}\n").expect("the enum ends");
        let mut tags = Vec::new();
        for line in body[..end].lines().skip(1) {
            let trimmed = line.trim_start();
            // A variant line sits at exactly one indent level and starts
            // with an uppercase ident; field lines are deeper or lowercase.
            if !line.starts_with("    ") || line.starts_with("     ") {
                continue;
            }
            let Some(first) = trimmed.chars().next() else {
                continue;
            };
            if !first.is_ascii_uppercase() {
                continue;
            }
            let ident: String = trimmed
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric())
                .collect();
            if ident.is_empty() {
                continue;
            }
            tags.push(camel_to_snake(&ident));
        }
        tags.sort();
        tags.dedup();
        tags
    }

    fn camel_to_snake(ident: &str) -> String {
        let mut out = String::new();
        for (index, c) in ident.chars().enumerate() {
            if c.is_ascii_uppercase() {
                if index != 0 {
                    out.push('_');
                }
                out.push(c.to_ascii_lowercase());
            } else {
                out.push(c);
            }
        }
        out
    }
}
