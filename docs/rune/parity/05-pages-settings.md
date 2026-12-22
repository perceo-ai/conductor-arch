> Appendix to [`../PARITY.md`](../PARITY.md). Detailed reading notes from the Electron source at commit `cc21181`, produced by reading every listed file. Nothing here was verified by running the app. Line numbers drift; re-check against the file before relying on one.

# 05 — Top-level pages, Settings, and cross-cutting systems

Scope: `desktop/src/pages/{Dashboard,History,Attention,Achievements,Archductor,Settings}.tsx`, `pages/settings/*`, the Archductor components/dialogs, the stores and libs behind notifications, sounds, achievements, attention, Archductors, appearance, updates, and the CSS token/theme/motion manifests. All paths are relative to `desktop/` in the repo. Every file listed in the brief was read in full; the 105 CSS files were read at manifest + token/theme/motion level (per-surface files are listed by name and line count in §7.9).

Conventions used below:
- **RPC** = a request `type` sent through `send()` (follows the client switcher) or `sendLocal()` (always this machine's daemon).
- **IPC** = an Electron main-process handler reached through `window.archductor.*`.
- "daemon-stored" = written into settings TOML through `save_settings`; "localStorage" = renderer-only.

---

## 1. Dashboard

File: `src/pages/Dashboard.tsx` (289 lines). Reached from the sidebar nav button "Dashboard" (`src/components/Sidebar.tsx:661-669`) and the `goto-dashboard` shortcut action (unbound by default, `src/lib/shortcuts.ts:123`). It is also the fallback landing page after a daemon switch with nothing to restore (`src/store/clients.ts:100`) and after deleting the Archductor being viewed (`src/components/archductorMenu.ts:45-47`).

### 1.1 Header
- Title text "Dashboard" (`Dashboard.tsx:227`).
- **"New workspace" button** — shown *only when a project tab other than "All" is selected*; tooltip `New workspace in <repo>`; opens dialog `{kind:"create-workspace", repository}` (`Dashboard.tsx:229-239`).
- **Project tabs**: "All" plus one tab per repository in `repositoriesStore.state.order` (`Dashboard.tsx:241-256`). Selection is component-local state (`createSignal`, `:197`) — **not persisted**; reopening the page resets to "All". Active tab gets class `ws-tab-active` (animated underline, see §10).

### 1.2 Empty / onboarding state
When there are zero repositories, the board is replaced by an onboarding card: title "No repositories yet", copy "Add a local repository or clone one to create your first workspace and start running agents.", CTA **"Add repository"** → dialog `{kind:"add-project"}` (`Dashboard.tsx:258-276`). Note the project-tab row still renders (with only "All").

### 1.3 Kanban board — five columns
Columns, in order, with their empty-state text (`Dashboard.tsx:37-43`):

| Bucket | Title | Empty text |
|---|---|---|
| blocked | Needs you | No agent is waiting |
| ready | Ready | No ready workspaces |
| running | Running | Nothing running |
| review | Review | Nothing in review |
| archived | Archived | No archived workspaces |

Bucketing rule, first match wins (`Dashboard.tsx:26-35`):
1. `status === "archived"` → archived
2. `awaitingInput` → blocked ("Needs you")
3. `prNumber != null` and `prState` lowercases to `"open"` → review
4. `runRunning || activeSessions > 0` → running
5. else ready

Each column header shows title + a count of cards (`:182-185`). Rows come from the workspace store in store order, filtered by the selected project (`:202-208`). No sorting inside a column; no drag and drop; no column collapse.

### 1.4 Card (`DashboardCard`, `Dashboard.tsx:137-177`)
- Whole card is a button; click → `nav.selectWorkspace(name)`; tooltip `Open workspace <name>`.
- **Right-click** → the shared workspace context menu `workspaceMenuItems(name)` (`src/components/Sidebar.tsx:176-260`): Open, Open in Split Right, Open in Split Down, Close (if open), Copy to this machine / Transfer to <client>… (remote cases), Pin to top / Unpin, Rename…, Duplicate…, Archive **or** Restore (archived), Delete, More actions….
- Left border coloured by status kind (`STATUS_COLOR[workspaceStatusKind(row)]`, `src/lib/workspaceStatus.ts:31-47`): blocked `#d97706`, running `#3fb27f`, review `#5b8def`, changes `#c39b50`, idle `#6a6a6a`, archived `#4a4a4a`. Note this "status kind" precedence (archived → blockedTasks>0 → running → review → changedFiles>0 → idle) is a **different rule** from the column bucket rule above.
- Title: `titleCaseWorkspace(name)`.
- Essentials row: `+additions -deletions` if either > 0, otherwise the raw `status` string; plus `PR #<n>` when a PR number exists.
- **Triage badges** (`dashboardTriageBadges`, `workspaceStatus.ts:100-…`), each `triage-badge triage-badge-<tone>` with a tooltip: `N agent(s)` (tone agent), `Run live` (run), `N blocked` or `N task(s)` (task), `PR #n <state>` (pr), plus changes/todo tones. Container has `aria-label="Workspace triage summary"`.
- Rerender scoping: derived slices are memos over a keyed store so a status flip re-renders only that card (`:19-22`).

### 1.5 Background-task strip (`BackgroundTaskStrip`, `Dashboard.tsx:47-123`)
- **RPC** `list_background_tasks {active_only:false}` on mount, then **polled every 5000 ms** (`:56`) because the strip does not subscribe to an event (comment `:45-46`; note a `background_task_updated` event does exist and drives notifications — the strip just doesn't use it). Errors → empty list silently.
- Visibility: rendered when there is ≥1 visible task **or** a specific project tab is selected (`:78`). With "All" and no tasks it is hidden entirely.
- Rows shown: all *active* tasks + the **last 3** non-active tasks, filtered to the selected repository (`:59-67`). Active = status tone waiting/active (`pending, running, checking, summarizing, opening_pr`); terminal = `ready, failed, cancelled` (`src/lib/backgroundTasks.ts:33-43`).
- Header: section title "Background tasks" and, only with a project selected, **"New background task"** → dialog `{kind:"background-task", repository}`.
- Row: title; one-line summary `"<stage label> — <error or detail>"` (also the tooltip). Stage labels: Starting agent / Agent working / Running checks / Writing summary / Opening pull request / Ready for review / Failed / Cancelled (`backgroundTasks.ts:18-27,53-57`). Row class `background-task-tone-{waiting|active|ready|failed|cancelled}`.
- Row actions: **Open** (if the task has `workspace_name`) → `nav.selectWorkspace`; **Cancel** (only while active) → RPC `cancel_background_task {background_task_id}`, then refetch (refetch runs even if cancel throws).
- `backgroundTaskProgress()` (0…1 over the 5 working stages, `backgroundTasks.ts:46-50`) exists but is not used by the strip.

### 1.6 New background task dialog (`src/components/dialogs/BackgroundTaskForm.tsx`, modal title "New background task", `src/components/Dialogs.tsx:57-63`)
Controls:
- "Task for the agent" textarea (5 rows), placeholder "Describe the change. A workspace and branch are created for it."
- "Agent" select: **Codex** (default) / **Claude** — hardcoded, not from the provider registry (`:19,81-82`).
- "Extra agents (optional)" text input, placeholder "codex, claude — each runs its own session on the same prompt"; parsed as comma-separated, trimmed, lowercased, empties dropped → `[{provider}]` (`:42-46`).
- Checkbox "Run configured checks when the agent finishes" (default **on**).
- Checkbox "Commit, push, and open a pull request (uses local gh auth)" (default **off**).
- Checkbox "Open it as a draft pull request" (default **on**; only visible when the PR box is checked; value is sent regardless).
- Buttons: Cancel; **"Start in background"** (disabled while prompt is blank or busy; label "Starting…").
- **RPC** `start_background_task {input:{repository, prompt, provider, run_checks, open_pr, draft_pr, extra_agents}}`. On `error` response the message is shown inline (`dialog-error`) and the dialog stays; on success → `actions.refreshInventory()` then close.

### 1.7 Motion on this page
Columns rise in with a per-column stagger (`styles/motion/05-polish.css:29-37`); cards lift 1px on hover with shadow transition (`motion/04-surfaces.css:281-293`, `05-polish.css:16-24`).

---

## 2. History

File: `src/pages/History.tsx` (117 lines). Sidebar nav "History" (`Sidebar.tsx:678-686`); `goto-history` shortcut action unbound by default.

- Title "History"; three filter tabs **All / Active / Archived** (`:24-28`), local state, default "all", not persisted.
- Data: the same keyed workspace store — **no RPC of its own** (`:9-11`).
- Filter: active = `status !== "archived"`; archived = `status === "archived"`.
- Sort: by lifecycle state order **Running(0) → Review(1) → Ready(2) → Archived(3)**, then `updatedAt` descending via string `localeCompare` (`:44-49`). Note: unlike the Dashboard there is **no "Needs you"/blocked state** here — `stateOf` ignores `awaitingInput` (`:15-20`).
- Empty state: "No workspaces".
- Row (button): status dot coloured/titled by `workspaceStatusKind` (`STATUS_COLOR`/`STATUS_LABEL`) — the dot is replaced by an invisible spacer for the currently selected workspace (`:83-92`); title-cased name; meta line `<repository> · <branch> · <state>`; then `+adds -dels` (if any) and ` · N todo(s)` (if `openTodos > 0`).
- Click → `nav.selectWorkspace`. **Right-click → the same workspace context menu**; this is where **Restore** lives for archived workspaces (`Sidebar.tsx:233-234` → `actions.restoreWorkspace`). The archive confirm dialog explicitly says "Restore it from History." (`Sidebar.tsx:241`). There is no dedicated restore button on the row.
- No search box, no pagination/virtualisation, no chat-level history.

---

## 3. Attention page

Files: `src/pages/Attention.tsx` (196), `src/store/attention.ts` (209), styles `styles/theme/42-attention.css`. Sidebar nav "Attention" (`Sidebar.tsx:670-677`); no shortcut and **no badge/count in the sidebar**.

### 3.1 What it shows
One ranked, cross-workspace list of things needing the human. **The daemon derives and totally orders it; the client never sorts** (`Attention.tsx:7-11`, `attention.ts:8-11`). RPC: `list_attention` → `{type:"attention", queue:{items, generated_at}}`.

Item fields used: `kind`, `rank`, `workspace`, `repository`, `headline`, `detail?`, `thread_id?`.

**Urgency tiers are a shared presentation contract with iOS** (`Attention.tsx:15-25`): rank 0–1 → "Needs you now" (tone urgent); 2–4 → "Worth a look" (soon); 5+ → "When you have a moment" (quiet). Sections are *contiguous runs* of the daemon's order (`:107-116`) — a label appears each time the tone changes, so order is never rearranged.

Kinds → icon / tooltip label (`:36-58`):

| kind | icon | label |
|---|---|---|
| agent_asked | circle-help | Agent asked a question |
| session_failed | circle-x | Session failed |
| stalled | alert-circle | Might be stuck |
| task_finished | circle-check | Background task finished |
| checks_failed | circle-x | Checks failed |
| pr_open | git-pull-request | Open pull request |
| diff_ready | git-compare | Diff ready |
| idle | circle-dot | Idle |
| *(unknown)* | circle-dot | Needs attention |

Unknown kinds from a newer daemon must still render (`:60-74`).

Row: icon, workspace name, headline, optional detail; `data-kind`, `data-tone`. Click → `attentionStore.selectItem`: `nav.selectWorkspace(workspace)` and, if the item has `thread_id`, `nav.selectChatThread(thread_id)` (`attention.ts:178-182`). The row is **disabled** when `canOpen` is false: the item's workspace must exist in the inventory **and** its `repository` must match (covers workspace-less background tasks reported under the repo name and tasks whose workspace was deleted; `attention.ts:162-175`).

### 3.2 Header controls
- "As of <relative time>" from `generated_at`, shown only once there is one. Recomputed by a **30 s ticker** (`ASOF_TICK_MS`, `Attention.tsx:83,98`). Format (`src/lib/relativeTime.ts`): "just now" (<1 min), "Nm ago", "Nh ago", "Nd ago" (<7 d), else `YYYY-MM-DD`; accepts epoch seconds/ms digit strings or ISO; negative ages clamp to 0; unparseable input is shown verbatim.
- **Refresh** button → `attentionStore.refresh()`; disabled and labelled "Refreshing…" while loading.

### 3.3 Refresh / debounce semantics (`attention.ts`)
- `watch()` on mount: increments watchers and fetches immediately if stale (always stale on open — unwatch sets `stale = true` because idle/stalled/task-expiry are clock-driven and emit no events, `:150-153`).
- While open: **refetch every 20 s** (`VISIBLE_REFRESH_MS`, `Attention.tsx:93,100`).
- Events → `invalidate()` (`src/store/reducer.ts:304-327`): `turn_completed, session_error, session_exited, provider_interaction_requested, provider_interaction_resolved, background_task_updated, chat_queue_updated, inventory_changed`. With the page closed this only marks stale (free). With it open it opens a **2000 ms trailing debounce window** (`ATTENTION_DEBOUNCE_MS`); every event in the window rides along → one fetch per burst (`attention.ts:19-26,102-110`).
- Single in-flight request; a refresh requested mid-flight earns **exactly one follow-up**, scheduled through the debounce if still watched; if nobody is watching it is left stale instead (`:76-100`).
- Manual refresh cancels the pending debounce timer and runs now, sharing an in-flight request (`:121-129`).
- Why: `list_attention` is expensive (per-workspace git subprocesses + transcript parsing; measured ~1 s unloaded, 10–14 s under load, `:13-25`).
- Daemon switch: clears items/generatedAt/error/settled, marks stale, refetches if watched (`:185-192`); responses from the old daemon are dropped via `daemonEpoch`.

### 3.4 States
- `owed` (a refetch is queued/owed) and `settled` (some answer has arrived for this daemon) drive the empty state (`Attention.tsx:141-161`):
  - items present → the list.
  - no items, and settled && !loading && !owed && !error → **"Nothing needs you"**.
  - no items, otherwise, and no error → **"Checking…"**.
- Error: banner "Could not refresh: <message>" above the list; the **last good list stays on screen** (`attention.ts:71-72`). With an error and no items, nothing else is shown (no "Checking…").

---

## 4. Achievements

Files: `src/pages/Achievements.tsx` (243), `src/store/achievements.ts` (99), `styles/theme/40-achievements.css`. Entry: trophy icon button in the sidebar footer, tooltip "Achievements" (`Sidebar.tsx:757-765`). No shortcut.

### 4.1 What they are / how earned / storage
- "A deliberately unserious surface." **The daemon derives everything** from rows it already keeps; the client owns no achievement state and stores nothing locally (`Achievements.tsx:6-8`, `achievements.ts:6-10`). The CLI equivalent is `archcar achievements` (`Achievements.tsx:34`).
- **RPC** `get_achievements` → `{type:"achievements", summary}`. Summary fields used: `unlocked`, `total`, `tiers_earned`, `discovery:{discovered,total,names:[{name,discovered}]}`, `achievements:[AchievementProgress]`.
- `AchievementProgress`: `id, name, description, category, counts` (the "what counts" explanation), `value`, `tier` (number of tiers earned or null), `tier_name`, `tier_thresholds[]`, `next_threshold` (null = maxed), `secret`, `revealed?`.
- Tier ladder (must match `TIER_NAMES` in the core crate): **Copper, Silver, Gold, Diamond, Olympian** (`:13-19`).
- Secret achievements are hidden until revealed; the daemon decides (`revealed`), with a fallback for older daemons: `!secret || tier != null` (`:33-39`).
- "Discovery": Archductor names new workspaces after Linux distributions; the discovery set is which names you have met.

### 4.2 Loading / caching
- `load()` on mount: uses the cache if younger than **60 s** (`STALE_AFTER_MS`), else fetches. **No polling, no event subscription.**
- **Rescan** button → forced `refresh()`; disabled + "Scanning…" while loading. Concurrent callers share one request per daemon epoch.
- Cache is scoped to the daemon epoch; a daemon switch wipes it and, if the page is open, reloads (`achievements.ts:25-34,89-91`, `clients.ts:126-127`).
- States: error → "Could not load achievements: <msg>" (shown *in addition to* a stale summary if one exists); no summary and no error → "Reading your history…".

### 4.3 UI
- Header: title "Achievements"; tabs **Badges** / **Discovery** (local state; note these use class `active`, not `ws-tab-active` like the other pages — `:130,137`); Rescan button.
- Scoreboard (always visible once loaded): trophy icon + `unlocked/total` "unlocked"; `tiers_earned` "tiers earned"; `discovered/total` "names discovered".
- **Badges tab**:
  - Checkbox "Show locked" (default on; local state).
  - Cards grouped by `category` in catalog order (Map insertion order), each group an `<h3>` + grid.
  - Card: name; tier pill (tier name, or "Locked"); description; progress bar; value text `"<value> / <next_threshold>"` or `"<value> · maxed"` (locale-formatted numbers); toggle button "What counts" / "Hide" revealing the `counts` text and the list of thresholds `"<TierName> <threshold>"` with earned ones marked.
  - `data-tier` = copper/silver/gold/diamond/olympian/none drives tier styling; `locked` class when `tier == null`.
  - **Progress % is measured inside the current tier band**, not from zero: `floor = thresholds[tier-1]` (0 if no tier), `(value-floor)/(next-floor)`, rounded, clamped 0–100; maxed → 100; span ≤ 0 → 0 (`:21-31`).
  - Footer note when secrets remain: "N secret achievement(s) still hidden. They reveal themselves when something goes wrong."
- **Discovery tab**: note "Archductor names new workspaces after Linux distributions. These are the ones you have met."; a chip per name — discovered shows the name (tooltip "Discovered"), undiscovered shows `?` repeated `min(name.length, 8)` times (tooltip "Not yet discovered").

---

## 5. Archductors

An Archductor is a **manager chat that belongs to no workspace**: an ordinary chat thread living in a hidden "home" workspace, plus a list of watch targets. The daemon posts "[Archductor watch]" digests into its chat when targets change state.

Files: `src/pages/Archductor.tsx`, `src/store/archductors.ts`, `src/components/{ArchductorChips.tsx,archductorMenu.ts}`, `src/components/dialogs/{ArchductorForms.tsx,ArchductorTargetPicker.tsx}`, `src/lib/{archductorTargets.ts,archductorWatch.ts}`, `src/pages/chat/WatchCard.tsx`, sidebar section in `src/components/Sidebar.tsx:461-566,709-719`, styles `styles/polish/13-archductors.css` (432 lines).

### 5.1 Data + RPCs (`store/archductors.ts`)
`Archductor` fields used: `id, name, provider, thread_id, workspace` (hidden home workspace name), `targets[]`, `watch_paused`.
Target: `{kind:"workspace", workspace}` or `{kind:"chat", workspace, thread_id, title?}`.

| Action | RPC | Response |
|---|---|---|
| list | `list_archductors` | `archductors` |
| create | `create_archductor {name, provider?, targets?, message?}` | `archductor` |
| rename | `rename_archductor {id, name}` | `archductor` |
| delete | `delete_archductor {id}` | (any non-error) |
| set targets | `set_archductor_targets {id, targets}` | `archductor` |
| pause/resume | `set_archductor_watch_paused {id, paused}` | `archductor` |

- Event: **`archductors_changed`** (no payload) → re-read the list (`reducer.ts:521-525`). Also re-read on startup (not awaited, `store/index.ts:146`), on event-stream reconnect (`index.ts:129`), and on daemon switch.
- One request in flight; a refresh during it earns exactly one follow-up (`:56-72`).
- **Old daemons**: an error matching `/unknown variant|unknown request|unsupported/i` is treated as "no Archductors" (empty list, no error) (`:25-27,39-41`). Other errors keep the last good list and set `error`.
- Mutations upsert the returned record in place (optimistic-free; the daemon's copy wins). `create` trims name and message and omits empty `provider`/`targets`/`message`.

### 5.2 Sidebar section (`Sidebar.tsx:709-719, 483-566`)
- Header "Archductors" with a **+** icon button (tooltip "New Archductor") → dialog `{kind:"create-archductor"}`. Sits above the "Workspaces" header.
- Empty: "No Archductors yet".
- The sidebar filter box (aria-label "Filter Archductors and workspaces") fuzzy-matches Archductors by **name** (`:477-481`).
- Row: radar glyph; name (tooltip = name); **awaiting indicator** (alert icon, tooltip "A monitored chat needs you", breathing animation) when the Archductor's own chat has a pending interaction **or** any watched workspace has `awaitingInput` **or** any watched chat has a pending interaction (`ArchductorChips.tsx:38-49`); **live dot** (tooltip "Working") while its own session is generating; then a watch count: eye icon + N (tooltip "Watching N"), `—` (tooltip "Not watching anything") when zero, or the word `paused` (tooltip "Watch updates paused") when paused.
- Classes: `selected` (page is archductor and id matches), `arch-row-idle` (no targets), `arch-row-paused`.
- Click → `nav.selectArchductor(id)` (pushes nav history; `nav.ts:309-314`). Selecting an Archductor deselects the workspace row visually (`Sidebar.tsx:342-343`).
- **Context menu** (right-click, ContextMenu key, or Shift+F10): Open · Rename… · Edit targets… · Pause watch updates / Resume watch updates · Delete… (destructive) (`archductorMenu.ts:53-64`).

### 5.3 Page (`pages/Archductor.tsx`)
Layout: top bar, monitoring strip, then **one chat** — no chat tabs, no diff/changes/checks/PR panels, no right rail (`:19-23`).

- **Top bar**: radar glyph, name, kind text `Archductor · <agent label>`; buttons:
  - **Targets** (eye icon, tooltip "Choose what it watches") → targets dialog.
  - **Pause updates / Resume updates** (square / play icon); tooltips "Stop posting watch updates into this chat; you can still talk to it" / "Post watch updates into this chat again".
  - **More (…)** → menu anchored under the button: Rename…, Delete….
- **Monitoring strip**: label "Watching"; a `TargetChip` per target with live state; "Nothing yet" when empty; an **"+ Add"** chip → targets dialog; a pill "Updates paused" when paused.
- **Chat**: the workspace chat's own `Timeline`, `InteractionBanner` (shown for any pending interaction **except** `plan_approval`), and `Composer` (`:160-192`).
  - Intro (empty chat): title = name, hint "An Archductor runs outside every workspace. Tell it what to keep an eye on; it posts what matters here and works through the archductor CLI and MCP."
  - Composer placeholder `Message <name>…`; model/effort/fast-mode come from the thread record, read separately because the home workspace is not in the inventory (`threadsStore.refresh(workspace)`, failures swallowed → provider defaults). A thread with no recorded model is seeded with the user's default model.
  - **Provider is fixed**: picking a model from a different provider only shows a toast: "<name> runs on <Agent>; create a new Archductor to use another agent." (`:183-189`).
  - This chat counts as "on screen": `nav.setArchductorThread(id)` on mount / null on unmount, which gates turn sounds and OS notifications (§8); a finished turn is auto-acknowledged while the window is focused on this page (`:138-151`).
- Empty states: "Loading Archductor…" before the first list read; "This Archductor no longer exists." after.
- The chat subtree is keyed on the **id**, not the record, so list refreshes don't remount it (preserves scroll and composer state) (`:208-210`).

### 5.4 Target chips (`ArchductorChips.tsx:60-95`)
- Workspace chip: status dot (when `withState`) else a git-branch icon; label = workspace name; tooltip "Workspace · all chats".
- Chat chip: message-circle icon; label = chat title or `#<thread_id>`; scope suffix `· <workspace>`; tooltip "One chat".
- State (only from data the client already has, never guessed):
  - workspace: "not open" (muted, not in inventory) / "needs input" (warn) / "working" (ok, `activeSessions > 0`) / "idle" (muted).
  - chat: "needs input" (pending interaction) / "working" (session generating) / **no state at all** otherwise.

### 5.5 Create dialog — "New Archductor" (`ArchductorForms.tsx:50-172`, modal class `arch-wide`)
- **Name** text input, placeholder "Release Captain"; Enter submits.
- **Agent** segmented radio group: every managed, launchable provider except `shell` from the daemon registry (`providersStore.launchable()`); fallback Claude/Codex when the registry is empty. Default = the user's default provider if offered, else the first.
- **Standing instructions** textarea (3 rows), placeholder "Keep the release lanes moving. Ping me only when something needs a decision." Hint: "Optional. Sent as the first message. An Archductor runs outside every workspace and works through the archductor CLI and MCP."
- **Watch**: chips for the current selection (no state) + "+ Choose…" which swaps the dialog body to the target picker (save label "Use these targets"; Cancel returns without changes). Hint: "Optional. You can change what it watches at any time."
- Buttons: Cancel; **Create Archductor** (disabled when name blank or busy; "Creating…").
- On success: close and navigate to the new Archductor. On failure: inline `dialog-error`, dialog stays.

### 5.6 Targets dialog — "What should <name> watch?" (`ArchductorForms.tsx:174-208`, `ArchductorTargetPicker.tsx`)
- If the Archductor vanished: "This Archductor no longer exists."
- **Filter** input "Filter workspaces and chats": case-insensitive substring over repo name, workspace name, chat titles; a matching repo or workspace keeps all its chats, otherwise only matching chats are kept (`archductorTargets.ts:151-169`).
- List grouped by repository (repositories in store order, plus any repo that only appears on a workspace row). Only **non-archived** workspaces; under each, its **open chats excluding `shell` threads**; chat title falls back to `Chat #<id>`.
- Workspace row = tri-state checkbox (`aria-checked` true/mixed/false) with hint `all chats · N` or `K of N chats` when partial (N counts all open chats, not just filtered ones).
- Chat row = checkbox; when its workspace is picked it is **implied** (checked, `aria-disabled`, tooltip "Covered by the whole workspace. Unpick the workspace to pick single chats.") and clicking does nothing.
- Selection rules (`archductorTargets.ts`): picking a workspace drops that workspace's individually-picked chats; unpicking a workspace does not restore them; a chat can't be toggled while its workspace is picked; `selectionFromTargets` dedupes and drops chats covered by a picked workspace; unknown target kinds are skipped.
- Hint: "A workspace covers all its chats, including ones started later. Pick single chats to watch just those."
- Footer: summary ("Nothing selected" or `N workspace(s) · M chat(s)`), Cancel, **Save targets** ("Saving…" while busy). Empty states: "Nothing matches the filter." / "No open workspaces to watch yet."
- Wire format: `[{kind:"workspace", workspace}…, {kind:"chat", thread_id}…]`.
- Saving an empty selection is allowed (clears all targets).

### 5.7 Rename / pause / delete (`archductorMenu.ts`)
- Rename: confirm dialog with input "New name" prefilled; no-op if blank or unchanged.
- Pause toggle: immediate RPC, no confirm.
- Delete: destructive confirm — "Delete <name>? Its chat is closed and its target list dropped. The workspaces and chats it watched are not touched." If the deleted one is on screen → navigate to Dashboard.
- All failures surface as error toasts `"<Label> failed: <message>"`.

### 5.8 Watch digests (`lib/archductorWatch.ts`, `pages/chat/WatchCard.tsx`, `pages/chat/TimelineItem.tsx:50-78`)
The daemon posts messages starting with **`[Archductor watch]`** as ordinary *user* messages. A user bubble whose body (after `stripArchductorMetadata`) parses as a digest renders as a compact **watch card** instead of a bubble. Shapes:
- **changes** — bullet lines matching `- <workspace> · chat "<title>" (#<id>) <what>` (title optional; regex `/^- (.+?) · chat(?: "(.*)")? \(#(\d+)\) (.+)$/`). Card head: radar icon, "Watch update · N change(s)"; each line: tone dot, **workspace**, `· <title or "chat #id">`, the `what` text. Tone from the `what` prefix: "is waiting for input" → warn; "looks stalled"/"failed" → bad; "finished" → done; else muted.
- **targets** — head contains "targets changed" with bullets → card "Targets changed" listing each bullet verbatim.
- **none** — head contains "no longer monitoring" → "Targets changed" + "No longer monitoring anything."
- **text** — unrecognised watch message → "Watch update" + the raw head/text.
- Rows in the card are **not clickable** (no navigation to the named chat).

### 5.9 Notifications for Archductor chats
For OS notifications an Archductor's thread is titled `Archductor · <name>` (the hidden workspace name is never shown) (`reducer.ts:259-266`).

---

## 6. Settings

Files: `src/pages/Settings.tsx` (728), `src/pages/settings/*`. Opened via sidebar footer gear, `mod+,` (`goto-settings`), or the palette. **Settings replaces the whole sidebar**: it has its own left column with a back row.

### 6.1 Shell
- macOS only: a draggable title-bar spacer for the traffic lights (`Settings.tsx:204-206`).
- **Back row** "← Settings": `nav.back()` if there is history, else go to Dashboard (never dead) (`:209-215`).
- **Search** input "Search settings": filters the *section list only* (label, group, or keyword substring; `:50-59`). It does not search rows and does not change the open section. Keywords per section in `SettingsControls.tsx:16-37` (some are aspirational — e.g. General lists theme/density/updates, Advanced lists toml/logs — and point at things not actually in that section).
- Nav groups and sections (`SettingsControls.tsx:8-38`):

| Group | Section id | Label | Icon |
|---|---|---|---|
| Personal | general | General | settings |
| Personal | appearance | Appearance | monitor |
| Archcars | clients | Clients | panel-right |
| Agents & environment | agents | Agents | brain |
| Agents & environment | usage | Usage | gauge |
| Repositories | repository | Repository behavior | folder |
| More | advanced | Advanced | wrench |

- Extra group **"Repo Overrides"** (only if repositories exist, not affected by search): one button per repository with detail "Prompts, runs, behavior" → opens the Repository section scoped to that repo.
- Active section and search are local state — Settings always opens on General.
- **Row chrome** (`SettingsRow`): title, optional description, optional meta, control on the right, optional accent styling. Any row with a description or meta also gets a **PeekCard**: a help-circle icon after the title (focusable, `aria-label="About <title>"`) and a hover card over the whole row showing eyebrow "Setting", the title, description, meta.
- **PeekCard behaviour** (`src/components/PeekCard.tsx`): opens after **300 ms** hover (default `delay`), immediately on focus; closes on pointer leave, blur, or Escape; rendered in a portal as `role="tooltip"`; positioned to the right of the trigger with a 10 px gap, flipping left if it doesn't fit, clamped 10 px inside the viewport; repositions on resize and any scroll (capture).

### 6.2 General (`Settings.tsx:265-334`) — all **localStorage** (`archductor.prefs.v1`)
- **Personal → "Default model for new chats"**: `<select>` grouped by provider (optgroups for `CHAT_PROVIDERS` = codex, claude) listing `MODELS[provider]` with `modelLabel`. Choosing a model also sets the default provider to whichever provider owns it (`prefs.ts:200-204`). Model list (`src/lib/models.ts:7-33`, generated from `model-corpus.json`):
  - codex: gpt-6.2-sol, gpt-6.3-astra, gpt-6.1-sol, gpt-6.1-terra, gpt-6.2-astra, gpt-6-astra, gpt-6-luna
  - claude: claude-fable-5-1, claude-fable-5, claude-opus-5-5, claude-opus-5, claude-opus-4-8[1m], claude-opus-4-7[1m], claude-opus-4-6[1m], claude-sonnet-5-5, claude-sonnet-5, claude-sonnet-4-6[1m], claude-sonnet-4-6, claude-haiku-5-5, claude-haiku-4-5
  - Labels: explicit table for some (`models.ts:68-78`, e.g. `claude-sonnet-5` → "Claude Sonnet 5 1M"), otherwise split on `-`/`_`, capitalise, `gpt`→`GPT`, `[1m]` suffix → trailing "1M". Provider labels: Codex, Claude Code (daemon display name preferred).
  - Defaults: provider codex, model = first codex model. If the stored model is no longer in the list on load, both reset to defaults (`prefs.ts:151-154`).
  - `EFFORTS = ["low","medium","high"]` lives here too (used by the composer).
- **Sounds** (two On/Off segmented controls):
  - "Sound when a chat finishes" — "Play a chime when a chat and all of its subagents stop generating. Silent while the OS is in do-not-disturb, where the platform exposes it." Default **On**.
  - "Quiet for the chat on screen" — "Skip the chime for the focused chat while Archductor is focused. Other panes still ring." Default **Off**.
- **Keyboard**: one row per entry in `DEFAULT_SHORTCUTS` (59 rows, including duplicates for actions with two bindings and unbound Dashboard/History/Settings rows). Row title = the binding's label; description = its **override key** (first alias, else the action id); control = a text input (placeholder `mod+k`, spellcheck off) holding the chord string.
  - Editing is free-text, **live on every keystroke** — there is no key-capture, no validation message, no reset button, no conflict warning. Each input event re-serialises *all* bindings to `"<key>=<chord>; <key>=<chord>; …"` (entries with empty chords omitted) and stores that string in prefs (`settings/shortcuts.ts`).
  - Parsing (`lib/shortcuts.ts:143-244`): entries split on `;`/newline (and on `,` only when followed by `name=`); names normalised (lowercase, `_`→`-`), matched against aliases first, then action ids (an action-id match clears every binding of that action first); chords normalised (cmd/command/meta/ctrl/control → `mod`, option → alt, esc → escape, left/right/up/down → arrow*, space); **a chord without `mod` is rejected**; order canonicalised to `mod+shift+alt+key`; assigning a chord **steals it** from any other binding (the other becomes unbound); invalid entries are silently ignored (so an invalid edit reverts to the default on the next render, and clearing a field restores the default rather than unbinding).
  - Full default table: `lib/shortcuts.ts:69-139` (documented in the shell notes; listed there with `mod` = Cmd on macOS / Ctrl elsewhere).

### 6.3 Appearance (`settings/AppearanceSettings.tsx`) — **daemon-stored**, global ("app-shared") layer, `[customization.view]` and `[customization.view.colors]`
Loads `get_settings` (effective TOML) + `get_settings_source` (global source) in parallel. Load failure → alert banner with the message and the whole form is disabled (`fieldset disabled`). "Loading appearance..." while loading.

Displayed value for any field = draft source value → else effective value → else built-in default (`:83-84`).

- **Mode**
  - **Theme**: segmented System / Dark / Light (`theme`), + reset icon button.
  - **Density**: segmented Compact / Cozy / Comfortable (`density`), "Adjust spacing across lists and controls.", + reset.
- **Colors**
  - If the saved source defines `colors = { … }` as an *inline table* under `[customization.view]`, a note appears — "These colors are defined as an inline table in the settings file and can't be edited here — edit the file directly." — and the presets and color inputs are disabled (the line-based writer would add a second table the daemon rejects; `store/appearance.ts:204-211`).
  - **Accent presets**: 5 round swatches — Champagne `#cdb88f`, Ivory `#e8e4da`, Sage `#a3bba8`, Steel `#97a9c6`, Mauve `#bba3c6` (dark values, used only to paint the swatch). Description: "Each preset adapts per theme — light mode uses a darkened form of the same hue. Picking one clears any custom accent hex below." Picking writes the **name** to `accent_color` and clears `colors.accent`. The highlighted swatch is computed with the same rule the store applies.
  - **16 color rows** (in `COLOR_KEYS` order): Background, Surface, Raised surface, Muted surface, Hover, Soft hover, Border, Strong border, Text, Strong text, Muted text, Accent, Accent text, Success, Warning, Danger. Each: a native color picker (`input type=color`, shows a 6-digit approximation — 8-digit hex truncated, 3/4-digit expanded, anything else `#000000`), a hex text field (commits on change/blur), and a reset button.
    - Validation: must match `/^#(?:[0-9a-f]{3,4}|[0-9a-f]{6}|[0-9a-f]{8})$/i`, else status "Use a hex color such as #5b9dff." and nothing is written. Values are lowercased.
    - Setting **Accent** also writes the same hex to `accent_color` (a deliberate override that turns all preset classes off). Reset Accent clears both keys.
- **Typography**
  - UI font, Code font, Terminal font — free-text font-family lists, commit on change, + reset.
  - UI font size, Code font size, Terminal font size — number inputs `min=9 max=32`, description "9–32 pixels", + reset. Written as TOML integers; a non-integer value **removes the key** (`toml.ts:77`). Range is only an HTML attribute client-side; the daemon validates on save.
- **Terminal**
  - **Scrollback** — number `min=100 max=100000`, "100–100,000 lines kept in each new terminal.", + reset. Default 5000. Applies to *new* terminals.
- **Changes** row: "App-shared appearance — Saved through the daemon and available to the CLI."; meta shows status, else "Unsaved changes" / "Saved"; accent styling when dirty; **Save** button (disabled unless editable, dirty, and not saving; "Saving...").
- **Nothing applies until Save** — there is no live preview.
- **Save algorithm** (merge-safe, `:127-154`): re-fetch the *fresh* global source, replay only the keys this screen edited (last write per section/key wins) on top of it, `save_settings {toml}`, then `appearanceStore.refresh()` (re-applies to the document) and refetch. Errors → "Save failed: <message>".
- Reset = write empty string = remove the key from the draft (the row then shows the effective/default value).
- Defaults shown when nothing is set (`DEFAULT_APPEARANCE`, `store/appearance.ts:82-115`): theme system, accent Champagne, density compact, UI font "Mona Sans, Inter, SF Pro Text, Segoe UI, sans-serif" 13 px, code + terminal font "Commit Mono, JetBrains Mono, SF Mono, Cascadia Mono, Menlo, monospace" 13 px, scrollback 5000; colors: background `#0f0f11`, surface `#161618`, surface_raised `#232327`, surface_muted `#161618`, hover/hover_soft `rgba(255,255,255,0.05)`, border `rgba(255,255,255,0.08)`, border_strong `rgba(255,255,255,0.14)`, text `#c9c9ce`, text_strong `#ededef`, text_muted `#9d9da6`, accent `#cdb88f`, accent_fg `#0b1020`, success `#5fb98a`, warning `#d9a441`, danger `#e5676b`.

### 6.4 Clients (`Settings.tsx:336-356`) — heading "Clients", nav group "Archcars"

#### 6.4.1 "This Device" → **Clients card** (`settings/RemoteDaemonCard.tsx`)
Manages the saved daemons this machine can point at. Storage is in **main-process files** (`clients.json` + a `remote.json` mirror the CLI reads; tokens never cross to the renderer on read) — neither daemon TOML nor localStorage.
- On mount: `clientsStore.refresh()` (IPC clients list).
- **Pinned state**: if `ARCHDUCTOR_ARCHCAR_REMOTE` is set → only the text "ARCHDUCTOR_ARCHCAR_REMOTE pins this machine to <addr>; unset it to manage saved clients here."
- Otherwise: hint "Switch between these anywhere with the picker above the sidebar."; rows:
  - "This machine / local daemon" (monitor icon): "Active" badge or **Use** button.
  - Each saved client (cloud icon): label + address; "Active" badge or **Use**; **Rename** (confirm dialog with "Name" input; no-op if blank/unchanged); **Forget** (destructive confirm: "The daemon keeps running; this machine just stops remembering how to reach it.").
  - All buttons disabled while the store is busy.
- **Add row**: inputs "name (optional)", "host:port (e.g. devbox:7420)", "access token" (password) + **Add**. Validation: "Address and token are required." (so an `ssh://` address cannot be added from this card — use the Add client dialog). Feedback: "Connecting…" → "Connected to <addr>." (fields cleared) or "Could not reach that daemon. Check the address and token." Main verifies the address/token before committing.
- Hint: "On the other machine: `archductor service install --listen 0.0.0.0:7420`, then `archductor service token` for the token. This machine's CLI follows the same selection (`archductor remote list`)."
- **Switching semantics** (`store/clients.ts`): activate/add/remove-active pause tab persistence, bump the daemon epoch (drops in-flight responses), reset achievements/attention/Archductors stores, re-pull inventory, setup readiness, provider registry, restore that daemon's saved tabs (or the workspace last seen this session, else Dashboard), reload layout presets. Failures toast `"<label> failed: …"`.

#### 6.4.2 **Add client dialog** (`components/dialogs/AddClientForm.tsx`, modal "Add client"; opened from the client switcher and from Tailscale suggestions)
- **"Found on your tailnet"** with **Rescan** ("Scanning…"). Auto-scans on mount. States: "Looking for Archductor daemons on Tailscale…", the discovery error text, or "No unsaved Archductor daemons found on Tailscale.".
- Suggestion row: **host name**, `suggested_address`, " · needs token" or " · Tailscale SSH"; button **Use** (TCP: prefills address + name, user supplies the token) or **Connect** (SSH: connects in one step; failure "Could not reach Archductor on <host> over SSH."; success toast "Connected to <host> over Tailscale SSH").
- Fields: "Name (optional)" (placeholder Devbox); "Address" (placeholder "devbox:7420 or ssh://devbox"); "Access token" (password, placeholder "from `archductor service token` on that machine") — **hidden when the address starts with `ssh://`**.
- Validation: "Address is required."; "A host:port address needs the server's token. ssh:// addresses need none."
- Hint about `tailscale set --ssh`, `archductor service install --listen 0.0.0.0:7420`, `archductor service token`.
- Buttons: Cancel; **Add and switch** ("Connecting…"). Failure text: "Could not reach Archductor over SSH." / "Could not reach that daemon. Check the address and token."
- **Tailscale discovery** (main, `electron/tailscale.ts`): runs `tailscale status --json` (candidates: `tailscale` on PATH, then `/Applications/Tailscale.app/Contents/MacOS/Tailscale`; 5 s timeout, 8 MB buffer). Errors: "the `tailscale` CLI is not installed", "`tailscale status` failed: …", "Tailscale is not connected on this machine (state: X)". Keeps online, non-iOS/Android peers with an address, sorted by host name. Probes each peer's port **7420** in parallel (900 ms timeout) by sending the line `archductor discovery probe\n` and looking for `archcar authentication failed` in the reply — no credential leaves the machine. A peer is suggested if it has an archcar listener **or** Tailscale SSH host keys; transport prefers SSH (`ssh://<dns-or-ip>`, no token) over TCP (`<host>:7420`, needs token); IPv6 literals are bracketed; peers already saved (by IP, DNS name, or host name) are filtered out of suggestions. Mirrors `crates/core/src/archcar/tailscale.rs`.

#### 6.4.3 "Host Access" → **Background service & remote access** (`settings/BackgroundServiceCard.tsx`)
RPCs: `get_service_status`, `get_remote_access`, `install_service {input:{listen?}}`, `uninstall_service`, `rotate_remote_token`, `service_doctor`. Follows the client switcher.
- Status line:
  - null → "Could not read the service status."
  - manager `unsupported` → "This platform has no supported per-user service manager." (controls hidden)
  - not installed → "Not installed — archductor starts the daemon on demand."
  - else `"<manager>: running | installed, not running[ · listening on <listen>] · survives logout | stops when you log out"`.
- Controls (when supported): **listen input** (default `7420`; tooltip "Port or host:port. A bare port listens on loopback only."; blank → omitted); **Install service / Reinstall service**; **Remove service** (if installed); **Check daemon environment**.
- Warnings: each `status.warnings` entry as "⚠ …"; install-time warnings are retained separately (they are not recomputed by status) and shown unless duplicated.
- Doctor result: the report's `feedback`, plus "Not on the daemon's PATH (<path_source>): cmd1, cmd2" for unresolved rows.
- **Remote access token** (when `get_remote_access` answers): warning "Remote access token — anyone holding it can drive every workspace on this machine."; the token masked as 24 bullets with **Reveal/Hide**; **Rotate** → "Token rotated — existing remote clients must update."; hint "On the other machine set ARCHDUCTOR_ARCHCAR_REMOTE=<host>:<port> and ARCHDUCTOR_ARCHCAR_TOKEN=<token>. MCP clients run `archductor mcp serve`."
- One action at a time (busy flag); feedback "<Label>…" then the daemon's detail/error or "<Label> failed: …"; both resources refetched after each action. Uninstall → "Service removed."
- No copy-to-clipboard button for the token.

#### 6.4.4 "Host Access" → **Archductor MCP server** (`settings/McpRegistrationCard.tsx`)
RPCs: `get_mcp_registration` → `{clients:[{client, installed, registered, detail?}]}`; `set_mcp_registration {register}`.
- Copy: "Lets agents keep this workspace's summary, names, and tasks current from inside a session."
- No installed agent CLI → "No supported agent CLI found on this machine."
- Otherwise one line per client: `<client>: not installed | registered | not registered`; buttons **Register / Re-register** and (if any registered) **Remove**.
- Feedback "Registering…"/"Removing…"; afterwards any per-client failures `"<client>: <detail>"` joined with " · " (for installed clients whose state didn't change and that have a detail). Registration goes through each client's own `mcp add`.

#### 6.4.5 "Host Access" → **Multiple clients** (static info row, accent styled)
"Hosted web, Perceo mobile, CLI, and MCP clients can all connect to the same listening archcar." / "Use one host:port plus the current token per client. Rotating the token revokes existing clients."

#### 6.4.6 "Phone" → **Pair a phone** (`settings/PairPhoneCard.tsx`, `settings/pairingReadiness.ts`, `electron/pairing.ts`, `electron/main.ts:412-466`)
- Copy: "Scan this code with Archductor for iOS to point it at this machine."
- Always asks **this machine's** daemon (`sendLocal`), never the selected remote: `get_remote_access` + `get_service_status`.
- **Readiness is stated up front** (before any click):
  - no access info → "Could not read this daemon's remote access settings."
  - no live listener but a configured one → "Remote access is set up for <addr>, but the daemon running now started before that and is not serving it." / fix "Quit and reopen Archductor; the listener comes up with the daemon that replaces it."
  - no listener at all → "This daemon has no remote listener, so a phone has nothing to connect to." / fix "Install the background service above with a listen address like 0.0.0.0:7420."
  - unparseable listen → `Could not read the listen address "<x>".`
  - loopback (127.0.0.1, localhost, ::1, [::1]) → "This daemon listens on <addr>, which only this machine can reach." / fix "Reinstall the background service above with 0.0.0.0:7420 to accept phones on your network."
  - no token → "This daemon has no access token yet." / fix "Install the background service above to create one."
  - Not-ready view has a **Check again** button (refetches both).
- Ready → **Show pairing code** → IPC `pairing:qr`. Main re-validates (its own error strings: "This daemon has no remote listener. Enable phone access first.", "This daemon has no access token yet. Install the background service first.", "This daemon only listens on loopback, which a phone cannot reach."), builds the payload and opens a **separate window**.
  - Payload JSON: `{"v":1,"label":<os.hostname()>,"token":<token>,"address":"<host>:<port>"}`.
  - Wildcard binds (`0.0.0.0`, `::`, `[::]`) are replaced by a preferred host: a Tailscale address (IPv4 in 100.64.0.0/10 **and** on an interface named tailscale*/ts*/utun*/…tailscale…) → else a private LAN IPv4 (10/8, 192.168/16, 172.16–31) → else the hostname.
  - QR: SVG, error-correction level M, margin 1.
  - Window: 340×430, not resizable/minimisable/maximisable/fullscreenable, title "Pair a phone", child of the main window, no menu, sandboxed, no preload, no node integration, devtools off, loaded from a base64 `data:` URL with CSP `default-src 'none'`. Content: the QR on a white rounded 260×260 tile, the address in monospace, and the warning "Anyone who scans this gains full control of this machine. Close this window once the phone has paired." A second request closes the previous window first.
  - **Security property to preserve**: the token/QR never reaches the app renderer; it only learns the address.
- After showing: hint "The code for <addr> is open in its own window. Anyone who scans it gains full control of this machine, so close that window once the phone has paired; `archductor service token --rotate` revokes it." Errors are shown inline.

### 6.5 Agents (`Settings.tsx:358-379`)
- **Environment → System readiness** (`components/SetupReadiness.tsx:53-97`): RPC `get_setup_readiness {recheck}` via `setupStore`. Header text: "GitHub and a launchable agent provider are ready." or the report's `feedback` or "Check host tools and provider auth."; pill **Ready** / **Action required**; a row per tool: state pill (Ready / Action / Missing), name, detail, and an **"Install ↗"** link for non-ready rows with a known URL (GitHub CLI, Codex, Claude, OpenCode); **Recheck tools** ("Checking...") which refreshes the daemon's process environment first; a `refresh_error` shows "<error> Restart Archductor if the tool was just installed.". (The same store drives the blocking setup modal at startup: `setupStore.blocked()` = report exists and is not complete.)
- **Skills and MCP → Skills card** (`settings/SkillsCard.tsx`): RPCs `list_skills`, `get_sync_plan {selection:{}}`. Text "N skill(s) installed across this machine's agents. Type `/` in a chat to use one."; hint "Every agent is in sync." or "N change(s) would bring every agent into sync."; buttons **Sync across agents…** (opens the sync dialog) and **Refresh** (refetches the skills count only — the plan count is not refetched).
- **Sync skills dialog** (`components/SyncSkillsDialog.tsx`, modal "Sync skills and MCP servers"):
  - Header: "Writes to the agent config on **this machine | <client label>**. Nothing is deleted; replaced files are backed up alongside the original." (writes into `~/.claude`, `~/.codex`, `~/.cursor` on the daemon's machine).
  - "Reading providers…" while loading.
  - **"Sync into"** — a checkbox per provider.
  - **Rows** — one per skill and per MCP server: checkbox, kind label ("Skill" / "MCP server"), name, and state "in sync" or "adds to <providers>" (only providers that can hold that kind — `skill_providers`/`mcp_providers`, e.g. Cursor takes MCP servers but no skills — and that aren't excluded).
  - **Preview** — the plan's actions verbatim: `→ <item> → <provider>`, the target path, and an "overwrite" tag; or "Nothing to write — every provider already matches."
  - Buttons: Cancel; **Sync N change(s)** (disabled when 0 or busy; "Syncing…").
  - RPCs: `get_sync_plan {selection}` (once unfiltered for the inventory; again on every toggle for the preview; selection = included `skills`, `mcp_servers`, `providers`), `apply_sync {selection}` → `sync_applied {applied}`. Toasts: "Everything was already in sync." / "Synced N item(s)." / "Sync failed." / "Sync failed: <msg>".
- **Maintenance → Recovery**: description starts "Recovery has not run in this window."; button **Run recovery check** ("Checking..."). RPC `recover_workspace_lifecycle_jobs` → `{recovered, reconciled_processes}`. Result text: "No pending workspace lifecycle jobs or stale script processes needed recovery." or "Recovered N lifecycle job(s) and reconciled M stale script process(es)." or "Recovery failed: <msg>".

### 6.6 Usage (`settings/ProviderUsageCard.tsx`) — "Plan quota"
RPC `get_provider_usage {refresh}` (`refresh:true` only on manual refetch) → `{providers:[ProviderUsageReport]}`. The daemon reads each provider CLI's stored credentials and calls that provider's account endpoint.
- Loading (first time): "Asking each provider…". Error: "Could not read provider usage: <msg>" with the **last good snapshot kept** underneath.
- Per provider block (muted when `status !== "ok"`): display name; plan chip (if `plan`); headline:
  - status not ok → `message` or "No usage available."
  - no meters → `message` or "No active limit window."
  - else by the worst meter: ≥100% "Out of room on <label>."; ≥80% "<left>% left on <label>."; else "On track. <left>% left on <label>."
- Meter row: label, optional detail, reset label, a progress bar (`role=progressbar`, width clamped 0–100, class `warning`/`critical` from `severity`), and "<n>% used".
- Reset label (`resets_at` is **epoch seconds**): "Resetting now" if past; within 7 days "Resets today|<Weekday> <h:mm>"; later "Resets <Mon D>".
- If status isn't ok and there's a `manage_url`: button **Open <provider> usage** (external browser).
- Footer button: **Refresh** / "Refreshing…" / **Try again** (when there are no providers but an error).

### 6.7 Repository behavior (`Settings.tsx:389-671`) — **daemon-stored**, layered TOML
Scope picker and layers:
- **Repositories** list: "Global defaults — Fallback prompts, runs, workspace defaults, and behavior" + one row per repository showing "N active / M total workspaces". Heading is "Repository Behavior" for global, else the repo name.
- With a repo selected: a **Repository / Local** segmented control (the committed layer vs the local override layer). Global scope has a single layer.
- RPCs: `get_settings_source {repository?, layer?}` → `{toml}` (refetched whenever repo/layer changes); `save_settings {repository?, layer?, toml}` → `settings_saved` (validated server-side).
- **There is no raw TOML editor and no "effective" view in the UI.** The file header comment describes Effective/Source panes (`:32-37`) but the page only renders form rows, each of which does line-level surgery on the loaded source TOML (`settings/toml.ts`): find `[section]`, read/replace/insert/remove one `key = value` line, preserving comments and key order. Values written as JSON-quoted strings, bare integers (`/^-?\d+$/`), or `true`/`false`; an empty/invalid value **removes the key**; a missing section is appended. Reading strips trailing `# comments` outside quotes and unquotes basic/literal strings. It does not understand inline tables, arrays, multi-line strings, or dotted keys.
- **Prompt Packs** (only with a repo selected and ≥1 pack): RPC `list_prompt_packs {repository}` → `{packs, active}`. Row "Active prompt pack — Switch the committed prompt set for this repository." with a chip per pack; the active one shows " ✓", is disabled, tooltip "Active pack"; others tooltip "Switch to <pack>" → RPC `set_active_prompt_pack {repository, pack}` (applies immediately, independent of Save; on failure the list is refetched).
- Form rows (section.key → control):
  - **Prompts**: `prompts.general` "General instructions — Prepended to the first managed chat turn." (text, placeholder "Prefer small, reviewable changes..."); `prompts.code_review` "Code review — Used for review staging and review-focused agent work." (text). Both are single-line inputs.
  - **Runs And Checks**: `scripts.setup` (placeholder "pnpm install", "Command run when preparing a workspace."); `scripts.run` ("pnpm dev", "Default local run command."); `scripts.run_mode` select Inherit / Concurrent / Nonconcurrent ("Whether run commands can execute concurrently."); `scripts.test` ("cargo test"); `scripts.lint`; `scripts.typecheck`; `scripts.build`.
  - **Workspace Defaults** (`[customization.workspace_defaults]`): `base_branch` ("main"); `branch_prefix` ("lc"); `workspace_parent` ("/path/to/workspaces", "Override where new worktrees are created."); `port_block_size` (number, "10"); `default_visible_tab` select Inherit / Changes / Files / Intel / Terminal.
  - **Git Behavior** (`[git]`, tri-state selects Inherit / On / Off): `delete_branch_on_archive`, `archive_on_merge`, `worktree_push_auto_setup_remote`.
- **Changes** row: title "Global defaults" or "<layer> overrides"; "Save the individual settings above."; meta = status, else "Unsaved changes"/"Saved"; **Save** button (disabled when not dirty; carries the `save` shortcut hint, default `mod+s`); accent when dirty. Status texts: "Saving...", "Saved", "Save failed: <message>", "Save failed".
- Edge cases: switching repo/layer with unsaved edits **silently discards them** (the draft is replaced when the new source loads; no prompt). If loading the source fails the draft becomes the literal text `# failed to load source: <msg>` and Save would write edits on top of that comment.

### 6.8 Advanced (`Settings.tsx:677-724`) — "Updates"
- **Update ready** row (only when the main process has announced one): description/button from `updateToastCopy` — "Archductor <v> is ready to install" + **Restart to update**, or "Archductor <v> is available" + **Download** → IPC `app:install-update`. This is the non-toast way to act on a found update.
- **App updates** row: description "Check GitHub releases for a newer build." until checked; **Check for updates** ("Checking...") → IPC `app:check-for-updates` (GitHub `releases/latest` API). Result text: "Update check failed: <err>" / "Update available: <version>" / "Archductor is up to date." / "Current version <v>". When a release URL is known an **Open release** button opens it externally.
- **Daemon card** — see §9.2.

### 6.9 Where each setting lives

| Setting | Storage |
|---|---|
| Default provider/model, turn sound, quiet-on-screen, keybinding overrides, sidebar collapsed, pinned workspaces, layout preset per `realm:workspace` | **localStorage** `archductor.prefs.v1` (`store/prefs.ts:110-121`) |
| Dismissed update version | **localStorage** `archductor.update.dismissed.v1` |
| Theme, density, accent, 16 colors, fonts + sizes, terminal scrollback | **daemon TOML**, global layer, `[customization.view]` / `[customization.view.colors]` — shared with the CLI and every client of that daemon |
| Prompts, scripts, workspace defaults, git behavior | **daemon TOML**, global or per-repo `repository`/`local` layer |
| Active prompt pack | daemon (per repository) |
| Saved clients / active client | **main-process files** (`clients.json`, mirrored to the CLI's `remote.json`); tokens stay in main |
| Service install, listen address, remote token, MCP registration, daemon auto-update flag | the **daemon/host** (service manager, daemon config, agent CLI configs) |
| Active settings section, dashboard project tab, history filter, achievements tab/"show locked" | not persisted |

`prefs.ts` still declares `theme` (dark|light, default dark), `accent`, and `density` (default cozy) with setters, but `persistedPrefs` does **not** write them — they are in-memory only (see §11).

---

## 7. Appearance system

### 7.1 Sources of truth and application (`store/appearance.ts`, `App.tsx:121-132`)
- On startup `appearanceStore.refresh()` reads `get_settings` + `get_settings_source` (`store/index.ts:136`); on failure it applies defaults. After any appearance save it is called again.
- `applyAppearance` sets on **`<body>`**: `lc-theme-dark` or `lc-theme-light` (theme `system` follows `prefers-color-scheme: dark`, live — a media-query change listener re-applies while theme is system), always `lc-custom-colors`, one of `lc-density-{compact,cozy,comfortable}`, and at most one `lc-accent-{champagne,ivory,sage,steel,mauve}` (only when `accent_color` names a preset).
- Inline CSS variables on `<html>` (and color tokens also on `<body>`): **only color keys the user explicitly set in the source TOML are pinned inline**; all others are removed so the stylesheet palette (and its light variant) applies. Always set: `--ui-font-sans`, `--ui-font-mono`, `--ui-text` (px), `--code-size` (px), `--terminal-font`, `--terminal-font-size` (px).
- Before the daemon's appearance has loaded, `App.tsx` applies a fallback from in-memory prefs (dark theme, champagne accent, compact/comfortable class only). Once `appearanceStore.state.loaded` is true that effect no longer runs.
- **Accent resolution** (`parseAppearance`, `:239-287`): `accent_color` is read from the *saved source* (the effective view contains the daemon's built-in value, which would mask the default preset); fallback = `colors.accent` if one was saved, else the default preset **name** "Champagne". An explicit saved `colors.accent` (section form, inline table, or quoted key) wins over the preset. `accent_color` may be a preset name or a raw hex.
- Other entry points that write appearance: command palette "Switch to light/dark theme" and "Cycle accent → <next>" (`CommandPalette.tsx:209-241`) via `updateGlobalAppearance` — read fresh source and save on the *same* daemon even if the selection changes mid-flight; refuses to guess the daemon before the client list has loaded ("Could not determine the selected daemon; appearance not saved"); failure toast "Could not update appearance: …".

### 7.2 Themes
- **Dark** (default palette), **Light**, **System** (follows OS). There are no separate user-selectable "charcoal"/"neutral" themes — `charcoal/` and `neutral/` are *override passes* inside base.css (§7.8), i.e. the dark look is "neutral charcoal".
- Light is implemented as `body.lc-theme-light` restating the token scales (`styles/polish/08-light.css:18-129`) plus per-surface patches (`theme/16…19-light-*.css`, rest of `08-light.css`).
- `color-scheme` is bound to the theme class so native controls, carets and scrollbars follow the app, not the OS (`polish/01-foundation.css:225-233`); `accent-color: var(--lc-accent)`.

### 7.3 Accent options (name → dark hex / light hex; text-on-accent)

| Accent | Dark `--lc-accent` | Light `--lc-accent` |
|---|---|---|
| Champagne (default) | `#cdb88f` | `#7d6638` |
| Ivory | `#e8e4da` | `#746748` |
| Sage | `#a3bba8` | `#527058` |
| Steel | `#97a9c6` | `#506a92` |
| Mauve | `#bba3c6` | `#805a91` |

`--lc-accent-fg`: `#0b1020` in dark, `#ffffff` in light. Sources: `theme/15-accent-density.css:14-37`, `polish/08-light.css:471-494`, swatches `store/appearance.ts:43-49` / `store/prefs.ts:49-55`. A custom hex accent is theme-blind (same value in both themes). Legacy accents (blue/green/amber/rose) from older profiles fall back to champagne (`prefs.ts:155-160`).
Accent-derived tokens (declared on `body` so they follow theme + accent): `--accent-wash` 14%, `--accent-wash-soft` 8%, `--accent-edge` 42%, `--accent-ring` 32% (all `color-mix` with transparent), `--lc-border-active` = accent, `--status-info` = accent (`01-foundation.css:374-390`).

### 7.4 Density levels
- **compact** — `.lc-density-compact`: rows/cards padding 8px, workspace rows `4px 10px`, sidebar nav min-height 26px, page/board padding `18px 22px` (`theme/15-accent-density.css:40-60`).
- **cozy** — no class rules of its own; renders the plain "dense default" pass (`polish/12-dense.css`: chat prose 13px/1.55, reasoning 12.5px, user bubble 13px, tool rows 24px/12px, sidebar rows 30px, nav 28px, project rows 26px, rail rows 20px, buttons 24px/12px, page padding `14px 18px`).
- **comfortable** — `body.lc-density-comfortable` (`polish/09-comfort.css`, 65 selectors; plus `theme/15`: padding 14px, workspace rows `12px 12px`, nav 40px, page padding 32px): chat prose 15px/1.7, reasoning 14px/1.65, user bubble 15px, larger paragraph/heading rhythm, taller rows.
- Default from the daemon path is **compact** (`DEFAULT_APPEARANCE`); the in-memory prefs default is cozy.

### 7.5 The 16 semantic color tokens (settings key → CSS variable → extra aliases pinned with it)

| Key | CSS var | Aliases | Dark default | Light value |
|---|---|---|---|---|
| background | `--lc-bg` | — | `#0f0f11` (`--el-0`) | `#f3f3f5` |
| surface | `--lc-surface` | `--ui-panel` | `#161618` (`--el-1`) | `#fafafa` |
| surface_raised | `--lc-surface-raised` | `--ui-panel-3` | `#232327` (`--el-3`) | `#ffffff` |
| surface_muted | `--lc-surface-muted` | *(none — deliberately not `--ui-panel-2`)* | `#161618` (`--el-1`) | `#f3f3f5` |
| hover | `--lc-hover` | `--ui-panel-hover` | `rgba(255,255,255,.05)` | `#eeeef1` |
| hover_soft | `--lc-hover-soft` | — | `rgba(255,255,255,.05)` | `#f4f4f6` |
| border | `--lc-border` | `--ui-border` | `rgba(255,255,255,.08)` | `rgba(15,15,20,.1)` |
| border_strong | `--lc-border-strong` | `--ui-border-strong` | `rgba(255,255,255,.14)` | `rgba(15,15,20,.16)` |
| text | `--lc-text` | — | `#c9c9ce` (`--fg-body`) | `#3d3d45` |
| text_strong | `--lc-text-strong` | — | `#ededef` (`--fg-heading`) | `#17171c` |
| text_muted | `--lc-text-muted` | — | `#9d9da6` (`--fg-label`) | `#67676f` |
| accent | `--lc-accent` | — | `#cdb88f` | `#7d6638` |
| accent_fg | `--lc-accent-fg` | — | `#0b1020` | `#ffffff` |
| success | `--lc-success` | `--lc-status-success` | `#5fb98a` | `#16754a` |
| warning | `--lc-warning` | `--lc-status-warning` | `#d9a441` | `#8a5d0a` |
| danger | `--lc-danger` | `--lc-status-danger` | `#e5676b` | `#b7362d` |

(`store/appearance.ts:117-151`; ladder values `polish/01-foundation.css`; light `polish/08-light.css`.) The older literal values in `theme/01-tokens.css:6-25` (`#111111`, `#171717`, …) are superseded by the body-level repointing in `01-foundation.css:143-217`.

### 7.6 Design-scale tokens (non user-editable; `polish/01-foundation.css:16-119`)
- **Elevation ladder** (dark / light): `--el-0` `#0f0f11`/`#f3f3f5` window; `--el-1` `#161618`/`#fafafa` sidebar, panels, tab bars; `--el-2` `#1c1c1f`/`#ffffff` main content (forward of chrome); `--el-3` `#232327`/`#eeeef1` raised cards/inputs/buttons; `--el-4` `#2a2a2f`/`#ffffff` popovers/dialogs; `--el-code` `#141416`/`#f6f6f8`. Semantic aliases: `--surface-{window,panel,content,raised,overlay,code}`.
- **Overlays**: `--overlay-hover` 5% white (light: 5% dark), `--overlay-selected` 8% (light 9%). Hover/selection are overlays, never ladder steps.
- **Edges**: `--edge-lit` (inset top highlight), `--edge-hairline` 8%, `--edge-hairline-strong` 14%.
- **Radius**: `--r-xs` 4, `--r-sm` 6, `--r-md` 8, `--r-lg` 12, `--r-pill` 999.
- **Shadows**: `--sh-1…4` (two-layer; much lower alpha in light).
- **Text ramp**: `--fg-heading` `#ededef`, `--fg-body` `#c9c9ce`, `--fg-label` `#9d9da6`, `--fg-faint` `#70707a` (line numbers/timestamps only). Light: `#17171c`, `#3d3d45`, `#67676f`, `#9a9aa4`.
- **Status**: `--status-success/warning/error` (= table above), `--status-info` = accent.
- **Tints** for chips: `--tint-{pos,neg,warn,info}` + `-fg`.
- **Syntax** (`styles/syntax.css` consumes): keyword `#b9a4e8`, string `#9ccf9a`, number `#e0b97c`, function `#8fb4f0`, type `#7fc8c8`, comment = faint, punctuation = label (light: `#6b3fa0`, `#2f6b3a`, `#8a5320`, `#1f5fa8`, `#176b6b`).
- **Diff**: add/del accents = status success/error; row tints 10%, word tints 22% (light has opaque `#e7f6ec`/`#fdecec`).
- **Focus**: default `:focus-visible` outline 2px accent (offset 2px) for buttons/links/tabs, 2px `--accent-edge` (offset 1px) for inputs; never on pointer focus. `::selection` = accent at 32%. Thin custom scrollbars (10px, pill thumb).
- PR-state colours in the sidebar (`motion/03-pr-state.css`): grey no-changes/closed/unknown; `#b99a55` no PR; accent for uncommitted/unpushed; `#7ba7d4` checks running; `#8f9bb3` behind base; `#e08585` conflict/checks failed; `#72c293` ready; `#a98cd8` merged.

### 7.7 Font and size tokens (`theme/01-tokens.css:37-96`)
- `--ui-font-sans`: "Mona Sans", "Inter", "SF Pro Text", "Segoe UI", sans-serif. `--ui-font-mono`: "Commit Mono", "JetBrains Mono", "SF Mono", "Cascadia Mono", Menlo, monospace. Aliases `--code-font`, `--font-mono`, `--lc-mono`. **No `@font-face` anywhere and no font files in `src/assets`** — fonts resolve from whatever is installed on the system.
- `--ui-text` 13px (user-settable), `--ui-text-sm` 12px, `--ui-text-xs` 11px, `--ui-line` 1.35, `--code-size` 12.5px in CSS (but always overridden inline to the code font size, default 13), `--code-line` 1.5, `--code-tab` 2, `--ui-control-h` 30px, `--ui-pad-x` 12px, `--ui-radius` → `--r-sm`.
- Reading measure: `--chat-measure` 72ch (agent replies), `--chat-measure-secondary` 62ch (reasoning).
- `--terminal-font`, `--terminal-font-size` set inline.

### 7.8 Terminal options (`store/appearance.ts:343-353`, `pages/TerminalPanel.tsx:60-65`)
xterm is constructed with `fontFamily` = terminal font, `fontSize` = terminal font size, `scrollback` = terminal scrollback, `theme.background` = `colors.background`, `theme.foreground` = `colors.text` (from the parsed appearance, i.e. dark defaults unless the user set those colors — it does not follow the light theme's stylesheet values), plus `cursorBlink: true`, `convertEol: true`. Read once at mount → existing terminals do not restyle on change.

### 7.9 Stylesheet structure — import order is load-bearing
`src/index.tsx:4-8` imports, in this order: **`styles/theme.css` → `styles/base.css` → `styles/motion.css`**. (`styles/syntax.css`, 125 lines, is separate.) Later rules beat earlier ones at equal specificity purely by position; reordering or alphabetising changes the rendered app.

1. **theme.css** (61 lines, 42 files) — colours/typography ported from the GTK app, in numbered order.
2. **base.css** (90 lines) — geometry, described as "four passes, each sweeping the same surfaces to correct the one before", plus a fifth:
   - `layout/` (24 files) — the original GTK-port geometry
   - `charcoal/` (8) — "professional charcoal" normalisation onto shared tokens
   - `neutral/` (2) — "neutral charcoal" retint (now only surface rules; tokens moved to polish)
   - `final/` (6) — last-word overrides
   - `polish/` (13) — the shared scales (elevation, radius, shadow, focus), light theme, density, Archductors
3. **motion.css** (28 lines, 6 files) — last so reduced-motion wins.

A Rust rewrite does not need the passes — it needs the *resolved* result: the token tables in §7.5–7.7 plus per-surface metrics.

Per-surface files (lines):
- **theme/**: 01-tokens 97 · 02-toasts 70 · 03-typography 129 · 04-sidebar 44 · 05-client-switcher 189 · 06-sidebar-nav 128 · 07-workspace-rows 78 · 08-controls 194 · 09-dashboard 170 · 10-command-center 119 · 11-repo-and-actions 85 · 12-setup-modal 178 · 13-project-create 123 · 14-settings 352 · 15-accent-density 82 · 16-light-base 217 · 17-light-surfaces 200 · 18-light-chat 150 · 19-light-panels 146 · 20-sidebar-detail 79 · 21-workspace-header 101 · 22-workspace-tabs 267 · 23-right-panel 139 · 24-changes-and-files 158 · 25-run-console 164 · 26-nav-misc 59 · 27-chat-chrome 143 · 28-chat-timeline 231 · 29-chat-markdown 101 · 30-chat-composer 150 · 31-dialogs 89 · 32-chat-send 85 · 33-diff-checks 81 · 34-refinements 205 · 35-form-refinements 154 · 36-history 48 · 37-custom-colors 120 · 38-settings-shell 195 · 39-settings-rows 277 · 40-achievements 280 · 41-provider-usage 81 · 42-attention 105
- **layout/**: 01-reset 66 · 02-chrome 119 · 03-sidebar 256 · 04-page 38 · 05-dashboard 136 · 06-workspace-shell 75 · 07-chat 635 · 08-files-changes 238 · 09-history-terminal 65 · 10-chat-inline-events 150 · 11-diff 230 · 12-dialogs 392 · 13-toasts 63 · 14-topbar 186 · 15-pr-and-runs 333 · 16-selects 173 · 17-file-tree 47 · 18-onboarding 34 · 19-command-palette 139 · 20-readiness-file-viewer 162 · 21-markdown 121 · 22-attachments 40 · 23-context-menu 65 · 24-misc 110
- **charcoal/**: 01-typography 19 · 02-sidebar 133 · 03-workspace 201 · 04-chat 115 · 05-right-panel 451 · 06-dashboard 83 · 07-chat-plan 351 · 08-files-runs 55
- **neutral/**: 01-tokens 41 · 02-surfaces 302
- **final/**: 01-chat-tabs 229 · 02-panels 171 · 03-sync-dialog 179 · 04-modular-workbench 653 · 05-peek-and-keyboard 245 · 06-workspace-panes 123
- **polish/**: 01-foundation 389 · 02-shell 158 · 03-dashboard 145 · 04-chat 196 · 05-panels 167 · 06-overlays 201 · 07-settings-history 114 · 08-light 494 · 09-comfort 237 · 10-fit-and-finish 125 · 11-rail-and-board 146 · 12-dense 115 · 13-archductors 432
- **motion/**: 01-tokens 168 · 02-loader 157 · 03-pr-state 112 · 04-surfaces 311 · 05-polish 74 · 99-reduced 20
- Total ≈ 17,350 lines across 105 files.

---

## 8. Notifications and sounds

### 8.1 OS notifications
Pipeline: every daemon event passes through `applyEvent` (`store/reducer.ts:319-323`) → unless redundant, `notificationForArchcarEvent` (`lib/eventNotifications.ts`) builds `{id, title, body}` → IPC `app:notify` → Electron `new Notification({title, body}).show()` (`electron/main.ts:828-838`).

**Triggers and text** (wording is mirrored in `crates/core/src/notifications.rs` for APNs and on iOS — change all three together):

| Event | id | Body |
|---|---|---|
| `provider_interaction_requested` | `interaction-<id>` | `Needs you: <title> — <detail>` (either half may be absent; just "Needs you" if both are) |
| `turn_completed` | `turn-<session>-<thread>-<status>` | `<Outcome> <in|after> <duration> · <agent>` |
| `session_error` | `session-error-<session|unknown>-<thread|unknown>` | `Failed: <message>` |
| `background_task_updated` (status `ready` or `failed` only) | `background-task-<id>-<status>` | `Task ready: <detail>` / `Task failed: <detail or error>` |

- **Title** = `"<workspace> · <chat title>"`, falling back to whichever half is known, then `Thread <id>`, then `Archductor`. Chat title is truncated to 44 chars. For an interaction the workspace/provider come from the interaction record itself; for an Archductor chat the title is `Archductor · <name>`; for background tasks it is `<workspace_name> · <task title>`.
- **Turn outcome**: completed/success/succeeded/ok → "Done in …"; failed/error/errored → "Failed after …"; interrupted/cancelled/canceled/stopped/aborted → "Stopped after …"; deferred/queued/paused → "Paused after …"; anything else → the status capitalised + "after". Missing status = "completed". No duration → just the label.
- **Duration** format: `<1s` → `840ms`; `<60s` → `18.3s`; else `4m 12s` (seconds zero-padded).
- **Agent**: the chat's model label if recorded, else the capitalised provider key; omitted if neither.
- Bodies are whitespace-collapsed to one line and truncated to **120 chars** at a word boundary with `…` (hard cut for a single long token).
- Context (workspace, chat title, model, provider) comes from the already-loaded thread lists; missing context only costs detail.

**Suppression ("redundant")** (`reducer.ts:295-302`):
- Window **not focused** → always notify.
- Window focused and the event names **no thread** → suppressed. (So background-task notifications, and a `session_error` without a thread id, only appear when the window is unfocused.)
- Window focused and the thread is **in view** on the workspace or Archductor page (focused pane's chat — unless a file covers it — or another pane's active chat) → suppressed. A chat in a different workspace/tab still notifies even while focused.

**Click behaviour**: none is implemented — no `click` handler is attached, so clicking a banner does not navigate to the chat (the OS may activate the app). The `id` is passed but ignored by main: no dedupe, no replace, no grouping. `Notification.isSupported()` false or an empty title → `{ok:false}` silently.

**Do-not-disturb**: OS notifications are **not** gated on DND by the app (the OS handles banners). DND only gates the sound (§8.2).

No in-app notification centre; no notification settings (cannot be turned off in-app); no dock/taskbar badge in these files.

### 8.2 Turn-finished sound (`store/turnSound.ts`, `lib/chatBusy.ts`, `lib/turnSoundPlayer.ts`, `electron/doNotDisturb.ts`)
- **Asset**: `src/assets/sounds/turn-complete.wav`, bundled, played via one reused `Audio` element at **volume 0.6**, rewound to 0 each time; play failures are swallowed.
- **When**: once per **busy → idle falling edge** of a chat as a whole. "Busy" = main agent not idle (streaming, tool-calling, starting) **or** any subagent still running (only counted while the session is alive). Details: running `subagent_card`/`nested_transcript_card` rows count; a `subagent_card` nested under a parent does not (it is the prompt and never completes); an unmarked `background_card` (a shell command, e.g. a dev server) does not; any running row flagged `background_agent` does. A chat **blocked on a question counts as not generating**, so an agent parking on an ask rings too (unless a subagent is still running).
- **Edge detector**: per thread; the first observation only records a baseline (no ring on app start, reconnect, or re-reading an idle chat); reset on daemon switch (thread ids are per daemon).
- Observation points: after every chat snapshot/projection pull (`reducer.ts:102`), session start (busy only, `canFinish:false`), `session_exited`, `provider_interaction_resolved`, composer send (`Composer.tsx:384`), and `turn_completed` (forces "was busy" so a very short turn still rings; the settled pull that follows decides the finish).
- **Gate** (`shouldPlayTurnSound`): pref "Sound when a chat finishes" on; and not ("Quiet for the chat on screen" on **and** this chat is the focused pane's chat in a focused window, or the Archductor page's chat).
- **DND**: asked at play time via IPC `app:do-not-disturb`; after it returns the gate is re-checked (the check can take up to 1 s). Platform support: **Linux/GNOME only** — `gsettings get org.gnome.desktop.notifications show-banners` printing `false` means DND (1 s timeout). **macOS and Windows always report false** (no public API). Any failure → false (prefer ringing over swallowing the signal).
- Side effect regardless of sound: sets `completedTurnAttention` on the chat (the "finished, not yet seen" marker shown on tabs/sidebar), cleared when the chat is actually seen.

### 8.3 In-app toasts (`store/toasts.ts`)
Corner stack, kinds `info` / `error`; default TTL **6000 ms** info, **8000 ms** error, `0` = sticky; optional action button and `onDismiss` callback; exit animation 160 ms during which the toast is non-interactive. Enter slide-up, hover lift.

---

## 9. Updates

### 9.1 App updater (`electron/updater.ts`, `electron/main.ts:895-995`, `store/update.ts`, `App.tsx:141-155`)
**Mode** (decided once at startup):
- not packaged (dev) → `disabled` (no checks at all)
- Windows → `install`
- Linux → `install` only when launched as an AppImage (`$APPIMAGE` set), else `open` (deb/rpm are owned by the package manager)
- macOS → `install` (signed + notarised builds); if electron-updater reports a signature error (`/signature|not signed|codesign/i`) the machine is **demoted to `open`** for the rest of the run; transient errors (offline, missing feed) do not demote
- anything else → `open`

**Schedule**: first check **10 s** after launch, then every **6 h**.
- `install` mode: electron-updater with `autoDownload = true`, `autoInstallOnAppQuit = true`, no logger; on `update-downloaded` → announce `{version: "v<x>", mode:"install"}`. Errors are logged only — never a dialog.
- `open` mode: poll GitHub `https://api.github.com/repos/perceo-ai/conductor-arch/releases/latest` (headers `Accept: application/vnd.github+json`, `User-Agent: Archductor/<version>`); if `tag_name` > current (first three numeric components, leading `v` stripped) → announce `{version, mode:"open", releaseUrl}`.
- Announcements are de-duplicated per version and remembered in main (`pendingUpdate`) so a renderer that mounts late can fetch it (IPC `app:update-state`); event channel `app:update-ready`.

**Renderer toast — the idle gate** (`store/update.ts`):
- Offer only when: an update is pending **and** the workspace inventory has loaded at least once **and** **all agents are stopped** — every workspace row (archived included) has `activeSessions === 0` and `!runRunning` — **and** the version was not dismissed before **and** it wasn't already offered this run.
- Re-evaluated reactively on every change to the pending update, inventory-loaded flag, or any row's session/run counts, so a download that lands mid-run surfaces the moment the last agent stops.
- Toast is **sticky** (ttl 0), kind info. Copy: install mode — "Archductor <version> is ready to install" + button **Restart to update**; open mode — "Archductor <version> is available" + button **Download**.
- Any dismissal (acting or closing) writes the version to `localStorage["archductor.update.dismissed.v1"]` → that version is never offered again (this run or later); a newer version asks afresh.
- Action → IPC `app:install-update`: install mode → `autoUpdater.quitAndInstall()` (after the IPC reply); open mode → opens the release URL in the browser (validated as an external target; falls back to the releases page `https://github.com/perceo-ai/conductor-arch/releases/latest`). No pending update → `{ok:false, error:"no update is ready"}`.
- Settings → Advanced shows the same pending update as a row regardless of the idle gate or dismissal (§6.8), plus the manual check.

**After an app self-update**: on launch `actions.finishBundledDaemonUpdate()` asks *this machine's* daemon for its update status; if `channel === "desktop_app"` and `restart_pending`, it applies the update **unforced** (agents mid-turn win; the next launch retries); all failures are silent (`store/actions.ts:452-468`, `App.tsx:165-166`).

### 9.2 Daemon update card (`settings/DaemonUpdateCard.tsx`, `lib/daemonUpdate.ts`, `store/actions.ts:385-448`)
Title "Daemon · <active client label>" — follows the client switcher and is **re-keyed on the selected client** so one daemon's version never sits above a button that updates another. CLI equivalent: `archductor remote update <client>`.
- RPC `get_update_status` → `{current_version, on_disk_version, latest_version, update_available, can_self_update, restart_pending, channel, guidance, auto_update}`.
- Status unavailable (older daemon) → "This daemon predates remote updates. Install the new release on it by hand once and restart its service; after that it can be updated from here."
- Headline / action:
  - channel `development` → "v<cur> · development build" + guidance; no button; the auto-update checkbox is hidden
  - `restart_pending` → "v<cur> running · v<disk> installed" + button **Restart onto v<disk>**
  - no `latest_version` → "v<cur> · not checked for updates yet"
  - not `update_available` → "v<cur> · up to date"
  - available and `can_self_update` → "v<cur> · v<latest> available" + button **Update to v<latest>**
  - available, cannot self-update → same headline + the daemon's guidance text (how to update by hand)
- **Apply**: RPC `apply_update {force}` → `update_applied {update:{from_version,to_version}}`; then wait 2 s and poll `get_update_status` every **1 s** for up to **60 s** until `current_version === to_version` (request failures during the restart are expected and ignored), then refresh inventory. Feedback: "Updating daemon…" → "Now running v<to> (was v<from>)." Timeout: "the daemon did not come back on v<to> within a minute; check its service". If the user switches daemons mid-update: "switched daemons during the update; v<to> was being installed on the previous one".
- **Busy agents**: if the failure text contains "mid-turn" (the daemon refused because agents are running), a second button appears — **Update anyway (stops running agents)** → `apply_update {force:true}`.
- **Checkbox "Update automatically when idle"** → RPC `set_auto_update {enabled}`; feedback "The daemon now updates itself when a release is out and no agent is mid-turn." / "Automatic updates are off."
- One action at a time; failures "<Label> failed: <message>".

---

## 10. Motion layer summary

Files `styles/motion/*` (loaded last). Rules of the system: durations/easings are tokens, never literals; all keyframes are named `mo-*` and defined only in `01-tokens.css`; animate transform/opacity only; entrances only (toasts are the one surface with an exit); overlays grow from their anchor; motion must mean something (origin, ongoing work, or a state change).

**Tokens** (`01-tokens.css:18-44`)
- Durations: `--mo-instant` 80ms, `--mo-fast` 140ms, `--mo-base` 220ms, `--mo-slow` 380ms.
- Loops: `--mo-loop-fast` 1200ms, `--mo-loop` 1800ms, `--mo-loop-slow` 2600ms.
- Easings: `--mo-out` cubic-bezier(0.22, 1, 0.36, 1) (entering); `--mo-in-out` cubic-bezier(0.4, 0, 0.2, 1) (moving between places); `--mo-spring` cubic-bezier(0.34, 1.56, 0.64, 1) (confirmations only).
- `--mo-stagger` 18ms.

**Keyframes (10)**: `mo-fade-in` (opacity 0→1) · `mo-rise-in` (opacity + translateY 8px→0) · `mo-scale-in` (opacity + scale .96→1) · `mo-slide-up-in` (translateY 12px→0) · `mo-slide-down-out` (to opacity 0, translateY 8px) · `mo-shimmer` (background-position 200%→−200%) · `mo-breathe` (opacity .45↔1) · `mo-pulse-ring` (opacity .55→0, scale .7→2.1) · `mo-spin` (360°) · `mo-dot-wave` (opacity .16→1→.16 with translateY −2px + scale 1.35 at 18%, back by 46%).

**Where applied**
- *Controls* (`04-surfaces.css`): colour/border/opacity transitions at fast; `:active` scale 0.97 at instant (not when disabled); inputs transition border/background/shadow.
- *Sidebar*: row hover transitions; a 2px accent **selection rail** that scales in vertically with the spring easing; rows rise in with stagger (steps for the first 8, capped at 8×18ms); the awaiting-input indicator breathes forever (the one deliberately persistent sidebar motion); project avatar scales 1.06 on hover.
- *Toasts*: slide-up in (base), slide-down out (fast, pointer-events none), hover lift.
- *Dialogs*: scrims fade (fast); dialog/setup modal scale in from centre (base). Menus/selects scale in from top centre (fast). Command palette scales from top centre; its first 5 results fade in staggered. The scrim's `backdrop-filter` is deliberately **not** animated (measured 2.5× frame cost).
- *Tabs*: accent underline scales out from centre (`scaleX`, base); a chat tab needing input breathes its dot.
- *Diff*: chevron rotates −90° when collapsed; hunks fade in; row hover instant.
- *Cards*: 1px hover lift with shadow transition; kanban columns rise in staggered by column.
- *Panels*: right-panel tab content fades (no slide); chat timeline `scroll-behavior: smooth`.
- *Chat* (`02-loader.css`): new message rows rise in (rows marked `data-row-settled` don't); streaming reasoning text gets a shimmer sweep + a breathing accent rail; streaming agent text gets a bottom-edge fade mask (last 1.5em) and a breathing accent caret; running tool cards spin a spinner.
- *Generation loader*: the **dot-grid loader** (`components/DotGridLoader.tsx`, `lib/dotGrid.ts`) — a 4×14 grid of 3.5px dots in 6px cells, all running `mo-dot-wave` over 1800ms; each dot's negative `animation-delay` = −(((col + row·0.55)/span)·0.62 mod 1)·period, so a diagonal wave travels across and is present from the first frame. `role="status"`, label default "Working"; coloured with the accent.
- *PR-state icons* (`03-pr-state.css`): only three states move — spin (checks running), breathe (needs attention), and a **one-shot** pulse ring when a row mounts in the ready state.
- *Focus rings* appear instantly, fade out at instant.

**Reduced motion** (`99-reduced.css`): under `prefers-reduced-motion: reduce`, **every** element's animation and transition duration collapses to **1ms** with iteration count 1 (not `none`, so `animationend`/`transitionend` still fire) and `scroll-behavior: auto`. Exception handling: the dot loader's dots stop and hold at opacity 0.55 so "working" is still conveyed by presence + label. The workbench has its own equivalent override (`final/04-modular-workbench.css:638-653`).

---

## 11. Surprising or easy to miss

1. **`mod+alt+t` "Toggle theme" is effectively dead.** The global shortcut calls `prefsStore.setTheme` (`App.tsx:267-268`), but the body-class effect that reads prefs is skipped once the daemon's appearance has loaded (`App.tsx:122`), and prefs' `theme`/`accent`/`density` are not persisted at all (`prefs.ts:110-121`). The working theme toggle is the palette command, which writes the daemon TOML. A rewrite should have one path: write `customization.view.theme`.
2. **Two overlapping appearance models**: legacy in-memory prefs (dark|light, cozy default) vs daemon TOML (system|dark|light, compact default). Only the daemon one is real after load.
3. **Appearance is per daemon, not per machine.** Switching to a remote daemon can change theme/fonts, and saving appearance changes it for every client and the CLI of that daemon.
4. **Settings has no raw TOML editor and no effective-config viewer**, despite the file's header comment and the "Advanced" search keywords ("toml", "settings file", "logs"). Only the form rows in Repository behavior and Appearance edit TOML.
5. **Unsaved repository-settings edits are discarded silently** on repo/layer switch; a failed source load becomes a `# failed to load source…` comment that Save would then write.
6. **Appearance changes do not preview** — nothing changes on screen until Save; terminal scrollback/fonts only affect terminals created afterwards.
7. **Custom colors are theme-blind**: any explicitly set color (and a hex accent) is pinned inline and identical in light and dark; only preset accents adapt. The default hover/border "colors" are `rgba()` strings that the hex validator would itself reject if retyped.
8. **Inline `colors = {…}` table locks the color editor** (must be detected).
9. **Keyboard settings are raw text inputs** saved on every keystroke; invalid chords silently revert; a shortcut cannot be *unbound* from the UI (clearing restores the default); assigning a chord silently steals it from another action; chords without Cmd/Ctrl are rejected.
10. **Settings search only filters the section list**, not settings; "Repo Overrides" entries are never filtered.
11. **OS notifications have no click-through, no dedupe, and no off switch**, and are not DND-aware. Thread-less events (background tasks) never notify while the window is focused.
12. **DND detection works on GNOME only**; on macOS/Windows the chime plays through Focus modes.
13. **The chime also rings when an agent stops to ask a question**, not only on completion, and waits for background subagents to finish.
14. **History has no "Needs you" state** and Restore is only in the right-click menu; the Dashboard's column rule and the card's colour rule are different functions (`awaitingInput` vs `blockedTasks`).
15. **Dashboard background tasks are polled (5 s)** even though a `background_task_updated` event exists; the "New background task" and "New workspace" buttons only appear with a specific project tab selected.
16. **Background-task agent list is hardcoded** (Codex/Claude) while the Archductor agent list comes from the daemon registry.
17. **Attention page**: the daemon's order must not be re-sorted; tier cut points (0–1 / 2–4 / 5+) are shared with iOS; unknown kinds must render; rows can be disabled; reopening always refetches; 2 s debounce + 20 s poll + 30 s "as of" tick.
18. **Achievements are entirely daemon-derived** (one RPC, 60 s client cache, no events) — nothing to port but the view; progress is within the current tier band.
19. **Archductor watch digests are user messages** parsed by regex from daemon-authored text; the wording in `crates/core/src/archductors.rs` is therefore a wire format. Cards are not clickable.
20. **Archductor on an old daemon**: an "unknown variant" error means "feature absent", shown as an empty list, not an error.
21. **An Archductor's agent can't be changed** after creation; the composer's model picker toasts instead.
22. **Pairing QR is a security boundary**: built and rendered in the main process, shown in an isolated window; always about the *local* daemon even when a remote is selected; wildcard binds are rewritten to a Tailscale/LAN address.
23. **Pairing readiness** distinguishes "configured but the running daemon predates it" (fix: restart the app) from "not configured".
24. **The Settings "Clients" add row requires a token**, so `ssh://` clients can only be added through the Add client dialog / Tailscale suggestions.
25. **The update toast waits for every agent and run script to stop** (archived workspaces included) and is remembered-as-dismissed per version in localStorage; the Settings row ignores both.
26. **Daemon update "busy" detection is a substring match on "mid-turn"** in the error text — a wire-format dependency on the daemon's message.
27. **After the app updates itself it silently restarts the bundled local daemon** onto the new binary on next launch, only when idle.
28. **No fonts are bundled** — Mona Sans / Commit Mono render only if installed; otherwise the fallback chain applies.
29. **Epoch-seconds timestamps**: `generated_at`, `resets_at`, `updatedAt` etc. arrive as digit strings/numbers in seconds; `relativeTime` treats values < 1e11 as seconds.
30. **Daemon-epoch guard**: achievements, attention, Archductors (and turn-sound edges) all drop responses/state from a previous daemon after a switch — required for correctness with thread ids that are only unique per daemon.
31. **PeekCard** hover help exists on every Settings row with a description/meta (300 ms delay, Escape closes, flips sides).
32. **Achievements tabs use class `active`** rather than `ws-tab-active`, so they don't get the animated underline the Dashboard/History tabs have — likely an inconsistency rather than intent.

---

## 12. Cleanup while porting

Things the rewrite should **not** carry over. Counts are from `grep` over `desktop/src/styles` and are approximate (they include token definitions themselves, so read them as order-of-magnitude); examples are exact.

### (a) Hard-coded visual values outside tokens

**Literal counts per stylesheet group**

| Group | hex literals (distinct) | `rgb()/rgba()` | `font-size: Npx` | notes |
|---|---|---|---|---|
| theme/ (42 files) | ~422 (190) | 51 | 174 | the worst offender; ~45 `font-family` declarations |
| layout/ (24) | ~51 (30) | 34 | 121 | 10 literal `box-shadow` recipes, 3 literal transitions |
| charcoal/ (8) | ~16 (11) | 5 | 39 | |
| neutral/ (2) | 3 (3) | 0 | 12 | |
| final/ (6) | ~23 (8) | 3 | 30 | 2 literal transitions, 2 literal shadows |
| polish/ (13) | ~101 (67) | 51 | 47 | mostly the token tables + the light restatement; 11 literal radii |
| motion/ (6) | 8 (7) | 0 | 0 | PR-state hues |

The stylesheet's own comment admits "405 distinct hex literals against 78 custom properties, 18 border-radius values, and 16 one-off box-shadow recipes" (`styles/polish/01-foundation.css:5-7`) and "the 1,500 hex literals in the four passes below" (`styles/polish/08-light.css:14-15`).

**Colors** — examples:
- `styles/theme/09-dashboard.css:57` `border-color: #6f8fbd;` · `:130-137` `#36513f`, `#8fd2a6`, `#345445`, `#9adfbd` (triage badge tints, each a one-off).
- `styles/theme/16-light-base.css:5-68` — a file named "light-base" that opens with ~60 lines of **dark**-theme literals (`#191919`, `#1e1e1e`, `#202020`, `#2a2a2a`, `#e4e4e4`, `#8a8a8a`, `#2e2e2e`).
- `styles/theme/17-light-surfaces.css:2-9` `#1f2328`, `#f1f5f9`, `#cf222e` (GitHub Primer / Tailwind swatches).
- `styles/layout/07-chat.css:80,83` `#6f8fbd`, `#d97706`.
- `styles/theme/40-achievements.css:170-182` tier colours `#c87f4a`, `#d4a94f`, `#7fd4e8`, `#c89ae8` — should be five named tier tokens.
- `styles/motion/03-pr-state.css:39-72` PR-state hues `#b99a55`, `#7ba7d4`, `#8f9bb3`, `#e08585`, `#72c293`, `#a98cd8` — a real semantic palette living as literals in the motion layer.
- `styles/theme/01-tokens.css:7-35,81-86` defines the whole surface/text palette as literals that `polish/01-foundation.css:143-217` then silently repoints — two definitions of every token, the first dead.
- Fallback literals that disagree with the token: `var(--lc-accent, #c39b50)` (`styles/polish/13-archductors.css:167`, `styles/final/04-modular-workbench.css:634`) vs the real accent `#cdb88f`.
- **Colors in TypeScript**: workspace status colours as inline styles — `src/lib/workspaceStatus.ts:40-47` (`#d97706`, `#3fb27f`, `#5b8def`, `#c39b50`, `#6a6a6a`, `#4a4a4a`), applied via `style=` at `src/pages/Dashboard.tsx:149` and `src/pages/History.tsx:89`; they ignore theme and accent. The pairing window hardcodes a light palette (`electron/pairing.ts:148-159`: `#f3f3f5`, `#1c1c1e`, `#8a5a00`) regardless of app theme.
- **The same accent table exists three times**: `src/store/appearance.ts:43-49` (`ACCENT_PRESETS`), `src/store/prefs.ts:49-55` (`ACCENT_HEX`), `styles/theme/15-accent-density.css:14-37` — plus the light variants in `styles/polish/08-light.css:471-494`. The code comment asks humans to "keep in sync" (`appearance.ts:39-41`). Likewise `DEFAULT_APPEARANCE.colors` (`appearance.ts:90-107`) duplicates the stylesheet ladder "so they must not drift".
- Stale comment proving drift: light accents described as `#2a66c4, #16754a, #8a5d0a, #c0392f` (`styles/polish/08-light.css:257-261`) — the retired blue/green/amber/rose set.

**Type sizes** — there are tokens for 13/12/11 (`--ui-text`, `--ui-text-sm`, `--ui-text-xs`) yet `font-size` is written as a pixel literal ~420 times: 12px ×134, 11px ×115, 13px ×82, 10px ×26, 14px ×21, 12.5px ×10, 15px ×6, 11.5px ×6, plus 9, 10.5, 13.5, 16, 18, 22px. E.g. `styles/theme/42-attention.css:6,12,23,39,102`; `styles/polish/12-dense.css:16-107` restates sizes as literals again. Consequence: the user's "UI font size" setting only moves rules that read `--ui-text`. Fix: a 5–6 step type scale derived from the base size.

**Radii** — the `--r-*` scale is used ~298 times, but literals remain: `styles/polish/13-archductors.css:92` (7px), `:209` (10px), `:263,296` (8px), `:270` (6px), `:136,171` (999px instead of `--r-pill`), and 4 in layout/. 7px and 10px are not on the scale at all.

**Shadows** — 18 literal `box-shadow: … rgba(…)` recipes (layout 10, theme 6, final 2) beside the `--sh-1…4` scale.

**Durations/easings** — literals that the reduced-motion rule only catches by brute force: `styles/layout/02-chrome.css:110` (`0.12s ease`), `styles/layout/07-chat.css:204` (`120ms ease`, and it animates **width**, against the motion layer's own rule), `styles/layout/12-dialogs.css:130` (`0.12s`), `styles/final/06-workspace-panes.css:92` (`80ms ease`), `styles/final/04-modular-workbench.css:612` (`90ms ease`). Two separate reduced-motion overrides with different values (1ms in `motion/99-reduced.css:15-17`, 0.01ms in `final/04-modular-workbench.css:649-650`).
- **Timings in code that mirror CSS by comment only**: toast exit `TOAST_EXIT_MS = 160` "kept in step with" `--mo-fast` 140ms (`src/store/toasts.ts:24-27`); dot-grid `periodMs: 1800` must equal `--mo-loop` (`src/lib/dotGrid.ts:36` vs `styles/motion/02-loader.css:30`).
- **Behavioural timing constants scattered as magic numbers**: 5000 (`src/pages/Dashboard.tsx:56`, unnamed), 30 000 / 20 000 (`src/pages/Attention.tsx:83,93`), 2000 (`src/store/attention.ts:26`), 60 000 (`src/store/achievements.ts:13`), 6000 / 8000 (`src/store/toasts.ts:38,48`), 300 (`src/components/PeekCard.tsx:65`), 1000 / 60 000 (`src/store/actions.ts:417-418`), 900 (`electron/tailscale.ts:15`), 10 000 / 6 h (`electron/main.ts:907-908`), volume 0.6 (`src/lib/turnSoundPlayer.ts:12`). Fix: one `timing` module.

**Fonts** — font stacks are declared in three places with different quoting: CSS (`styles/theme/01-tokens.css:37-38`), `DEFAULT_APPEARANCE` (`src/store/appearance.ts:80,108`), and three differently named aliases for the same mono stack (`--code-font`, `--font-mono`, `--lc-mono`, `01-tokens.css:46-48`) with yet another fallback at use sites (`var(--font-mono, ui-monospace, monospace)`, `styles/layout/07-chat.css:475`). `--code-size` is 12.5px in CSS but always overridden inline to 13 (`appearance.ts:338`). No font is bundled.

**Structural** — the "four override passes" themselves: the same selector is restyled in up to five files and the result depends on import order (`styles/base.css:6-26`); density is implemented three different ways (a class with rules, *no class* for cozy, and a `body.`-qualified class to win specificity: `theme/15-accent-density.css:40-82`, `polish/12-dense.css:5-8`, `polish/09-comfort.css:7`). Port the resolved values into one token struct (color, type scale, spacing/density, radius, shadow, motion) and one style per component.

### (b) Ad-hoc blobs, stringly-typed data, scattered config

**Every renderer localStorage key**

| Key | Shape | What is odd | Where |
|---|---|---|---|
| `archductor.prefs.v1` | JSON object `{defaultProvider, defaultModel, sidebarCollapsed, keybindings, pinnedWorkspaces[], presetByWorkspace{}, turnSound, turnSoundSuppressWhenViewing}` | A grab-bag: model default, sounds, layout, shortcuts, pins. `keybindings` is a **string mini-language** inside JSON (`"palette=mod+k; focus=mod+l"`). `presetByWorkspace` keys are `"<realm>:<workspace>"` string concatenations, with a magic `__unassigned__:` prefix filtered on read and write and a legacy un-prefixed form migrated on load. The in-memory type also has `theme`/`accent`/`density` that are never written. Validation is "spread defaults over whatever parsed". "v1" has never been bumped despite shape changes. | `src/store/prefs.ts:9-36,96-168` |
| `archductor.update.dismissed.v1` | bare version string | Single scalar in its own key | `src/store/update.ts:17,66-80` |
| `archductor.workspacePanes.v2` | JSON `{[realm]: {panes:[{workspace}], focused, direction, threads{}}}` | Realm keys are strings `"local"`, `"client:<id>"`, `"env:<addr>"` (`src/store/clients.ts:62-65`) | `src/lib/panePersistence.ts:21-31,136` |
| `archductor.workspaceTabs.v1` | legacy JSON, read once for migration | Dead format still parsed | `src/lib/panePersistence.ts:23,98` |
| `archductor.terminalDock.expanded` | `"1"` / `"0"` | Boolean as a string, unversioned | `src/pages/TerminalDock.tsx:21,244-249` |
| `sidebar.width` | number as string | **No `archductor.` prefix, no version** | `src/components/Sidebar.tsx:619`, `src/lib/persistedWidth.ts:10-20` |

**Other settings locations**
- Daemon TOML (global / repository / local layers): `[customization.view]`, `[customization.view.colors]`, `[customization.workspace_defaults]`, `[prompts]`, `[scripts]`, `[git]`.
- Main-process state files `clients.json` (saved daemons + tokens) and `remote.json` (active selection mirror for the CLI) (`electron/archcar.ts:348,390-409,506`).
- Environment: `ARCHDUCTOR_ARCHCAR_REMOTE`, `ARCHDUCTOR_ARCHCAR_TOKEN`, `APPIMAGE`.
- Host: service manager unit, each agent CLI's MCP config, `~/.claude`, `~/.codex`, `~/.cursor`.

**Stringly-typed / odd formats (with the fix)**
1. **TOML edited by regex and line splicing in the client** (`src/pages/settings/toml.ts`; a second partial parser for inline tables in `src/store/appearance.ts:153-222`). It cannot read arrays, inline tables, multi-line strings; the key is interpolated into a `RegExp` unescaped (`toml.ts:57,93`); an inline `colors = {}` table has to disable the UI. *Fix:* the daemon exposes typed `get/set` per key (or the client uses a real format-preserving TOML library, e.g. `toml_edit` in Rust).
2. **`accent_color` is a union in a string** — preset name *or* hex (`appearance.ts:56-60`), with precedence against `colors.accent` decided by scanning the source text (`:218-222,258-264`). *Fix:* `enum Accent { Preset(AccentName), Custom(Rgb) }`.
3. **Booleans as tri-state strings** `"" | "true" | "false"` (`src/pages/settings/SettingsControls.tsx:148-155`), enums as free strings (`run_mode`, `default_visible_tab`, theme, density) → `Option<bool>` / enums.
4. **Keybindings mini-language** with aliases, action ids, `;`/newline/`,` separators (`src/lib/shortcuts.ts:200-244`, `src/pages/settings/shortcuts.ts:10-16`); the settings row shows the internal alias as its description. *Fix:* `Map<ActionId, Vec<Chord>>` with typed chords.
5. **Watch digests parsed from prose** with a regex (`src/lib/archductorWatch.ts:34-78`) and tone inferred from English prefixes ("is waiting for input", "looks stalled", `:36-42`). *Fix:* the daemon sends a structured digest event/attachment.
6. **Control flow on error-message text**: `feedback().includes("mid-turn")` (`src/pages/settings/DaemonUpdateCard.tsx:58`); `/unknown variant|unknown request|unsupported/i` (`src/store/archductors.ts:25-27`); `err.message.startsWith("switched daemons")` (`src/store/actions.ts:431`); `/signature|not signed|codesign/i` (`electron/updater.ts:44-46`). *Fix:* typed error codes / capability negotiation.
7. **Events and responses cast ad hoc**: `event as { thread_id: number }`, `as never` in IPC (`src/store/reducer.ts:286-290`, `src/lib/eventNotifications.ts:45-60`, `electron/main.ts:414-422`). *Fix:* one tagged enum for events and responses.
8. **Timestamps typed `string` but carrying epoch seconds**, sniffed by magnitude (`src/lib/relativeTime.ts:10-22`); `resets_at` is a number of seconds (`src/pages/settings/ProviderUsageCard.tsx:14-16`). *Fix:* one timestamp type.
9. **Model catalogue hardcoded in the client** including a `[1m]` suffix convention parsed by string ops, with an explicit label table that disagrees with the generic rule (`src/lib/models.ts:7-33,66-90`); provider keys as free strings, with hardcoded `"codex"`/`"claude"` defaults (`src/components/dialogs/BackgroundTaskForm.tsx:19,81-82`, `src/store/prefs.ts:97`). *Fix:* the daemon's registry is the only source.
10. **Tier names in three places**: `TIER_CLASS` map, an inline array literal, and the core crate (`src/pages/Achievements.tsx:13-19,81`).
11. **Version comparison duplicated verbatim** in `src/lib/update.ts:9-27` and `electron/updater.ts:48-66`.
12. **Extra agents typed as a comma-separated string** (`BackgroundTaskForm.tsx:42-46`).
13. **Notification `id`** is built with care and then thrown away by main (`electron/main.ts:828-833`).
14. **Listen address** parsed by the same regex in two files with two copies of the loopback set (`src/pages/settings/pairingReadiness.ts:8,39` and `electron/pairing.ts:22-29`).

**Proposed single model** — one versioned, typed, per-machine settings document owned by the native app (e.g. `settings.json`/TOML with `schema_version` and explicit migrations), replacing all six localStorage keys:

```
ClientSettings { schema_version,
  chat:      { default_provider, default_model },
  sounds:    { turn_finished: bool, quiet_when_viewing: bool },
  keymap:    Map<ActionId, Vec<Chord>>,
  window:    { sidebar_width, sidebar_collapsed, terminal_dock_expanded },
  updates:   { dismissed_version: Option<Version> },
  per_daemon: Map<DaemonId, { pinned_workspaces, layout_preset_by_workspace, panes }> }
```

with `DaemonId = Local | Client(id) | Env(addr)` as an enum (not a string prefix), and appearance decided explicitly as *either* per-machine or daemon-shared (today it is daemon-shared with a half-removed per-machine copy). Daemon-side behaviour settings stay in the daemon, but behind typed RPCs.

### (c) Inconsistent UI copy

**Capitalisation** (target: sentence case; Title Case only for proper nouns):
- Title Case section headings: "Runs And Checks", "Workspace Defaults", "Git Behavior", "Prompt Packs", "Host Access", "This Device", "Skills and MCP" (mixed), "Repo Overrides" (`src/pages/Settings.tsx:486,562,623,438,342,339,364,244`) — beside sentence-case ones "Plan quota" (`:384`), "Agents & environment" (`SettingsControls.tsx:27`).
- The same page is "Repository behavior" in the nav (`SettingsControls.tsx:36`) and "Repository Behavior" as its heading (`Settings.tsx:391`).
- Context menus mix cases: "Open in Split Right", "Open in Split Down" vs "Pin to top", "Open in editor", "More actions…" (`src/components/Sidebar.tsx:177-178,202,273,259`).
- Row title built from a lowercase variable: "repository overrides" / "local overrides" (`Settings.tsx:654`).
- Ellipsis: `"Saving..."`, `"Checking..."`, `"Loading appearance..."` (three ASCII dots; `Settings.tsx:135,373,706`, `AppearanceSettings.tsx:130,255,260`, `SetupReadiness.tsx:92`) vs `"Refreshing…"`, `"Scanning…"`, `"Connecting…"`, `"Creating…"` (U+2026) elsewhere.
- Placeholders: lowercase "name (optional)", "access token" (`RemoteDaemonCard.tsx:147,160`) vs "Name (optional)", "Access token" for the same fields in the dialog (`AddClientForm.tsx:105,118`).

**One thing, many names**
- The daemon/server: nav group **"Archcars"** → section **"Clients"** → card title **"Clients"** → rows "This machine / **local daemon**" → hints "that **daemon**", "the **server's** token", "listening **archcar**", "**Daemon** · <label>", "**Remote access**", "**Background service**", and block title "**This Device**" (`SettingsControls.tsx:21-22`, `Settings.tsx:338-347`, `RemoteDaemonCard.tsx:68,86-87,40`, `AddClientForm.tsx:36`, `DaemonUpdateCard.tsx:62`, `BackgroundServiceCard.tsx:106`). "Client" is also used in the opposite sense ("Hosted web, Perceo mobile, CLI, and MCP **clients** can all connect", `Settings.tsx:347`; "existing remote **clients** must update", `BackgroundServiceCard.tsx:84`). Pick one noun for the thing you connect *to* (e.g. "machine" or "server") and one for the app.
- Repository vs project: "Add repository" / "No repositories yet" (`Dashboard.tsx:263,272`) vs "Add project…" and `Remove project "<repo>"?` (`CommandPalette.tsx` action label, `Sidebar.tsx:284`), internal `ProjectTab`, dialog kind `add-project`.
- The token: "access token" (`RemoteDaemonCard.tsx:160`), "Remote access token" (`BackgroundServiceCard.tsx:154`), "the server's token" (`AddClientForm.tsx:36`), "current token" (`Settings.tsx:348`).
- Refresh verbs for the same action: "Refresh" (Attention, Usage, Skills), "Rescan" (Achievements, tailnet), "Recheck tools" (`SetupReadiness.tsx:92`), "Recheck" (setup modal), "Check again" (`PairPhoneCard.tsx:73`), "Try again" (`ProviderUsageCard.tsx:152`), "Run recovery check" (`Settings.tsx:373`).
- Disconnect/remove verbs: "Forget" (client), "Remove service", "Remove" (MCP), "Delete…" (Archductor), "Remove project".
- Agent vs provider vs model: "Agent" (pickers), "provider" ("Could not read provider usage", "Asking each provider…", "Reading providers…"), "Claude Code" (`models.ts:46`) vs "Claude" (`ArchductorForms.tsx:24`, `BackgroundTaskForm.tsx:82`) for the same provider.
- Achievements tab is labelled "Badges" but the page, the store and the footer note say "achievements" (`Achievements.tsx:133,209`).
- Watch feature: "Targets" (button), "Watching" (strip), "Edit targets…" (menu), "Choose what it watches" (tooltip), "monitored chat" (sidebar tooltip, `Sidebar.tsx:516`), "No longer monitoring anything." (`WatchCard.tsx:54`), "watch updates" (pause).
- Status vocabularies that don't line up: Dashboard columns "Needs you / Ready / Running / Review / Archived"; card colour labels "Blocked / Running / In review / Has changes / Idle / Archived" (`workspaceStatus.ts:49-56`); History "Running / Review / Ready / Archived"; chips "needs input / working / idle / not open" (`ArchductorChips.tsx:23-26`); Attention "Needs you now".

**Developer jargon shown to users** (exact strings)
- "ARCHDUCTOR_ARCHCAR_REMOTE pins this machine to …; unset it to manage saved clients here." (`RemoteDaemonCard.tsx:73-74`)
- "On the other machine set ARCHDUCTOR_ARCHCAR_REMOTE=<host>:<port> and ARCHDUCTOR_ARCHCAR_TOKEN=<token>. MCP clients run `archductor mcp serve`." (`BackgroundServiceCard.tsx:168-169`)
- "Not on the daemon's PATH (<path_source>): …" (`BackgroundServiceCard.tsx:141`)
- "Port or host:port. A bare port listens on loopback only." (`:113`); the listen field has no visible label at all.
- "Not installed — archductor starts the daemon on demand." / "This platform has no supported per-user service manager." (`:38-39`); the raw manager id is printed (`launchd: running`, `:40`).
- "Recovered N lifecycle job(s) and reconciled M stale script process(es)." / "No pending workspace lifecycle jobs or stale script processes needed recovery." (`Settings.tsx:185-186`)
- "This daemon predates remote updates…" (`DaemonUpdateCard.tsx:67-68`)
- Keyboard rows show internal ids as descriptions — "palette", "quick-open", "prev" — and a placeholder `mod+k` (`Settings.tsx:319,324`).
- Raw protocol text surfaced: `unexpected response: <type>` (`achievements.ts:47`, `attention.ts:59`, `archductors.ts:47`), "the daemon did not report its version" (`actions.ts:387`), "GitHub returned 403" (`updater.ts:88`), "missing notification title".
- Raw model ids inside labels ("Claude Opus 4.8 1M"), raw daemon `status` strings on cards (`Dashboard.tsx:153`), provider keys printed as-is in the sync dialog (`SyncSkillsDialog.tsx:132`) and MCP card (`McpRegistrationCard.tsx:66`).
- "Archcars" itself (the daemon binary's name) as a user-facing nav group.
- CLI commands as the only instruction: "`archductor service install --listen 0.0.0.0:7420`", "`archductor service token --rotate` revokes it" (`RemoteDaemonCard.tsx:169-171`, `PairPhoneCard.tsx:95`).
- Notification fallback titles "Thread 42" (`eventNotifications.ts:135`).
- Inconsistent punctuation/voice: em-dash vs period in status lines; glyph "⚠" typed inline (`BackgroundServiceCard.tsx:130`); "✓" appended as text (`Settings.tsx:454`); "Install ↗".

### (d) Duplication, god-files, dead code

**Copy-pasted patterns**
- The "busy + feedback + run(label, action)" card scaffold is written out four times: `BackgroundServiceCard.tsx:47-59`, `DaemonUpdateCard.tsx:26-38`, `McpRegistrationCard.tsx:31-51`, and inline in `RemoteDaemonCard.tsx:21-42`; `archductorMenu.ts:8-10` and `clients.ts:144-162` have two more variants. One `AsyncAction` component/state machine.
- `createResource(async () => { try { send… ; return x.type === "…" ? … : fallback } catch { return fallback } })` appears ~12 times (every settings card, `Dashboard.tsx:48-55`, `SyncSkillsDialog.tsx:29-36,48-58`), each **swallowing the error** into an empty value.
- The store skeleton "signals + `inFlight` + `rerun` + daemon-epoch guard + `daemonChanged()` + `reset()`" is re-implemented three times with small differences: `achievements.ts`, `archductors.ts`, `attention.ts`. One generic `DaemonResource<T>`.
- The switch bookkeeping block (`restoreAlreadyOwed` / `switchAlreadyPending` / `deferTabRestore` / cancel-or-undeclare) is pasted three times in `clients.ts:217-268`.
- Two "add client" forms with different validation (`RemoteDaemonCard.tsx:21-42,144-167` vs `AddClientForm.tsx`); two workspace state classifiers (`Dashboard.tsx:26-35` `bucketOf`, `History.tsx:15-20` `stateOf`) plus a third (`workspaceStatus.ts:31-38`); two pairing validators (`pairingReadiness.ts`, `electron/pairing.ts:31-55`); two `compareVersions`; two TOML tokenisers; the diff-stat `+N −M` markup pasted in `Dashboard.tsx:154-157` and `History.tsx:100-103`; page headers hand-built per page with borrowed class names (`dashboard-header`/`dashboard-title` on History, Attention, Achievements, and `ws-topbar` on the Archductor page).
- Tab strips re-implemented per page with borrowed workspace-tab classes (`ws-tab-shell`), once incorrectly (`Achievements.tsx:130`); segmented controls implemented three times (`settings-segmented`, `arch-seg`, `OnOffSegmented`).
- Repository-behaviour rows: 17 near-identical `SettingsRow` blocks (`Settings.tsx:463-651`) that should be a table of `{section, key, kind, label}`.
- Appearance rows compressed into 150–300-character JSX lines (`AppearanceSettings.tsx:170-257`).

**God-files** (in or adjacent to scope): `src/store/actions.ts` 1,369 lines; `src/components/Sidebar.tsx` 793 (sidebar, context menus, transfer logic, Archductor rows, filter); `src/pages/Settings.tsx` 728 (shell + General + Repository + Advanced + update/recovery logic in one component); `src/store/reducer.ts` 532 (event reducer + notification policy + attention invalidation); `src/store/appearance.ts` 449 (TOML parsing + DOM application + store + save). CSS: `layout/07-chat.css` 635, `final/04-modular-workbench.css` 653, `polish/08-light.css` 494.

**Dead or vestigial code**
- `prefsStore.setTheme/setAccent/setDensity` and `Prefs.theme/accent/density`, `ACCENT_HEX`, `ACCENT_NAMES`, `isAccent` — state that is never persisted and only read by a pre-load fallback (`prefs.ts:38-61,206-219`; `App.tsx:121-132`); the `toggle-theme` shortcut handler that mutates it (`App.tsx:267-268`).
- `Settings.tsx`: header comment describing Effective/Source panes that do not exist (`:32-37`); empty import specifiers `import Icon, {  }` and `import {  setShortcutBinding…` (`:10,22`; same in `RemoteDaemonCard.tsx:2-3`, `SkillsCard.tsx:1-3`, `BackgroundServiceCard.tsx:2`); `selectedProject` memo that just re-wraps a signal (`Dashboard.tsx:200`).
- A literal `\n` inside single-line comments where a newline was lost (`SettingsControls.tsx:7`, `settings/shortcuts.ts:4`).
- `BackgroundTaskForm.tsx:9-11` carries the header comment of a different file ("Global modal host…").
- `backgroundTaskProgress`, `BACKGROUND_TASK_STAGES` (`backgroundTasks.ts:10-16,46-50`), `isWatchMessage` (`archductorWatch.ts:44`), `agentModelOptions`/`agentModelValue` (`models.ts:100-114`), `SHORTCUT_HELP` vs `shortcutHelp` — unused or near-unused by the surfaces read here; verify before porting.
- `.lc-custom-colors` is toggled on unconditionally (`appearance.ts:301`), so every `.lc-custom-colors …` selector in `theme/37-custom-colors.css` is just an always-on rule; that file also styles classes that appear in no component read here (`settings-toolbar`, `settings-rail`, `metric-card`, `project-template-card`, `card-branch`).
- `theme/16-light-base.css` dark-literal block (`:2-68`) and the superseded token literals in `theme/01-tokens.css`.
- Search keywords pointing at features that are absent (`SettingsControls.tsx:16,37`).
- Stale comments: "archcar emits no background-task event yet" (`Dashboard.tsx:45-46`) while `background_task_updated` is handled (`eventNotifications.ts:59`); "36 dots" for a 4×14 = 56-dot grid (`DotGridLoader.tsx:9`, `motion/01-tokens.css:151`); "all four accent choices" for five (`01-foundation.css:375`); "GTK" port references throughout.
- No `TODO`/`FIXME`/`HACK` markers exist in the files read — the debt is recorded as prose comments instead.

### (e) Accessibility gaps

- **Settings nav**: plain buttons with an `active` class — no `role="tablist"/"tab"`, no `aria-current`/`aria-selected`, no arrow-key navigation (`SettingsControls.tsx:46-56`, `Settings.tsx:224-261`). Same for the Dashboard project tabs (`Dashboard.tsx:125-135`), History filters (`History.tsx:57-67`), Achievements tabs (`Achievements.tsx:128-141`), and every segmented control except the Archductor agent picker — `settings-segmented` and `OnOffSegmented` have no `role="radiogroup"`/`aria-pressed`, so the selected option is conveyed by colour only (`SettingsControls.tsx:159-170`, `AppearanceSettings.tsx:171-186`, `Settings.tsx:427-434`).
- **Unlabelled inputs**: settings search (placeholder only, and its icon is a *file* glyph, `Settings.tsx:216-223`); every repository-behaviour input and select — the visible row title is a `<div>`, not a `<label for>` (`SettingsControls.tsx:84,133-146`); all font/size/scrollback inputs (`AppearanceSettings.tsx:224,236,246`); the three add-client inputs and the listen input (placeholder/`title` only, `RemoteDaemonCard.tsx:145-163`, `BackgroundServiceCard.tsx:110-115`); the keyboard shortcut inputs (`Settings.tsx:321-327`). Only the 32 colour inputs carry `aria-label`s.
- **Colour-only meaning**: accent swatches rely on `title`/`aria-label` but show selection only by a ring; status dots and card left borders (`Dashboard.tsx:149`, `History.tsx:87-91` — the dot's meaning is in a `title`, and the dot is removed for the selected row); meter severity classes (`ProviderUsageCard.tsx:66-69`); tier colours; target-chip dots (`ArchductorChips.tsx:82`, no text when `withState` is off).
- **No live regions**: status/feedback text that changes after an action is plain `<div>` (`settings-status`) with no `role="status"`/`aria-live` — save results, "Connecting…", update progress, recovery result, Attention's "Could not refresh" banner (`Attention.tsx:137-139`), Achievements errors. Only the Appearance load error has `role="alert"`.
- **Hover-only help**: PeekCard opens on row hover; the keyboard path is a `<span tabindex=0>` with no role (`SettingsControls.tsx:86-97`), adding a tab stop to nearly every settings row; the card is `role="tooltip"` but contains structured content. Many facts live only in `title` attributes (kind labels on Attention rows `Attention.tsx:176`, chip kinds, sidebar counts), unreachable by keyboard and touch.
- **Disabled without explanation**: Attention rows that cannot be opened are simply `disabled` (`Attention.tsx:177`); implied chat rows use `aria-disabled` but remain focusable and silently ignore activation (`ArchductorTargetPicker.tsx:130,139-147`).
- **Checkbox semantics**: picker rows are `role="checkbox"` buttons inside a `role="list"` whose children are not `listitem`s (`ArchductorTargetPicker.tsx:87,108-112`); the visual box is `aria-hidden` (fine) but group headers are plain `<div>`s, not headings/groups.
- **Context-menu-only actions**: Restore/Archive/Delete/Rename on Dashboard cards and History rows are reachable only by right-click — the `ContextMenu`/Shift+F10 key handler exists on Archductor sidebar rows (`Sidebar.tsx:500-504`) but **not** on Dashboard cards or History rows (`Dashboard.tsx:145`, `History.tsx:80`).
- **Nested interactive / structure**: a `<button>` wrapping a card `<div>` with headings-as-divs (`Dashboard.tsx:141-175`); pages have no heading elements except Settings (`<h1>/<h2>`) and Achievements (`<h3>` with no h1/h2); kanban columns have no region/label; column counts are bare numbers.
- **Focus management**: switching settings section, opening the picker inside the create dialog, or swapping repository scope moves no focus; "Show pairing code" opens a second window with no announcement; sticky update toast has no focus/landmark handling. The Achievements "What counts" toggle has no `aria-expanded` (`Achievements.tsx:70-72`).
- **Reduced motion** is handled globally (good) but the turn chime and OS banners have no per-user off switch beyond the two sound toggles, and there is no high-contrast or forced-colors handling anywhere in the stylesheets.
- **Destructive action without confirmation**: "Remove service", token "Rotate", MCP "Remove", background-task "Cancel", and "Update anyway (stops running agents)" all fire on a single click (`BackgroundServiceCard.tsx:120,163`, `McpRegistrationCard.tsx:75`, `Dashboard.tsx:113`, `DaemonUpdateCard.tsx:87`), while "Forget" a client and deleting an Archductor do confirm.
