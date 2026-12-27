# Access levels: what every request may do

The daemon's remote credentials carry one of three levels, `read` <
`manage` < `full`. The level is enforced by the daemon, per request,
before dispatch, on every transport (TCP, HTTP `/rpc`, and each MCP tool
call via the request it builds). Classification is **default-deny**: a
request is below `full` only because it is explicitly listed in
`core/src/archcar/access.rs`, and a test fails if a request is added
without being classified there and documented here.

The rules, in order:

1. Anything that returns a credential — or a setting, file, log, screen or
   config whose contents may contain one — is `full` only.
2. Anything that can cause code to run, directly or indirectly — starting
   or prompting an agent, approving its tools, scripts, checks, hooks,
   terminals, updates, repository settings, file writes that are later
   executed — is `full` only.
3. `manage` coordinates without either: stopping things, spend knobs,
   lifecycle without content, metadata.
4. `read` observes.

Local socket, SSH, and the legacy shared token are always `full`.

## `read` — observe

Listings and statuses. Cannot cause anything to run; returns no file, log,
settings or screen contents, and — after the second security review — no
chat content, queued prompts or pending approval details either (all
`full`, see "Chosen full" below).

`get_session_status`, `list_chat_transcripts`, `get_inventory_snapshot`, `list_workspaces`, `list_repositories`, `list_skills`, `list_skill_catalog`, `list_chat_threads`, `list_closed_chat_threads`, `list_context_plans`, `list_workspace_files`, `get_workspace_changes`, `list_todos`, `list_checkpoints`, `get_workspace_processes`, `list_workspace_timeline`, `list_workspace_conflicts`, `list_linked_directories`, `get_recent_commits`, `get_commit_message_draft`, `get_pull_request_readiness`, `get_spotlight_status`, `list_review_comments`, `list_workflow_runs`, `get_checks_summary`, `get_achievements`, `list_layout_presets`, `list_repository_branches`, `list_agent_providers`, `get_provider_usage`, `list_prompt_packs`, `get_setup_readiness`, `get_pull_request_draft`, `get_provider_interaction`, `list_provider_interactions`, `get_mcp_registration`, `get_service_status`, `get_update_status`, `discover_tailscale_peers`, `list_background_tasks`, `get_background_task`, `list_tasks`, `list_attention`, `list_archductors`, `get_archductor`, `list_summaries`, `get_context_briefing`, `list_context_attachments`, `list_session_contributions`, `list_session_overlaps`, `list_session_runs`, `list_diff_contributions`, `subscribe`

## `manage` — coordinate

Everything in `read`, plus actions that stop or arrange work without
executing code, feeding an agent, or reading contents. Stopping:
`kill_session`, `stop_workspace_script`, `stop_workspace_run`,
`stop_spotlight`, `cancel_background_task`, `remove_queued_chat_input`
(removing a queued prompt; adding one is `full`). Spend and surface knobs
that cannot loosen permissions: `set_session_model`, `set_session_effort`,
`set_session_fast_mode`, `resize_session`. Lifecycle without content:
`create_chat_thread`, `close_chat_thread`, `reopen_chat_thread`,
`delete_archductor` (stops its agent). Metadata agents may later read but
that cannot execute: todos, tasks, local review comments, layout presets,
`snapshot_diff_contribution`, `move_queued_chat_input` (reorders existing
prompts, cannot add one), `sync_chat_tasks`, `remove_context_attachment`
(adding one is `full`), `assign_session_task`, `set_session_intended_areas`,
`register_notification_device` (a device registered by a token is removed
when that token is revoked).

`kill_session`, `stop_workspace_script`, `stop_spotlight`, `stop_workspace_run`, `cancel_background_task`, `remove_queued_chat_input`, `move_queued_chat_input`, `set_session_model`, `set_session_effort`, `set_session_fast_mode`, `resize_session`, `create_chat_thread`, `close_chat_thread`, `reopen_chat_thread`, `add_todo`, `add_review_comment`, `save_layout_preset`, `delete_layout_preset`, `delete_archductor`, `create_task`, `update_task`, `delete_task`, `assign_session_task`, `set_session_intended_areas`, `delete_summary`, `sync_chat_tasks`, `remove_context_attachment`, `snapshot_diff_contribution`, `register_notification_device`

## `full` — everything else (default)

Any request not listed above requires `full`, including every future
request until it is classified. By group:

### Chosen `full` pending the owner's decision

These were resolved to `full` on the rule "where the level is in doubt,
choose full" after the second security review. The owner can relax any of
them later by moving its tag back to the `read`/`manage` lists in
`core/src/archcar/access.rs` and this document.

- Chat content, queued prompts and approval details — they can quote
  private code even through redaction: `get_chat_snapshot` (also returns
  raw provider events), `get_session_messages`, `get_chat_projection`,
  `get_chat_plan`, `list_queued_chat_inputs`, `get_provider_interaction`,
  `list_provider_interactions`.
- Side effects that reach an agent's input or run git:
  `fork_chat_thread` (with `new_workspace` it creates a worktree, hooks
  and setup included), `rename_workspace` (opening the lifecycle store
  resumes pending create/delete jobs), `apply_agent_context` (lands in
  the next session's system prompt and can run `git branch -m`),
  `save_summary` (next session's system prompt, and can mark a summary
  agent-written), `rename_archductor` (rewrites that agent's instruction
  files), `set_archductor_watch_paused` (unpausing queues prompts),
  `interrupt_turn` (can let the next queued prompt start),
  `set_project_default_preset` (writes repository settings).

### Credentials and credential-bearing contents

Each of these returns a credential outright, or the contents of a setting, file, log, screen or config that may contain one.

`get_remote_access`, `rotate_remote_token`, `list_access_tokens`, `create_access_token`, `revoke_access_token`, `get_settings`, `get_settings_source`, `get_sync_plan`, `service_doctor`, `read_workspace_file`, `get_workspace_diff`, `get_commit_diff`, `compare_checkpoint`, `get_chat_image`, `get_run_log`, `get_check_log`, `get_session_screen`, `get_chat_transcript`, `list_workspace_checks`, `get_workspace_run_scripts`, `get_workspace_script_prompt`, `get_workspace_git_action_prompt`

### Agent input and tool approval

Each of these puts text in front of an agent (now or when a session next starts), stores material a later send references, loosens what a running agent may do, or answers its permission prompts.

`send_input`, `queue_chat_input`, `seed_chat_thread`, `save_chat_paste`, `save_chat_attachment`, `set_chat_plan_mode`, `set_chat_approval_mode`, `set_session_permission_mode`, `register_provider_interaction`, `resolve_provider_interaction`, `consume_provider_interaction`, `add_context_attachment`, `draft_summary`, `refresh_summary`

### Starting agents and running commands

Each of these starts a process: an agent session, a setup/run/archive script, a check, a background task, or the spotlight app.

`ensure_workspace_default_session`, `ensure_chat_thread_session`, `spawn_session`, `run_workspace_script`, `run_workspace_check`, `start_workspace_setup`, `start_workspace_run`, `start_spotlight`, `recover_workspace_lifecycle_jobs`, `start_background_task`, `tick_background_tasks`, `create_archductor`, `set_archductor_targets`

### Workspace lifecycle that runs scripts or hooks

Creating, archiving, restoring, duplicating or deleting a workspace runs repository scripts and git hooks; checkpoints run git commit/restore; the from-* creators also carry a prompt.

`create_workspace`, `create_workspace_from_prompt`, `create_workspace_from_issue`, `create_workspace_from_pull_request`, `create_workspace_from_linear`, `archive_workspace`, `restore_workspace`, `duplicate_workspace`, `delete_workspace`, `create_checkpoint`, `restore_checkpoint`, `delete_checkpoint`, `write_workspace_file`

### Git, GitHub and repositories

git mutations run hooks; gh reaches GitHub with the daemon's auth; repository add/clone/remove changes what the daemon executes against.

`commit_workspace_changes`, `create_branch`, `checkout_branch`, `rename_workspace_branch`, `delete_branch`, `push_branch`, `refresh_pull_request`, `create_pull_request`, `merge_pull_request`, `resolve_review_thread`, `add_repository`, `clone_repository`, `remove_repository`, `import_workspace_from_remote`

### Configuration whose contents later execute

Settings hold scripts and checks; prompt packs are system prompts; skills and MCP registrations are code and tools agents load; linked directories widen the filesystem agents touch.

`save_settings`, `set_active_prompt_pack`, `set_default_agent_provider`, `install_catalog_skill`, `apply_sync`, `set_mcp_registration`, `link_workspace_directory`, `unlink_workspace_directory`

### Service and update administration

These change what binary runs and how it is supervised.

`apply_update`, `set_auto_update`, `install_service`, `uninstall_service`

