> Appendix to [`../PARITY.md`](../PARITY.md). Detailed reading notes from the Electron source at commit `cc21181`, produced by reading every listed file. Nothing here was verified by running the app. Line numbers drift; re-check against the file before relying on one.

# 03 — Chat surface parity inventory (timeline, rows, composer, interactions, chat tabs)

Source: Electron + SolidJS app in `desktop/`. All paths below are relative to `desktop/src/` unless they start with `electron/`.
Every non-test file in the brief was read in full. Supporting files read to close gaps: `store/reducer.ts`, `store/index.ts`, `store/nav.ts` (thread selection part), `lib/shortcuts.ts`, `lib/configuredShortcut.ts`, `lib/workspaceFiles.ts`, `lib/fuzzy.ts`, `lib/externalLinks.ts`, `pages/paneContext.ts`, `pages/openFileBridge.ts`, `components/CompactSelect.tsx`, `App.tsx` (shortcut dispatch), `electron/externalNavigation.ts`.

Not verified here: anything that needs the running app (no app/pnpm/Electron run, per the brief). CSS is "four override passes" (layout → theme → charcoal → polish → final); where I quote a number I name the file it came from, and the *last* pass listed is the one I believe wins, but I did not compute the built cascade.

Peripheral files in the brief that turned out **not** to be chat-surface features:
- `components/PermissionCard.tsx` — macOS Full Disk Access card (used by `SetupModal`, `AddProjectForm`), not agent tool permissions. Polls every 2000 ms, restarts daemon on window focus after "Allow access ↗". Belongs to the setup inventory.
- `lib/sessionKill.ts` — message text for `kill_session` results; only consumer is `pages/TerminalDock.tsx`.
- `lib/serialRefresh.ts` — one-in-flight/one-owed refresh; only consumer is `store/gitRevision.ts`.
- `lib/filePreview.ts` — markdown preview detection (`md`, `markdown`, `mdx`) for `pages/chat/FileViews.tsx` (file/commit viewers in the center stack; not inventoried here).

---

## 0. Surface layout (shell)

`pages/ChatSurface.tsx` is the center panel: a tab bar, then a content stack, top to bottom (`ChatSurface.tsx:230-325`):

1. Tab bar: optional single File tab, chat tabs (scrolling strip), then pinned "Restore closed chat" (history icon) and "New chat" (+) buttons outside the scroller (`ChatSurface.tsx:232-280`; `styles/layout/07-chat.css:30-52`).
2. One of: `CommitView`, `FileView`, or chat = `Timeline` + optional pinned `InteractionBanner` + `Composer` (`ChatSurface.tsx:281-323`). Fallback text while no active thread: "Starting chat…" (`:281`); in the tab strip with zero threads and no file: "Starting chat in {Title Case Workspace}…" (`:258-260`, `lib/text.ts:4-10`).
3. Vertical sizing: timeline absorbs slack (`flex: 1 1 0`), a pinned interaction banner is capped at `max-height: 45%` and scrolls, composer never shrinks, queued-input list is capped at `26vh` and scrolls (`styles/layout/07-chat.css:10-29,101-107`).

Split view: each pane mounts its own `ChatSurface`; window-wide shortcuts only act on the focused pane (`pages/paneContext.ts:10-52`, `ChatSurface.tsx:207-221`).

The same `Timeline` + `Composer` are reused by the Archductor page with a custom empty-state `intro` and placeholder `Message {name}…` (`pages/Archductor.tsx:162-182`; `Timeline.tsx:100-105`, `Composer.tsx:77-78`).

---

## 1. Chat tabs

### What exists
- Only agent chats show; threads with `provider === "shell"` are filtered out (`ChatSurface.tsx:47-51`).
- Order is thread `id` ascending (creation order), decided by the daemon; client does not re-sort (`store/threads.ts:55-65`). Closed threads (`status === "closed"`) are filtered client-side (`store/threads.ts:76-79`, `:33-39`).

### Label
- `chatTabLabel(title, index)`: trimmed title, or `Chat {index+1}` when the title is empty or (case-insensitive) "new chat" (`lib/chatTabLabel.ts:6-10`).
- Titles are set server-side (agent metadata / naming floor). **There is no user rename UI for a chat tab.** A `chat_thread_renamed` event re-lists the workspace's threads (`store/reducer.ts:491-497`).
- Tooltip: `{label} · {provider} · {status || "ready"}` (`pages/chat/ChatTabs.tsx:41`).

### Tab adornments (`pages/chat/ChatTabs.tsx:21-65`)
- Dot (8px circle) only on **inactive** tabs:
  - amber "needs input" dot (`#d97706`) when the thread has a pending provider interaction;
  - neutral "finished" dot when `completedTurnAttention` is set, the thread is not `running`/`generating`, and no interaction is pending.
- Queue count badge when `queue.length > 0` (`:52-54`).
- Close button (x) per tab, `title="Close chat"`, click does not select the tab (`stopPropagation`).
- Tab is `role="button"`, `tabIndex=0`; Enter/Space selects (`:33-40`).
- No spinner on a generating tab (CSS class `ws-chat-tab-spinner` exists in `styles/layout/07-chat.css:79-81` but nothing renders it).
- Width: `min-width: 96px; max-width: 230px`, tabs shrink before the strip scrolls horizontally; scrollbar hidden (`styles/layout/07-chat.css:39-71`). Later passes restyle tabs in `styles/final/01-chat-tabs.css` (not fully traced).

### Create
- "+" button (`title="New chat"`, shows configured shortcut via `data-shortcut`) or shortcut `new-chat` (default `mod+t`) → `window` event `archductor:new-chat` → only the focused pane reacts (`ChatSurface.tsx:156-178,208-210,272-279`; `lib/shortcuts.ts:107`; `App.tsx:374-375`).
- RPC: `create_chat_thread { workspace, provider, title: "New chat" }` → `chat_thread_created { thread }`. The tab is appended from the reply (no re-list) and selected (`ChatSurface.tsx:160-174`, `store/threads.ts:51-67`). Errors are swallowed silently (`:175-177`).
- Provider for a new chat: `newProvider` signal, initialised from `prefs.defaultProvider` (default `"codex"`, `store/prefs.ts:97`) and overwritten by whatever provider the last `newChat(provider)` used (`ChatSurface.tsx:57,157-158`).
- Model seed: `prefsStore.seedModelFor(provider)` (the default model if it belongs to that provider) is recorded in `pendingSeed[threadId]` and applied with `set_session_model` once the session is live, exactly once (`ChatSurface.tsx:59-66,168-169`; `Composer.tsx:154-164`). A backend-created thread with `model == null` gets the same seed when first selected (`lib/chatSeed.ts:13-20`, `ChatSurface.tsx:144-152`).
- **A workspace always has ≥1 chat**: on workspace open, if the open list is empty a chat is created automatically; closing the last chat creates a fresh one (`ChatSurface.tsx:119-142,193-198`). The agent session is *not* started on creation/selection — it starts on first send.

### Provider pick
- There is no provider picker on the tab bar. The provider is chosen through the composer's combined "Agent and model" select: picking a model of a *different* provider creates a **new chat** with that provider+model (current chat untouched); same-provider picks change the live session's model (`Composer.tsx:191-199`, `ChatSurface.tsx:318-320`).

### Select / per-workspace last chat
- Selecting a tab: `pane.selectThread(id)`, view → chat, `loadThread(id)` (forced refresh, §2) (`ChatSurface.tsx:144-152`).
- Per-workspace memory: `nav.threadFor(workspace)` = live selection if this is the focused workspace, else `rememberedThread(workspace)`; `rememberThread` persists with the pane layout per daemon "realm" (`store/nav.ts:321-350`, `persistTabs` `store/nav.ts:132-141`).
- On workspace switch: file tab is dropped, view reset to chat, `list_chat_threads` re-pulled; if the remembered thread is null or no longer in the list → first tab is selected (`ChatSurface.tsx:119-142`).

### Close
- x button, or shortcut `close-active-chat` (default `mod+w`). This shortcut is handled **before** the typing-target guard, so it works with focus in the composer (`App.tsx:255-260`).
- Shortcut precedence: if a file view is showing, it closes the file tab instead; else closes the pane's active thread (falls back to the first thread) (`ChatSurface.tsx:211-221`).
- RPC: `close_chat_thread { thread_id }` then `list_chat_threads`. If none left → new chat. If the closed one was active → **the first tab** (`list[0]`) is selected, not a neighbour (`ChatSurface.tsx:188-205`).
- No confirmation, even for a generating chat. Closing only archives (`status='closed'` + `archived_at`); history survives.

### Reopen closed chats menu (`pages/chat/ClosedChatsMenu.tsx`)
- History-icon button `Restore closed chat`, `aria-haspopup="menu"`. Click toggles a portalled, `position: fixed` menu 5px below the trigger, right-aligned (min 8px from window edge) (`:89-99,134-142,166-183`).
- Opening always re-fetches: `list_closed_chat_threads { workspace }` → `chat_threads` (`:110-132`). Not cached in a store.
- States: "Loading…" (also the idle fallback), "No closed chats", error "Could not load closed chats: {message}" + **Retry** button, restore error banner `Could not restore "{title}": {failure}` (`:184-228`).
- Each row: title, then `{provider} · closed {relativeTime(archived_at)}` (`:210-222`). Note `archived_at` is epoch seconds formatted through `relativeTime`.
- Click row → `reopen_chat_thread { thread_id }`; on success menu closes and the parent re-lists and **selects** the restored thread (`:144-164`, `ChatSurface.tsx:182-186`).
- Dismiss: pointerdown outside trigger+menu, or Escape (`:69-87`).
- Race guards: a list reply is dropped if a newer list or a workspace switch happened; a restore reply is dropped only if the workspace switched (`:48-67,111-119,145-157`). Daemon failures arrive as resolved `{type:"error"}` replies, not rejections.

### File tab
- At most **one** open file per chat surface. Tab label is the literal word "File" with the path as tooltip; sits before the chat tabs; x = "Close file" (`ChatTabs.tsx:69-99`, `ChatSurface.tsx:52-56,109-117,235-244`).
- Opened by right-panel Browse/Changes, file chips, markdown file links, plan "Open plan" via `openFileInCenter(workspace, path, scope)` which also reveals the chat panel (`pages/openFileBridge.ts:31-38`). The diff scope it was opened under is remembered for re-selecting the tab.
- Commit view has no tab; it replaces the content and closes back to chat (`ChatSurface.tsx:282-288`).

### Side effects tied to tabs
- "Seen = acknowledged": when a thread is on screen in chat view, window focused, page is `workspace`, its `completedTurnAttention` flag is cleared (`ChatSurface.tsx:79-89`).
- The focused pane reports whether it shows a chat (vs file/commit) to `nav.setChatSurfaceShowsChat`, used by the turn sound's "viewing" gate (`ChatSurface.tsx:68-77`).

---

## 2. Timeline

### Data model
- Per-thread `ChatSlice` (`store/chat.ts:28-49`): `messages`, `pendingMessages` (optimistic), `projection` (rows), `projectionTotal`, `projectionActiveSubagents`, `projectionLeadingUserTurn`, `queue`, `session {session_id,status,runtime_state,ready}|null`, `phase` (`ready|creating|starting|draining|failed{message}`), `completedTurnAttention`, `planMode`, `planPath`, `approvalMode`.
- Rows shown = `projection` if non-empty else `messages` mapped to rows (`user`→`user_chat`, `system`→`status_card`, else `assistant_chat`), then optimistic pending messages appended (`store/chat.ts:69-89`). Negative ids mark pending rows (`status: "pending"`, `stream_state: "streaming"`).
- Optimistic user bubbles are retired when a snapshot shows a *new* user message with identical content (count-based, so duplicates retire one each) (`store/chat.ts:327-355`).

### Fetch (one "pull")
`refreshThreadSnapshot(threadId)` issues four RPCs in parallel (`store/reducer.ts:46-106`):
1. `get_chat_snapshot { thread_id, include_provider_events: false }` → messages, `queued_inputs`, `live_session`, `approval_mode`.
2. `get_chat_projection { thread_id, limit }` → `items`, `total_top_level`, `active_subagent_count`, `leading_user_turn`.
3. `list_provider_interactions { thread_id, pending_only: true }` → seeds the pending interaction (events are not replayed).
4. `get_chat_plan { thread_id }` → `plan_mode`, `plan_path`.
- Only one pull in flight per thread; arrivals meanwhile collapse into exactly one follow-up (`:43-53,96-104`). Failures are swallowed.
- Store writes are keyed/narrow: a fast path patches rows in place when the list is the same prefix plus appends; otherwise full `reconcile` by `id` (`store/chat.ts:270-307`).

### Windowing / "Show earlier messages"
- `limit` = `TIMELINE_WINDOW_SIZE = 2000` newest **top-level** rows per thread (`lib/timeline.ts:114`, `store/reducer.ts:127-131`).
- `withheldOlder = max(0, projectionTotal − top-level count of fetched projection)` (`Timeline.tsx:172-173`). When > 0 a centered pill button renders at the top of the column: `Show earlier messages ({n})` (`Timeline.tsx:716-720`).
- Click → anchor captured, follow-bottom off, `expandThreadProjection`: limit += `TIMELINE_WINDOW_STEP = 2000` and an immediate re-pull (`Timeline.tsx:551-555`, `store/reducer.ts:140-143`, `lib/timeline.ts:117`). The widened limit sticks for the rest of the app session (in-memory map), so later refreshes don't shrink it.
- There is **no auto-load on scroll-to-top**; only the button (and find-in-chat, §6) widens the window.

### Row pipeline (`Timeline.tsx:125-143`)
1. `isDisplayableTimelineItem`: strict allowlist of render classes (§3); **`assistant_chat` rows are shown only when `stream_state === "complete"`** (`lib/timeline.ts:8,89-97`).
2. `nestTimelineItems`: rows with a `parent_id` present in the list nest under that parent; orphans stay top-level (`lib/timeline.ts:175-190`).
3. `withoutPlanSource`: while a plan approval is pending, the newest `assistant_chat` whose trimmed body equals the plan's trimmed `detail` is removed (the PlanCard shows it) (`lib/timeline.ts:27-40`).
- Empty state: `items.length === 0 && no pending plan` → new-chat intro (§7) instead of rows (`lib/timeline.ts:49-51`, `Timeline.tsx:710-715`).

### Virtualization (`Timeline.tsx:60-256`, `lib/virtualRows.ts`)
- Only top-level rows overlapping `[viewportTop − 1200px, viewportBottom + 1200px]` are mounted (`OVERSCAN_PX = 1200`). Two spacer `div`s stand in for rows above/below (`Timeline.tsx:721-747`).
- Height per row: measured (border-box + top/bottom margins, via one `ResizeObserver` over mounted rows) once seen, else estimated (`Timeline.tsx:486-511`):
  - `user_chat`: `40 + 20 × wrappedLines(body, 80 chars)`
  - `assistant_chat`: `24 + 20 × wrappedLines(body, 100)`
  - `reasoning_card`: `12 + 19 × wrappedLines(body, 110)`
  - everything else (collapsed card): `30` (`lib/virtualRows.ts:22-50`)
  - estimates are scaled per render class by `Σmeasured / Σestimated` over rows measured so far (`lib/virtualRows.ts:58-81`).
- A measurement counts as changed only if it differs by ≥ 0.5px (`lib/virtualRows.ts:73`).
- Offsets = prefix sums of heights + column `row-gap` (read once from computed style; CSS gap is 2px, `styles/layout/07-chat.css:262-267`) (`lib/virtualRows.ts:93-101`, `Timeline.tsx:528-532`).
- Range updates are coalesced to one `requestAnimationFrame` (`Timeline.tsx:435-453`).
- Heights are cached per thread in an LRU of **8 threads**; saved scroll anchors for **64 threads**; both in-memory, surviving component unmount (workspace switch) but not app restart (`Timeline.tsx:73-86`, `lib/virtualRows.ts:136-153`).
- Row spacing depends on the previous sibling's kind, so the top spacer carries `data-virtual-prev="inline"` when the row above the window is a chip row (`Timeline.tsx:206-213`, `styles/theme/28-chat-timeline.css:84-95`).
- Entrance animation: new rows "rise in"; rows present at open or scrolled back into the window get `data-row-settled` and do not animate (`Timeline.tsx:215-218,385-387,518-526`; `styles/motion/02-loader.css:145-157`).
- Nested (subagent) rows are not virtualized individually; they are part of the parent card's measured height, with their own 50-row window (§3).

### Sticky-bottom / auto-scroll rules
- `followBottom` starts true. On every scroll event: if `scrollTop` decreased by more than 1px → `followBottom = false` (any upward move unsticks, however small); otherwise `followBottom = (scrollHeight − clientHeight − scrollTop) ≤ 80px` (`Timeline.tsx:455-470`, `lib/chatScroll.ts:1-14`).
- While following, the view is re-pinned to the bottom when: the row list changes (`:413-433`), the column resizes (image load, card expand) (`:476-482`), any mounted row's height changes (`:508`), or the "scroll signature" changes — generation state, pending plan id, and for every mounted row + its nested rows `id:status:stream_state:body.length` (`:536-546`, `lib/timeline.ts:198-209`).
- Programmatic scrolls are `behavior: "instant"`; the scroller itself has CSS `scroll-behavior: smooth` (`Timeline.tsx:258-268`, `styles/motion/04-surfaces.css:295-297`).
- The generation loader and the plan card are the last children of the scrolling column, so follow-bottom keeps them in view (`Timeline.tsx:749-760`).

### Scroll anchoring (not following)
- A `ViewAnchor {row id, offset above it, offset within}` is recorded each frame. When geometry above changes (older rows prepended, an estimate replaced by a measurement), `scrollTop += (newOffsetAbove − oldOffsetAbove)` — always a delta, never an absolute destination. If the anchor row is gone, scroll is left alone (`Timeline.tsx:270-316`).
- Thread switch: previous thread's anchor saved; new thread restores its saved anchor (`{kind:"bottom"}` or `{row id, offset}`), defaulting to bottom. A saved row that no longer exists falls back to bottom (`Timeline.tsx:344-404`). Offsets are clamped ≥ 0 (`:328-331`).

### Jump to bottom
- **There is no jump-to-bottom button or shortcut.** Returning to the bottom is by scrolling within 80px of it.

### Message rail (gutter) — `pages/chat/MessageRail.tsx`, `lib/messageRail.ts`
- A separate 18px-wide column right of the scroller (margin `18px 6px 18px 0`), not overlaying the scrollbar (`styles/layout/07-chat.css:181-191`).
- Shown only when the chat has **≥ 4** `user_chat` top-level rows (`RAIL_MIN_USER_MESSAGES = 4`, `lib/messageRail.ts:26`, `MessageRail.tsx:45`).
- One tick per user message at a fixed **6px pitch**, the stack vertically centred in the rail; when messages exceed `floor(height/6)` neighbours merge into one tick carrying a `count` (`lib/messageRail.ts:35,81-106`). Ticks are 11×2px lines; hover 16px wide; active 16×3px accent (`styles/layout/07-chat.css:192-229`).
- Active tick: the nearest user message at/above the row located at `viewportTop + min(120px, viewportHeight/4)` (`Timeline.tsx:558-578`, `lib/messageRail.ts:113-125`).
- Mouse: whole strip is the hit target, nearest tick wins; hover shows a preview bubble left of the rail (max-width 320px, 3-line clamp) with the message's first 140 chars (metadata stripped, whitespace collapsed, "…" when cut), "(empty message)" fallback, and `+N more nearby` for merged ticks (`MessageRail.tsx:62-72,112-119,146-155`; `lib/messageRail.ts:23,40-43`).
- Keyboard: one tab stop (active tick, else newest); Up/Left prev, Down/Right next, Home/End, Enter/Space jump (`MessageRail.tsx:51-55,87-97,138-142`). `aria-label`: `Message {i} of {n}: {preview}[ (and k more)]`.
- Jump: scrolls so the message row is at the top of the viewport (offset 0), follow-bottom off (`Timeline.tsx:580-584`).
- Caveat: marks are built from fetched rows only, so messages beyond the 2000-row window have no tick (the module comment claims otherwise; `Timeline.tsx:569` passes `items()`).

### Turn grouping
- There is no visual turn container. Grouping is by spacing rules: prose/user rows get 8px top margin, a chip run starts with 6px and stacks at 0 between chips, reasoning after a chip gets 10px (`styles/theme/28-chat-timeline.css:67-95`).
- Logical turn end = the last complete `assistant_chat` (with `timeline_seq`) before the next `user_chat`; the newest turn counts only when generation is idle; `projectionLeadingUserTurn` says the fetched window starts mid-turn (`lib/timeline.ts:59-87`). That row carries the Fork control (§5).

### Generation loader
- Shown as the last element of the column when state ≠ idle (`Timeline.tsx:758-760`). A 4×14 dot grid running one keyframe with per-dot negative delays so a diagonal wave travels across it: period 1800 ms, spread 0.62, row skew 0.55; cell 6px, dot 3.5px, accent colour (`lib/dotGrid.ts:33-69`, `components/DotGridLoader.tsx`, `styles/motion/02-loader.css:1-54`). `role="status"`, `aria-live="polite"`. Reduced motion: animation off, dots at 0.55 opacity.
- Label: "Generating", "Starting", or "Still starting" after the state has been non-idle for **15 s** continuously (timer resets on idle) (`Timeline.tsx:147-155`, `lib/chatGeneration.ts:83-87`). Component default label is "Working".

### Refresh coalescing on events (`store/reducer.ts:150-175,319-532`, `lib/refreshCoalescer.ts`)
- Per-thread coalescer, interval **250 ms**, leading + trailing: first request runs at once, a burst collapses into one trailing run; `flush` runs now and restarts the interval; a trailing run overtaken by a flush is skipped.
- Event → chat effect:
  - `session_messages_updated`, `chat_queue_updated` → `request` (coalesced pull).
  - `turn_completed` → note busy edge, `flush` pull, flush inventory refresh for that workspace.
  - `provider_interaction_requested` → store interaction, `flush` pull.
  - `provider_interaction_resolved` → clear interaction, re-evaluate busy edge.
  - `session_started` (non-shell) → set session `{status: ready?ready:starting, runtime_state: given or idle/starting, ready}`, clear a stale `failed` phase, record busy baseline, request workspace refresh.
  - `session_ready` → phase `ready`, session `{ready:true, runtime_state:"idle"}`, `request` pull.
  - `session_exited` → clear session on owning thread(s), re-evaluate busy edge.
  - `session_error { thread_id?, message }` → phase `failed{message}` (composer error banner).
  - `chat_plan_updated { plan_mode, plan_path }` → set directly, no pull.
  - `chat_thread_renamed` → re-list threads for that workspace (inventory coalescer: 250 ms trailing-only).
- OS notifications for events are suppressed when the window is focused and the event's chat is in view (`store/reducer.ts:290-302`).

### Focus / reconnect refresh
- On window focus and on event-stream reconnect: inventory refresh + `resyncOpenChats()` = forced pull (`loadThread`) for every thread the renderer holds state for that is in a tab list or has a live session (`store/index.ts:79-94,108-133`).
- Selecting a tab also force-pulls (`ChatSurface.tsx:151`).

---

## 3. Row / card types (render classes)

Allowlist (`lib/chatFormat.ts:9-31,112-135`): text classes `user_chat`, `assistant_chat`, `reasoning_card`; inline-event classes `command_card`, `process_card`, `background_card`, `error_card`, `file_card`, `diff_card`, `skill_card`, `hook_feedback_card`, `tool_card`, `plugin_card`, `subagent_card`, `nested_transcript_card`. **Any other class is dropped** (e.g. `status_card` from system messages).

Hidden-content stripping applied before render of user/assistant/nested/report text (`lib/chatFormat.ts:393-409`): removes `<archductor_metadata>…</…>`, `<archductor_hidden_instruction>…</…>`, `<tools-used-before-summary>…</…>` blocks and self-closing `<archductor_attachment … />`, collapses 3+ newlines to 2, trims.

### user_chat — user bubble (`TimelineItem.tsx:42-78`)
- Right-aligned bubble, rendered as **markdown** with inline file chips (`renderMarkdownWithInlineFileChips`). Bubble: rounded with a squared bottom-right corner, hairline border (`styles/polish/04-chat.css:17-23`, `styles/theme/28-chat-timeline.css:19-26`). No explicit max-width found for the bubble.
- File chips: `{filename.ext}` markers become chips (icon by file type + label). Recognised when the name has a known extension (`c cc cpp css gif go h hpp html jpeg jpg js jsx json md pdf png py rs scss sh sql toml ts tsx txt webp yml yaml`) or matches the saved-attachment shape `<kebab>-<8 hex>.<ext≤16>` (`lib/markdown.ts:74-94`). The replacement runs over the rendered HTML, so markers inside code spans/blocks are converted too.
- Chip path resolution (`lib/fileChip.ts:158-169`): attachment-shaped name → `.context/archductor/{threadId}/{name}`; else a **unique** basename match in the workspace file list (`list_workspace_files`, cached per workspace, `lib/workspaceFiles.ts`); else unresolved → inert chip with tooltip `{label} (not found in this workspace)`. Resolved chip: pointer cursor, tooltip = path, click opens the file in the center file tab (`TimelineItem.tsx:63-66`).
- Chip style: inline-flex, max-width 24ch with ellipsis on the label, accent border/tint, mono, not selectable (`styles/layout/07-chat.css:463-503`).
- If the (stripped) body starts with `[Archductor watch]` it renders as a Watch card instead (§10).
- No copy/edit/retry affordances.

### assistant_chat — agent prose (`TimelineItem.tsx:287-303`)
- Left-aligned markdown, max-width `--chat-measure: 72ch` (`styles/theme/01-tokens.css:95`, `styles/theme/28-chat-timeline.css:59-66`).
- Only rendered once `stream_state === "complete"` (see §2). The `chat-stream-active` class (bottom fade mask + blinking accent caret, `styles/motion/02-loader.css:126-143`) is wired but can only apply to a row that is displayed while streaming — which the display filter prevents for projection rows. Net effect today: **assistant text appears whole when finalized, not token by token.**
- Fork button under the row when it is a forkable turn end (§5).

### reasoning_card (`TimelineItem.tsx:230-243`, `lib/chatFormat.ts:411-415`)
- Plain text (not markdown), `white-space: pre-wrap`, muted 13px, narrower measure `--chat-measure-secondary: 62ch`, left 2px rail (`styles/theme/28-chat-timeline.css:96-107`, `styles/polish/04-chat.css:32-35`). `**bold**` markers are stripped to plain text.
- Rendered live while streaming: a light sweep across the text plus bottom fade mask (`styles/motion/02-loader.css:56-99,126-130`). `aria-label="Agent reasoning"`. Never collapsible.

### Inline event card ("chip card") — all other allowed classes (`TimelineItem.tsx:105-228`)
Header row, left to right:
1. Expander button: `+` / `−` glyph when the card has a body or nested rows (`title="Show details"`); a 4px dot and disabled when it has neither.
2. Kind icon (`eventIcon`, `:83-94`): terminal (command/process/background), file-text (file), git-compare (diff), brain (reasoning), wrench (skill/tool/plugin and default — **`error_card` falls to wrench**), alert (hook feedback), bolt (subagent/nested transcript), users (delegation).
3. Verb (11px label) + content chip (mono, single line, ellipsis).
4. Spinner (`loader-circle`, title "Running") while running.
5. For delegation cards: `N action(s)` count and, while running and collapsed, the latest nested action as `{verb} {chip}`.

Verb/chip derivation (`lib/chatFormat.ts:143-163`):
- Title's first word is a provider tool name (capitalised or contains `_`) with a known mapping → verb from `TOOL_VERBS` (bash/shell/exec/exec_command→Ran; read/ls/glob→Read; grep/search→Searched; write/create→Wrote; edit/multiedit/notebookedit/apply_patch/patch→Edited), rest is the chip.
- Title starts with an action prefix (Asked, Ran, Read, Used, Opened, Added, Edited, Deleted, Searched) → that verb, rest is the chip.
- Else per-class default verb with the whole title as chip: command/process→Ran, background→Background, error→Error, file→Read, diff→Edited, skill/tool/plugin/subagent/nested→Used, hook_feedback→Hook.
- File/diff cards chip down to the basename when the target has no whitespace (`:102-110`).
- Command cards (command/process/background): the command is unwrapped from `env X=Y … (zsh|bash|sh) -lc|-c "…"`; if **every** simple command in the pipeline/list is provably read-only it is shown as verb **Read** with chip = up to 3 de-duplicated file basenames named in the command, or the command itself if none (`:165-388`). Read-only set: `cat head ls nl pwd tail wc`; `rg` without `--pre`; `find` without `-delete/-exec/-execdir/-ok/-okdir/-fls/-fprint*`; `sed` that only prints (no `-i`/`-f`/`w`/`e`); `git diff|grep|log|show|status` without `--output`; `gh api` without method/field flags, `gh pr checks|view|diff|status`, `gh run|issue list|view`. Any file redirection, `$(…)`, backticks, subshell/process substitution or an open quote disqualifies; `2>&1` and `>/dev/null` are allowed.

Status styling: `status === "failed"` → red-tinted verb; running → blue-tinted verb + spinner (`styles/layout/21-markdown.css:115-121`).

"Running" rule (`lib/timeline.ts:153-160`): `status === "running"` AND (for `background_card` or a row with `background_agent === true`: the session is alive; for everything else: the agent is not idle, where idle = no session or `session.ready`). So interrupted/crashed turns stop spinning as soon as the agent is idle.

Expand/collapse: all cards start **collapsed** except delegation cards, which start open; a click pins the user's choice (`TimelineItem.tsx:113-120`). State is per mounted component — a row scrolled out of the virtual window and back loses its toggle.

Body when open (`TimelineItem.tsx:209-225`):
- Card with nested rows → body is the subagent's report rendered as markdown after `stripSubagentFraming` (drops a leading `[Subagent hand-back] … The report follows:` frame, a trailing `agentId:` line, and a trailing `<usage>…</usage>` block; `lib/chatFormat.ts:473-481`).
- `diff_card` → `Diff` component (below).
- command/process/background → `<pre>` with ANSI rendered to inline-styled HTML, `white-space: pre`, horizontal scroll, code surface (`lib/ansi.ts`, `styles/layout/11-diff.css:223-230`).
- anything else → plain text box, mono 12px, `pre-wrap`, **max-height 320px** with its own scroll, indented 18px (`styles/layout/10-chat-inline-events.css:99-112`).
- No truncation of body text client-side, no "show more", **no copy buttons anywhere** on cards or code blocks.

### Diff card (`components/Diff.tsx`, `lib/diff.ts`, `lib/wordDiff.ts`, `lib/htmlRuns.ts`)
- Parses a unified diff into preamble (prose before first file, e.g. `git show` header/stat), files, notes (prose after, e.g. server truncation notice).
- Per file: collapsible block (default open) with chevron, file icon, `old → new` path on rename, status badge when not `modified` (`added|deleted|renamed|binary`), `+N −M` counts (hidden for binary); "No textual diff" when there are no hunks; whole doc "No changes." when there are no files.
- Per hunk: collapsible header (default open) showing `@@ -a,b +c,d @@` and the trailing section text.
- Rows: old/new line-number gutters and sign drawn via CSS `attr()` so they are excluded from copy/selection; gutter width = max(2, digits of largest line number) `ch`.
- Syntax highlighting per line by file extension (highlight.js); word-level highlight (`diff-word`) inside changed lines only for equal-length removed→added runs (n-for-n), token LCS, skipped when either line has > 400 tokens, when lines share no token, or are identical.
- `\ No newline at end of file` lines are dropped.

### Subagent nesting / delegation
- A card whose nested rows include a `subagent_card` or `nested_transcript_card` is a **delegation** card: verb "Subagent", chip = title with a leading `Agent|Task|Subagent` word removed, users icon, accent styling, open by default (`lib/chatFormat.ts:434-458`, `TimelineItem.tsx:118-126`).
- Nested rows render inside the card (left hairline rail, indented) using the same row renderer recursively, never forkable (`TimelineItem.tsx:196-208,261-263`; `styles/theme/28-chat-timeline.css:189-198`).
- Nested window: newest **50** rows mounted; `Show earlier actions ({hidden})` reveals 50 more per click (`lib/timeline.ts:138-141`, `TimelineItem.tsx:116-117,198-205`).
- Action count = nested rows that are inline events, excluding `nested_transcript_card` and the `subagent_card` titled exactly "Asked subagent" (the prompt) (`lib/chatFormat.ts:121-125`).
- `nested_transcript_card` (what the subagent said) renders as markdown prose at 13px, 62ch (`TimelineItem.tsx:307-315`).

### background_card (background tasks)
- Terminal icon, default verb "Background", ANSI body. Keeps its spinner for as long as the session is alive, across turns (see running rule). A running `background_agent` row also keeps the whole chat "busy" (§9); an unmarked background shell command does not.

### TodoWrite
- **No dedicated rendering.** It arrives as a generic `tool_card` ("Used …") with its raw body in the plain text box.

### hook_feedback_card
- Alert icon, verb "Hook", plain text body. Exists so hook output (which Claude delivers as a synthetic user record) does not read as something the person typed (`lib/chatFormat.ts:23-26`).

### error_card
- Verb "Error", wrench icon (no dedicated icon), plain text body; red tint only if `status === "failed"`.
- Session-level errors are not timeline rows; they show in the composer's error banner (§7).

### Images (`pages/chat/ChatImages.tsx`)
- Any inline card with `item.images` shows an image strip **outside** the expander (always visible), indented 18px.
- Bytes are fetched per image: `get_chat_image { thread_id, item_id, index }` → `chat_image { media_type, data(base64) }` → data URL.
- Auto-load when `image.bytes ≤ 2 MiB` (2×1024×1024); larger shows a button `Show image ({size})` with size as `X.Y MB` / `N KB` / `N B`.
- Thumbnail `max-width: min(100%, 420px)`, `max-height: 260px`; click or Enter/Space toggles full size (`max-width: 100%`, no height cap); title/aria "Click to enlarge"/"Click to shrink"; alt `{media_type} the agent read`.
- Error: `Image unavailable: {message}`.

### Plan card (pending plan approval) — see §8. Rendered after the rows, before the loader.

### Attachment chips in sent messages — see user bubble above. Markdown image syntax → `md-image-chip` (§4).

---

## 4. Markdown rendering

- Library: **marked ^18** (`gfm: true, breaks: true`), synchronous, output assigned via `innerHTML` (`lib/markdown.ts:17-51`; versions in `desktop/package.json`).
- Supported: everything GFM gives marked by default — headings (h1 18px, h2 16px, h3 14px), bold/italic/strikethrough, ordered/unordered lists, task-list checkboxes (marked's default disabled inputs; no special styling found), blockquotes, tables (bordered, 13px), inline code, fenced code, autolinks, hard line breaks on single newlines (`styles/layout/21-markdown.css`).
- **Not supported:** math/LaTeX, mermaid/diagrams, footnotes, raw HTML. No extensions for them and no such deps.
- Sanitization: there is no DOM sanitizer; the `html` renderer **escapes all raw HTML** tokens (block and inline) so tags show as literal text (`lib/markdown.ts:27-31`). On parse failure the whole input is escaped.
- Images: `![alt](src)` never renders an `<img>`; it becomes a chip `🖼 {alt || basename || "image"}` with the title/href as tooltip, max 32ch (`lib/markdown.ts:32-41`, `styles/layout/21-markdown.css:72-91`).
- Fenced code: `<pre class="md-code hljs"><code class="language-{lang}">`, highlighted by **highlight.js ^11 "common" bundle**; language = first word of the info string; unknown/missing language → `highlightAuto`; failure → escaped text. Horizontal scroll, no wrap, no copy button, no language label (`lib/markdown.ts:21-26`, `lib/highlight.ts:75-84`).
- Extension→language map used for diffs/files (`lib/highlight.ts:10-55`): ts/tsx/mts/cts, js/jsx/mjs/cjs, py/pyi, rs, go, rb, java, kt, swift, c/h, cpp/cc/cxx/hpp, cs, php, sql, json, css, scss, less, html/xml/svg/vue (xml), md/markdown, sh/bash/zsh, yml/yaml, toml/ini, Dockerfile, Makefile.
- Links (`lib/externalLinks.ts`, installed document-wide in `App.tsx:170-184`): plain primary click only (modified/middle clicks are left alone). `http:`/`https:`/`mailto:` → OS browser via `openExternal`. `file:` URLs and scheme-less hrefs → resolved to a workspace-relative path (must be inside the **selected** workspace root; `#L12` / `:12:4` suffixes dropped; `..` escaping refused) and opened in the center file tab. `#fragment` links are left to the page. Other schemes (`javascript:`, `data:`) are swallowed. Main-process backstop denies all new windows/navigations and forwards only http(s)/mailto (`electron/main.ts:264-280`, `electron/externalNavigation.ts`).
- ANSI: **anser ^2** `ansiToHtml(text, {use_classes:false})` (inline styles, input escaped); fallback escapes text. Used only for command/process/background card bodies (`lib/ansi.ts`).
- A separate `renderMarkdownDocument` (no `breaks`) is used for `.md` file previews, not chat (`lib/markdown.ts:60-66`).

---

## 5. Message actions

Only one exists: **Fork** (`pages/chat/MessageActions.tsx`).
- A persistent (not hover-only) small button `Fork ▾` under the final assistant message of each completed turn (rule in §2 "Turn grouping"; requires `timeline_seq`).
- Click, or Enter/Space, opens a context menu: **Fork to new tab** / **Fork to new workspace**.
- RPC: `fork_chat_thread { thread_id, through_timeline_seq, new_workspace: {} | undefined }` → `chat_thread_forked { thread, workspace, created_workspace }`; then inventory refresh, select the new workspace if one was created, select the new thread (`store/actions.ts:1110-1135`).
- Toasts: "Forked to a new chat" / "Forked into workspace {name}"; failure `Fork failed: {message}`.

**Absent** (do not assume parity work): copy message, copy code block, retry/regenerate, edit-and-resend, delete message, per-message checkpoints/restore, reactions, per-message timestamps or model labels.

---

## 6. Find in chat

- Open: shortcut `find-in-chat` (default `mod+f`) → `chatFindStore.request()` (open + bump focus counter so the field is focused and its text selected) (`store/chatFind.ts`, `App.tsx:347-349`, `pages/chat/FindInChat.tsx:24-32`). State is global, so the bar shows on every mounted timeline.
- **Gotcha:** the global shortcut handler returns early when the event target is a text field or contenteditable (`App.tsx:261`), so `mod+f` does nothing while the caret is in the composer or in the find field itself.
- UI: floating bar over the top-right of the column (absolute, `top: 8px; right: 28px`, does not reflow the transcript): search input (190px, placeholder "Find in chat"), count, ↑ / ↓ steppers (disabled at 0 results), ✕ close (`FindInChat.tsx:48-86`, `styles/layout/07-chat.css:108-161`).
- Keys inside the bar: Enter = next, Shift+Enter = previous, Escape = close (clears the query and highlight) (`FindInChat.tsx:34-44`, `Timeline.tsx:687-692`).
- Scope: the thread's **projection data**, not the DOM — every fetched displayable row including rows nested in subagent cards, mounted or not. Text searched = `title + " " + body` with hidden metadata stripped and whitespace collapsed; case-insensitive substring; **one match per row** regardless of occurrences (`lib/chatSearch.ts:40-113`). Per-row text is cached (cleared wholesale at 30,000 entries).
- Whole history: while the bar is open with a non-empty query and the daemon holds more rows than fetched, the window is widened one 2000-row step per projection arrival until nothing new arrives (stall detection) (`Timeline.tsx:601-627`). So yes, it reaches the whole thread, paging in.
- Count label: `{i} of {n}`, `{i} of {n}, searching…`, `Searching…`, `No results`; hidden when the query is empty (`lib/chatSearch.ts:134-138`).
- Navigation wraps. A match in a nested row resolves to its top-level ancestor card (walk bounded at 32 hops). Jump places the row **64px below the viewport top** (so it is not under the bar), follow-bottom off; if the row is still being fetched the jump waits for it (`Timeline.tsx:64-68,629-647`).
- Re-search on typing/new rows keeps the currently held match if it still exists, else picks the first match at/after the row currently being read (`Timeline.tsx:655-668`, `lib/chatSearch.ts:126-132`).
- Highlight: the **whole row** of the current match gets a 2px accent outline (offset 4px, radius 8px). Matched words are not highlighted, other matches are not marked, and a match inside a collapsed card or a nested row is not expanded/revealed (`Timeline.tsx:670-685`, `styles/layout/07-chat.css:162-169`).
- Snippets are computed (48 chars of context each side) but not displayed anywhere.

---

## 7. Composer (`pages/chat/Composer.tsx`, `components/RichInput.tsx`, `pages/chat/composer/*`)

### Layout
Top to bottom: error banner (if failed) → queued list (if any) → box containing the rich input (with mention menus floating above it) and a toolbar: left = Agent/model select, Effort select, Fast toggle, Plan toggle, Ask toggle (Claude only); right = status chips + send/stop button (`Composer.tsx:636-774`).
Input height: final pass `min-height: 36px; max-height: 116px`, scrolls beyond; 13px text (`styles/final/01-chat-tabs.css:88-93`; earlier passes 48/160, 74, 42/112). Box gets an accent focus ring in the polish pass, toned down in final.

### Rich input model (`lib/composerDocument.ts`)
- Document = flat list of nodes: `text`, `file {path,label}`, `command {name}`. No block structure.
- Two serialisations: **visible** (`{label}` for files, `/name` for commands) — stored and re-rendered in history; **input** (what the agent gets: `@{path}` for files, `/name` for commands) (`:32-49`).
- Normalisation merges adjacent text nodes and drops empty ones (`:80-94`).
- Implemented as a `contenteditable` with chips as `contenteditable="false"` spans (atomic: caret steps over them, Backspace deletes them whole). Newlines are real `<br>`s. The DOM is the source of truth between repaints; it is read back to nodes on every input event, flattening any wrapper elements the engine adds (`RichInput.tsx:20-38,76-93,144-147`; `composerDocument.ts:182-206`).
- Caret positions are measured in visible-string offsets where a chip counts as its token width (`composerDocument.ts:216-256`, `RichInput.tsx:96-142`).
- IME: input events are not reported during composition; reported once on `compositionend` (`RichInput.tsx:51-53,195-201`).
- Placeholder (via `:empty::before`): "What should change in the plan?" when a plan is pending; "Describe what to plan — the agent researches, then proposes" in plan mode; else custom placeholder or "Ask to make changes, @mention files, run /commands" (`Composer.tsx:661-667`).
- Clicking a file chip in the composer opens the file in the center tab if the chip is openable (`path !== label`) (`RichInput.tsx:59-64,188-193`).

### Attachments
- **Paste is the only attachment path.** No drag-and-drop handler and no file-picker button exist.
- Paste is always intercepted (`preventDefault`); rich/HTML clipboard content is reduced to plain text (`RichInput.tsx:223-228`).
- Clipboard files/images (`lib/pasteAttachments.ts`): each file ≤ **25 MiB** is read to base64; kind `image` if MIME starts with `image/`, else `file`; unnamed → `pasted-image.{png|jpg|gif|webp}` or `pasted-file.bin`. Oversized/unreadable files are collected as failures without discarding the rest.
  - Each is saved with `save_chat_attachment { thread_id, label, kind, data_base64 }` → `chat_paste_saved { relative_path }`, and a file chip (label = basename) is inserted at the caret, each followed by a space (`Composer.tsx:299-342`).
  - Failures → toast `Could not paste {a, b}.`; a thrown clipboard read → toast `Could not paste attachment: {message}`.
  - If the user switched chats while saving, chips are not inserted (`:338`).
  - When the clipboard has files, any clipboard text is ignored.
- Long text: pasted text **> 2000 chars** → `save_chat_paste { thread_id, text }` → file chip; on any failure or non-success reply the text is inserted inline instead. ≤ 2000 chars inserts as plain text (`Composer.tsx:212,344-363`).
- Saved attachments live under `.context/archductor/{threadId}/` in the workspace (`lib/fileChip.ts:125-129`).

### @-mentions (files)
- Trigger: `@` at start or after whitespace, query = following non-space, non-brace chars up to the caret: `/(^|\s)@([^\s{}]*)$/` (`lib/chatAttachments.ts:19-25`).
- Source: `list_workspace_files` (cached per workspace, shared with the timeline); only the **first 1000** paths are scored; subsequence fuzzy score (gap + non-contiguity penalties, shorter paths favoured); top **8** shown (`Composer.tsx:107-118`, `lib/fuzzy.ts`). Empty query lists the 8 shortest of the first 1000.
- Menu floats above the input (max-height 220px, scroll); each row: basename + full path. Hidden when there are no options.
- Keys: Up/Down move with wrap; Enter or Tab insert (only when options exist); Escape closes; hover moves the cursor; pick on **mousedown** (so the input keeps focus) (`Composer.tsx:521-543`, `composer/ComposerParts.tsx:98-129`).
- Picking replaces `@query` with a file chip + trailing space (an existing following space is absorbed) and puts the caret after it (`Composer.tsx:240-256`).

### Slash commands / skills
- Trigger: `/` at start or after whitespace, query `[A-Za-z0-9_-]*` (`lib/skillMention.ts:25-31`).
- Source: `list_skills` → `skills [{name, description, providers[]}]`, fetched per thread; filtered to skills whose `providers` include the chat's provider (`Composer.tsx:121-137`).
- Ranking: empty query → first 8; else fuzzy on name, plus description **substring** match only for queries ≥ 3 chars (ranked after all name hits), ties by name; limit 8 (`lib/skillMention.ts:39-63`).
- Menu rows: `/name` + description (2-line clamp). Same keys as file menu; the skill menu takes precedence when both could match (`Composer.tsx:498-520`).
- Picking inserts a command chip `/name` + space. The app does not execute or expand commands; the agent CLI does.

### Model / effort / fast / plan / ask
- **Agent and model** (`CompactSelect`, grouped by provider label "Codex" / "Claude Code"): options come from the hardcoded `MODELS` table for `CHAT_PROVIDERS = ["codex","claude"]` (`lib/models.ts:7-33,42,104-114`) — not from the daemon registry. Labels via `modelLabel` (explicit table + title-casing fallback, `[1m]` → "1M").
  - Same provider → `set_session_model { session_id, model }` (only if a session is live; otherwise only local state changes) (`Composer.tsx:186-199`).
  - Different provider → opens a new chat (§1).
  - Displayed model resolves as thread `model` → seed → previous local value, falling back to the provider's first model when the candidate belongs to another provider (`Composer.tsx:139-152`).
- **Reasoning effort**: `low | medium | high` (title-cased), default `high` when the thread has none → `set_session_effort { session_id, effort }` if a session is live (`lib/models.ts:36`, `Composer.tsx:140,200-204`).
- **Fast** toggle (all providers) → `set_session_fast_mode { session_id, fast_mode }` if live; tooltips "Fast mode on/off" (`:205-210,727-733`).
- **Plan** toggle → optimistic, `set_chat_plan_mode { thread_id, plan_mode }`, rolled back + error banner on failure; tooltips "Plan before building" / "Planning — approve a plan to start building"; shortcut `toggle-plan-mode` (default `mod+shift+tab`) works from within the input (`:587-597,736-744,546-551`).
- **Ask** toggle (approval mode) — shown only when `provider === "claude"` (`approvalMode.ts:19-21`). Optimistic, `set_chat_approval_mode { thread_id, mode: "default" (ask) | "bypassPermissions" (off) }`, thread-scoped so it persists without a session; rollback + error banner on failure. Tooltips "Asking before each tool call" / "Running tools without asking". Initial state comes from the snapshot: `approval_mode != null` ⇒ on (`store/chat.ts:145`).
- CompactSelect behaviour: menu portalled, opens upward, grouped headers; trigger keys Up/Down/Enter/Space open; menu keys Up/Down/Home/End/Enter/Space; Escape or outside pointerdown closes (`components/CompactSelect.tsx`).
- Note: model/effort/fast changes made **before** a session exists are local only and are not sent later (only the new-chat seed model is pushed on session start).

### Status chips (right of toolbar) (`composer/ComposerParts.tsx:139-159`)
- Context usage `{N}%` (tooltip "Context window used"): rounded `context_usage.percent` of the newest message that has one (`Composer.tsx:166-173`).
- "Waiting for you" (tooltip "The agent is waiting on your answer") when any interaction is pending.
- Deliberately no Generating/Starting chip here; the timeline loader carries that.

### Primary action and sending
- `running` = session `runtime_state ∈ {running, streaming, tool_running}` (`Composer.tsx:102`, `lib/chatGeneration.ts:67-73`).
- Button: when running → **Stop** (square icon, title "Interrupt") → `interrupt_turn { session_id }`. Otherwise **Send** (up arrow, title "Send"), disabled when the trimmed text is empty (`composerPrimaryAction.ts`, `ComposerParts.tsx:163-189`, `Composer.tsx:452-468`).
- **Enter = queue** (`queue_chat_input { thread_id, input, visible_input, kind: "user", session_kind }`). Always safe: the daemon delivers when the turn goes idle and starts the session if none exists, so the first message of a new chat "sends itself". Composer is cleared immediately; if no session exists the phase is set to `starting` (loader shows "Starting") and a busy baseline is recorded. On error: phase `failed{message}`, and the text, chips and context picks are restored (`Composer.tsx:370-401`).
- **Steer = `send-immediate` (default `mod+enter`)**: `send_input { session_id, input, visible_input, kind: "user", delivery: "immediate" }` — injects into the running turn. Adds an optimistic user bubble, removed on failure. Falls back to queue when no session (`:403-433`).
- No message is appended optimistically for a queued send; it shows in the Queued list until delivered.
- `session_kind` = provider key if the daemon registry knows it, else `claude`/`codex` by substring, else `codex` (`providerKind.ts`).
- Payload assembly (`Composer.tsx:273-286`): `input` = new-chat context preamble + `toInput(nodes)`, joined by a blank line; `visible` = visible text + `{label}` for each context pick, joined by two spaces. Empty/whitespace-only text never sends.
- With a plan pending, Enter (any modifier other than Shift) sends the text as plan revision feedback instead (§8).

### Queued input list (`ComposerParts.tsx:40-91`)
- Heading "Queued"; one single-line, ellipsised row per item (`visible_input ?? input`), in delivery order; capped at 26vh with scroll.
- Per-row actions (revealed on hover/focus-within, `styles/theme/30-chat-composer.css:35-42`): Move up, Move down (`move_queued_chat_input { queue_id, up }`), Send now (`send_input … delivery: "immediate"` then `remove_queued_chat_input`; disabled with no session; on failure the item stays queued), Remove (`remove_queued_chat_input { queue_id }`).
- The list updates from `chat_queue_updated` → pull. No inline edit of a queued item.

### Error banner (`ComposerParts.tsx:16-37`)
- Shown when `phase.kind === "failed"`: alert icon, message (fallback "The agent could not be reached."), **Restart agent** (`ensure_chat_thread_session { workspace, thread_id, kind }`, sets phase `starting`; queued messages drain once ready), and a dismiss x (phase → `ready`).

### Drafts (`lib/composerDrafts.ts`, `composer/draftLifecycle.ts`)
- Each chat keeps its own unsent document (chips included). Saved on thread switch and on composer unmount; restored (without stealing focus) on switch/mount. Empty drafts are deleted.
- Key `"{realm}:{threadId}"` (realm = daemon identity: `local`, `client:<id>`, `env:<address>`), migrated when startup corrects a provisional realm.
- **In-memory only** — drafts do not survive an app restart.

### Keyboard map (composer input) (`Composer.tsx:497-569`, `RichInput.tsx:202-222`)
| Key | Effect |
|---|---|
| Enter | Queue send; or send plan revision if a plan is pending; or pick the highlighted mention when a menu is open |
| Shift+Enter | Newline (`<br>` inserted manually) |
| Mod+Enter (`send-immediate`, rebindable) | Steer / send immediately |
| Mod+Shift+Enter (`approve-plan`, rebindable) | Approve pending plan |
| Mod+Shift+Tab (`toggle-plan-mode`, rebindable) | Toggle plan mode |
| Tab | Pick highlighted mention (only when a menu is open) |
| Up / Down | Move in mention menu (only when open); otherwise normal caret movement |
| Escape | Close mention menu (only when open); otherwise nothing |
| Mod+L (`focus-composer`, global) | Focus the composer — but only fires when focus is not already in a text field |
- **No up-arrow prompt history**, no Escape-to-interrupt, no Escape-to-clear.
- Keybinding overrides come from `prefs.keybindings` (`lib/shortcuts.ts:221-244`).

### New-chat intro and context picker (`pages/chat/NewChatIntro.tsx`, `lib/newChatContext.ts`, `store/newChatContext.ts`)
- Shown in place of the timeline rows when the chat has no rows and no pending plan.
- Title "New chat in **{branch}**" (branch from the workspace row, else the workspace name).
- "Add chat transcripts": chips for other chats in the workspace (`list_chat_transcripts { workspace }`, excluding this thread), each with title and "N message(s)", tooltip `{provider} · {updated_at}`. Empty: "No past chats in this workspace yet."; loading: "Loading…".
- "Add plans": chips for plan files (`list_context_plans { workspace }`), tooltip = path. Empty: "No plans saved in .context/plans/ yet.".
- Clicking toggles selection (icon swaps to a check, accent fill). Selecting fetches the content: `get_chat_transcript { thread_id }` (conversation only) or `read_workspace_file { workspace, path }`; failures leave the chip unselected silently.
- Picks are per thread, in memory, and ride on the **next send only**: the agent input is prefixed with `Context attached from Archductor (background only — do not act on it yet):` followed by blocks `### Chat transcript — {title}` (`User:` / `Agent:` lines) and `### Plan — {title} ({path})`; the visible message gets `{label}` markers appended. Cleared after sending; restored if the send fails.

---

## 8. Provider interactions

Store: one pending interaction per thread; a new request replaces the previous; seeded on every pull from `list_provider_interactions(pending_only)`; cleared by `provider_interaction_resolved` with the same id (`store/interactions.ts`).
All answers go through one RPC: `resolve_provider_interaction { interaction_id, resolution }` (`store/actions.ts:1294-1302`). The UI does not clear the card itself; it waits for the resolved event.

Kinds: `plan_approval` renders in the timeline (PlanCard); every other kind is a **banner pinned between the timeline and the composer** (accent border, capped at 45% height) (`ChatSurface.tsx:298-308`, `pages/chat/Interactions.tsx:21-38`). Banner head: kind (underscores → spaces, uppercase via CSS) + title.

### Permission prompt (`Interactions.tsx:204-230`)
- Detail text (pre-wrap, max-height 160px, scroll) when non-empty.
- Buttons: **Allow** → `{type:"approve"}`; **Allow for session** (tooltip "Allow this and anything like it for the rest of the session") → `{type:"approve_for_session"}`; **Deny** → `{type:"deny"}` (no reason).
- No keyboard shortcuts. Errors from resolving are swallowed.
- Only reachable in practice for Claude chats with "Ask" on, or providers that raise asks themselves.

### Question batch (`user_question` with ≥ 1 question) — wizard (`Interactions.tsx:44-202`)
- One question at a time; header shows the question text and, for multi-question asks, ‹ `i/n` › navigation.
- Options are numbered buttons `1) label  description` (description also as tooltip). Single-select toggles (clicking the picked option unpicks it); `multi_select` questions accumulate.
- If `allow_other`: a text field "Type your own…" whose trimmed value is **added to** the picked values; otherwise the hint "Pick an option".
- Footer button: "Next" (disabled until the current question has a value) or, on the last question, "Submit" (disabled until every question has a value; tooltip "Answer every question first"). Submitting with a gap jumps to the first unanswered question.
- Keys (when focus is inside the wizard and not in the text field): Left/Right page between questions, digits 1–9 toggle that option. Enter in the text field = Next/Submit.
- One resolve at the end: `{type:"answer", answers:[{question_id, values:[…]}]}`.
- A `user_question` with no `questions` falls back to the Allow / Allow for session / Deny buttons.

### Plan approval (`Interactions.tsx:236-275`, `Timeline.tsx:752-754`)
- Card in the scrollback after the last row: header "Proposed plan" + `plan_path` if any; body = markdown of `detail`, max-height 320px with scroll (`styles/charcoal/07-chat-plan.css:93-99`); actions: **Open plan** (opens `plan_path` in the center file tab), hint "or say what to change", **Approve & build** → `{type:"approve"}` (shows the `approve-plan` shortcut).
- The assistant message the plan was lifted from is hidden while the card is up (§2); when resolved the card disappears and that message is back in the scrollback.
- Composer while a plan is pending: placeholder "What should change in the plan?"; **Enter sends the typed text as `{type:"deny", reason: text}`** (a revision request); the composer clears and restores on failure; `mod+shift+enter` approves from the input (`Composer.tsx:552-564,613-634`).
- Failures in approve/revise surface in the composer error banner.

### Effects on state
- A pending interaction forces generation state to idle (no loader), shows "Waiting for you", puts the amber dot on an inactive tab, and counts as "needs attention" for the turn sound logic (§9).

---

## 9. Busy / generation state and turn-finished sound

### Main-agent state (`lib/chatGeneration.ts:29-56`) → `idle | starting | generating`
1. Pending interaction → `idle` (outranks everything).
2. No session → `starting` if phase is `creating`/`starting`, else `idle`.
3. Session `ready` → `idle`.
4. `runtime_state ∈ {running, streaming, tool_running}` → `generating`.
5. `runtime_state ∈ {waiting_for_input, interrupted, failed, exited, archived}` → `idle`.
6. Anything else not-ready → `starting`.
Drives the loader/label (§2) and whether the newest turn is forkable.

### Whole-chat busy (`lib/chatBusy.ts`, `store/turnSound.ts:18-27`)
- Busy if main-agent state ≠ idle, **or** a session exists and active subagents > 0.
- Active subagent count = daemon's `active_subagent_count` if provided, else counted from the projection: rows with `status === "running"` that are a live background agent (`background_agent === true`), or a `subagent_card`/`nested_transcript_card` — excluding unmarked `background_card` (shell commands) and a `subagent_card` that has a `parent_id` (the prompt row, which never completes).
- With no session, subagents never count (a dead chat cannot stay busy).

### Finished edge + attention flag
- A per-thread falling-edge detector fires once per busy→idle; the first observation only sets a baseline (no sound on app open/reconnect). Reset when the daemon identity changes (`lib/chatBusy.ts:77-89`, `store/turnSound.ts:59-86`).
- Observed after every settled pull (only a pull with no follow-up queued may declare "finished"; any pull may record "busy"), on `session_started` (busy only), `session_exited`, `provider_interaction_resolved`, on first send into a session-less chat, and `turn_completed` forces a busy baseline so very short turns still produce an edge (`store/reducer.ts:92-104,386,394-396,418,445`; `store/turnSound.ts:95-99`; `Composer.tsx:380-385`).
- On the edge: `completedTurnAttention = true` for that thread (drives the tab dot and workspace-level "awaiting acknowledgement"; cleared when seen, §1).

### Sound (`store/turnSound.ts:53-119`, `lib/turnSoundPlayer.ts`)
- Plays a bundled WAV chime at volume 0.6 (restarts from 0 if already playing; failures ignored).
- Gates: pref `turnSound` (default **on**); pref `turnSoundSuppressWhenViewing` (default **off**) suppresses when the chat is the focused pane's chat, in chat view, on the workspace (or Archductor) page, with the window focused; OS do-not-disturb queried at play time (treated as off on failure/unsupported) and the prefs re-checked after that async call.
- A chat parking on a question produces the edge too (blocked ⇒ idle), unless a subagent is still running.

---

## 10. Archductor watch digest rendering (`lib/archductorWatch.ts`, `pages/chat/WatchCard.tsx`)

- Trigger: a `user_chat` row whose stripped body starts with `[Archductor watch]`. Rendered as a compact card (radar icon) instead of a user bubble.
- Parsed shapes (first line after the prefix is the head; lines starting `- ` are bullets):
  - head matches /no longer monitoring/i → title "Targets changed", text "No longer monitoring anything."
  - head matches /targets changed/i with bullets → title "Targets changed", bullet list of target labels (neutral dot each); with no bullets → plain text of the head.
  - otherwise bullets matching `- {workspace} · chat[ "{title}"] (#{id}) {what}` → title "Watch update · N change(s)"; each line: tone dot, **workspace**, `· {title or "chat #id"}`, `{what}`.
  - nothing parsed → title "Watch update" with the head (or whole text) as plain text.
- Tone from `what` prefix: "is waiting for input" → warn; "looks stalled"/"failed" → bad; "finished" → done; else muted.
- The card is display-only: rows are not clickable/navigable.
- Because it is still a `user_chat` row, a watch digest counts as a user message for the message rail ticks and as a turn boundary for fork placement.

---

## 11. Surprising / easy to miss

1. **Assistant prose is not streamed on screen.** `assistant_chat` rows are hidden until `stream_state === "complete"` (`lib/timeline.ts:8,93-95`); only reasoning and tool cards update live. The streaming caret/fade CSS for agent text is effectively dormant.
2. **Enter queues; it does not steer.** Immediate delivery is a separate chord (`mod+enter`). While a turn runs the button is Stop, so sending mid-turn is keyboard-only (Enter → queue, Mod+Enter → steer).
3. The send button's shortcut hint shows the `send-immediate` chord, but clicking it queues.
4. With a plan pending, **Enter sends revision feedback but clicking the send button queues an ordinary message** (`primaryAction` has no plan branch, `Composer.tsx:462-468` vs `:559-564`).
5. Enter handling does not check `isComposing`, so Enter during IME composition may send (input reporting is IME-aware, key handling is not).
6. Global shortcuts (find, new chat, focus composer…) are ignored while focus is in any text field/contenteditable; only close-chat (`mod+w`) bypasses that (`App.tsx:255-263`).
7. No jump-to-bottom control, no scroll-to-top auto-pagination, no prompt history, no drag-drop/file picker, no message copy/retry/edit, no code-block copy, no chat rename UI.
8. Any upward scroll > 1px unsticks follow-bottom immediately; re-stick needs to be within 80px of the bottom.
9. Expand state of cards is lost when a row leaves the 1200px overscan window (component-local state), and find-in-chat does not expand a collapsed card or reveal a nested match — it only outlines the top-level row.
10. Strict render-class allowlist: unknown classes (and `status_card` from system messages) are silently dropped; TodoWrite has no special UI; `error_card` uses the generic wrench icon.
11. File-chip replacement runs on rendered HTML with a regex, so `{name.ext}` inside code is chipped too; `{a.b}` with an unknown extension stays literal.
12. A restored draft chip parsed from visible text would have `path === label` and be non-openable (`fromVisible`), though in-memory drafts keep real nodes.
13. Model list is hardcoded for codex/claude (`lib/models.ts`), while session-kind mapping consults the daemon's provider registry — a registry-only provider can back a chat but has no models in the picker; unknown provider labels map to `codex`.
14. Model/effort/fast changes before a session exists are not persisted or re-sent (only the seed model is).
15. `list_skills` is fetched per thread; the workspace file list is fetched once per workspace and never invalidated on its own (new files leave chips inert and absent from @-mentions; only first 1000 paths are searchable).
16. Closing the active tab selects the **first** tab; closing the last creates a new chat; chat creation/close errors are silent.
17. The closed-chats menu is the only way to get an archived chat back; it refetches on every open.
18. Interaction resolve errors in the banner are swallowed (no feedback), whereas plan approve/revise errors go to the composer banner.
19. Pull = 4 RPCs per thread at up to 4/s during streaming, plus a forced pull on tab select, window focus, reconnect, turn end, and interaction request.
20. Projection window growth (Show earlier / find) is session-sticky per thread and never shrinks until restart.
21. Images in tool results are always visible even on collapsed cards; > 2 MiB images need a click.
22. The Fork control and message rail treat daemon-posted watch digests as user turns.
23. Scroll position (per thread, 64 threads) and row heights (8 threads) are remembered across workspace switches but not across restarts; composer drafts likewise are memory-only.
24. `chat-find` open state is global: opening find shows the bar in both panes of a split.

---

## 12. Cleanup while porting

Patterns in the files read for this area that the rewrite should not carry over. Examples are concrete, not a complete census; the CSS in particular was grepped, not read line by line outside the files named in §0.

### (a) Hard-coded colors, sizes, radii, durations, fonts outside tokens

Colors
- The accent `#c39b50` is repeated as a `var(--lc-accent, #c39b50)` fallback and, worse, re-encoded as raw `rgba(195, 155, 80, α)` tints with five different alphas (0.08, 0.12, 0.14, 0.22, 0.38) that cannot follow a custom accent: `styles/layout/07-chat.css:167,342,385-386,471-474,486`, `styles/layout/22-attachments.css:6,8,23`, `styles/theme/29-chat-markdown.css:35,39,62`. Fix: one accent token plus named tint steps (accent-subtle / accent-hover / accent-border).
- Status colors as literals, each defined twice in different files: running `#b6c7e8` (`styles/layout/21-markdown.css:120`, `styles/theme/29-chat-markdown.css:97`), failed `#f0a8a8` (`21-markdown.css:117`, `29-chat-markdown.css:100`), image error `#d08770` (`styles/layout/10-chat-inline-events.css:148`), needs-input dot `#d97706` and unused spinner dot `#6f8fbd` (`styles/layout/07-chat.css:80,83`), error banner border `#5a2a2a` (`styles/charcoal/07-chat-plan.css:301`), light error text `#7a2626` (`styles/polish/08-light.css:299`). Fix: `status-running/failed/warn/error` tokens.
- Link color `#6f9fd8` (`styles/layout/21-markdown.css:40`); send button active `#3a5a86` / `#4f6a92` (`styles/layout/07-chat.css:619-620`) — a blue that is not the accent.
- White/black overlays as literals with per-theme duplicates: rail ticks `rgba(255,255,255,0.22|0.32)` and light-theme `rgba(0,0,0,0.22|0.34)` (`styles/layout/07-chat.css:202-213`), menu hover `rgba(255,255,255,0.08)` (`:156,536`, `styles/layout/21-markdown.css:85`).
- Shadows as literals: `0 6px 20px rgba(0,0,0,0.35)`, `0 4px 16px rgba(0,0,0,0.35)`, `0 14px 30px rgba(0,0,0,0.38)` (`styles/layout/07-chat.css:122,245,518`) although `--sh-2` exists (`styles/polish/04-chat.css:130`).
- ANSI output is rendered with anser's inline `style="color:rgb(...)"` (`lib/ansi.ts:10`), so terminal colors ignore the theme entirely. Fix: map the 16 ANSI colors to theme tokens.

Sizes / radii / type
- Font sizes are literal px all over the chat CSS: 10, 11, 12, 12.5, 13, 14, 17, 18 (`styles/layout/07-chat.css:95,131,139,242,336,438,546,551`, `styles/layout/22-attachments.css:19,30`, `styles/layout/21-markdown.css:4,23,26,29,55`); only some use `--ui-text-xs/sm`. Font weights include off-scale values 550, 650, 750 (`07-chat.css:96,352,632`).
- Radii mix tokens (`--r-xs/sm/md/lg/pill`) with literals 5px, 6px, 8px, 50% (`styles/layout/07-chat.css:75,120,148,166,239`).
- The composer input height is defined five times with different numbers — 48/160 (`styles/layout/07-chat.css:429-430`), 74 (`styles/charcoal/04-chat.css:15`), 42/112 (`styles/charcoal/07-chat-plan.css:343-344`), 0 (`styles/theme/30-chat-composer.css:81`), 36/116 (`styles/final/01-chat-tabs.css:89-90`). Same story for `.chat-messages` padding (`07-chat.css:266`, `theme/28-chat-timeline.css:5`, `charcoal/03-workspace.css:195`, `polish/12-dense.css:31`) and `.chat-composer-box` (six definitions: `07-chat.css:412`, `theme/30:61`, `theme/34:55`, `charcoal/04:6`, `charcoal/07:40`, `polish/04:126`). The "four override passes" are the single biggest thing not to port: one definition per component.
- Magic layout numbers duplicated between TS and CSS with no shared source: find bar gap `FIND_MATCH_TOP_GAP_PX = 64` (`pages/chat/Timeline.tsx:68`) vs the bar's CSS position (`07-chat.css:112`); rail pitch `6` in `lib/messageRail.ts:35` vs tick height `2px` in `07-chat.css:196`; row-gap read back out of computed style at runtime (`Timeline.tsx:529`); row height estimates `40 + 20·lines`, `24 + 20·lines`, `12 + 19·lines`, `30` and wrap widths 80/100/110 chars (`lib/virtualRows.ts:41-48`) that silently encode font size and line height.
- Durations/thresholds as bare literals: 15000 ms slow start (`Timeline.tsx:153`), `transition: … 120ms ease` (`07-chat.css:204`), 250 ms refresh interval (`store/reducer.ts:155,170`), chime volume 0.6 (`lib/turnSoundPlayer.ts:12`), dot loader period 1800 ms in TS (`lib/dotGrid.ts:36`) while the CSS animation uses `var(--mo-loop)` (`styles/motion/02-loader.css:29`) — two sources for one period.
- Inline styles from TS: menu offset `+ 5px`, min edge `8` (`pages/chat/ClosedChatsMenu.tsx:94,97`; same numbers copy-pasted in `components/CompactSelect.tsx:49-56`).

### (b) Ad-hoc JSON, stringly-typed data, scattered config

localStorage keys (none are written by the chat files themselves; these are the ones chat behavior depends on)
| Key | Shape | What is odd | Proposed fix |
|---|---|---|---|
| `archductor.prefs.v1` (`store/prefs.ts:9,140,162,175`) | one JSON object: `defaultProvider`, `defaultModel`, `theme`, `accent`, `density`, `sidebarCollapsed`, `keybindings`, `pinnedWorkspaces[]`, `presetByWorkspace{}`, `turnSound`, `turnSoundSuppressWhenViewing` (`:63-94`) | `keybindings` is a free-text mini-language (`"palette=ctrl+p; focus=ctrl+j"`) re-parsed on **every keydown** in the composer (`pages/chat/Composer.tsx:546`) and on every `data-shortcut` render (`lib/configuredShortcut.ts:10`); `presetByWorkspace` keys are `"realm:workspace"` strings; provider/model are free strings validated against a hardcoded table (`:151-154`) | typed settings file with `keybindings: Map<Action, Chord>` parsed once; provider/model as validated ids from the daemon registry |
| `archductor.workspacePanes.v2` (`lib/panePersistence.ts:21,88,136`) | `Record<realm, { panes:[{workspace}], focused, direction, threads: Record<workspaceName, threadId> }>` | this is where "last chat per workspace" lives, keyed by workspace **name** (must be rewritten on rename) and realm string; whole blob is read-modify-written on each change; cast from `unknown` with no schema check (`:90`) | typed per-daemon view-state store keyed by stable workspace id |
| `archductor.workspaceTabs.v1` (`lib/panePersistence.ts:23,98`) | legacy `{groups:[{tabs,active}], focused, direction, threads}` | migration-only read path | do not port; one-time import at most |
| `archductor.update.dismissed.v1` (`store/update.ts:17`) | bare version string | not chat; listed for completeness | fold into settings |
| `archductor.terminalDock.expanded` (`pages/TerminalDock.tsx:21,244-249`) | `"1"` / `"0"` | unversioned, boolean-as-string | fold into settings |
| persisted widths (`lib/persistedWidth.ts:10,20`) | number-as-string under caller-supplied keys | keys scattered at call sites | fold into layout state |
- Not persisted at all but arguably should be (in-memory maps that vanish on restart): composer drafts keyed `"${realm}:${threadId}"` (`lib/composerDrafts.ts:10-15`), scroll anchors (`Timeline.tsx:77`), projection limits (`store/reducer.ts:127`), new-chat context picks (`store/newChatContext.ts`).

Stringly-typed protocol fields the chat code interprets by hand
- `render_class: string` compared against literals in at least seven files with no shared enum (`lib/chatFormat.ts:9,14-31,108-109,166,418-426,438`, `lib/timeline.ts:8,35,69,77,158`, `lib/chatBusy.ts:15,44,50`, `lib/virtualRows.ts:39-48`, `lib/messageRail.ts:50`, `pages/chat/TimelineItem.tsx:38-39,84-92,277-307`, `store/chat.ts:82`). The client also invents a class the daemon never sends (`"delegation_card"`, `TimelineItem.tsx:81`). Fix: one closed enum with an explicit `Unknown` arm.
- `status` / `stream_state` / `runtime_state` / thread `status` / phase `kind` as free strings: `"running"|"failed"|"pending"|"complete"`, `"streaming"|"complete"`, `"running"|"streaming"|"tool_running"|"waiting_for_input"|"interrupted"|"failed"|"exited"|"archived"|"idle"|"starting"` (`lib/chatGeneration.ts:58-73`, `pages/chat/ChatTabs.tsx:21`, `store/reducer.ts:370-371,433`, `store/threads.ts:37,78`). `ChatGenerationInput.phase` is typed `{ kind: string }` (`lib/chatGeneration.ts:19`) even though a proper union exists (`store/chat.ts:21-26`).
- Approval mode: wire values `"default"` (= ask) and `"bypassPermissions"` (`pages/chat/approvalMode.ts:11-12`), read back as "any non-null string means on" (`store/chat.ts:145`). Fix: `enum ApprovalMode { Ask, Bypass }`.
- Provider identity: free strings matched by substring — `key.includes("claude")`, fallback `"codex"` (`pages/chat/providerKind.ts:18-20`), `provider === "claude"` (`approvalMode.ts:20`), `provider !== "shell"` (`pages/ChatSurface.tsx:50,126,192`). Model/provider select value is `"${provider}:${model}"` (`lib/models.ts:100-102`). Models and labels are a generated table compiled into the client (`lib/models.ts:7-33,67-79`) while providers come from the daemon (`store/providers.ts`).
- Information smuggled through display strings and recovered by regex:
  - card `title` → verb/chip via first-word heuristics, including "capitalised or contains `_` means tool name" (`lib/chatFormat.ts:82-84,143-163`), `item.title === "Asked subagent"` as a type test (`:124`), `["Agent","Task","Subagent"]` prefixes (`:445`), and a ~200-line shell tokenizer to decide read-only (`:169-388`). Fix: daemon sends `{tool, verb, target, read_only}`.
  - user message body → file chips by `{name.ext}` regex with a hardcoded extension list, duplicated in two regexes that already differ (`lib/composerDocument.ts:24-25` vs `lib/markdown.ts:74-75`); chip path then *guessed* from the filename shape `-<8 hex>.<ext>` or a unique basename match (`lib/fileChip.ts:137-169`). Fix: messages carry structured attachment refs.
  - `[Archductor watch]` digests parsed from prose with `CHANGE_LINE` and English phrase matching for tone (`lib/archductorWatch.ts:34-42,56-58`). Fix: structured event payload.
  - hidden blocks stripped by tag-name regex at render time (`lib/chatFormat.ts:393-409`), subagent report framing by English marker `"The report follows:"` (`:474`).
  - plan de-duplication by exact body-text equality (`lib/timeline.ts:36`); optimistic-message retirement by content-equality counting (`store/chat.ts:327-355`). Fix: ids.
  - permission error detection `message.includes("Full Disk Access")` (`components/PermissionCard.tsx:20-22`).
- Events are untyped at the use site: 20 `event as { … }` casts in one switch (`store/reducer.ts:331-523`), plus `(snap as { snapshot: ChatSnapshot })` (`:80`). Cross-component signalling uses stringly `window` CustomEvents (`"archductor:new-chat"`, `"archductor:close-active-chat"`, `pages/ChatSurface.tsx:222-223`, `App.tsx:258,375`).
- Ids overloaded as state: negative message id = optimistic, built from `-(Date.now()*1000 + seq)` (`pages/chat/Composer.tsx:176`), and `m.id < 0` then decides `status`/`stream_state` (`store/chat.ts:86-87`). Timestamps typed `string` but are epoch seconds (`ClosedChatsMenu.tsx:219`); `summary.updated_at` is shown raw in a tooltip (`pages/chat/NewChatIntro.tsx:124`).
- Scattered tunables with no single config: 2000/2000 (`lib/timeline.ts:114,117`), 50/50 (`:138,141`), 1200 (`Timeline.tsx:61`), 80 (`lib/chatScroll.ts:1`), 8 and 64 (`Timeline.tsx:76,78`), 4/6/140 (`lib/messageRail.ts:23,26,35`), 2000 chars declared *inside* the component body (`Composer.tsx:212`), 25 MiB (`lib/pasteAttachments.ts:7`), 2 MiB (`pages/chat/ChatImages.tsx:15`), 1000 and 8 inline (`Composer.tsx:113,117`), 400 tokens (`lib/wordDiff.ts:14`), 30000 (`lib/chatSearch.ts:37`), 32 hops (`:90`).

### (c) Inconsistent UI copy (exact strings)

Capitalization (target: sentence case)
- Title Case / ampersand outlier: `"Approve & build"` (`pages/chat/Interactions.tsx:270`) is fine in case but is the only `&` in the surface; `"Proposed plan"`, `"Open plan"` are sentence case — keep those.
- CSS-forced uppercase: the queue heading `"Queued"` (`composer/ComposerParts.tsx:50`, `text-transform: uppercase` at `styles/layout/07-chat.css:633`) and the interaction kind label (`styles/layout/22-attachments.css:21`). Decide on one treatment and do it in the string, not the stylesheet.
- Fallback tab label `"Chat 1"` vs the placeholder title sent to the daemon `"New chat"` (`lib/chatTabLabel.ts:8`, `pages/ChatSurface.tsx:164`) — the client then has to special-case its own placeholder string to hide it.

Same thing, different words
- Stopping a turn: button title `"Interrupt"` (`ComposerParts.tsx:184`), class `chat-stop-btn`, code comment "Stop the active turn", shortcut docs "steer". Pick one user-facing verb (suggest "Stop").
- Immediate send: `"Send now"` (queue row, `ComposerParts.tsx:72`), `"Send immediately"` (shortcut label, `lib/shortcuts.ts:138`), "steer" in aliases; plain send is `"Send"`.
- Permission verbs: buttons `"Allow"` / `"Allow for session"` / `"Deny"` (`Interactions.tsx:215-225`) but the toggle is `"Ask"` with titles `"Asking before each tool call"` / `"Running tools without asking"` (`Composer.tsx:752-757`), and plans use `"Approve"`. Allow vs approve should be one word.
- Reopening: `"Restore closed chat"`, `"Could not restore …"` (`ClosedChatsMenu.tsx:171-172,159`) vs RPC/"reopen" and menu text `"No closed chats"`; fine if "restore" is used everywhere user-facing — the fork toast says `"Forked to a new chat"` while the menu says `"Fork to new tab"` (`pages/chat/MessageActions.tsx:22,52`): chat vs tab for the same object. Also `"New chat tab"` / `"Close active chat tab"` (`lib/shortcuts.ts:107-108`) vs `"New chat"` / `"Close chat"` on the buttons.
- Earlier history: `"Show earlier messages (N)"` (`Timeline.tsx:718`) vs `"Show earlier actions (N)"` (`TimelineItem.tsx:203`) — consistent pattern, keep; but the loader says `"Generating"` while the thread tooltip shows raw status words like `running` (`ChatTabs.tsx:41`).
- Agent naming: `"Restart agent"` (`ComposerParts.tsx:26`), `"The agent could not be reached."` (`Composer.tsx:62`), `"Agent and model"` (`:712`), verb `"Subagent"`, provider label `"Claude Code"` vs model labels `"Claude Fable 5.1"` (`lib/models.ts:46,68`).

Developer jargon / raw values shown to users
- Interaction banner prints the wire enum with underscores swapped for spaces: `props.rec.kind.replace(/_/g, " ")` → "user question", "permission…" (`Interactions.tsx:30`).
- Tab tooltip `"{label} · {provider} · {status || "ready"}"` exposes provider keys (`codex`, `claude`) and daemon status strings (`ChatTabs.tsx:41`); closed-chat rows and transcript chip tooltips do the same with `thread.provider` and a raw `updated_at` (`ClosedChatsMenu.tsx:217`, `NewChatIntro.tsx:124`).
- `"unexpected reply: ${res.type}"` (`ClosedChatsMenu.tsx:125`), `"the daemon refused"` (`:150`), `"Unexpected response"` (`ChatImages.tsx:32`), `"Could not stop the session: unexpected response."` (`lib/sessionKill.ts:16`), `"pid …"` lists (`:20`).
- Paths in copy: `"No plans saved in .context/plans/ yet."` (`NewChatIntro.tsx:147`).
- Image alt text `"{media_type} the agent read"` → e.g. "image/png the agent read" (`ChatImages.tsx:70`).
- Daemon error messages are passed straight into the composer banner and toasts (`Composer.tsx:59-63,307,340`, `MessageActions.tsx:57`).
- Glyphs as labels: `+` / `−` expander (`TimelineItem.tsx:160`), `↑` `↓` `✕` in the find bar (`pages/chat/FindInChat.tsx:71,80,83`), `"Allow access ↗"` (`PermissionCard.tsx:126`), `🖼` emoji in image chips (`lib/markdown.ts:40`) — while everything else uses the icon set.
- Ellipsis style is consistent (`…`), but punctuation is not: `"Could not paste {x}."` ends with a period, `"Fork failed: {msg}"` and `"Image unavailable: {msg}"` do not; `"Loading…"` doubles as the idle fallback of the closed-chats menu (`ClosedChatsMenu.tsx:191`).
- Tooltip that describes state on a button that performs an action: `"Planning — approve a plan to start building"`, `"Fast mode off"` (`Composer.tsx:731,741`); and the expander's title stays `"Show details"` when it is open and would hide them (`TimelineItem.tsx:155`).

### (d) Duplication, god-files, dead code, TODOs

Duplicated logic
- Basename-of-path written three times: `fileNameFromPath` (`lib/chatAttachments.ts:1-3`), `fileNameFromMention` (`pages/chat/Composer.tsx:266-268`), inline in `lib/fileChip.ts:166`; plus `/`-only variants in `lib/chatFormat.ts:105,384`, `lib/highlight.ts:66`, `lib/filePreview.ts:15`, `lib/markdown.ts:38`.
- `escapeHtml` exists in `lib/highlight.ts:57-62` and is re-implemented inline in `lib/ansi.ts:12-15`.
- Two file-marker regexes that must agree and already do not (see b).
- `isCommandCard` (`lib/chatFormat.ts:165-167`) and `isTerminalCard` (`:421-427`) are the same predicate; the same three classes are listed a third time in `eventIcon` (`pages/chat/TimelineItem.tsx:84`). `isInlineRowClass` (`TimelineItem.tsx:38-40`) is the negation of `TEXT_CLASSES` (`chatFormat.ts:9`).
- Portalled popup (anchor rect, fixed position, outside-pointerdown + Escape dismissal) copy-pasted between `pages/chat/ClosedChatsMenu.tsx:69-99` and `components/CompactSelect.tsx:42-61,113-132`.
- File-mention and skill-mention key handling are two near-identical blocks (`Composer.tsx:498-520` and `:521-543`) even though `MentionMenu` was made generic to stop exactly that drift; they already differ (skill requires options to exist before swallowing keys, file does not).
- Send paths `queueSend` / `steerSend` / `sendPlanRevision` / `steerQueued` each repeat snapshot-clear-send-restore (`Composer.tsx:370-433,477-495,622-634`).
- `pendingPlan` derived twice (`Timeline.tsx:118-121`, `Composer.tsx:578-581`); `workspaceFiles` resource created in both (`Timeline.tsx:112`, `Composer.tsx:107`); the "filter out shell threads" expression three times (`ChatSurface.tsx:50,126,192`).
- Anchor capture written twice with slightly different clamping (`readViewAnchor` `Timeline.tsx:282-290`, `captureAnchor` `:319-332`); tab markup duplicated between `ThreadTab` and `FileTab` (`pages/chat/ChatTabs.tsx:28-40,70-82`).
- Two coalescing layers for the same pull: the 250 ms coalescer (`lib/refreshCoalescer.ts`) and the hand-rolled in-flight/pending sets (`store/reducer.ts:43-53`), plus a third pattern in `lib/serialRefresh.ts`.
- `RAIL_MIN_TICK_GAP_PX` kept as an alias "so callers outside this file still build" (`lib/messageRail.ts:37-38`).

God-files
- `pages/chat/Timeline.tsx` (771 lines) is one component owning virtualization, scroll anchoring, follow-bottom, thread-switch restore, message rail state and find-in-chat, sharing ~10 mutable `let`s (`followBottom`, `pendingAnchor`, `lastAnchor`, `viewAnchor`, `origin`, `gap`, `rangeFrame`, `rangePin`, `lastScrollTop`, `expansionStalled`, `lastFetchedCount`; note `expansionStalled` is read at `:603` before its declaration at `:604`).
- `pages/chat/Composer.tsx` (775 lines): document state, two mention systems, paste/upload, four send paths, model/effort/fast/plan/approval controls, plan review.
- `lib/chatFormat.ts` (481 lines) mixes render-class tables, a shell/sed parser, metadata stripping and subagent framing.
- `store/reducer.ts` (532 lines): notifications, chat refresh, inventory refresh and the whole event switch.

Dead or misleading code
- CSS classes with no element that uses them (grepped across all `.ts/.tsx`): `chat-working-indicator`, `chat-queued-row` (`styles/theme/28-chat-timeline.css:7,27`), `chat-status-hint`, `chat-skill-item`, `ws-chat-tab-spinner`, `ws-chat-tab-meta` (`styles/layout/07-chat.css:79,90,556,590`), `chat-placeholder`, `chat-input-scroll`, `chat-footer-toggle` (`styles/theme/30-chat-composer.css:66,70,87`), `chat-agent-select` (`styles/final/01-chat-tabs.css:188`), `chat-repo-label` (`styles/theme/34-refinements.css:67`); `.chat-input-view::placeholder` on a contenteditable (`styles/charcoal/04-chat.css:24`).
- Unreachable behavior: `chat-stream-active` styling for agent text (rows are filtered until complete, §11.1); entrance-animation selector `.chat-messages > .chat-agent-text` (`styles/motion/02-loader.css:147`) can never match because the direct child is `.chat-agent-turn` (`TimelineItem.tsx:291`), so agent rows never rise in while other rows do.
- Unused results/params/exports: find snippets (`lib/chatSearch.ts:26,57-61,108`); `_total` in `railTicks` (`lib/messageRail.ts:83`) and the `total` prop feeding it; `position` argument of `onJump` (`MessageRail.tsx:26,76` vs `Timeline.tsx:580`); `RichInputApi.focus` / `isEmpty` (`components/RichInput.tsx:166,174`); `fromVisible` (`lib/composerDocument.ts:60`); `isWatchMessage` (`lib/archductorWatch.ts:44`); `chatStore.setMessages` / `setQueue` (`store/chat.ts:158,183`); phases `creating` and `draining` are never set (`store/chat.ts:23,25`). All of these were confirmed by a repo-wide grep of non-test `.ts/.tsx` under `desktop/src`; `slice.planPath` is stored but the plan card reads `rec.plan_path` instead.
- Stale comments that describe a design that no longer exists: `CHAT_RETAINED_ITEMS` (referenced at `lib/messageRail.ts:10`, `styles/layout/07-chat.css:268`, defined nowhere); "GTK parity" / `session_surface.rs` ports (`lib/chatFormat.ts:3-5`, `TimelineItem.tsx:96`); "textarea would blur" (`ComposerParts.tsx:116`); the rail doc saying unloaded messages are "fetched and scrolled to" (`MessageRail.tsx:14-15`); `store/reducer.ts:528-529` default-case comment listing events that are handled above; duplicated doc comments (`RichInput.tsx:13-14`, `ComposerParts.tsx:131-138`, `NewChatIntro.tsx:20-25`, `Interactions.tsx:15-20`).
- Mis-indented JSX that hides structure (`TimelineItem.tsx:56-73`, `ChatSurface.tsx:234-261`).
- TODO/FIXME/HACK markers: none in the files read (grepped).

### (e) Accessibility gaps

- Composer input: `role="textbox"` + `aria-multiline` but **no accessible name** (placeholder is a CSS `::before`, invisible to AT) (`components/RichInput.tsx:179-185`). Mention menus are `role="listbox"` siblings with no `aria-controls` / `aria-activedescendant` / `aria-expanded` link from the textbox, so the active option is never announced (`ComposerParts.tsx:107-114`).
- Icon-only buttons with only `title`, no `aria-label`: new chat (`ChatSurface.tsx:272-279`), tab close (`ChatTabs.tsx:55-64,87-96`), send / interrupt (`ComposerParts.tsx:172-186`), queue row actions (`:56-84`), error dismiss (`:28-34`). The closed-chats trigger does it right (`ClosedChatsMenu.tsx:171`).
- Chat tabs are `div role="button"` with a nested `<button>` (interactive inside interactive), no `tablist`/`tab`/`aria-selected`, no arrow-key movement between tabs; state dots and the queue count have no text alternative ("finished", "needs input", "3 queued") (`ChatTabs.tsx:28-54`).
- Toggles (Fast / Plan / Ask) have no `aria-pressed`; state is only a class and a tooltip (`ComposerParts.tsx:199-209`). Question options do set `aria-pressed` (`Interactions.tsx:153`).
- Inline cards: the expander is the only focus target, labelled just "+"/"−" with no `aria-expanded` and no accessible name tying it to the card ("Ran ls"); it is `disabled` (unfocusable) when there is no body (`TimelineItem.tsx:153-162`). Status is color + a spinner with a `title` only; "failed" is color only (`:146-150,177-179`).
- Timeline: scroller has no role/label (`log`/`feed`), no live region for new messages, and virtualization removes off-screen rows from the accessibility tree and from native find; user and assistant rows carry no "You"/"Agent" labelling (`Timeline.tsx:708-709`, `TimelineItem.tsx:57-59,291-297`). Only the loader is announced (`DotGridLoader.tsx:22`).
- File chips are `<span>`s made clickable by a parent `onClick`: not focusable, no role, no keyboard activation, in both the transcript and the composer (`TimelineItem.tsx:63-66`, `RichInput.tsx:188-193`, `lib/fileChip.ts:77-84`).
- Queue row actions are `opacity: 0` until hover/focus-within (`styles/theme/30-chat-composer.css:35-42`) — invisible on touch and to low-vision users until focused; queued text is single-line ellipsised with no way to read the rest.
- Interaction banner: no `role="alert"`/`alertdialog`, focus is not moved to it when it appears, and its arrow/digit shortcuts only work once focus is already inside (`Interactions.tsx:28,103-120`); permission buttons have no shortcuts at all. The "Type your own…" field has a placeholder but no label (`:173-175`).
- Closed-chats menu: `role="menu"`/`menuitem` but focus is not moved into it on open, no arrow-key navigation, focus not returned to the trigger on close (`ClosedChatsMenu.tsx:179-224`). CompactSelect moves a visual cursor but keeps DOM focus on the trigger without `aria-activedescendant` (`components/CompactSelect.tsx:136-186`).
- Find bar: match changes are announced (`aria-live`) but the match itself is only an outline on a row — nothing moves focus or announces the matched text; glyph buttons do have `aria-label`s (`FindInChat.tsx:60-84`).
- Message rail: ticks are `pointer-events: none` 2px buttons (mouse goes through the strip, fine) but the hover preview is `aria-hidden`, so keyboard users get the text only via `aria-label` (`MessageRail.tsx:124-153`); focus ring width is set but the tick is 2px tall.
- Images: `<img role="button" tabIndex=0>` with an `alt` that is a MIME type and an `aria-label` that replaces it ("Click to enlarge") (`ChatImages.tsx:66-74`). Markdown images become a chip with an emoji and no role (`lib/markdown.ts:40`).
- Diff: line numbers and +/- signs are CSS `content: attr()` only, so added/removed is conveyed by color alone to AT and in copied text (`components/Diff.tsx:46-51`).
- Watch card: tone dots are color-only spans; "waiting"/"failed"/"finished" is only in the sentence text (`pages/chat/WatchCard.tsx:29,45`).
- Keyboard reach: global shortcuts are dead while a text field is focused (§11.6), so from the composer there is no key to open find, start a new chat, or reach the timeline; there is no key to scroll the transcript or jump to the latest message; Fork is the only message-level action and is reachable only by tabbing through the transcript.
- Reduced motion is handled for the dot loader only by explicit rule (`styles/motion/02-loader.css:42-47`); the scroller's `scroll-behavior: smooth` (`styles/motion/04-surfaces.css:295-297`) and the streaming sweep rely on a global override in `styles/motion/99-reduced.css`, which I did not read.
