# Rune rewrite: parity inventory and work queue

The Archductor desktop app is being rewritten from Electron + SolidJS (`desktop/`)
to Rune (native GPU Rust UI) in `crates/rune-desktop`. This file is the list of
everything the Electron app does, cut into work packages that agents can pick
up in parallel.

Read `docs/rune/ARCHITECTURE.md` (how to add a screen, state, theme, daemon
calls, tests) and `docs/rune/QUALITY.md` (code standards) first. Both are
written by the foundation work; this file assumes their conventions:
one module per screen under `src/screens/<name>/`, shared components under
`src/ui/`, one theme module, one strings module, a headless harness with a
fake daemon.

## How this was produced

Every non-test file under `desktop/src` and `desktop/electron` was read in full
at commit `cc21181`, plus the stylesheet manifests and token files. Nothing was
run: no Electron, no `pnpm`. The Rune facts in Part 3 come from reading the Rune
repository at `62e6d89` without building it.

The detail lives in six appendices. A work package names the appendix
sections it must read; a citation like `A3 §2` means appendix 3, section 2.

| Appendix | Covers |
|---|---|
| [A1](parity/01-main-and-bridge.md) | Electron main process, preload IPC, daemon protocol, transports |
| [A2](parity/02-shell.md) | App root, sidebar, panes, workbench layout, palette, shortcuts, menus, dialogs, setup gate, store actions |
| [A3](parity/03-chat.md) | Chat tabs, timeline, rows and cards, markdown, find, composer, interactions, busy state |
| [A4](parity/04-panels.md) | Files, viewer and editor, diff, Changes, Checks, PR strip, secondary panels, terminal |
| [A5](parity/05-pages-settings.md) | Dashboard, History, Attention, Achievements, Archductors, Settings, appearance, notifications, updates, motion |
| [A6](parity/06-rune.md) | What Rune and rune-kit provide, per-platform status, testing, gaps |

Appendices A1 to A5 each end with a "Cleanup while porting" section. The per-package
cleanup lists below are the short form; the appendix has the citations.

## Rules that apply to every work package

1. **Port behavior, not code.** The Electron source is layered CSS overrides,
   stringly-typed protocol handling and copy-pasted components. Each package
   lists what to fix instead of copy.
2. **Parity means what the app does today.** Part 1 marks features that the
   brief or older docs mention but the app does not have. Do not build those
   inside a parity package. Open an issue instead.
3. **Definition of done, common part.** Every package ships:
   - headless PNG snapshots for each state named in its definition of done,
     in dark and light;
   - element-tree tests asserting roles, labels and focus order;
   - scripted-input tests for each listed behavior, against the fake daemon;
   - no raw color, size, radius, duration or font literal outside the theme
     module, and every user-facing string in the strings module;
   - typed structs and enums for every daemon value it touches, with an
     `Unknown` arm where the daemon set is open;
   - a role, a label and keyboard focus on every interactive element;
   - `cargo fmt`, clippy and the color-literal check clean.
4. **Keep the CLI in line.** These packages change no daemon behavior. Where a
   package recommends a daemon change, it is listed as a follow-up, not as
   scope.

---

# Part 1. Feature inventory

Counts, for orientation: 329 source files and about 36,000 lines of TypeScript;
171 daemon request types and 20 event types in use; 34 IPC channels into the
main process; 8 pages; 12 workbench panels; 9 dialog kinds; 57 shortcut rows;
59 icons plus the Material file-icon set.

## 1.1 Not in the Electron app today

These were named in the brief or in `progress.md`, and the source shows they are
absent. They are not parity work.

| Feature | Evidence |
|---|---|
| Tray or menu-bar item, dock badge | No `Tray` or `app.dock` use. A1 §1.2 |
| Deep links, custom URL scheme | No protocol registration. A1 §1.2 |
| Window state persistence | Every launch opens 1280×800. `electron/main.ts:230-234` |
| Single-instance lock | A second launch is a second process. A1 §1.2 |
| Application menu | None set. Edit, Quit and Window shortcuts come from Electron's default menu, so the Rune app must supply them. A1 §1.2 |
| Native context menus, global shortcuts | All menus are drawn; all keys are window-level. A1 §1.2 |
| OS file drag-and-drop, file-picker attachments | Paste is the only attachment path. A3 §7 |
| Commit box, staging, suggest message, revert, push in Changes | Removed; RPCs remain. A4 §4, §9 |
| Review panel, PR review-thread resolve | Only a Review button and per-file comments. A4 §7.1 |
| Force-push, run-checks, check logs, merge-blocker list in Checks | Only in the unregistered `PrPanel`. A4 §5, §6 |
| Raw TOML settings editor, effective-settings view | Form rows only. A5 §6.7 |
| Image and binary file preview, split diff | A4 §2, §3 |
| Terminal search, links, copy handling, big-terminal mode | A4 §8 |
| Token-by-token assistant text | Prose rows show only when complete. A3 §3 |
| Copy, retry, edit on messages; code-block copy; chat rename; jump-to-bottom; prompt history | A3 §5, §11 |
| Notification click-through, dedupe, in-app off switch | A5 §8.1 |
| Onboarding flow beyond the setup gate and the empty Dashboard card | A2 §9, A5 §1.2 |

## 1.2 Window, process and native integration

| Feature | Behavior | Source |
|---|---|---|
| Main window | 1280×800, minimum 900×600, shown when ready. macOS: native frame with inset traffic lights. Linux and Windows: frameless with drawn minimize, maximize and close at top left | `electron/main.ts:224-291`, `components/WindowControls.tsx` |
| Drag regions | Sidebar top band (52px), workspace top bar (46px), Settings header; buttons inside are excluded | `styles/layout/02-chrome.css`, `14-topbar.css` |
| Keeps running hidden | Timers are not throttled when the window is hidden; chat refresh depends on it | `electron/main.ts:251-258` |
| Lifecycle | macOS stays alive with no window; others quit on last window closed. The daemon is never stopped on quit | `electron/main.ts:1018-1032` |
| Focus signal | On focus gain: refresh inventory, Archductors, git revisions and open chats | `store/index.ts:112-125` |
| Daemon sidecar | Resolve binary (env override, bundled, PATH), spawn detached with the login-shell PATH, wait for the socket. Never spawn when a launchd or systemd unit owns the endpoint; wait up to 20s instead | `electron/archcar.ts:676-824` |
| Transports | Unix socket; Windows loopback TCP with token from a descriptor file; remote TCP with a token line; `ssh … archcar stdio-proxy` | `electron/archcar.ts:248-345, 597-674` |
| Framing | Newline-delimited JSON envelopes, one connection per request, 30s timeout, one long-lived subscribe stream, 500ms reconnect loop, no replay | `electron/archcar.ts:927-986`, `electron/main.ts:366-402` |
| Daemon selection | Env pin, then active saved client, then local; config re-read on every connection so the CLI can redirect a running app | `electron/archcar.ts:351-387, 876-888` |
| Saved clients | `clients.json` and its `remote.json` mirror, shared with the CLI; tokens never reach UI code | `electron/archcar.ts:389-520` |
| Tailscale discovery | `tailscale status --json`, probe port 7420 with a wrong token, prefer SSH | `electron/tailscale.ts` |
| Phone pairing QR | Built in the main process and shown in a separate locked-down window; always about the local daemon | `electron/pairing.ts`, `electron/main.ts:409-471` |
| Folder picker | The only native dialog | `electron/main.ts:697-709` |
| OS notifications | Title and body only; four triggers; suppressed when the chat is in view in a focused window | `lib/eventNotifications.ts`, `store/reducer.ts:290-323` |
| Do-not-disturb | GNOME only; gates the chime, not notifications | `electron/doNotDisturb.ts` |
| Open external | http, https and mailto go to the browser; paths go to the OS handler; Cursor and VS Code launch by command; all refused for local paths under a remote daemon | `electron/main.ts:842-893`, `lib/openWith.ts` |
| Link policy | No link may replace the app UI; unknown schemes are swallowed; workspace file links open in the file tab | `lib/externalLinks.ts`, `electron/externalNavigation.ts` |
| macOS file access | Open the Full Disk Access pane, reveal the daemon binary, restart the daemon | `electron/fileAccess.ts`, `components/PermissionCard.tsx` |
| `gh` and `git` calls from the app | List the user's repositories, list a repository's issues and PRs, owner avatar | `electron/main.ts:711-806`, `electron/githubRepos.ts` |
| App updater | Install in place on macOS, Windows and AppImage; open the release page for deb and rpm; signature-error fallback on macOS; checks at 10s then every 6h | `electron/updater.ts`, `electron/main.ts:895-1002` |
| Logging | `desktop.log` under the state directory: every RPC type, event type and UI action | `electron/main.ts:135-172`, `lib/log.ts` |
| Packaging | App id `ai.perceo.archductor`; bundles `archcar` and `archductor`; AppImage, deb, rpm, dmg, zip, nsis; signed and notarized on macOS | `electron-builder.yml` |

## 1.3 App shell

| Feature | Behavior | Source |
|---|---|---|
| Pages | Dashboard, workspace, History, Settings, Achievements, Attention, Archductor. One mounted at a time. Back and forward history in memory | `pages/index.tsx`, `store/nav.ts` |
| Sidebar | Client switcher; Dashboard, Attention, History; filter box; Archductors section; repositories with workspace rows; Settings and Achievements in the footer. Collapsible, width 220 to 420 persisted | `components/Sidebar.tsx`. A2 §2 |
| Workspace row | State glyph (12 PR and git states, or "chat finished" dot), title-cased name, pinned mark, awaiting-input mark, live-session dot and count, `+A -D` | A2 §2.8, `lib/workspacePrAction.ts` |
| Peeks | Read-only hover cards for workspaces, repositories, the client and Settings rows; 300ms hover or immediate on focus | `components/PeekCard.tsx`, `SidebarPeek.tsx` |
| Client switcher | This machine, saved clients, Tailscale suggestions, add, manage; pinned state under the env override | `components/ClientSwitcher.tsx`, `store/clients.ts` |
| Workspace panes | At most two, side by side or stacked; the unfocused pane is chat only; drag a row onto a pane or use the menu; saved per daemon and validated against live inventory on restore | `lib/workspacePanes.ts`, `pages/WorkspacePanes.tsx`, `lib/panePersistence.ts` |
| Top bar | Breadcrumb, layout menu, Open menu, right-panel toggle, pane grip and close | `pages/CommandCenter.tsx`, `pages/PaneChrome.tsx` |
| Workbench layout | Binary split tree of tabbed leaves; 12 panels; presets Code, Wide, Review, Watch plus custom presets stored on the daemon; project default; editing a built-in forks it | `lib/layout.ts`, `lib/layoutPresets.ts`, `store/layoutPresets.ts`. A2 §4 |
| Layout edit mode | Toolbar with Add panel, Revert, Done; pointer drag of tabs with a 4px threshold, drop preview and insertion caret; split resize handles only in this mode | `components/LayoutEditBar.tsx`, `PanelDndController.ts`, `LayoutNodeView.tsx` |
| Command palette | Mod+K and Mod+P; fuzzy over pages, workspaces, panels, appearance, help, actions and files | `components/CommandPalette.tsx`, `lib/fuzzy.ts` |
| Shortcuts | 57 rows, rebindable by a text string in prefs; Alt-hold hint badges; shortcuts help overlay | `lib/shortcuts.ts`, `App.tsx:238-431`, `components/KeyboardHints.tsx`. A2 §6 |
| Context menus | Workspace row, repository row, Archductor row, client switcher, Open menu, workbench tab, file rows, fork | `components/ContextMenu.tsx`. A2 §7 |
| Dialogs | Add project, add client, sync skills, new workspace, workspace actions, background task, new Archductor, Archductor targets, confirm with optional input | `components/Dialogs.tsx`, `components/dialogs/*`. A2 §8 |
| Setup gate | Blocking modal until GitHub CLI and one agent are ready; file-access variant; remote variant with Disconnect | `components/SetupModal.tsx`, `store/setup.ts`. A2 §9 |
| Toasts | Info and error, timed or sticky, optional action | `store/toasts.ts`, `components/Toasts.tsx` |
| Cross-daemon moves | Copy a workspace to this machine; transfer to another client, with a stop-and-move confirm | `store/actions.ts:613-1108`. A2 §2.11 |

## 1.4 Chat

| Feature | Behavior | Source |
|---|---|---|
| Chat tabs | One strip per workspace; labels from the daemon; dots for "needs input" and "finished"; queue count; close; a workspace always has one chat; closed chats come back from a restore menu | `pages/ChatSurface.tsx`, `pages/chat/ChatTabs.tsx`, `ClosedChatsMenu.tsx`. A3 §1 |
| File tab | One open file per chat surface, shown before the chat tabs | A3 §1, A4 §2 |
| Timeline data | Four parallel RPCs per pull, coalesced to 250ms; newest 2,000 top-level rows; "Show earlier messages" adds 2,000 | `store/reducer.ts:43-175`, `lib/timeline.ts`. A3 §2 |
| Virtualization | Variable-height rows, 1,200px overscan, estimate then measure, per-thread height and anchor caches | `pages/chat/Timeline.tsx`, `lib/virtualRows.ts` |
| Follow bottom and anchoring | Unstick on any upward scroll, restick within 80px; delta-based anchoring when content above changes; per-thread scroll restore | `lib/chatScroll.ts`, `Timeline.tsx:258-404` |
| Message rail | Ticks for user messages beside the scroller, hover preview, keyboard jump; shown from four user messages | `pages/chat/MessageRail.tsx`, `lib/messageRail.ts` |
| Generation loader | Dot-grid wave with "Starting", "Still starting" after 15s, "Generating" | `components/DotGridLoader.tsx`, `lib/chatGeneration.ts` |
| Row types | User bubble, assistant prose, reasoning, and inline cards for command, process, background, error, file, diff, skill, hook feedback, tool, plugin, subagent and nested transcript. Unknown classes are dropped | `lib/chatFormat.ts`, `pages/chat/TimelineItem.tsx`. A3 §3 |
| Card details | Verb and target chip derived from the title; read-only command detection; collapsed by default; ANSI output; diff body; nested subagent rows, newest 50 | A3 §3 |
| Images | Tool-result images under the card; auto-load up to 2 MiB; click to enlarge | `pages/chat/ChatImages.tsx` |
| Markdown | GFM with line breaks, tables, task lists, fenced code with highlighting; raw HTML escaped; images become chips; no math or diagrams | `lib/markdown.ts`, `lib/highlight.ts`. A3 §4 |
| File chips | `{name.ext}` markers in messages become chips that open the file | `lib/fileChip.ts`, `lib/markdown.ts:74-94` |
| Fork | Under the last assistant message of each finished turn: to a new tab or a new workspace | `pages/chat/MessageActions.tsx` |
| Find in chat | Mod+F; searches all history through the projection, paging older rows in; one match per row; row outline | `pages/chat/FindInChat.tsx`, `lib/chatSearch.ts`. A3 §6 |
| Composer input | Rich text with atomic file and command chips; placeholder varies with plan state | `components/RichInput.tsx`, `lib/composerDocument.ts` |
| Mentions | `@` file fuzzy menu (top 8 of the first 1,000 paths); `/` skill menu filtered by provider | `pages/chat/Composer.tsx:107-137, 498-543`, `lib/skillMention.ts` |
| Paste attachments | Files up to 25 MiB each become chips; text over 2,000 characters becomes a file chip | `lib/pasteAttachments.ts`, `Composer.tsx:299-363` |
| Controls | Agent and model select, effort, fast, plan, ask (Claude only); context-used percent; "Waiting for you" | `Composer.tsx:139-210, 587-774`, `lib/models.ts` |
| Sending | Enter queues; Mod+Enter steers the running turn; the button becomes Stop while running; queued list with move, send now, remove | `Composer.tsx:370-495`, `composer/ComposerParts.tsx` |
| Drafts | Per chat, in memory, keyed by daemon and thread | `lib/composerDrafts.ts` |
| New-chat intro | "New chat in {branch}" with chips to attach past chat transcripts and plan files to the next message | `pages/chat/NewChatIntro.tsx`, `lib/newChatContext.ts` |
| Interactions | Permission prompt (allow, allow for session, deny), question wizard, plan approval card with revise-by-typing | `pages/chat/Interactions.tsx`. A3 §8 |
| Busy state and chime | Whole-chat busy includes running subagents; falling edge sets the "finished" mark and plays the chime | `lib/chatBusy.ts`, `store/turnSound.ts`. A3 §9 |
| Watch digest card | "[Archductor watch]" user messages render as a compact card | `lib/archductorWatch.ts`, `pages/chat/WatchCard.tsx` |

## 1.5 Workspace panels

| Panel | Behavior | Source |
|---|---|---|
| Files | Collapsed tree from a flat list capped at 400 paths; Material icons; click opens the file tab; context menu to open in the file manager, Cursor or VS Code | `pages/WorkspaceFiles.tsx`. A4 §1 |
| File viewer | Diff (default), Edit and, for Markdown, Preview. Editor: line-number gutter, highlighting, two-space Tab indent, Mod+S save, in-memory draft stash. Daemon refuses files over 2 MiB, binary or not UTF-8 | `pages/chat/FileViews.tsx`, `lib/indent.ts`, `lib/editorGutter.ts`. A4 §2 |
| Review comments | Per-file list and add form under the diff | `FileViews.tsx:191-255` |
| Diff | Unified only; per-file and per-hunk folding; sticky gutters left out of copy; per-line highlighting; word-level marks for equal-length runs | `components/Diff.tsx`, `lib/diff.ts`, `lib/wordDiff.ts`. A4 §3 |
| Changes | Scope select (All changes, Uncommitted, 15 recent commits) over a flat file list; commit view; tab badge follows the listed count | `pages/WorkspaceChanges.tsx`, `store/changesCount.ts`. A4 §4 |
| Checks | Review status, up to 8 GitHub Actions runs, PR checks or configured local checks; read only | `pages/WorkspaceTabs.tsx:479-626`, `lib/prReadiness.ts`. A4 §5 |
| PR strip | State glyph, PR number chip, title, check tally and one action button that queues an agent prompt; 14 derivation branches; polls while checks run | `pages/WorkspacePrBar.tsx`, `lib/workspacePrAction.ts`. A4 §6 |
| Review button | In the Changes tab bar; queues a review prompt into a chat | `pages/WorkspaceTabs.tsx:630-690` |
| Summary | Agent-written summary with refresh and edit, current-chat context, tasks and todos merged, overlapping sessions | `pages/WorkspaceIntel.tsx:102-414`. A4 §7.7 |
| Context | Branch-local notes and file references, pinned or not | `pages/WorkspaceIntel.tsx:420-568` |
| Todos, Checkpoints, Processes, Timeline | Registered but not in the default layout. Checkpoint restore resets and cleans the tree with no confirm | `pages/WorkspaceTabs.tsx:29-387`. A4 §7.2–7.5 |
| Terminal dock | Setup and Run consoles (run log with ANSI colors, start and stop, queue a draft prompt to chat) and up to 6 shell tabs. Shell output arrives as plain-text screen snapshots, not a byte stream | `pages/TerminalDock.tsx`, `pages/TerminalPanel.tsx`, `store/terminal.ts`. A4 §8 |

## 1.6 Pages

| Page | Behavior | Source |
|---|---|---|
| Dashboard | Five columns: Needs you, Ready, Running, Review, Archived; repository tabs; cards with triage badges and the workspace menu; background-task strip polled every 5s; empty state with "Add repository" | `pages/Dashboard.tsx`. A5 §1 |
| History | All, Active, Archived filters over the workspace list; restore through the row menu | `pages/History.tsx`. A5 §2 |
| Attention | Daemon-ranked queue in three urgency tiers; 2s event debounce, 20s poll, "as of" ticker; rows open the workspace and chat | `pages/Attention.tsx`, `store/attention.ts`. A5 §3 |
| Achievements | Badges by category with five tiers and progress inside the current tier; Discovery tab; all daemon-derived | `pages/Achievements.tsx`. A5 §4 |
| Archductor | Top bar, "Watching" chip strip, then one chat reusing the timeline and composer; create and target-picker dialogs; pause, rename, delete | `pages/Archductor.tsx`, `components/dialogs/Archductor*.tsx`. A5 §5 |

## 1.7 Settings

Settings replaces the sidebar with its own rail: back row, section search, seven
sections and a per-repository list. Source: `pages/Settings.tsx`,
`pages/settings/*`. Detail: A5 §6.

| Section | Contents | Stored in |
|---|---|---|
| General | Default model for new chats; chime on and off; quiet for the chat on screen; one text field per shortcut | App-local prefs |
| Appearance | Theme (system, dark, light), density (3), accent presets (5), 16 color overrides, three font families and sizes, terminal scrollback; explicit Save | Daemon settings, global layer |
| Clients | Saved clients (use, rename, forget, add); background service install with listen address, doctor, token reveal and rotate; MCP registration; pair a phone | Shared client files; daemon host |
| Agents | System readiness rows with recheck; skills count and sync dialog; recovery check | Daemon |
| Usage | Plan quota bars per provider with reset times | Daemon |
| Repository behavior | Global, repository and local layers: prompts, scripts, run mode, workspace defaults, git behavior; prompt pack switch | Daemon settings layers |
| Advanced | App update check and install; daemon update card with auto-update toggle | Main process; daemon |

## 1.8 Appearance and motion

| Feature | Behavior | Source |
|---|---|---|
| Themes | System, dark, light | `store/appearance.ts`. A5 §7.2 |
| Accents | Champagne (default), Ivory, Sage, Steel, Mauve, each with a dark and a light value; or a custom hex | A5 §7.3 |
| Density | Compact (default), cozy, comfortable | A5 §7.4 |
| Color tokens | 16 user-editable semantic colors mapped to CSS variables | A5 §7.5 |
| Fonts | UI, code and terminal families and sizes (9 to 32px); no fonts are bundled | A5 §7.7 |
| Motion | Four durations, three loop lengths, three easings, ten keyframes; reduced motion collapses all of them | `styles/motion/*`. A5 §10 |

---

# Part 2. Work packages

Thirty packages plus the foundation. Each is sized for one agent and about one
day. Ids are stable; refer to them in branch names and PR titles.

How to read a package:

- **Scope** is the behavior to deliver. The appendix sections hold the detail.
- **Read** lists the Electron files. Read them for behavior; do not translate
  them.
- **Daemon** lists the request and event types the package uses. All of them
  exist today in `crates/core/src/archcar/protocol.rs`.
- **Needs** lists packages that must land first. "Soft" means the package can
  be built and tested alone against the fake daemon and wired up later.
- **Done when** adds package-specific checks to the common definition of done
  in the rules above.
- **Hard parts** are the places an agent is likely to lose time.
- **Cleanup while porting** lists what the Electron source does badly in this
  area. Fix these; do not copy them.

Module paths are suggestions. `docs/rune/ARCHITECTURE.md` decides where code
goes.

## 2.1 Order and critical path

```
Day 0   F   Foundation (another agent, in progress)
Wave 1  WP-01* WP-02* WP-03 WP-05 WP-28          start when F lands
        WP-04*                                     start when WP-02 lands
Wave 2  WP-06 WP-07 WP-08* WP-09* WP-12..WP-27     start as their needs land
        WP-10* WP-11*                              start when WP-09 fixes the row model
        WP-23* WP-25*                              start when WP-10 / WP-24 land
Wave 3  WP-29* WP-30*
```

`*` marks the critical path: two hard chains of six packages each, which
tie for longest.

- **Chat:** **F → WP-01 → WP-09 → WP-10 → WP-23 → WP-30** (WP-02 and
  WP-11 run beside WP-01 and WP-10 and finish in time).
- **Settings:** **F → WP-02 → WP-04 → WP-24 → WP-25 → WP-30**. Every link
  is a hard need: WP-04 needs WP-02, WP-24 needs WP-04, WP-25 needs WP-24,
  and WP-30 needs everything.

**WP-08** (the panel host every panel plugs into) and **WP-29** (updater and
packaging, unproven in Rune) are the two side chains that can delay the
switch.

Why these:

- WP-01 and WP-02 are needed by almost everything. Until they land, other
  packages can only work against fixtures and local stand-ins.
- WP-09 → WP-10 and WP-11 holds the highest-risk Rune work: a long
  virtualized markdown timeline fed by streaming updates on a
  UI-thread-only frame model. WP-23 (Archductors) reuses WP-10's rows, so
  it cannot start until WP-10 lands.
- WP-04 → WP-24 → WP-25 is low-risk work but strictly sequential: the
  settings shell needs the command and keymap model, and Appearance plugs
  into the settings shell. Start WP-04 the day WP-02 lands.
- WP-08 is not long, but twelve panels integrate through it.
- WP-29 depends on little, but Rune's updater has never performed a real
  install in its own repository. Start its spike in wave 1 even though the
  package finishes in wave 3.

Everything else is parallel. Panels (WP-15 to WP-19), pages (WP-21 and
WP-22) and the remaining settings sections (WP-26 and WP-27, whose need on
WP-24 is soft) are developed as standalone screens in the headless harness
and register with the screen or panel registry, so they do not wait for
each other. The exceptions are the hard needs in the table: WP-16 waits for
WP-15, WP-23 for WP-10, and WP-25 for WP-24.

With enough agents and the one-day-per-package estimate, the shortest
schedule is six working days, set by the two six-package chains above:
F (day 1), WP-01 or WP-02 (day 2), WP-09 or WP-04 (day 3), WP-10 or WP-24
(day 4), WP-23 or WP-25 (day 5), WP-30 (day 6). Any slip on either chain
moves the switch-over day for day.

| Id | Title | Wave | Needs |
|---|---|---|---|
| F | Foundation | 0 | — |
| WP-01* | Daemon client, transports and connection identity | 1 | F |
| WP-02* | Shared UI kit: overlays and controls | 1 | F |
| WP-03 | Client settings model and persistence | 1 | F |
| WP-04* | Commands, keymap, command palette, shortcut help, app menu | 1 | F, WP-02, WP-03 (soft) |
| WP-05 | Appearance engine: themes, accents, density, color overrides | 1 | F, WP-01 (soft) |
| WP-06 | Sidebar | 2 | WP-01, WP-02, WP-03 |
| WP-07 | Workspace panes, navigation history and restore | 2 | WP-01, WP-03 |
| WP-08* | Workbench layout: split tree, presets, edit mode | 2 | WP-02, WP-03, WP-07 (soft) |
| WP-09* | Chat timeline core | 2 | WP-01 |
| WP-10* | Chat rows and cards | 2 | WP-09 row model, WP-02 |
| WP-11* | Composer | 2 | WP-01, WP-02, WP-09 (soft) |
| WP-12 | Chat tabs, closed chats, new-chat intro, fork | 2 | WP-09, WP-02 |
| WP-13 | Agent prompts, plan review, find in chat | 2 | WP-09, WP-11 (soft) |
| WP-14 | Busy state, turn sound, notifications | 2 | WP-09, WP-03 |
| WP-15 | Diff view, Changes panel, commit view | 2 | WP-02 |
| WP-16 | Files panel, file viewer and editor | 2 | WP-02, WP-15 |
| WP-17 | Pull request strip, Checks panel, review button | 2 | WP-01, WP-02 |
| WP-18 | Terminal dock | 2 | WP-01, WP-02 |
| WP-19 | Summary, Context, Todos, Checkpoints, Processes, Timeline panels | 2 | WP-02 |
| WP-20 | Repository and workspace dialogs | 2 | WP-02 |
| WP-21 | Dashboard and History | 2 | WP-02, WP-20 (soft) |
| WP-22 | Attention and Achievements | 2 | WP-02 |
| WP-23* | Archductors | 2 | WP-02, WP-09, WP-10, WP-11 |
| WP-24* | Settings shell, General, Repository behavior, Advanced | 2 | WP-02, WP-03, WP-04 |
| WP-25* | Appearance settings | 2 | WP-05, WP-24 |
| WP-26 | Machines: saved connections, Tailscale, copy and transfer | 2 | WP-01, WP-02, WP-24 (soft) |
| WP-27 | Host setup: service, agents, pairing, skills, usage, setup gate | 2 | WP-01, WP-02, WP-24 (soft) |
| WP-28 | Window chrome and OS integration | 1 | F, WP-02 (soft) |
| WP-29* | App updater, packaging and signing | 3 (spike in 1) | WP-28 |
| WP-30* | Parity sweep, accessibility audit, switch-over | 3 | all |

## 2.2 Foundation

### F. Foundation (not in this queue)

Built by another agent in `crates/rune-desktop`. This queue assumes it
delivers: the crate and binary; central state with message and update; a
daemon connection running as a background task with typed protocol values
from `archductor-core`; a fake daemon for tests; the theme module with tokens;
the strings module; the screen registry; a working sidebar skeleton (filter,
Archductors section, workspaces section); the headless harness (PNG, element
tree, scripted input); `docs/rune/ARCHITECTURE.md` and `docs/rune/QUALITY.md`.

If the foundation lands with less than this, the missing part moves into
WP-01 (connection), WP-02 (controls) or WP-05 (theme).

## 2.3 Wave 1

### WP-01*. Daemon client, transports and connection identity

**Scope**
- Four transports: Unix socket, Windows loopback TCP with token, remote TCP
  with token, and `ssh … archcar stdio-proxy`. A1 §1.14.
- Find or start the local daemon: bundled binary, `PATH`, service-managed
  endpoint, startup wait, in-place reconnect. A1 §1.13.
- Request framing (NDJSON envelopes), 30-second timeout, typed errors. The
  daemon reports failure as a successful reply of type `error`; every caller
  must get a `Result`. A1 §3.2, §4.1–4.3.
- Event stream: subscribe, reconnect, and a full refresh after a gap because
  the stream has no replay. A1 §4.4–4.6.
- Connection identity: one typed id for "which daemon" (`Local`, `Saved(id)`,
  `EnvPinned(addr)`) carried by every request, cache and persisted view
  state. Switching daemon cancels in-flight work by epoch. A1 §4.6–4.7,
  A2 §12 item 13.
- Saved connections file and the active-connection mirror the CLI reads.
  A1 §1.15.
- Environment variables the app honours. A1 §1.22.
- Login-shell `PATH` resolution for spawned tools. A1 §1.20.

**Read** `electron/archcar.ts`, `electron/main.ts` (IPC handlers for
`archcar:*` and `clients:*`), `electron/preload.ts`, `src/bridge/client.ts`,
`src/bridge/protocol/*`, `src/store/clients.ts`, `src/store/index.ts`.

**Daemon** every request passes through here. Owned directly: `subscribe`,
`get_inventory_snapshot`, `get_setup_readiness`. All 20 events are decoded
here into one enum with an unknown arm.

**Needs** F.

**Done when**
- Tests against a fake daemon cover: request and reply on a fresh
  connection each time (the fake closes after one reply, like the real
  daemon), `error` reply mapped to `Err`, timeout, stream drop and
  resubscribe, refresh after reconnect, switch daemon mid-request (the
  stale reply is dropped).
- A test proves the socket path, endpoint file and service-unit parsing come
  from `archductor-core`, not from a local copy.
- An unknown event type and an unknown reply type are tolerated and logged.
- CLI check: the CLI and the app agree on the active connection after the
  app switches it.

**Hard parts**
- Rune has no socket client and no async runtime. Use a background thread
  that owns the stream and reports with `AppHandle::update_if`; batch events
  per frame.
- One connection per request is the daemon's contract, not a client
  choice. `handle_connection` in `crates/core/src/archcar/server.rs` reads
  one request line, writes one reply and returns; a second request on the
  same connection is never read. `subscribe` is the only request that keeps
  its connection, and only to stream events. Open a new connection for
  every request, as the Electron bridge does, and keep the 30-second bound.
  Reusing connections needs a daemon change first and is not part of this
  package.
- ssh failures are only distinguishable by stderr text. Keep the substring
  matching at this one boundary and convert to a typed error there.
- Reconnect in Electron is a fixed 500 ms retry forever. Use bounded
  backoff and surface state to the UI.

**Cleanup while porting**
- `electron/archcar.ts` is a hand port of Rust in `crates/core` (socket
  paths, unit-file scraping, clients file, remote config). Call the core
  crate. Do not port it a third time.
- One address string encodes transport, user, host, port and program and is
  parsed four ways. Parse once into an enum.
- IPC results come in three shapes (throw, `{ok:false}`, bare value). Use one
  `Result<T, AppError>`.
- Errors drive behavior by message substring. Use typed errors.
- Three duplicated RPC handlers, duplicated `shellPath`, state-dir and
  read-file helpers, and types declared two or three times.
- Timeouts, retry intervals, buffer caps and the default port are scattered
  literals. Put them in one constants module.
- User-facing errors carry jargon: "archcar request timed out",
  `ARCHDUCTOR_ARCHCAR_REMOTE is set and overrides saved clients`, cargo build
  instructions. Rewrite as plain sentences in the strings module.
- The same thing is called client, daemon, archcar, server and remote. Pick
  one user-facing noun (this document uses "machine") and use it everywhere.
- See `CLEANUP.md` §1 for the state files.

### WP-02*. Shared UI kit: overlays and controls

**Scope** the shared components every screen uses, each with roles, labels
and keyboard behavior built in:
- Menu and context menu (keyboard open with the menu key and Shift+F10,
  arrow keys, type-ahead, focus return, destructive item style). A2 §7.
- Select and popover list (replaces `CompactSelect`, the closed-chats menu
  popup, native `<select>` and `<datalist>`). A2 §10.2.
- Modal dialog with focus trap and focus return; confirm and prompt forms.
  A2 §8.1, §8.8.
- Toasts with levels, sticky variant, action button, live-region
  announcement. A2 §10.1.
- Peek card (hover and focus card with delay). A2 §2.9.
- Resize handle with keyboard steps. A2 §10.3.
- Tab strip, segmented control, toggle button, icon button, status pill,
  page header, empty state, async-action row (busy, result, error).
- Icon set: 59 app icons and the Material file-icon set. A2 §10.4.
- Relative-time and timestamp formatting (one implementation).

**Read** `src/components/ContextMenu.tsx`, `CompactSelect.tsx`,
`dialogs/DialogShared.tsx`, `dialogs/ConfirmForm.tsx`, `Dialogs.tsx`,
`store/dialogs.ts`, `Toasts.tsx`, `store/toasts.ts`, `PeekCard.tsx`,
`ResizeHandle.tsx`, `lib/resizeHandle.ts`, `Icon.tsx`,
`lib/materialFileIcons.ts`, `lib/relativeTime.ts`.

**Daemon** none.

**Needs** F.

**Done when**
- A gallery screen in the harness shows every component in dark and light,
  with PNG snapshots.
- Element-tree tests: dialog has a dialog role, a label and a trapped focus
  order, and returns focus to the opener; menu moves focus into itself and
  returns it; toast is announced; every icon button has a label.
- Scripted tests: Escape closes the top overlay only; outside click closes a
  menu; a menu near the window edge stays inside the window.

**Hard parts**
- rune-kit already has buttons, inputs, select, combobox, menu, popover,
  dialog, toast, tabs and tree. Wrap them; do not rebuild them. Check each
  wrapped widget's accessibility tree, because several kit widgets have
  tests but no gallery story.
- Native context menus exist on macOS and Windows only. Use the drawn menu
  on all three for one behavior, or wire the Linux fallback. Decide once
  here.
- Overlays in Rune are app-owned state plus a layer vector. Define one
  overlay stack so Escape and focus return have one owner.

**Cleanup while porting**
- Five popup implementations with different dismissal and keyboard rules.
  One menu and one select.
- Three segmented controls, per-page tab strips with borrowed class names,
  per-page hand-built headers, two avatar components, two relative-time
  formatters. One of each.
- Modals have no dialog role, no focus trap and no focus return. Menus never
  take focus. Toasts are not announced. Icon buttons rely on `title`.
- Toast lifetimes, peek delay, menu offsets and keyboard resize steps are
  literals in several files, some "kept in step" with CSS by a comment.
  Theme motion tokens and one constants module.
- Close glyph is `✕` in some places and `×` in others; status glyphs
  `✓ × • ○` are text characters. Use icons with labels.
- The context menu closes on any scroll anywhere, including chat
  auto-scroll. Close only when its anchor moves.

### WP-03. Client settings model and persistence

**Scope**
- One typed, versioned, per-machine settings document that replaces the six
  `localStorage` keys: default agent and model, sound toggles, keymap
  overrides, sidebar width and collapsed state, terminal dock expanded,
  dismissed update version, and per-daemon view state (pinned workspaces,
  layout preset per workspace, panes, last chat per workspace). A2 §13(b),
  A5 §6.9, §12(b).
- Load, validate, migrate by `schema_version`, atomic save, debounce.
- One-time import of the Electron values is not possible from Rust
  (they live in Chromium's storage). Decide and document: start fresh.
- Typed accessors used by WP-04, WP-06, WP-07, WP-08, WP-14, WP-18, WP-24.

**Read** `src/store/prefs.ts`, `src/lib/panePersistence.ts`,
`src/lib/persistedWidth.ts`, `src/store/update.ts` (dismissed key),
`src/pages/TerminalDock.tsx:21,244-250`, `src/store/clients.ts:62-66`.

**Daemon** none. Appearance stays in the daemon (WP-05).

**Needs** F.

**Done when**
- Round-trip, migration and corrupt-file tests. A corrupt file is kept
  aside and reported, not silently overwritten.
- Keys are typed: daemon id is an enum, workspace keys do not rely on
  string concatenation.
- A workspace rename moves its pins, layout choice and last chat.

**Hard parts**
- Electron keys view state by workspace name. Names change. Use the
  daemon's stable id where one exists, and handle `workspace_renamed`
  where it does not.
- Where the file lives must match the platform conventions the CLI uses
  for its own state.

**Cleanup while porting**
- Six keys, three naming styles, three boolean encodings, one key with no
  namespace (`sidebar.width`), one legacy key read forever
  (`archductor.workspaceTabs.v1`).
- `theme`, `accent` and `density` exist in the prefs type and are never
  saved. Appearance has one home (the daemon); remove the copy.
- Pins are not scoped per daemon, so they leak across machines.
- `"<realm>:<workspace>"` string keys with a `__unassigned__:` sentinel.
- Keybindings stored as a free-text mini-language. Store a typed map.
- "v1" was never bumped although the shape changed.

### WP-04*. Commands, keymap, command palette, shortcut help, app menu

**Scope**
- A typed command registry: id, label, default chords, when-enabled,
  handler. Every shortcut, palette entry and menu item is a command.
- The 57 default shortcut rows. A2 §6.2.
- Rebinding stored in WP-03's keymap; conflict detection. A2 §6.1.
- Command palette on mod+K and mod+P: commands, workspaces, chats, files;
  fuzzy ranking; recents. A2 §5.
- Alt-hold hints and the shortcuts help overlay. A2 §6.3, §6.4.
- Application menu. Electron sets none and relies on the default menu for
  Edit, Window and Quit; the Rune app must supply those items.
  A1 §1.2.

**Read** `src/lib/shortcuts.ts`, `src/lib/configuredShortcut.ts`,
`src/App.tsx:44-92,266-427`, `src/components/CommandPalette.tsx`,
`KeyboardHints.tsx`, `ShortcutsHelp.tsx`, `src/pages/settings/shortcuts.ts`.

**Daemon** none directly. Commands call into other packages; destructive
ones use `archive_workspace`, `merge_pull_request`, `push_branch`,
`refresh_pull_request`.

**Needs** F, WP-02; WP-03 (soft).

**Done when**
- A table test lists every command with its default chord and asserts no
  conflicts.
- Scripted tests: open palette, type, run a command; rebind a chord and see
  it take effect and persist; a chord typed in a text field does not fire a
  global command unless the command opts in.
- Element-tree test for the palette (dialog, combobox, listbox, active
  option announced).
- macOS shows a native menu with standard Edit and Window items.

**Hard parts**
- Rune's `Keymap` already supports focus-scoped contexts, chord sequences,
  conflict detection, rebinding and key-cap labels. Use it; do not port
  `lib/shortcuts.ts`.
- Electron treats `mod` as Ctrl or Meta on every OS and shows "⌘/Ctrl".
  Use the platform's primary modifier and show the platform's label.
- With a custom title bar, only macOS gets a native menu bar. On Windows
  and Linux the commands live in the palette and the keymap. See Part 3.
- Electron blocks most global shortcuts while a text field has focus but
  lets mod+W through. Make "fires while typing" an explicit per-command
  flag.

**Cleanup while porting**
- Three shortcuts act with no confirmation and no error handling: archive
  (mod+Shift+A), merge pull request (mod+Shift+M), push (mod+Shift+Y).
  Confirm destructive commands.
- The "Create PR" shortcut calls `refresh_pull_request` and creates
  nothing. Make it do what the button does (WP-17) or remove it.
- `show-uncommitted` and `show-changes` are the same command;
  mod+Shift+] and mod+Shift+[ likely never match on US layouts;
  `toggle-theme` changes a value nothing reads; `focus-search` focuses the
  sidebar, not the filter. Fix or drop each.
- A 190-line `switch` in `App.tsx`, a second hand-kept list
  (`GLOBAL_SHORTCUT_ACTIONS`) and a duplicated panel-to-shortcut map.
- Components talk through untyped window events
  (`archductor:new-chat`, `archductor:toggle-terminal-dock`, …) and DOM
  queries. Use typed commands and focus handles.
- Labels disagree with what they do: "Show notes" opens Summary,
  "Next tab" moves between panels, "Toggle right sidebar" versus
  "Collapse right panel", "Focus sidebar" for `focus-search`.
- The palette lists archived workspaces; opening one is undone by the next
  inventory refresh. Exclude them or open them read-only.

### WP-05. Appearance engine: themes, accents, density, color overrides

**Scope**
- Complete the theme module: dark and light palettes, system-follow, five
  accents (Champagne, Ivory, Sage, Steel, Mauve) with light variants, three
  densities, the type scale derived from one base size, radius, shadow and
  motion scales, status colors, diff colors, tier colors, PR-state colors,
  and a 16-color ANSI palette. A5 §7.
- Read appearance from the daemon (`[customization.view]` and
  `[customization.view.colors]`), including the 16 user-editable color
  tokens, UI and code fonts and sizes, and terminal options. A5 §6.3, §7.1,
  §7.5–7.8.
- Apply changes live to the whole app; follow system dark and reduced
  motion.
- Startup surface color matches the theme (no dark flash in light mode).

**Read** `src/store/appearance.ts`, `src/store/prefs.ts:38-61`,
`src/App.tsx:121-132`, `src/styles/theme/01-tokens.css`,
`theme/15-accent-density.css`, `polish/01-foundation.css`,
`polish/08-light.css`, `polish/09-comfort.css`, `polish/12-dense.css`,
`motion/01-tokens.css`, `motion/03-pr-state.css`, `motion/99-reduced.css`.

**Daemon** `get_settings`, `get_settings_source`.

**Needs** F; WP-01 (soft).

**Done when**
- One PNG of a token sheet per theme × accent × density combination that
  matters (at least dark and light for each accent, and each density once).
- Contrast test: text tokens against their surface tokens meet WCAG AA in
  every theme and accent.
- A test changes the daemon's appearance and sees the next frame use it.
- The color-literal check finds no literal outside the theme module.

**Hard parts**
- The real values are the result of seven ordered stylesheet passes. Read
  the resolved values from the last pass that defines each token
  (`polish/01-foundation.css` and `polish/08-light.css` for most), not
  from `theme/01-tokens.css`, whose literals are dead.
- A Rune theme is a Rust mapping onto `Kit`, not a file format. User color
  overrides need our own loader onto `Kit`.
- Electron bundles no font and uses system stacks. Rune bundles Inter and
  IBM Plex Mono. Decide which is the default and keep the user's font
  setting working. Owner decision; see Part 3.
- Appearance is stored per daemon and so changes when the user switches
  machine. Keep that (parity) but flag it; a per-machine setting may be
  what users expect.

**Cleanup while porting**
- About 405 distinct hex literals against 78 custom properties; the same
  token defined twice with the first definition dead; three "fallback
  accent" colors that disagree with the real accent.
- The accent table exists three times (two TypeScript files and CSS) with
  a "keep in sync" comment.
- Font size written as a pixel literal about 420 times, so the UI font
  size setting moves only some text. One scale from one base.
- Three names for one mono font stack; `--code-size` defined as 12.5 and
  always overridden to 13.
- Density implemented three different ways.
- Two reduced-motion overrides with different values. Make reduced motion
  a property of the motion tokens.
- Status, tier and PR-state colors are literals in feature stylesheets and
  in TypeScript (`lib/workspaceStatus.ts`). Name them as tokens.
- A partial TOML parser in `appearance.ts` and an `accent_color` field
  that is a preset name or a hex string. See `CLEANUP.md` §4.

### WP-28. Window chrome and OS integration

**Scope**
- Window: default 1280×800, minimum 900×600, custom title bar, drag
  regions, traffic lights on macOS, drawn caption buttons on Windows and
  Linux (minimize, maximize or restore, close). A1 §1.1, A2 §1.4–1.5.
- Folder picker dialog. A1 §1.4.
- Open in editor, open with default app, reveal in file manager, open
  external URL. A1 §1.7.
- Link policy: which URLs open outside, which open as file tabs, what is
  refused. A1 §1.8.
- File access guards: local-only actions are disabled when the active
  daemon is remote. A1 §1.9.
- Log file with categories and rotation. A1 §1.19.
- Crash and error handling. A1 §1.21.
- Per-platform branches. A1 §1.23.
- `gh` and `git` calls the app makes itself (repository list, issues and
  pull requests for pickers, avatars). A1 §1.18.

**Read** `electron/main.ts`, `electron/githubRepos.ts`,
`src/components/WindowControls.tsx`, `src/lib/externalLinks.ts`,
`src/lib/openWith.ts`, `src/lib/workspaceOpenApps.ts`,
`src/lib/shellAction.ts`.

**Daemon** none.

**Needs** F; WP-02 (soft, for menus and toasts).

**Done when**
- PNG of the title bar per platform style (macOS inset, drawn buttons).
- Element-tree test: caption buttons have labels; maximize reports
  restored or maximized state.
- Tests for the link policy table (allowed, file tab, refused).
- Tests that local-only actions are disabled and explained when remote.
- Manual smoke on macOS, Windows, and Linux under both X11 and Wayland,
  recorded in the PR. Rune's CI has no compositor.

**Hard parts**
- Rune's `open_url` accepts only http, https and mailto. Editors are
  launched by command today, which still works; any custom-scheme open
  must spawn a process.
- Linux file dialogs need the XDG portal; there is no GTK fallback.
- On X11 and KDE the native frame stays unless the app owns the frame.
- macOS file-access (TCC) behavior belongs to WP-27, but the reveal and
  open paths here hit the same protected folders.

**Cleanup while porting**
- `electron/main.ts` is 1,032 lines of module-level state. Split by
  concern.
- Window background `#191919` is a literal that must match the theme by
  hand. Read the theme's startup surface.
- Caption buttons are text glyphs `─ ▢ ✕` with `title` only, and
  "Maximize" never becomes "Restore".
- The editor registry is split across two files that must agree; platform
  detection uses `navigator.userAgent`. One typed table; compile-time
  target.
- `desktop.log` is unbounded with free-string categories.
- Two functions named `workspaceFilePath` that do opposite things.
- Error toasts like "Open in VS Code failed: spawn code ENOENT". Say what
  the user can do.
- Repository coordinates repeated in three places; avatar size 64
  hard-coded twice with two query spellings.
- Features that would be cheap wins in Rune but are not parity
  (single-instance, window-state restore): open issues, do not add here.

## 2.4 Wave 2: shell

### WP-06. Sidebar

**Scope** finish the foundation's sidebar skeleton.
- Collapse, reopen button, resizable width (220 to 420, default 280).
  A2 §2.1.
- Top row: back, forward, hide sidebar. A2 §2.2.
- Machine switcher. A2 §2.3.
- Navigation group with the active page marked. A2 §2.4.
- Filter box. A2 §2.5.
- Archductors section: rows, state, counts, context menu. A2 §2.6.
- Workspaces section grouped by repository; pinned first; numbered slots
  for mod+1…9. A2 §2.7.
- Workspace row: status glyphs, branch, diff counts, PR state, unread and
  needs-input marks, remote badge. A2 §2.8.
- Peek cards for workspace and repository rows. A2 §2.9.
- Footer. A2 §2.10.
- Row context menus: open, open in split, pin, rename, duplicate, archive,
  delete, open in editor, copy or transfer to another machine, remove
  repository. A2 §2.11, §7.

**Read** `src/components/Sidebar.tsx`, `ClientSwitcher.tsx`,
`SidebarPeek.tsx`, `PeekCard.tsx`, `src/lib/sidebarWorkspaces.ts`,
`src/lib/workspaceStatus.ts`, `src/components/archductorMenu.ts`,
`src/store/repositories.ts`.

**Daemon** `get_inventory_snapshot`, `archive_workspace`,
`restore_workspace`, `rename_workspace`, `duplicate_workspace`,
`delete_workspace`, `remove_repository`; events `inventory_changed`,
`workspace_renamed`, `archductors_changed`, `workspace_git_changed`.

**Needs** WP-01, WP-02, WP-03. Transfer menu items call WP-26.

**Done when**
- PNGs: empty, populated, filtered, collapsed, a row of each status, peek
  open, context menu open.
- Element tree: the list is a tree or list with arrow-key navigation;
  selected row and current page are exposed as state, not only as color;
  status glyphs have text alternatives.
- Scripted: filter narrows rows; pin moves a row to the top and survives
  restart; rename updates the row and keeps its pin; archive asks first.

**Hard parts**
- Numbered slots and next/previous workspace ignore the filter and
  archived rows but include workspaces whose repository has no group.
  A2 §12 item 17.
- The daemon returns archived workspaces in the inventory on purpose; the
  sidebar filters them out.
- Rune's virtual list removes off-screen rows from the accessibility tree
  and Tab order. For a sidebar of realistic size, prefer a plain list.

**Cleanup while porting**
- `Sidebar.tsx` is 793 lines holding transfer flows, three context menus,
  five components and filter state. Split it.
- Status colors are hex literals in `lib/workspaceStatus.ts`. Use status
  tokens.
- "Add repository" opens a dialog titled "Add project"; "Remove project";
  "No repositories yet". Use "repository" everywhere.
- "Open in Split Right" and "Open in Split Down" are Title Case beside
  "Pin to top". Sentence case.
- "Delete" opens a confirm with no ellipsis while the Archductor menu says
  "Delete…". One rule: an ellipsis when the item opens a dialog.
- "Pinned by ARCHDUCTOR_ARCHCAR_REMOTE" shown to users.
- Peek cards open on keyboard focus with no delay, so tabbing pops one per
  row, and close with no grace period. They hold structured content under
  a tooltip role.
- The repository row is a focusable `div` with no role and no key action.
  The reopen-sidebar button has no label at all.
- Sidebar width limits live in TypeScript and CSS (`30vw`) and can
  disagree at small window sizes.

### WP-07. Workspace panes, navigation history and restore

**Scope**
- Pages and routing: dashboard, workspace, history, settings,
  achievements, attention, archductor. A2 §1.2.
- Back and forward history. A2 §2.2.
- Up to two workspace panes, split right or down; the focused pane is
  wider and shows the full workbench; the other shows chat only.
  A2 §3.1–3.2.
- Pane top bar: name, branch, layout menu slot, open-in actions. A2 §3.3.
- Open here, open in split, drop zones, close pane, swap focus.
- Restore panes and last chat per workspace on launch and on machine
  switch, validated against live inventory. A2 §3.4.
- Global listeners in the app root: focus refresh, reconnect refresh.
  A2 §1.3.

**Read** `src/App.tsx`, `src/store/nav.ts`, `src/lib/workspacePanes.ts`,
`src/lib/panePersistence.ts`, `src/pages/WorkspacePanes.tsx`,
`src/pages/CommandCenter.tsx`, `src/pages/PaneChrome.tsx`.

**Daemon** `get_inventory_snapshot`, `list_chat_threads`; events
`inventory_changed`, `workspace_renamed`.

**Needs** WP-01, WP-03.

**Done when**
- PNGs: one pane, split right, split down, drop zones visible.
- Scripted: open a second workspace in a split; focus moves and the
  workbench follows; close a pane; back and forward walk the history;
  restart restores panes and chats; a workspace that no longer exists is
  dropped on restore.
- Element tree: each pane is a labelled region; the pane grip has a
  keyboard equivalent.

**Hard parts**
- Restore is owed, not skipped, when the first inventory pull fails:
  persistence pauses until a good inventory arrives, then whatever the
  user opened in between is re-applied. A2 §12 item 14.
- A daemon-initiated rename must move pane, chat memory and selection
  together. A2 §12 item 15.
- `goToDashboard()` and `goToPage("dashboard")` differ in whether the
  selection is kept. Keep one behavior and name it. A2 §12 item 16.

**Cleanup while porting**
- Panes are called tabs throughout (`tabRealm`,
  `restoreTabsForActiveDaemon`, `WorkspaceTabs.tsx`) and one workspace view
  is `CommandCenter`. Name things for what they are.
- The dead `review` page.
- The two panes have no divider and cannot be resized; the focused pane's
  1.7 ratio is a CSS literal. Make it a layout constant; offering a divider
  is an improvement, flag it.
- Drop zone labels "Show Here", "Split Right", "Split Down" in Title Case.
- The pane grip is a draggable `span` with no role and no keyboard path.
- The whole pane map is re-read and rewritten on every change.

### WP-08*. Workbench layout: split tree, presets, edit mode

**Scope**
- The layout model: a binary split tree of leaves, each leaf a tab group
  of panels. A2 §4.1.
- Panel registry with the twelve panels: chat, pr, summary, files,
  changes, checks, terminal, todos, checkpoints, processes, timeline,
  context. Panels from other packages register here. A2 §4.2.
- Presets Code, Wide, Review, Watch; custom presets stored in the daemon;
  per-repository default; per-workspace choice. A2 §4.3.
- Layout menu. A2 §4.4.
- Rendering: leaves, tab headers, collapsed leaves, fixed-height PR strip.
  A2 §4.5.
- Edit mode: split handles, add panel, move a panel by drag with drop
  targets, hide and restore panels. A2 §4.6.
- Compact workbench for the unfocused pane. A2 §4.7.
- Reveal-panel command used by shortcuts.

**Read** `src/lib/layout.ts`, `src/lib/layoutPresets.ts`,
`src/lib/panelRegistry.ts`, `src/lib/panelWidths.ts`,
`src/lib/layoutControls.ts`, `src/store/layout.ts`,
`src/store/layoutPresets.ts`, `src/components/LayoutControls.tsx`,
`LayoutEditBar.tsx`, `LayoutNodeView.tsx`, `PanelLeaf.tsx`, `PanelDnd.tsx`,
`PanelDndController.ts`, `src/components/WorkspaceWorkbench.tsx`,
`workbenchCompact.ts`.

**Daemon** `list_layout_presets`, `save_layout_preset`,
`delete_layout_preset`, `set_project_default_preset`, `get_settings`.

**Needs** WP-02, WP-03; WP-07 (soft).

**Done when**
- PNGs of each built-in preset with placeholder panels, edit mode, a drag
  in progress with drop targets, a collapsed leaf.
- Model tests: split, move, hide, restore, normalize; every tree operation
  keeps the tree valid.
- Scripted: switch preset; resize a split with the keyboard; move a panel
  by keyboard; hide a panel and restore it from the layout menu.
- A layout saved by Electron loads unchanged, and the reverse.

**Hard parts**
- The stored format is shared with Electron clients during the switch.
  Keep reading and writing the same preset records until Electron is
  retired.
- Rune has split panes and intra-app drag with typed payloads. The tree
  model and normalization are ours.
- Saves are guarded by daemon epoch so a switch mid-save cannot write to
  the wrong machine.

**Cleanup while porting**
- Any structural change to a built-in preset silently forks it to
  "<Name> (edited)" and autosaves to the daemon for every client,
  including just collapsing a panel. Make forking visible, or keep
  collapse state out of the preset. Flag as an owner decision.
- Split handles exist only in edit mode, so the workbench cannot be
  resized otherwise. Flag as an improvement.
- Presets travel as JSON inside JSON (`layout_json`, `hidden_json`) with
  empty-string timestamps; `hidden` is derivable from the tree. See
  `CLEANUP.md` §3.
- The repository default layout is read by regex over TOML text.
- Change detection by `JSON.stringify`; node ids from
  `performance.now()`.
- Panel rearranging is pointer-only. Preset items use the wrong menu role.
  The add-panel menu has no keyboard handling.
- Size limits and thresholds (panel minimums, 4 px drag threshold, 0.1
  ratio clamp) are spread across TypeScript and CSS.
- "Hide", "Collapse panel", "Collapse right panel", "Restore" and "Show"
  for two actions. Two verbs.

## 2.5 Wave 2: chat

### WP-09*. Chat timeline core

**Scope**
- Chat data model: snapshot, projection rows, queue, interactions, plan;
  optimistic user messages. A3 §2 "Data model".
- One "pull" per chat and its coalescing on events. A3 §2 "Fetch",
  "Refresh coalescing".
- Windowing: the latest 2,000 rows, "Show earlier messages" in steps of
  2,000. A3 §2 "Windowing".
- Row pipeline: allowed render classes, turn grouping, nesting.
  A3 §2 "Row pipeline", "Turn grouping".
- Virtualized list with measured heights. A3 §2 "Virtualization".
- Follow-bottom and scroll anchoring rules, per-chat scroll memory.
  A3 §2 "Sticky-bottom", "Scroll anchoring".
- Message rail in the gutter (from four user messages). A3 §2 "Message
  rail".
- Generation loader and slow-start hint. A3 §2 "Generation loader".
- Refresh on window focus and on reconnect. A3 §2 "Focus / reconnect".
- A typed row enum that WP-10 renders. Publish it in the first half-day.

**Read** `src/pages/chat/Timeline.tsx`, `MessageRail.tsx`,
`src/lib/timeline.ts`, `virtualRows.ts`, `chatScroll.ts`, `messageRail.ts`,
`refreshCoalescer.ts`, `serialRefresh.ts`, `src/store/chat.ts`,
`src/store/reducer.ts`, `src/store/threads.ts`,
`src/components/DotGridLoader.tsx`, `src/lib/dotGrid.ts`.

**Daemon** `get_chat_snapshot`, `get_chat_projection`,
`list_provider_interactions`, `get_chat_plan`, `list_chat_threads`; events
`session_messages_updated`, `chat_queue_updated`, `turn_completed`,
`session_started`, `session_ready`, `session_exited`, `session_error`,
`chat_plan_updated`.

**Needs** WP-01.

**Done when**
- PNGs: empty chat, short chat, long chat scrolled mid-way, loader, rail.
- Scripted against the fake daemon: new rows keep the view pinned when at
  the bottom and leave it alone when scrolled up; "Show earlier messages"
  keeps the visible row in place; switching chats restores each one's
  position; a burst of 50 update events for one chat inside the 250 ms
  window causes exactly two pulls: one at once for the first event and one
  trailing pull when the window closes (A3 §2 "Refresh coalescing";
  `src/lib/refreshCoalescer.test.ts` sends 50 requests and expects these
  two runs).
- A benchmark fixture of 10,000 rows scrolls without layout of unmounted
  rows; record frame times in the PR.
- Element tree: the list is a log or feed with a label; rows say who
  spoke.

**Hard parts**
- This is the riskiest Rune integration. Rune has `virtual_rows`,
  `ScrollAnchor`, `stick_bottom` and `virtual_rows_append_only`, but the
  whole frame runs on the UI thread. Decode and diff off-thread, apply
  once per frame.
- The Electron scroll logic is about ten shared mutable variables built up
  by bug fixes (see #323, "Stop the chat walking itself to the top of the
  thread"). Write the rules down as a state machine and test each one.
- Four requests per pull is parity. A single combined request is a daemon
  follow-up.
- Unmounted rows are invisible to the accessibility tree. Provide a
  keyboard path to move by message.

**Cleanup while porting**
- `Timeline.tsx` is 771 lines owning virtualization, anchoring,
  follow-bottom, restore, rail and find. One module each.
- `store/reducer.ts` mixes notifications, refresh and the event switch,
  with twenty `event as {…}` casts. Typed events come from WP-01.
- Three coalescing mechanisms for the same pull. One.
- Row height estimates encode font size and line height as magic numbers;
  the row gap is read back from computed style. Measure, and take the
  rest from theme tokens.
- `render_class`, `status` and `stream_state` are free strings compared in
  seven files; the client invents a class the daemon never sends
  (`delegation_card`). One closed enum with an unknown arm.
- Optimistic messages are negative ids built from the clock and retired
  by counting equal text. Use a client-generated id the daemon echoes
  (daemon follow-up) or an explicit pending list.
- Tunables (2,000, 1,200, 80, 64, 15,000 ms, 250 ms) scattered across
  files. One constants module.
- Dead code: unused rail arguments, never-set phases `creating` and
  `draining`, comments about `CHAT_RETAINED_ITEMS`, which exists nowhere.

### WP-10*. Chat rows and cards

**Scope**
- User bubble with attachment chips. A3 §3 "user_chat".
- Assistant prose in markdown: GFM, tables, task lists, code fences with
  highlighting, links, image chips. A3 §3 "assistant_chat", §4.
- Reasoning card. A3 §3 "reasoning_card".
- Inline event cards for tools: verb, target, status, collapsed by
  default, expandable body with command output (ANSI), diffs, results.
  A3 §3 "Inline event card".
- Diff card. A3 §3 "Diff card".
- Subagent delegation with nested rows, 50 at a time. A3 §3 "Subagent
  nesting".
- Background-task card, todo list card, hook feedback card, error card.
- Images the agent read, with enlarge. A3 §3 "Images".
- Archductor watch digest card. A3 §10.
- File chips that open a file tab; link handling per WP-28's policy.

**Read** `src/pages/chat/TimelineItem.tsx`, `ChatImages.tsx`,
`WatchCard.tsx`, `src/components/Diff.tsx`, `PermissionCard.tsx`,
`src/lib/chatFormat.ts`, `markdown.ts`, `highlight.ts`, `ansi.ts`,
`diff.ts`, `wordDiff.ts`, `htmlRuns.ts`, `fileChip.ts`,
`composerDocument.ts` (file markers), `archductorWatch.ts`.

**Daemon** `get_chat_image`, `list_workspace_files` (chip resolution).

**Needs** WP-09's row enum, WP-02. Uses WP-15's diff component if it has
landed; otherwise builds the shared diff component and WP-15 reuses it.

**Done when**
- One PNG per row type and state (running, done, failed, collapsed,
  expanded), dark and light, from fixtures recorded from real chats.
- A markdown fixture covering every construct in A3 §4 renders without a
  missing element; record any construct Rune's renderer drops.
- Element tree: each card's expander has a name that includes the card
  title and an expanded state; status has a text alternative; file chips
  are focusable links; images have real alternative text.
- Selection and copy across several rows produce the expected text.

**Hard parts**
- rune-kit markdown is off by default (feature `markdown`). It does not
  render raw HTML or footnotes. Electron uses `marked` with GFM and
  line breaks on, so a single newline is a line break; check Rune's
  behavior and match it. See Part 3.
- The kit's synchronous highlighter stops at 128 KiB per block.
- ANSI colors must come from the theme's ANSI palette.
- Copy across virtualized rows needs `virtual_document_copy`.
- Assistant prose is shown only when complete today. Token streaming is
  not parity; `Markdown::for_stream` makes it possible later.

**Cleanup while porting**
- The client recovers structure from display strings: the tool verb from
  the first word of the title, "capitalised or contains `_` means tool
  name", `title === "Asked subagent"` as a type test, a 200-line shell
  tokenizer to guess read-only, subagent reports found by the English
  marker "The report follows:". Keep these heuristics in one adapter
  module with tests, and ask the daemon for typed fields. `CLEANUP.md` §5.
- File chips are found by two regexes that already disagree, and the path
  is guessed from the file name.
- Watch digests are parsed from prose with English phrase matching for
  tone.
- `lib/chatFormat.ts` mixes four unrelated jobs in 481 lines.
- The accent is re-encoded as `rgba(195,155,80,α)` with five alphas that
  ignore the user's accent; status colors are defined twice as literals;
  the send-button blue is not the accent.
- ANSI output carries inline RGB from `anser` and ignores the theme.
- Expander shows "+" and "−" as its only label, and its tooltip says
  "Show details" when open. Image alternative text is a MIME type
  ("image/png the agent read"). An emoji stands in for an image icon.
- Diff add and remove signs are CSS generated content, so they are
  missing for assistive technology and from copied text.
- The entrance animation never matches assistant rows, so they do not
  animate while other rows do. Decide one behavior.
- `isCommandCard` and `isTerminalCard` are the same predicate; `escapeHtml`
  exists twice; basename-of-path is written three times.

### WP-11*. Composer

**Scope**
- Rich input: text plus inline chips for files and attachments.
  A3 §7 "Rich input model".
- Paste attachments: images and files up to 25 MiB each; text over 2,000
  characters becomes a file chip. A3 §7 "Attachments".
- `@` file mentions and `/` commands and skills, with a filtered menu.
  A3 §7 "@-mentions", "Slash commands".
- Controls: agent and model, effort, fast mode, plan mode, ask-before-tools
  mode. A3 §7 "Model / effort / fast / plan / ask".
- Status chips. A3 §7 "Status chips".
- Send and stop: Enter queues, mod+Enter sends immediately, stop
  interrupts the turn. A3 §7 "Primary action and sending".
- Queued input list: reorder, remove, send now. A3 §7 "Queued input list".
- Error banner with restart. A3 §7 "Error banner".
- Drafts per chat, kept across chat and machine switches (in memory).
  A3 §7 "Drafts".
- Keyboard map. A3 §7 "Keyboard map".

**Read** `src/pages/chat/Composer.tsx`, `composer/*`,
`src/components/RichInput.tsx`, `src/lib/skillMention.ts`,
`src/lib/composerDocument.ts`, `composerDrafts.ts`, `pasteAttachments.ts`,
`chatAttachments.ts`, `models.ts` (generated from the repository-root
`model-corpus.json` by `scripts/generate-model-corpus.mjs`),
`src/pages/chat/approvalMode.ts`, `providerKind.ts`, `src/lib/sessionKill.ts`,
`src/store/providers.ts`.

**Daemon** `ensure_chat_thread_session`, `queue_chat_input`,
`list_queued_chat_inputs`, `remove_queued_chat_input`,
`move_queued_chat_input`, `send_input`, `interrupt_turn`, `kill_session`,
`save_chat_paste`, `save_chat_attachment`, `set_session_model`,
`set_session_effort`, `set_session_fast_mode`,
`set_session_permission_mode`, `set_chat_plan_mode`,
`set_chat_approval_mode`, `list_agent_providers`, `list_skills`,
`list_workspace_files`; events `chat_queue_updated`, `session_error`.

**Needs** WP-01, WP-02; WP-09 (soft).

**Done when**
- PNGs: empty, with text and chips, mention menu open, queue with three
  items, error banner, each toggle on.
- Scripted: type and Enter queues; mod+Enter sends immediately; paste a
  large text makes a chip; `@` then typing filters and Enter inserts;
  reorder the queue with the keyboard; a failed send restores the draft.
- Element tree: the input has a name; the mention menu is linked to it
  with an active option; toggles expose pressed state; every icon button
  has a label.

**Hard parts**
- Inline chips inside an editable text field. Check what Rune's text
  editing offers for inline non-text spans before choosing the design; the
  fallback is chips in a row above the text.
- IME composition must not trigger send or mention keys.
- Stop must cancel the turn, not the session (`interrupt_turn`); killing a
  Claude session with a signal ends the CLI.
- Paste content arrives through Rune's `on_paste_content`; OS file drop is
  not parity (Part 1 §1.1) although Rune supports it.

**Cleanup while porting**
- `Composer.tsx` is 775 lines with four send paths that each repeat
  snapshot, clear, send, restore. One send function.
- Two near-identical mention key handlers that already differ.
- The model catalogue is compiled into the client from
  `model-corpus.json`, with a `[1m]` suffix convention parsed by string
  operations and a label table that disagrees with the generic rule,
  while agents come from the daemon. The daemon registry should be the
  only source; until then keep one generated typed table.
  `CLEANUP.md` §3.
- Provider identity by substring (`key.includes("claude")`), select value
  `"provider:model"`, approval mode as `"default"` or
  `"bypassPermissions"` read as "any string means on". Enums.
- Keybindings are re-parsed on every keydown.
- "Interrupt" on the button, "Stop" in comments, "steer" in shortcut
  aliases; "Send now" and "Send immediately" for one action. One verb
  each.
- Tooltips that describe state on buttons that act ("Fast mode off").
- The queue heading is upper-cased by CSS. Write the string as it should
  read.
- Queue row actions are invisible until hover; queued text is cut with no
  way to read the rest.
- The input has no accessible name; the placeholder is CSS-only.
- Daemon error text goes straight into the banner.

### WP-12. Chat tabs, closed chats, new-chat intro, fork

**Scope**
- Chat tab strip: label rules, state dots, queue count, close, new chat,
  agent pick. A3 §1.
- Last chat per workspace. A3 §1 "Select".
- Reopen closed chats menu. A3 §1 "Reopen closed chats menu".
- File tabs hosted in the same strip (content from WP-16). A3 §1 "File
  tab".
- New-chat intro and context picker: attach past chats, summaries and
  plan files. A3 §7 "New-chat intro and context picker".
- Fork a chat from a message. A3 §5.

**Read** `src/pages/ChatSurface.tsx`, `src/pages/chat/ChatTabs.tsx`,
`ClosedChatsMenu.tsx`, `NewChatIntro.tsx`, `MessageActions.tsx`,
`src/lib/chatTabLabel.ts`, `newChatContext.ts`,
`src/store/newChatContext.ts`, `src/pages/openFileBridge.ts`.

**Daemon** `list_chat_threads`, `create_chat_thread`, `seed_chat_thread`,
`close_chat_thread`, `list_closed_chat_threads`, `reopen_chat_thread`,
`fork_chat_thread`, `list_chat_transcripts`, `get_chat_transcript`,
`list_context_plans`, `list_summaries`; events `chat_thread_renamed`,
`session_started`.

**Needs** WP-09, WP-02.

**Done when**
- PNGs: one tab, many tabs with overflow, each tab state, closed-chats
  menu, intro with context picked.
- Scripted: new chat, close, reopen from the menu, switch with the
  keyboard, fork from a message and land in the new chat.
- Element tree: a tab list with tabs, selected state, arrow-key movement;
  state dots and the queue count have text.

**Hard parts**
- Closing the last chat, closing a chat with a running turn, and the
  effects tied to tab changes. A3 §1 "Close", "Side effects".
- The tab label hides the placeholder title the client itself sends.

**Cleanup while porting**
- Tabs are `div role="button"` with a nested button and no tab roles.
- "Chat 1" as a fallback label versus "New chat" as the placeholder
  title the client then special-cases. One placeholder, defined once.
- "Fork to new tab" in the menu and "Forked to a new chat" in the toast;
  "New chat tab" versus "New chat". Say "chat".
- The tab tooltip shows provider keys and raw daemon status
  ("codex · running"). Human labels.
- The portalled popup in `ClosedChatsMenu.tsx` is a copy of
  `CompactSelect`'s. Use WP-02's menu.
- `updated_at` shown raw in a tooltip. Format it.
- "No plans saved in .context/plans/ yet." puts a path in copy.
- Thread markup duplicated between `ThreadTab` and `FileTab`; the "filter
  out shell threads" expression written three times.

### WP-13. Agent prompts, plan review, find in chat

**Scope**
- Permission prompt: allow, allow for session, deny. A3 §8.
- Question wizard: one or more questions, options, free text, keyboard
  choice. A3 §8 "Question batch".
- Plan approval: plan card after the rows, open plan, approve and build,
  revise. A3 §8 "Plan approval", §3 "Plan card".
- Effects on chat state and attention marks. A3 §8 "Effects on state".
- macOS file-access card shown on a permission error. A1 §1.10.
- Find in chat: mod+F bar, searches the whole stored history (not just
  drawn rows), next and previous, scroll to match, load earlier rows when
  the match is outside the window. A3 §6.

**Read** `src/pages/chat/Interactions.tsx`, `FindInChat.tsx`,
`src/components/PermissionCard.tsx`, `src/lib/chatSearch.ts`,
`src/pages/chat/Timeline.tsx` (find hooks).

**Daemon** `list_provider_interactions`, `resolve_provider_interaction`,
`get_chat_plan`, `get_chat_projection`; events
`provider_interaction_requested`, `provider_interaction_resolved`,
`chat_plan_updated`.

**Needs** WP-09; WP-11 (soft, plan revision goes through the composer).

**Done when**
- PNGs: each prompt kind, wizard on question two of three, plan card, find
  bar with a match.
- Scripted: answer a permission prompt by keyboard; walk the wizard;
  approve a plan; find a term that is 5,000 rows back and jump to it.
- Element tree: a prompt takes focus when it appears and is announced;
  the free-text field has a label; the find bar announces the match
  count and moves focus to the match.

**Hard parts**
- Find over the whole history is an owner decision already made. The
  search runs over the projection, one match per row; searching 100,000
  rows must not block the UI thread.
- Jumping to a row outside the window means widening the window and
  anchoring on a row that is not mounted yet.

**Cleanup while porting**
- The banner prints the wire enum with underscores replaced
  ("user question"). Real labels.
- "Allow" on permission buttons, "Approve" on plans, "Ask" on the toggle.
  Decide the vocabulary.
- "Approve & build" is the only ampersand in the surface.
- The banner has no alert role and does not take focus; its number and
  arrow shortcuts only work once focus is already inside; permission
  buttons have no shortcuts.
- Find snippets are computed and never shown; glyph buttons `↑ ↓ ✕`.
- Permission errors detected by
  `message.includes("Full Disk Access")`.
- Plan de-duplication by comparing body text. Use ids.
- `pendingPlan` is derived twice in two components.

### WP-14. Busy state, turn sound, notifications

**Scope**
- Main-agent state: idle, starting, generating. A3 §9.
- Whole-chat busy, including subagents and background work. A3 §9
  "Whole-chat busy".
- Finished edge and the unread mark on tabs and sidebar rows.
- Turn-finished sound, with "quiet when viewing" and do-not-disturb.
  A3 §9 "Sound", A5 §8.2.
- OS notifications for four events: prompt needs you, turn completed,
  session error, background task ready or failed. Suppressed when the
  chat is on screen in a focused window. A5 §8.1.
- Archductor chat notifications. A5 §5.9.

**Read** `src/lib/chatGeneration.ts`, `chatBusy.ts`, `turnSoundPlayer.ts`,
`eventNotifications.ts`, `src/store/turnSound.ts`, `src/store/reducer.ts`
(notification policy), `electron/doNotDisturb.ts`, `electron/main.ts`
(notify handler).

**Daemon** events `turn_completed`, `provider_interaction_requested`,
`session_error`, `background_task_updated`, `session_messages_updated`.

**Needs** WP-09, WP-03.

**Done when**
- Table tests for the state machine: each event sequence in A3 §9 maps to
  the expected state and exactly one finished edge.
- Tests for the notification policy table: which event, which focus
  state, notify or not.
- Sound plays once per finished edge and never when do-not-disturb is on
  where the platform reports it.
- Manual check of a real notification on each OS, recorded in the PR.

**Hard parts**
- `rune-notify` on macOS needs a signed `.app` and a click handler
  installed before the app runs; unsigned development builds will not
  show notifications. Test through WP-29's bundle.
- Do-not-disturb: Electron honours GNOME only. Rune reports Windows and
  Linux, and macOS only with Focus authorization.
- Rune plays WAV by default. Ship the chime as WAV.
- Claude's rate-limit status is a family of prefixes
  (`allowed_warning` is still a served request). Do not compare for
  equality.

**Cleanup while porting**
- The notification id is built with care and then dropped by the main
  process, so nothing is deduplicated and nothing is clickable.
  Click-through is not parity; wire the id so it can be added.
- Fallback titles like "Thread 42".
- Status vocabularies are free strings (`running`, `tool_running`,
  `waiting_for_input`, …) compared ad hoc. Enums.
- Chime volume 0.6 and the loader period live as literals in two places.
- There is no in-app switch for OS notifications. Flag it; do not add it
  here.

## 2.6 Wave 2: workspace panels

### WP-15. Diff view, Changes panel, commit view

**Scope**
- The shared diff component: unified view, file headers with counts, line
  numbers, word-level highlights, syntax colors, folded context with
  expand, truncation notice, binary notice. A4 §3.
- Changes panel: scope picker (all changes, uncommitted, a commit), file
  list with counts, recent commits (15), open a file's diff, open a
  commit. A4 §4.
- Commit view. A4 §2e.
- Refresh on git activity.

**Read** `src/components/Diff.tsx`, `src/lib/diff.ts`, `wordDiff.ts`,
`htmlRuns.ts`, `commitLog.ts`, `src/pages/WorkspaceChanges.tsx`,
`src/pages/chat/FileViews.tsx:286-385`.

**Daemon** `get_workspace_changes`, `get_workspace_diff`,
`get_recent_commits`, `get_commit_diff`; event `workspace_git_changed`.

**Needs** WP-02.

**Done when**
- PNGs: small diff, large diff with folds, truncated diff, binary file,
  rename, Changes with each scope, commit view.
- Parser tests on recorded diffs, including a truncated one and a file
  with no trailing newline.
- Element tree: added and removed lines are distinguishable without
  color; counts have labels ("3 added, 1 removed").
- Copying lines from the diff yields the text with its sign.

**Hard parts**
- rune-kit has a diff view (unified and split, word diff, syntax colors,
  fold expand, virtualized) that takes unified patch text. Prefer it and
  confirm it handles the daemon's truncation line.
- Split view is not parity; leave it off or flag it.
- The Changes panel has no commit box, staging or push today (Part 1
  §1.1). Do not add them.

**Cleanup while porting**
- The daemon's truncation notice is a prose line at the end of the diff,
  detected as "prose after the last file"; checkpoint compare has a real
  `truncated` flag that the client turns back into text.
  `CLEANUP.md` §5.
- Recent commits are `git log --oneline --decorate` text split on the
  first space, with a decoration regex that misreads a subject starting
  with a parenthesis.
- Scope is encoded three ways (wire union, select value string, label).
  One enum.
- Deletion color `#bf6060` and hover washes are literals; five pixel
  sizes for "small text"; the mono font stack is written out eight
  times.
- `DiffView` lives in `WorkspaceChanges.tsx` but is used only by
  `chat/FileViews.tsx`, which is a file viewer filed under chat.
- `DiffFileSummary.staged`, `unstaged` and `untracked` are never shown.
  Show them or stop asking.
- Empty states disagree on the full stop ("No changes", "No diff"
  versus "No checkpoints yet.").

### WP-16. Files panel, file viewer and editor

**Scope**
- File tree as it is today: one flat list from `list_workspace_files`
  built into a tree, all directories collapsed at first, file icons, and a
  context menu with "Open in default app" (or the OS file manager for a
  folder), "Open in Cursor" and "Open in VS Code". A4 §1.
- Not parity, so not in this package: a filter box, lazily loaded
  directories, copy path, mention in chat and a 400-entry cap notice.
  A4 §1 says the Electron tree has none of them. They are new features; file them as follow-ups after
  the switch-over.
- File tab with three modes: Diff, Edit, Preview. A4 §2.
- Editor: line numbers, syntax colors, indent and outdent, save with
  mod+S, dirty mark, unsaved draft kept when switching tabs, conflict
  when the file changed on disk, refusal messages for binary, too-large
  and non-UTF-8 files. A4 §2b.
- Markdown preview. A4 §2c.
- Review comments on a file: add with line number, list, open and
  resolved state. A4 §2a.
- Syntax highlighting language map. A4 §2d.

**Read** `src/pages/WorkspaceFiles.tsx`, `src/pages/chat/FileViews.tsx`,
`src/lib/highlight.ts`, `filePreview.ts`, `indent.ts`,
`editorDraftStash.ts`, `workspaceFiles.ts`, `materialFileIcons.ts`,
`openWith.ts`, `src/pages/openFileBridge.ts`.

**Daemon** `list_workspace_files`, `read_workspace_file`,
`write_workspace_file`, `get_workspace_diff`, `list_review_comments`,
`add_review_comment`; event `workspace_git_changed`.

**Needs** WP-02, WP-15.

**Done when**
- PNGs: tree collapsed and expanded, each viewer mode, dirty editor,
  refusal message, comment list.
- Scripted: expand a folder with arrow keys; open a file; edit, save,
  see the dirty mark clear; switch tab and back with the draft intact;
  add a comment.
- Element tree: tree and tree items with level and expanded state; the
  editor has a label; the mode switch is a tab list or radio group.

**Hard parts**
- rune-kit's `CodeEditor` has a gutter, undo, multi-caret, IME and
  folding, which is more than Electron's textarea over a highlight
  layer. It has no gallery story upstream, and its buffer is one
  contiguous string. Keep the daemon's size refusal and treat large
  files as read-only.
- Tab indents. Provide and document a key to leave the editor.
- Image and binary preview are not parity.

**Cleanup while porting**
- Three hand-kept tables for one concept (highlight languages, preview
  types, icon theme), with approximations like TOML as INI. One table
  keyed by language.
- Tree indent `8 + depth * 14` and other geometry inline in components.
- The 400-file cap is a literal in the client, the Electron lister and
  the daemon. Take it from the reply.
- The Electron main process has its own file lister duplicating the
  daemon's, reachable through props nothing passes. Dead; do not port.
- Draft stash keyed by `realm:workspace:path` string concatenation.
- Raw daemon errors are the whole editor body ("path escapes workspace:
  x"); the footer shows language ids ("ini", "xml"); icon ids as
  tooltips ("react_ts"); comment status as `[open]`.
- The editor text is `color: transparent` over a highlight layer, so it
  vanishes in forced-colors mode. The kit editor removes the trick.
- The file-read loader is duplicated verbatim between editor and
  preview.
- Opening a file reveals the panel but does not move focus to it.

### WP-17. Pull request strip, Checks panel, review button

**Scope**
- PR strip: state glyph and label, number, check summary, one primary
  action that depends on state (create, push, fix checks, resolve
  conflicts, update, merge, view), open in browser. A4 §6.
- PR strip polling: `get_checks_summary` on a 10 s tick while the window
  is focused, refetching only when a check or run is running or the last
  result is 60 s old; and `refresh_pull_request` every 60 s while the PR
  is open or no PR is recorded but the branch has additions or deletions
  (to discover PRs opened outside the app), followed by a checks-summary
  refetch. A4 §6 "Polling / refresh".
- The strip's actions queue a prompt to the agent in a "Git control"
  chat; they do not call git themselves. A4 §6.
- Checks panel: readiness chips, local checks, GitHub Actions runs (8),
  open links. No polling: readiness, workflow runs and local checks load
  on mount, and only the summary is re-read on git change. A4 §5.
- Review button: queues a review prompt in a "PR review" chat. A4 §7.1.

**Read** `src/pages/WorkspacePrBar.tsx`, `src/lib/workspacePrAction.ts`,
`prReadiness.ts`, `src/pages/WorkspaceTabs.tsx:389-690`,
`src/styles/motion/03-pr-state.css`.

**Daemon** `get_checks_summary`, `get_pull_request_readiness`,
`list_workspace_checks`, `list_workflow_runs`,
`get_workspace_git_action_prompt`, `ensure_chat_thread_session`,
`create_chat_thread`, `queue_chat_input`, `refresh_pull_request`;
used by shortcuts only: `merge_pull_request`, `push_branch`; events
`inventory_changed`, `workspace_git_changed`.

**Needs** WP-01, WP-02.

**Done when**
- PNG of the strip in every state in the action table of A4 §6, and of
  the Checks panel passing, failing, running and empty.
- A table test maps each (PR state, checks, branch state) to the
  expected action and label.
- Scripted: press the primary action and see the prompt queued in the
  right chat.
- Element tree: the state glyph has text; a disabled action says why.

**Hard parts**
- The action table is the feature. Port it as data with tests before
  drawing anything.
- One summary is fetched by three components with three refresh
  policies. Use one shared resource.
- Force-push, run checks and check logs exist only in the dead
  `PrPanel`. Not parity.

**Cleanup while porting**
- PR readiness is a prose document parsed with regexes; the parsed
  `detail` is assumed to be a URL and opened. `CLEANUP.md` §5.
- Check verdicts are compared against four different word lists in four
  files (`success|passed|passing|pass`, …). One enum decoded once.
- "queue a prompt in a chat" is copy-pasted for git actions and review.
- Buttons named "View", "Resolve", "Update", "Review" and "Fix Checks"
  all ask the agent rather than do the thing. Say so in the label or
  tooltip.
- "Create PR", "Fix Checks", "Merge PR" in Title Case; "PR" and "pull
  request" mixed. Sentence case; one term.
- A disabled no-op action is labelled "Clean"; the busy label is "…"
  alone; local check status is literally "local".
- PR-state hues are literals in the motion stylesheet; readiness chip
  colors are literals.
- A module-level cache (`lastChecksByWorkspace`) and window events for
  cross-component calls.
- `PrPanel` (190 lines) is dead. Do not port.

### WP-18. Terminal dock

**Scope**
- Dock shell: expand and collapse, tabs for Setup, Run and up to six
  terminals. A4 §8a.
- Setup and Run consoles: script prompt, build-script and queue-draft
  actions, run and stop, live log (ANSI), running badge. A4 §8b.
- Terminal tabs: create, close, rename by title, which session belongs to
  which tab. A4 §8c.
- Terminal surface: draws the screen text the daemon reports, sends
  keys, resizes, follows font and scrollback settings. A4 §8d.

**Read** `src/pages/TerminalDock.tsx`, `TerminalPanel.tsx`,
`src/store/terminal.ts`, `src/lib/terminalInput.ts`,
`src/store/appearance.ts:343-353`.

**Daemon** `spawn_session`, `send_input`, `resize_session`,
`get_session_screen`, `get_session_status`, `kill_session`,
`get_workspace_script_prompt`, `get_workspace_run_scripts`,
`start_workspace_setup`, `start_workspace_run`, `stop_workspace_run`,
`get_run_log`; events `session_started`, `session_screen_updated`,
`session_exited`.

**Needs** WP-01, WP-02.

**Done when**
- PNGs: collapsed, Setup console, Run console running, a terminal with
  output, six terminals.
- Scripted: open a terminal, type a command, see the fake daemon's
  screen drawn; resize the dock and see a `resize_session`; close a tab
  and see `kill_session`.
- Key encoding tests for the contract below. Today xterm encodes keys
  (`term.onData` in `TerminalPanel.tsx`) and `lib/terminalInput.ts` only
  queues the resulting strings, so the contract is xterm's default
  encoding. The daemon never reports terminal modes to the client
  (A4 §8d), so cursor keys are always in normal mode and paste is never
  bracketed. Each key sends one `send_input` with `kind: "raw_terminal"`:
  - Enter `\r`; Backspace `\x7f`; Tab `\t`; Shift+Tab `\x1b[Z`;
    Escape `\x1b`.
  - Up, Down, Right, Left `\x1b[A`, `\x1b[B`, `\x1b[C`, `\x1b[D`;
    Home `\x1b[H`; End `\x1b[F`; Delete `\x1b[3~`; Page Up `\x1b[5~`;
    Page Down `\x1b[6~`.
  - Ctrl+A to Ctrl+Z send bytes 0x01 to 0x1a (Ctrl+C is `\x03`, Ctrl+D
    is `\x04`); Alt+key sends `\x1b` then the key (on macOS Option types
    the composed character instead, because the app leaves xterm's
    `macOptionIsMeta` off).
  - Paste sends the text as is, with each line break turned into `\r`
    and no bracketed-paste markers.
  - Keys typed faster than the round trip arrive in order, joined into
    the next request (`lib/terminalInput.ts`).
- Element tree: real tab list; each terminal has a label; a documented
  key moves focus out of the terminal.

**Hard parts**
- The Electron terminal is not a live byte stream. The daemon keeps the
  emulator and sends a notification; the client then fetches the screen
  as plain text. A faithful port needs only a monospace text grid, with
  no terminal emulator in the client. Colors, scrollback beyond the
  screen and mouse reporting are missing today and stay missing. See
  Part 3.
- `rune::grid` is the paint element for cells; no example upstream uses
  it. A plain monospace text block is an acceptable first cut.
- The tab-to-session match is a first-in-first-out guess on
  `session_started`.

**Cleanup while porting**
- Title Case labels: "Setup Prompt", "Run Prompt", "Build Setup Script",
  "Queue Bootstrap Draft", "Run Setup", "Run Default", "Stop Run", beside
  sentence-case tooltips for the same tabs.
- Two request pairs for one feature (`start_workspace_run` here,
  `run_workspace_script` in Processes) and two toasts for the same event
  ("Run stopped for pid N." and "Run stopped (pid N)"). Pids in user
  copy.
- Tab identity is `"setup" | "run" | {term}` plus `term-<n>` ids and a
  FIFO. Ask for `spawn_session` to return the session id (daemon
  follow-up); until then isolate the guess in one place.
- Terminal tabs are `div`s with no role, no tab stop and no key handler,
  so they cannot be reached by keyboard.
- The terminal theme is two colors with no ANSI palette, cursor or
  selection color. Use the theme's terminal tokens.
- `MAX_TERMINALS = 6`, log poll 1,500 ms and padding are literals.
- `terminalStore.activeId`, `setActive` and `slice` are unused; styles
  for `.ws-terminal-prompt` match nothing.
- Dock expanded state is a global `"1"` or `"0"` string outside the
  prefs store (now in WP-03).

### WP-19. Summary, Context, Todos, Checkpoints, Processes, Timeline panels

**Scope** six small panels.
- Summary: branch summary with draft, refresh, edit, save; work items
  from tasks and todos with status changes. A4 §7.7.
- Context: pinned notes and files, add and remove, current-chat context.
  A4 §7.6.
- Todos: list, add. A4 §7.2.
- Checkpoints: create, compare (diff), restore, delete. A4 §7.3.
- Processes: run scripts, start and stop, run log, spotlight, recover
  stale state. A4 §7.4.
- Timeline: workspace event list. A4 §7.5.

**Read** `src/pages/WorkspaceIntel.tsx:1-570`,
`src/pages/WorkspaceTabs.tsx:1-387`, `src/lib/summaryWorkItems.ts`.

**Daemon** `list_summaries`, `save_summary`, `delete_summary`,
`draft_summary`, `refresh_summary`, `get_context_briefing`, `list_tasks`,
`create_task`, `update_task`, `delete_task`, `list_todos`, `add_todo`,
`list_context_attachments`, `add_context_attachment`,
`remove_context_attachment`, `list_checkpoints`, `create_checkpoint`,
`compare_checkpoint`, `restore_checkpoint`, `delete_checkpoint`,
`get_workspace_processes`, `get_workspace_run_scripts`,
`run_workspace_script`, `stop_workspace_script`, `get_run_log`,
`get_spotlight_status`, `start_spotlight`, `stop_spotlight`,
`recover_workspace_lifecycle_jobs`, `list_workspace_timeline`; events
`summary_updated`, `task_updated`, `workspace_git_changed`.

**Needs** WP-02. Uses WP-15's diff for checkpoint compare.

**Done when**
- PNG of each panel empty and populated.
- Scripted: add a todo; create a checkpoint; restore asks for
  confirmation and names what will be lost; edit and save the summary.
- Element tree: every input has a label; feedback lines are announced.

**Hard parts**
- Checkpoint restore runs `git reset --hard` and `git clean -fd` with no
  confirmation today. Add a confirmation that says uncommitted and
  untracked changes will be discarded.
- This package is wide and shallow. If it runs long, split Summary and
  Context from the other four.

**Cleanup while porting**
- Two grab-bag files (690 and 764 lines) holding unrelated panels under
  wrong names. One module per panel.
- The same fetch wrapper written about twenty times, each swallowing
  errors into an empty list. One resource helper that surfaces errors.
- Processes is a preformatted text blob; rows print raw epoch seconds
  ("#4 1766400000 - message"); todo rows print "#3 open".
- The Processes panel is titled "Processes" and headed "Runtime"; the
  Summary panel's shortcut is "Show notes"; Summary's "Tasks" lists
  todos; "Add Todo" in Title Case; "Add todo..." with three dots.
- "Recovered N lifecycle job(s) and reconciled M stale process
  record(s)." and "Spotlight testing: active|off" are jargon.
- Current-chat context is cut out of markdown by a heading regex;
  summary authorship is inferred from `"human:desktop"` and
  `"archductor:agent"` strings.
- A blocking `window.prompt` asks for the blocked reason. Use WP-02's
  prompt dialog.
- Delete checkpoint and remove context act with no confirmation.
- A commented-out Archivum block and the unused
  `lib/workspaceBriefing.ts` and `lib/workspaceFileSource.ts`.
- An emoji pin as an icon.

## 2.7 Wave 2: dialogs and pages

### WP-20. Repository and workspace dialogs

**Scope**
- Add repository: local path with folder picker, or clone from GitHub
  with a searchable repository list. A2 §8.2.
- New workspace: from a branch, a prompt, a GitHub issue, a pull request
  or a Linear issue; branch name, base branch, agent. A2 §8.4.
- Workspace actions: rename, duplicate, link and unlink directories,
  default agent, archive, delete. A2 §8.5.
- Branch actions in the Workspace actions dialog: one "Branch" field with
  Create, Checkout, Rename branch and Delete branch. A2 §8.5.
- New background task. A2 §8.6, A5 §1.6.

**Read** `src/components/dialogs/AddProjectForm.tsx`,
`CreateWorkspaceForm.tsx`, `WorkspaceActionsForm.tsx`,
`BackgroundTaskForm.tsx`, `DialogShared.tsx`, `src/store/actions.ts`
(create, clone, rename, link, branch), `src/lib/backgroundTasks.ts`.

**Daemon** `add_repository`, `clone_repository`,
`list_repository_branches`, `create_workspace`,
`create_workspace_from_issue`, `create_workspace_from_pull_request`,
`create_workspace_from_linear`, `rename_workspace`,
`rename_workspace_branch`, `create_branch`, `checkout_branch`,
`delete_branch`, `duplicate_workspace`,
`link_workspace_directory`, `unlink_workspace_directory`,
`list_linked_directories`, `set_default_agent_provider`,
`archive_workspace`, `delete_workspace`, `start_background_task`,
`list_agent_providers`. The repository, issue and pull request pickers
call `gh` through WP-28.

**Needs** WP-02.

**Done when**
- PNG of each dialog in each mode, with a validation error and while
  busy.
- Scripted: each form submits the expected request; Enter submits and
  Escape cancels; a daemon error shows inline and keeps the input.
- Scripted against the fake daemon: with a name in the Branch field,
  Create sends `create_branch { workspace, branch }`, Checkout sends
  `checkout_branch { workspace, branch }` and Delete branch sends
  `delete_branch { workspace, branch }`; each success is followed by an
  inventory refresh, as `actions.ts` does today; a daemon error shows
  inline and keeps the field.
- Element tree: source cards are a radio group; errors are tied to their
  fields; search inputs have labels.

**Hard parts**
- The GitHub pickers shell out to `gh` on the app's machine and are
  disabled when the active daemon is remote.
- Linear needs a key in the daemon's environment; the dialog shows a
  readiness pill per source.
- `actions.createWorkspaceFromPrompt` exists but nothing calls it. Check
  before porting.

**Cleanup while porting**
- Dialog "Add project", button "Add repository", menu "Remove project".
  Use "repository".
- "Is gh installed & authed?", "Needs gh", "Needs key", "Requires
  LINEAR_API_KEY in archcar environment", "Delete (remove worktree)".
  Plain language.
- Branch placeholder "e.g. lc/auth-refactor" shows the old product
  prefix.
- "Creating..." with three dots while other dialogs use "…".
- The repository picker and the issue and pull request picker are
  near-identical markup. One picker component.
- Extra agents are typed as a comma-separated string; agent keys
  `"codex"` and `"claude"` are hard-coded. Use the daemon's agent list.
- Every dialog file starts with the same stale header comment.
- Native `<select>` and `<datalist>` here, custom select elsewhere.
- The Workspace actions dialog archives and deletes without the
  confirmation the context menu asks for.

### WP-21. Dashboard and History

**Scope**
- Dashboard: header with repository tabs, empty state with first-run
  card, five columns (Needs you, Ready, Running, Review, Archived),
  cards with status, diff counts and PR state, context menu.
  A5 §1.1–1.4.
- Background-task strip, refreshed every 5 s and on events; cancel.
  A5 §1.5.
- History: filter All, Active or Archived; rows; restore; context menu.
  A5 §2.
- Page motion. A5 §1.7.

**Read** `src/pages/Dashboard.tsx`, `History.tsx`,
`src/lib/workspaceStatus.ts`, `backgroundTasks.ts`.

**Daemon** `get_inventory_snapshot`, `list_background_tasks`,
`cancel_background_task`, `restore_workspace`, `archive_workspace`,
`delete_workspace`; events `inventory_changed`,
`background_task_updated`.

**Needs** WP-02; WP-20 (soft, the "New background task" and "Add
repository" buttons open its dialogs).

**Done when**
- PNGs: empty dashboard, populated with a card in every column,
  background-task strip, History with each filter.
- A table test maps workspace state to column and to History state from
  one classifier.
- Element tree: columns are labelled regions with counts as text; cards
  are single buttons; row actions are reachable from the keyboard.

**Hard parts**
- Three classifiers exist today and give three vocabularies. Decide one
  mapping with the owner before coding (see cleanup).

**Cleanup while porting**
- Three workspace state classifiers (`bucketOf`, `stateOf`,
  `workspaceStatus`) and vocabularies that do not line up: columns
  "Needs you / Ready / Running / Review / Archived", card labels
  "Blocked / Running / In review / Has changes / Idle / Archived",
  History "Running / Review / Ready / Archived".
- Status colors as inline styles from hex literals; triage badge tints
  are one-off literals.
- Raw daemon `status` strings on cards.
- Restore, Archive, Delete and Rename are reachable only by right-click.
- Cancel on a background task acts on one click.
- The 5,000 ms poll is an unnamed literal and the comment beside it
  ("archcar emits no background-task event yet") is false.
- Diff-count markup is pasted in both pages; headers borrow
  `dashboard-*` class names.
- A button wraps a card `div` with headings as `div`s; pages have no
  headings.

### WP-22. Attention and Achievements

**Scope**
- Attention: the daemon-ranked queue in three tiers, row kinds, open the
  chat or workspace a row points at, refresh, "as of" clock, loading,
  empty and error states. A5 §3.
- Refresh rules: 2 s debounce on events, 20 s poll, 30 s clock tick.
  A5 §3.3.
- Achievements: badges by tier (Copper, Silver, Gold, Diamond, Olympian),
  progress, "What counts" explainer, rescan, 60 s cache. A5 §4.

**Read** `src/pages/Attention.tsx`, `src/store/attention.ts`,
`src/pages/Achievements.tsx`, `src/store/achievements.ts`.

**Daemon** `list_attention`, `get_achievements`; any event that
invalidates attention (see `store/reducer.ts`).

**Needs** WP-02.

**Done when**
- PNGs: Attention with rows in each tier, empty, stale with error
  banner; Achievements with earned and locked badges in each tier.
- Scripted: a burst of events causes one refresh after the debounce; a
  row opens its target; a row with no target explains why.
- Element tree: tiers are headed groups; tier is text, not only color.

**Hard parts**
- `AttentionQueue.generated_at` is RFC 3339 while most other timestamps
  are epoch seconds. Decode at the boundary.
- An older daemon may not know these requests. Electron detects that by
  matching "unknown variant" in the error text.

**Cleanup while porting**
- The store skeleton (signals, in-flight flag, rerun, epoch guard,
  reset) is written three times for attention, achievements and
  Archductors. One generic daemon resource.
- Tier names live in three places; tier colors are literals.
- The tab says "Badges"; the page and footer say "achievements".
- "unexpected response: <type>" shown to users.
- Row kind labels exist only in `title`; unopenable rows are disabled
  with no reason.
- 30,000, 20,000, 2,000 and 60,000 ms as bare literals.
- Achievements has an `h3` with no parent headings and a "What counts"
  toggle with no expanded state.

### WP-23*. Archductors

**Scope**
- Archductor page: header, target chips with state, pause and resume
  watching, the Archductor's chat (timeline and composer reused from
  WP-09 to WP-11). A5 §5.3–5.4.
- Create dialog: name, agent, model, instructions, targets. A5 §5.5.
- Target picker: workspaces and chats grouped by repository, implied
  children. A5 §5.6.
- Rename, pause, delete. A5 §5.7.
- Watch digest messages shown as cards (card from WP-10). A5 §5.8.
- Sidebar rows come from WP-06.

**Read** `src/pages/Archductor.tsx`, `src/components/ArchductorChips.tsx`,
`dialogs/ArchductorForms.tsx`, `dialogs/ArchductorTargetPicker.tsx`,
`src/components/archductorMenu.ts`, `src/lib/archductorWatch.ts`,
`src/store/archductors.ts`.

**Daemon** `list_archductors`, `get_archductor`, `create_archductor`,
`rename_archductor`, `delete_archductor`, `set_archductor_targets`,
`set_archductor_watch_paused`, `ask_decision`, `reply_to_decision`,
`withdraw_decision`; events `archductors_changed`, `decision_asked`.

**Needs** WP-02, WP-09, WP-10, WP-11.

**Done when**
- PNGs: page with targets, paused, no targets; create dialog; picker
  with a group partly selected.
- Scripted: create with two targets; edit targets; pause and resume;
  delete asks first.
- Element tree: picker rows are checkboxes in a labelled group with
  group headings; an implied row says why it cannot be toggled.
- CLI check: an Archductor made in the app is listed by the CLI with
  the same targets.

**Hard parts**
- An Archductor chat is not bound to a workspace. Every chat component
  that assumes a workspace needs an explicit "no workspace" case.
- `ArchductorTarget.kind` is an open set.

**Cleanup while porting**
- "Targets", "Watching", "Edit targets…", "Choose what it watches",
  "monitored chat", "No longer monitoring anything.", "watch updates".
  Use "watch" and "watching".
- Chips "needs input / working / idle / not open" are a fourth status
  vocabulary.
- Target chip dots carry state by color alone.
- "Claude" here and "Claude Code" in the model picker for one agent.
- Picker rows are checkbox-role buttons in a list whose children are
  not list items; implied rows are focusable and silently ignore
  activation.
- Old-daemon detection by `/unknown variant|unknown request|unsupported/`.
- The page borrows the workspace top bar's class names.

## 2.8 Wave 2: settings

### WP-24*. Settings shell, General, Repository behavior, Advanced

**Scope**
- Shell: section list (General, Appearance, Machines, Agents, Usage,
  Repository behavior, Advanced), search, scope picker for repository
  settings. A5 §6.1.
- General: default agent and model, turn sound toggles, keyboard
  shortcut rows with rebinding. A5 §6.2.
- Repository behavior: about seventeen rows over the daemon's layered
  TOML (global, repository, local): workspace defaults, runs and checks,
  git behavior, prompt packs; where each value comes from; reset.
  A5 §6.7.
- Advanced: app update check and status, recovery check. A5 §6.8.
- Hosts for the sections built by WP-25, WP-26 and WP-27.

**Read** `src/pages/Settings.tsx`, `src/pages/settings/SettingsControls.tsx`,
`settings/toml.ts`, `settings/shortcuts.ts`, `src/store/prefs.ts`,
`src/lib/update.ts`.

**Daemon** `get_settings`, `get_settings_source`, `save_settings`,
`list_prompt_packs`, `set_active_prompt_pack`, `list_agent_providers`,
`list_repositories`, `recover_workspace_lifecycle_jobs`.

**Needs** WP-02, WP-03, WP-04.

**Done when**
- PNG of each section, of search with results, and of a repository
  override row.
- Tests that editing a value writes only that key and preserves comments
  and unrelated keys in the TOML.
- Scripted: change a setting at repository scope and see the source
  label change; rebind a shortcut; search and jump to a row.
- Element tree: the section list is navigation with a current item;
  every control has a label tied to its row title.

**Hard parts**
- Settings are sent and received as TOML text. Edit with a
  format-preserving library (`toml_edit`), never with regexes. Check
  whether `archductor-core` already exposes typed settings and use that
  first.
- The rows are data. Define them as a table of section, key, kind and
  label, and render from it.

**Cleanup while porting**
- TOML is edited by regex and line splicing; the key is interpolated
  into a regex unescaped; arrays, inline tables and multi-line strings
  cannot be read. `CLEANUP.md` §4.
- Booleans as `"" | "true" | "false"` strings; enums as free strings.
- Seventeen near-identical row blocks; `Settings.tsx` is 728 lines.
- Headings in Title Case ("Runs And Checks", "Workspace Defaults", "Git
  Behavior", "Prompt Packs", "Repo Overrides") beside sentence-case
  ones; the page is "Repository behavior" in the list and "Repository
  Behavior" as its heading.
- "Saving..." and "Checking..." with three dots.
- Keyboard rows show internal ids ("palette", "quick-open", "prev") as
  descriptions and take a free-text chord.
- The search icon is a file glyph; search keywords point at features
  that do not exist; the header comment describes panes that do not
  exist.
- The nav group "Archcars" is the daemon binary's name. This document
  calls the section "Machines"; confirm the name with the owner.
- Save results and progress text are not announced.

### WP-25*. Appearance settings

**Scope**
- Theme (system, dark, light), accent (five presets or custom), density
  (compact, cozy, comfortable). A5 §6.3.
- Sixteen color tokens, each with one hex value and reset, applied the
  same in dark and light, as today. A5 §6.3. Separate dark and light
  values are a new feature, not parity: they need a settings format the
  Electron app and the CLI can still read, so they are a follow-up after
  the switch-over.
- UI font and size, code font and size, terminal font size and
  scrollback.
- Save to the daemon's shared settings; load error state.

**Read** `src/pages/settings/AppearanceSettings.tsx`,
`src/store/appearance.ts`, `src/styles/theme/37-custom-colors.css`.

**Daemon** `get_settings`, `get_settings_source`, `save_settings`.

**Needs** WP-05, WP-24.

**Done when**
- PNG of the section in dark and light and with a custom color set.
- Scripted: pick an accent and see the app change; set and reset a
  color; an invalid color is rejected with a message.
- A settings file written by Electron loads, and the reverse.
- Element tree: swatches are a radio group with names; selection is not
  shown by a ring alone.

**Hard parts**
- Electron applies changes only on Save, with no live preview. Live
  preview with explicit Save and Cancel is better and cheap in Rune;
  flag it as an improvement rather than slipping it in.
- An inline `colors = {}` table in the user's TOML disables the form
  today. With `toml_edit` it need not.
- Rune's color-picker widget: check that the kit has one before
  building.

**Cleanup while porting**
- `accent_color` is a preset name or a hex string in one field, with
  precedence against `colors.accent` decided by scanning the source
  text. An enum.
- Rows are 150 to 300 character JSX lines.
- "Loading appearance..." with three dots.
- Font and size inputs have no labels.
- `.lc-custom-colors` is toggled on unconditionally, so its stylesheet is
  always-on rules, some for classes no component uses.
- Appearance defaults in TypeScript duplicate the stylesheet "so they
  must not drift".

### WP-26. Machines: saved connections, Tailscale, copy and transfer

**Scope**
- Machines section: this machine, saved machines, active one, add,
  forget, switch, environment-pinned notice. A5 §6.4.
- Add machine dialog: address (`host:port` or `ssh://`), token, name,
  verify before saving. A2 §8.3.
- Tailscale discovery of machines running the daemon. A1 §1.16.
- Copy a workspace to this machine and transfer a workspace to another
  machine, with its conversation. A2 §2.11, §11.1.
- Machine switcher wiring for WP-06.

**Read** `src/pages/settings/RemoteDaemonCard.tsx`,
`src/components/dialogs/AddClientForm.tsx`,
`src/components/ClientSwitcher.tsx`, `src/store/clients.ts`,
`electron/tailscale.ts`, `electron/main.ts` (`clients:*`),
`src/store/actions.ts` (`importWorkspaceFromRemote`,
`transferWorkspace`), `crates/cli/src/main.rs` (the same flows).

**Daemon** `discover_tailscale_peers`, `get_remote_access`,
`import_workspace_from_remote`, `list_workspaces`, `list_repositories`,
`get_chat_snapshot`, `kill_session`, `archive_workspace`; requests go to
two daemons in one flow.

**Needs** WP-01, WP-02; WP-24 (soft).

**Done when**
- PNGs: section with three machines, add dialog with a verify error,
  Tailscale list, transfer in progress.
- Scripted against two fake daemons: add, switch, forget; copy a
  workspace here; transfer away; each refusal path shows its message.
- CLI check: a machine added in the app is listed by the CLI, and a
  transfer started from each surface ends in the same state.

**Hard parts**
- About 520 lines of `store/actions.ts` re-implement transfer and import
  from `crates/cli/src/main.rs`. Do not write a third copy. Move the
  orchestration into `archductor-core` so the CLI and the app call the
  same function, with the CLI's tests staying green. If that does not
  fit in the day, split it out as a prerequisite package.
- A switch mid-flow must not send the second half to the wrong machine.

**Cleanup while porting**
- Two add-machine forms with different validation and different
  placeholder casing ("name (optional)" and "Name (optional)").
- The switch bookkeeping block is pasted three times in `clients.ts`.
- Refusals are detected by message prefix
  (`startsWith("no repository here has remote")`, `"switched daemons"`),
  and transfer state by the prefix "This conversation moved from daemon".
- Paragraph-long refusals mention "-v2 forms" and "re-seeding".
- `ARCHDUCTOR_ARCHCAR_REMOTE pins this machine to …; unset it` shown to
  users.
- "Forget" for a machine, "Remove" elsewhere. Keep "Forget" only if the
  owner wants the distinction.
- Tokens are stored in plain text in `clients.json`. `CLEANUP.md` §1.
- Probe timeout 900 ms and default port 7420 are literals.

### WP-27. Host setup: service, agents, pairing, skills, usage, setup gate

**Scope**
- Background service card: status, install, remove, listen address,
  remote access token show, copy and rotate, doctor output. A5 §6.4.
- Daemon update card: status, apply, auto-update toggle, "update anyway"
  when agents are running. A5 §9.2.
- Phone pairing: readiness checks and the QR window. A1 §1.17, A5 §6.4.
- MCP registration per agent CLI: register and remove. A5 §6.5.
- Skills card and the sync dialog for skills and MCP servers across
  agents. A2 §9.4.
- Readiness rows and the blocking setup gate, with its file-access-only
  and remote variants. A2 §9.1–9.3, A1 §4.8.
- macOS file-access card. A1 §1.10.
- Usage: plan quota meters per agent. A5 §6.6.

**Read** `src/pages/settings/BackgroundServiceCard.tsx`,
`DaemonUpdateCard.tsx`, `PairPhoneCard.tsx`, `pairingReadiness.ts`,
`McpRegistrationCard.tsx`, `SkillsCard.tsx`, `ProviderUsageCard.tsx`,
`src/components/SetupModal.tsx`, `SetupReadiness.tsx`,
`SyncSkillsDialog.tsx`, `src/store/setup.ts`, `src/lib/daemonUpdate.ts`,
`electron/pairing.ts`, `electron/fileAccess.ts`.

**Daemon** `get_service_status`, `service_doctor`, `install_service`,
`uninstall_service`, `get_remote_access`, `rotate_remote_token`,
`get_update_status`, `apply_update`, `set_auto_update`,
`get_mcp_registration`, `set_mcp_registration`, `list_skills`,
`get_sync_plan`, `apply_sync`, `get_setup_readiness`,
`get_provider_usage`, `list_agent_providers`.

**Needs** WP-01, WP-02; WP-24 (soft).

**Done when**
- PNG of each card in each state, the setup gate in its three variants,
  the sync dialog, the pairing window.
- Scripted: install and remove the service against the fake daemon;
  rotate asks first; recheck clears the gate; apply an update while an
  agent runs shows the warning.
- A test asserts the pairing token and QR payload never appear in the
  element tree, the accessibility tree, a snapshot fixture or the log.
- Element tree: the gate is a modal with trapped focus; meters have
  text values.

**Hard parts**
- Pairing is a security boundary. In Electron the token and QR stay in
  the main process and a separate window, and never reach the UI
  renderer. In one Rust process, keep the same rule by construction:
  the secret lives in a type that cannot be logged or serialized, and
  the QR is painted from it in its own window.
- QR generation needs a crate. See Part 3.
- The file-access card depends on macOS privacy behavior for a daemon
  started by the service manager, which is its own privacy subject.
- This package is wide. If it runs long, split the setup gate and
  readiness from the cards.

**Cleanup while porting**
- The "busy, feedback, run" card scaffold is written four times, with
  two more variants elsewhere. WP-02's async-action row.
- Remove service, rotate token, remove MCP registration and "Update
  anyway (stops running agents)" act on one click.
- Jargon: "Not on the daemon's PATH (<path_source>)", "Port or
  host:port. A bare port listens on loopback only.", "This daemon
  predates remote updates…", the raw service manager id
  ("launchd: running"), CLI commands as the only instruction.
- Control flow on `feedback().includes("mid-turn")`.
- State pills "Action", "Action required", "Missing", "Ready"; refresh
  verbs "Refresh", "Rescan", "Recheck", "Recheck tools", "Check again",
  "Try again", "Run recovery check". One verb.
- Install links are keyed by display name.
- The pairing window is a separate hand-styled page, light while the app
  is dark, with nothing focusable, no close button and no Escape.
- The listen address is parsed by the same regex in two files; the
  pairing payload is an inline `JSON.stringify`. `CLEANUP.md` §1.
- Usage reads `resets_at` as a number of seconds while other timestamps
  are strings. Decode at the boundary.
- Provider keys printed as-is in the sync dialog and the MCP card.

## 2.9 Wave 3

### WP-29*. App updater, packaging and signing

**Scope**
- Update check 10 s after launch and every 6 hours; manual check;
  download; "Restart to update" toast that waits until every agent is
  idle; dismiss per version; signature failure message. A1 §1.11,
  A5 §9.1.
- Packaging that matches today's artifacts and identifiers: app id,
  bundled daemon binary, icons, macOS signing and notarization, Windows
  installer, Linux AppImage and deb. A1 §1.12.
- Release workflow changes so one tag publishes the Rune app.
- A migration path for users on the Electron build.

**Read** `electron/updater.ts`, `electron/main.ts:895-995`,
`src/store/update.ts`, `src/lib/update.ts`, `desktop/electron-builder.yml`,
`.github/workflows/` (release and publish).

**Daemon** `get_session_status` or inventory state, to know when agents
are idle.

**Needs** WP-28. Start the spike in wave 1.

**Done when**
- A real update from version N to N+1 installs and relaunches on macOS
  (signed and notarized), Windows and Linux. Evidence in the PR.
- A tampered or unsigned update is refused with a clear message.
- The update toast does not offer a restart while an agent is working.
- An Electron install updates to the Rune build, or the PR documents
  the manual step and the last Electron release announces it.

**Hard parts**
- Rune's `rune-update` has signed feeds, channels and per-OS installers,
  and can parse Electron's `latest.yml`, but its only example never
  overwrites a binary. Treat it as unproven until the spike passes.
- `rune bundle` has no universal macOS binary, no NSIS and no MSI.
  Existing Windows users are on an NSIS install; the Electron updater
  expects the installer type its feed names.
- macOS signing has project-specific steps already worked out for the
  Electron build. Reuse the secrets and the notarization proof.
- On Linux the updater loads the host's `libssl` at run time.

**Status (wave 3): built.** How it works, how to release and what is left
is in `docs/rune/UPDATES.md`. The real app is proven on each system by
`scripts/rune-update-proof.sh` (workflow `Rune Update Proof`), which
replaced the spike's script and example app.

**Spike result (wave 1): go on macOS, conditional on Linux, untested on
Windows.**

- macOS, proven: a real Rune window app at 0.0.1, signed with the
  Developer ID, checked an Ed25519-signed feed, downloaded and verified
  0.0.2, swapped its own `.app` and was relaunched at 0.0.2 by the
  updater's helper. A feed signed with another key, a payload with one
  byte changed, and a bundle signed by another team were each refused
  with a readable message, and the old version stayed installed.
- Linux, partly proven: `rune-update`'s own real-filesystem install,
  rollback and AppImage-helper suites pass at our pinned revision on
  native arm64 Linux. No Rune window app has been updated on Linux yet.
  The AppImage path needs a real Type-2 AppImage that answers
  `--version` with `<app slug> <version>`, and FUSE or extract-and-run.
- Windows: nothing run. No Windows machine was available.
- Not covered: notarization and the Gatekeeper assessment (the spike
  turns it off; no notary credentials on the test machine), an install
  in `/Applications`, deltas, `rune bundle`, and the Electron hand-off.

What the full package must handle, found during the spike:

- Release builds fetch over HTTPS only. Plain HTTP on loopback works in
  debug builds only, so a local feed cannot test a release build.
- The helper rolls back if the new version has not drawn a frame within
  5 seconds. The spike measured 4.8 seconds on a heavily loaded machine.
  Raise `SupervisorOptions::first_frame_timeout` through
  `rune_update::apply::run_if_asked_with`.
- `main` must call `rune_update::apply::run_if_asked` before anything
  else: the updater relaunches the app's own binary as its install helper.
- The helper stops other running copies of the app's binaries. List the
  bundled daemon and CLI in `UpdaterConfig::excluded_sibling_binaries`,
  and restart the daemon through its in-place handoff after the swap.
- The updater keeps the highest feed `sequence` it has seen and refuses
  lower ones. The release workflow must issue a rising sequence per
  channel, and must keep the signing seed as a secret.
- `rune-update-sign` builds with `cargo install --git ... rune-update
  --bin rune-update-sign --features manifest-sign`. The macOS feed target
  key is `darwin-aarch64`; a `.zip` made by `ditto` is a valid payload.

**Cleanup while porting**
- Version comparison is written twice (main process and renderer).
- Signature failures are detected by
  `/signature|not signed|codesign/i` on the error text.
- Repository coordinates are repeated in three files.
- "Restart to update", "Download", "is ready to install", "Update
  available: …", "Archductor is up to date." mix verbs and full stops.
- The sticky toast is expressed as lifetime 0.
- First-check and interval timings are literals.
- Comments in `electron-builder.yml` say the macOS build is unsigned; it
  is not.

### WP-30*. Parity sweep, accessibility audit, switch-over

**Scope**
- Walk Part 1 row by row against the Rune app and record pass, fail or
  intentionally changed.
- Walk every "Cleanup while porting" list and confirm each item was
  fixed, not copied.
- Screen-reader pass with VoiceOver, NVDA and Orca on the main flows.
- Keyboard-only pass: every action reachable, focus always visible.
- Performance pass on a long chat and a large inventory, in the real
  binary.
- Manual smoke matrix: macOS, Windows, Linux X11, Linux Wayland.
- CLI parity check for every user-visible flow that has a CLI
  equivalent.
- Update `docs/manual-testing-checklist.md`, `progress.md` and
  `CLAUDE.md` for the new desktop surface.
- **Owner gate (2026-12-22): side-by-side dogfooding before switch-over.**
  When the checklist is complete and every lane is green, ship a dev
  build of the Rune app the owner can install next to the Electron app:
  its own name ("Archductor Rune Dev"), bundle id and app-data folder,
  talking to the same daemon, with no auto-update to or from the
  production channel. The owner uses both for a while and reports parity
  gaps; those get fixed. The switch-over below (archiving `desktop/`,
  release changes, v1.0.0) waits for the owner's explicit go-ahead.
- **Owner decision (2026-12-22): don't delete the Electron app.** Move
  `desktop/` to `archive/desktop/` with `git mv` (history kept), drop it
  from active CI and release jobs, and leave it buildable by hand as a
  reference while users migrate. Deleting it later is a separate owner
  decision.

**Read** this file, `docs/rune/CLEANUP.md`, `docs/rune/QUALITY.md`.

**Daemon** none new.

**Needs** every other package.

**Done when**
- **Owner requirement (2026-12-22): full automated parity tests before
  switch-over.** Every Part 1 row has at least one automated test
  (headless `testing::Harness` interaction test, snapshot, or daemon
  round-trip test) that exercises the behavior, not just renders it.
  Rows that cannot be automated (screen readers, real-window
  performance, OS integration) carry a written manual check with a
  recorded result. The whole suite runs in CI on every platform lane
  and is green: `cargo fmt --check`, `cargo clippy --all-targets
  -D warnings`, `cargo test`. The wave 2 "merge without CI" mode ends
  here; nothing in WP-30 merges on a red lane.
- A checklist with one row per Part 1 row is committed, each with a
  result and a link to the test or snapshot that proves it.
- No open item is silently dropped: each failure has an issue.
- The owner has the list of intentional differences and has agreed to
  it.

**Hard parts**
- Rune's accessibility layer is first-party with no record of real
  screen-reader testing upstream. Expect to find platform bugs that
  cannot be fixed by a pull request upstream (Rune takes issues only).
- Headless Chromium numbers misled performance work on the Electron app
  before. Measure in the real window.

**Cleanup while porting**
- Remove what is left of the old names: `lc-` prefixes, "GTK parity"
  comments, `CommandCenter`, `WorkspaceTabs`.
- Confirm the six `localStorage` keys, `clients.json` handling in
  TypeScript and the Electron-only file lister are no longer reachable
  from active code once `desktop/` moves to `archive/desktop/`.

---

# Part 3. What Rune provides, what it lacks, and what to bring

From reading the Rune repository at `62e6d89`, the revision the foundation
pins. Nothing was built or run. Appendix [A6](parity/06-rune.md) has the
detail and the source citations. Where A6 says "doc-claim" the claim was
read in Rune's documentation and not confirmed in its source.

Three facts shape everything below:

- **Rune is pre-release.** No releases, every crate at 0.0.1, a 1.2 MB
  changelog, and several documents that contradict the source. It takes
  issues but not pull requests, so a bug we find is ours to work around.
  Pin one revision and bump it deliberately.
- **Rune's stack is first-party.** It does not use winit, wgpu, AccessKit
  or Taffy, whatever older documents say. Help written for those
  libraries does not apply.
- **Everything runs on the UI thread.** View, layout, paint and GPU
  submit share one thread, and there is no async runtime. Slow work in a
  view or handler drops frames. Daemon decoding, diffing, search and
  highlighting of large inputs go on background threads.

## 3.1 The features the brief asked about

| Feature | Electron today | Rune today | Recommendation |
|---|---|---|---|
| **Terminal emulation** | xterm.js, but fed plain-text screen snapshots from the daemon, which runs the emulator. No color, no scrollback beyond the screen, no mouse. | No VT parser, screen model, scrollback or PTY anywhere. Only `rune::grid`, a cell paint element that no upstream example uses. | **No crate needed for parity.** Draw the snapshot in a monospace grid (WP-18). For a real terminal later, have the daemon send styled cells from the screen it already holds, rather than adding an emulator to the client. If the owner wants a client-side emulator instead, the route is `alacritty_terminal` (or `vte` plus our own grid) and a daemon byte stream; that is a protocol change and a separate project. |
| **Markdown** | `marked` with GFM and line breaks on; raw HTML escaped and shown as text; code fences highlighted. | Present in rune-kit behind the off-by-default `markdown` feature: CommonMark, tables, task lists, strikethrough, highlighted fences, autolinks, streaming re-parse. Raw HTML is dropped or shown as text. No footnotes. | **Use rune-kit's.** Turn on `markdown`, set `html_as_text(true)` to match today. Check single-newline line breaks: Electron turns them into breaks in agent text and Rune follows CommonMark; pre-process or accept. Images need bytes from us. Fallback if the renderer falls short: `pulldown-cmark` events into our own renderer. |
| **Syntax highlighting** | highlight.js "common" set (about 37 languages) with a hand map from extension to language. | `rune-highlights`: 190 language names, incremental sessions. The synchronous widget path stops at 128 KiB or 32,768 ranges. | **Use Rune's.** Highlight large files on a background thread or show them plain past the cap. No crate needed. Fallback: `syntect`. |
| **ANSI output** | `anser`, emitting its own fixed RGB values that ignore the theme. | rune-kit `ansi_log`: 16, 256 and true color, styles, carriage-return overwrite, OSC 8 links. No cursor addressing, which is right for logs. | **Use rune-kit's**, mapped to the theme's ANSI palette (WP-05). It has no gallery story upstream, so add our own fixture tests. Fallback: `anstyle-parse`. |
| **Code editor** | A textarea over a highlighted layer. Line numbers, indent, save. No find, no multi-cursor. | rune-kit `CodeEditor`: gutter, undo (128 steps, 1 MiB), multi-caret, IME, folding, decorations, soft wrap. Find bar UI only. No replace, minimap, completion or LSP. Buffer is one contiguous string. | **Use rune-kit's**; it exceeds parity. Keep the daemon's size refusal and open large files read-only. It has no gallery story upstream, so budget time in WP-16 for defects. No crate needed. |
| **Diff view** | Own unified renderer with word diff. | rune-kit diff: unified and split, word diff, syntax colors, fold expand, annotations, comments, virtualized. Takes unified patch text. | **Use rune-kit's** (WP-15). Check the daemon's trailing truncation line parses. |
| **QR code** | `qrcode` npm package in the main process. | Absent. | **Add the `qrcode` crate** (or `fast_qr`). Paint the modules as rectangles from theme tokens. Keep the payload out of the element tree and logs (WP-27). |
| **App updater** | `electron-updater` against GitHub releases; zip on macOS, NSIS on Windows, AppImage on Linux. | `rune-update`: Ed25519-signed feeds, anti-rollback, channels, deltas, installers per OS, and a parser for Electron's `latest.yml`. No update UI. Its only example never overwrites a binary. `rune bundle` emits no update manifests. | **Spike first** (WP-29, start in wave 1): one real install and relaunch per OS. If it passes, use `rune-update` and sign feeds with our own key. If it fails on an OS, fall back to `cargo-packager-updater` or `self_update`, or keep that OS on manual downloads for the first release. The Electron-to-Rune hand-off needs its own plan because the installer types differ (below). |
| **Packaging** | electron-builder: dmg and zip, NSIS, AppImage and deb, with the daemon and CLI binaries bundled. | `rune bundle`: `.app`, zip, dmg with codesign and notarization; Windows portable, its own per-user installer, MSIX; Linux deb and AppImage. No universal macOS binary, no NSIS, no MSI, no rpm. | **Use `rune bundle`** and run `lipo` ourselves if a universal macOS build is wanted. Accept Rune's Windows installer or MSIX in place of NSIS. Fallback: `cargo-packager`. |
| **Native menus** | None defined. Electron's default menu supplies Edit, Window and Quit. | Native menu bar on macOS. On Windows only with an OS-drawn frame, so not with our custom title bar. On Linux only for KDE-style global-menu hosts. A drawn menu bar exists in the kit. | **macOS: native menu** with the standard App, Edit and Window items plus our commands (WP-04). **Windows and Linux: no menu bar**, as today; commands live in the palette and keymap. No crate needed. If a native bar is later wanted with a custom frame, `muda` is the usual crate. |
| **Context menus** | All drawn in the page. | Native on macOS and Windows; drawn fallback on Linux needs wiring. | **Use the drawn kit menu on all three** for one behavior and one set of tests (WP-02). |

## 3.2 Other gaps that need a crate or our own code

| Need | Rune today | Recommendation |
|---|---|---|
| Daemon transport | No socket client, no serde, no async runtime. | Standard-library sockets on a background thread, `serde_json`, and the protocol types from `archductor-core`. Follow whatever the foundation chose. ssh transport by spawning `ssh`. |
| HTTP (update check, avatars) | `rune-http` is blocking HTTP/1.1 with no bundled TLS and is meant for the updater only. | `ureq` with rustls for the few calls the app makes itself. |
| Remote images | Image decode is first-party (PNG, JPEG, WebP, GIF, SVG); no URL loading. | Fetch bytes ourselves, then decode. Chat images already arrive as bytes from the daemon. |
| Chat timeline, composer, tool cards | Building blocks only: virtual rows with measured heights, scroll anchoring, stick-to-bottom, cross-row selection. No message list or composer widget. | Ours to build (WP-09 to WP-11). |
| Command palette | Absent as a widget. | Compose from the kit's dialog, text input and list (WP-04). |
| User-switchable themes | A theme is a Rust mapping onto the kit's token struct; one theme ships. No theme file format. | Our own loader from the daemon's appearance settings onto the kit's tokens (WP-05). |
| Settings TOML editing | Nothing. | `toml_edit`, or typed settings from `archductor-core` if it exposes them (WP-24). |
| Opening editors and custom URL schemes | `open_url` allows only http, https and mailto. | Spawn the editor command, as today. |
| Pixel snapshots in tests | Rune's own goldens are text and JSON. PNG comes from the `--snap` flag on the binary. | The foundation's harness wraps this. Keep PNGs for review and assert on the element tree. |
| Crash reports | Panic recovery only. | Not parity. Log the panic; consider `crash-handler` later. |
| Fonts | Bundles Inter and IBM Plex Mono; loads system and custom fonts. Electron bundles none and prefers Commit Mono, JetBrains Mono, SF Mono when installed. | Owner decision: bundled fonts as the default (same look on every machine) or system stacks (today's look). The user's font setting works either way. |
| Notification sound | WAV playback by default. | The chime is already a WAV. No crate needed. |

## 3.3 Present in Rune, absent in Electron

Not parity work. Listed so nobody builds them inside a parity package, and
so the owner can schedule them as follow-ups. The first two are small.

| Feature | Rune support |
|---|---|
| Single-instance lock | Present on all three OSes. |
| Window position and size restore | Mechanism present; the app stores the value. Size only on Wayland. |
| OS file drop into the composer | Present. |
| Notification click-through | Present; needs a signed bundle on macOS. |
| Tray or menu-bar item, dock badge | Present; on GNOME the tray needs an extension. |
| Deep links | Present; needs a bundle on macOS. |
| Global shortcuts | Present; on Wayland through a portal that may prompt. |
| Split diff view, editor find, multi-cursor | Present in the kit widgets. |
| Streaming assistant text | Possible with `Markdown::for_stream`. |
| Spellcheck in the composer | Present through the OS checkers. |

## 3.4 Risks to prove early

1. **Updater end to end.** Unproven upstream. Spike in wave 1.
2. **Electron-to-Rune hand-off.** Existing installs update through
   `electron-updater`, which installs the artifact type its feed names
   (NSIS on Windows, zip on macOS, AppImage on Linux). `rune bundle` does
   not produce NSIS. Either the last Electron release tells users to
   download the new app, or the Rune build keeps the artifact names and
   types the Electron updater expects on the platforms where that is
   possible. Decide in WP-29.
3. **Long chat on a UI-thread-only frame model.** Benchmark 10,000 rows
   with markdown and streaming updates in WP-09 before WP-10 builds on
   it.
4. **macOS notifications need a signed bundle.** Development builds will
   show none. WP-14 tests through WP-29's bundle.
5. **Linux desktop integration.** Rune's CI has no compositor; file
   dialogs need the XDG portal; several features need D-Bus. Manual
   smoke on X11 and Wayland in WP-28 and WP-30.
6. **Widgets with no upstream gallery story**: `CodeEditor`, `LogView`,
   `rune::grid`, `Menubar`. Each is used by one package (WP-16, WP-18,
   WP-04); each should start with a small proof.
7. **Accessibility.** First-party bridges to NSAccessibility, UIA and
   AT-SPI with no record of screen-reader testing upstream. Virtualized
   rows leave the accessibility tree when unmounted. WP-30 tests with
   real screen readers.
8. **API churn.** Budget time on every Rune revision bump.

## 3.5 Decisions for the owner

These came out of the inventory. None blocks starting wave 1.

1. Terminal: stay with daemon screen snapshots for parity (recommended),
   or plan a real terminal as a follow-up.
2. Destructive actions that run without confirmation today (archive,
   merge and push shortcuts; checkpoint restore; remove service; rotate
   token; cancel background task). The packages add confirmations. Say
   if any should stay one-keystroke.
3. The "Create PR" shortcut does not create a pull request. Fix or
   remove (WP-04).
4. One user-facing word for the thing the app connects to. This document
   uses "machine"; today it is client, daemon, archcar, server and
   remote.
5. "Repository" or "project". This document uses "repository".
6. One status vocabulary across Dashboard, History, cards and chips
   (WP-21).
7. Built-in layout presets fork silently and sync to every client when a
   panel is collapsed (WP-08).
8. Appearance follows the connected machine, not the computer the app
   runs on (WP-05).
9. Default fonts: Rune's bundled fonts or system stacks.
10. Transfer and import logic moves from the CLI binary into
    `archductor-core` so both surfaces share it (WP-26).
11. Existing settings in Electron's browser storage cannot be read by
    the Rune app. Users start with defaults for the six local
    preferences; everything stored in the daemon carries over.
