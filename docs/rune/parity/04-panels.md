> Appendix to [`../PARITY.md`](../PARITY.md). Detailed reading notes from the Electron source at commit `cc21181`, produced by reading every listed file. Nothing here was verified by running the app. Line numbers drift; re-check against the file before relying on one.

# 04 — Workspace panels (parity inventory)

Scope: files, file viewer/editor, diff, Changes, Checks, Review, Todos, Checkpoints, Processes, Timeline, Context, Summary/Tasks, PR bar, terminal and run dock.
All paths are relative to the repo root. `D/` = `desktop/src/`. Daemon = archcar (`crates/core/src/archcar/server.rs`, `crates/core/src/workspace.rs`).

**Read this first — several things named in the brief do not exist in the current app.** They are listed in §9 so the rewrite does not invent them: no stage/commit box, no "Suggest message", no revert, no push button in Changes; no merge-blocker/conflict list or force-push in Checks; no Review *panel* (only a "Review" button and per-file comments); no PR-thread resolve/reopen UI; no image/binary preview; no split diff; no terminal search, links, copy/paste handling, or "big terminal"; no script picker.

---

## 0. Panel registry and host chrome

Registered panels (`D/lib/panelRegistry.ts:63-76`), all `requiresWorkspace: true`, all lazily imported (`:50-61`):

| id | title | icon | kind | component |
|---|---|---|---|---|
| chat | Chat | send | tab | `pages/ChatSurface` (hosts file/commit viewer) |
| pr | Pull request | git-pull-request | strip | `pages/WorkspacePrBar` |
| summary | Summary | file-text | tab | `WorkspaceIntel.SummaryPanel` |
| files | Files | folder | tab | `pages/WorkspaceFiles` |
| changes | Changes | git-compare | tab | `pages/WorkspaceChanges` (default export `ChangesTab`) |
| checks | Checks | circle-check | tab | `WorkspaceTabs.ChecksPanel` |
| terminal | Terminal | terminal | dock | `pages/TerminalDock` |
| todos | Todos | circle-check | tab | `WorkspaceTabs.TodosPanel` |
| checkpoints | Checkpoints | history | tab | `WorkspaceTabs.CheckpointsPanel` |
| processes | Processes | monitor | tab | `WorkspaceTabs.ProcessesPanel` |
| timeline | Timeline | history | tab | `WorkspaceTabs.TimelinePanel` |
| context | Context | paperclip | tab | `WorkspaceIntel.ContextPanel` |

- `kind` seeds a split-out leaf's display: `strip`/`dock` land `compact` (no one-tab strip), `tab` lands `tabs` (`panelRegistry.ts:5-10`).
- Default layout (`D/lib/layout.ts:542-560`): row[ chat | column[ pr (compact, ratio 0.1) / column[ tabs {summary, files, changes, checks} with **changes active** (0.58) / terminal (compact) ] ] ], chat ratio 0.62. So todos, checkpoints, processes, timeline, context are **registered but not in the default layout** — reachable only via layout editing/add-panel.
- Min sizes: chat 360px wide, terminal 160px, others 220px (`D/lib/panelWidths.ts:9-49`).
- Each panel renders inside `<Suspense>` in `PanelLeaf` (`D/components/PanelLeaf.tsx:256`); this is why several panels read `resource.latest` instead of `resource()` to avoid the whole panel detaching/flashing during refetch (`WorkspaceIntel.tsx:152-156`, `WorkspacePrBar.tsx:23-29`).

Tab strip (owned by another inventory area, but the panel-specific parts):
- Tab badges (`PanelLeaf.tsx:49-63`): **Summary** = blocked-task count if >0 else open-task count (only when either >0); **Changes** = `changesBadge(...)` (see §4); **Checks** = `"run"` if `runRunning`, else active session count (only when `activeSessions > 0 || runRunning`). Others none.
- Tab shortcut hints (`PanelLeaf.tsx:16-22`): changes→`show-changes`, files→`show-files` (mod+alt+f), checks→`show-checks` (mod+shift+alt+c), summary→`show-summary` (mod+alt+n), terminal→`toggle-terminal` (mod+j) (`D/lib/shortcuts.ts:76-137`).
- The **Review button** is rendered in the tab bar of whichever leaf contains the `changes` panel (`PanelLeaf.tsx:222-224`) — see §7.1.
- Right-click / ContextMenu key / Shift+F10 on a tab → "Hide <title>" (unless it is the last visible panel) (`PanelLeaf.tsx:128-140, 176, 188-190`). ArrowLeft/Right/Home/End move between tabs with wraparound (`:85-95`).
- `actions.revealPanel(id)` (`D/store/actions.ts:470-478`): add the panel if hidden, un-collapse its leaf, activate, focus. Used by all "show-*" shortcuts and by `openFileInCenter` (reveals `chat`).

Refresh plumbing shared by Changes / diff / PR bar / Checks:
- `gitRevisionStore` (`D/store/gitRevision.ts:14-30`): per-workspace counter + global epoch. Bumped by daemon events `workspace_git_changed` (per workspace) and `inventory_changed` with a workspace (also triggers workspace refresh) (`D/store/reducer.ts:498-519`); `bumpAll()` on **window focus regain** and on **event-stream reconnect** (`D/store/index.ts:112-131`).
- `refreshOnGitChange(workspace, refresh)` (`gitRevision.ts:40-55`): does *not* fire on workspace switch (the resource key handles that); fires on revision change through `createSerialRefresh` — at most one refresh in flight and at most one owed behind it; failures swallowed, keep what is on screen (`D/lib/serialRefresh.ts:17-45`).
- `intelStore.version` (`D/store/intel.ts`): global counter bumped on daemon events `summary_updated` and `task_updated` (`reducer.ts:463-472`); Summary-panel resources are keyed on it.

---

## 1. Files browser (`D/pages/WorkspaceFiles.tsx`)

What the user sees: a collapsible file tree of the workspace worktree. No header, no search/filter box, no refresh button, no file counts, no git-status decorations.

Data source
- Resource keyed on `{workspace, rootPath}` (`:133-148`). If a `rootPath` prop is given it first tries the Electron-local lister `listWorkspaceFiles({rootPath, cap: 400})` (IPC `fs:list-workspace-files`), falling back to daemon RPC `list_workspace_files {workspace}` → `workspace_files {files}`. **The registered panel is mounted with only `workspace` (`PanelLeaf.tsx:256`), so in practice it always uses the daemon RPC.** `lib/workspaceFileSource.ts::preferArchcarWorkspaceFileList` is unused outside tests.
- Any throw → empty list (`:143-146`).
- **Cap: 400 files**, hard-coded on both sides (daemon `server.rs:2122-2125` `list_files(&workspace, 400)`; Electron `desktop/electron/main.ts:111-131`). Daemon listing = `git ls-files -z --cached --others --exclude-standard`, drop any path with a `.git` / `target` / `node_modules` component, `take(400)` **then** sort (`workspace.rs:4274-4310`); fallback is a recursive walk skipping the same three dir names and **all symlinks** (`workspace.rs:4312-4347`). So gitignored files never appear, and a repo with >400 files shows a silently truncated tree with no indicator.
- Electron-local lister: same git command with 3s timeout and 1 MiB maxBuffer, refuses when a remote daemon is configured (`electron/main.ts:111-131, 352-364`).
- **No refresh trigger**: fetched once per workspace mount. Not subscribed to `gitRevisionStore`; a new file does not appear until the panel remounts / workspace changes.
- A separate cached copy of the same RPC feeds `@`-mentions and file chips (`D/lib/workspaceFiles.ts:13-41`, one in-flight promise per workspace, failures not cached, `forgetWorkspaceFiles` to invalidate).

Tree building (`:20-48`)
- Split each path on `/`; last segment is a file, others dirs; a dir and a file with the same name at the same level are distinct nodes (`:29`).
- Sort: directories before files, then **byte-wise** name comparison (`<`/`>`, not `localeCompare`) to match Rust ordering (`:37-45`).

Collapse state
- **All directories start collapsed** (`collectDirPaths` → `setCollapsed`, `:150-159`). Re-seeded (everything collapsed again) whenever the workspace or the exact file list changes (seed = workspace + NUL-joined paths). In-memory only, not persisted.
- Click a dir row toggles it (`:168-173`); children render only while expanded (`:113`).
- "Lazy loading": there is none at the data level (one flat list); only icon `<img loading="lazy">` (`:61`).

Rows
- Indent `padding-left: 8 + depth*14 px` (`:74`).
- File row = `<button class="ws-file-row">` icon + name; click → `openFile(path)` = `openFileInCenter(workspace, path)` (`:132`) → reveals the chat panel and opens the file tab with scope `all` (`D/pages/openFileBridge.ts:31-38`, `ChatSurface.tsx:109-113`).
- Dir row = `<button class="ws-dir-row">` folder icon (open/closed variant) + name.
- No chevrons; the folder icon's open/closed art is the only expansion indicator. No keyboard arrow navigation beyond native button tab order; Enter/Space activate (native button).

Icons (`D/lib/materialFileIcons.ts`)
- `material-icon-theme@5.37.0` manifest (`material-icons.json`) + all `icons/*.svg` bundled as URLs (`:24-28`).
- File: lowercased basename → `fileNames[name]`, else longest-suffix-first extension match (`a.b.c` tries `b.c` then `c`) in `fileExtensions`, else default `file` (`:40-54`).
- Folder: lowercased basename → `folderNamesExpanded` / `folderNames`, else generic folder(-expanded) (`:56-62`).
- The icon id is exposed as the `<img title>` tooltip (`WorkspaceFiles.tsx:61`).

Context menu (`:160-167`, `D/lib/openWith.ts:30-52`)
- Right-click, or ContextMenu key, or Shift+F10 on a row (`:84-89, 100-105`).
- Absolute path = `rootPath ?? workspacesStore.row(ws).path` + `/` + relative (`openWith.ts:13-16`); empty menu when the root is unknown.
- Items: (1) file → "Open in default app" (icon = file-type icon); folder → "Open in Finder" / "Open in File Explorer" / "Open in File manager" by user-agent (`D/lib/workspaceOpenApps.ts:20-25`) — both call `openExternal(path)`; (2) "Open in Cursor"; (3) "Open in VS Code" — `openWorkspaceApp({rootPath: path, appId})`. All wrapped in `runShellAction(label, promise)` (toast on failure). These hit the local shell even for a remote daemon (will fail there).

States: "Loading…" while loading, "No files" when empty/failed (`:179`).

---

## 2. File viewer / editor (`D/pages/chat/FileViews.tsx`, hosted by `D/pages/ChatSurface.tsx`)

Where it lives: not a registry panel. It replaces the chat timeline inside the chat surface when a file tab is active.

File tab (ChatSurface)
- **Only one file can be open per chat surface** (`openFilePath` is a single signal, `ChatSurface.tsx:52`). Opening another file replaces it. The tab sits **before** the chat tabs, labelled literally **"File"** with a file icon; the full path is only the tooltip (`D/pages/chat/ChatTabs.tsx:69-99`). Click/Enter/Space selects; × "Close file".
- The scope the file was opened under is remembered so re-selecting the tab restores it (`ChatSurface.tsx:53-55, 240`).
- Switching workspace clears the open file and returns to chat (`:121-124`). The `close-active-chat` shortcut closes the file tab first if a file is showing (`:210-217`).
- Entry points to open a file: Files tree, Changes list (with scope), command palette, chat file chips, links in rendered markdown (`App.tsx:173-183`), permission cards (`Interactions.tsx:255`), composer chips.
- While a file/commit view is showing, `nav.setChatSurfaceShowsChat(false)` (affects turn-finished sound/attention) (`ChatSurface.tsx:72-77`).

FileView header (`FileViews.tsx:292-352`)
- Path text; in Diff mode a scope label: `all changes` / `uncommitted` / `commit <7-char sha>` (`:286-290, 303-305`).
- Mode buttons: **Diff** (default every time a FileView mounts, `:293`), **Edit**, and **Preview** only when `previewKind(path)` is non-null. If mode is `preview` and the path stops being previewable, falls back to diff (`:298`).
- `previewKind` (`D/lib/filePreview.ts`): only `md`, `markdown`, `mdx` → `"markdown"`; needs a dot in the basename.

### 2a. Diff mode
`DiffView` (`D/pages/WorkspaceChanges.tsx:211-239`) + `FileComments` below it.
- RPC `get_workspace_diff {workspace, path, scope}` → `workspace_diff {diff}`; default scope `all`. Key = workspace + path + scope.
- Re-read in place on git change (no loading flash); result discarded if the key changed mid-flight or the read failed (`:221-229`).
- States: "Loading diff…", "No diff" (empty/whitespace/failed), else `<Diff text defaultLang=langFromPath(path)>`.
- Daemon: `All` = diff against review base, `Uncommitted` = uncommitted diff, `Commit{sha}` = that commit's diff for the path; output **truncated at 200,000 bytes** (char-boundary safe) with trailing line `[Diff truncated after 200000 bytes. Open the file for full context.]` (`server.rs:6767-6803`). That line surfaces as a Diff "note" (§3). The RPC also marks the workspace "viewed" (`note_workspace_viewed`, `server.rs:2181`).

Per-file review comments (`FileViews.tsx:191-255`)
- Heading "Review comments". RPC `list_review_comments {workspace}` → filtered client-side to `file_path === path`. Fetched on mount/key change and after adding; not otherwise refreshed.
- Row: location (`L<n>` or `file`), body, `[status]`. No edit/resolve/delete.
- Add form: `line` input (max-width 70px, free text), body input ("Add a comment on this file…"), **Add** button; Enter in the body input submits. Empty body → no-op. Line is sent only if `Number(trimmed)` is an integer, otherwise omitted (file-level). RPC `add_review_comment {workspace, file_path, line_number?, body}` via `actions.addReviewComment` (`actions.ts:1323-1339`). Errors are swallowed silently (inputs keep their text). Success clears both inputs and refetches.
- Comments are *below* the diff, not anchored inline to lines.

### 2b. Edit mode — textarea-over-highlight editor (`FileViews.tsx:34-186`)
Load
- RPC `read_workspace_file {workspace, path}` → `workspace_file_content {content}`; `error {message}` or a throw shows the message **instead of the editor** as an empty-state (`:127-130`).
- Daemon rules (`workspace.rs:4386-4402`): path must be workspace-relative with only normal components (no `..`, no absolute; parent must canonicalize inside the root); must be a regular file (`not a file: …`); **> 2 MiB (2*1024*1024 bytes) → `file too large to edit (<n> bytes)`**; **any NUL byte → `binary file cannot be edited: <path>`**; invalid UTF-8 → `file is not valid UTF-8: <path>`. There is no image or binary preview — the user just sees that error text.

Layering (CSS `D/styles/layout/20-readiness-file-viewer.css:60-162`)
- `.ws-file-editor-scroll` (relative, overflow hidden, `--editor-gutter-w: <digits>ch`) contains three absolutely-positioned layers sharing font (`--code-font`, `--code-size` default 12.5px, line-height `--code-line` 1.5, `tab-size` `--code-tab` 2, `white-space: pre`, vertical padding 12px; tokens `D/styles/theme/01-tokens.css:46-51`):
  1. Gutter: left-pinned, width `gutter-w + 16px`, right-aligned numbers, border-right, opaque background, `pointer-events:none`, not selectable, z-index 1.
  2. `<pre class="hljs">` highlight layer, `pointer-events:none`, overflow hidden.
  3. `<textarea>`: transparent text and background, visible caret (`caret-color`), selection tint `rgba(120,140,255,.32)`, `overflow:auto`, `resize:none`, `spellcheck=false`. It is the only scroller.
- Text layers have `padding-left: gutter-w + 22px`, `padding-right: 14px` so long lines scroll *under* the gutter. **No soft wrap** — horizontal scroll.
- Scroll sync: textarea `scroll` copies `scrollTop/Left` to the highlight layer and `scrollTop` to the gutter (`FileViews.tsx:106-112`).
- Highlight input always gets a trailing `\n` appended if missing so the last line has height (`:97-100`). The whole buffer is re-highlighted on every keystroke (no incremental/virtualised rendering; the gutter renders one div per line).

Gutter model (`D/lib/editorGutter.ts`)
- `count = text.split("\n").length`; `digits = max(2, len(String(count)))`; active line = 1 + newlines before the clamped caret, clamped to `count`. Active line number is drawn in the normal text colour (`.ws-file-editor-gutter-line-active`); there is **no current-line background band**. Caret updates on input, select, click, keyup (`FileViews.tsx:152-172`).

Keyboard
- **Save**: the configurable `save` shortcut (default `mod+s`, `shortcuts.ts:137`), resolved against user keybinding overrides, handled only while the textarea has focus; `preventDefault` (`:161-165`).
- **Tab / Shift+Tab** (`D/lib/indent.ts`, wrapper `FileViews.tsx:114-124, 166-170`): indent unit is **two spaces** always (no tab chars, no per-language setting).
  - Collapsed selection + Tab: insert two spaces at the caret.
  - Otherwise (any selection, or Shift+Tab even with collapsed caret): operate on every whole line the selection touches. Indent prefixes each line with two spaces; dedent removes up to two leading spaces, or a single leading `\t` if there were no spaces. Block end is the line containing `selEnd`.
  - Selection restored (shifted by first-line delta at start, total delta at end, never before the line start) on a microtask.
  - No-op if text unchanged. Focus never leaves the editor via Tab.
- Nothing else is custom: no auto-indent on Enter, no bracket matching, no find/replace, no multi-cursor, no go-to-line. Undo/redo is the browser's native textarea stack — and the programmatic Tab edit (setting the controlled value) likely breaks native undo history.

Dirty state, save, footer (`:68-89, 175-182`)
- `dirty = draft !== loaded.content`.
- Footer left text precedence: status (`Saving…` / `Saved` / `Save failed` / `Save failed: <msg>`) → `Unsaved changes` → language id → `plain text`. Status is cleared on any input or Tab.
- **Save** button disabled unless dirty.
- Save RPC `write_workspace_file {workspace, path, content}` → `workspace_file_written`. Daemon is a plain `fs::write` overwrite with the same path-escape checks (`workspace.rs:4405-4410`).
- **Bug-level quirk to decide on**: after a successful save `loaded.content` is not updated, so the editor stays "dirty" (Save stays enabled; footer shows "Saved" until the next keystroke, then "Unsaved changes") until the file is reloaded. Only the parked stash entry is cleared.
- **No conflict detection on external change.** The editor does not subscribe to git/file-change events and does not re-read while mounted; the daemon does no mtime/hash check. A save silently overwrites whatever an agent wrote in the meantime. (The Diff tab does refresh; the Edit tab does not.) No "discard changes" / revert button and no confirm when closing a dirty file tab — the draft is parked instead.

Draft stash (`D/lib/editorDraftStash.ts`)
- In-memory `Map` keyed `realm:workspace:path` (realm = daemon tab realm, so the same name+path on another daemon is distinct). Not persisted across app restarts.
- On editor unmount: park the text if dirty, else delete any stale entry (`FileViews.tsx:62-67`). On each successful load: `take()` the parked text (removing it) and use it as the draft, else use file content (`:58-61`).
- Survives: Diff↔Edit mode switches, closing and reopening the file tab, pane focus changes in a split (which remount the chat surface), workspace switches.
- Cleared on successful save. `migrateRealm(from,to)` re-keys entries when startup corrects a provisional realm.
- The editor is keyed on `nav.tabRealmSession()` so a daemon switch remounts it and parks under the old realm (`:334-340`).

### 2c. Preview mode (`:260-284`)
- Re-reads the file with `read_workspace_file` (the **saved** file, not the unsaved editor draft), renders `renderMarkdownDocument` into `.markdown-body` (max-width 78ch, padding 20/24/32). Raw HTML is escaped; fenced code is highlighted with the same tokens. Same error empty-state as the editor. Not refreshed on external change.

### 2d. Syntax highlighting (`D/lib/highlight.ts`)
- Library: **highlight.js 11** `lib/common` bundle; synchronous; styles in `D/styles/syntax.css`.
- `langFromPath` (`:65-72`): basename `dockerfile`/`makefile` (case-insensitive) special-cased; otherwise extension (or the whole lowercased basename if no dot) through this table, and only if hljs has the grammar:
  ts,tsx,mts,cts→typescript; js,jsx,mjs,cjs→javascript; py,pyi→python; rs→rust; go; rb→ruby; java; kt→kotlin; swift; c,h→c; cpp,cc,cxx,hpp→cpp; cs→csharp; php; sql; json; css; scss; less; html,xml,svg,vue→xml; md,markdown→markdown; sh,bash,zsh→bash; yml,yaml→yaml; toml,ini→ini; dockerfile; makefile.
- `highlightCode` (editor): known lang → `hljs.highlight(..., ignoreIllegals)`; **unknown lang → `highlightAuto`** (auto-detect); on throw → escaped text.
- `highlightLine` (diff): known lang only; unknown → escaped plain text (no auto-detect).

### 2e. Commit view (`FileViews.tsx:356-385`)
- Opened from the Changes header button (§4). Header "Commit <full sha>" + × Close (returns to chat). It has **no tab** in the chat tab strip.
- RPC `get_commit_diff {workspace, commit}` → `commit_diff {diff}`; daemon runs `git show --stat --patch --format=medium <validated ref>` (`workspace.rs:5165-5178`) — **not size-truncated**. Rendered by `<Diff>` with no `defaultLang`; the commit header + `--stat` block become the diff preamble.
- States "Loading…", "No diff". Not refreshed.

---

## 3. Diff rendering (`D/components/Diff.tsx`, `D/lib/diff.ts`, `D/lib/wordDiff.ts`, `D/lib/htmlRuns.ts`, `D/styles/layout/11-diff.css`)

- **Unified only.** No split/side-by-side mode, no toggle.
- Structure: optional preamble strip → one block per file → optional notes. Zero files → "No changes."

Parsing (`diff.ts:128-261`)
- Strips one trailing newline, splits on `\n`.
- `diff --git a/x b/y` opens a file (split at the last ` b/`; quotes and `a/`/`b/` prefixes stripped).
- `---`/`+++` (only before the first hunk of a file): `/dev/null` on `---` → status `added`, on `+++` → `deleted`; `+++` sets the path. Opens a file if none is open (handles headerless diffs).
- Hunk header regex `^(@@ -(\d+)(?:,\d+)? \+(\d+)(?:,\d+)? @@)(.*)$` → `header`, start line numbers, `section` (trailing function context, trimmed).
- Body lines: first char ` `/`+`/`-` → context/added/removed with running old/new numbers. `\ No newline at end of file` lines are skipped (not shown). **A bare empty line ends the hunk** (git writes empty context as a single space).
- Metadata between header and first hunk: `new file mode`→added, `deleted file mode`→deleted, `rename from/to`→renamed (+oldPath), `Binary files `/`GIT binary patch`→binary; `index`, `old mode`, `new mode`, `similarity index`, `dissimilarity index`, `copy from/to` are swallowed.
- Anything else is prose: before the first file → `preamble` (trimmed lines; e.g. `git show` header and `--stat`), after → `notes` (e.g. the daemon truncation notice); it also closes the current file/hunk.
- Finalize per file: additions/deletions counted from rows (not from git numstat); `gutterDigits = max(2, digits of the largest line number)`; `oldPath` nulled when equal to `path`.

File block (`Diff.tsx:61-113`)
- Header is a button (sticky at top of its scrollport, z-index 2): chevron, generic `file-code` icon, `oldPath → path` when renamed (old path struck through), status pill for anything but `modified` (`added` / `deleted` / `renamed` / `binary`, uppercase), `+N -M` counts (hidden for binary). Path falls back to the literal "diff".
- Click toggles **file collapse** (default open; state is per mounted block, lost on re-parse/remount). Titles "Collapse file"/"Expand file", `aria-expanded`.
- No hunks → "No textual diff" (binary/mode-only).
- Body scrolls horizontally per file; rows container is `width:max-content; min-width:100%` so row tints span the full scroll extent.

Hunk (`Diff.tsx:11-59`)
- Hunk header is a button: chevron + `@@ -a,b +c,d @@` + muted section text; the label is `position: sticky; left: 0` so it survives horizontal scroll. Click toggles **hunk collapse** (default open).
- No "expand context"/"load more lines" between hunks. No collapse-all.

Rows
- Columns: old line no., new line no., sign (`+`/`-`/space), code. Both gutters + sign are `position: sticky` (pinned during horizontal scroll); gutter width `var(--diff-gutter-w) + 12px` per column, per-file.
- Numbers and signs are drawn with CSS `::before { content: attr(data-n) }` so **copying a selection yields code only** (no numbers/signs) (`11-diff.css:171-190`).
- `white-space: pre` — no wrapping. Row tints for added/removed; context rows plain.
- Syntax highlighting: **per line** via `highlightLine(code, lang)` — lang from the file's path, else `defaultLang` prop; multi-line constructs (block comments/strings) lose context by design (`highlight.ts:86-98`).

Word-level diff (`diff.ts:86-108`, `wordDiff.ts`)
- Within a hunk, each run of removed rows immediately followed by added rows is a candidate. **Only equal-length runs pair** (i-th removed ↔ i-th added); n-for-m is left with plain row tint (`wordDiff.ts:106-109`).
- Tokenise with `/\w+|\s+|[^\w\s]/g`; LCS over tokens (O(n·m) table); differing tokens merged into contiguous char ranges.
- Skipped (null) when: lines identical; either side **> 400 tokens**; nothing differs; or the whole of both lines differs (no token in common).
- Ranges are spliced into the hljs HTML by flattening it to runs with class stacks, decoding entities, and re-emitting with `<span class="diff-word">` split at syntax-span boundaries (`htmlRuns.ts:47-124`). `.diff-word` gets a stronger add/del background.

Large-diff limits
- Workspace/file diffs: daemon truncation at 200,000 bytes (§2a). Checkpoint compare: 64 KiB (§7.3). Commit view: none.
- Client: no virtualisation, no per-file line cap, no "large diff hidden" gate — every row of the returned text is rendered and highlighted synchronously in a memo.

Comments in diff: none inline. Per-file comments are the separate list under the diff (§2a).

---

## 4. Changes panel (`D/pages/WorkspaceChanges.tsx`)

What the user sees: a header "Changes" + scope dropdown (+ an icon button when a commit is selected), then a flat list of changed files. **That is all** — no staging checkboxes, commit message box, "Suggest message", commit button, revert/discard, push, or recent-commit rows (see §9).

Scope selector (`:14-34, 153-177`)
- `CompactSelect`, placement down, tooltip "Which changes to list". Options: **All changes** (`"all"`), **Uncommitted** (`"uncommitted"`), then a group **"Recent commits"** with one option per commit labelled `<7-char sha> <subject>`, value `commit:<sha>`.
- Wire type: `"all" | "uncommitted" | {commit:{sha}}` (`D/bridge/protocol/requests.ts:330-334`).
- Default scope: the registered panel starts on **All changes** (`:246`); the reusable `ChangesRows` component defaults to `uncommitted` if not told (`:113`). Scope is component-local — resets to All on remount, not persisted.
- If the selected commit drops out of the recent list after a refresh, the scope keeps the sha (the select has no matching option) — untested edge.

Recent commits
- RPC `get_recent_commits {workspace, limit: 15}` → `recent_commits {log}`; daemon clamps limit to 1..200 (default 20) and returns `git log --oneline --decorate -N <workspace branch>` (`server.rs:2343-2353`, `workspace.rs:4557-4569`).
- Parsed by `parseCommitLog` (`D/lib/commitLog.ts`): per non-empty trimmed line, sha = up to first space; a leading `(refs)` group is split off as `refs` **only when a subject remains after it**; `shortSha` = first 7 chars. The sha git prints is already abbreviated; that abbreviated sha is what is sent back as the scope.
- When a commit scope is active, a `git-compare` icon button "Open the full commit diff" appears → `openCommitInCenter(workspace, sha)` → CommitView (§2e) (`:180-190`).

File list
- RPC `get_workspace_changes {workspace, scope}` → `workspace_changes {files: DiffFileSummary[]}`; `DiffFileSummary = {path, additions?, deletions?, staged, unstaged, untracked}` (`D/bridge/protocol/workspace.ts:113-120`). Daemon: All → `all_file_change_summaries` (everything since the review base incl. uncommitted), Uncommitted → `diff_file_summaries`, Commit → `file_summaries_for_commit` (`server.rs:2161-2179`). Calling it marks the workspace viewed.
- Row = button: material file icon, **full relative path** (flat list, no tree/grouping), then `+A` `-D`, or the word **`binary`** when either count is null (`:36-46`). `staged`/`unstaged`/`untracked` flags are **not displayed**. No status letter (M/A/D), no per-row actions, no context menu.
- Click → `openFileInCenter(workspace, path, scope)`: opens the file tab in Diff mode with the list's current scope (`:201, 248`).
- States: "Loading…" (first load / scope or workspace switch), "No changes" (empty or failed read).

Refresh (`:137-151`)
- On git change / focus / reconnect: re-read changes **and** commits in parallel, in place (no loading flash). Applied only if the workspace is unchanged and (for files) the scope is unchanged; a failed read (`null`) keeps what is shown.

Badge count logic (`D/store/changesCount.ts`, `PanelLeaf.tsx:55-58`)
- `changesBadge(listed, changedFiles)`: `count = listed ?? changedFiles`; shows the number if >0 else no badge.
- While the Changes panel is mounted with `reportCount`, it reports the length of the list it is actually showing — **whatever scope is selected** — once the resource is `ready` (never the stale list during a switch) (`:128-135`); withdrawn on unmount/workspace change.
- When not mounted, the badge uses the workspace row's `changedFiles`, which the daemon computes as the size of the default "All changes" list (`workspace.rs` `listed_change_count`).
- Consequence: selecting a commit scope changes the tab badge to that commit's file count.

Shortcuts: `show-changes` and `show-uncommitted` both just reveal the Changes panel (`App.tsx:302-309, 381-388`) — `show-uncommitted` does **not** switch the scope.

---

## 5. Checks panel (`ChecksPanel`, `D/pages/WorkspaceTabs.tsx:479-626`)

A flat, read-only scroll of three labelled sections. No buttons that run anything.

Data (all keyed on workspace only)
- `get_checks_summary` → `checks_summary {summary}`; the only one refreshed on git change (in place) (`:480-496`).
- `get_pull_request_readiness` → `pull_request_readiness {text}`; fetched once.
- `list_workspace_checks` → `workspace_checks {checks: {label, command, …}}`; fetched once.
- `list_workflow_runs` → `workflow_runs {summary: {runs[], unavailable?}}`; fetched once.
- **No polling in this panel**; readiness / workflow runs / local checks only refresh when the panel remounts or the workspace changes.

Section "Git status" (`:549-566`)
- One line: glyph + label + (if the workspace row has `prUrl`) an external-link button "Open pull request" → `openExternal(url)`.
- Label (`:396-402`): the readiness text's `Review decision:` field lower-cased with `_`→space, if present and not "unknown"; else "Waiting for PR review" when the summary has a PR number; else "No pull request yet".
- Tone (`:404-410`): label contains "approved" → passed; contains "change" or "blocked" → failed; PR exists → running; else unknown.
- Glyphs (`CheckGlyph`, `:412-418`): passed `✓`, failed `×`, running `•`, unknown `○`. Same component is reused by the Summary panel.

Section "GitHub Actions" (logo + label) (`:567-609`)
- Loading: "Loading workflow runs…" (also shown forever if the RPC fails → null).
- `summary.unavailable` set → "No GitHub Actions for this branch." with the reason as tooltip.
- No runs → "No runs for this branch yet."
- Else the **first 8 runs**: glyph, name, `#<number> <conclusion || status>`, external-link button "Open run on GitHub".
- Tone: conclusion `success` → passed; `failure`/`timed_out`/`startup_failure`/`action_required` → failed; status ≠ `completed` → running (queued counts as running); otherwise (cancelled/skipped) → unknown.

Section "Checks" (`:610-623`)
- If the parsed readiness has checks: one `FlatCheckRow` each — glyph, GitHub-Actions icon, name (tooltip = name), status text (lower-cased, `_`→space), and an external-link "Open check" button when the row has a `detail` (**the detail string is treated as a URL**).
- Else if local configured checks exist: `LocalCheckRow` each — glyph always `○` (unknown), a `⌘` provider mark, label (tooltip = the command), status text literally `local`. **Local checks cannot be run from here and never show a result.**
- Else "Loading…" (while readiness or summary loads) / "No checks yet".

Readiness text parser (`D/lib/prReadiness.ts`)
- `field(text, label)`: first line matching `^<label>:\s*(.+)$` → State, Review decision, Merge state.
- `sectionLines(text, title)`: lines after a line exactly `<title>:` until the next `Word words:` heading; keeps those starting `- `.
- Checks section: drop `none`; each `name: status - detail` → split on ` - ` (max 2) then on `: `; status defaults `unknown`.
- `checkTone`: ends with success/passed/pass/approved/completed → passed; contains fail/failure/error/cancel/timed_out/action_required → failed; contains pending/queued/running/in_progress/waiting/requested → running; else unknown.
- `attention` ("Attention needed" section), `state`, `mergeState` are parsed but **not rendered** anywhere in this panel. So there is no merge-blocker or conflict list UI here; conflicts only surface as the PR-bar state (§6).

Not in this panel: force-push, run-checks, check logs (`get_check_log` exists in the protocol but has no UI caller).

---

## 6. PR bar / strip (`D/pages/WorkspacePrBar.tsx`, `D/lib/workspacePrAction.ts`)

A one-line strip (panel id `pr`, kind `strip`): **[state glyph] [#N chip] [title] [detail] [action button]**.

Elements (`:195-235`)
- State glyph: `workspace-git-state workspace-git-state-<state>` (+ `-motion-<kind>` class). Tooltip `title · detail`. Deliberately the same glyph/colour the sidebar row uses.
- `#<prNumber>` chip (only when the row has a PR number): tooltip "Open pull request", shows the `open-pr-github` shortcut hint (mod+shift+g); click → `openExternal(prUrl)`.
- Title text; optional detail text (check tally).
- Action button: label = `actionLabel` or **"Clean"** when there is none; shows "…" while busy; disabled when action is `none` or busy; shortcut hint per action: create→`create-pr`, push→`push-branch` (mod+shift+y), merge→`merge-pr` (mod+shift+m), view→`open-pr-github`.
- Root gets the state's `cssClass` (`ws-pr-status-muted|pending|failed|ready|merged`).

State derivation (`workspacePrAction.ts:62-301`). Inputs: row `prNumber/prState/prChecks/prCheckCounts/changedFiles/additions/deletions/branchAhead/branchBehind` + checks summary `check_status/check_exit_code/pull_request_checks/pull_request_check_counts/branch_ahead/source_branch_ahead/branch_behind/conflicting_workspaces` (summary wins over row where both exist).
- Effective check verdict: the **local** `check_status` if set and not `exited`/`stopped` (those are lifecycle, not verdicts), else the GitHub rollup `prChecks`.
- passed = success|passed|passing|pass; failed = failing|failed|failure|error; running = pending|running|queued.
- `ahead = branchAhead ?? sourceBranchAhead ?? 0`; `branchChanged = additions>0 || deletions>0`.

Evaluated in this order — **the 12 states**:

| # | condition | state | title | css | button | action | glyph | motion |
|---|---|---|---|---|---|---|---|---|
| 1 | no PR, `changedFiles>0` | no-pr | No pull request yet | muted | Create PR | create | git-branch | — |
| 2 | no PR, `ahead>0` | unpushed | Unpushed commits | pending | Push | push | arrow-up-circle | — |
| 3 | no PR, branchChanged | no-pr | No pull request yet | muted | Create PR | create | git-branch | — |
| 4 | no PR, otherwise | no-changes | No changes | muted | "Clean" (disabled) | none | circle-dashed | — |
| 5 | PR merged | merged | #N merged | merged | View | view | git-merge | — |
| 6 | PR closed | closed | #N closed | muted | View | view | circle-slash | — |
| 7 | conflicts>0 | conflict | Merge conflicts | failed | Resolve | view | alert-circle | attention |
| 8 | changedFiles>0 | uncommitted | Uncommitted changes | pending | Push | push | circle-dot | — |
| 9 | ahead>0 | unpushed | Unpushed commits | pending | Push | push | arrow-up-circle | — |
| 10 | checks failed | checks-failed | Checks failing | failed | Fix Checks | view | circle-x | attention |
| 11 | checks running | checks-running | Checks running | pending | Review | view | loader-circle | spin |
| 12 | behind>0 | behind-base | Behind base | pending | Update | view | arrow-down-circle | — |
| 13 | not passed | checks-unknown | No checks reported* | muted | Review | view | git-pull-request | — |
| 14 | passed | ready | Checks passed | ready | Merge | merge | circle-check | — |

  *For `checks-unknown` with a non-empty tally: title becomes "Checks skipped" if all were skipped, else "Checks inconclusive" (`:151-160`).
- Detail tally (only for checks-failed / checks-running / checks-unknown / behind-base / ready, and only if `prCheckCounts.total > 0`): `"<passed>/<total−skipped> passed[, N failed][, N running][, N skipped]"`; the "x/y passed" part is omitted when nothing ran (`:123-146`).
- Glyph map and motion map: `:305-333` (motion CSS in `D/styles/motion/03-pr-state.css`).

**What the action button actually does** (`:124-193`) — it never performs the git/GitHub operation directly. It **queues a prompt into an agent chat**:
1. Map action → `WorkspaceGitAction`: create→`create_pr`, push→`push_branch`, merge→`merge_pr`, view→`open_pr`. (So "View", "Resolve", "Fix Checks", "Review", "Update" all send the **`open_pr`** prompt — they do *not* open a browser.)
2. Pick the chat thread: loaded non-shell threads (refresh if none loaded) → the selected thread, else the first; if there are none, create one: `create_chat_thread {workspace, provider: "codex", title: "Git control"}` and add it to the store.
3. `get_workspace_git_action_prompt {workspace, action, thread_id}` → `{prompt, visible_input}`.
4. Select that thread; `ensure_chat_thread_session {workspace, thread_id, kind}`; `queue_chat_input {thread_id, input: prompt, visible_input, kind: "control_command", session_kind}`.
5. Toast `"<visible_input> queued in chat."`; on failure toast `Action failed: <err>`. Busy flag guards re-entry.

Keyboard shortcuts behave differently from the button (`App.tsx:310-334`):
- `merge-pr` → `merge_pull_request {workspace}` RPC directly; `push-branch` → `push_branch {workspace, force:false}` directly; `open-pr-github` → open `prUrl` in the browser.
- **`create-pr` → `actions.refreshPullRequest` (i.e. `refresh_pull_request`), not a create.** Likely a bug or a deliberate "discover PR" — flag for a product decision.

Polling / refresh
- Checks summary: `get_checks_summary` on workspace change; refetched on every git change/focus/reconnect; plus a 10 s timer (`CHECKS_BUSY_POLL_MS`) that, **only while the window is focused**, refetches if `check_status` or `run_status` is `running`, or if ≥60 s (`CHECKS_IDLE_POLL_MS`) have passed since the last result (`:31-75`).
- A module-level `lastChecksByWorkspace` map supplies the last-known summary during loading/failure and on workspace switch (prevents the strip blinking and showing the previous workspace's checks) (`:23-53`).
- GitHub sync: `refresh_pull_request {workspace}` once on mount / whenever `workspace | prNumber | shouldSync` changes, then **every 60 s**, single-flight, only when `shouldSyncPullRequest(row)`: PR exists and state is open (missing state treated as open), or no PR but the branch has additions/deletions (to discover PRs opened outside the app). Never for merged/closed. Errors ignored. After it, refetch the checks summary. (This 60 s timer is *not* gated on window focus.) (`:87-115`, `workspacePrAction.ts:102-115`)

No "archive after merge" action exists in the bar; `archive-workspace` is a separate global shortcut (`App.tsx:315-319`).

Unregistered `PrPanel` (`D/pages/WorkspaceIntel.tsx:572-764`) — exported but **not in the registry and not rendered anywhere**. It is the only place holding direct PR controls: state row, "N ahead / M behind · K changed file(s)", "Generate from workspace" (`get_pull_request_draft` → title/body), "Open as draft PR" checkbox, title input, body textarea, **Create PR** (`create_pull_request {title?, body?, draft}`), **Push branch**, **Refresh**, **Merge PR**, **Force push** (`push_branch force:true`), **Open in browser**, **Readiness detail** (raw `get_pull_request_readiness` text in a `<pre>`). Treat as dead code unless product wants it back.

`D/lib/workspaceBriefing.ts::deriveWorkspaceBriefing` (topbar summary / next-action / 5 tiles) is also **unused in non-test code**.

---

## 7. Review, Todos, Checkpoints, Processes, Timeline, Context, Summary/Tasks

### 7.1 Review — a button, not a panel (`ReviewPromptButton`, `WorkspaceTabs.tsx:630-690`)
- Rendered in the tab bar of the leaf holding `changes`. Label "Review" / "Queueing…" (disabled while busy). Shortcut `start-review` (mod+shift+r) dispatches `archductor:start-review`; only the focused pane's button reacts.
- Action: reveal the Changes panel; pick/create a chat thread exactly like the PR bar (new thread title **"PR review"**, provider `codex`); `get_workspace_git_action_prompt {action: "open_pr"}`; select thread; `ensure_chat_thread_session`; `queue_chat_input {kind: "review_prompt"}`; toast "<visible_input> queued in chat." / "Review failed: …".
- Review comments UI = the per-file list/add form under a file diff (§2a). There is **no** list-all-comments view, no status change, and **no PR review-thread list with resolve/reopen**: `actions.resolveReviewThread` (`resolve_review_thread`) exists (`actions.ts:1304-1307`) but has no caller in the UI.

### 7.2 Todos (`TodosPanel`, `WorkspaceTabs.tsx:29-85`)
- Title "Todos". Rows: `#<id> <status>` + text. Read-only (no toggle/complete/delete — there is no update RPC).
- Add: input "Add todo..." + **Add Todo** button; Enter submits; empty → no-op. Input is cleared optimistically and restored if the RPC throws. RPCs: `list_todos`, `add_todo {workspace, text}`; refetch after add.
- States "Loading…" / "No todos". Fetched once per workspace; not live-updated by events (unlike the Summary tab, which is keyed on intel version).

### 7.3 Checkpoints (`CheckpointsPanel`, `WorkspaceTabs.tsx:89-214`)
- Title "Checkpoints". Create row: input "Checkpoint message" + **Create** (Enter submits). Empty → feedback "Checkpoint message required.".
- RPCs: `list_checkpoints`; `create_checkpoint {message}` → "Created checkpoint #id"; `restore_checkpoint {checkpoint_id}` → "Restored checkpoint #id"; `delete_checkpoint` → "Deleted checkpoint #id"; `compare_checkpoint {checkpoint_id}` → `checkpoint_diff {diff, truncated}`. Failures: "<Verb> checkpoint failed: <msg>". A daemon `error` response to create/restore yields empty feedback (silent).
- Row: `#<id> <created_at> - <message>` (**`created_at` printed raw** — it is epoch seconds, not formatted), buttons **Compare**/**Hide diff**, **Restore**, **Delete** (destructive style).
- Compare: toggles; only one checkpoint's diff open at a time; shown as **plain `<pre>` text, not the Diff component**; appends `\n[diff truncated]` when truncated; empty diff → "No differences from the working tree.". Daemon caps at **64 KiB** (`TURN_CHECKPOINT_DIFF_MAX_BYTES`, `workspace.rs:103, 6659-6671`).
- **Restore has no confirmation** and the daemon does `git reset --hard <commit>` + `git clean -fd` (`workspace.rs:6673-6690`) — destructive. **Delete has no confirmation** either. The native port should decide whether to add confirms.
- States "Loading…" / "No checkpoints yet.".

### 7.4 Processes (`ProcessesPanel`, `WorkspaceTabs.tsx:218-353`) — section title "Runtime"
- Buttons: **Run** (`run_workspace_script` → "Run started (pid N)" / "Run failed"; refetch processes+log), **Stop** (`stop_workspace_script` → "Run stopped (pid N)" / "Stop failed"; refetch processes), **Refresh log**, **Recover stale processes** (`recover_workspace_lifecycle_jobs`, global not per-workspace → "No stale processes found." or "Recovered N lifecycle job(s) and reconciled M stale process record(s)."; refetch both).
- Spotlight row: "Spotlight testing: active|off" + **Start spotlight** (`start_spotlight`; "Starting spotlight…" → "Spotlight active" or the error) / **Stop spotlight** (`stop_spotlight`; "Spotlight stopped"). Status from `get_spotlight_status`.
- "Processes": `get_workspace_processes` → a **preformatted text blob** in `<pre>` ("No processes" when empty).
- "Latest run log": `get_run_log` → raw text in `<pre>` ("No run log yet."); **ANSI is not rendered here** (unlike the run dock). Daemon reads the entire latest run log file with no size cap (`workspace.rs:3323-3328`).
- Run/Stop always enabled regardless of state. No polling; manual refresh only.

### 7.5 Timeline (`TimelinePanel`, `WorkspaceTabs.tsx:357-387`)
- Title "Timeline". `list_workspace_timeline` → events; rendered **newest first** (client reverses). Row: `<created_at> · <kind>` + summary (raw timestamp). Read-only, fetched once. States "Loading…" / "No events yet".

### 7.6 Context (`ContextPanel`, `WorkspaceIntel.tsx:420-568`)
- Title "Context", subtitle "Branch-local continuity for this workspace — not durable memory."
- Kind `<select>`: note, file, summary, context pack, memory (values `note|file|summary|context_pack|memory`; default note). Text input "Note text or file path…" (Enter = Add, unpinned). Buttons **Add** and **Add pinned**.
- RPCs: `list_context_attachments`; `add_context_attachment {workspace, source: "local", kind, body_or_ref, pinned}`; `remove_context_attachment {attachment_id}` (no confirm). Empty input → "Enter a note or a file path."; errors shown inline.
- List shows only `source === "local"` attachments: `[📌 ]<kind>` + body/ref + **Remove**. No file picker — a file is a typed path; no validation client-side.
- Empty "No pinned notes or files yet." The Archivum section is commented out on purpose.

### 7.7 Summary (`SummaryPanel`, `WorkspaceIntel.tsx:102-362`; `D/lib/summaryWorkItems.ts`)
Resources — all keyed `workspace:intelVersion` so they refetch on `summary_updated` / `task_updated` events; all rendered from `.latest` (stale-while-refetch):
- `list_summaries` → the one with `scope_type === "workspace"`.
- `list_tasks`, `list_todos`, `list_session_overlaps`.

Status line
- Provenance: "No summary yet", or `<author> · updated <relative time>` where author = "Human-edited" (`source_refs` contains `human:desktop`), else "Agent-maintained" (`archductor:agent`), else "Placeholder draft".
- **Refresh** icon button: `refresh_summary {workspace, scope_type:"workspace"}` → feedback "Refreshing…" → "" or "Already up to date." (when `result.changed` is false) or the error.
- **Edit** (pencil) toggle: "Edit summary" / "Stop editing" (toggle-off = cancel, discards the draft).

Body
- Read mode: agent markdown rendered (`renderMarkdown`) or "Loading…" / "No summary yet — it appears once the agent has something to record."
- Edit mode: textarea seeded with the saved text (long placeholder about goal/status/decisions/next/open questions) + **Save** (`save_summary {scope_type:"workspace", body_markdown: trimmed, source_refs:["human:desktop"]}`; empty → "Nothing to save."), **Draft for me** (`draft_summary` → replaces the textarea content; "Drafting…" → "Draft ready — review, then save."), **Cancel**.

"Current chat" section (`:364-414`)
- For the workspace's selected thread: `get_context_briefing {workspace, thread_id}`, then extract the body of the `## Current chat` heading up to the next `## ` (regex `/## Current chat\n\n([\s\S]*?)(?=\n## |$)/`), render as markdown. Keyed on workspace+thread+intel version.
- Empty states: "Select a chat to see its maintained context here." / "Loading…" / "No maintained context for this chat yet — it appears after the next turn."

"Tasks" section — tasks and todos merged into one list
- Item fields: tone glyph, title, muted detail, status control. Task detail = `owner · intended_areas joined by ", "`; todo detail = "from chat" when `source === "context"`.
- Todo statuses collapse to `todo`/`done`. Tone: blocked→failed, in_progress/review→running, todo→unknown, done→passed.
- Sort: status order blocked, in_progress, review, todo, done; then tasks before todos; then id ascending.
- **Tasks** get a native `<select>` over `TASK_STATUSES` (labels with `_`→space) → `update_task {workspace, task_id, update}`. Choosing `blocked` on a task with no reason opens a blocking **`window.prompt("Why is \"<title>\" blocked?")`** — cancel/empty aborts (the select is left showing the new value until refetch); leaving blocked clears `blocked_reason: null`. Errors → feedback line. Then refetch tasks.
- **Todos** show status as plain text (read-only).
- A "Blocked: <reason>" note line follows a blocked task.
- Empty: "Loading…" / "No open work tracked in this branch."

"Overlapping sessions" section (only when non-empty): `"<session> ↔ <other session>"` + "N shared file(s)", running tone.

Not present: there is no separate "Tasks" panel, no "contributions", "session runs" or "snapshot diff" sections in the current Summary panel (see §9). `D/lib/backgroundTasks.ts` (stage labels "Starting agent / Agent working / Running checks / Writing summary / Opening pull request / Ready for review / Failed / Cancelled", tone, progress = (index+1)/6, summary `stage — detail`) is used only by the **Dashboard** page, not by a workspace panel.

---

## 8. Terminal and run dock (`D/pages/TerminalDock.tsx`, `D/pages/TerminalPanel.tsx`, `D/store/terminal.ts`, `D/lib/terminalInput.ts`, `D/lib/runScripts.ts`, `D/lib/ansi.ts`)

### 8a. Dock shell (`TerminalDock.tsx:237-422`)
- Panel id `terminal`, kind `dock`. Tab bar: **Setup** (bolt icon, "Setup prompt"), **Run** (play icon, "Run prompt"), then one numbered tab per terminal (`1`, `2`, … = position, tooltip "Terminal N", each with × "Close terminal"), then **+** "New terminal". Far right: collapse/expand chevron showing the `toggle-terminal` hint.
- Initial tab is always **Setup**; active tab is component state (resets on remount).
- Expanded state persisted in `localStorage["archductor.terminalDock.expanded"]` ("1"/"0"); **default expanded** when never set. Collapsed = only a terminal icon button ("Open terminal dock") + the chevron; body unmounted.
- `toggle-terminal` (mod+j): reveal the terminal panel, then toggle expanded on the **focused pane's** dock and focus the dock root (`App.tsx:377-380`, `TerminalDock.tsx:289-299`).
- No resize handle of its own; height comes from the layout split.
- **Max 6 terminals** per workspace (`MAX_TERMINALS`); + is disabled at the cap.

### 8b. Setup / Run consoles (`PromptTab`, `:69-235`)
- Heading "Setup Prompt" / "Run Prompt"; a pulsing "Running" badge when the workspace row's `runRunning` is true (shown on both tabs).
- Run tab only: **configured run scripts list** (`get_workspace_run_scripts` → `{id, command, available_in[], default, runnable_here, unavailable_reason?}`), display-only rows: id, "Default" badge, availability label ("Local" / "Local + cloud" / "Cloud only" / "Unavailable"; empty list → "Local"), status text ("Default run script" / "Runnable here" / `unavailable_reason` / "Not available in this environment"); non-runnable rows dimmed; tooltip = status text. **Not clickable — no script picker; only the default can be started.**
- Console area:
  - If the latest run log has any non-whitespace content: `<pre>` with **ANSI → HTML** via `anser` (`Anser.ansiToHtml(text, {use_classes:false})`, inline colour styles, HTML-escaped; fallback to plain escaping).
  - Else: the generated "build this script" prompt text (`get_workspace_script_prompt {workspace, kind}`), or "Loading…" / "No output yet.".
  - **Both tabs read the same `get_run_log`** (the latest *run* process log); the Setup tab does not show the setup log.
- Log polling: `get_run_log` on mount; **every 1500 ms while `runRunning`**; once more after every start/stop attempt (so the last output is not lost).
- Footer: title "Build Setup Script"/"Build Run Script" and
  - **Run Setup** (`start_workspace_setup`) / **Run Default** (`start_workspace_run`) → toast "<label> started as pid N." or the error.
  - **Stop Run** (`stop_workspace_run`) → toast "Run stopped for pid N.".
  - Visibility (`scriptConsoleActions`, `runScripts.ts:43-54`): Stop only on the Run tab while running; Start whenever not pending and not (run tab + running) — so **Run Setup is offered even while a run is live**; both hidden while a request is pending (shows "Starting…"/"Stopping…").
  - **Queue Bootstrap Draft** / **Queue Launch Draft** (shown when the prompt is non-empty): `queue_chat_input {thread_id: selected thread, input = visible_input = prompt, kind: "user", session_kind}` → toast "Setup Prompt queued to chat." / "Run Prompt queued to chat."; with no selected chat → toast "Open a chat to queue this prompt." Errors swallowed.

### 8c. Terminal tabs — lifecycle (`store/terminal.ts`, `TerminalDock.tsx:261-283`, `reducer.ts:25-31, 348-362, 422-425`)
- Add: client mints tab id `term-<seq>` (per-workspace monotonic), pushes it on a per-workspace **pending FIFO**, sends `spawn_session {workspace, kind: "shell"}` (errors ignored), selects the tab, expands the dock. Terminals are spawned lazily — never on workspace open.
- Correlation: the daemon event `session_started` with `kind: "shell"` carries only workspace + session id, so the **oldest pending tab** for that workspace claims it (`attachSession`); then the first screen is pulled. A `session_started` with no pending tab is ignored. (Fragile if two clients/panes spawn shells for the same workspace concurrently; replayed shell sessions on reconnect are not re-adopted.)
- Close: tab removed immediately; `kill_session {session_id}` sent; the reply is checked by `sessionKillProblem` (`D/lib/sessionKill.ts`) → error toast for a daemon error, an unexpected reply, or survivors ("Session N stopped, but a process/processes from it is/are still running: pid …"). If the closed tab was active → back to **Setup**.
- All terminal panes stay mounted while any terminal tab is active (hidden with `display:none`) so buffers survive switching between terminals; **switching to Setup/Run or collapsing the dock unmounts all xterm instances** (the `<Match>` goes away) — on return each is rebuilt from the stored snapshot string, so client-side scrollback is lost.
- Terminal state is in-memory per app session, keyed by workspace; shells are not restored after an app restart. Shell exit is not reflected in the tab (no "exited" marker; `session_exited` is not routed to the terminal store).

### 8d. Emulator (`TerminalPanel.tsx`)
- Library: **`@xterm/xterm` ^6.0.0** with exactly one addon, **`@xterm/addon-fit` ^0.11.0** (`desktop/package.json:21-22`). No WebGL/canvas addon (default DOM renderer), no search, web-links, unicode11, serialize, or clipboard addons.
- Options (`:61-65`, `D/store/appearance.ts:343-353`): `fontFamily` = settings terminal font (default = the app mono stack), `fontSize` default **13**, `scrollback` default **5000**, `theme: {background: colors.background, foreground: colors.text}` only (no 16-colour ANSI palette, no cursor/selection colours → xterm defaults), `cursorBlink: true`, `convertEol: true`. **Options are read once at construction** — changing appearance settings or theme does not update open terminals.
- Container `.ws-terminal`: padding 8px 10px, background `--el-1`, overflow hidden (`D/styles/layout/09-history-terminal.css:54-65`).

How output arrives — **not a byte stream**
- Daemon event `session_screen_updated {session_id}` is only a notification; the client then calls `get_session_screen {session_id}` → `session_screen {screen}` and stores the string on the tab (`reducer.ts:25-31, 422-425`). One RPC per update event, un-coalesced.
- The daemon's `screen` is `vt100::Parser::screen().contents()` (`crates/core/src/pty.rs:199-204`) — the **plain-text contents of the visible screen**, i.e. no colours/attributes, no cursor position, no scrollback, no alternate-screen semantics.
- Rendering (`TerminalPanel.tsx:125-135`): if the new snapshot starts with the previous one, write only the appended suffix (keeps scroll position and xterm scrollback); otherwise `term.reset()` and write the whole snapshot (viewport jumps to top, scrollback discarded). Any screen that scrolls or redraws (e.g. output past the PTY height, `clear`, full-screen TUIs) takes the reset path.
- Net effect today: a monochrome, snapshot-driven terminal. A native port that streams real PTY bytes would be a behaviour *upgrade* and needs a daemon protocol change; a faithful port only needs a text grid.

Input (`D/lib/terminalInput.ts`, `TerminalPanel.tsx:37-41, 76`)
- xterm `onData` strings (already terminal-encoded: control chars, escape sequences for arrows/function keys, bracketed-paste wrappers if the app enabled it — though the snapshot path never tells xterm about modes) go to a per-terminal queue: one `send_input {session_id, input, kind: "raw_terminal"}` in flight at a time, everything typed meanwhile concatenated into the next payload (fixes out-of-order keystrokes, coalesces pastes). Failed sends are dropped silently; the queue never wedges. Input typed before the session id exists is **dropped** (the flush returns early when `sid == null`). `dispose()` drops unsent data.
- No local echo; what you type appears when the next snapshot arrives.

Resize (`:44-58, 78-96, 109-118`)
- `fit.fit()` scheduled on the next animation frame (coalesced) after open, on a `ResizeObserver` of the host element, and on window resize; skipped when the host is 0×0 (hidden tab); exceptions swallowed.
- xterm `onResize` → `resize_session {session_id, rows, cols}` (ignored if no session yet); plus one explicit `resize_session` with the current rows/cols as soon as the session id arrives (otherwise the PTY would stay at its default 80 columns).

Copy/paste, links, search, misc
- Nothing custom: selection/copy/paste are xterm.js + Electron defaults (no context menu, no copy-on-select, no explicit key bindings). No clickable links. No search. No clear/reset/restart command. No title/cwd display, no bell handling, no "process exited" overlay.
- "Big terminal": no dedicated mode; the dock is just a panel in the split layout and is as big as its leaf.

RPC/event summary for §8: `spawn_session`, `kill_session`, `send_input(raw_terminal)`, `resize_session`, `get_session_screen`, `get_workspace_script_prompt`, `get_workspace_run_scripts`, `get_run_log`, `start_workspace_setup`, `start_workspace_run`, `stop_workspace_run`, `queue_chat_input`; events `session_started`, `session_screen_updated`.

---

## 9. Surprising / easy to miss

Things the brief asked about that are **absent** from the current desktop UI (protocol may still carry them):
1. **Changes panel has no commit workflow**: no staging, commit box, "Suggest message", revert, or push. `get_commit_message_draft` and `commit_workspace_changes {message, stage_all?}` exist in `D/bridge/protocol/requests.ts:107,115` with no UI caller. The old recent-commits rows were replaced by the scope dropdown.
2. **No Review panel**, no PR-thread resolve/reopen UI (`resolve_review_thread` action is orphaned), no inline diff comments.
3. **Checks panel is read-only**: no run-checks, no logs, no merge-blocker/conflict list, no force-push. Force push exists only in the unregistered `PrPanel`.
4. **PR bar never merges/pushes/creates itself** — every button queues an agent prompt (`control_command`) into a chat, auto-creating a codex thread "Git control" if needed. Five differently-labelled buttons (View/Resolve/Fix Checks/Review/Update) all send the same `open_pr` action. Only the keyboard shortcuts call `merge_pull_request` / `push_branch` directly, and the `create-pr` shortcut calls `refresh_pull_request`.
5. **No archive-after-merge** in the PR bar. There are 12 state *kinds* but 14 derivation branches (no-pr and unpushed each occur twice).
6. **No image/binary preview**; binary, >2 MiB, and non-UTF-8 files show a one-line daemon error in Edit mode. Preview exists only for md/markdown/mdx.
7. **Terminal has no search, links, custom copy/paste, or big mode**, and is fed plain-text screen snapshots (monochrome) rather than PTY bytes.
8. **No script picker**; run scripts are listed but only "Run Default" exists. No `contributions` / `session runs` / `snapshot diff` sections and no standalone Tasks panel.
9. Dead/unused code worth not porting blindly: `PrPanel`, `deriveWorkspaceBriefing`, `preferArchcarWorkspaceFileList`, the `rootPath` branch of `WorkspaceFiles` + Electron `fs:list-workspace-files` (no caller passes `rootPath`).

Behavioural traps:
10. Files tree is capped at **400 files with no indication**, excludes gitignored files, never refreshes while mounted, and starts fully collapsed (re-collapses whenever the list changes).
11. Only **one file tab** per chat surface, labelled "File"; FileView always opens in **Diff** mode even from the Files tree (an unchanged file shows "No diff" until the user clicks Edit).
12. Editor: stays "dirty" after a successful save; **no external-change/conflict detection** (silent overwrite of agent edits); no confirm on close (draft stash keeps it in memory only); indent is always two spaces; whole file re-highlighted per keystroke; unknown extensions use hljs auto-detect in the editor but plain text in diffs.
13. Diff: unified only; word diff only for equal-length removed/added runs and ≤400 tokens per line; copy excludes gutters by construction; a blank line terminates a hunk; collapse state is not preserved across refreshes that change the diff text (the memo re-parses and `<For>` recreates blocks).
14. Changes tab badge follows the **currently selected scope** while the panel is mounted, and the daemon's All-changes count otherwise. `show-uncommitted` shortcut does not select the Uncommitted scope.
15. Checkpoint **Restore = `git reset --hard` + `git clean -fd` with no confirmation**; Delete also unconfirmed; compare output is raw text capped at 64 KiB; timestamps in Checkpoints/Timeline are raw epoch seconds.
16. Processes panel shows the run log **without** ANSI rendering while the run dock renders ANSI; both read the whole log file every time (dock: every 1.5 s while running) with no size cap or tailing.
17. Setup tab shows the *run* log, not the setup log; "Run Setup" stays available during a live run; `stop_workspace_run` (dock) vs `stop_workspace_script` (Processes) and `start_workspace_run` vs `run_workspace_script` are two parallel RPC pairs for the same thing.
18. Terminal tab↔session correlation is a FIFO guess; keystrokes before the session attaches are dropped; leaving the terminal tabs (to Setup/Run) or collapsing the dock destroys the xterm instances; appearance changes do not reach open terminals; max 6 terminals; shell exit is not shown.
19. Polling inventory: PR bar 10 s tick (focused window only; refetch when busy or ≥60 s stale) + 60 s `refresh_pull_request`; run dock 1.5 s while running; everything else is event-driven (`workspace_git_changed`, `inventory_changed`, `summary_updated`, `task_updated`, `session_screen_updated`, `session_started`) plus window-focus and reconnect re-reads. Todos, Checkpoints, Processes, Timeline, Context, and most of Checks are **fetch-once** with manual or no refresh.
20. Task status → `blocked` uses a blocking `window.prompt`; a native port needs its own modal.
21. Several RPCs (`get_workspace_changes`, `get_workspace_diff`) have the side effect of marking the workspace "viewed" on the daemon.

---

## 10. Cleanup while porting

Concrete patterns found in the files read for this area. `D/` = `desktop/src/`, `S/` = `desktop/src/styles/`. Not exhaustive; each item is a real instance.

### (a) Hard-coded colours, sizes, radii, durations, fonts outside tokens

- **Raw colours in panel CSS**: run-live badge `color: #72c293` (`S/layout/15-pr-and-runs.css:293`); PR/run status borders `#4a4430`, `#553333`, `#31553a`, text `#8fbf8f` (`S/layout/15-pr-and-runs.css:101,105,110,113`); readiness chips `#2f6b46`, `rgba(63,178,127,.12)`, `#7fdcae`, `#7a5b1f`, `rgba(195,155,80,.12)`, `#e0b866`, fallback `#c39b50` (`S/layout/20-readiness-file-viewer.css:7-14,47`); deletion text `#bf6060` (`S/theme/33-diff-checks.css:61`); hover washes `rgba(255,255,255,0.03|0.04|0.05)` (`S/theme/25-run-console.css:96,114,129`, `S/theme/33-diff-checks.css:35,47`, `S/layout/09-history-terminal.css:16`); `rgba(18,18,18,0.92)` (`S/theme/25-run-console.css:132`).
- **Editor selection colour** hard-coded `rgba(120,140,255,0.32)` — not the accent token, same in light and dark (`S/layout/20-readiness-file-viewer.css:137`).
- **Font stack restated literally** `"Commit Mono", "JetBrains Mono", "SF Mono", "Cascadia Mono", Menlo, monospace` at least 8 times instead of `--code-font`/`--ui-font-mono` (`S/theme/25-run-console.css:43,145,154,162`; `S/theme/33-diff-checks.css:7,17,52,70`). A third mono variable `--font-mono` with its own fallback is used once (`S/layout/11-diff.css:223`).
- **Font sizes as bare px, five different values for "small text"**: 10, 11, 12, 12.5, 13 px across the diff, file viewer, run console and PR strip (`S/layout/11-diff.css:22,27,52,88,105,120,138,225`; `S/layout/20-readiness-file-viewer.css:6,23,42,57`; `S/layout/15-pr-and-runs.css:31,48,61,73,82,173,247,266,294,310,323`; `S/theme/25-run-console.css:44,56,66,87,121`). The diff honours `--code-size` for code but not for its headers.
- **Spacing/geometry magic numbers in TSX**: tree indent `8 + depth * 14` px (`D/pages/WorkspaceFiles.tsx:74`); comment line input `max-width: 70px` inline (`D/pages/chat/FileViews.tsx:239`); inline `flex: "1 1 auto"` (`D/pages/WorkspaceTabs.tsx:192,334`); gutter paddings `+12px`, `+16px`, `+22px` baked into `calc()` (`S/layout/11-diff.css:192,201,205`; `S/layout/20-readiness-file-viewer.css:93,100`).
- **Terminal theme is two colours** taken from the app palette with no ANSI palette, cursor or selection colour (`D/store/appearance.ts:343-353`); defaults `13` and `5000` are literals in the appearance defaults (`D/store/appearance.ts:113-114`); terminal padding `8px 10px` (`S/layout/09-history-terminal.css:59`).
- **Timings as literals in components** rather than a shared config: `CHECKS_BUSY_POLL_MS = 10_000`, `CHECKS_IDLE_POLL_MS = 60_000`, PR sync `60_000` (`D/pages/WorkspacePrBar.tsx:32,34,113`); run-log poll `1500` (`D/pages/TerminalDock.tsx:178`); Electron git lister `timeout: 3000`, `maxBuffer: 1024*1024` (`desktop/electron/main.ts:117`).
- **Limits duplicated on both sides of the wire as literals**: file cap `400` in the client call, the Electron lister and the daemon (`D/pages/WorkspaceFiles.tsx:138`, `desktop/electron/main.ts:111,359`, `crates/core/src/archcar/server.rs:2125`); `MAX_TERMINALS = 6` (`D/pages/TerminalDock.tsx:20`); commit list `limit: 15` (`D/pages/WorkspaceChanges.tsx:86`); workflow runs `.slice(0, 8)` (`D/pages/WorkspaceTabs.tsx:588`); `MAX_TOKENS = 400` (`D/lib/wordDiff.ts:14`); indent unit `"  "` (`D/lib/indent.ts:7`); short sha `7` (`D/lib/commitLog.ts:12`).
- **Inline-style ANSI colours**: `anser` with `use_classes: false` emits its own hard-coded RGB per ANSI colour, bypassing the theme entirely (`D/lib/ansi.ts:10`).

Proposed: one token set (colour roles incl. success/warn/danger/diff add/del, a 3-step small-text scale, one mono font role, spacing scale), one `PanelLimits`/`PollIntervals` constants module shared with the daemon protocol, and a themed 16-colour ANSI palette used by both the terminal and log rendering.

### (b) Ad-hoc blobs, stringly-typed data, scattered config

localStorage keys in this area:
- `archductor.terminalDock.expanded` — string `"1"`/`"0"`, absent = expanded (`D/pages/TerminalDock.tsx:21,244-250`). Odd: tri-state encoded as null/"1"/"0"; **global**, not per workspace or per pane, while the active dock tab and terminal list are per-component and unpersisted; read synchronously at mount, outside the prefs store that holds every other setting. Fix: a typed `terminal_dock: { expanded: bool }` field in the persisted layout/prefs struct, scoped like the layout itself.
- (No other localStorage keys in these files. The editor draft stash, collapse state of the file tree, Changes scope, diff fold state and terminal tabs are all in-memory only — decide deliberately which should persist.)

Stringly-typed protocol fields parsed by hand:
- **PR readiness is a prose document** parsed with regexes: `State:`, `Review decision:`, `Merge state:` fields, `Checks:` / `Attention needed:` sections, rows `name: status - detail`, where `detail` is then assumed to be a URL and opened (`D/lib/prReadiness.ts:18-66`; `D/pages/WorkspaceTabs.tsx:429-441`). Fix: a typed `PullRequestReadiness { state, review_decision, merge_state, checks: [{name, status, url}], attention: [..] }`.
- **Recent commits are `git log --oneline --decorate` text** split on the first space with a decoration regex that cannot tell `(refs)` from a subject starting with a parenthesis (`D/lib/commitLog.ts:14-45`). Fix: `[{sha, short_sha, refs[], subject}]`.
- **Processes are a preformatted text blob** (`get_workspace_processes` → `text`, `D/pages/WorkspaceTabs.tsx:219-229,347`). Fix: typed process rows.
- **Diffs are raw unified-diff text**, with the daemon's truncation notice smuggled in as a trailing prose line and detected only by being "prose after the last file" (`D/lib/diff.ts:8-12,248-256`; `crates/core/src/archcar/server.rs:6791-6803`); checkpoint compare has a real `truncated` flag but the client flattens it back into text `"\n[diff truncated]"` (`D/pages/WorkspaceTabs.tsx:151-153`). Fix: `{ diff, truncated: bool, limit_bytes }` everywhere.
- **Current-chat context is carved out of markdown** by heading regex `/## Current chat\n\n([\s\S]*?)(?=\n## |$)/` (`D/pages/WorkspaceIntel.tsx:365-369`). Fix: a dedicated field.
- **Summary authorship inferred from magic strings** in `source_refs`: `"human:desktop"`, `"archductor:agent"` (`D/pages/WorkspaceIntel.tsx:220,266-270`). Fix: an `author` enum.
- **Status vocabularies compared as loose strings in several incompatible lists**: check verdicts `success|passed|passing|pass`, `failing|failed|failure|error`, `pending|running|queued` (`D/lib/workspacePrAction.ts:177-186,268`); a different regex set in `checkTone` (`D/lib/prReadiness.ts:36-42`); a third in `checkFailed`/`checkRunning` (`D/lib/workspaceBriefing.ts:40-48`); workflow conclusions in a fourth (`D/pages/WorkspaceTabs.tsx:536-545`); `LOCAL_NON_VERDICTS = {"exited","stopped"}` (`D/lib/workspacePrAction.ts:119`); PR state `"merged"|"closed"|"open"` lower-cased ad hoc (`:164,114`). Fix: one `CheckVerdict` enum and one `PrState` enum decoded at the protocol boundary.
- **Todo status** is a free string collapsed client-side (`"done"` else todo) (`D/lib/summaryWorkItems.ts:47-50`); todo `source === "context"` magic string (`:79`).
- **Timestamps typed `string` but are epoch seconds**, printed raw in Checkpoints and Timeline (`D/pages/WorkspaceTabs.tsx:193,379`) and formatted in Summary (`D/pages/WorkspaceIntel.tsx:271`).
- **Scope encoded three ways**: wire union `"all" | "uncommitted" | {commit:{sha}}`, select value `"all" | "uncommitted" | "commit:<sha>"`, label `"all changes" | "uncommitted" | "commit <sha>"` (`D/pages/WorkspaceChanges.tsx:19-34`; `D/pages/chat/FileViews.tsx:286-290`). Fix: one enum with `Display`.
- **Tab identity** as `"setup" | "run" | {term: string}` plus terminal ids `term-<n>` and a FIFO to guess which tab a `session_started` belongs to (`D/pages/TerminalDock.tsx:24`; `D/store/terminal.ts:66-106`). Fix: have `spawn_session` return the session id (or accept a client correlation id).
- **Stash key by string concatenation** `realm:workspace:path` with prefix-rewrite migration; a workspace name containing `:` would collide (`D/lib/editorDraftStash.ts:13-15,41-49`). Fix: a tuple/struct key.
- **Cross-component signalling by global DOM events and a module-level handler map**: `archductor:toggle-terminal-dock`, `archductor:start-review` (`D/App.tsx:336,379`; `D/pages/TerminalDock.tsx:297`; `D/pages/WorkspaceTabs.tsx:676`), `openFileBridge` maps (`D/pages/openFileBridge.ts:16-17`), module-level `lastChecksByWorkspace` cache (`D/pages/WorkspacePrBar.tsx:29`). Fix: typed commands/actions on the app model.
- **Language and preview tables** live in three separate hand-kept maps (hljs ext map `D/lib/highlight.ts:10-55`, preview ext map `D/lib/filePreview.ts:7-11`, icon theme JSON `D/lib/materialFileIcons.ts:1`); `toml → ini` and `vue/svg → xml` are approximations.

### (c) Inconsistent UI copy (exact strings)

Target is sentence case; these are Title Case or otherwise off:
- Title Case buttons/headings: **"Add Todo"** (`D/pages/WorkspaceTabs.tsx:80`), **"Setup Prompt"**, **"Run Prompt"** (`D/pages/TerminalDock.tsx:81`), **"Build Setup Script"**, **"Build Run Script"** (`:82`), **"Queue Bootstrap Draft"**, **"Queue Launch Draft"** (`:83`), **"Run Setup"**, **"Run Default"** (`:84`), **"Stop Run"** (`:221`), **"Create PR"**, **"Fix Checks"** (`D/lib/workspacePrAction.ts:193,264`), **"Merge PR"** (`D/pages/WorkspaceIntel.tsx:740`). The same file family uses sentence case elsewhere: "Add pinned", "Refresh log", "Recover stale processes", "Start spotlight", "Draft for me", "Open in browser", "Force push", "Push branch".
- Same tab, two cases: tooltip "Setup prompt" vs heading "Setup Prompt"; "Run prompt" vs "Run Prompt" (`D/pages/TerminalDock.tsx:332,344` vs `:81`).
- One concept, many names:
  - pull request: "Pull request" (panel title), "PR" ("Create PR", "Merge PR", "No PR", "PR review"), "#N merged", chip tooltip "Open pull request", shortcut label "Open PR in GitHub" (`D/lib/shortcuts.ts:90`).
  - the summary tab: panel "Summary", shortcut label **"Show notes"** with aliases notes/summary (`D/lib/shortcuts.ts:134`).
  - the processes tab: panel title "Processes", in-panel heading **"Runtime"**, sub-heading "Processes" (`D/lib/panelRegistry.ts:73`; `D/pages/WorkspaceTabs.tsx:318,345`).
  - files: panel "Files", code comments and App say "Browse".
  - tasks vs todos: Summary section "Tasks" lists todos too; empty text "No open work tracked in this branch."; separate "Todos" panel.
  - start/stop a run: "Run" / "Stop" (Processes) vs "Run Default" / "Stop Run" (dock); toasts "Run stopped for pid N." vs feedback "Run stopped (pid N)" (`D/pages/TerminalDock.tsx:116`; `D/pages/WorkspaceTabs.tsx:289`).
  - workspace vs branch: "Generate from workspace", "No open work tracked in this branch", "Branch-local continuity for this workspace".
  - checks: section "Checks", "GitHub Actions", "No checks yet", "No checks reported", "Checks inconclusive".
- Developer jargon shown to users: pids in toasts ("Run Setup started as pid 123."); "Recovered N lifecycle job(s) and reconciled M stale process record(s)."; "Recovering stale process state..."; raw daemon errors as the whole editor body ("binary file cannot be edited: x", "file too large to edit (N bytes)", "file is not valid UTF-8: x", "path escapes workspace: x"); "Unexpected response" (`D/pages/chat/FileViews.tsx:47`); "[diff truncated]"; "[Diff truncated after 200000 bytes. Open the file for full context.]"; todo/comment status in brackets `[open]` (`:232`); todo rows "#3 open"; checkpoint rows "#4 1766400000 - message"; timeline "1766400000 · kind"; local check status literally "local"; language ids as footer text ("typescript", "ini", "xml", "plain text"); file-icon ids as tooltips ("react_ts") (`D/pages/WorkspaceFiles.tsx:61`); context kinds shown as enum names ("context pack", "memory"); "Spotlight testing: active|off" with no explanation; action button label **"Clean"** for a disabled no-op (`D/pages/WorkspacePrBar.tsx:232`); busy label "…" alone.
- Punctuation drift: ellipsis character "Loading…", "Saving…" vs three dots "Add todo...", "Recovering stale process state..." (`D/pages/WorkspaceTabs.tsx:74,297`); trailing period on some empty states ("No checkpoints yet.", "No run log yet.", "No pinned notes or files yet.") and not others ("No todos", "No events yet", "No changes", "No files", "No diff", "No checks yet", "No processes").
- Feedback grammar drift: "Push branch ok" (`D/pages/WorkspaceIntel.tsx:647`), "Run failed", "Save failed" vs "Save failed: <msg>", "Created checkpoint #1" vs "Checkpoint message required.".
- Button labels that mislead: "View", "Resolve", "Update", "Review", "Fix Checks" all queue an agent prompt rather than doing what the verb says (§6); emoji as UI ("📌 ", `D/pages/WorkspaceIntel.tsx:524`); glyph characters `✓ × • ○ ⌘` used as icons (`D/pages/WorkspaceTabs.tsx:415,450`).

### (d) Duplication, god-files, dead code

- **Copy-pasted "pick or create a chat thread, fetch git-action prompt, ensure session, queue input, toast"**: `activeChatThread` + `queueAgentAction` (`D/pages/WorkspacePrBar.tsx:133-180`) and `activeWorkspaceChatThread` + `queueReviewPrompt` (`D/pages/WorkspaceTabs.tsx:459-477,634-670`) differ only in thread title ("Git control" vs "PR review") and input kind.
- **The same `createResource(async ws => { try { send(...) } catch { return [] } })` wrapper** repeated ~20 times with no shared helper and silent error swallowing (e.g. `D/pages/WorkspaceTabs.tsx:30-40,90-100,219-251,358-368,497-534`; `D/pages/WorkspaceIntel.tsx:103-147,421-431`).
- **`get_checks_summary` is fetched independently by three components** with three refresh policies (`D/pages/WorkspacePrBar.tsx:38-50`, `D/pages/WorkspaceTabs.tsx:480-496`, `D/pages/WorkspaceIntel.tsx:574-593`); `list_todos` by two (`D/pages/WorkspaceTabs.tsx:30`, `D/pages/WorkspaceIntel.tsx:126`); `get_run_log` by two with different rendering (`D/pages/TerminalDock.tsx:154`, `D/pages/WorkspaceTabs.tsx:230`); `read_workspace_file` loader duplicated verbatim in `FileEditor` and `FilePreview` (`D/pages/chat/FileViews.tsx:40-52,261-273`); `list_workspace_files` in the Files panel and again in `lib/workspaceFiles.ts`.
- **Parallel RPC pairs for one feature**: `start_workspace_run`/`stop_workspace_run` (dock) vs `run_workspace_script`/`stop_workspace_script` (Processes).
- **Duplicated file listers** in Electron main and the daemon with the same skip list and cap (`desktop/electron/main.ts:80-131` vs `crates/core/src/workspace.rs:4274-4347`).
- **Context-menu key handler duplicated** on file rows, dir rows and tabs (`D/pages/WorkspaceFiles.tsx:85-89,101-105`; `D/components/PanelLeaf.tsx:188-190`); file-row markup duplicated between the tree and the Changes list (`D/pages/WorkspaceFiles.tsx:80-93`; `D/pages/WorkspaceChanges.tsx:54-67`).
- **`escapeHtml` re-implemented inline** in `D/lib/ansi.ts:12-15` next to `D/lib/highlight.ts:57-62`; `errorText` helper exists in `WorkspaceIntel.tsx:36-38` while siblings use `(err as Error).message`.
- **Grab-bag files**: `D/pages/WorkspaceTabs.tsx` (690 lines: Todos, Checkpoints, Processes, Timeline, Checks, the shared `CheckGlyph`, and the Review button) and `D/pages/WorkspaceIntel.tsx` (764 lines: Summary, Context, PrPanel). `DiffView` lives in `WorkspaceChanges.tsx` but is only used by `chat/FileViews.tsx`, which sits under `chat/` though it is a file viewer.
- **Dead code**: `PrPanel` (`D/pages/WorkspaceIntel.tsx:572-764`, unregistered); the commented-out Archivum block (`:535-565`); `D/lib/workspaceBriefing.ts` (no non-test caller); `D/lib/workspaceFileSource.ts` (no non-test caller); `WorkspaceFiles`' `rootPath`/`openFile` props and the Electron `fs:list-workspace-files` IPC behind them (`D/pages/WorkspaceFiles.tsx:131-140`); `terminalStore.activeId/setActive/slice` (`D/store/terminal.ts:42-59`, the dock keeps its own tab signal); `ChangesRows`' `"uncommitted"` default (`D/pages/WorkspaceChanges.tsx:113`); `actions.resolveReviewThread`; parsed-but-unrendered readiness fields `state`, `mergeState`, `attention` (`D/lib/prReadiness.ts:60-65`); `DiffFileSummary.staged/unstaged/untracked` never displayed; stale header comment "Read-only workspace command-center tabs" on a file full of mutations (`D/pages/WorkspaceTabs.tsx:22-25`); stale indentation/blank `<div>` alignment (`:567,610`). CSS under `S/theme/25-run-console.css:152-164` styles `.ws-terminal-prompt`/`.ws-terminal-entry`, which no component renders.
- **TODO/FIXME markers**: none in these files — the debt is carried in long explanatory comments instead (e.g. `D/pages/TerminalDock.tsx:311-315`, `D/lib/layout.ts:529-535`).
- **CSS layering**: the same selectors are restyled across `layout/`, `theme/`, `polish/`, `final/` passes (import order is load-bearing), so no single file states a panel's real appearance.

### (e) Accessibility gaps

- **File tree has no tree semantics**: plain buttons, no `role="tree"/"treeitem"`, no `aria-expanded` on directories, no `aria-level`, no arrow-key navigation, expansion conveyed only by icon art; icons are `alt=""` but carry a jargon `title` (`D/pages/WorkspaceFiles.tsx:59-63,80-112`).
- **Changes list**: counts are bare "+3 -1" with no accessible label; "binary" is unlabelled; open-commit button is icon-only with `title` only (`D/pages/WorkspaceChanges.tsx:36-46,182-188`).
- **Dock tabs are not tabs**: Setup/Run are buttons without `role="tab"`, `aria-selected` or a `tablist`; terminal tabs are clickable `<div>`s with **no role, no tabindex, no key handler** — unreachable by keyboard — and contain a nested close `<button>` (`D/pages/TerminalDock.tsx:328-377`). Contrast `FileTab`, which does add `role="button"`, `tabIndex` and Enter/Space (`D/pages/chat/ChatTabs.tsx:69-83`) — but then nests a button inside a role=button.
- **Icon-only buttons rely on `title`** with no `aria-label`: summary Refresh/Edit, check/PR/run external-link buttons, "Open the full commit diff", commit Close, dock collapse chevron, new terminal (`D/pages/WorkspaceIntel.tsx:278-288`; `D/pages/WorkspaceTabs.tsx:431-439,555-563,596-602`; `D/pages/chat/FileViews.tsx:372`; `D/pages/TerminalDock.tsx:378-395`). Only the dock's Setup/Run/terminal icons have `sr-only` text.
- **Status conveyed by glyph and colour alone**: `CheckGlyph` (`✓ × • ○`) has no text alternative (`D/pages/WorkspaceTabs.tsx:412-418`); PR state glyph is a `<span>` with `title` only and animation as meaning (`D/pages/WorkspacePrBar.tsx:199-208`); diff add/remove sign is CSS generated content, invisible to assistive tech and to copy (`D/components/Diff.tsx:43-51`).
- **Form controls without labels**: todo, checkpoint, context, comment line/body inputs and the summary/PR textareas use placeholders only; context kind `<select>` and task status `<select>` have at most a `title` (`D/pages/WorkspaceTabs.tsx:72-78,168-174`; `D/pages/WorkspaceIntel.tsx:83-92,312-317,484-499`; `D/pages/chat/FileViews.tsx:237-250`). The Diff/Edit/Preview switch is three buttons with no `aria-pressed`/tab roles (`:306-330`).
- **No live regions**: feedback lines ("Saving…", "Refreshing…", "Created checkpoint #1", errors), the "Running" badge and loading/empty states are plain divs — changes are not announced (`D/pages/WorkspaceTabs.tsx:179-181,344`; `D/pages/WorkspaceIntel.tsx:291-293`; `D/pages/chat/FileViews.tsx:176-178`).
- **Editor**: the highlight layer and gutter are `aria-hidden` (fine) but the textarea has no label; Tab is trapped for indentation with no documented escape; text is `color: transparent`, so it disappears entirely in forced-colours/high-contrast modes (`D/pages/chat/FileViews.tsx:136-173`; `S/layout/20-readiness-file-viewer.css:126-135`).
- **Blocking `window.prompt`** for the blocked reason (`D/pages/WorkspaceIntel.tsx:241`); **destructive actions with no confirmation or undo** (checkpoint Restore/Delete, context Remove, terminal close) (`D/pages/WorkspaceTabs.tsx:198-203`; `D/pages/WorkspaceIntel.tsx:528`).
- **Terminal**: xterm's `screenReaderMode` is not enabled, the host div has no label, and focus cannot be moved out of it by a documented key (`D/pages/TerminalPanel.tsx:61-65,137`).
- **Focus handling**: opening a file from the tree reveals the chat panel but does not move focus into the viewer; `toggle-terminal` focuses the dock root (a `tabIndex=-1` div) rather than a control (`D/pages/TerminalDock.tsx:290-296`); disabled PR action button gives no reason (`D/pages/WorkspacePrBar.tsx:226-233`).
- **Motion**: PR glyph spin/attention pulses and the run-live dot depend on a separate reduced-motion sheet (`S/motion/99-reduced.css`) — carry the reduced-motion rule over with the animation, not as an afterthought.
