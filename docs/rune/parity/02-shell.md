> Appendix to [`../PARITY.md`](../PARITY.md). Detailed reading notes from the Electron source at commit `cc21181`, produced by reading every listed file. Nothing here was verified by running the app. Line numbers drift; re-check against the file before relying on one.

# 02 — App shell parity inventory (Electron + SolidJS `desktop/`)

All paths relative to `desktop/src/` unless prefixed. Citations are `file:line`.
"RPC" = a `send({type: …})` request to the archcar daemon via the preload bridge; "IPC" = Electron main-process call (not a daemon RPC).

---

## 1. App root

### 1.1 Boot / mount order
- `index.tsx:1-13` — imports `styles/theme.css`, `styles/base.css`, then `styles/motion.css` (last on purpose: reduced-motion overrides must win), renders `<App/>` into `#root` (throws `missing #root` if absent).
- `App.tsx:433-471` — tree, in order:
  1. `<WindowControls/>` only when `!navigator.userAgent.includes("Mac")` (`App.tsx:435-437`).
  2. `.window-content` → `<Sidebar>` (hidden entirely while `nav.activePage()==="settings"`, since Settings brings its own left rail, `App.tsx:439-455`), a floating "reopen sidebar" icon button when collapsed (`.reopen-sidebar`, absolute `left:8px; top:60px`, `styles/layout/04-page.css:29-33`; icon `panel-right`; carries `data-shortcut` for toggle-sidebar), then `<PageStack/>`.
  3. Global overlay hosts, always mounted: `<Dialogs/>`, `<SetupModal/>`, `<Toasts/>`, `<ContextMenu/>`, `<CommandPalette/>`, `<KeyboardHints/>`, `<ShortcutsHelp/>`, `<MetricsOverlay/>` (`App.tsx:458-469`).

### 1.2 Page routing
- No URL router. `nav.activePage` signal, type `AppPage = dashboard | workspace | history | settings | achievements | attention | review | archductor` (`store/nav.ts:25-34`); initial page `dashboard` (`nav.ts:37`).
- `pages/index.tsx:18-45` `PageStack` — `.content-area` with one `<Show>` per page; **only the active page is mounted** (others unmounted → their state is lost unless in a store). `workspace` and `review` both mount `WorkspacePage` → `WorkspacePanes` (`index.tsx:28-30`). Nothing in the shell files ever sets page `review` (legacy value; only checked in `nav.commitPanes`, `nav.ts:190`).
- Nav history: in-memory back/forward stacks of `{selectedWorkspace, activePage, selectedArchductor}` (`nav.ts:143-167`). `pushHistory` on `selectWorkspace`, `goToPage`, `goToDashboard`, `selectArchductor`, `openWorkspaceInSplit`, `openWorkspaceInPane`; pushing clears forward. `back()/forward()` re-apply an entry: re-open the workspace into the focused pane (or focus the pane that has it), restore remembered chat thread, set archductor + page (`nav.ts:195-203, 461-477`). `canBack/canForward` signals drive the sidebar arrows' disabled state. No-op guards: `selectWorkspace` when same ws and already on workspace page (`nav.ts:281`), `goToPage` same page (`nav.ts:292`), `goToDashboard` when already dashboard with no selection (`nav.ts:298`) — note `goToDashboard` also clears `selectedWorkspace` (but not the panes), `goToPage("dashboard")` does not.
- When the last pane empties while on `workspace`/`review`, page falls back to `dashboard` (`nav.ts:185-193`).
- Other nav signals: `selectedChatThread`, `selectedArchductor`, `archductorThread` (reported by the Archductor page), `windowFocused`, `chatSurfaceShowsChat` (false while a file/commit view covers the chat) (`nav.ts:36-47`); helpers `chatThreadInView`, `chatThreadFocused` used for unread/sound logic (`nav.ts:352-377`).

### 1.3 Global effects/listeners in App
- **Appearance classes on `<body>`** (`App.tsx:121-132`): `lc-theme-dark|light`, `lc-accent-{champagne,ivory,sage,steel,mauve}`, `lc-density-{compact,comfortable}` (density `cozy` = neither class). Skipped once `appearanceStore.state.loaded` (daemon-stored appearance takes over; applied by `appearanceStore`).
- **App update offer** (`App.tsx:141-154`): effect reads `updateStore.ready()`, `workspacesStore.loaded()` and every row's `activeSessions`/`runRunning`, then `updateStore.evaluate()` — an update is only offered once every agent is idle. `updateStore.start()` on mount.
- **Store start** (`App.tsx:156-168`): `startStore()` then `setupStore.check()`, `providersStore.load()`, `actions.finishBundledDaemonUpdate()` (all failures swallowed).
- **External link handler** (`App.tsx:173-184`): `installExternalLinkHandler(document, …)`; http links → `openExternal(url)` (IPC); file links resolving inside the active workspace path → `openFileInCenter(ws.name, path)` (opens the file tab in the chat surface, after `actions.revealPanel("chat")`, `pages/openFileBridge.ts:31-38`).
- **Global keydown** (`App.tsx:238-431`) — see §6.
- `startStore()` (`store/index.ts:108-171`), idempotent/shared promise, cleared on failure so it can retry:
  - wires `onWindowFocus` (IPC): sets `nav.windowFocused`; on focus gain → `refreshInventory()`, `archductorsStore.refresh()`, `gitRevisionStore.bumpAll()`, `resyncOpenChats()` (`index.ts:112-125`).
  - wires `onEventsReconnected`: same four refreshes (`index.ts:127-132`).
  - `connectEvents(applyEvent)` → daemon event stream into reducer (§11).
  - `appearanceStore.refresh()`, `clientsStore.ensureLoaded()` (quiet), `refreshInventory()`.
  - `refreshInventory` (`index.ts:59-76`): RPC `get_inventory_snapshot` → `inventory_snapshot{repositories, workspaces, chat_threads}`; fallback: `list_workspaces` + `list_repositories` then `threadsStore.refreshMany(non-archived workspaces)`.
  - Pane restore: if no pane has a workspace → `restoreTabsForActiveDaemon()` when inventory OK and loaded, else `nav.deferTabRestore()`; otherwise `nav.setTabRealm(tabRealmKey())` (`index.ts:152-160`).
  - finally `layoutPresetsStore.load(repository, selected)`.
  - `resyncOpenChats` (`index.ts:88-94`): `loadThread(id)` for every chat slice that is in a workspace tab list or has a session.

### 1.4 Window chrome / titlebar / drag regions
- `desktop/electron/main.ts:230-262`: BrowserWindow 1280×800, **minWidth 900, minHeight 600**, backgroundColor `#191919`, `frame: darwin only`, `titleBarStyle: hiddenInset` on macOS (native traffic lights inset over the sidebar's top-left), frameless on Linux/Windows; `show:false` until `ready-to-show`; `backgroundThrottling:false` (timers must keep running while hidden). `setWindowOpenHandler` denies all new windows and opens external targets in the browser; `will-navigate` blocked except app-shell navigation.
- Drag regions (`-webkit-app-region: drag`): `.drag-region` class (`styles/layout/02-chrome.css:37-39`) applied to `.sidebar-chrome` (52px band, `styles/layout/03-sidebar.css:7-14`, `Sidebar.tsx:630`); `.ws-topbar` (46px, `styles/layout/14-topbar.css:3-13`) with its buttons `no-drag`. Settings shell has its own drag area (`styles/theme/38-settings-shell.css:23`).
- The left third of `.sidebar-chrome` is a spacer left clear for the traffic lights / custom controls (`Sidebar.tsx:631-634`).

### 1.5 Window controls per platform
- macOS: native traffic lights only; `WindowControls` not rendered.
- Linux/Windows: `components/WindowControls.tsx:5-20` — `.window-controls` fixed **top-left**, height 52px, z-index 100, no-drag; three 46×32 text-glyph buttons: Minimize `─`, Maximize `▢` (toggleMaximize), Close `✕` (hover red `#b91c1c`) (`styles/layout/02-chrome.css:3-36`). Calls IPC `window.minimize / toggleMaximize / close` (`bridge/client.ts:73,241`). No double-click-titlebar handling in renderer, no maximized-state glyph swap.

### 1.6 MetricsOverlay (dev)
- `components/MetricsOverlay.tsx`, `store/metrics.ts` — shown only when `VITE_UPDATE_METRICS==="1"`; lists `key: count` for every store mutation key recorded via `recordUpdate`. Dev-only; parity optional.

---

## 2. Sidebar (`components/Sidebar.tsx`)

### 2.1 Container, collapse, resize
- `<aside class="sidebar" data-focus-target="sidebar-search" tabIndex=-1>` (`Sidebar.tsx:621-629`). Width from `createPersistedWidth("sidebar.width", 280, 220, 420)` → localStorage key **`sidebar.width`** (plain number string; clamped on read and write; `lib/persistedWidth.ts`). Applied as `width` + `flex-basis` so CSS can still shrink it; CSS: `min-width:220px; max-width:min(420px,30vw)` (`styles/layout/02-chrome.css:45-58`).
- Collapsed: `.sidebar.collapsed {width:0; min-width:0; overflow:hidden; border-right:none}` (`styles/layout/03-sidebar.css:1-6`) — still mounted. Collapsed state is `prefsStore.state.sidebarCollapsed` persisted in `archductor.prefs.v1` (`App.tsx:102-109`, `store/prefs.ts:221-224`). Toggle: sidebar "Hide sidebar" button (icon `panel-left`), the floating reopen button, shortcut `toggle-sidebar` (mod+B), `focus-search` shortcut force-expands.
- Resize handle on right edge when not collapsed (`Sidebar.tsx:768-790`): `ResizeHandle edge="right" min=220 max=panelDragMax({viewportWidth, hardMax:420, panelMin:220})` = `max(220, min(420, innerWidth − 360))` (`lib/panelWidths.ts:28-38`; CENTER_MIN 360).
  - `components/ResizeHandle.tsx:76-137`: 8px-wide strip overhanging the edge by 4px, 2px accent line on hover/drag (`styles/layout/02-chrome.css:61-119`); pointer drag (no threshold) with window-level `pointermove/up`; body gets `resizing-col` (col-resize cursor, user-select none). Keyboard: `role="separator"`, `tabIndex=0`, aria-valuemin/max/now, `aria-label "Resize panel"`; ArrowRight/Left ±10px (Shift ±40px), Home=min, End=max (`lib/resizeHandle.ts:5-24`). **Double-click**: right-edge handle snaps to **min** (other edges snap to max) (`ResizeHandle.tsx:134`).

### 2.2 Top chrome row (`Sidebar.tsx:630-656`)
- Spacer, **Back** (icon `arrow-left`, disabled when `!nav.canBack()`, title "Back"), **Forward** (`arrow-right`, title "Forward"), **Hide sidebar** (`panel-left`). Each has `data-shortcut` = current binding label (nav-back / nav-forward / toggle-sidebar).

### 2.3 Client switcher (`components/ClientSwitcher.tsx`)
- On mount: `clientsStore.refresh()` (IPC `clientsList`) and `clientsStore.discoverTailscale()` (IPC `clientsDiscoverTailscale`, quiet) (`ClientSwitcher.tsx:14-18`).
- Button: tinted badge tile with icon `monitor` (local) or `cloud` (remote; class `client-switcher-badge-remote`), label = `clientsStore.activeLabel()` ("This machine" / client label / env address), chevron-down; when pinned by env (`ARCHDUCTOR_ARCHCAR_REMOTE`) shows a lock-ish dot (`title "Pinned by environment"`) instead of chevron, `aria-disabled`, click does nothing. `disabled` while `clientsStore.state.busy`. aria-labels at `ClientSwitcher.tsx:90-94`.
- Click (or Enter/Space) opens the global context menu at cursor / under the button and re-runs Tailscale discovery (`:95-106`). Items (`:20-52`):
  - "✓ This machine"/"This machine" (icon monitor) → `clientsStore.activate(null)`
  - one per saved client "✓ <label>" (icon cloud) → `activate(id)`
  - one per unsaved Tailscale peer: `Connect <host> (Tailscale[, needs token])` → `connectSuggestion(peer)`: needs_token → opens Add-client dialog prefilled `{address: suggested_address, label: host_name}`; else `clientsStore.add(...)` and toast `Connected to <host> over Tailscale SSH`.
  - "Add client…" (plus) → dialog `add-client`
  - "Manage clients…" (settings) → `nav.goToPage("settings")`
- Hover/focus peek (PeekCard, §2.9): eyebrow "Current client", label, facts Connection (`envAddress`/"pinned by environment"/client address/"local daemon"), Scope ("This device"/"Remote machine"), and "Pinned by ARCHDUCTOR_ARCHCAR_REMOTE" when pinned.
- Switching semantics (`store/clients.ts`): `activate` remembers current workspace per client (in-memory map), `nav.deferTabRestore({daemonSwitch:true})`, IPC `clientsActivate`, then `resync()`: bump daemon epoch (drops in-flight old-daemon responses), reset achievements/attention/archductors stores, `actions.refreshInventory()`, `setupStore.check()`, `providersStore.load()`, restore panes for the new realm (fallback: last workspace seen on that client this session, else dashboard), `layoutPresetsStore.load`. Failure → error toast, restore pause cancelled. Realm key: `env:<addr>` | `client:<id>` | `local` (`clients.ts:63-66`).
- `.sidebar.collapsed .client-switcher` has a CSS rule (`styles/theme/05-client-switcher.css:126`).

### 2.4 Nav group (`Sidebar.tsx:660-687`)
- **Dashboard** (icon `layout-dashboard`, `goToPage("dashboard")`, data-shortcut goto-dashboard), **Attention** (`alert-circle`, `nav.goToAttention()`; no shortcut, no badge count in the sidebar), **History** (`history`, data-shortcut goto-history). `active` class when it is the active page.

### 2.5 Filter box (`Sidebar.tsx:461-481, 689-707`)
- `<label class="workspace-search">` icon `search`, input placeholder "Filter", aria-label "Filter Archductors and workspaces"; clear button (icon `x`, title "Clear filter") only when non-empty. Module-level signal → not persisted, survives sidebar re-mounts within a session.
- Matching: subsequence fuzzy (`lib/fuzzy.ts`) on workspace **name or branch**; Archductors on name. Filters rows only — project headers always stay; empty query matches all. Numbered slots/next-prev ignore the filter (`lib/sidebarWorkspaces.ts:39-41`).
- Note: the `focus-search` shortcut targets `[data-focus-target='sidebar-search']`, which is the `<aside>` itself (tabIndex −1), **not the input** — so mod+Shift+F focuses the sidebar container (label "Focus sidebar"), fallbacks `.sidebar-search`, `.sidebar-search-minimal` don't exist in this file (`App.tsx:350-353`).

### 2.6 Archductors section (`Sidebar.tsx:483-567, 709-719`)
- Header "Archductors" + `plus` button (title "New Archductor") → dialog `create-archductor`.
- Empty: "No Archductors yet" (only when the unfiltered list is empty; a filter that matches nothing shows an empty section).
- Row (`ArchductorRow`): button `.workspace-row-shell.arch-row`, classes `selected` (page is archductor and id matches), `arch-row-idle` (0 targets), `arch-row-paused`; `data-archductor-id`. Content: glyph icon `radar`; name (title = name); **needs-input indicator** (icon `alert`, title "A monitored chat needs you") when the Archductor's own thread or any watched workspace/chat has a pending interaction/awaitingInput (`ArchductorChips.tsx:38-49`); **working dot** (title "Working") while its own session is generating (`ArchductorChips.tsx:52-55`); watch count: `paused` text (title "Watch updates paused") | `—` (title "Not watching anything") | icon `eye` + N (title "Watching N").
- Click → `nav.selectArchductor(id)`. Right-click / ContextMenu key / Shift+F10 → archductor menu (§7).
- Data: `archductorsStore.list()` (refreshed at boot, on focus, on reconnect; RPCs in `store/archductors.ts`, outside this section's file list).

### 2.7 Workspaces section (`Sidebar.tsx:569-616, 721-741`)
- Header "Workspaces" + `plus` button (title "Add repository", data-shortcut add-project) → dialog `add-project`.
- Empty: "No repositories yet".
- One `ProjectGroup` per repository in `repositoriesStore.state.order` (daemon order; **no drag-reorder of repos or workspaces exists** — the only sidebar drag is dragging a workspace row onto a pane, §3).
- **Project row** (`.project-row`, `tabIndex=0`, not a button): avatar (IPC `repoAvatar({rootPath, remoteName})` → GitHub owner avatar `<img loading=lazy>`; fallback monogram = first letter uppercased, also on image error, `Sidebar.tsx:441-459`), repo name, `plus` button "New workspace" (data-shortcut new-workspace) → dialog `create-workspace {repository}`. Hover/focus → RepositoryPeek. Context menu → repo menu (§7). There is **no collapse/expand of project groups**.
- **Workspace rows**: `sidebarWorkspaceNames` (`lib/sidebarWorkspaces.ts:13-27`) — rows of that repository, `status !== "archived"`, matching the filter; **pinned first**, then daemon order (stable).
- A repository whose root is missing on disk stays visible so it can be removed (`store/index.ts:55-58`).

### 2.8 Workspace row (`Sidebar.tsx:340-437`)
- `<button class="workspace-row-shell">`, `selected` when it is the selected workspace and page ≠ archductor. `draggable` (HTML5 DnD; sets MIME `application/x-archductor-workspace` + `text/plain` = name, effectAllowed move; `lib/workspaceDrag.ts`). `data-shortcut` = binding for its numbered slot (first nine rows in flattened sidebar order → `switch-workspace-N`, `Sidebar.tsx:313-338`).
- Click → `nav.selectWorkspace(name)`. Right-click / ContextMenu key / Shift+F10 → workspace menu (§7). Hover (300 ms) / focus → WorkspacePeek.
- Left-to-right contents:
  1. **Leading state glyph**: if `workspaceAwaitingAcknowledgement(name)` (a chat finished and is unread) → live dot with title "A chat finished and is waiting to be read"; else **PR/git state icon** from `deriveWorkspacePrAction(workspacePrActionInput(row, undefined))` (sidebar passes no checks summary, so only inventory fields are used), class `workspace-git-state-<state>`, optional `workspace-git-state-motion-<spin|attention>`, tooltip `title[ · detail]`.
     | state | icon | title | motion |
     |---|---|---|---|
     | no-changes | circle-dashed | No changes | – |
     | no-pr | git-branch | No pull request yet | – |
     | uncommitted | circle-dot | Uncommitted changes | – |
     | unpushed | arrow-up-circle | Unpushed commits | – |
     | conflict | alert-circle | Merge conflicts | attention |
     | checks-running | loader-circle | Checks running | spin |
     | checks-failed | circle-x | Checks failing | attention |
     | checks-unknown | git-pull-request | No checks reported / Checks skipped / Checks inconclusive | – |
     | behind-base | arrow-down-circle | Behind base | – |
     | ready | circle-check | Checks passed | – |
     | merged | git-merge | #N merged | – |
     | closed | circle-slash | #N closed | – |
     Derivation order (`lib/workspacePrAction.ts:162-301`): no PR → changedFiles>0 ⇒ no-pr; ahead>0 ⇒ unpushed; additions/deletions>0 ⇒ no-pr; else no-changes. With PR → merged; closed; conflicts>0; changedFiles>0 ⇒ uncommitted; ahead>0 ⇒ unpushed; checks failed (`failing|failed|failure|error`); `pending|running|queued`; behind>0; not passed ⇒ checks-unknown; else ready. Detail tally ("11/20 passed, 1 failed, 8 running, N skipped"; skipped excluded from denominator) only for the check-ish states (`:133-146, 123-131`). Local check statuses `exited|stopped` are not verdicts (`:119`). Also defines the action button kind/label (`create|push|merge|view|none`; labels Create PR / Push / Merge / View / Resolve / Fix Checks / Review / Update) used by the PR bar, and `shouldSyncPullRequest` (`:102-115`).
  2. **Name**: `titleCaseWorkspace(name)` (split on `-`/`_`, capitalize, join with spaces; `lib/text.ts`), `title` = raw name.
  3. **Pinned indicator** (icon `arrow-up`, title "Pinned") when in `prefs.pinnedWorkspaces`.
  4. **Awaiting-input indicator** (icon `alert`, title "An agent is waiting for your answer") when `row.awaitingInput`.
  5. **Live indicator**: dot + count (count shown only when >1) when `activeSessions + (runRunning?1:0) > 0`; title e.g. "2 agent sessions and run script running" (`lib/workspaceStatus.ts:77-86`).
  6. **Diff stats** `+A -D` when additions or deletions > 0.
- `lib/workspaceStatus.ts` also exports `workspaceStatusKind` (archived > blocked > running > review > changes > idle), `STATUS_COLOR`/`STATUS_LABEL` and `dashboardTriageBadges` (agent / run / task / pr / changes / todo badges with labels) — used by the dashboard/history, not by the sidebar row.

### 2.9 Peeks (`components/PeekCard.tsx`, `components/SidebarPeek.tsx`)
- Generic hover card. Trigger props: `pointerenter` → open after **300 ms** (`props.delay ?? 300`); `pointerleave` → close immediately (the card is not hoverable — leaving the trigger closes it); `focus` → open immediately; `blur` → close; `Escape` while open → close + preventDefault. Trigger gets `aria-describedby=<id>`; card is `role="tooltip"` rendered in a Portal (`PeekCard.tsx:93-127`).
- Position (`:13-31`): prefers right of trigger with 10px gap, flips left when it doesn't fit (`peek-card-left` class), top aligned to trigger top, clamped to 10px viewport margin; recomputed on window resize and any (capturing) scroll while open.
- **WorkspacePeek**: eyebrow = repository; name + state pill ("Needs input" | "Archived" | "Active"); branch; facts: Changes "`N changed file(s)` +A −D", Agents "`N agent(s)`", Tasks "`N open[ · M blocked task(s)]`", Pull request "`PR #N · <state|open>`" or "None".
- **RepositoryPeek**: eyebrow "Project"; name; Default branch; Workspaces "`A active · T total`"; Remote; root path.
- Client switcher peek: §2.3.

### 2.10 Footer (`Sidebar.tsx:746-766`)
- Icon-only **Settings** (icon `settings`, title "Settings (<shortcut>)", aria-label "Settings", `active` on settings page, data-shortcut goto-settings) and **Achievements** (icon `trophy`).

### 2.11 Sidebar-triggered flows (helpers in `Sidebar.tsx:49-160`)
- `copyWorkspaceToThisMachine(name)`: `actions.importWorkspaceFromRemote({workspace, fromDaemon, threadId:"latest"})`; on `MissingLocalRepositoryError` → native folder picker titled "This machine has no clone of <repo>. Choose where to clone it" and retry with `cloneInto: <parent>/<repo>`; toast "Copied <name> to this machine as <new>".
- `transferWorkspaceTo(name, target)`: `actions.transferWorkspace({workspace, toClientId, toLabel, fromLabel, fromDaemon, force, cloneInto})`; missing repo on a remote target → error "<target> has no clone of <repo>; register one there first (archductor repo add), then transfer again"; on local target → folder picker; `LiveSourceSessionError` → confirm dialog "<name> has a running agent" / "<err> Stop it and move <name> to <target> anyway?" / button "Stop and move" → retry with `force:true`. Success toast "Moved <name> to <target> as <new>".
- All menu actions go through `runAction(label, promise)` → error toast "`<label> failed: <message>`".

---

## 3. Workspace panes / splits (there is no tab strip)

> `pages/WorkspaceTabs.tsx` is misnamed: it holds read-only/command panels (Todos, Checkpoints, Runtime/Processes, Timeline, Checks) and the Review button — see §4.7. The old workspace tab strip was removed; panes hold exactly one workspace (`lib/workspacePanes.ts:1-9`).

### 3.1 Model (`lib/workspacePanes.ts`)
- State `{panes: [{id, workspace|null}], focused, direction: "right"|"down"}`; **MAX_PANES = 2**; initial = one empty pane. A workspace is never in two panes at once.
- `openWorkspace(name)`: focus the pane already showing it, else replace the focused pane's workspace.
- `openWorkspaceIn(name, index)` (drop on a pane): if the name is in the other pane the two **swap**; focuses `index`; collapses an emptied pane.
- `splitWorkspace(name, direction)`: already 2 panes → focus its pane or load into the *non-focused* pane; focused pane empty or already showing it → just open and set direction; else append new pane and focus it.
- `closePane(index)`: with 1 pane → empties it (never removes); with 2 → removes; focus moves to pane 0 if the closed one was focused.
- `closeWorkspace(name)`, `renameWorkspace(from,to)`, `retainWorkspaces(keep)`.

### 3.2 View (`pages/WorkspacePanes.tsx`)
- `.ws-panes` flex row (or column with `ws-panes-down`); `.ws-pane` gets `ws-pane-focused`, `ws-pane-split`, `data-pane-index`. In a side-by-side split the **focused pane has flex-grow 1.7** vs 1 (extra width follows focus); stacked split is even; hairline border between panes (`styles/final/06-workspace-panes.css:5-38`). **No user-resizable divider between the two panes.**
- Empty pane: "Select a workspace from the sidebar." (`WorkspacePanes.tsx:104`).
- **Focus rule**: capture-phase `pointerdown` or `focusin` anywhere in a pane focuses it (`nav.focusPane`) — except targets inside `[data-pane-chrome]` (grip + close) (`:78-93`). Focused pane's workspace == `nav.selectedWorkspace`; its chat thread becomes the selected thread (per-workspace thread memory `threadByWorkspace`, `nav.ts:169-178, 321-350`).
- Each pane provides `PaneProvider` (`pages/paneContext.ts`): `index`, `focused`, `threadId` (live selection if focused, else remembered), `selectThread`. Outside a provider the defaults read the global nav.
- **Unfocused pane is "compact"** (`CommandCenter.tsx:104`): renders only the chat column (no inspector/terminal/layout tree), and its topbar hides LayoutControls and the right-panel toggle (`CommandCenter.tsx:64-88`, `WorkspaceWorkbench.tsx`, §4). Window-wide custom events (new chat, close chat, start review, open menu, toggle terminal) are answered only by the focused pane.
- **Pane chrome** (`pages/PaneChrome.tsx`), only when split, rendered last in the topbar actions so it stays anchored at the right edge: a **grip** (icon `grip-vertical`, title "Drag <Name> to the other pane", HTML5 draggable with the workspace name) and a **close** button (icon `x`, title "Close split", aria-label "Close <Name> pane") → `nav.closePane(index)`.
- **Drop zones** (`WorkspacePanes.tsx:25-70`): rendered over a pane only while a workspace drag is in flight (`draggingWorkspace()` signal, because `dataTransfer` can't be read during dragover) **and** the dragged name ≠ that pane's workspace. Zones: "Show Here" (whole pane, `inset:0`), plus — only for a lone pane that has a workspace — "Split Right" (right 30% width, top 70% of height) and "Split Down" (bottom 30% height, full width) layered above (`styles/final/06-workspace-panes.css:94-113`). Hover zone gets `is-over` (accent tint 14%, dashed outline, label becomes visible; 80 ms transition). Drop: `openWorkspaceInPane(name, index)` or `openWorkspaceInSplit(name, kind)`; `dropEffect="move"`. No drag threshold (native DnD).
- Sidebar context menu offers "Open in Split Right" / "Open in Split Down" / "Close" as keyboard-reachable equivalents (§7).
- **Inventory pruning** (`WorkspacePanes.tsx:124-150`): effect keyed on `name:status` of every workspace after first load — closes panes whose workspace is gone or archived. If a restore is still owed (`nav.awaitingTabRestore()`), it runs `restoreTabsForActiveDaemon()` instead and then re-selects whatever the user opened meanwhile.

### 3.3 Topbar per pane (`pages/CommandCenter.tsx:18-97`)
- `.ws-topbar` 46px, window-drag region. Breadcrumb: `titleCaseWorkspace(name)` `>` branch (or "branch loading").
- Actions: `<LayoutControls>` (focused pane only, §4.4); **Open menu button** (icon `external` + `chevron-down`, aria-label "Open workspace", title "Open", data-shortcut open-menu) → context menu anchored under the button with `openWithItems(root)` (lib/openWith.ts — one per installed editor/app) + "Open pull request" (icon `external`) when `prUrl`; root = `workspaceOpenRoot(row.path, repo.rootPath)`. Also opened by custom event `archductor:open-workspace-menu` (focused pane only). **Right-panel toggle** (focused pane only; icon `panel-left` when collapsed / `panel-right` when shown; label "Show right panel"/"Collapse right panel"; data-shortcut toggle-right-panel) → `layoutStore.toggleSidePanel()`. Then PaneChrome.
- CommandCenter effects: on focused pane's repository change → `layoutPresetsStore.load(repository, workspace)` unless already loaded for that repo (error toast "Could not load layouts: …"); on focused pane's workspace change → `layoutPresetsStore.applyForWorkspace(workspace)`; cleanup → `cancelPendingSave()` (`:109-134`).
- Root element `.ws-command-center.page-shell[data-focus-target="workspace-main"][tabIndex=-1]` is the target of the focus-workspace shortcut and of workspace-switch focus moves.

### 3.4 Persistence & restore (`lib/panePersistence.ts`, `store/nav.ts`)
- localStorage key **`archductor.workspacePanes.v2`**: `{ [realm]: { panes:[{workspace}], focused, direction, threads:{[workspace]: threadId} } }`. Realm = `local` | `client:<id>` | `env:<address>`; sentinel `__unassigned__` is never written (`nav.ts:59, 132-141`).
- Written on **every** pane/thread mutation (`persistTabs`), except while `awaitingTabRestore` (boot before inventory, or daemon switch in flight). `threads` only for currently open workspaces.
- Legacy key **`archductor.workspaceTabs.v1`** (`{groups:[{tabs, active}], focused, direction, threads}`) read once as migration: each group keeps only its active tab (`panePersistence.ts:106-131`).
- `materializePanes` validation (`:60-84`): drop non-string / duplicate / not-in-live-inventory names (`keep` = row exists and not archived), cap at 2, re-id panes, clamp `focused`, direction defaults `right`, threads kept only for surviving names with numeric ids. Nothing survives → empty single pane.
- `restoreWorkspacePanes(realm, keep)` (`nav.ts:437-453`): one batch — assign realm, clear the owed flag, load + commit panes, set selected thread from restored memory, and if a workspace is active switch to the `workspace` page (app reopens where it was closed).
- Realm bookkeeping (`nav.ts:65-123`): `tabRealmSession` object is replaced on a declared daemon switch (views keyed on it — the file editor — remount) but mutated in place on the one-time placeholder→real correction, at which point composer drafts, editor draft stash and registered listeners (prefs `presetByWorkspace`) migrate realm.
- `nav.renameWorkspace(from,to)` follows a server-side rename through panes, thread memory and selection (`nav.ts:414-423`).

---

## 4. Workbench layout system

One **shared** layout (module-level signals in `store/layout.ts`) drives the workbench of whichever pane is focused; it is not per-pane and not per-workspace in memory — per-workspace memory is "which preset id" only (§4.5).

### 4.1 Split tree (`lib/layout.ts`)
- `Layout = {version: 2, root}`; `LayoutLeaf {type:"leaf", id, panels: PanelId[], active: index, display: "tabs"|"compact", collapsed}`; `LayoutSplit {type:"split", id, direction: "row"|"column", children:[a,b], ratio}` (binary tree; `ratio` = first child's share) (`layout.ts:9-26, 118-121`). Node ids `n<seq>-<ms>` (`:31-34`).
- `displayFor(panel)`: panel kind `tab` → `tabs`, `strip`/`dock` → `compact` (no one-tab strip) (`:67-69`).
- Pure transforms: `removePanel` (prunes emptied leaves, collapses single-child splits; refuses to empty the tree) `:221-227`; `addPanel(panelId, leafId?)` — default host = leaf ranked by display `tabs` first, then most panels, later leaf wins ties (i.e. the inspector tab group, never the chat column); destination is un-collapsed; active tab unchanged (`:247-291`); `activatePanel` (adds if absent, un-collapses, selects) `:293-316`; `setCollapsed` (the last open leaf cannot be collapsed) `:318-334`; `setRatio` clamps to **[0.1, 0.9]** `:336-345`; `applyDrop(drop, panelId)` — `{kind:"tab", leafId, index}` reorder/move into a tab strip (no-op returns same reference; always un-collapses the target), or `{kind:"split", leafId, edge}` wraps the target leaf in a new split with a new single-panel leaf (ratio 0.5; left/right → row, top/bottom → column) (`:347-402`).
- `sanitizeLayout` (`:600-648`): non-v2/malformed → Code fallback (`replaced:true`); drops unknown panel ids (console.warn) and duplicate panels (first wins), prunes empties, clamps ratio to [0.1,0.9] and `active`; if no leaf is open, forces the first open. **No v1 migration.**
- Default tree `CODE_FALLBACK` (`:542-560`): `row( chat | column( pr[compact] / column( [summary, files, changes*, checks] / terminal[compact], 0.58 ), 0.1 ), 0.62 )` (changes active).

### 4.2 Panel registry (`lib/panelRegistry.ts:63-76`) — all lazy-loaded components, all `requiresWorkspace: true`
| id | title | icon | kind | component |
|---|---|---|---|---|
| chat | Chat | send | tab | pages/ChatSurface |
| pr | Pull request | git-pull-request | strip | pages/WorkspacePrBar |
| summary | Summary | file-text | tab | WorkspaceIntel.SummaryPanel |
| files | Files | folder | tab | pages/WorkspaceFiles |
| changes | Changes | git-compare | tab | pages/WorkspaceChanges |
| checks | Checks | circle-check | tab | WorkspaceTabs.ChecksPanel |
| terminal | Terminal | terminal | dock | pages/TerminalDock |
| todos | Todos | circle-check | tab | WorkspaceTabs.TodosPanel |
| checkpoints | Checkpoints | history | tab | WorkspaceTabs.CheckpointsPanel |
| processes | Processes | monitor | tab | WorkspaceTabs.ProcessesPanel |
| timeline | Timeline | history | tab | WorkspaceTabs.TimelinePanel |
| context | Context | paperclip | tab | WorkspaceIntel.ContextPanel |
- `registerPanel/unregisterPanel` exist (extensible map). Minimum sizes live in `lib/panelWidths.ts`: widths chat 360, terminal 160, default 220; heights chat 240, terminal 160, pr 40, default 80; collapsed leaf = 40px header in a column / 36px rail in a row (`panelWidths.ts:41-78`).

### 4.3 Presets (`lib/layoutPresets.ts`, `store/layoutPresets.ts`)
- **Built-ins** (frozen, ids lower-case, locked): `code` "Code" (= CODE_FALLBACK); `wide` "Wide" = `row(chat | [summary, files*, changes, checks], 0.72)`; `review` "Review" = `row([changes, files] | column(pr[compact] / [chat, checks], 0.12), 0.55)`; `watch` "Watch" = `column(row(chat | [checks, processes], 0.6) / terminal[compact], 0.7)` (`layoutPresets.ts:12-63`). Each preset's `hidden` = registered panels not in its tree.
- **Custom presets**: id `custom-<uuid>`; stored on the daemon (shared across clients): RPC `list_layout_presets` → `layout_presets{presets: LayoutPresetRecord{id,name,builtin,layout_json,hidden_json,created_at,updated_at}}`; `save_layout_preset{preset}` → `layout_preset_saved`; `delete_layout_preset{id}` → `ack`. Records whose id collides with a built-in are ignored. List order: built-ins then customs sorted by name (case-insensitive) then id (`:77-83`).
- **Editing a built-in forks it**: any structural mutation on a built-in creates `"<Name> (edited)"` custom preset (`presetAfterEdit`, `layoutPresets.ts:96-105`; `store/layout.ts:168-181`) and that becomes the active preset.
- **Autosave**: every mutation → `scheduleSave` debounced **250 ms** → `save_layout_preset`; failure → error toast "Layout kept locally, but could not sync: <msg>" (8 s) with **Retry** action (`store/layoutPresets.ts:19, 178-225`). Saves are guarded by a daemon epoch so a debounced save never lands on a different daemon after a switch. Pending save is flushed on workspace switch, cancelled on preset select/load/unmount.
- **Project default**: read by RPC `get_settings{repository}` → `settings{toml}`, parsing `[customization.view] default_layout_preset = "<id>"` by hand (`:119-133`); set by RPC `set_project_default_preset{repository, preset_id}` → `ack`.
- **Which preset a workspace opens on** (`presetFor`, `:141-151`): remembered id in `prefs.presetByWorkspace["<realm>:<workspace>"]` (localStorage `archductor.prefs.v1`) if still available → project default → `code`. Every select/edit-fork/delete-fallback records the new id for the current workspace (`rememberActive`). Legacy unscoped keys are migrated to `local:<name>`; keys under `__unassigned__:` are never persisted (`store/prefs.ts:16-36, 130-136`). Renames follow via `renameWorkspacePreset`.
- `load(repository, workspace)` (`:250-315`): parallel `list_layout_presets` + `get_settings`; stale replies dropped by daemon epoch and by a load sequence number; invalid stored layout → toast "One saved layout was invalid and was restored with Code."; then applies the preset for the workspace currently on screen. Triggered at boot, on daemon switch, and when the focused pane's repository changes.
- `select(id)`, `saveWorkingCopy(name)` (new custom id, default name "<current> copy"), `rename(name)` (custom only), `delete(id)` (custom only; if active falls back to project default else Code; error toast "Could not delete layout: …"), `setProjectDefault(repository, id)` (flushes pending save first; error toast "Could not set project layout: …").

### 4.4 Layout menu (`components/LayoutControls.tsx`) — in the focused pane's topbar
- Trigger button: icon `layout-dashboard` + active preset name + chevron; `aria-haspopup="menu"`, `aria-expanded`, title "Layout: <name>". Opening focuses the first menuitem; ArrowUp/Down (wrap), Home/End move focus; Escape closes and returns focus to the trigger; pointerdown on the full-window backdrop closes.
- Menu contents in order: heading (active preset name) · **Edit layout** (icon wrench) · separator · "Presets" label · one item per preset (✓ when active, badges "Built-in" and "Default"; aria-label "<name> (built-in, locked) (project default)"; title for built-ins "Built-in layouts are locked; editing creates a copy.") · **Save as new…** (plus) · **Rename…** (pencil) and **Delete…** (x, destructive) only for custom presets · **Set as project default** (circle-check) when the workspace has a repository · separator · "Hidden panels" label + **Show <Title>** per hidden panel (→ `actions.revealPanel(id)`) · separator · **Reset to Code** (refresh → `select("code")`).
- Dialogs used (generic confirm, §8): "Save layout as new" (input "Layout name", initial "<name> copy", button "Save layout"); "Rename <name>" (input, button "Rename"); "Delete <name>" ("Delete the saved layout “<name>”? This removes it for every client.", destructive "Delete layout").
- Screen-reader announcements via an `aria-live="polite"` sr-only span (`announceLayout`): "<name> layout selected.", "<name> layout saved.", "… renamed.", "… deleted.", "<name> is now the <project> project default.", "<Title> restored.", "<Title> hidden.", "Layout reset to Code."

### 4.5 Rendering (`WorkspaceWorkbench.tsx`, `LayoutNodeView.tsx`, `PanelLeaf.tsx`)
- `.ws-workbench` = topbar + `<LayoutEditBar/>` (not in compact) + `.ws-workbench-main` containing the recursive tree. Classes `workbench-editing`, `workbench-compact`.
- **SplitView**: flex container `data-split-id`, `data-direction`; measures its own extent (ResizeObserver + window resize) and clamps the stored ratio in **pixels** against each child's recursive minimum (`minPxOf`: leaf = max of its panels' mins; split along the axis = sum; across = max; fully-collapsed subtree = 36/40px) via `clampSplitRatio` (if both mins don't fit → 0.5) (`LayoutNodeView.tsx:59-70, 118-131`; `panelWidths.ts:84-95`).
  - child sizing precedence (`:144-154`): hidden (compact) → `display:none`/sibling `flex:1`; collapsed subtree → fixed 36px (row) / 40px (column), sibling takes rest (stored ratio ignored); a compact leaf holding only `strip` panels in a column → fixed height = its min height (PR bar = **40px**, so the presets' 0.1/0.12 ratios are effectively ignored); else `flex: <share> 1 0%`.
  - **Split resize handle exists only in edit mode**, and not when compact, a child is collapsed, or a child is a fixed strip (`:183-195`). `SplitHandle` (`ResizeHandle.tsx:15-69`): pointer drag sets ratio = pointer position / split rect (no threshold), clamped in px then to [0.1,0.9]; keyboard Arrow (Right/Down grow, Left/Up shrink) ±0.02, Shift ±0.1, Home→0, End→1 (then clamped); **double-click → 0.5**; `role="separator"`, aria-valuenow = % ; labels "Resize columns"/"Resize rows".
- **PanelLeaf** (`<section class="workbench-leaf" data-leaf-id tabIndex=-1>`; focusin → `layoutStore.setFocusedLeaf`):
  - Tab bar shown when leaf display is `tabs` or it has >1 panel, or it is collapsed, or edit mode is on (`:70-71`). `role="tablist"` aria-label "Workbench panels"; each tab `role="tab"`, `aria-selected`, `aria-controls`, roving tabindex; ArrowLeft/Right wrap + Home/End move **and activate**; click activates (not a structural edit → no fork/save, `store/layout.ts:188-194`).
  - **Tab badges** (`:49-63`): `summary` → blocked task count if any else open task count; `changes` → `changesBadge(listed count, row.changedFiles)`; `checks` → "run" when the run script is running, else active session count.
  - Tabs carry `data-shortcut` for changes/files/checks/summary/terminal.
  - Tab context menu (right-click / ContextMenu key / Shift+F10): single item **"Hide <Title>"** (absent for the last visible panel) — available **outside** edit mode too.
  - A leaf containing `changes` renders the **Review** button in its tab bar (`ReviewPromptButton`, §4.7).
  - Edit mode adds a per-tab **×** ("Hide <Title>", not for the last visible panel) and a leaf **collapse/expand** chevron (chevron-up / chevron-down; "Collapse panel"/"Expand panel").
  - Body: only the active panel is mounted (`<Show keyed>` → switching tabs unmounts the previous panel component), inside `<Suspense>`; `role="tabpanel"` when a tab bar exists else `aria-label=<title>`; `data-panel-id`, `data-panel-kind`. Collapsed leaf renders no body.
- `layoutStore.sidePanelLeafId()` = last leaf in tree order that does not contain `chat`; "toggle right panel" collapses/expands that leaf (a structural mutation → forks built-ins and autosaves) (`store/layout.ts:107-124`).
- `layoutStore.cyclePanel(±1)` (next/prev "tab" shortcuts): cycles through **all visible panel ids across all leaves** in tree order starting from the focused leaf's active panel, activates it, focuses `[data-panel-id=…]` (`:135-147`).
- `actions.revealPanel(id)` (see §11) is the "show this panel" entry point used by shortcuts, the layout menu, the palette and openFileBridge.

### 4.6 Edit mode
- Entered via layout menu "Edit layout", shortcut `edit-layout` (mod+Shift+L), palette. Exits via **Done**, **Escape** (unless a panel drag is in flight — then Escape only cancels the drag, `App.tsx:245-254`). `setEditing(true)` snapshots the tree once (`store/layout.ts:75-82`).
- **LayoutEditBar** (`role="toolbar"` aria-label "Editing layout"): icon + "Editing layout"; **Add panel** menu (only when hidden panels exist; lists hidden panels with icon+title; click-away dismiss; adds to the default host leaf without activating it); **Revert changes** (restore the entry snapshot through the normal mutate path — persists; re-baselined on preset switch); **Done**.
- Edits are live and autosaved; there is no undo stack beyond the single snapshot.
- **Panel drag & drop** (`PanelDnd.tsx`, `PanelDndController.ts`) — pointer-event based (not HTML5 DnD), only armed in edit mode:
  - pointerdown (primary button) on a tab shell or on the tab bar's empty area (not on `[data-no-drag]` controls: hide ×, collapse; Review button is neither a shell nor the bar itself so it never arms). Dragged panel = the tab pressed, or the active panel for empty-bar presses.
  - **4px movement threshold** before the drag latches; pointer capture is taken only at that point (so plain clicks still work); body gets class `panel-dragging`.
  - While dragging (rAF-throttled): measure every `[data-leaf-id]`, its `[data-tab-bar]` height and `[data-tab-index]` rects; `resolveDrop` (`lib/layout.ts:467-494`): pointer over a tab bar → tab insert at the first tab whose midpoint is right of the pointer (else append); over the content → centre zone (middle 50% of each axis) = append as tab; outer 25% bands = split on the nearer edge by fraction (ties → horizontal); an axis shorter than **120px** offers no split on that axis. A collapsed leaf is all tab bar so it always resolves to a tab drop.
  - Visuals: ghost chip (panel icon + title) following the pointer at +12,+12; translucent **drop preview** rect (content area for tab drops; half of the leaf for split drops); 2px **insertion caret** in the tab bar for tab-bar drops.
  - pointerup commits `layoutStore.applyDrop`; `pointercancel` or **Escape** cancels; `isPanelDragActive()` lets App's Escape handler defer.

### 4.7 Compact (split-pane) workbench
- When the workspace view is split, the unfocused pane's workbench is `compact`: the **same tree** is rendered but every subtree not containing the chat leaf is `display:none`/unmounted, the chat leaf is forced open even if stored collapsed, no edit bar, no split handles (`WorkspaceWorkbench.tsx:21-44`, `LayoutNodeView.tsx:89-92, 114`, `PanelLeaf.tsx:44`). Keeping the tree shape preserves the chat DOM/scroll across focus changes. If the layout has no chat panel, the whole tree renders.
- There is **no width-based auto-collapse** of panels: narrow windows are handled only by pixel-clamped ratios and CSS min-widths. Responsive CSS breakpoints in the shell are cosmetic: ≤1180px briefing grid single column; ≤1100px chat padding 18px; ≤880px chat toolbar wraps; ≤760px dashboard; ≤560px dialogs; ≤920px/≤720px settings (`styles/layout/14-topbar.css:182`, `styles/final/02-panels.css:148`, `styles/layout/06-workspace-shell.css:71`, `styles/layout/05-dashboard.css:127`, `styles/layout/12-dialogs.css:233`).

### 4.8 Panels defined in `pages/WorkspaceTabs.tsx`
- **TodosPanel** (`:29-85`): RPC `list_todos{workspace}` → rows "#id status · text"; empty "No todos"/"Loading…"; input "Add todo..." + "Add Todo" (Enter submits) → `add_todo{workspace,text}` then refetch (text restored on failure).
- **CheckpointsPanel** (`:89-214`): `list_checkpoints`; input "Checkpoint message" + Create (`create_checkpoint{workspace,message}`; empty → "Checkpoint message required."); per row "#id created_at - message" with **Compare/Hide diff** (`compare_checkpoint{workspace,checkpoint_id}` → `checkpoint_diff{diff,truncated}`; "No differences from the working tree."; "[diff truncated]"), **Restore** (`restore_checkpoint`), **Delete** (`actions.deleteCheckpoint` → `delete_checkpoint`); inline feedback line; empty "No checkpoints yet."
- **ProcessesPanel** "Runtime" (`:218-353`): `get_workspace_processes` (text blob), `get_run_log`, `get_spotlight_status`; buttons Run (`run_workspace_script` → "Run started (pid N)"), Stop (`stop_workspace_script`), Refresh log, Recover stale processes (`recover_workspace_lifecycle_jobs` → "Recovered N lifecycle job(s) and reconciled M stale process record(s)." / "No stale processes found."); "Spotlight testing: active|off" with Start/Stop spotlight (`start_spotlight`/`stop_spotlight`); sections "Processes" ("No processes") and "Latest run log" ("No run log yet.").
- **TimelinePanel** (`:357-387`): `list_workspace_timeline` → newest first "created_at · kind / summary"; empty "No events yet".
- **ChecksPanel** (`:479-626`): RPCs `get_checks_summary` (re-read on git change via `refreshOnGitChange`), `get_pull_request_readiness` (text parsed by `parsePrReadiness`), `list_workspace_checks`, `list_workflow_runs`. Sections: "Git status" (glyph ✓/×/•/○ + review decision / "Waiting for PR review" / "No pull request yet" + open-PR button); "GitHub Actions" (up to 8 runs: tone glyph, name, "#number conclusion|status", open-on-GitHub; states "Loading workflow runs…", "No GitHub Actions for this branch.", "No runs for this branch yet."); "Checks" (PR check rows with status + open link, else local configured checks labelled "local", else "No checks yet"/"Loading…").
- **ReviewPromptButton** (`:630-690`): label "Review" / "Queueing…"; reveals Changes panel, picks the pane's selected non-shell chat thread (or first; creates one with `create_chat_thread{workspace, provider:"codex", title:"PR review"}` if none), RPC `get_workspace_git_action_prompt{workspace, action:"open_pr", thread_id}`, selects the thread, `ensure_chat_thread_session{workspace,thread_id,kind}`, `queue_chat_input{thread_id,input,visible_input,kind:"review_prompt",session_kind}`; toast "<visible_input> queued in chat." / error "Review failed: …". Also triggered by the `archductor:start-review` event (focused pane only). data-shortcut start-review.

---

## 5. Command palette (`components/CommandPalette.tsx`)

- **Open/close**: shortcuts `open-palette` (mod+K) **and** `quick-open` (mod+P) both toggle the same palette (`:93-103`) — there is no separate quick-open UI; handled in its own window keydown listener, so it works while typing in inputs. Also opened by the custom event `archductor:open-command-palette` (`:104-106`). Escape or overlay click closes.
- **Modal behaviour** (`:113-128`): `.window-content` gets `inert`; a document `focusin` guard pulls focus back to the input; Tab is swallowed (single focus stop, `:348-353`). On close: query and cursor reset; focus restored to the previously focused element if still connected and enabled, else the first of `[data-focus-target='workspace-main'], .settings-search input, .page-shell, .settings-main, main` (`:63-79`).
- **UI**: overlay `.cmdk-overlay` → `.cmdk-panel role="dialog" aria-modal aria-label="Command palette"`; input `role="combobox"` placeholder "Search commands, workspaces, pages…", `aria-activedescendant`; list `role="listbox"`, rows `role="option"` showing **group · label · hint · shortcut kbd**; empty state "No matches". ↑/↓ wrap, Enter runs, hover moves the cursor, click runs. Running closes the palette first.
- **Ranking**: `fuzzyScore(query, "<label> <hint> <group>")` subsequence match, ascending score (gap + non-contiguity penalties + 0.01×length difference); empty query = all commands in insertion order (`:315-322`, `lib/fuzzy.ts`). No recents/MRU, no sections headers — a flat list.
- **Command sources** (`:145-313`), in insertion order:
  | Group | Commands | Action |
  |---|---|---|
  | Navigate | "Go to Dashboard", "Go to History", "Go to Settings" (hint "Page") | `nav.goToPage` (no entries for Attention / Achievements / Archductor pages) |
  | Workspaces | one per workspace: title-cased name, hint = branch or repository; sidebar order first (first 9 show `switch-workspace-N`), then every remaining workspace **including archived** | `nav.selectWorkspace` |
  | Panels | (only with a selected workspace) "Show: <Title>" for every registered workspace panel (12), hint = workspace; shortcut hints for changes/files/checks/summary/terminal | `nav.selectWorkspace(active)` + `actions.revealPanel(id)` |
  | Appearance | "Switch to light/dark theme" (toggle-theme hint) | `updateGlobalAppearance([{section:"customization.view", key:"theme", value}])` (daemon-stored; error toast "Could not update appearance: …") |
  | Appearance | "Cycle accent → <next>" | writes `customization.view.accent_color=<name>` and clears `customization.view.colors.accent` |
  | Help | "Keyboard shortcuts" | `uiStore.setHelpOpen(true)` |
  | Help | "Customize keyboard bindings" (hint "Settings") | `nav.goToPage("settings")` |
  | Actions | "Add project…" | dialog add-project |
  | Actions | "New Archductor…" | dialog create-archductor |
  | Actions | "New workspace in <repo>…" (repo of active workspace, else first repo) | dialog create-workspace |
  | Actions | "Workspace actions…" (with a selected workspace) | dialog workspace-actions |
  | File | (only with a selected workspace **and** a non-empty query) "<path>", hint "Open", first 500 paths | select workspace, then `openFileInCenter(ws, path)` |
- RPC: `list_workspace_files{workspace}` → `workspace_files{files}` fetched each time the palette opens with a selected workspace (`:133-143`).
- Note the palette toggles theme through the daemon appearance store, while the `toggle-theme` shortcut in App.tsx writes `prefsStore.setTheme` (local) — two different code paths (§12).

---

## 6. Keyboard shortcuts

### 6.1 Mechanics (`lib/shortcuts.ts`)
- `mod` = **Ctrl or Meta on every platform** (`eventChord`, `:190-198`: `e.ctrlKey || e.metaKey` → "mod") — so on macOS both ⌘K and Ctrl+K fire; on Linux/Windows the Super key also counts. No per-platform table. Display label for `mod` is the literal string **"⌘/Ctrl"** on all platforms (`formatShortcutKeys`, `:252-269`): shift → "⇧", alt → "Alt", arrows → ←→↑↓, single chars upper-cased, others Capitalised.
- Chord string = `[mod][+shift][+alt]+key` (key lower-cased via `normalizeKeyName`). Matching is exact string equality against the first binding with that `keys` (`resolveShortcut`, `:246-250`). Note it uses `e.key`, so shifted punctuation depends on layout (e.g. `mod+shift+]` relies on `e.key === "]"`; on US layouts Shift+] yields "}" — see §12).
- **Rebinding** (`parseKeybindingOverrides`, `:221-244`): a free-text string in `prefs.keybindings` (localStorage `archductor.prefs.v1`), e.g. `palette=ctrl+p; focus=ctrl+j`. Entries split on newline / `;` / `,` (comma only when followed by `name=`). `name` is matched against a binding's **alias** first (targets that one row) then an **action id** (targets the first row with that action and clears every other row of the same action). `_` → `-`. Chord normalisation: cmd/command/meta/ctrl/control/ctl → `mod`; option → alt; esc, left/right/up/down, space/spacebar aliases; **a chord without ctrl/meta/mod is rejected**; modifier-only chords rejected. A new chord steals the key from any other binding using it (that binding becomes unbound). Invalid entries are silently ignored. The editing UI lives in Settings (not in my file set).
- Every surface recomputes the active map from `prefsStore.state.keybindings`; `configuredShortcut(action)` / `shortcutForAction` return the display label of the first bound row for an action — used for `data-shortcut` attributes, palette kbd hints and tooltips.
- **Dispatch** (`App.tsx:238-431`), window `keydown`:
  1. Escape closes shortcuts help if open; else exits layout edit mode (unless a panel drag is active).
  2. `close-active-chat` fires **even when typing** in an input (dispatches `archductor:close-active-chat`).
  3. Everything else is ignored when the target is an input/textarea/select/contenteditable (`isTypingTarget`, `:94-99`) — e.g. mod+B does nothing while the composer has focus.
  4. `open-palette` is skipped here (palette's own listener handles it, including while typing); actions not in `GLOBAL_SHORTCUT_ACTIONS` (`:44-92`) are ignored here: `quick-open` (palette), `save` (file editor, `pages/chat/FileViews.tsx:161`), `send-immediate`, `toggle-plan-mode`, `approve-plan` (composer, `pages/chat/Composer.tsx:546`).
  5. Handled actions `preventDefault`.

### 6.2 Complete default table (`lib/shortcuts.ts:69-139`; order matters — first match wins)
| # | action id | default keys | label | aliases | what it does (handler) |
|---|---|---|---|---|---|
| 1 | open-palette | mod+k | Command palette | palette | toggle palette (CommandPalette.tsx:96) |
| 2 | quick-open | mod+p | Quick open file | quick-open, open-file | toggles the same palette |
| 3 | toggle-theme | mod+alt+t | Toggle theme | theme | `prefsStore.setTheme(dark↔light)` (App.tsx:267) |
| 4 | new-workspace | mod+n | New workspace | new | create-workspace dialog for the active workspace's repo, else first repo; nothing if no repos |
| 5 | new-workspace | mod+shift+n | New workspace | new-workspace | same |
| 6 | show-changes | mod+shift+d | Show changes / diff | changes, diff | select active ws + `revealPanel("changes")` |
| 7 | create-pr | mod+shift+p | Create / refresh pull request | pr | `actions.refreshPullRequest(active)` (RPC `refresh_pull_request`) — unawaited, errors swallowed as unhandled rejection |
| 8 | archive-workspace | mod+shift+a | Archive workspace | archive | `actions.archiveWorkspace(active)` **immediately, no confirm** |
| 9 | merge-pr | mod+shift+m | Merge pull request | merge | `actions.mergePullRequest(active)` **immediately, no confirm** |
| 10 | push-branch | mod+shift+y | Push branch | push | `actions.pushBranch(active)` |
| 11 | open-pr-github | mod+shift+g | Open PR in GitHub | github | `openExternal(row.prUrl)` if any |
| 12 | start-review | mod+shift+r | Start review | review | event `archductor:start-review` → focused pane's ReviewPromptButton |
| 13 | edit-layout | mod+shift+l | Edit layout | edit-layout, layout-edit | `layoutStore.setEditing(true)` (enter only; Escape exits) |
| 14 | focus-composer | mod+l | Focus chat input | focus | focus `[data-focus-target='chat-composer']` / `.chat-input-view`, scoped to `.ws-pane-focused` first |
| 15 | focus-workspace | mod+alt+l | Focus workspace | workspace | focus `[data-focus-target='workspace-main']` / `.page-shell` |
| 16 | find-in-chat | mod+f | Find in chat | find, find-in-chat | `chatFindStore.request()` |
| 17 | focus-search | mod+shift+f | Focus sidebar | search, focus-sidebar | expand sidebar, focus `[data-focus-target='sidebar-search']` (the `<aside>`) |
| 18 | next-panel | mod+shift+] | Next tab | next | `layoutStore.cyclePanel(1)` |
| 19 | next-panel | mod+alt+arrowright | Next tab | next-panel | same |
| 20 | prev-panel | mod+shift+[ | Previous tab | previous, prev | `cyclePanel(-1)` |
| 21 | prev-panel | mod+alt+arrowleft | Previous tab | prev-panel | same |
| 22 | next-workspace | mod+alt+arrowdown | Next workspace | next-workspace | next in sidebar order (wraps), then focus workspace-main |
| 23 | prev-workspace | mod+alt+arrowup | Previous workspace | prev-workspace, previous-workspace | previous (wraps) |
| 24 | workspace-actions | mod+shift+alt+a | Workspace actions | actions, workspace-actions | workspace-actions dialog |
| 25 | add-project | mod+alt+a | Add repository | add-project, project | add-project dialog |
| 26 | new-chat | mod+t | New chat tab | chat, new-chat | event `archductor:new-chat` (ChatSurface, focused pane) |
| 27 | close-active-chat | mod+w | Close active chat tab | close-chat, close-active-chat | event `archductor:close-active-chat` (works while typing) |
| 28 | toggle-terminal | mod+j | Toggle terminal panel | terminal, dock | `revealPanel("terminal")` + event `archductor:toggle-terminal-dock` |
| 29 | toggle-sidebar | mod+b | Toggle sidebar | sidebar | collapse/expand sidebar (persisted) |
| 30 | toggle-right-panel | mod+alt+b | Toggle right sidebar | right-sidebar, right-panel | `layoutStore.toggleSidePanel()` |
| 31 | nav-back | mod+[ | Navigate back | back | `nav.back()` |
| 32 | nav-forward | mod+] | Navigate forward | forward | `nav.forward()` |
| 33–41 | switch-workspace-1…9 | mod+1…mod+9 | Switch to workspace N | workspace-N | select Nth workspace in flattened sidebar order (repos in order; pinned first within each; unlisted-repo workspaces appended; archived excluded; filter ignored); no-op if slot empty; then focus workspace-main |
| 42 | goto-dashboard | *(unbound)* | Dashboard | dashboard | `goToPage("dashboard")` |
| 43 | goto-history | *(unbound)* | History | history | `goToPage("history")` |
| 44 | goto-settings | *(unbound)* | Settings | settings | — |
| 45 | goto-settings | mod+, | Settings | preferences | `goToPage("settings")` |
| 46 | show-help | mod+/ | Keyboard shortcuts | help, shortcuts | toggle ShortcutsHelp |
| 47 | open-in-app | mod+o | Open in app | open | `openExternal(row.path)` with failure toast "Open workspace failed…" |
| 48 | open-menu | mod+shift+o | Open in menu | open-menu | event `archductor:open-workspace-menu` → focused pane's Open menu |
| 49 | copy-link | mod+shift+c | Copy link | copy-link, copy | clipboard ← `prUrl ?? path` (silent; no toast) |
| 50 | show-uncommitted | mod+alt+c | Show uncommitted changes | uncommitted | identical to show-changes (reveals `changes`; does not set a scope) |
| 51 | show-files | mod+alt+f | Show files | files | reveal `files` |
| 52 | show-checks | mod+shift+alt+c | Show checks | checks | reveal `checks` |
| 53 | show-summary | mod+alt+n | Show notes | notes, summary | reveal `summary` |
| 54 | toggle-plan-mode | mod+shift+tab | Toggle plan mode | plan | composer |
| 55 | approve-plan | mod+shift+enter | Approve plan | approve | composer |
| 56 | save | mod+s | Save | save | file editor |
| 57 | send-immediate | mod+enter | Send immediately | send, steer | composer |
Fixed (not rebindable): Escape (close help / exit edit mode / cancel panel drag / close palette, menus, dialogs, peeks, selects, layout menu); Alt hold (hints); list/menu/tab/handle keys described per component.

### 6.3 Alt-hold hints (`components/KeyboardHints.tsx`)
- `keydown` Alt → collect every visible `[data-shortcut]` element (connected, not disabled/aria-disabled, no ancestor `display:none`/`visibility:hidden`, non-zero rect intersecting the viewport) and render a `<kbd class="keyboard-hint">` at `left = min(rect.right−4, vw−6)`, `top = max(6, rect.top−7)` in a Portal layer `aria-hidden`. `keyup` Alt or window blur hides. Recomputed on resize and capture-phase scroll while active. Purely observational — no delay, no preventDefault, no activation. Elements carrying `data-shortcut`: reopen-sidebar, sidebar back/forward/hide, Dashboard/History nav, Settings footer button, "Add repository", per-project "New workspace", first nine workspace rows, topbar Open and right-panel buttons, workbench tabs (changes/files/checks/summary/terminal), Review button, palette rows.

### 6.4 Shortcuts help (`components/ShortcutsHelp.tsx`)
- Overlay (`.cmdk-overlay`, click outside closes) with panel "Keyboard shortcuts", × close button, one row per **bound** binding in table order (`<kbd>` + label; duplicates like the two "New workspace"/"Next tab" rows appear twice) plus a final "Esc — Close overlay / palette". Reflects user overrides. Toggle: mod+/ or palette. No focus trap, no role/aria on the panel, Escape handled in App.

---

## 7. Context menus (`components/ContextMenu.tsx`)

- One global host. API: `openContextMenu(mouseEvent, items)` (at cursor), `openContextMenuFromKeyboard(keyEvent, items)` (at `rect.left+8, rect.bottom+4` of the target), `openContextMenuAt(x,y,items)`. Empty item lists open nothing. Items: `{label, icon? | iconSrc?+iconAlt?, destructive?, run}` — **flat only**: no submenus, separators, checkmarks (the client switcher fakes one with a "✓ " prefix), disabled items or shortcut hints.
- Behaviour: full-window transparent backdrop; click or right-click on it closes; rendered at raw coords then clamped after measuring to keep 8px from right/bottom edges; cursor starts at item 0; ArrowUp/Down wrap, Home/End, Enter/Space run, Escape closes; hovering moves the cursor; closes on window blur, resize, any scroll. `role="menu"`/`menuitem`. Focus is **not** moved into the menu (keys are handled on window) and not restored on close.
- **Menus and items:**
  1. **Workspace row** (sidebar; also History/Dashboard reuse `workspaceMenuItems`, `Sidebar.tsx:173-261`): Open · Open in Split Right (icon panel-right) · Open in Split Down · Close (only if on screen in a pane; icon x) · Copy to this machine (only when connected to a remote daemon; icon arrow-down-circle) · "Transfer to <target>…" one per other saved client, plus "this machine" when remote (icon arrow-right-circle) · "Pin to top"/"Unpin" · Rename… (confirm+input "New name", initial = name; no-op if unchanged) · Duplicate… (input initial "<name>-copy") · Archive (confirm: `Archive "<name>"? It leaves the sidebar, but its worktree, branch, and chats stay on disk. Restore it from History.`) or Restore (immediate, for archived) · Delete (destructive; confirm: `Delete "<name>"? Removes its worktree from disk, uncommitted changes included, and deletes the local branch <branch|its branch>. Anything pushed to the remote is kept.`) · More actions… (workspace-actions dialog).
  2. **Project row** (`Sidebar.tsx:264-291`): New workspace · Open in editor (`openExternal(rootPath)`; failure toast) · Remove project (destructive; confirm `Remove project "<repo>"? Drops it (and its workspace records) from Archductor. Local files are left alone.`).
  3. **Archductor row / page "…" menu** (`components/archductorMenu.ts:53-64`): Open · Rename… (pencil; confirm+input) · Edit targets… (eye; archductor-targets dialog) · "Pause watch updates"/"Resume watch updates" · Delete… (destructive; confirm `Delete <name>? Its chat is closed and its target list dropped. The workspaces and chats it watched are not touched.`; navigates to dashboard if it was open).
  4. **Client switcher** (§2.3): This machine · saved clients · Tailscale suggestions · Add client… · Manage clients….
  5. **Topbar "Open" menu** (`CommandCenter.tsx:27-34`): `openWithItems(root)` (one per detected app; from `lib/openWith.ts`, may use `iconSrc` logos) · Open pull request (when a PR URL exists).
  6. **Workbench tab** (`PanelLeaf.tsx:128-140`): "Hide <Title>" (absent on the last visible panel).
  - Other surfaces (chat tabs, file tree, changes rows, history, etc.) open their own menus through the same host — outside this section's file list.
- Separate popup implementations that are *not* the global host: LayoutControls menu (§4.4), LayoutEditBar "Add panel" menu (§4.6), CompactSelect (§10).

---

## 8. Dialogs

### 8.1 Host & chrome (`components/Dialogs.tsx`, `dialogs/DialogShared.tsx`, `store/dialogs.ts`)
- Single-slot store `dialogs.open(spec)` / `close()` — opening a dialog replaces any open one (no stacking). Kinds: `add-project`, `add-client{address?,label?}`, `sync-skills`, `create-workspace{repository}`, `workspace-actions{workspace}`, `background-task{repository}`, `create-archductor`, `archductor-targets{id}`, `confirm{title,message,confirmLabel,destructive?,input?{label,initialValue?},onConfirm}`.
- `Modal` (`DialogShared.tsx:11-42`): `.modal-scrim` (click closes) → `.modal-body.dialog-card` with header (title + ✕ close button, title "Close"). Escape closes (window listener). On mount focuses the first enabled `input, textarea, select, button` in DOM order — which is the header ✕ button's sibling inputs if any, otherwise the ✕ itself. **No focus trap, no `role="dialog"`/`aria-modal`/`aria-labelledby`, no focus restore, background not inert.** Optional extra class (`arch-wide` for Archductor dialogs).
- `useSubmit` helper: busy flag, inline `.dialog-error` with the thrown message, calls `onDone` on success.

### 8.2 Add project (`dialogs/AddProjectForm.tsx`) — title "Add project"
- Tabs: **Local path** | **Clone from GitHub**.
- Local: "Repository path" input (placeholder `/home/you/code/repo`) + **Browse…** (native folder picker "Select repository folder"; disabled when connected to a remote daemon with tooltip "Paths are resolved on <addr>" and hint "Path on the daemon host (<addr>), not this machine."). Validation: "Repository path is required". Submit "Add project" → `actions.addRepository({path, name?})` → RPC `add_repository{path,name,remote_name,default_branch}`.
- Clone: repo list from IPC `listGithubRepos()` (via `gh`), fetched lazily when the tab opens; reload ⟳ button; "Loading repositories…"; error text or "Could not load repos. Is gh installed & authed?"; search input "Search repositories…" (substring on `nameWithOwner`); cards with avatar (initials fallback), `owner/name`, "<owner> · edited <relTime>", Select/Selected toggle (click again deselects); empty "No matching repositories". "Destination folder" input (placeholder `/home/you/code`) + Browse… ("Choose destination folder"); hint "Clones into <parent>/<repo>". Validation: "Select a repository to clone", "Choose a destination folder". Submit "Clone & add" → `actions.cloneRepository({url: sshUrl, dest, name?})` → RPC `clone_repository{url,dest,name}`.
- Common: "Name (optional)" (placeholder "derived from folder"); busy label "Working…"; on a permission-type error a `PermissionCard` is shown for the refused path (macOS file-access flow). Remote address read by IPC `remoteDaemon.get()`.

### 8.3 Add client (`dialogs/AddClientForm.tsx`) — title "Add client"
- "Found on your tailnet" + Rescan/"Scanning…" (IPC discover on mount); rows `<host> <address> · needs token | · Tailscale SSH` with **Use** (prefills address+label) or **Connect** (one-click SSH add); fallback texts "Looking for Archductor daemons on Tailscale…", discovery error, or "No unsaved Archductor daemons found on Tailscale.".
- Fields: "Name (optional)" (placeholder "Devbox"); "Address" (placeholder `devbox:7420 or ssh://devbox`); "Access token" (password; hidden when the address starts with `ssh://`; placeholder "from `archductor service token` on that machine"). Help text about `tailscale set --ssh`, `archductor service install --listen 0.0.0.0:7420`, `archductor service token`.
- Validation: "Address is required."; "A host:port address needs the server's token. ssh:// addresses need none." Submit "Add and switch"/"Connecting…" → `clientsStore.add({label,address,token})` (IPC `clientsAdd`; main verifies before saving, then full resync). Failure: "Could not reach Archductor over SSH." / "Could not reach that daemon. Check the address and token." / "Could not reach Archductor on <host> over SSH." (plus the store's error toast).

### 8.4 New workspace (`dialogs/CreateWorkspaceForm.tsx`) — title "New workspace"
- Four source cards (label, status pill, description): **Prompt** ("Ready"), **Branch** ("Ready"), **GitHub** ("No project path" | "Not checked" | "Loading" | "Needs gh" | "Ready"), **Linear** (always "Needs key" — never probed). Default source Prompt.
- Prompt: textarea (4 rows, optional, placeholder "Describe the task… (optional — sent as the first message)"). Submit "Start workspace" → `actions.createWorkspaceFromPromptMessage` → RPC `create_workspace{repository, name:"", branch:""}` (daemon autogenerates codename + branch), base-staleness warning toast (15 s) if `warning`, refresh; if a prompt was given: `create_chat_thread{workspace, provider: prefs.defaultProvider, title:"New chat"}`, `ensure_chat_thread_session{workspace, thread_id, kind, harness:{plan_mode:false, fast_mode:false, model}}`, `queue_chat_input{thread_id, input, kind:"user", session_kind}`; then selects the workspace and thread.
- Branch: "Workspace name" (e.g. auth-refactor), "Branch name" (e.g. lc/auth-refactor), "Base branch" (free text with `<datalist>` from RPC `list_repository_branches{repository}`; all three optional). Submit "Create workspace" → RPC `create_workspace{repository,name,branch,base_ref}`.
- GitHub: list from IPC `listGithubWork({rootPath})` (open issues + PRs via `gh`), reload ⟳, search "Search by title or number…", cards "PR|Issue #N · title" / "<author> · updated <relTime>", Select/Selected; empty "No open issues or PRs"; error or "Could not load issues/PRs. Is gh installed & authed?". Submit "Create from selection" → RPC `create_workspace_from_issue{repository, issue_number}` or `create_workspace_from_pull_request{repository, pr_number}`.
- Linear: "Linear issue ID" (e.g. ENG-123) → RPC `create_workspace_from_linear{repository, issue_id}`; hint about `LINEAR_API_KEY` in the daemon's environment.
- "Workspace preview" box with label/value rows per source (e.g. Source/Workspace "Generated automatically"/First message; Branch/Base "Latest default branch from the remote"; Auth lines). Submit disabled with hint when GitHub has no selection ("Select a GitHub issue or pull request.") or Linear ID is empty ("Enter a Linear issue ID."); busy "Creating...". After any create: `afterCreate` → refresh inventory and select the new workspace.

### 8.5 Workspace actions (`dialogs/WorkspaceActionsForm.tsx`) — title "Workspace: <name>"
- Stays open after most actions; single shared busy flag + one error line at the bottom. Sections:
  - **Lifecycle**: "Rename to" (initial name) → Rename (`rename_workspace{workspace,new_name}`, closes); "Duplicate as" (initial `<name>-copy`) → Duplicate (`duplicate_workspace{workspace,new_name,branch}`, closes); Archive / Restore (no confirm here).
  - **Branch**: one "Branch" input + Create (`create_branch`), Checkout (`checkout_branch`), Rename branch (`rename_workspace_branch{new_branch}`), Delete branch (`delete_branch`).
  - **Linked directories**: "Link directory from workspace" input (target workspace name) + Link (`link_workspace_directory{workspace,target}`) / Unlink (`unlink_workspace_directory`); list from RPC `list_linked_directories{workspace}` → rows target + link_path.
  - **Default agent**: chips for `providersStore.launchable()` (tier badge + tooltip "<name> runs with reduced capabilities") → "Set default" (`set_default_agent_provider{workspace,provider}`). Initial selection is hard-coded "codex", not the workspace's current default.
  - **Danger zone**: "Delete (remove worktree)" → `delete_workspace{workspace, remove_worktree:true, delete_branch:true}` (no confirm here), closes.
- No empty-string validation on rename/duplicate/branch fields (the daemon's error is shown).

### 8.6 New background task (`dialogs/BackgroundTaskForm.tsx`) — title "New background task" (opened from Dashboard)
- "Task for the agent" textarea (5 rows, required); "Agent" native `<select>` hard-coded Codex/Claude; "Extra agents (optional)" comma-separated provider keys; checkboxes "Run configured checks when the agent finishes" (default on), "Commit, push, and open a pull request (uses local gh auth)" (default off) → reveals "Open it as a draft pull request" (default on). Submit "Start in background"/"Starting…" → RPC `start_background_task{input:{repository, prompt, provider, run_checks, open_pr, draft_pr, extra_agents:[{provider}]}}` then `actions.refreshInventory()`.

### 8.7 New Archductor / targets (`dialogs/ArchductorForms.tsx`, `ArchductorTargetPicker.tsx`)
- **New Archductor** (wide): "Name" (placeholder "Release Captain", required; Enter submits); "Agent" segmented radio group from launchable managed providers excluding shell (fallback Claude/Codex; default = prefs.defaultProvider if offered); "Standing instructions" textarea (optional, sent as first message); "Watch" chips (TargetChip per chosen target) + "Choose…" which swaps the dialog body for the target picker ("Use these targets"). Submit "Create Archductor"/"Creating…" → `archductorsStore.create({name, provider, targets, message})` then `nav.selectArchductor(id)`.
- **Targets dialog** title "What should <name> watch?": the picker with "Save targets"/"Saving…" → `archductorsStore.setTargets(id, specs)`; "This Archductor no longer exists." fallback.
- **Picker**: filter input "Filter workspaces and chats"; list grouped by repository (non-archived workspaces; workspaces of unknown repos get their own group) with a tri-state checkbox row per workspace (`role="checkbox"`, aria-checked true/mixed/false; hint text from `workspaceHint`) and an indented checkbox row per non-shell chat (title or "Chat #id"; "implied" state when the whole workspace is picked: `aria-disabled`, tooltip "Covered by the whole workspace. Unpick the workspace to pick single chats."). Empty: "No open workspaces to watch yet." / "Nothing matches the filter.". Footer: selection summary text, Cancel, Save. Hint: "A workspace covers all its chats, including ones started later. Pick single chats to watch just those."

### 8.8 Confirm / prompt (`dialogs/ConfirmForm.tsx`)
- Message, optional single text input (autofocused via `setTimeout 0`; Enter confirms; confirm disabled while trimmed value is empty), Cancel + confirm button (destructive style optional). `onConfirm(trimmedValue?)` then closes. Enter does **not** confirm a plain (no-input) confirm unless the focused button is activated. Used by: workspace rename/duplicate/archive/delete, remove project, running-agent transfer, Archductor rename/delete, layout save-as/rename/delete, and other pages.

### 8.9 Sync skills — see §9.4.

---

## 9. Setup gate / readiness / skills sync

### 9.1 Setup store (`store/setup.ts`)
- RPC `get_setup_readiness{recheck}` → `setup_readiness{report: SetupReport}`; `check()` (recheck:false) at boot and after every client switch; `recheck()` (true — daemon refreshes its process environment first). `blocked()` = report present and `!complete`. Report fields used: `complete`, `rows[]{name, detail, state: ready|action|missing, required, action?}`, `feedback`, `refresh_error`, `file_access[]{root, state, detail, registered}`.

### 9.2 Blocking modal (`components/SetupModal.tsx`)
- Shown when `blocked()` **or** "file access only" (some `file_access` probe is `denied` and every non-ready row has `action === "grant_file_access"`), unless file-access-only and dismissed this run (`:88`). Scrim is **not** click-dismissable, no Escape, no close button; it does not trap focus or inert the background.
- Content: title "Finish setup"; copy varies: local default "Archductor needs the GitHub CLI and at least one signed-in coding agent before chat features can run."; file-access "Archductor needs permission to read the folders your repositories live in."; remote "These tools are checked on the remote daemon at <addr>, not on this machine. Install or authenticate them there, or disconnect to use this machine instead."
- `SetupStatusList` rows; `PermissionCard` for `file_access` probes (polls via `setupStore.recheck`); feedback line (`report.feedback` or "Checking your setup…"); error line (thrown error, or `"<refresh_error> Restart Archductor if the tool was just installed."`).
- Buttons: **Not now** (file-access-only; dismisses for this run only); **Disconnect** (when the remote comes from the saved profile: IPC `remoteDaemon.clear()` then recheck; error "Could not disconnect from the remote daemon."); when pinned by env an explanatory line "ARCHDUCTOR_ARCHCAR_REMOTE points this app at <addr>; unset it to use this machine."; **Recheck**/"Checking…" (disabled while checking/busy).
- Before the first report arrives the modal is hidden (report null → not blocked), so the app is briefly usable at boot.

### 9.3 Readiness rows (`components/SetupReadiness.tsx`)
- Row: state pill "Ready" | "Action" | "Missing"; name + detail (both from the daemon); class by state/required; **Install ↗** link button for non-ready rows whose name is in the hard-coded map: GitHub CLI → https://cli.github.com/, Codex → https://developers.openai.com/codex/cli, Claude → https://docs.anthropic.com/en/docs/claude-code, OpenCode → https://opencode.ai/.
- `SetupReadinessCard` (Settings): "System readiness", status text ("GitHub and a launchable agent provider are ready." / feedback / "Check host tools and provider auth."), pill "Ready"/"Action required", rows, "Recheck tools"/"Checking...".

### 9.4 Sync skills and MCP servers (`components/SyncSkillsDialog.tsx`; opened from Settings › Skills card)
- RPC `get_sync_plan{selection:{}}` once for the full inventory → `sync_plan{plan:{providers[], skills:{name:[providers]}, mcp_servers:{name:[providers]}, skill_providers?, mcp_providers?, actions[]{item, provider, target, overwrite}}}`; a second keyed `get_sync_plan{selection:{skills[], mcp_servers[], providers[]}}` re-fetches the preview on every checkbox change.
- UI: hint "Writes to the agent config on **this machine|<client label>**. Nothing is deleted; replaced files are backed up alongside the original."; "Reading providers…" while loading; "Sync into" provider checkboxes; one checkbox row per skill ("Skill") / MCP server ("MCP server") with state "in sync" or "adds to <providers>"; preview list "item → provider  <target path> [overwrite]" or "Nothing to write — every provider already matches."; Cancel; primary "Sync N change(s)"/"Syncing…" (disabled when 0 actions).
- Apply: RPC `apply_sync{selection}` → `sync_applied{applied[]}` → toast "Everything was already in sync." / "Synced N item(s)." and close; errors toast "Sync failed." / "Sync failed: <msg>". A failed plan fetch leaves the dialog on "Reading providers…" forever (no error state).

---

## 10. Toasts, generic controls, icons

### 10.1 Toasts (`store/toasts.ts`, `components/Toasts.tsx`)
- Bottom-right stack; `push(message, kind="info", ttlMs=6000, action?, onDismiss?)`, `error(message, ttlMs=8000)`; `ttlMs<=0` = sticky. Each toast: message, optional action button (runs then dismisses), ✕ dismiss (title "Dismiss"). Error kind gets `toast-item-error` styling. Dismiss is two-step: mark `leaving` (exit animation class) then remove after **160 ms**; double-dismiss guarded; `onDismiss` fires once. No dedupe, no max count, no pause-on-hover, no `role="status"`/`aria-live`.
- Known durations: default 6 s info / 8 s error; creation-base warning 15 s (`actions.ts:65-69`); layout sync failure 8 s with Retry.

### 10.2 CompactSelect (`components/CompactSelect.tsx`)
- Custom dropdown: trigger button (optional icon, selected label, chevron-down; `aria-haspopup="listbox"`, `aria-expanded`, title). Menu is portalled to `<body>`, `position: fixed`, min-width = trigger width; placement **"up" (default)**: bottom edge 5px above the trigger, left-aligned; **"down"**: 5px below, right-aligned (≥8px from the right edge). Anchor rect captured only at open (not updated on scroll/resize).
- Options `{value,label,group?}`; a group header is rendered when the group changes; classes for active (selected) and focused (cursor) options; `role="listbox"`/`option`, `aria-selected`.
- Keyboard on the trigger: closed → ArrowUp/Down open with the cursor on the selected option; Enter/Space toggle; open → ArrowUp/Down (wrap), Home/End, Enter/Space select. Escape or pointerdown outside (trigger root or menu) closes. Focus stays on the trigger (menu has tabIndex −1, no `aria-activedescendant`).

### 10.3 Other shared primitives
- `ResizeHandle` / `SplitHandle` (§2.1, §4.5), `PeekCard` (§2.9), `ContextMenu` (§7), `Modal` (§8.1), `lib/keyboardList.nextListIndex` (wrapping next/previous/first/last index used by ContextMenu and CompactSelect).
- `lib/relativeTime.relativeTime(value, now)`: accepts ISO or epoch (digit strings < 1e11 are **seconds**); "just now" (<1 min), "Nm ago", "Nh ago", "Nd ago" (<7 d), else `YYYY-MM-DD`; future clamps to "just now"; unparseable returned verbatim. (A second, different implementation `relTime` lives in `dialogs/DialogShared.tsx:70-87`: y/mo/w/d/h/m units, empty string on bad input.)
- `lib/text.titleCaseWorkspace`.

### 10.4 Icons
- `components/Icon.tsx`: **59** named inline SVG icons (`IconName` union `:3-62`), geometry copied verbatim from **Lucide** (`lucide-static@1.34.0`, ISC): 24×24 viewBox, `fill:none`, `stroke: currentColor`, stroke-width 2, round caps/joins; default class `ui-icon`; `aria-hidden` unless a `title` is passed (then `role="img"` + `<title>`). `sidebar` duplicates `panel-left`. Names: alert, alert-circle, arrow-left/right/up/down, arrow-up-circle, arrow-down-circle, arrow-right-circle, bolt, brain, circle-dashed, circle-dot, circle-help, circle-slash, circle-x, circle-check, git-branch, git-merge, git-compare, git-pull-request, loader-circle, chevron-down/left/right/up, cloud, external, file, file-code, file-text, folder, gauge, grip-vertical, history, layout-dashboard, monitor, panel-left, panel-right, paperclip, pencil, play, plus, ellipsis, refresh, search, send, sidebar, settings, trophy, square, terminal, users, wrench, radar, eye, message-circle, check, x.
- `lib/materialFileIcons.ts`: file/folder icons from the **`material-icon-theme`** npm package — its `material-icons.json` manifest plus every `icons/*.svg` eagerly globbed as URLs at build time (~1,000+ SVGs bundled). `materialFileIcon(path)`: exact lower-cased filename → longest multi-part extension → default `file`; `materialFolderIcon(path, expanded)`: folder-name map (separate expanded set) → default. Returns `{src, title: iconId}`. `pages/WorkspaceTabs.tsx:2` also imports `github-actions-workflow.svg` from the same package as the GitHub Actions logo.
- Text glyphs used as icons: window controls `─ ▢ ✕`, dialog/toast close `✕`, shortcuts help `×`, reload `⟳`, check glyphs `✓ × • ○`, local check `⌘`, "Install ↗", menu check "✓ ".

---

## 11. Store / actions / reducer

### 11.1 `store/actions.ts` — every exported action → RPC(s)
All use `send` (follows the client switcher) unless noted; `ensureOk` throws `Error(res.message)` on `{type:"error"}`; most log via `logAction` and finish with `refreshInventory()` = `list_workspaces` + `list_repositories` (**not** the snapshot RPC, and without chat lists).
| action (line) | RPC(s) sent | after |
|---|---|---|
| `refreshInventory` (25) | `list_workspaces`, `list_repositories` | — |
| `daemonUpdateStatus(transport)` (385) | `get_update_status` → `update_status{status}` | — |
| `updateDaemon({force,pollMs=1000,timeoutMs=60000,transport,stillTargeted})` (403) | `apply_update{force}` → `update_applied{update}`; then polls `get_update_status` until `current_version === to_version` | refreshInventory; errors "switched daemons during the update…", "the daemon did not come back on vX within a minute; check its service" |
| `setDaemonAutoUpdate(enabled)` (443) | `set_auto_update{enabled}` | returns status |
| `finishBundledDaemonUpdate` (456) | via `sendLocal`: `get_update_status`; if `channel==="desktop_app" && restart_pending` → `updateDaemon` (never forced) | swallow errors |
| `revealPanel(panelId,{activate})` (470) | none (layout): add if hidden → uncollapse its leaf → activate (unless `activate:false`) → focus `[data-panel-id]` | may fork+autosave preset |
| `addRepository` (481) | `add_repository{path,name,remote_name,default_branch}` → `repository_added{name}` | refresh |
| `cloneRepository` (496) | `clone_repository{url,dest,name}` | refresh |
| `removeRepository` (506) | `remove_repository{repository}` | refresh; if the selected workspace vanished → dashboard |
| `createWorkspace` (517) | `create_workspace{repository,name,branch,base_ref}` → `workspace_created{name,warning?}` | afterCreate |
| `createWorkspaceFromPrompt` (531) | `create_workspace_from_prompt{repository,prompt,name,branch,base_ref}` | afterCreate (not used by the dialog) |
| `createWorkspaceFromPromptMessage` (556) | `create_workspace{name:"",branch:""}`; if prompt: `create_chat_thread`, `ensure_chat_thread_session{…,harness}`, `queue_chat_input{kind:"user"}` | select workspace + thread |
| `importWorkspaceFromRemote` (613) | source (`sendToDaemon`): `list_workspaces`, `list_repositories`, `list_chat_threads`, `get_chat_transcript`, `get_workspace_changes{scope:"uncommitted"}`, `commit_workspace_changes{message:"Transfer <ws> before copying workspace", stage_all:true}`, `push_branch`, `get_recent_commits{limit:1}`; local (`sendLocal`): optional `clone_repository`, `import_workspace_from_remote{repository_url,branch,source_branch,source_commit,base_ref,name,transcript,chat_title,provider}` → `workspace_imported{workspace,thread_id,branch}` | throws `MissingLocalRepositoryError` when the error starts with "no repository here has remote" |
| `transferWorkspace` (723) | both ends `get_remote_access` (identity check); source: `list_workspaces`, `list_repositories`, `list_chat_threads`, `get_chat_snapshot` per thread, `kill_session{session_id}` (→ `session_killed{survivors}`) when forced, `get_chat_transcript`, commit/push as above (message "…before moving workspace"), `get_recent_commits`; target (`sendToClient`): `list_workspaces`, `list_repositories`, optional `restore_workspace`, `get_recent_commits` per candidate, `list_chat_threads`/`get_chat_snapshot` (adoption), `close_chat_thread`, `seed_chat_thread{workspace,transcript,chat_title,provider}`, `clone_repository`, `import_workspace_from_remote`, `create_chat_thread{title:"Transferred chat"}`, `ensure_chat_thread_session`, `queue_chat_input{verbatim:true}`, polling `get_chat_snapshot` every 250 ms up to 60 s; finally source `archive_workspace` | refresh; throws `LiveSourceSessionError` (unforced, live session) and many long refusal messages (mirrors the CLI's `remote transfer`) |
| `forkChat` (1110) | `fork_chat_thread{thread_id,through_timeline_seq,new_workspace?:{}}` → `chat_thread_forked{workspace,thread,created_workspace}` | refresh; select workspace (if new) and thread |
| `createWorkspaceFromIssue` (1137) | `create_workspace_from_issue{repository,issue_number,branch_prefix}` | afterCreate |
| `createWorkspaceFromPullRequest` (1154) | `create_workspace_from_pull_request{repository,pr_number,name,branch}` | afterCreate |
| `createWorkspaceFromLinear` (1173) | `create_workspace_from_linear{repository,issue_id,name,branch,base_ref}` | afterCreate |
| `archiveWorkspace` (1196) | `archive_workspace{workspace}` | refresh (pane closed by WorkspacePanes pruning) |
| `restoreWorkspace` (1202) | `restore_workspace{workspace}` | refresh |
| `renameWorkspace` (1208) | `rename_workspace{workspace,new_name}` | move preset memory, `nav.renameWorkspace`, refresh |
| `duplicateWorkspace` (1225) | `duplicate_workspace{workspace,new_name,branch}` | afterCreate |
| `deleteWorkspace(ws, deleteBranch=true)` (1239) | `delete_workspace{workspace,remove_worktree:true,delete_branch}` | close its pane; dashboard if selected; refresh in `finally` |
| `createBranch` (1263) | `create_branch{workspace,branch}` | refresh |
| `checkoutBranch` (1269) | `checkout_branch{workspace,branch}` | refresh |
| `renameBranch` (1275) | `rename_workspace_branch{workspace,new_branch}` | refresh |
| `deleteBranch` (1281) | `delete_branch{workspace,branch}` | refresh |
| `pushBranch(ws, force=false)` (1287) | `push_branch{workspace,force}` | refresh |
| `resolveInteraction` (1294) | `resolve_provider_interaction{interaction_id,resolution}` | — |
| `resolveReviewThread` (1304) | `resolve_review_thread{workspace,thread_id,resolved}` | — |
| `refreshPullRequest` (1310) | `refresh_pull_request{workspace}` | refresh |
| `mergePullRequest(ws, method?)` (1316) | `merge_pull_request{workspace,method}` | refresh |
| `addReviewComment` (1323) | `add_review_comment{workspace,file_path,line_number,body}` | — |
| `deleteCheckpoint` (1341) | `delete_checkpoint{workspace,checkpoint_id}` | — |
| `linkWorkspaceDirectory` (1346) | `link_workspace_directory{workspace,target}` | — |
| `unlinkWorkspaceDirectory` (1351) | `unlink_workspace_directory{workspace,target}` | — |
| `setDefaultAgentProvider` (1356) | `set_default_agent_provider{workspace,provider}` | — |
| `afterCreate(res)` (1362) | — | 15 s warning toast if `res.warning`; refresh; select the new workspace if its row arrived |
Exports also: `MissingLocalRepositoryError`, `LiveSourceSessionError`, `repositoryUrlTail`, `commitsMatch`, `transferResumeMessage` (pure helpers mirrored from `crates/cli/src/main.rs`).

Other RPCs issued directly by files in this section (not through `actions`): `get_inventory_snapshot` (store/index); `list_workspaces`, `list_repositories` (stores); `list_layout_presets`, `save_layout_preset`, `delete_layout_preset`, `set_project_default_preset`, `get_settings` (layoutPresets); `get_setup_readiness` (setup); `list_workspace_files` (palette); `list_repository_branches` (create workspace); `list_linked_directories` (workspace actions); `start_background_task`; `get_sync_plan`, `apply_sync`; `list_todos`, `add_todo`, `list_checkpoints`, `create_checkpoint`, `restore_checkpoint`, `compare_checkpoint`, `get_workspace_processes`, `get_run_log`, `get_spotlight_status`, `start_spotlight`, `stop_spotlight`, `run_workspace_script`, `stop_workspace_script`, `recover_workspace_lifecycle_jobs`, `list_workspace_timeline`, `get_checks_summary`, `get_pull_request_readiness`, `list_workspace_checks`, `list_workflow_runs`, `create_chat_thread`, `get_workspace_git_action_prompt`, `ensure_chat_thread_session`, `queue_chat_input` (WorkspaceTabs); reducer: `get_session_screen`, `get_chat_snapshot`, `get_chat_projection`, `list_provider_interactions`, `get_chat_plan`.
Electron IPC (not daemon): window minimize/toggleMaximize/close, onWindowFocus, onEventsReconnected, connectEvents, selectFolder, listGithubRepos, listGithubWork, repoAvatar, openExternal, clients list/add/activate/remove/rename/discoverTailscale, remoteDaemon get/clear, notify.

### 11.2 `store/reducer.ts` — daemon events → mutations
Events are payload-light notifications; most trigger a re-pull. Before the switch, every event: (a) may raise an **OS notification** (`notify`) via `notificationForArchcarEvent`, suppressed when the window is focused and the event's chat is on screen (or has no thread id) (`:290-302, 320-323`); (b) if in `ATTENTION_EVENTS` (`turn_completed, session_error, session_exited, provider_interaction_requested, provider_interaction_resolved, background_task_updated, chat_queue_updated, inventory_changed`) → `attentionStore.invalidate()` (debounced `list_attention`).
| event | mutation |
|---|---|
| `session_messages_updated{thread_id}` | coalesced chat refresh (≤ one per **250 ms** per thread) |
| `chat_plan_updated{thread_id,plan_mode,plan_path?}` | `chatStore.setPlanMode/setPlanPath` directly |
| `chat_queue_updated{thread_id}` | coalesced chat refresh (no inventory) |
| `session_started{thread_id,session_id,workspace,kind,replayed?,ready?,runtime_state?}` | kind `shell` → `terminalStore.attachSession` + `get_session_screen`; else `chatStore.setSession({status: ready?"ready":"starting", runtime_state, ready})`, clear a stale `failed` phase, record busy for the turn-sound detector; then workspace refresh |
| `session_exited{session_id}` | `chatStore.markSessionExited` (+ turn-sound observe); full inventory refresh |
| `provider_interaction_requested{interaction}` | `interactionsStore.request`; immediate chat flush |
| `provider_interaction_resolved{interaction}` | `interactionsStore.resolve`; turn-sound observe |
| `session_screen_updated{session_id}` | `get_session_screen` → `terminalStore.setScreen` |
| `session_ready{thread_id,session_id}` | phase `ready`; session `{status:"ready", runtime_state:"idle", ready:true}`; chat refresh; workspace refresh |
| `turn_completed{thread_id}` | `noteTurnCompleted`; **immediate** chat flush and inventory flush |
| `session_error{thread_id?,message}` | phase `{kind:"failed", message}` |
| `background_task_updated` | inventory refresh |
| `summary_updated{workspace}` | `intelStore.refreshWorkspaceIntel` |
| `task_updated{workspace}` | intel refresh + inventory refresh |
| `workspace_renamed{old_name,new_name}` | `prefsStore.renameWorkspacePreset` → `nav.renameWorkspace` → inventory refresh |
| `chat_thread_renamed{thread_id}` | workspace refresh (thread list) |
| `workspace_git_changed{workspace}` | `gitRevisionStore.bump(workspace)` (mounted Changes/diff/PR surfaces re-read) |
| `inventory_changed{scope,workspace?}` | scope `repositories` → inventory refresh; with workspace → git revision bump + workspace refresh; else inventory refresh |
| `archductors_changed` | `archductorsStore.refresh()` |
| anything else | ignored |
- **Chat refresh** (`refreshThreadSnapshot`, `:46-106`): parallel `get_chat_snapshot{thread_id, include_provider_events:false}`, `get_chat_projection{thread_id, limit}`, `list_provider_interactions{thread_id, pending_only:true}`, `get_chat_plan{thread_id}` → `chatStore.applySnapshot`, `setProjection(items,total_top_level,active_subagent_count,leading_user_turn)`, `interactionsStore.setPending`, plan mode/path. One in-flight pull per thread + at most one queued follow-up. Projection window = `TIMELINE_WINDOW_SIZE`, widened by `expandThreadProjection` (+`TIMELINE_WINDOW_STEP`, sticky for the session). `loadThread(id)` = immediate flush.
- **Inventory refresh** (`:170-249`): single trailing-only coalescer (**250 ms**); runs `list_workspaces` first (awaited), then `threadsStore.refreshMany` for the owed workspaces (`"all"` non-archived, or a set). Note: these event-driven refreshes re-read workspaces and chat lists but **not repositories** (`runInventoryRefresh` never calls `repositoriesStore.refresh`), even for `inventory_changed{scope:"repositories"}`.
- Stores: `workspacesStore` (`byName`, `order`, `loaded`; `setAll` reconciles; `patch`; field mapping snake→camel at `store/workspaces.ts:52-79`), `repositoriesStore` (`byName`, `order`; `hide(names)` unused by shell files), `prefsStore` (§12 storage), `toastsStore`, `dialogs`, `uiStore.helpOpen`.

---

## 12. Surprising / easy to miss

1. **No tab strip, misnamed files**: `pages/WorkspaceTabs.tsx` contains inspector panels; comments in several places still say "tabs" (`restoreTabsForActiveDaemon`, `tabRealm`, `awaitingTabRestore`, `persistTabs`) for what are now panes.
2. **Layout is global, not per pane**: both split panes share one layout store; the unfocused pane is chat-only and the focused pane is 1.7× wider (side-by-side). Clicking the other pane swaps which one has the inspector.
3. **Split handles only exist in edit mode**; outside it the workbench cannot be resized at all. The only always-on resize is the sidebar width. The two workspace panes have no divider.
4. **Any structural layout change to a built-in preset silently forks it** to "<Name> (edited)" and autosaves to the daemon (shared with every client) — including just collapsing the right panel (mod+Alt+B / topbar button), hiding a panel from a tab's context menu, or a shortcut revealing a hidden panel.
5. **PR strip height is fixed at 40px** regardless of the stored ratio; collapsed leaves are fixed 36/40px.
6. **Two theme sources**: App applies `prefsStore` theme/accent/density body classes only until `appearanceStore.state.loaded`; the palette changes theme via the daemon appearance store, the `toggle-theme` shortcut via local prefs (which then has no visible effect once the daemon appearance is loaded, and is not persisted — `persistedPrefs` omits theme/accent/density, `store/prefs.ts:110-121`).
7. **Destructive shortcuts without confirmation**: mod+Shift+A archives, mod+Shift+M merges the PR, mod+Shift+Y pushes — immediately, with unhandled promise rejections on failure (`App.tsx:315-329`). The context-menu Archive asks for confirmation; the shortcut and the Workspace-actions dialog do not.
8. **"Create PR" shortcut only calls `refresh_pull_request`** (`App.tsx:310-314`) — it does not create one.
9. `show-uncommitted` and `show-changes` do the same thing; `mod+shift+]`/`[` depend on `e.key` being `]`/`[` while Shift is held, which on US layouts is `}`/`{` — those two defaults likely never match (the mod+Alt+Arrow duplicates do).
10. **`mod` matches Ctrl *or* Meta everywhere** and is displayed as "⌘/Ctrl" on every OS; mod+W (close chat) fires even while typing; other globals are dead while any input is focused. Electron/OS menu accelerators are not involved.
11. `focus-search` focuses the sidebar `<aside>`, not the filter input.
12. **Setup gate**: not shown until the first report arrives; file-access-only variant is dismissable per run; remote variant offers Disconnect. It is a scrim without focus trapping.
13. **Daemon switching** is a first-class state machine: realm-scoped pane persistence, deferred restore, daemon epoch guards on layout saves/loads, placeholder-realm migration of drafts and preset memory. A rewrite needs an explicit "connection identity" concept.
14. Pane restore validates against live inventory and is *owed* (persistence paused) if the inventory pull failed; `WorkspacePanes` retries it when a good inventory lands and re-applies whatever the user opened in between.
15. Workspace rename can come from the daemon (`workspace_renamed`, e.g. agent metadata or PR title) and must atomically move: preset memory → panes/thread memory/selection → inventory.
16. `nav.goToDashboard()` clears the selected workspace but leaves the panes intact; `goToPage("dashboard")` keeps the selection. Sidebar "Dashboard" uses the latter.
17. Sidebar numbered slots and next/prev ignore the filter and archived rows but include workspaces whose repository has no group.
18. Peeks open on keyboard focus immediately, so tabbing through the sidebar pops a card per row; they close on pointerleave with no grace period.
19. Context menu closes on *any* scroll event anywhere (capture), including streaming chat auto-scroll.
20. The palette lists archived workspaces and selecting one opens it in a pane, which `WorkspacePanes` pruning then closes on the next inventory change (the prune effect is keyed on inventory, not panes).
21. Reducer-driven refreshes never re-read repositories; only focus/reconnect/explicit actions do.
22. `actions.refreshInventory` (two list RPCs) and `store/index.refreshInventory` (snapshot RPC + chat threads) are different functions with the same name.
23. `transferWorkspace`/`importWorkspaceFromRemote` are ~500 lines of client-side orchestration duplicated from the CLI (`crates/cli/src/main.rs`), talking to two daemons — a strong candidate to move into the daemon rather than re-port.
24. Window min size 900×600; sidebar max is also capped at 30vw by CSS, so at 900px the persisted width can exceed what CSS allows (CSS wins visually; the stored value is kept).
25. OS notifications are emitted from the reducer for daemon events (suppressed when the chat is on screen in a focused window).

---

## 13. Cleanup while porting

### (a) Hard-coded colours, sizes, radii, durations outside tokens
- Status palette as literal hex in logic: `lib/workspaceStatus.ts:40-47` (`#d97706, #3fb27f, #5b8def, #c39b50, #6a6a6a, #4a4a4a`), applied as inline styles at `pages/Dashboard.tsx:149` and `pages/History.tsx:89`. Accent swatches duplicated from CSS: `store/prefs.ts:49-55` (comment admits it mirrors `styles/theme/15-accent-density.css`).
- Window background literal `#191919` in `desktop/electron/main.ts:235` (must match the theme by hand; wrong for the light theme → dark flash).
- CSS literals in shell surfaces: close-button hover `#b91c1c`/`#ededef` (`styles/layout/02-chrome.css:32-35`); resize-handle fallback `#4b7bec` (`02-chrome.css:95,114`) vs. accent fallbacks `#c39b50` (`styles/layout/13-toasts.css:24`, `styles/layout/12-dialogs.css:141,323`, `styles/final/05-peek-and-keyboard.css:207-227`) vs. `#7c8cff` (`styles/layout/19-command-palette.css:54`) — three different "fallback accents"; toast error `#d66` (`13-toasts.css:30`); destructive menu text `#f0a8a8` (`styles/layout/23-context-menu.css:60`); dialog error `#ff6b6b` (`12-dialogs.css:368`); remote badge `#8fb4dc` (`final/05-peek-and-keyboard.css:161`); light-theme pane chrome `#5c5c5c`/`#1c1c1c` (`styles/final/06-workspace-panes.css:117-124`).
- Token aliasing chaos: rules reference two token families with fallbacks, e.g. `var(--lc-border, var(--edge-hairline))`, `var(--lc-text-muted, var(--fg-label))`, `var(--lc-text, var(--fg-heading))` (`final/06-workspace-panes.css:33,61,67`).
- Magic sizes scattered between TS and CSS that must agree by hand: sidebar 280/220/420 (`components/Sidebar.tsx:619`, `lib/panelWidths.ts:9-12`, `styles/layout/02-chrome.css:47-51` incl. `30vw`); chrome band 52px (`02-chrome.css:8`, `styles/layout/03-sidebar.css:8-9`); topbar 46px (`styles/layout/14-topbar.css:5`); window buttons 46×32 (`02-chrome.css:16-17`); reopen button `left:8px; top:60px` (`styles/layout/04-page.css:29-33`); collapsed 40/36px, panel mins 360/220/160/240/80/40 (`lib/panelWidths.ts:13-78`); peek margins 10/10 (`components/PeekCard.tsx:4-5`); context-menu pad 8 and keyboard offset +8/+4 (`components/ContextMenu.tsx:39,104`); select gap 5/8 (`components/CompactSelect.tsx:49-56`); drag ghost +12 (`components/PanelDnd.tsx:49`); hint offsets −4/−7/6 (`components/KeyboardHints.tsx:40-41`); split zone 30% (`final/06-workspace-panes.css:94-105`); focused-pane `flex-grow: 1.7` (`:30`); px-literal counts: `final/04-modular-workbench.css` 105, `layout/12-dialogs.css` 74, `layout/03-sidebar.css` 46.
- Durations as literals: peek delay 300 (`PeekCard.tsx:65`); toast TTLs 6000/8000/15000 and exit 160 "kept in step with" a CSS file by comment (`store/toasts.ts:24-27,38,48`; `store/actions.ts:67`); layout save debounce 250 (`store/layoutPresets.ts:19`); refresh intervals 250/250 (`store/reducer.ts:155,170`); transfer poll 250/60000 (`store/actions.ts:247-248`); update poll 1000/60000 (`:417-418`); CSS `transition: … 80ms ease` (`final/06-workspace-panes.css:92`), `90ms ease` (`final/04-modular-workbench.css:612`). Drag threshold 4 (`components/PanelDndController.ts:11`), min split axis 120 / centre 0.25 (`lib/layout.ts:419-421`), ratio clamp 0.1 (`:149`), keyboard steps 10/40 px and 0.02/0.1 (`lib/resizeHandle.ts:13`, `components/ResizeHandle.tsx:5-6`).
- Inline styles in markup: `style={{ flex: "1 1 auto" }}` (`pages/WorkspaceTabs.tsx:192,334`).
- z-index free-for-all across stylesheets: values 1…3000 with one-offs 101, 102, 220, 1200, 2000, 3000 (grep of `styles/`). The style tree itself is layered override passes (`layout/ → theme/ → charcoal/ → neutral/ → polish/ → final/ → motion/`, 17k lines) where later folders restyle earlier ones (e.g. `.sidebar-chrome` defined in `layout/03-sidebar.css:7`, `theme/04-sidebar.css:8`, `charcoal/02-sidebar.css:15`, `neutral/02-surfaces.css:7,13`, `polish/01-foundation.css:307`, `polish/02-shell.css:42`, `polish/08-light.css:367`). Port from a single token set, not from these files.

### (b) Ad-hoc JSON, stringly-typed data, scattered config
**localStorage keys (all of them in `desktop/src`)**
| key | shape | what is odd | proposed typed fix |
|---|---|---|---|
| `archductor.prefs.v1` (`store/prefs.ts:9`) | JSON `{defaultProvider, defaultModel, sidebarCollapsed, keybindings: string, pinnedWorkspaces: string[], presetByWorkspace: {"<realm>:<ws>": presetId}, turnSound, turnSoundSuppressWhenViewing}` | `theme/accent/density` exist in the type and setters but are **never persisted** (`:110-121`); `keybindings` is a hand-parsed mini-language string; `pinnedWorkspaces` is keyed by bare name (not realm-scoped → pins leak across daemons, not followed on rename); `presetByWorkspace` uses string-concatenated keys with a sentinel prefix `__unassigned__:` filtered on read and write; version in the key name but migrations are ad-hoc in `load()` | One versioned `UiPrefs` struct (serde) in a config file: `keybindings: Map<ActionId, Vec<Chord>>`, `pins: Map<DaemonId, Set<WorkspaceId>>`, `layout_choice: Map<(DaemonId, WorkspaceId), PresetId>`; appearance in exactly one place |
| `archductor.workspacePanes.v2` (`lib/panePersistence.ts:21`) | JSON `{[realm]: {panes:[{workspace}], focused, direction:"right"|"down", threads:{[ws]: number}}}` | whole map re-read and rewritten on every pane/thread change; realm strings `local`/`client:<id>`/`env:<addr>` built by concatenation in `store/clients.ts:63-66`; workspaces referenced by mutable name | `Map<DaemonId, PaneState>` with enum `SplitDirection`, stable workspace ids |
| `archductor.workspaceTabs.v1` (`panePersistence.ts:23`) | legacy `{groups:[{tabs,active}], …}` | read forever as fallback, never deleted | one-time migration then drop |
| `sidebar.width` (`components/Sidebar.tsx:619`, `lib/persistedWidth.ts`) | bare number string | **un-namespaced** key (no `archductor.` prefix, no version); separate from prefs | field in `UiPrefs` |
| `archductor.terminalDock.expanded` (`pages/TerminalDock.tsx:21`) | `"1"`/`"0"` | third boolean encoding style | field in `UiPrefs` |
| `archductor.update.dismissed.v1` (`store/update.ts:17`) | bare version string | fine, but yet another key | field in `UiPrefs` |
- Project default layout is read by **regex-parsing TOML text** returned from `get_settings` (`store/layoutPresets.ts:119-133`) while it is written through a dedicated RPC — ask the daemon for a typed value.
- Layout presets travel as JSON-in-JSON: `layout_json` / `hidden_json` strings inside the record, with `created_at:""`/`updated_at:""` placeholders sent on save (`store/layoutPresets.ts:69-79`). `hidden` is derivable from the tree and the registry yet is stored and re-normalised (`store/layout.ts:32-42`).
- Layout change detection by `JSON.stringify` equality (`store/layout.ts:171`); node ids from `performance.now()` (`lib/layout.ts:31-34`).
- Daemon events are untyped at the use site: every case re-casts `event as {…}` (`store/reducer.ts:331-507`); responses are narrowed by string `type` everywhere with silent fallthrough to empty data (e.g. `pages/WorkspaceTabs.tsx:34-38`).
- Error classification by message text: `imported.message.startsWith("no repository here has remote")` (`store/actions.ts:694,1029`), `committed.message === "stage at least one file before committing"` (`:93`), `err.message.startsWith("switched daemons")` (`:433`); transfer state detected by a message prefix `"This conversation moved from daemon "` and `source === "fork"` (`:105,129`). Needs error codes / typed variants.
- Stringly-typed status vocabularies compared ad hoc: workspace `status` `"archived"` (many sites), PR check words `success|passed|passing|pass|failing|failed|failure|error|pending|running|queued` (`lib/workspacePrAction.ts:177-186,268`), session states set (`store/actions.ts:101`), provider keys `"codex"`/`"claude"`/`"shell"` hard-coded (`dialogs/BackgroundTaskForm.tsx:81-82`, `dialogs/WorkspaceActionsForm.tsx:23`, `pages/WorkspaceTabs.tsx:462,469`, cast `as "codex" | "claude"` at `store/actions.ts:314`).
- Timestamps typed `string` but are epoch seconds (`lib/relativeTime.ts:10-13`); threads sorted by `Number(updated_at)` (`store/actions.ts:199`), checkpoints/timeline print raw `created_at` (`pages/WorkspaceTabs.tsx:193,379`).
- Cross-component communication through untyped window `CustomEvent`s: `archductor:close-active-chat`, `:start-review`, `:new-chat`, `:toggle-terminal-dock`, `:open-workspace-menu`, `:open-command-palette` (`App.tsx:258,336,375,379,419`; listeners in `pages/ChatSurface.tsx:222-223`, `pages/TerminalDock.tsx:297`, `pages/WorkspaceTabs.tsx:676`, `pages/CommandCenter.tsx:50`, `components/CommandPalette.tsx:106`) and through DOM queries (`[data-focus-target=…]`, `.ws-pane-focused`, `[data-panel-id]`, `[data-leaf-id]`, `[data-shortcut]`; `App.tsx:186-197`, `store/layout.ts:126-133`). Replace with typed commands/focus handles.
- Install links keyed by display name (`components/SetupReadiness.tsx:7-12`); panel→shortcut map duplicated (`components/PanelLeaf.tsx:16-22`, `components/CommandPalette.tsx:40-46`); `GLOBAL_SHORTCUT_ACTIONS` is a second hand-maintained list beside `DEFAULT_SHORTCUTS` (`App.tsx:44-92`).

### (c) Inconsistent UI copy (target: sentence case; Title Case only for proper nouns)
- **Project vs repository vs repo** for the same thing: sidebar header button "Add repository" (`Sidebar.tsx:725`) opens a dialog titled "Add project" (`Dialogs.tsx:29`) with tabs "Local path"/"Clone from GitHub" and button "Add project"; palette "Add project…" (`CommandPalette.tsx:260`); shortcut label "Add repository" (`lib/shortcuts.ts:106`); menu "Remove project" (`Sidebar.tsx:278`); empty state "No repositories yet" (`Sidebar.tsx:737`); peek eyebrow "Project" (`SidebarPeek.tsx:50`); field "Repository path". Pick one (recommend "repository").
- **Client vs daemon vs machine vs remote**: "Add client…", "Manage clients…", "Current client" (`ClientSwitcher.tsx:43,47,66`); "This machine", "Remote machine", "This device" (`:24,75`); "local daemon" (`:58`); "Could not reach that daemon" (`AddClientForm.tsx:48`); "Copy to this machine", "Transfer to <x>…" (`Sidebar.tsx:187,196`); "remote daemon" (`SetupModal.tsx:101`).
- **Title Case that should be sentence case**: "Open in Split Right", "Open in Split Down" (`Sidebar.tsx:177-178`); drop zones "Show Here", "Split Right", "Split Down" (`WorkspacePanes.tsx:55,61,64`); "Add Todo" (`WorkspaceTabs.tsx:80`); "Fix Checks", "Create PR" (`lib/workspacePrAction.ts:264,193`); "Reset to Code" is fine only because Code is a preset name. Mixed in one menu: "Pin to top" beside "Open in Split Right".
- **Same panel, different names**: panel title "Summary" (`lib/panelRegistry.ts:66`) vs shortcut label "Show notes" (`lib/shortcuts.ts:134`); panel "Processes" (`panelRegistry.ts:73`) vs its heading "Runtime" (`WorkspaceTabs.tsx:318`); "Toggle right sidebar" (`shortcuts.ts:111`) vs "Show right panel"/"Collapse right panel" (`CommandCenter.tsx:81-82`); "Next tab"/"Previous tab" (`shortcuts.ts:99-102`) for action ids `next-panel`/`prev-panel`; "Focus sidebar" for action `focus-search`; "New chat tab"; "Toggle terminal panel" vs "dock".
- **Ellipsis and punctuation inconsistencies**: "Creating..." (`CreateWorkspaceForm.tsx:166`), "Checking..." (`SetupReadiness.tsx:92`), "Add todo..." (`WorkspaceTabs.tsx:74`), "Recovering stale process state..." (`:297`) use three dots; "Working…", "Connecting…", "Checking…", "Syncing…", "Loading…" use `…`. Close glyph is `✕` in dialogs/toasts but `×` in shortcuts help (`ShortcutsHelp.tsx:15`). Menu items "Delete" (workspace, opens a confirm, no ellipsis; `Sidebar.tsx:247`) vs "Delete…" (Archductor; `archductorMenu.ts:62`); "Archive" opens a confirm without "…".
- **Developer jargon shown to users**: "Pinned by ARCHDUCTOR_ARCHCAR_REMOTE" (`ClientSwitcher.tsx:79`) and "ARCHDUCTOR_ARCHCAR_REMOTE points this app at … unset it" (`SetupModal.tsx:133`); "Requires LINEAR_API_KEY in archcar environment" (`CreateWorkspaceForm.tsx:153`) — "archcar" is the internal daemon name; "Is gh installed & authed?" (`AddProjectForm.tsx:115`, `CreateWorkspaceForm.tsx:266`); "Needs gh", "Needs key", "Not checked" pills (`CreateWorkspaceForm.tsx:119-123`); "Delete (remove worktree)" (`WorkspaceActionsForm.tsx:146`); "Recover stale processes", "Recovered N lifecycle job(s) and reconciled M stale process record(s)." (`WorkspaceTabs.tsx:305,330`); "Spotlight testing: active|off" (`:335`); raw rows "#<id> <status>" (`:65`) and "#<id> <epoch seconds> - <message>" (`:193`); lower-case internal error strings surfaced verbatim in toasts via `"<Label> failed: <message>"`, e.g. "workspace creation returned no name", "could not list remote workspaces" (`store/actions.ts:567,627`), and paragraph-long transfer refusals mentioning "-v2 forms", "re-seeding" (`:899,937,948,1048`); "Layout kept locally, but could not sync" ; checks statuses lower-cased with underscores replaced (`WorkspaceTabs.tsx:391-394`); "local" (`:454`).
- **Branch placeholder exposes legacy prefix** "e.g. lc/auth-refactor" (`CreateWorkspaceForm.tsx:227`); class/token prefix `lc-` everywhere is the old product name.
- **Inconsistent verbs for the same action**: confirm buttons "Remove project" vs menu "Delete"; "Hide <panel>" (tab) vs "Collapse panel" vs "Collapse right panel"; "Restore <panel>" (aria-label) vs "Show <panel>" (visible text) for the same item (`lib/layoutControls.ts:16`, `LayoutControls.tsx:230-234`); "Recheck" (modal) vs "Recheck tools" (settings).
- State pills "Action" / "Action required" / "Missing" / "Ready" (`SetupReadiness.tsx:14-18,83`): "Action" alone is not a state.
- "mod" rendered as "⌘/Ctrl" on every platform (`lib/shortcuts.ts:257`); modifiers mix symbols and words ("⌘/Ctrl ⇧ Alt A").

### (d) Duplication, god-files, dead code
- **God-files**: `store/actions.ts` (1,369 lines; ~520 are `importWorkspaceFromRemote`/`transferWorkspace` orchestration "mirroring" Rust in `crates/cli/src/main.rs`, per comments at `:116,133,146,163,189,220,261,859,883,960`) — port by calling one daemon/core routine, not by re-implementing; `components/Sidebar.tsx` (793 lines: transfer flows, three context menus, five components, filter state, slot map); `App.tsx` 190-line keydown `switch` (`:266-427`); `pages/WorkspaceTabs.tsx` (690 lines, six unrelated panels under a wrong name).
- **Copy-paste**: identical "select active workspace + revealPanel" blocks ×5 (`App.tsx:302-309, 381-412`); `runAction`/`run` toast wrappers duplicated (`Sidebar.tsx:49-51`, `archductorMenu.ts:8-10`, plus `lib/shellAction.ts`); `onRecheck` duplicated (`SetupModal.tsx:53-65`, `SetupReadiness.tsx:56-66`); remote-address resource duplicated (`AddProjectForm.tsx:39-46`, `SetupModal.tsx:22-29`); two relative-time formatters (`lib/relativeTime.ts`, `dialogs/DialogShared.tsx:70-87`); two avatar-with-fallback components (`Sidebar.tsx:441-459`, `DialogShared.tsx:89-100`); repo picker and issue/PR picker markup near-identical (`AddProjectForm.tsx:108-154`, `CreateWorkspaceForm.tsx:259-306`); **five popup/menu implementations** with different dismissal and keyboard rules (ContextMenu, CompactSelect, LayoutControls menu, LayoutEditBar add menu, native `<select>` + `<datalist>` in `BackgroundTaskForm.tsx:76-83` / `CreateWorkspaceForm.tsx:229-237`); two resize handles in one file; `refreshInventory` defined twice with different behaviour (`store/index.ts:59`, `store/actions.ts:25`); pane/workspace "live" predicate repeated (`WorkspacePanes.tsx:144-147`, `store/clients.ts:69-72`, `sidebarWorkspaces.ts:22`); every dialog file starts with the same stale copied header comment ("Global modal host. Renders the form…", e.g. `dialogs/ConfirmForm.tsx:6-8`, `AddProjectForm.tsx:14-16`) and two contain a literal `\n` inside a comment (`DialogShared.tsx:10`, `WorkspaceActionsForm.tsx:16`).
- **Dead / vestigial**: page `"review"` never navigated to (`store/nav.ts:32`); `nav.resetWorkspacePanes`, `repositoriesStore.hide`, `actions.createWorkspaceFromPrompt`, `SHORTCUT_HELP` constant (`lib/shortcuts.ts:287-290`, the component rebuilds it), `LEFT_MIN/LEFT_MAX` aliases and unused `otherPanelWidth` (`lib/panelWidths.ts:9-12,30`), `ResizeHandle` edges `left`/`top` (comments reference a removed right panel and "bottom terminal dock"), icon `sidebar` duplicate of `panel-left` (`Icon.tsx:133`), focus fallbacks `.sidebar-search`, `.sidebar-search-minimal` that match nothing (`App.tsx:352`), reducer `default` comment about pages that "exist once those pages exist" (`store/reducer.ts:527-530`), duplicated JSDoc on `selectWorkspace` (`store/nav.ts:275-279`), stale "Task 5 / Task 9" plan references in comments (`lib/layout.ts:531-534`, `store/layout.ts:50`), "GTK parity" comments throughout for an app that no longer exists, legacy storage key reader, `MetricsOverlay` dev overlay.
- No `TODO`/`FIXME` markers in these files — the debt is recorded as long narrative comments instead (many describing past bugs); keep the invariants, drop the archaeology.
- Misleading names to fix in the port: `*Tab*` for panes (`tabRealm`, `restoreTabsForActiveDaemon`, `awaitingTabRestore`), `CommandCenter` (= one workspace view), `WorkspaceTabs.tsx`, `ws-right-tabs`/`ws-right-body` classes on every leaf, `sidePanel` (= last non-chat leaf), "client" (= saved daemon connection).

### (e) Missing accessibility
- **Modal** (`dialogs/DialogShared.tsx:29-41`): no `role="dialog"`, `aria-modal`, `aria-labelledby`; no focus trap; background not inert; focus not restored to the opener; close button has `title` only (glyph `✕` is its accessible name). Same for **SetupModal** (`SetupModal.tsx:89-90`) and **ShortcutsHelp** (`ShortcutsHelp.tsx:10-11`). Only the command palette does this properly (`CommandPalette.tsx:113-128, 359-365`).
- **Context menu** (`ContextMenu.tsx:112-153`): `role="menu"` but DOM focus never enters it, no `aria-activedescendant`, no focus return, `tabIndex` untouched — screen readers get nothing; no type-ahead.
- **CompactSelect**: listbox without `aria-activedescendant` or label; focus stays on the trigger (`CompactSelect.tsx:136-161`).
- **Toasts**: no `role="status"`/`alert` or `aria-live` (`Toasts.tsx:7`); auto-dismiss with no pause; close is a bare `✕` with `title`.
- **Window controls**: glyph-only buttons with `title` but no `aria-label` (`WindowControls.tsx:9-17`).
- Icon-only buttons relying on `title` alone (no `aria-label`): sidebar Back/Forward/Hide sidebar (`Sidebar.tsx:635-655`), "New Archductor", "Add repository", "New workspace", "Clear filter" (`:602-609, 699-705, 711-717, 723-730`), reload `⟳` (`AddProjectForm.tsx:99-106`), check "open" buttons (`WorkspaceTabs.tsx:431-439`); the **reopen-sidebar button has neither title nor aria-label** (`App.tsx:447-453`).
- Sidebar nav buttons have no `aria-current` for the active page (`Sidebar.tsx:661-686`); workspace/Archductor rows expose "selected" only as a CSS class (`:360, 493`); the list has no `role="list"/"tree"` or arrow-key navigation (Tab through every row); status glyphs convey state via `title` on a `<span>` (not reachable by keyboard / AT) (`:381-431`). Project row is a `div tabIndex=0` with no role and no Enter/Space action (`:588-599`), containing a nested button.
- Peek cards are `role="tooltip"` holding structured content, appear on focus with no way to keep them open, and `aria-describedby` points at an element that does not exist until opened (`PeekCard.tsx:97, 112-125`).
- Drag-only affordances: pane grip is a `<span draggable>` with no role/keyboard equivalent in place (`PaneChrome.tsx:26-32`; the sidebar menu is the only alternative); drop zones have no ARIA (`WorkspacePanes.tsx:52-67`); panel rearranging in edit mode is pointer-only (no keyboard move/split) (`PanelLeaf.tsx:164`, `PanelDndController.ts`).
- Dialog tab/segment controls without roles: Add-project tabs (`AddProjectForm.tsx:86-93`), workspace source cards (`CreateWorkspaceForm.tsx:195-207`), provider chips (`WorkspaceActionsForm.tsx:114-131`) — state shown by class only (no `aria-pressed`/`role="tab"`/`radio`); repo/issue pick cards likewise (`AddProjectForm.tsx:137-149`). Inline errors are plain divs (no `role="alert"`, not tied to fields via `aria-describedby`); many inputs rely on placeholder-style labels that are fine, but the repo search inputs have no label at all (`AddProjectForm.tsx:123-128`, `CreateWorkspaceForm.tsx:274-279`).
- Layout edit bar "Add panel" menu: `role="menu"` with no keyboard navigation or Escape handling of its own (`LayoutEditBar.tsx:86-100`). Layout menu preset items use `aria-current` on `menuitem` instead of `menuitemradio`/`aria-checked` (`LayoutControls.tsx:184-199`).
- Keyboard hints layer and Alt-hold are undiscoverable and `aria-hidden`; global shortcuts are disabled in any input with no indication; destructive shortcuts lack confirmation (§12.7).
- Focus visibility/outline and reduced-motion handling live in the layered CSS (`styles/motion/99-reduced.css`); the port should make both first-class tokens rather than overrides.
