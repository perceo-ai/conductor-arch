# Archductor External API

Archductor is API-first for product primitives, not for pixels. The daemon
(`archcar`) owns every workflow object; the desktop app, the CLI, MCP clients,
and remote tools are all clients of the same surface. This document is the
stable description of that surface.

There is deliberately no separate HTTP server. The external API is the archcar
RPC protocol (local socket or token-guarded TCP) plus the MCP server that maps
onto it. Adding a parallel HTTP layer would duplicate the protocol without
adding a capability; revisit only if a browser-only client becomes a product
goal.

## Transports

| Transport | How | Auth |
|-----------|-----|------|
| Local socket | `$XDG_STATE_HOME/archductor/archcar.sock` (platform-specific; loopback TCP on Windows) | filesystem permissions |
| Remote SSH | `ssh://[user@]host[:port][/path/to/archductor]` — runs `archductor archcar stdio-proxy` on the far side and pipes the protocol through it | sshd: the client's SSH key |
| Remote TCP | daemon started with `ARCHDUCTOR_ARCHCAR_LISTEN=host:port` (bare port = loopback) | shared token, sent as the first line of every connection |
| MCP (stdio) | `archductor mcp serve` (optionally `--read-only`) | inherits the archcar transport it points at |

SSH is the default recommendation for anything crossing a network. It opens no
port on the daemon, adds no credential, encrypts the stream, gives each client
its own identity, and revokes one client by editing `authorized_keys` — none of
which the token transport can do. The proxy is a byte pump between the SSH
session and the daemon's own local socket, so it adds no authentication of its
own and relies on sshd having already established who is on the other end.

Remote clients resolve their connection in this order: the
`ARCHDUCTOR_ARCHCAR_REMOTE`/`ARCHDUCTOR_ARCHCAR_TOKEN` environment, then the
saved remote profile (`$XDG_STATE_HOME/archductor/remote.json`, owner-only),
then the local daemon. The profile is shared by the CLI and the desktop app,
so one `archductor remote connect` moves every client on the machine.
An `ssh://` profile carries no token, and the stores treat a blank token as
complete for that transport only — the TCP transport still refuses one.

For the TCP transport specifically: token-only security, no TLS; expose
non-loopback listeners only behind infrastructure you trust. Two kinds of
credential authenticate the same first-line handshake:

- The **shared token** (`$XDG_STATE_HOME/archductor/archcar.token`). Full
  access. `archductor service token --rotate` (RPC `rotate_remote_token`) is
  its whole revocation story, and it revokes every client of it at once.
- **Named tokens** (`archcar.tokens.json`, same directory, owner-only). Each
  has a name, an access level, an optional expiry, and revokes alone (RPCs
  `list_access_tokens`, `create_access_token`, `revoke_access_token` — all
  `full`-level; CLI `archductor token create|list|revoke`). The daemon
  enforces the level per request, before dispatch: `read` is a short
  allowlist — daemon version and health, repository and workspace
  listings, session and check status, plus the filtered event stream;
  `manage` adds leaving todos and review comments; everything else is
  `full`, and so is anything unclassified (default-deny: a new request is
  refused below `full` until someone lists it, and a test fails if it is
  not also documented). Below `full`, replies and events are rebuilt by
  `core/src/archcar/guest.rs` from purpose-made shapes holding only ids,
  names, status, counts and timestamps; events not on the guest list are
  not sent, and a canary test proves no seeded text reaches a guest. The
  classification is explicit name lists in `core/src/archcar/access.rs`;
  the owner-facing table is `docs/access-levels.md`. A refused request
  gets the normal `error` envelope naming the needed level. Responses and
  events to sub-`full` connections also pass secret redaction as a second
  layer. The local socket,
  the SSH transport, and the shared token are `full`. Credentials are
  re-read on every accept, so create/revoke/rotate apply from the next
  connection without a restart, and an open subscription re-checks its
  credential between events, so revocation also ends live streams.

The daemon can also serve HTTP on one address (`ARCHDUCTOR_ARCHCAR_HTTP`,
bare port = loopback): `POST /rpc` takes a bare request JSON and answers the
bare response (a `subscribe` body answers a close-delimited NDJSON event
stream), `POST /mcp` takes one MCP JSON-RPC message per request (202 for
notifications), `GET /healthz` needs no credential. Authentication is
`Authorization: Bearer <token>` against the same two credential kinds,
re-read per request; the same per-request level enforcement applies (401
unauthenticated, 403 with the error envelope when the level is too low).
MCP tool calls enforce the bearer's level in the MCP layer, on the archcar
request each call builds. One request per connection (`Connection: close`);
chunked request bodies are refused. The listener is cleartext — terminate
TLS in front of it.

The HTTP face also carries a minimal OAuth 2.1 authorization server for MCP
clients that need the flow: RFC 8414/9728 discovery (and a
`WWW-Authenticate` pointer on 401), RFC 7591 dynamic registration (public
clients, PKCE S256 required), an authorize page where the operator pastes an
existing token and chooses the level to grant (default `read`, capped at the
pasted credential's level), and a token endpoint with `authorization_code`
and `refresh_token` grants — refresh never raises the level, requires the
grant's `client_id`, and rotates the refresh token as well as the access
token (OAuth 2.1 public-client rotation). A code is burned by a failed
exchange, not only a successful one. Each grant is tied to the credential
that approved it: revoking or expiring that credential severs the grant
and revokes what it minted. A grant the shared token approved is tied to
that exact token value, so rotating it ends the grant; an OAuth-minted
token cannot approve a client itself (revocation would otherwise stop
after one generation). Revocation and refresh share one lock, and a
refresh whose access token is already revoked is refused instead of
resurrecting the client. Registration is bounded (64 clients, 8
redirect URIs of ≤512 bytes; at the cap the oldest registration with no
grant or pending code is evicted, and `archductor token clients` /
`archductor token remove-client <id>` list and remove them — RPCs
`list_oauth_clients`, `remove_oauth_client`, both `full`-level), loopback
redirects match the host exactly,
token responses are `Cache-Control: no-store`, and the consent page sends
anti-framing headers and names the redirect host. The issued
access token *is* a named token
(`oauth:<client>:<suffix>`, the chosen level capped by the approving
credential's remaining lifetime;
refresh rotates it, and `revoke_access_token` severs the refresh grant), so
listing, levels, expiry and revocation are the ones above. State lives in
`archcar.oauth.json` (owner-only) next to the token files;
`ARCHDUCTOR_ARCHCAR_PUBLIC_URL` overrides the origin in the discovery
documents when the `Host` header should not decide it.

TLS was considered and
not built: it would encrypt the channel but leave the single shared credential
and the open port in place, where SSH removes all three problems using the
authentication the server already runs.

## Server-hosted execution

The daemon is the product primitive owner, so hosting Archductor on a server
is a deployment choice, not a different architecture:

1. On the server: install the CLI and the daemon, then
   `archductor service setup --listen 0.0.0.0:7420`. This writes a
   launchd agent / systemd user unit / Windows logon task with
   `ARCHDUCTOR_ARCHCAR_LISTEN` set, provisions
   the token, starts archcar, and reports whether the daemon can reach the
   tools it needs. `archductor service token` prints the token.
   Repositories and worktrees live on the server; add them there
   (`archductor repo add …` over the same remote connection works too).
   `archductor service install` is the same install step without the
   token/MCP/diagnostic reporting around it.
2. On each client machine: `archductor remote connect ssh://<user>@<server>`
   (no token, and the server then needs no listener at all), or
   `archductor remote connect <server>:7420 --token <token>` for the TCP
   transport. Either verifies the daemon responds and saves the profile.
   From then on
   the CLI, the desktop app (Settings → Remote daemon shows/edits the same
   connection), and `archductor mcp serve` all drive the server-hosted daemon.
   `archductor remote status` shows where requests go; `archductor remote
   disconnect` returns to the local daemon.
3. Sessions, terminals, checks, background tasks, and PR operations execute on
   the server (agent CLIs and `gh` auth must be installed there). The desktop
   app never spawns a local sidecar while a remote is configured.

Wrap the listener in a trusted network layer (VPN, SSH tunnel, or reverse
proxy with TLS) before leaving loopback; the token is the only application-
level credential.

### What the service install does for a headless host

The two ways a headless deployment silently fails are handled at install time
rather than left as README steps:

- **Session lifetime.** systemd tears down a user manager when the user's last
  login session ends, so a unit installed over SSH stops when the connection
  does. Install runs `loginctl enable-linger`; `ServiceStatus.boot_persistent`
  reports the result, and a failure comes back as a warning with the `sudo`
  command to run. macOS has no agent-level equivalent — a LaunchAgent starts at
  login, which `boot_persistent: false` plus a warning states plainly. A
  Windows logon task has the same scope, and running one while logged off means
  storing the account password in Task Scheduler, which install will not do.
- **Windows restart semantics.** Task Scheduler's `RestartOnFailure` only fires
  on a non-zero exit — the same hole `Restart=on-failure` leaves. The registered
  task pairs it with a one-minute repeating logon trigger and
  `MultipleInstancesPolicy=IgnoreNew`, so a clean exit is also restarted while a
  live daemon is left alone.
- **The daemon's PATH.** launchd gives a job `/usr/bin:/bin:/usr/sbin:/sbin`
  and a systemd user unit little more, so a service-hosted daemon cannot see
  Homebrew, a version manager, or `~/.local/bin` even though the installing
  shell can. Install probes the user's login shell and records the result as
  `PATH` in the unit. `archductor service doctor` (RPC `service_doctor`)
  resolves `git`, `gh`, and every agent CLI against that PATH rather than the
  caller's — the only check that distinguishes "running" from "usable".

Install also refuses to write a unit pointing at a binary inside a temporary
mount (an AppImage's `/tmp/.mount_*`), since that unit works until the next
restart and then fails with a bare "No such file".

## Protocol shape

Requests and responses are single-line JSON envelopes:

```json
{"id": "1", "payload": {"type": "list_tasks", "workspace": "berlin"}}
{"id": "1", "payload": {"type": "tasks", "workspace": "berlin", "tasks": [...]}}
```

`payload.type` is `snake_case` of the Rust enum variant. The authoritative
schema is `crates/core/src/archcar/protocol.rs` (`ArchcarRequest`,
`ArchcarResponse`, `ArchcarEvent`), mirrored for TypeScript clients in
`desktop/src/bridge/protocol.ts`. A `subscribe` request upgrades the
connection to a stream of `ArchcarEvent` envelopes (session lifecycle, queue
updates, provider interactions, background-task updates, inventory
invalidation).

Errors are always `{"type": "error", "message": "..."}` — never a dropped
connection for a well-formed request.

## Workflow objects

Near-parity across RPC, CLI (`archductor archcar <cmd>`), and MCP tools:

- Startup sync: `get_inventory_snapshot` returns repositories, workspaces, and
  chat-thread strips for active workspaces in one response; follow with
  `subscribe` and refresh narrowly on `inventory_changed` events.
- Repositories and workspaces: add/clone, create (branch, prompt, GitHub
  issue/PR, Linear), lifecycle (archive/restore/rename/duplicate/delete),
  branches, linked directories.
- Agent sessions: chat threads (with first-class `model`), spawn/ensure
  session, prompt queue, immediate delivery, interrupts, provider
  interactions, per-session run history (`list_session_runs`).
- Commands and background work on a timeline card: `exit_code` is how a command
  ended, when the agent said. `background_task { id, started_at_ms, session_id }`
  is on the card of a command or sub-agent Claude left running. It is still
  going only while the card is `running` and `session_id` is the chat's live
  session: work ends with its agent, often without a word.
  `stop_background_task { thread_id, task_id }` stops that one and leaves the
  turn and the session alone; it refuses work the live agent did not start.
  CLI: `archductor archcar chat-projection <chat>` shows both,
  `archductor archcar stop-task <chat> <task>` stops one.
- Tasks: CRUD with status, human `owner`, `owner_session_id`, linked
  sessions, intended areas, blocked reason, review notes.
- Summaries: workspace/session/task/review/handoff scopes, drafting.
- Context briefing: `get_context_briefing` returns the current workspace,
  current-chat, task, and next-action context for AI clients without exposing
  UI state.
- Summary maintenance: `refresh_summary` updates workspace/session/task
  summaries from local evidence and is used by the desktop Summary tab plus
  MCP clients; changed summaries broadcast `summary_updated` events.
- Chat task sync: `sync_chat_tasks` creates native workspace tasks from clear
  action items in chat and deduplicates by normalized title.
- Chat transcripts: `list_chat_transcripts` (recent non-empty chats, default 8)
  and `get_chat_transcript` (one chat's user/agent messages, tool calls
  excluded) back the new-chat screen's attachable context.
- Plans: `list_context_plans` lists `.context/plans/*.md` for a workspace; read
  a plan body with `read_workspace_file`.
- Context attachments: branch-local notes/files/pins (`archivum` source is
  reserved for the future integration).
- Diffs and provenance: branch diff, per-session contributions,
  `snapshot_diff_contribution` / `list_diff_contributions` (durable patch +
  risks/blockers), checkpoints incl. `compare_checkpoint`.
- Change scopes: `get_workspace_changes` and `get_workspace_diff` both take a
  `scope` — `"all"` (vs the review base), `"uncommitted"` (staged + unstaged
  against HEAD, as one patch), or `{"commit": {"sha": "..."}}`. The file list
  and the diff for a file picked out of it share the scope, so a file opened
  from a commit shows that commit's changes rather than everything since the
  base. `get_workspace_diff` returns the single diff for the requested scope;
  it previously returned a three-section document (working tree / unstaged /
  staged concatenated under headings), whose sections overlapped. `scope`
  defaults to `"all"`, so clients that omit it keep the old default view.
  `get_commit_diff` takes an optional `path` to narrow a commit to one file.
- Queue edits: `edit_queued_chat_input { queue_id, editing }` keeps a queued
  message and those behind it from being sent while a person edits it, for half
  an hour at most; `save_queued_chat_input { queue_id, input, visible_input }`
  replaces the text and ends that. Both answer `queued_chat_input` and fail once
  the message was sent, or if a person did not write it. `editing_until` is set
  on a queued message meanwhile, and it cannot be moved.
- Stopped chats: `list_chat_stops { include_past }` returns `chat_stops { stops }`,
  one per chat whose provider refused to go on, with `cause` (`usage_limit`,
  `spend_cap`, `sign_in`, `rate_limit`, `unclear`), `window` and `resets_at`.
  `chat_stop_changed { thread_id }` says to read it again. Treat `unclear` as
  "do nothing automatically". `holds_queue` says that a usage limit keeps the
  chat's `waiting_messages` back; `sends_at` when they go out by themselves
  (absent: they wait for the person); `parked` that the person stopped or closed
  the chat. The person's `queue_chat_input` lets them out at once; with
  `from_agent: true` the message waits too. `can_continue` says to offer
  continuing; `continue_chat { thread_id, stop_id, cancel }` accepts that or
  takes it back, with the `id` of the stop that made the offer, and fails when
  the chat has stopped anew since. `continues_at` says when it would, absent
  for at once. `continuing` is set in between. A chat whose turn was cut off
  because its agent or the daemon ended has the cause `interrupted` and
  continues at once; `resume_interrupted_chats` does that for all of them,
  except those with `cut_off_again`: cut off within ten minutes of being
  resumed. They continue only one at a time, with `continue_chat`. The agents
  start one per provider every 20 seconds. If one cannot be started,
  `continuing` ends and the offer is open again.
  Treat a cause you do not know as `unclear`. `get_always_continue` and
  `set_always_continue { enabled }` answer `always_continue { enabled }`: whether
  later limits are accepted without asking. CLI: `archductor archcar stops`,
  `archductor archcar continue` and `archductor archcar always-continue`.
- Chat usage: `get_chat_usage { thread_id }` returns `chat_usage { usage }`:
  `context` (`used_tokens`, `window_tokens`, `percent`, `measured_at`), `tokens`
  (`input`, `cache_read`, `cache_write`, `output`, `thinking`),
  `estimated_cost_micros` (millionths of a US dollar at pay-per-use prices) and
  `cost_complete`, which is false when the cost misses a part of the tokens. A
  part the agent has not told is left out, never zero; Claude states its window
  only at the end of a chat's first turn, and of the first one after a change of
  model. `chat_usage_changed { thread_id }`
  says to read it again. CLI: `archductor archcar chat-usage <chat>`.
- Usage over time: `get_usage_summary { days, by }` (`days` 1 to 366, `by` one of
  `day`, `agent`, `model`, `workspace`, `chat`) returns `usage_summary { summary }`:
  `total`, and `rows` with the same figures as chat usage under `sum`. By day,
  every day is there, oldest first, in the time zone of the service's machine;
  otherwise the most expensive first, at most 200, with `rows_left_out`.
  `not_reported` names agents that had a chat and report no figures. `prices`
  says where the price list was read (`source`), when (`checked_on`), and for
  which `agents` it is used. `counted_since` is the day of the oldest record;
  nothing is known about the time before it. In a sum and in chat usage,
  `tokens_complete` is false when the first Claude turn after a cut-off one left
  out its sub-agents, and `cache_write_complete` is false when an agent did not
  report its cache writes. A Claude turn that is cut off is not recorded at all.
  CLI: `archductor archcar usage-summary --days 30 --by model`.
- Attention: `list_attention` returns `attention { queue }`, one ranked list of
  what needs a human across every workspace on this daemon (read-only; cost
  grows with active workspaces, so the daemon serves one derivation to every
  client for a few seconds, and drops it as soon as a client changes anything
  or an event changes what the queue would say). It is an RPC with a CLI command
  (`archductor archcar attention [--json]`); there is no MCP tool for it.
- Archductors (manager chats with no workspace): `list_archductors` →
  `archductors { archductors }`; `get_archductor { id }`, `create_archductor
  { name, provider?, model?, targets?, message? }` (`model` is kept on the
  Archductor's chat, so every session it starts runs on it), `rename_archductor`,
  `delete_archductor`, `set_archductor_targets { id, targets }` and
  `set_archductor_watch_paused { id, paused }` → `archductor { archductor }`.
  A target spec is `{kind: "workspace", workspace}` or `{kind: "chat",
  thread_id}`; a resolved target adds the chat's `workspace` and `title`. Any
  change broadcasts `archductors_changed {}`. `list_archductor_actions { id,
  limit? }` → `archductor_actions { id, actions }` lists what an Archductor did
  lately, newest first (CLI: `archductor archductor actions <name>`). The daemon
  notes a request as an Archductor's when the envelope carries its
  `archductor_id`, which the CLI and the MCP server set inside its session.
  `ask_decision { archductor_id, question, detail?, options? }` puts a decision
  before the person, which stays in the Archductor's `decisions` until it is
  settled, and broadcasts `decision_asked { thread_id, decision }`.
  `reply_to_decision { decision_id, reply }` takes `{kind: "answer", text}`,
  `{kind: "comment", text}` (it stays open) or `{kind: "ignore"}`; the reply is
  queued in the Archductor's chat. `withdraw_decision { archductor_id,
  decision_id }` takes a decision back. The envelope's `from_agent`, which the
  CLI sets inside an agent's session and the MCP server always sets, says that
  an agent sends a request. From an agent the daemon refuses every reply,
  asking or withdrawing for another Archductor, changing what is queued in an
  Archductor's chat, and a message worded like a reply. `POST /rpc` has no
  envelope to say who asks, so the same rules hold for every request there, and
  what they refuse is answered with 403. This guards against mistakes, not
  against an agent that hides what it is. `ask_decision`, `reply_to_decision`
  and `withdraw_decision` answer `archductor { archductor }` (CLI: `archductor archductor
  decisions|ask|answer|comment|ignore|withdraw`). An Archductor's chat is an
  ordinary chat thread in the hidden workspace named by its `workspace` field
  (`@archductors`), so every chat RPC works on it; that workspace and its
  repository are left out of every workspace/repository listing. Deleting
  closes only the Archductor's own chat and drops its targets. The daemon
  sends rate-limited "[Archductor watch]" messages into the chat when a
  target chat finishes, waits for input, stalls, or fails. They steer a
  running Claude or Codex turn; for other agents they go to the head of the
  chat's queue.
- Checks and review: configured check list/run/logs, review comments, PR
  draft/create/refresh/merge, readiness detail.
- Background tasks: `start_background_task` (one or more managed agents via
  `extra_agents`; an optional `model` for the primary agent), list/get/cancel/tick; progress is broadcast as
  `background_task_updated` events.
- Schedules: `list_schedules` (what runs next and when, and each last run),
  `get_schedule_runs`, `create_schedule`, `edit_schedule`, `delete_schedule`,
  `run_schedule_now`, and `set_schedule_paused` (without `schedule_id` it is
  about everything). Times are in the daemon's own time zone. An agent, and any
  bare `POST /rpc` request, may only list and pause. `schedules_changed` says
  to read them again; `schedule_paused_itself` says that one needs the person.
- Service management: install/uninstall/status, `service_doctor` (the tools the
  daemon can reach through its own PATH), remote access status, token rotation.

UI-only state (panel splits, selected tabs, scroll positions, visual filters)
has no API on purpose.

## MCP server

`archductor mcp serve` speaks MCP (2025-06-18) over stdio and maps tools onto
archcar requests one-to-one, so an MCP client can drive a local or remote
daemon. `--read-only` hides every mutating tool. Tool names and schemas live
in `crates/core/src/mcp_server.rs`.

Profiles: `full` (everything), `session` (what an in-workspace agent needs to
keep its own context current), and `archductor` (a full manager: read state
across workspaces and chats; create, rename, archive, restore and delete
workspaces; create, rename, archive and reopen chats; start and stop sessions,
interrupt turns, send prompts; `my_targets`. No pull-request or push tools).
`stop_session` and `interrupt_turn` take a chat's `thread_id` and look up its
live session, or an explicit `session_id`. The daemon refuses workspace
lifecycle requests and new chats aimed at the hidden `@archductors` home,
whoever sends them. A server started as
`session` inside an Archductor's agent (its environment carries
`ARCHDUCTOR_ARCHDUCTOR_ID`) serves the `archductor` profile instead.

## Stability

- Additive changes (new request/response/event variants, new optional fields
  with serde defaults) are the norm; clients must ignore unknown fields and
  unknown event types.
- Renaming or removing a variant/field is a breaking change and needs a
  deliberate migration note in the release notes.
- The CLI renders responses textually for humans; scripts that need stable
  output should speak the JSON protocol directly rather than parsing CLI text.

<!-- trial, never merged -->
