# Access levels: what every request may do

The daemon's remote credentials carry one of three levels, `read` <
`manage` < `full`. The level is enforced by the daemon, per request,
before dispatch, on every transport (TCP, HTTP `/rpc`, and each MCP tool
call via the request it builds). Classification is **default-deny**: a
request is below `full` only because it is explicitly listed in
`core/src/archcar/access.rs`, and a test fails if a request is added
without being classified there and documented here.

After the third security review the approach inverted: reviewing a wide
surface request-by-request kept finding leaks, so `read` and `manage` are
now **short allowlists**, and below `full` every reply and event is
**rebuilt** by `core/src/archcar/guest.rs` from purpose-made shapes
holding only ids, names, status, counts and timestamps — no free text
written by an agent or a person, no prompts, plans, commands or
summaries, no filesystem paths beyond the repository and workspace
names, and no URLs that can carry credentials. Events not on the guest
list are not sent. A canary test plants a secret string in every text
field of a seeded store and asserts no guest reply or event carries it.

Error replies below `full` carry one fixed text — failure detail can name
files, and a file path carries the account name; the detail stays in the
daemon log.

Local socket, SSH, and the legacy shared token are always `full`.

## `read` — see that the daemon is up and what state the work is in

| Request | Why a guest gets it | Withheld below full |
|---|---|---|
| `get_update_status` | daemon version and update state | binary path, upgrade command |
| `get_service_status` | whether the service is installed and running | unit/listen/PATH, warnings, detail text |
| `get_keep_awake` | whether the machine is kept awake while agents work, and why | — (setting, reason, battery level, names of workspaces with an agent mid-turn) |
| `list_repositories` | repository names and workspace counts | filesystem root, remote URL (can embed credentials) |
| `list_workspaces` | workspace names, branches, status, diff counts, PR state, which chat waits and whether for a question, a plan or a permission (never the words) | worktree path |
| `get_session_status` | one session's status, readiness, pending-interaction count | — (already ids and counts) |
| `get_checks_summary` | run/check/PR rollup: statuses and counts | — |
| `subscribe` | the event stream | filtered to the guest event list below |

Guest events: `session_spawn_queued`, `session_started`, `session_ready`,
`turn_completed`, `session_exited`, `workspace_git_changed`,
`inventory_changed`. Everything else — provider interactions (plans and
proposed commands), background tasks (prompts), session errors, renames,
chat queue and plan updates — is not sent below `full`.

## `manage` — leave notes for the owner

Everything in `read`, plus exactly two writes. Todos and review comments
are not fed to agents automatically. Todos have no MCP tool, and the tool
that lets an agent read review comments leaves out those written below
`full`. An agent with a shell can still run `archductor review list`, which
prints every comment, so do not hand out `manage` to someone whose words an
agent must never see. Reading them back over the API stays `full`: their
text is free text.

One side effect to know about: by default an open todo or an open review
comment blocks merging that workspace's pull request through Archductor,
so a `manage` token can hold up merges (it cannot cause one). Hand out
`manage` only to someone who is allowed to say "not yet".

| Request | Reply below full |
|---|---|
| `add_todo` | the todo's id, status and timestamps; its text is not echoed |
| `add_review_comment` | the comment's id, status and timestamps; body and file path are not echoed |

## `full` — everything else (default)

Any request not listed above requires `full`, including every future
request until it is classified. That now includes everything that was
`manage` before this revision: stopping and interrupting sessions (a
freed queue slot can start the next prompt), spend and model knobs (a
model change can restart the agent process), chat-thread lifecycle,
tasks, summaries, layout presets, notification devices, and every
listing that returns text an agent or a person wrote.

## What the owner might widen later

Each of these was excluded on the doubt-goes-full rule; widening one
means adding its tag to the allowlist in `core/src/archcar/access.rs`,
teaching `guest.rs` its reply shape, and adding a canary payload:

- `kill_session`, `stop_workspace_script`, `stop_workspace_run`,
  `stop_spotlight`, `cancel_background_task` — letting a guest stop
  things; excluded because freeing a session can let the next queued
  prompt start, and the cancel reply used to echo the task's prompt.
- `list_todos`, `list_review_comments` — reading back the notes a guest
  left; excluded because their text is free text.
- `get_pull_request_readiness` — raw `gh pr view` text, which quotes PR
  bodies and review threads; workspace PR state is already in
  `list_workspaces` and `get_checks_summary`.
- `list_chat_threads` / chat listings — titles are agent- or
  person-written text.
- `set_session_model`, `set_session_effort`, `set_session_fast_mode`,
  `resize_session` — a model change can stop and relaunch the agent
  process, which can then take the next queued prompt.
- `register_notification_device` — enrolling a phone for pushes is an
  outbound channel; pushes carry chat-derived text.

## Complete tag census

Every request tag, for the documentation test. `read`:
`get_update_status`, `get_service_status`, `get_keep_awake`, `list_repositories`, `list_workspaces`, `get_session_status`, `get_checks_summary`, `subscribe`

`manage`: `add_todo`, `add_review_comment`

`full` (everything else):

`ensure_workspace_default_session`, `ensure_chat_thread_session`, `spawn_session`, `send_input`, `interrupt_turn`, `stop_background_task`, `set_session_model`, `set_session_effort`, `set_session_fast_mode`, `set_session_permission_mode`, `resize_session`, `get_session_screen`, `get_session_messages`, `get_chat_snapshot`, `queue_chat_input`, `list_queued_chat_inputs`, `remove_queued_chat_input`, `edit_queued_chat_input`, `save_queued_chat_input`, `set_chat_plan_mode`, `set_chat_approval_mode`, `get_chat_plan`, `move_queued_chat_input`, `save_chat_paste`, `save_chat_attachment`, `kill_session`, `get_inventory_snapshot`, `list_skills`, `list_skill_catalog`, `install_catalog_skill`, `get_sync_plan`, `apply_sync`, `list_chat_threads`, `list_closed_chat_threads`, `get_chat_projection`, `get_chat_image`, `list_chat_transcripts`, `get_chat_transcript`, `list_context_plans`, `list_workspace_files`, `search_workspace_text`, `read_workspace_file`, `write_workspace_file`, `set_file_viewed`, `resolve_review_comment`, `get_workspace_changes`, `get_workspace_diff`, `list_todos`, `list_checkpoints`, `create_checkpoint`, `compare_checkpoint`, `restore_checkpoint`, `get_workspace_processes`, `list_workspace_timeline`, `list_workspace_conflicts`, `list_linked_directories`, `get_recent_commits`, `get_commit_message_draft`, `get_commit_diff`, `run_workspace_script`, `stop_workspace_script`, `get_run_log`, `list_workspace_checks`, `run_workspace_check`, `get_check_log`, `get_pull_request_readiness`, `get_next_ship_step`, `take_ship_step`, `start_shipping`, `stop_shipping`, `get_ship_run`, `list_schedules`, `get_schedule_runs`, `create_schedule`, `edit_schedule`, `delete_schedule`, `run_schedule_now`, `set_schedule_paused`, `get_workspace_git_action_prompt`, `get_spotlight_status`, `start_spotlight`, `stop_spotlight`, `commit_workspace_changes`, `get_workspace_script_prompt`, `get_workspace_run_scripts`, `start_workspace_setup`, `start_workspace_run`, `stop_workspace_run`, `recover_workspace_lifecycle_jobs`, `list_review_comments`, `list_workflow_runs`, `get_check_failure`, `rerun_check`, `get_settings`, `get_achievements`, `list_layout_presets`, `save_layout_preset`, `delete_layout_preset`, `set_project_default_preset`, `list_repository_branches`, `list_agent_providers`, `get_provider_usage`, `list_prompt_packs`, `set_active_prompt_pack`, `get_settings_source`, `save_settings`, `get_setup_readiness`, `create_chat_thread`, `seed_chat_thread`, `fork_chat_thread`, `close_chat_thread`, `reopen_chat_thread`, `add_repository`, `import_workspace_from_remote`, `clone_repository`, `remove_repository`, `create_workspace`, `start_workspace`, `create_workspace_from_prompt`, `create_workspace_from_issue`, `create_workspace_from_pull_request`, `create_workspace_from_linear`, `archive_workspace`, `restore_workspace`, `rename_workspace`, `apply_agent_context`, `duplicate_workspace`, `delete_workspace`, `create_branch`, `checkout_branch`, `rename_workspace_branch`, `continue_on_new_branch`, `delete_branch`, `push_branch`, `refresh_pull_request`, `create_pull_request`, `get_pull_request_draft`, `resolve_review_thread`, `merge_pull_request`, `delete_checkpoint`, `link_workspace_directory`, `unlink_workspace_directory`, `set_default_agent_provider`, `register_provider_interaction`, `get_provider_interaction`, `list_provider_interactions`, `resolve_provider_interaction`, `consume_provider_interaction`, `get_mcp_registration`, `set_mcp_registration`, `apply_update`, `set_auto_update`, `set_keep_awake`, `get_disk_care`, `plan_free_up_disk`, `free_up_disk`, `service_doctor`, `install_service`, `uninstall_service`, `get_remote_access`, `rotate_remote_token`, `list_access_tokens`, `create_access_token`, `revoke_access_token`, `list_oauth_clients`, `remove_oauth_client`, `discover_tailscale_peers`, `start_background_task`, `list_background_tasks`, `get_background_task`, `cancel_background_task`, `tick_background_tasks`, `list_tasks`, `list_attention`, `list_chat_stops`, `get_chat_usage`, `get_usage_summary`, `continue_chat`, `resume_interrupted_chats`, `get_always_continue`, `set_always_continue`, `list_archductors`, `get_archductor`, `list_archductor_actions`, `create_archductor`, `rename_archductor`, `delete_archductor`, `set_archductor_targets`, `set_archductor_watch_paused`, `ask_decision`, `reply_to_decision`, `withdraw_decision`, `create_task`, `update_task`, `delete_task`, `assign_session_task`, `set_session_intended_areas`, `list_summaries`, `save_summary`, `delete_summary`, `draft_summary`, `refresh_summary`, `get_context_briefing`, `sync_chat_tasks`, `list_context_attachments`, `add_context_attachment`, `remove_context_attachment`, `list_session_contributions`, `list_session_overlaps`, `list_session_runs`, `snapshot_diff_contribution`, `list_diff_contributions`, `register_notification_device`
