# Odd files and formats to clean up

Found while reading the Electron app for [`PARITY.md`](PARITY.md). Each entry
says what the format is, why it is a problem, and a proposed fix. The
appendices under [`parity/`](parity/) hold the line-level citations; each
entry names the appendix section.

**What was read.** Every non-test file under `desktop/src` and
`desktop/electron` at commit `cc21181`. The daemon was read only where the
desktop code pointed at it, plus one search of `crates/` for state file
names and JSON-in-column fields (§8). This is not an audit of the daemon.
Nothing was run.

**Who fixes what.** "Rune app" fixes happen inside a work package and need
no daemon change. "Core" fixes move code into `archductor-core` so the CLI
and the app share it. "Daemon" fixes change the wire protocol; they are
follow-ups, not part of the rewrite, and must keep the CLI, the iOS app and
older clients working. Until a daemon fix lands, the Rune app decodes the
odd format in exactly one adapter module with tests.

## 1. State files on disk

| File | Format | Problem | Proposed fix | Owner |
|---|---|---|---|---|
| `<state>/clients.json` | `{ active_id?, clients: [{ id, label, address, token }] }` | Access tokens in plain text (file mode 0600 only). No schema version. Parsed with casts and no validation. A malformed file is treated as empty and then overwritten on the next save, losing every saved machine. Written non-atomically. Read and written by both TypeScript and `crates/core/src/archcar/remote.rs`, two implementations of one format. A1 §1.15, §7b | One implementation in core, used by the CLI and the Rune app. Add `version`. Write to a temporary file and rename. Keep a malformed file aside and report it. Moving tokens into the OS keychain is gated on the existing readers; see "Moving saved tokens to the keychain" below. | Core |
| `<state>/remote.json` | `{ address, token }` | A second copy of the active entry of `clients.json`, kept for the CLI and MCP. Two separate non-atomic writes can leave the two files disagreeing. Also read as a legacy import source. | Core owns both behind one function; the app never writes either directly. Longer term the CLI reads `clients.json` and this file goes away. | Core |
| `<state>/archcar.token` | Bare token text | Untyped text file, trimmed and trusted. | A core accessor returning a secret type that cannot be logged. | Core |
| `<state>/archcar.endpoint` (Windows) | Two lines: `host:port`, then token | Positional lines. Host and port split on the last colon with no check that a colon was found. | Core's endpoint type, `{ addr: SocketAddr, token }`, with a real parser. JSON or TOML if the file format is ever changed. | Core |
| Socket path `archcar.sock` or `archcar-<hash>.sock` | Path rule | The rule is implemented in TypeScript and in `crates/core/src/paths.rs` and must match byte for byte. | The Rune app calls core. | Rune app (WP-01) |
| launchd plist, systemd unit | XML, INI | The desktop app scrapes `XDG_STATE_HOME` and `XDG_RUNTIME_DIR` out of the unit file line by line (a `<key>` on one line, its `<string>` on the next). Third copy of this parser. A1 §1.13 | Call core's `service_endpoint_from_unit`. Better: the service writes its endpoint to a known file so nothing scrapes units. | Rune app (WP-01); daemon for the better fix |
| `<state>/desktop.log` | `<ISO time> [category] message JSON?` | Grows without bound. Category is a free string. The renderer sends a timestamp that is discarded. A1 §1.19 | Structured logging with rotation and a category enum (WP-28). | Rune app |
| Pairing QR payload | `{"v":1,"label","token","address"}` | Built with an inline `JSON.stringify` in the desktop app and parsed by the iOS app, with no shared definition. It is the only versioned blob here, which is good. A1 §1.17 | One serde struct in core, used to build it; document it for the iOS app. Keep `v`. | Core |

### Moving saved tokens to the keychain

Storing tokens in the OS keychain (Rune has a credentials API) with the
file holding only a reference is the goal, but it must not land while
anything still expects a plain `token` string in these shared files.
Today these readers do:

- CLI and MCP, through `archductor-core`:
  `crates/core/src/archcar/remote.rs`. `ClientProfile.token: String` is
  read by `load_clients`, and `RemoteProfile.token: String` (the
  `remote.json` copy) by `load_profile`. A CLI binary built before the
  change keeps reading the file this way however new the app is.
- Electron: `desktop/electron/archcar.ts`. `parseClients` / `loadClients`
  read `clients.json`, and `clientIsUsable` drops any TCP entry without a
  token, so an old Electron app would drop a reference-only entry and
  write the shortened list back on its next save. `resolveRemoteConfig`
  reads `token` from `remote.json`, and `saveClients` writes the plain
  token back into it.

The format change may land only once every one of these readers either
reads the new format or has been retired. Until then the token stays a
plain string in both files and the other fixes in this row go ahead.
When and how that condition is met is an open product decision. The
options:

1. **Gate on retirement.** Keep plain tokens until the Electron app is
   decommissioned at the switch-over (WP-30) and a CLI release that reads
   references has shipped; then migrate on first read.
2. **Read both formats, then switch.** Ship core and Rune readers that
   accept either a plain `token` or a keychain reference first, while
   still writing plain tokens. Switch the writer after the Electron app is
   retired and the dual-reading CLI has been out for a stated period.
3. **Opt in behind a flag.** Write references only when the user turns on
   a setting, off by default, with a warning that older Electron and CLI
   builds on the same machine will stop seeing those machines. Make it
   the default once options 1 or 2's condition holds.

## 2. Browser storage in the Electron renderer

Six `localStorage` keys, three naming styles, three ways to write a boolean.
None is visible to the CLI, and none can be read by the Rune app.
A2 §13(b), A5 §12(b).

| Key | Shape | Problem |
|---|---|---|
| `archductor.prefs.v1` | One JSON object: `defaultProvider`, `defaultModel`, `sidebarCollapsed`, `keybindings`, `pinnedWorkspaces[]`, `presetByWorkspace{}`, `turnSound`, `turnSoundSuppressWhenViewing` | A grab-bag. `keybindings` is a free-text mini-language inside JSON (`"palette=mod+k; focus=mod+l"`), re-parsed on every key press. `presetByWorkspace` keys are `"<realm>:<workspace>"` strings with a magic `__unassigned__:` prefix. Pins are keyed by bare workspace name, so they leak across machines and break on rename. The type also has `theme`, `accent` and `density`, which are never saved. "v1" was never bumped though the shape changed; validation is "spread defaults over whatever parsed". |
| `archductor.workspacePanes.v2` | `{ [realm]: { panes: [{workspace}], focused, direction, threads: {[workspace]: id} } }` | Realm keys are strings built by concatenation (`local`, `client:<id>`, `env:<addr>`). Workspaces are referenced by name. The whole map is read and rewritten on every change. Cast from `unknown` with no check. |
| `archductor.workspaceTabs.v1` | Legacy `{ groups: [{tabs, active}], … }` | Read on every start as a fallback and never deleted. |
| `sidebar.width` | Number as a string | No `archductor.` prefix and no version. |
| `archductor.terminalDock.expanded` | `"1"` or `"0"`, absent means expanded | Three states in a string; global although the dock is per workspace. |
| `archductor.update.dismissed.v1` | Bare version string | One scalar in its own key. |

**Proposed fix (WP-03).** One typed, versioned settings document owned by
the Rune app, with explicit migrations:

```
ClientSettings { schema_version,
  chat:       { default_provider, default_model },
  sounds:     { turn_finished, quiet_when_viewing },
  keymap:     Map<CommandId, Vec<Chord>>,
  window:     { sidebar_width, sidebar_collapsed, terminal_dock_expanded },
  updates:    { dismissed_version: Option<Version> },
  per_daemon: Map<DaemonId, { pinned_workspaces, layout_preset_by_workspace, panes, last_chat_by_workspace }> }
```

`DaemonId` is an enum (`Local`, `Saved(id)`, `EnvPinned(addr)`), not a
string prefix. Appearance is not in this file; it has one home, the
daemon (§4).

Also kept only in memory today, and lost on restart: composer drafts,
scroll positions, unsaved editor drafts (keyed by a
`realm:workspace:path` string that collides if a name contains a colon),
new-chat context picks. Decide deliberately which of these to persist.

## 3. Wire protocol

All in `crates/core/src/archcar/protocol.rs` as mirrored by
`desktop/src/bridge/protocol/`. A1 §3, §7b.

| Format | Problem | Proposed fix | Owner |
|---|---|---|---|
| Layout presets: `layout_json` and `hidden_json` are JSON strings inside a JSON record | JSON inside JSON; the client parses twice and the daemon cannot validate. `hidden` can be derived from the tree. The client sends `created_at: ""` and `updated_at: ""` placeholders on save. The columns are `TEXT` in SQLite (`crates/core/src/storage.rs:610-611`). | A typed `LayoutNode` tree in the protocol. Drop `hidden`. Separate request and record types so a save carries no timestamps. | Daemon |
| Settings travel as raw TOML text (`get_settings`, `save_settings`) | Every client must parse and edit TOML. Electron does it with regexes (§4). | Typed get and set per key or per section, with the source layer in the reply. | Daemon |
| Four timestamp encodings | Epoch seconds as a string (most records), epoch seconds as a number (`provider_usage`), RFC 3339 (`AttentionQueue.generated_at`), milliseconds (`ProviderEventRecord.occurred_at_ms`). Clients sniff by magnitude (`lib/relativeTime.ts`). Several panels print the raw number. | One timestamp type on the wire. Until then, one decode per field at the boundary and one formatter. | Daemon; Rune app adapter |
| Status and kind fields typed as `string` | `render_class`, `status`, `stream_state`, thread status, `ServiceStatus.manager`, provider `tier`, `SyncAction.kind`, usage `status`, `pull_request_checks`, MCP `client`, permission and approval `mode`. Real values are only in comments. Clients compare against word lists that differ from file to file. | Enums in the protocol with a catch-all variant, so new values do not break old clients. | Daemon; Rune app decodes into enums with `Unknown` now |
| Approval mode `"default"` or `"bypassPermissions"` | The client reads back "any non-null string means on". | `enum ApprovalMode { Ask, Bypass }`. | Daemon |
| Workspace diff scope | Wire union `"all" \| "uncommitted" \| {commit:{sha}}`, a second string form `"commit:<sha>"` for the select, a third for the label. | One enum with a display function. | Rune app |
| Events carry ids only; every one triggers a re-read | Not wrong, but a chat refresh costs four requests (`get_chat_snapshot`, `get_chat_projection`, `list_provider_interactions`, `get_chat_plan`). | One combined chat-state request. | Daemon |
| `spawn_session` does not return the session id | The terminal dock guesses which tab a `session_started` belongs to, first in first out. | Return the id, or accept a client correlation id. | Daemon |
| A failed shell start arrives as `session_error` with no session, thread, workspace or request | The dock cannot tell which waiting tab failed, so it believes the event only when exactly one tab in the app is waiting; otherwise the tab keeps saying "Starting terminal…". | Carry the same correlation id as `spawn_session`. | Daemon |
| `get_run_log` reads the run script only | Nothing reads the setup script's output, so the Setup console can start setup but never show what it printed. | A `kind` on the request, as `get_workspace_script_prompt` has. | Daemon |
| `get_session_screen` is the visible screen as plain text | No cursor position, no colours, no scrollback. The dock rebuilds scrollback by spotting snapshots that have shifted, which a full-screen program defeats, and draws no cursor. | Add the cursor cell and styled runs to the reply; later, send lines that scroll off. | Daemon |
| Optimistic messages | The client invents negative ids from the clock and retires them by counting messages with equal text. | The client sends an id with `queue_chat_input`; the daemon echoes it. | Daemon |
| Model catalogue | Generated into `desktop/src/lib/models.ts` from the repository-root `model-corpus.json` and compiled into the client, with a `[1m]` suffix convention parsed by string operations and a label table that disagrees with the generic rule. Agents come from the daemon; their models do not. Agent keys `"codex"`, `"claude"` and `"shell"` are hard-coded in several places, and one check is `key.includes("claude")`. | The daemon's agent registry returns models with labels and capabilities. | Daemon |
| Provider-and-model select value `"${provider}:${model}"` | String concatenation as a key. | A struct. | Rune app |
| Failure as a successful reply of type `error` | Every caller must remember to check; many fall through silently to empty data. | The Rune client returns `Result` from one place (WP-01). | Rune app |
| Open sets (`SessionKind`, `ArchductorTarget.kind`) | Correctly open. Keep them open. | `Unknown(String)` variants. | Rune app |
| Extra agents for a background task | Typed by the user as a comma-separated string. | A list picked from the daemon's agents. | Rune app |

## 4. Settings TOML

A5 §6.7, §7, §12(b).

| Format | Problem | Proposed fix | Owner |
|---|---|---|---|
| Client-side TOML editing | `desktop/src/pages/settings/toml.ts` reads and writes keys with regexes and line splicing. It cannot read arrays, inline tables or multi-line strings. The key is interpolated into a regex unescaped. A second partial parser lives in `desktop/src/store/appearance.ts`. | `toml_edit` in the Rune app, or typed settings from core. Never regexes. | Rune app (WP-24) |
| Repository default layout | Written through `set_project_default_preset`, read back by a regex over the TOML text. | A typed field in the settings reply. | Daemon |
| `accent_color` | One string that is either a preset name or a hex color. Precedence against `colors.accent` is decided by scanning the source text. | `enum Accent { Preset(name), Custom(color) }`; one key. | Daemon and Rune app |
| An inline `colors = {}` table | Valid TOML that the Electron form cannot handle, so it disables itself. | Goes away with a real parser. | Rune app |
| Booleans and enums in the form | Tri-state strings `""`, `"true"`, `"false"`; `run_mode`, `default_visible_tab`, theme and density as free strings. | `Option<bool>` and enums. | Rune app |
| Appearance stored per daemon | Theme and colors change when the user switches machine. A half-removed per-machine copy still exists in the prefs type. | Decide once: per machine or shared. Then one home. | Owner decision |
| Keybindings | A string mini-language with aliases and three separators (`;`, newline, `,`). The settings row shows the internal alias as its description. | `Map<CommandId, Vec<Chord>>` with typed chords (§2). | Rune app (WP-03, WP-04) |

## 5. Prose and display text used as data

The client recovers structure from text meant for people. Each of these
breaks when the wording changes. A3 §12(b), A4 §10(b).

| What | How it is parsed today | Proposed fix | Owner |
|---|---|---|---|
| Pull request readiness (`get_pull_request_readiness`) | A prose document read with regexes: `State:`, `Review decision:`, `Merge state:`, a `Checks:` section with rows `name: status - detail`. `detail` is assumed to be a URL and opened. | `PullRequestReadiness { state, review_decision, merge_state, checks: [{ name, status, url }], attention: [...] }`. | Daemon |
| Recent commits (`get_recent_commits`) | `git log --oneline --decorate` text, split on the first space, with a regex that cannot tell `(refs)` from a subject that starts with a parenthesis. | `[{ sha, short_sha, refs, subject }]`. | Daemon |
| Processes (`get_workspace_processes`) | One preformatted text blob. | Typed rows. | Daemon |
| Diff truncation | A prose line appended to the diff, detected as "prose after the last file" (`crates/core/src/archcar/server.rs:6791-6803`). Checkpoint compare has a real `truncated` flag that the client turns back into text. | `{ diff, truncated, limit_bytes }` on every diff reply. | Daemon |
| Tool cards in chat | The verb comes from the first word of the card title; "capitalised or contains an underscore" means a tool name; `title === "Asked subagent"` is a type test; a 200-line shell tokenizer guesses whether a command is read-only. | The projection row carries `{ tool, verb, target, read_only }`. | Daemon |
| Subagent reports | Found by the English marker "The report follows:". | A typed field. | Daemon |
| Attachments in sent messages | `{name.ext}` markers found by regex with a hard-coded extension list. Two regexes that must agree already differ. The path is then guessed from the file name. | Messages carry structured attachment references. | Daemon |
| Archductor watch digests | Parsed from `[Archductor watch]` prose; tone inferred from English phrases ("is waiting for input", "looks stalled"). | A structured digest in the message. | Daemon |
| Current-chat context | Cut out of markdown with `/## Current chat\n\n([\s\S]*?)(?=\n## \|$)/`. | A dedicated field. | Daemon |
| Summary authorship | Inferred from `source_refs` strings `"human:desktop"` and `"archductor:agent"`. | An `author` enum. | Daemon |
| Hidden blocks in messages | Stripped by tag-name regex at render time. | The projection omits them. | Daemon |
| Plan de-duplication | Exact comparison of body text. | Ids. | Daemon |
| Todo status | A free string collapsed to "done or not"; `source === "context"` as a magic value. | Enums. | Daemon |
| Check verdicts | Four different word lists in four files (`success\|passed\|passing\|pass`, `failing\|failed\|failure\|error`, `pending\|running\|queued`, …). | One `CheckVerdict` enum decoded once. | Daemon; Rune app adapter |
| Install links | Keyed by the tool's display name. | Keyed by a tool id from the readiness reply. | Daemon |

## 6. Errors as strings

Behavior depends on matching the text of an error message. A1 §7b,
A2 §13(b), A5 §12(b).

| Match | Where it decides |
|---|---|
| `startsWith("no repository here has remote")` | Workspace import offers to clone |
| `=== "stage at least one file before committing"` | Commit flow |
| `startsWith("switched daemons")` | Daemon update polling |
| Prefix "This conversation moved from daemon " | Transfer state |
| `includes("mid-turn")` | Daemon update card shows "update anyway" |
| `/unknown variant\|unknown request\|unsupported/i` | Treats the daemon as too old for a feature |
| `includes("Full Disk Access")` | Shows the macOS file-access card |
| `/signature\|not signed\|codesign/i` | Updater signature failure message |
| `includes("Host key verification failed")` and other ssh stderr text | ssh transport errors |
| `"archcar authentication failed"` | Tailscale probe |

**Proposed fix.** The daemon's `error` reply gains a stable `code` beside
`message`, and a capability list at connect time replaces the
"unknown variant" test. In the Rune app, a typed error enum; substring
matching survives only at the two boundaries that have no alternative (ssh
stderr and the OS updater), each in one function with tests. Owner: daemon
for codes and capabilities; Rune app for the enum (WP-01).

The same messages are also shown to users unchanged, wrapped as
"<Label> failed: <message>". User-facing text should come from the strings
module, chosen by error code.

## 7. The same logic in TypeScript and in Rust

Each of these is a second (sometimes third) implementation that must
agree with the first. In the Rune app they become calls into
`archductor-core`. A1 §7d, A2 §13(d).

| Logic | TypeScript | Rust |
|---|---|---|
| Socket and state paths, service-unit parsing, saved machines, remote config, ssh address parsing | `desktop/electron/archcar.ts` (the file says it is a port in a dozen comments) | `crates/core/src/paths.rs`, `crates/core/src/archcar/remote.rs` |
| Tailscale peer discovery | `desktop/electron/tailscale.ts` | core |
| File-access probing | `desktop/electron/fileAccess.ts` | core |
| Workspace file listing with the same skip list and 400 cap | `desktop/electron/main.ts:80-131` | `crates/core/src/workspace.rs` |
| Workspace transfer and import between two daemons (about 520 lines) | `desktop/src/store/actions.ts` | `crates/cli/src/main.rs` |
| Pairing validation and listen-address parsing | `desktop/src/pages/settings/pairingReadiness.ts` and `desktop/electron/pairing.ts` (two copies) | daemon |
| Version comparison | `desktop/electron/updater.ts` and `desktop/src/lib/update.ts` (two copies) | — |
| Achievement tier names | Two places in `desktop/src/pages/Achievements.tsx` | core |
| Accent table and appearance defaults | `desktop/src/store/appearance.ts`, `desktop/src/store/prefs.ts`, CSS | daemon defaults |

The transfer and import flow was the one that needed real work: it lived in
the CLI binary, not in core, so the app could not call it. WP-26 moved it to
`archductor_core::archcar::transfer`; the CLI and the Rune app both call it.
The TypeScript copy stays until the Electron app is removed.

## 8. Daemon files seen but not read

A search of `crates/` for state file names found these besides the ones
above. They were not opened for this document, so no problem is claimed.
Worth a look by whoever owns the daemon:

- `update-check.json`, `auto-update.json` (daemon self-update state)
- `archcar.log`, `archcar.service.log`, `pty-screens.log`
- `endpoint.lock`, `tool-shell.pid`
- SQLite `TEXT` columns that hold JSON: `payload_json`,
  `normalized_payload_json`, `raw_json`, `item_json`, `choices_json`,
  `questions_json`, `native_request_json`, `native_response_json`,
  `resolution_json`, `checks_counts_json`
  (`crates/core/src/storage.rs`). Storing provider payloads as JSON text
  is reasonable; the only ones that leak to clients as JSON-in-JSON are
  `layout_json` and `hidden_json` (§3).

---

# Part 2: Cleanup while porting (from the foundation)

Problems found in the Electron app (`desktop/`) and in the daemon while
building the Rune foundation. The Rune app must not carry them over
([QUALITY.md](QUALITY.md)). Each entry says what is wrong, where, and the fix.

"Rune" in the status column means the Rune app already does it the right way;
the Electron or daemon side is still to do. Add what you find while porting.

## Untyped or scattered data

| # | Problem | Where | Proposed fix | Status |
| --- | --- | --- | --- | --- |
| 1 | Device preferences are spread over many `localStorage` keys, each with its own shape and version suffix: `archductor.prefs.v1`, `archductor.workspacePanes.v2`, `archductor.workspaceTabs.v1` (superseded, still read), `archductor.terminalDock.expanded`, `archductor.update.dismissed.v1`, plus one key per persisted panel width. | `desktop/src/store/prefs.ts` and the stores beside it | One typed, versioned model in one file. | Rune: `settings::DevicePrefs`, with migrations and per-daemon view state keyed by `DaemonId` and workspace id. Add fields there; never a second file. |
| 2 | Settings travel as a TOML **string inside JSON** (`Settings { toml }`, `SettingsSource { toml }`), and Electron reads values back out with regular expressions instead of a TOML parser. | `crates/core/src/archcar/protocol.rs`; `desktop/src/pages/settings/toml.ts` (`readTomlValue`), `desktop/src/store/appearance.ts` | Add `GetViewSettings`/`SaveViewSettings` (and siblings) that carry core's typed `ViewSettings`. Keep the raw TOML only for the "edit as text" screen. | Open. Rune parses with core's `repository_settings_from_toml`, once, in `daemon::inventory`. |
| 3 | `ViewSettings` fields are free strings: `theme`, `accent_color`, `density`, `sidebar_layout`, `diff_preference`, `transcript_display`. | `crates/core/src/settings.rs` | Enums with serde in core. | Rune: parsed into `settings::Appearance`. Core still open. |
| 4 | Core's default accent is `#5b9dff`, a blue no surface draws; every surface treats "unset" as Champagne. Reading *effective* settings therefore gives the wrong accent, so clients read the settings *source* and apply their own default. | `default_view_settings` in `crates/core/src/settings.rs` | Make the core default `champagne`, then clients can read effective settings. | Open. Rune reads the source (`GetSettingsSource`) for this reason. |
| 5 | The accent presets are defined three times: `ACCENT_PRESETS` in `store/appearance.ts`, `ACCENT_HEX` in `store/prefs.ts`, and the CSS variant blocks. The accent itself has two stores (a `localStorage` pref and the daemon's `accent_color`). | `desktop/src/store/`, `desktop/src/styles/theme/15-accent-density.css`, `styles/polish/08-light.css` | One definition, one store (the daemon). | Rune: `theme::Accent`, read from the daemon only. |
| 6 | Workspace facts are free strings on the wire: `status` ("active", "archived", "deleting"), `pull_request_state`, `pull_request_checks` ("passing", "failing", "pending"). `InventoryChanged.scope` likewise. | `ArchcarWorkspaceSummary`, `ArchcarEvent` in `protocol.rs` | Serde enums in the protocol, with an `Unknown` catch-all for forward compatibility. | Rune: parsed in `domain::workspace`. Protocol still open. |
| 7 | Timestamps are typed `String` but hold epoch seconds, so `Date.parse` returns `NaN` and every client special-cases them. | `created_at`/`updated_at` across `protocol.rs` | A numeric field, or RFC 3339 text; either way one documented format. | Open. |
| 8 | `state/remote.json` and `state/clients.json` are read and written by both the TypeScript main process and Rust, with the schema declared in both. | the Electron main process and `crates/core/src/archcar/remote.rs` | Rust owns the files; clients ask the daemon. | Rune: uses core's client only and never opens these files. |
| 31 | Workspace ids are reused. `workspaces.id` is `INTEGER PRIMARY KEY` without `AUTOINCREMENT`, so deleting the newest workspace and creating another gives the new one the old id. Anything a client keys by id can attach to the wrong workspace. The summary carries no `created_at` to tell the two apart. | `crates/core/src/storage.rs` (`workspaces`), `ArchcarWorkspaceSummary` | `AUTOINCREMENT`, or a `created_at` on the summary. | Open. Rune tells a reused id by the worktree folder, which a rename does not change (`settings/view/reconcile.rs`). |
| 32 | A saved connection's id is derived from its label and only checked against connections saved right now, so removing one and saving another computer under the same label gives both the same id. | `ClientsFile::upsert` in `crates/core/src/archcar/remote.rs` | A random id minted once. | Open. Rune compares the daemon's `daemon_self_id` and clears the view when it changes. |
| 35 | A background task's `status` is a free string; the set is a constant array in core (`BACKGROUND_TASK_STATUSES`) that clients copy. | `BackgroundTask` in `crates/core/src/background_tasks.rs` | A serde enum with a catch-all. | Rune: parsed in `domain::background_task` (WP-21), with a test against core's array. Core still open. |
| 36 | `cancel_background_task` announces nothing, so another window, the CLI or the phone cancelling a task is not seen until the next read. Every other step a task takes is announced (`background_task_updated`). | `CancelBackgroundTask` in `crates/core/src/archcar/server.rs` | Broadcast `background_task_updated` on cancel. | Open. Rune follows the events and re-reads every 5 s only while the Dashboard shows a task still under way (`TASK_REFRESH_SECONDS`); the timer can go when the daemon announces a cancel. |
| 33 | A workspace being deleted is left out of `list_workspaces`, and comes back if the delete fails. A client cannot tell "being deleted" from "gone". | `list` in `crates/core/src/workspace.rs` (`status <> 'deleting'`) | List it with its `deleting` status, or announce the outcome in an event. | Open. Rune waits 30 days before forgetting a workspace it no longer sees. |

## Logic that lives in the wrong place

| # | Problem | Where | Proposed fix | Status |
| --- | --- | --- | --- | --- |
| 9 | What a workspace's state *means* (no changes, unpushed, checks failing, ready, merged...) is derived only in the Electron app. The CLI and iOS cannot show the same thing without copying it. | `desktop/src/lib/workspaceStatus.ts`, `workspacePrAction.ts` | Move to `crates/core`, used by every surface. | Rune: ported to `domain::git_state` with tests. Move to core, then delete both copies. |
| 10 | Sidebar ordering, archived filtering and fuzzy matching are client-side TypeScript. | `desktop/src/lib/sidebarWorkspaces.ts`, `fuzzy.ts`, `text.ts` | Same: core. | Rune: `shell::sidebar::model`, `domain::fuzzy`, `domain::text`. |
| 34 | Three classifiers say where a workspace stands, in three vocabularies: the Dashboard's columns (`bucketOf`), History's state (`stateOf`) and the status colour and label (`workspaceStatusKind`). They disagree: a workspace sits in "Review" under a "Running" stripe, a blocked task colours a card but does not move it to "Needs you", and History cannot say an agent is waiting. The CLI has no equivalent. | `desktop/src/pages/Dashboard.tsx`, `History.tsx`, `desktop/src/lib/workspaceStatus.ts` | One classifier in `crates/core`, used by every surface, with its stage on the workspace summary. | Rune: `domain::Stage` (found in WP-21), the only one, with a table test. Move to core, then delete it and the three Electron ones. |

## Styling

| # | Problem | Where | Proposed fix | Status |
| --- | --- | --- | --- | --- |
| 11 | The same token has several names with the same value (`--lc-*`, `--ui-*`, `--el-*`, `--surface-*`), built up over four ordered override passes whose import order is load-bearing. | `desktop/src/styles/` | One name per token. | Rune: `theme::Theme`. |
| 12 | About 400 hex colour literals, 14 font sizes and 8 font weights appear in component CSS; there is no spacing scale. | `desktop/src/styles/` | Tokens only. | Rune: enforced by `tests/quality/no_raw_literals.rs`. |

## Copy

| # | Problem | Where | Proposed fix | Status |
| --- | --- | --- | --- | --- |
| 13 | Section headings are upper-cased in CSS, buttons mix Title Case and sentence case, and "repo", "repository" and "project" name the same thing. | throughout `desktop/src` | Sentence case, one word per thing. | Rune: `strings.rs`, checked by `tests/quality/copy_style.rs`. |
| 14 | Daemon error text reaches people as written for logs. | `ArchcarResponse::Error { message }` | A typed error code beside the message, so clients can phrase it. | Open. Rune shows the message as sent, under a heading it controls. |

## Connection (found in WP-01)

| # | Problem | Where | Proposed fix | Status |
| --- | --- | --- | --- | --- |
| 15 | Core's client starts a missing daemon by running *the current executable* with `--archcar-serve`, which assumes every client is the CLI. A GUI client that ignores the flag opens a second window, which does the same again. | `spawn_sidecar` in `crates/core/src/archcar/client.rs` | Let the caller name the candidates, or try only `archcar` binaries. | Rune: `daemon::sidecar` answers the flag by becoming the real `archcar`. Core still open. |
| 16 | The daemon a client starts inherits the client's `PATH`. A GUI launch has a minimal one, so agents cannot find their tools; Electron worked around it with two copies of a login-shell lookup. | `spawn_sidecar`; `desktop/electron/archcar.ts`, `main.ts` | Core spawns the sidecar with `service_path_env()`. | Rune: `daemon::sidecar` passes `service_path_env()`. Core still open. |
| 17 | Client failures are `anyhow` chains written for logs. Callers cannot tell a timeout from a refused connection from a wrong token without reading text; the wrong-token line is a private constant. | `crates/core/src/archcar/client.rs`, `remote.rs` | A typed client error in core, and an error `code` in the `error` reply. | Rune: `daemon::error::classify`, the one place text is read (ssh's stderr, and the wrong-token line matched whole). |
| 18 | `ArchcarClient::subscribe` cannot be closed: its reader thread and socket live until the daemon ends the stream, even after the receiver is dropped. Each switch of machine leaves one behind. It also drops event types it does not know inside core, so a client cannot count or show them. | `crates/core/src/archcar/client.rs` | Return a handle that closes the stream; add an unknown-event arm to `ArchcarEvent`. | Open. Rune drops the receiver and moves on. |
| 19 | `ArchcarClient::send` retries some requests after a read timeout, so "30 seconds" can be 60, and a TCP connect to a silent host or an `ssh` child has no bound at all. | `crates/core/src/archcar/client.rs` | One deadline per request in core. | Rune: `daemon::Bounded` gives up at `Limits::request_timeout` whatever the transport does. |
| 20 | `ARCHDUCTOR_ARCHCAR_ENDPOINT` is honoured by the Electron app only. Core and the CLI do not read it, so it points the two at different daemons. | `desktop/electron/archcar.ts:208` | Drop it. | Decided (owner, 2026-12-22): dropped. The Rune app follows core and does not read it; the variable goes away with the Electron app. Do not add it to core. |
| 21 | The saved-machines file is written in two non-atomic steps (the list, then the `remote.json` mirror) and holds tokens in plain text. See §1. | `save_clients` in `crates/core/src/archcar/remote.rs` | As §1: temporary file and rename, tokens in the OS keychain. | Open (core). Rune writes only through `save_clients`, verifies a machine *before* writing, and reports a damaged file instead of overwriting it. |
| 22 | Pinned workspaces are remembered by bare name, so a pin on one machine shows on every machine with a workspace of that name. | `DevicePrefs::pinned_workspaces` | Key per-machine preferences by `DaemonId` (it has serde). | Open: WP-03. |

## Appearance (found while building WP-05)

| # | Problem | Where | Proposed fix | Status |
| --- | --- | --- | --- | --- |
| 23 | Nothing announces a settings change. A look saved from the CLI or another window is only seen at the next inventory refresh. | `ArchcarEvent` in `protocol.rs` | A `SettingsChanged { scope }` event. | Open. Rune re-reads the look on every inventory refresh, and Settings must send `Msg::Refresh` after it saves. |
| 24 | Appearance follows the machine the app is connected to, not the computer it runs on, so switching machine can change the theme and fonts. | `store/appearance.ts`; the daemon's app-shared settings | Owner decision 8 in PARITY.md: read it from this computer's daemon always. | Done in Rune. `daemon::inventory::read_view` always asks this computer's daemon, through a pinned wire when another machine is selected, and the look is remembered on this device. One constant, `LOOK_OWNER`, holds the decision. Electron unchanged. |
| 25 | Core's default colours (`default_view_colors`) are a third palette that no surface draws (`#191919`, `#5b9dff`, a grey "success"). Reading effective settings would pin them over the real theme. | `crates/core/src/settings.rs` | Remove the defaults from core, or make them the real dark palette. | Open. Rune reads the settings source, where only what a person set appears. |
| 26 | A colour a person sets is used as written in dark and in light. A light background chosen in dark mode stays when the system goes light, usually with unreadable text. | `[customization.view.colors]` | Store overrides per mode: `colors.dark`, `colors.light`. | Open. Rune keeps the behaviour (parity) and picks readable text on a custom accent by contrast. |
| 27 | Several default tokens missed WCAG AA: muted text on a selected row (4.0 to 4.1:1), error text on a popover (4.4:1), chip text on its tint in both modes (3.7 to 4.4:1), every branch-state hue in light mode (about 2:1, never restated for light). | `polish/01-foundation.css`, `polish/08-light.css`, `motion/03-pr-state.css` | Hold every text-on-surface pair to AA in a test. | Rune: `theme::tests`. Dark `text.label` is `#a6a6af` (was `#9d9da6`), light is `#5c5c64` (was `#67676f`), dark `status.error` is `#ea767a` (was `#e5676b`); chips and light branch hues were restated. Electron is unchanged. |
| 28 | The terminal read its colours once, from the dark defaults, so it stayed dark in the light theme and ignored later changes. ANSI output used the parser's fixed RGB values. | `store/appearance.ts:343-353`, `pages/TerminalPanel.tsx` | Tokens that follow the theme. | Rune: `theme.terminal`, `theme.ansi`. |
| 29 | Workspace status colours are hex strings in TypeScript applied as inline styles; tier and branch-state colours are literals in feature stylesheets. None follows the theme or accent. | `lib/workspaceStatus.ts`, `theme/40-achievements.css`, `motion/03-pr-state.css` | Named tokens. | Rune: `theme.workspace`, `theme.tier`, `theme.git`. |
| 30 | The font size setting moved only the rules that read the variable; about 420 `font-size` literals ignored it. `--code-size` was defined as 12.5 and always overridden to 13. | `desktop/src/styles/` | One scale from one base. | Rune: `theme::typography`, scaled when a style is drawn. Code is 13. |

## Window and operating system (WP-28)

| # | Problem | Where | Proposed fix | Status |
| --- | --- | --- | --- | --- |
| 31 | Listing a repository's GitHub issues and pull requests, and resolving its owner's avatar, run `gh` and `git` in the desktop app, so they only work when the repository is on the same computer as the app. Under a remote machine the list is refused and avatars go blank. | `desktop/electron/main.ts` (`gh:list-work`, `gh:repo-avatar`) | Daemon requests for both, so they work wherever the repository lives and the CLI can use them too. | Open. Rune: `os::github`, guarded by `os::open::availability`. |
| 32 | The login-shell `PATH` is worked out twice in Electron (two caches), blocks the main thread for up to 3 seconds, and joins with `:` on Windows. Core's own `git` calls use the process `PATH`. | `desktop/electron/main.ts`, `desktop/electron/archcar.ts`; `repository_remote_url` in `crates/core/src/workspace.rs` | One implementation in core, used by the daemon spawn, the CLI and the app. | Rune: `os::host`, once, off the UI thread, platform separator. Move to core. |
| 33 | The link policy for agent output (what opens outside, what becomes a file tab, what is refused) exists only in the desktop app. | `desktop/src/lib/externalLinks.ts` | Core, so the iOS app and any other surface refuse the same links. | Rune: `os::links`, with the table as a test. Move to core. |
| 34 | `desktop.log` grows without bound and takes any string as a category. | `desktop/electron/main.ts` | Rotation and a category enum. | Rune: `os::log` writes `logs/rune-desktop.log`, 1 MiB per file, three old files kept. |
| 35 | Two exported functions named `workspaceFilePath` that convert in opposite directions. | `desktop/src/lib/externalLinks.ts`, `desktop/src/lib/openWith.ts` | Two names. | Rune: `os::links::workspace_file` (link to relative path) and `os::open::absolute_path` (relative path to absolute). |
| 36 | Editor names live in the renderer and their commands in the main process; a missing editor fails as "Open in VS Code failed: spawn code ENOENT". | `desktop/src/lib/workspaceOpenApps.ts`, `desktop/electron/main.ts` | One typed table; errors that say what to do. | Rune: `os::editors`. On macOS an editor installed without its launcher is started through its app bundle. |

## Workspace panels (found in WP-19)

Numbered `P` so they do not collide with rows other packages add.

| # | Problem | Where | Proposed fix | Status |
| --- | --- | --- | --- | --- |
| P1 | `get_workspace_processes` answers with one block of text for people (`Runs`, `#3 exited pid=… exit=1 started=… log=…`). A client that wants rows, a status colour, or "is the run script running" has to read that text. | `workspace_processes_text` in `crates/core/src/archcar/server.rs` | Typed rows: `{ kind, id, label, status, pid, exit_code, started_at, log_path }`. | Rune: `domain::processes`, the one reader, with tests. A line it cannot read is shown as written, never dropped. Daemon still open. |
| P2 | The current chat's context is a `## Current chat` heading inside the briefing markdown. | `ContextBriefing.markdown` | A `current_chat` field on the briefing. | Rune: `domain::context::current_chat_section`. Daemon still open. |
| P3 | Who wrote a summary is inferred from `source_refs` strings; a person's save is marked by the client sending `human:desktop`. | `Summary.source_refs`, `SaveSummary` | An `author` enum set by the daemon; the client says who is saving, not which string to store. | Rune: `domain::context::SummaryAuthor`, built on core's own helpers. Daemon still open. |
| P4 | Task status, todo status and todo source are free strings (`in_progress`, `open`, `context`). A status a client does not know is shown as "to do" in Electron and silently loses its meaning. | `Task.status`, `Todo.status`, `Todo.source` | Serde enums with an unknown arm. | Rune: `domain::work_items`, which keeps an unknown status and shows it as sent. Protocol still open. |
| P5 | The merged list of tasks and todos, and its order (blocked first, done last), is built in the desktop app. | `desktop/src/pages/WorkspaceIntel.tsx` | Core, so the CLI and iOS list the same work in the same order. | Rune: `domain::work_items::merge` with tests. Move to core, then delete both copies. |
| P6 | Todos cannot be finished or removed through the daemon: there is `AddTodo` and `ListTodos` only. | `ArchcarRequest` | `UpdateTodo`, `DeleteTodo`. | Open. Rune shows a todo's status and offers no control it cannot honour. |
| P7 | Context added from another source (`source != "local"`) is stored and returned but no surface shows it. | `ListContextAttachments` | Decide whether it is shown read-only. | Open. Rune lists local entries only, as Electron does. |
| P8 | Timeline event kinds are free strings (`branch.pushed`, `checkpoint.created`). | `ArchcarTimelineEvent.kind` | An enum, or a documented `area.verb` form. | Rune: `domain::context::TimelineArea` reads the part before the dot and has an "other" arm. |
| P9 | Restoring a checkpoint discards uncommitted work and deletes untracked files with no confirmation in Electron, and the daemon cannot say what will be lost. | `RestoreCheckpoint`; `desktop/src/pages/WorkspaceTabs.tsx` | A dry-run reply listing the files that would change. | Rune asks first and names the checkpoint and the count of changed files from the inventory. The exact list is still open. |
| P10 | Run-script output arrives with terminal colour codes, which Electron shows as written. | `GetWorkspaceRunLog` | Send plain text, or mark the encoding. | Rune: `domain::processes::plain_log` strips them and shows the last 300 lines. |
## Sidebar (WP-06)

| # | Problem | Where | Proposed fix | Status |
| --- | --- | --- | --- | --- |
| 37 | The sidebar is one 793-line component holding the list, every row menu and the state of every dialog they open. | `desktop/src/components/Sidebar.tsx` | One file per part. | Rune: `shell/sidebar/` — `model` (what is listed), `rows`, `repository`, `machine`, `menus`, `peeks`, `ask` (questions), `update` (requests). |
| 38 | A repository row folds on a click but has no role and no keyboard action; its menu is right-click only. | `desktop/src/components/Sidebar.tsx` | A button role, and a way in from the keyboard. | Rune: the heading is a button that says expanded or collapsed; two buttons on it are Tab stops (new workspace, and the repository menu, which can also fold the group). |
| 39 | Menu items put an ellipsis on some actions that act at once and leave it off some that open a dialog. | Sidebar and workspace menus | Ellipsis only when the item opens a dialog. | Rune: `strings/sidebar_menus.rs` states the rule and follows it. |
| 40 | The switcher says "Pinned by ARCHDUCTOR_ARCHCAR_REMOTE" when the app was started for one machine. | `desktop/src/components/ClientSwitcher.tsx` | Say what it means for the person. | Rune: "Archductor was started for this machine only, so it can't switch to another". |
| 41 | The sidebar's resize grip cannot be a Tab stop: rune-kit draws it 6 points wide, which fails the 24-point target audit once it is focusable. The width is pointer-only. | rune-kit `SplitView` grip | A wider hit area for the grip in rune-kit, then `grip_tab_stop(true)` with the theme's resize steps. | Open. |
| 42 | Workspace actions (rename, duplicate, archive, delete) are wanted wherever workspaces are listed, not only in the sidebar. | Rune pages that list workspaces (WP-21) | One set of menu entries. | Rune: `shell::sidebar::menus` is public for this; moving it under `ui` or `commands` is for whoever needs it second. |

## Host setup (WP-27)

Row numbers here may collide with rows other packages add in parallel; renumber at merge.

| # | Problem | Where | Proposed fix | Status |
| --- | --- | --- | --- | --- |
| 37 | "Agents are mid-turn" is a refusal like any other, told apart only by its wording. Electron branched on `feedback().includes("mid-turn")`. | `ApplyUpdate` in `crates/core/src/archcar/server.rs`; `desktop/src/store/daemonUpdate.ts` | A typed refusal: `UpdateRefused { reason: AgentsBusy { workspaces } }`. | Open in core. Rune reads the wording in one function, `host_setup::daemon_update::adapter::classify`, with a test; nothing else looks at the text. |
| 38 | The pairing payload (`v`, `label`, `token`, `address`) is defined in the desktop app, and again in the phone app that reads it. | `desktop/electron/pairing.ts` | One struct in core, used by the desktop app, the CLI (`archductor remote pair`) and the phone app's reader. | Open. Rune: `host_setup::pairing::code::Payload`, the only writer. |
| 39 | The access token was a plain string in renderer state, shown in a text field and written to the debug log by any code that logged the response. | `desktop/src/components/settings/PairPhoneCard.tsx` | A type that cannot be printed. | Rune: `host_setup::secret::Secret`. No `Display`, `Clone` or serde; `Debug` prints a placeholder. The token is never drawn as text: it leaves only to the clipboard (marked secret, cleared after a minute) and into the pairing code. There is no "show token" control. A test searches every tree, dump, debug print and log line for it. |
| 40 | The service manager is a free string (`launchd`, `systemd`, `scheduled-task`, `unsupported`) and Electron printed it raw: "launchd: running". | `ServiceStatus.manager` in `crates/core/src/service.rs` | Send the enum core already has (`ServiceManager`). | Open in core. Rune decodes it once, in `host_setup::service`, and shows words. |
| 41 | The listen address was parsed in three places with three rules ("Port or host:port…"), and pairing re-parsed it by splitting on the last colon. | `BackgroundServiceCard.tsx`, `pairingReadiness.ts`, `electron/pairing.ts` | Parse once into a type. | Rune: `host_setup::listen::{ListenChoice, ListenAddress}`. The daemon still takes and returns a string; a typed field in `InstallService` and `ServiceStatus` would finish it. |
| 42 | Install links for missing tools were looked up by the row's display name. | `desktop/src/components/SetupReadiness.tsx` | The daemon sends a stable `kind` (and the link) with each row. | Open in core. Rune: one adapter, `host_setup::readiness::links`. |
| 43 | Usage `status` and `severity`, sync action `kind` and the setup row `action` are strings with a fixed set of values. | `provider_usage.rs`, `skill_sync.rs`, `doctor.rs` | Enums on the wire. | Open in core. Rune decodes each at the boundary into an enum with an `Unknown` case. |
| 44 | An empty list in `SyncSelection` means "everything", so "none of the skills, one MCP server" cannot be said. Electron sent the empty list and synced every skill. | `crates/core/src/skill_sync.rs` | `Option<Vec<String>>`, or an explicit `All`/`Only` enum. | Open in core. Rune sends a list holding one empty name to match nothing. |
| 45 | Four cards each carried their own busy flag, feedback string and error string. | `BackgroundServiceCard`, `DaemonUpdateCard`, `PairPhoneCard`, `McpRegistrationCard` | One component. | Rune: `ui::AsyncRow` for every action, `host_setup::fetched::Fetched` for every read, `host_setup::card::Card` for the frame. |
| 46 | Removing the service, replacing the token, removing a registration and "Update anyway" happened on one click. | the same cards | Ask first. | Rune: each goes through `overlay::ask`, with Cancel focused. |
| 47 | The pairing window was an unthemed, unfocusable frameless window with no way to close it from the keyboard. | `desktop/electron/pairing.ts` | A real window. | Rune: a shared Rune window in the app's theme, focus on its Close button, closed by Escape. The code is always drawn dark on light so a scanner reads it in dark mode. |
| 48 | Each card had its own words for the same states ("OK", "Active", "Installed", "Healthy") and its own refresh verb ("Refresh", "Recheck", "Reload"). | host setup cards | One vocabulary. | Rune: the status words in `strings/host_setup.rs`, one `Refresh`. |
| 49 | Rune has no call for this computer's name or its network addresses. | `host_setup::pairing::reach` | A Rune API, or a core helper shared with the CLI. | Rune app: runs `hostname`, and reads the routing table through unsent UDP sockets. |


## Attention and Achievements (found in WP-22)

| # | Problem | Where | Proposed fix | Status |
| --- | --- | --- | --- | --- |
| 40 | `AttentionKind` is a closed serde enum. One kind this build has not heard of, from a newer daemon, fails the decode of the whole reply, so the page shows "not understood" instead of the queue. Electron and iOS draw such a row as "Needs attention". | `crates/core/src/attention.rs` | An `Unknown` variant with `#[serde(other)]`, as the other open sets have. | Open (core). Rune matches the enum exhaustively, so adding the variant is a compile error to fix, not a silent gap. |
| 41 | The three urgency tiers (rank 0 to 1, 2 to 4, 5 and up) are a contract between surfaces that exists only as a comment. Electron, iOS and now Rune each carry the cut points. | `desktop/src/pages/Attention.tsx`, the iOS app, `screens/attention/model.rs` (`Tier::of_rank`) | Core derives the tier and sends it on the item; the CLI can then group the same way. | Open (core). |
| 42 | An attention item says what it is about by workspace *name* and repository *name*, and a task with no workspace is listed under its repository's name. Clients guess whether a row can be opened by matching both names against the inventory; a workspace named like its repository cannot be told from the placeholder. | `AttentionItem` in `crates/core/src/attention.rs` | `workspace_id: Option<i64>` on the item: present means "open this", absent means "nothing to open". | Open (daemon). Rune: `Target::of`, one function, and the row says why it cannot be opened. |
| 43 | A daemon too old to know `list_attention` or `get_achievements` answers with serde's "unknown variant" text. Electron matched that text; Rune does not match error text outside `daemon::error`, so the page shows the daemon's sentence under its own heading. | `ArchcarResponse::Error`; see §6 | The stable error `code` and connect-time capabilities proposed in §6. Then `DaemonError` gains "this machine's Archductor is too old for this page". | Open (daemon, then `daemon::error`). |
| 44 | Achievement tier names were written out twice in the Electron page and once in core. | `desktop/src/pages/Achievements.tsx`, `TIER_NAMES` in `crates/core/src/achievements.rs` | One list. | Rune: reads `TIER_NAMES` and the daemon's own `tier_name`; tier colours are `theme.tier`. |
| 45 | The same store skeleton (value, error, in-flight flag, one owed re-read, daemon-epoch guard, reset) was written three times, for attention, achievements and Archductors. | `desktop/src/store/attention.ts`, `achievements.ts`, `archductors.ts` | One generic type. | Rune: `state::Resource<T>`, with `state::Deadline` for waits on the app clock. |
## Settings screen (WP-24)

| # | Problem | Where | Proposed fix | Status |
| --- | --- | --- | --- | --- |
| 37 | Settings TOML was edited with regexes and line splicing; the key went into a regex unescaped, and lists, inline tables, dotted keys and multi-line strings could not be read. | `desktop/src/pages/settings/toml.ts` | A format-preserving TOML library. | Rune: `settings::SettingsSource` (`toml_edit`). A value it cannot show in one field is left alone and the row says so. |
| 38 | Saving wrote back the whole text loaded when the page opened, so a change made by the CLI or another window in the meantime was lost. Switching repository or layer dropped unsaved edits without asking. A failed load put `# failed to load source` in the draft and Save wrote edits on top of it. | `desktop/src/pages/Settings.tsx` | Read, change the edited keys, write; confirm before discarding; no editing on a failed load. | Rune: `screens/settings/repository`. The daemon still takes the whole layer, so two saves in the same instant can still race: a `set_setting {key, value}` request would close that. Open. |
| 39 | Seventeen near-identical row blocks; booleans as `"" \| "true" \| "false"` and enums as free strings; headings in Title Case beside sentence-case ones. | `desktop/src/pages/Settings.tsx` | Rows as a table of key, kind and label. | Rune: `screens/settings/repository/table.rs`, typed `SettingValue`. |
| 40 | The page showed no sign of where a value came from: an empty field could mean "not set anywhere" or "set in a layer under this one". | `desktop/src/pages/Settings.tsx` | Show the origin per row. | Rune: each row says "Set here", "From the shared settings" or "From every repository", and shows the inherited value in the empty field. |
| 41 | Settings search matched section names and hand-written keywords, some for features that do not exist; it never found a row. | `desktop/src/pages/settings/SettingsControls.tsx` | Search the rows. | Rune: `screens/settings/search.rs` builds its index from the tables the sections draw from. |
| 42 | Shortcuts were typed as free text, saved on every keystroke with no validation, conflict warning or reset; a taken chord was silently stolen; the row described itself with an internal id. | `desktop/src/pages/settings/shortcuts.ts`, `desktop/src/lib/shortcuts.ts` | Record the keys; refuse a taken chord and say who has it; reset per row. | Rune: `screens/settings/general/shortcuts.rs`. |
| 43 | Model names for display are worked out in TypeScript (`modelLabel`); core has the model list but keeps its labels private, so each surface words them itself. | `desktop/src/lib/models.ts`, `crates/core/src/model_registry.rs` | Core exposes the label with the id. | Rune reads `model-corpus.json` in `domain::models`, with a test that it lists what core lists. Move to core. Open. |
| 44 | The app's update check calls GitHub from the desktop app while the daemon keeps its own record of the latest release. | `desktop/src/lib/update.ts`, `desktop/electron/main.ts` | One source for "what is the latest version". | Rune: a released app reads its own signed feed (`os/updater`, WP-29); a build from source asks the daemon (`get_update_status`). One comparison, core's `compare_versions`. |

## Pull request strip and Checks panel (WP-17)

| # | Problem | Where | Proposed fix | Status |
| --- | --- | --- | --- | --- |
| 45 | Pull request readiness reaches clients as prose. The app splits lines on `: ` and ` - ` to find the review decision and each check, so a check named `CI: deploy - preview` can be read wrong, and any change of wording breaks the panel silently. | `GetPullRequestReadiness` in `protocol.rs`; `desktop/src/lib/prReadiness.ts` | A typed reply: review decision, merge state, and a list of checks with name, status and link. Keep the prose for the CLI. | Open. Rune: `domain::pull_request::readiness`, the one place the prose is read, with the report as a test fixture. |
| 46 | Three check verdicts with three vocabularies: `ArchcarChecksSummary.check_status` is a process state (`running`, `exited`, `stopped`) in a field named like a result, the pull request rollup is `passing`/`failing`/`pending`, and Electron kept a third `"passed" \| "failed" \| "running"` union of its own. | `protocol.rs`; `WorkspacePrBar.tsx`, `WorkspaceTabs.tsx` | One verdict enum on the wire; rename `check_status` to say it is a process state, and send the exit result. | Rune: one `CheckVerdict` for the strip, one `Outcome` for a row. `ChecksSummary::from_wire` is where the process state is told from a verdict. The wire is unchanged. |
| 47 | "Which button does this workspace need" is decided in the desktop app: the action table lives in TypeScript and the CLI has no equivalent. The daemon already owns the prompts behind each action. | `desktop/src/lib/workspacePrAction.ts` | Core: a `next_git_action(workspace)` beside `WorkspaceGitAction`, so the CLI can print the same next step. | Open. Rune: `domain::pull_request::standing`, with the table as a test. Move to core. |
| 48 | Putting a request to the agent takes four requests the client must order itself (list chats, make one if needed, get the prompt, start the session, queue the input), written out three times in Electron with small differences. | `WorkspacePrBar.tsx`, `WorkspaceTabs.tsx`, `TerminalPanel.tsx` | One daemon request: `AskAgent { workspace, action, thread_id? }` that returns the chat it used. | Open. Rune: `screens/workspace/pull_request/agent.rs` is the one place for this package; WP-18 has the same steps for its setup prompt behind its own seam. Merge the two when WP-09 lands its chat API. |
| 49 | Nothing announces that a check or run script finished, or that GitHub changed a pull request, so every client polls: the summary every 10 or 60 seconds and GitHub every 60. | `ArchcarEvent` | Events for a script finishing and for a pull request refresh that found a change. | Open. Rune polls only the workspace on screen, pauses the summary read while the window is away, and keeps the cadence in `domain::pull_request::cadence`. |
| 50 | The strip's buttons read as if they ran git ("Merge", "Push") but only send a prompt to the agent; "PR" and "pull request" were mixed, and states were labelled "Clean", "…" and "local". | `WorkspacePrBar.tsx` | Say what the button does. | Rune: every tooltip starts "Asks the agent in chat"; the copy is in `strings::pull_request`. Electron unchanged. |

## Repository and workspace dialogs (WP-20)

| # | Problem | Where | Proposed fix | Status |
| --- | --- | --- | --- | --- |
| 51 | Nothing reports whether the daemon can reach Linear. Electron showed "Needs key" from a renderer-side guess; a create from a Linear issue is the first time anyone finds out. | `ArchcarRequest`; `NewWorkspaceDialog.tsx` | A daemon request that says whether Linear (and GitHub) are set up on that machine. | Open. Rune says "Not checked" for Linear instead of guessing, and shows the daemon's refusal inline. |
| 52 | An agent's support level is a free string (`full`, `partial`, `basic`, `none`) that every client compares by hand. | `AgentProviderSummary::tier` in `protocol.rs` | An enum in core. | Open. Rune reads it in one place, `screens::dialogs::agents`. |
| 53 | Background tasks accept only `codex` and `claude`, checked by name in core, while the agent list marks others as managed. Electron hard-coded the same two names and took extra agents as a comma-separated string. | `start_background_task` in `crates/core/src/background_tasks.rs`; `NewBackgroundTaskDialog.tsx` | Core decides from the registry (`managed`), or the agent list carries a `background` flag. | Open. Rune offers every managed agent from the daemon's list and shows the daemon's refusal inline for one it turns down. |
| 54 | The workspace summary does not carry the workspace's default agent, so a dialog cannot show the current choice before changing it. | `ArchcarWorkspaceSummary` | Add `default_agent_provider`. | Open. Rune's picker starts with nothing chosen. |
| 55 | Archive and delete ran on one click from the workspace dialog, while the sidebar menu asked first. "Delete (remove worktree)" exposed the daemon's flag as a label. | `WorkspaceActionsDialog.tsx` | Ask every time; say what is lost. | Rune: `workspace_actions::Action::confirmation`. Deleting a branch asks too. |

## Files (found in WP-16)

| # | Problem | Where | Proposed fix | Status |
| --- | --- | --- | --- | --- |
| 37 | Why a file cannot be edited (binary, too large, not UTF-8, not a file, outside the workspace) arrives as an English sentence, so a client must match prose to say it its own way. | `WorkspaceManager::read_file` in `crates/core/src/workspace.rs` | An error code per reason, with the size as a field (section 6). | Open. Rune: `domain::workspace_file::FileRefusal::from_error` is the one place that reads the sentences; unknown ones are shown as sent. |
| 38 | The file list is cut at a number the client has to know: the reply carries neither the cap nor whether it was reached. Electron repeated the cap as a literal to guess. | `WorkspaceManager::list_files(name, cap)` and its daemon caller; `ArchcarResponse::WorkspaceFiles` | Add `truncated` (or the total) to the reply. | Fixed: the reply says `truncated`, and the Files panel and `archductor archcar workspace-files` say so too. The limit is 20,000 files (was 400). |
| 39 | Writing a file has no check that it is still what was read: an agent's edit made between read and save is overwritten silently. | `ArchcarRequest::WriteWorkspaceFile` | Send the hash (or mtime) that was read; refuse on mismatch. | Open. Rune reads again and compares just before it writes (`file_tab::update::save`), which narrows the gap but cannot close it. |
| 40 | A review comment's state is a free string (`"open"`, `"resolved"`). | `ReviewComment::status` | An enum on the wire. | Open. Rune: `domain::workspace_file::CommentState`, unknown values drawn without a state pill. |
| 41 | Which language a path is, and what it is called, was decided by three hand-kept tables in Electron (highlight languages, preview types, icon theme), with approximations such as TOML drawn as INI. | `desktop/src/lib/highlight.ts`, `desktop/src/pages/chat/FileViews.tsx` | One table. | Rune: `domain::language` over the kit's grammar lookup. Move the display names to core if the CLI ever names languages. |
| 42 | The file tab's Diff view asks for the whole diff text of one path and draws it as plain coloured text. | `file_tab::seams` | WP-15's diff viewer. | Stand-in until WP-15 (#344) lands. |

## Diffs and changes (found while porting WP-15)

| # | Problem | Where | Proposed fix | Status |
| --- | --- | --- | --- | --- |
| 56 | A diff cut short at 200,000 bytes ends in a prose line, `[Diff truncated after N bytes. Open the file for full context.]`. Electron finds it as "prose after the last file" and prints it as a note. | `truncate_diff_for_render` in `crates/core/src/archcar/server.rs` | `WorkspaceDiff { diff, truncated, limit_bytes }`, as `CheckpointDiff` already has. | Rune: read in `domain::patch` only, by the exact wording, with tests. Protocol still open. |
| 57 | A commit's diff is `git show` text: the author, date and message are prose above the patch, followed by a `--stat` table. | `CommitDiff { diff }` in `protocol.rs` | `CommitDiff { commit: { sha, author, date, subject, body }, diff }`, the date in the protocol's one timestamp format. | Rune: `domain::patch::CommitHeader`. The date is shown as git wrote it. Protocol still open. |
| 58 | Recent commits are `git log --oneline --decorate` text. Whether `(name) rest` is a ref or the start of a subject cannot be told from the text alone. | `RecentCommits { log }` | `[{ sha, short_sha, refs, subject }]`. | Rune: `domain::commits`. A leading group is read as refs only when git must have written it (`HEAD`, `tag:`, a `/`, or the workspace's own branch). Protocol still open. |
| 59 | A changed file's place in the index is three booleans (`staged`, `unstaged`, `untracked`), which allow combinations that mean nothing. Electron asks for them and shows none. | `DiffFileSummary` in `crates/core/src/workspace.rs` | One enum. | Rune: `domain::changes::Staging`, shown on the row. Core still open. |
| 60 | Reading a workspace's changes or diff marks it "viewed" in the daemon, so a client cannot keep a background workspace fresh without also clearing its unread state. | `note_workspace_viewed` in `server.rs` | A separate "mark viewed" request. | Rune: panels re-read only for the workspace on screen. Daemon still open. |
| 61 | The lines folded between two hunks can only be opened where the working tree is the diff's new side (all changes, uncommitted). There is no request for a file as it was at a commit. | `ReadWorkspaceFile` | `ReadWorkspaceFile { revision }`. | Rune: a commit's folds stay closed. Daemon still open. |

## Chat timeline (found while building WP-09)

| # | Problem | Where | Proposed fix | Status |
| --- | --- | --- | --- | --- |
| 56 | One refresh of a chat is four requests (`get_chat_snapshot`, `get_chat_projection`, `list_provider_interactions`, `get_chat_plan`), and the snapshot sends every message again each time though only the reader's own are used. | `protocol.rs`; `desktop/src/store/chat.ts` | One `GetChatView { thread_id, limit }` that answers all four, without the message bodies a client does not draw. | Open (daemon). Rune: `chat/pull.rs` is the only caller, so it is one function to change. |
| 57 | `render_class`, `status` and `stream_state` cross the wire as strings. Core has the enums (`ProjectionRenderClass` and friends) with `as_str` but no parse, so every client matches on text. | `ArchcarProjectionItem` in `protocol.rs` | Send the enums (serde already names them), or give core a `from_str`. | Open (core). Rune: `domain::chat::RowKind::from_wire` decodes through core's own `as_str`, with an unknown arm, and a test fails when core adds a class. |
| 58 | A sent message has no id the daemon echoes, so a client cannot tell its optimistic copy from the daemon's except by comparing text. | `SendChatInput`; `desktop/src/store/chat.ts` (negative ids from the clock) | A client-generated id on the request, echoed on the message. | Open (daemon). Rune: an explicit pending list, retired by a newer message with the same visible text. |
| 59 | Hidden instructions ride inside the message text as tags (`archductor_metadata`, `archductor_hidden_instruction`, `tools-used-before-summary`, `archductor_attachment`) that every client must strip, each with its own list. | message bodies; `desktop/src/lib/timeline.ts` | Carry them as fields beside the text. | Open (daemon). Rune: `domain::chat::text::visible`, one list. |
| 60 | Message roles, thread statuses and approval modes are bare strings (`"user"`, `"closed"`, `"default"`, `"bypassPermissions"`). | `ChatMessageRecord`, `ArchcarChatThread`, `ArchcarChatSnapshot` | Enums in the protocol. | Open (core). Rune: each is named once, in `chat/pull.rs` and `domain/chat/thread.rs`. |
| 61 | Chat events carry ids only, so every token of a streaming answer costs a whole re-read of the chat. | `SessionMessagesUpdated` | Send the changed rows, or a cursor to read from. | Open (daemon). Rune: `chat/sync.rs` holds reads to one at a time, 250 ms apart. |

## Archductors (found while building WP-23)

| # | Problem | Where | Proposed fix | Status |
| --- | --- | --- | --- | --- |
| 68 | Watch updates are prose (`[Archductor watch] ...`) posted as a message from the reader, and what happened to each chat is an English phrase. | `digest_message` and `targets_changed_message` in `crates/core/src/archductors.rs` | A structured digest on the message, or at least a parser in core beside the writer, so the CLI and the app read it the same way. | Open (core). Rune: `domain::archductor_watch` is the only reader; an unknown shape is shown as its text. |
| 69 | `ArchductorTarget` is a closed enum in core, so a daemon that adds a kind makes an older client fail to decode the whole list. | `crates/core/src/archductors.rs` | An `Unknown` variant, as section 6 asks for open sets. | Open (core). Rune uses core's type and inherits this. |
| 70 | A watched chat's state is not in any list a client reads: only a chat the window has open is known. Electron's sidebar asked its own interaction store. | `Archductor.targets` | The daemon returns each target's state with the Archductor (it already computes `TargetChatState` for the watcher). | Open (daemon). Rune: a chat chip says a state only for a chat this window has open, in the workspace stages' words; otherwise none. |
| 71 | Electron's chips had a fourth status vocabulary ("needs input", "working", "idle", "not open"), shown by a dot's colour alone. | `desktop/src/components/ArchductorChips.tsx` | The one classifier. | Rune: `domain::Stage` and its words, with the dot beside the word. |
| 72 | An Archductor's chat has no model on `create_archductor`, so the first turn runs on the agent's default whatever the person usually picks. | `ArchcarRequest::CreateArchductor` | Accept a model, as `ensure_chat_thread_session` does. | Open (daemon). Rune: the dialog offers the agent only; the model is picked in the composer under the page, which applies from the next turn. |
| 73 | The composer finds a chat among the open panes' chats, so the Archductor's chat (in a hidden workspace no pane shows) needs a second lookup. | `composer::model::home`, `screens::archductor::chat` | One store of chat summaries keyed by chat id, whoever shows them. | Open (Rune). |

## Composer (found while building WP-11)

| # | Problem | Where | Proposed fix | Status |
| --- | --- | --- | --- | --- |
| 62 | How full a chat's context is rides on `ArchcarMessage`, which only `get_session_messages` returns: a client that draws from the snapshot and projection has to read every message again for one number. | `ArchcarMessage.context_usage`; `desktop/src/pages/chat/Composer.tsx` | Put the newest figure on `ArchcarChatSnapshot` (or the live session). | Open (daemon). Rune: `composer/sources.rs` reads it when a chat comes on screen and when a turn ends, not on every change. |
| 63 | Model, effort and fast mode can only be set on a live session (`set_session_*`), so a choice made before the first message has nowhere to go. Electron kept it in the component and never sent it. | `protocol.rs`; `Composer.tsx:186-210` | Let the chat thread take them (`SetChatModel { thread_id }`), as it already takes plan and approval mode. | Open (daemon). Rune: `composer/controls.rs` keeps the choice as owed and sends it when a session starts. |
| 64 | Whether an agent can be told to ask before each tool is not in the agent registry; Electron tested `provider === "claude"`. | `AgentProviderSummary`; `desktop/src/pages/chat/approvalMode.ts` | A capability on the registry row. | Open (core). Rune: one function, `composer::model::can_ask_first`. |
| 65 | A pasted attachment's kind is a bare string (`"image"`, `"file"`), and both saves answer `chat_paste_saved`. | `SaveChatAttachment` in `protocol.rs` | An enum for the kind. | Open (core). Rune: `composer/paste.rs` has the enum and names each word once. |
| 66 | A sent message keeps its files as `{name}` markers in the visible text, which the timeline turns back into chips by guessing the path from the name. | `visible_input`; `desktop/src/lib/fileChip.ts` | Send attachments as fields beside the text (see 59). | Open (daemon). Rune: the composer keeps typed chips until it sends and writes the two forms in `composer/document.rs`, the only place. |
| 67 | The effort words (`low`, `medium`, `high`) are free strings on the wire and a list compiled into each client. | `SetSessionEffort`, `ArchcarChatThread.effort_mode` | An enum in the protocol, or per-model choices from the registry. | Open (core). Rune: `domain::chat::Effort`. |

## Chat tabs (found while building WP-12)

| # | Problem | Where | Proposed fix | Status |
| --- | --- | --- | --- | --- |
| 68 | Listing a workspace's chats returns terminals and closed chats too, so every client filters the list itself. Electron wrote the filter three times. | `list_chat_threads` | The daemon lists what a chat pane shows, or takes a filter. | Open (core). Rune: filtered once, in `screens/workspace/chats.rs`, by `ThreadFacts::is_chat`. |
| 69 | Nothing is announced when a chat is opened, closed or reopened. A chat closed from the CLI stays on screen until the next read. | daemon events | `chat_thread_opened`, `chat_thread_closed`. | Open (core). Rune: the list is read again on session events, on every inventory read and when the window comes back. |
| 70 | The placeholder title of a new chat is a string each client sends and then recognises by comparing text. | `create_chat_thread { title }` | The title is optional; an unnamed chat has none. | Open (core). Rune: one constant, `strings::chat_tabs::NEW_CHAT`, compared in `domain::chat::tab::own_title`. |
| 71 | A message sent with attached context carries it as a text prefix the agent reads, and `{label}` markers in the visible text. | `domain/chat/context.rs` (was `lib/newChatContext.ts`) | A typed attachment list on the send request, so the CLI can attach the same things. | Open (core). Rune: built in one module, ready to move. |
| 72 | Closing a chat leaves its agent session running with no way to see it short of reopening the chat. | `close_chat_thread` | Decide: stop the session, or keep it and say so. | Open (owner). Rune: asks first when the agent is working, and says it keeps going. |

## Busy state, sound and notifications (WP-14)

Not numbered, so parallel packages do not collide on the next number.

- **Notification wording lived three times** (`desktop/src/lib/eventNotifications.ts`,
  `crates/core/src/notifications.rs`, iOS). Rune does not add a fourth: it
  calls core's `event_notification_in` with what it knows about the chat, so
  a banner and a push read alike. Open: delete the TypeScript copy with the
  Electron app (WP-30).
- **"Thread 42" as a title.** Core still falls back to the chat's number when
  it knows neither workspace nor title. Rune never lets it: with nothing
  known it files the notification under the product's name. Open (core): the
  same fallback for pushes.
- **A chat's workspace cannot be asked for.** `turn_completed` and
  `session_error` carry a chat id only, and no request maps a chat to its
  workspace. Rune learns it from `session_started` and from open panes, then
  reads that workspace's chat list for the title and model. Open (daemon):
  put `workspace` and the chat title on the events that notify.
- **An ask from an Archductor names its hidden workspace.**
  `ProviderInteractionRecord.workspace` is the home workspace, and core lets
  it win over the caller's context. Rune blanks it before building the
  wording. Open (core): prefer the caller's context for Archductor chats.
- **The notification id was built and dropped** by Electron's main process.
  Rune posts with it, so a repeat replaces the banner, and carries the chat
  id and its machine as user info, which a click hands back
  (`os::alerts::answer_clicks`, `workspace::alerts::open`). Windows and Linux
  deliver a click only while the app that posted it is still running; macOS
  starts the app.
- **No switch for system notifications in the app.** Unchanged and flagged:
  the operating system's own setting is the only one. Rune notifications are
  silent, because the app has its own sound for a finished chat; Electron's
  played the system sound as well.
- **Do-not-disturb was GNOME-only, by shelling out to `gsettings`.** Rune asks
  `rune-notify`: Windows and Linux answer, macOS answers only once the person
  has let the app read their focus status. Not knowing plays the sound.
- **Chime volume `0.6` was written in two places.** One constant,
  `os::alerts::CHIME_VOLUME`.
- **Only chats the app has opened are kept current**, so a turn ending in a
  workspace nobody opened would have been silent. `workspace::alerts` reads
  such a chat once (one row) when the daemon says a turn ended in it. Open
  (daemon): say on `turn_completed` whether subagents are still running, and
  the read goes away.

## Appearance settings (WP-25)

| # | Problem | Where | Proposed fix | Status |
| --- | --- | --- | --- | --- |
| 62 | The accent is one choice kept in two keys: `accent_color` (a preset's name, or a hex color) and `colors.accent`. Which one wins was decided by scanning the file's text, and a custom accent only drew in Electron when both were written. | `[customization.view]`; `desktop/src/store/appearance.ts` (`hasSavedAccent`, `resolveAccentColor`) | One key holding `preset:<name>` or a color, read as an enum in core. | Rune: read once into one choice (`screens/settings/appearance/draft.rs`), written to both keys so Electron and the CLI agree. Core still open. |
| 63 | Appearance defaults were written a second time in TypeScript, only so the form had something to show, with a comment that they "must not drift" from the stylesheet. Hover and border defaults were `rgba()` strings the form's own validation refused. | `DEFAULT_APPEARANCE` in `desktop/src/store/appearance.ts` | Show the token in force. | Rune: an empty field shows the theme's current value as its placeholder (`ColorKey::current`). |
| 64 | A change on the Appearance page was only drawn after Save, and a font size outside 9 to 32 or a scrollback outside 100 to 100,000 was saved as typed and clamped silently when read. | `desktop/src/pages/settings/AppearanceSettings.tsx` | Preview; refuse with a message. | Rune: the app is drawn in the draft while Settings is open, Discard or leaving puts the saved look back, and an out-of-range number or a bad color is refused on its row. |
| 65 | `colors = { .. }` written as an inline table switched the whole color form off. | `hasInlineColorsTable` in `desktop/src/store/appearance.ts` | A real TOML editor. | Rune: `settings::SettingsSource` edits it in place. |

## Chat rows and cards (found while building WP-10)

| # | Problem | Where | Proposed fix | Status |
| --- | --- | --- | --- | --- |
| 73 | A card's verb, target and kind of body are recovered from its title: the first word is a tool name if it is capitalised or has an underscore, `TodoWrite` by name is a to-do list, a 200-line shell reader decides whether a command only reads. | `desktop/src/lib/chatFormat.ts`; §5 above | The projection sends `{ verb, target, body_kind }` (and `todos` as rows). | Open (daemon). Rune: one adapter, `domain/chat/card/`, a file per heuristic with tests; views take `Card` and `Body`. Deleting a heuristic is deleting a file. |
| 74 | Two regexes found `{file.ext}` markers and disagreed about which names count; markers inside code were turned into chips too, because the replacement ran over rendered HTML. | `desktop/src/lib/markdown.ts:74-94`, `fileChip.ts` | Messages carry attachment references as fields. | Open (daemon). Rune: one scanner (`card/marker.rs`); markers in code stay as typed. |
| 75 | ANSI output in cards used the library's fixed sixteen colours, so it did not match the terminal or the theme. | `desktop/src/lib/ansi.ts` | Use the theme's terminal palette. | Fixed in Rune: `ui::ansi::palette`. The terminal dock still builds the same palette itself (`terminal/console_view.rs`); it should call this one. |
| 76 | Expander buttons were a bare `+`/`−` with a title of "Show details": a screen reader heard the same name for every card, and no expanded state. Status was a colour and a spinner. Image alt was "{media type} the agent read". Diff signs were CSS content, absent from copy and from the accessibility tree. | `TimelineItem.tsx`, `ChatImages.tsx`, `Diff.tsx` | Name the control by the card, state the standing in words. | Fixed in Rune: the expander is named by the card's title and carries expanded/collapsed; "Running"/"Failed" are text with a status role; images say which image of which card; `+`/`-` are text. |
| 77 | A card's open state lived in the mounted component, so scrolling a card out of the virtual window closed it again. | `TimelineItem.tsx:113-120` | Keep it in the chat's state. | Fixed in Rune: `chat/cards.rs`, by row id. |
| 78 | `error_card` drew a wrench: it had no icon of its own. | `TimelineItem.tsx:83-94` | Give it one. | Fixed in Rune (alert circle). |
| 79 | Rune's accessibility audit reports the kit's own read-only markdown task box as "interactive check-box is not focusable". | rune-kit `markdown/render/blocks.rs` (`task_item_body`) at the pinned rev | Upstream: a read-only check box should not count as interactive, or should be focusable. | Open (Rune). The chat's markdown test runs the audit without the two task lines and asserts the boxes cannot be pressed. |
| 80 | rune-kit `Markdown` makes each document its own selection group, so a drag cannot cross from one message into the next unless the caller clears the flag on the returned element. | rune-kit `markdown.rs` | Upstream: an option to join the enclosing group. | Worked around in `chat/rows/prose.rs` (`.selection_group(false)` on the document). Tables inside a message are still their own selection. |
| 81 | The diff card is a fenced `diff` block, not the diff view WP-15 built: `ui::diff::DiffPaneView` owns its scrolling and needs a pane in app state per diff, which does not fit a row in a virtual list. | `chat/rows/body.rs` (`patch`) | Give `ui::diff` a flat, non-scrolling form for embedding, then call it from `patch`. | Open (Rune app). One function to change. |

## Agent prompts, plan review, find in chat (WP-13)

| # | Problem | Where | Proposed fix | Status |
| --- | --- | --- | --- | --- |
| 74 | A pending plan and the answer it was lifted from are the same text stored twice, with nothing linking them, so every client hides the answer by comparing bodies. | `ProviderInteractionRecord`; `domain/chat/timeline.rs` (`drop_plan_source`) | The plan's record names the projection row it came from. | Open (daemon). Rune: the comparison stays in one function, shared by the timeline and the search index. |
| 75 | The banner printed the wire enum with underscores swapped for spaces ("user question"); permissions said "Allow", plans "Approve", the composer toggle "Ask"; "Approve & build" was the only ampersand in the app. | `desktop/src/pages/chat/Interactions.tsx` | Real labels, one vocabulary. | Rune: a permission is allowed or denied, a plan is approved, a question is answered; the words are in `strings::prompts`. The composer's toggle (WP-11) should read "Ask before acting". Electron unchanged. |
| 76 | The banner had no role, never took focus, and swallowed a failed answer; its keys only worked once focus was already inside, and permissions had none. | `Interactions.tsx` | An alert that takes focus, with keys, that says when an answer did not go through. | Rune: `chat/prompts`. Keys are ignored for 0.4 s after the banner takes focus, so a key meant for the composer cannot answer it. Electron unchanged. |
| 77 | Find searched only the rows already fetched and widened the window 2,000 rows per read until it stalled, on the UI thread; snippets were computed and never shown; the bar was one global flag, so it opened in both panes. | `desktop/src/lib/chatSearch.ts`, `Timeline.tsx` | Search the stored history. | Rune: `domain::chat::search` indexes the whole projection off the UI thread, one read per search session; the bar belongs to one chat and shows the text around the match. A daemon-side search (`SearchChat { thread_id, query }` returning row ids and offsets) would avoid sending the whole projection; open. |
| 78 | A match inside a collapsed card or a nested row is outlined on its top-level row but not opened. | `Timeline.tsx` | Open the card and scroll to the nested row. | Open: needs WP-10's cards. Rune marks the top-level row and shows the matched text in the bar meanwhile. |
| 79 | A permission error was recognised by `message.includes("Full Disk Access")`. | `desktop/src/components/PermissionCard.tsx` | A typed refusal from the daemon. | Rune: the file-access card (WP-27, `host_setup/readiness/file_access.rs`) reads the daemon's `file_access` probes and never the message. |

## App updater, packaging and signing (WP-29)

| # | Problem | Where | Proposed fix | Status |
| --- | --- | --- | --- | --- |
| 82 | Version comparison was written twice, in the main process and in the renderer. | `desktop/electron/updater.ts`, `desktop/src/lib/update.ts` | One comparison. | Rune: `domain::updates::Version` over core's `compare_versions`. |
| 83 | A signature failure was recognised by `/signature\|not signed\|codesign/i` on the error's text. | `desktop/electron/updater.ts` | Typed failures. | Rune: `os/updater/verdict.rs` decides from which check refused and what the updater was doing; `FailureKind` reaches the view. |
| 84 | The repository's coordinates were repeated in three files. | `desktop/electron-builder.yml`, `desktop/electron/updater.ts`, `desktop/src/lib/update.ts` | Write them once. | Rune: core's `RELEASES_REPO`; everything else about the feed is in `os/updater/identity.rs`. |
| 85 | Update copy mixed verbs and full stops ("is ready to install", "Update available: …", "Archductor is up to date."). | `desktop/src/store/update.ts` | One voice. | Rune: `strings/updates.rs`; headlines without a full stop, sentences with one. |
| 86 | A toast that stays was written as lifetime 0. | `desktop/src/store/update.ts` | Say "sticky". | Rune: `Toast::sticky()`, and `Toast::on_dismiss` for what closing means. |
| 87 | First-check delay and interval were bare numbers in `main.ts`. | `desktop/electron/main.ts` | Named constants. | Rune: `identity::FIRST_CHECK`, `CHECK_EVERY` (core's `REFRESH_INTERVAL`), `FIRST_FRAME_TIMEOUT`. |
| 88 | Comments say the macOS build is unsigned; it is signed and notarized. | `desktop/electron-builder.yml` | Correct the comments. | Open: `desktop/` is frozen until WP-30 archives it. |
| 89 | `rune bundle` records the macOS dmg under a feed name the updater does not look up, cannot declare Debian dependencies, and makes no rpm. | Rune, `rune-cli` `bundle` | Fix upstream. | Worked around for the dmg in `scripts/rune-feed.sh`; the other two are open (`docs/rune/UPDATES.md`, "Known limits"). |
