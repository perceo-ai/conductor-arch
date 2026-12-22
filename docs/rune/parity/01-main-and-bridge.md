> Appendix to [`../PARITY.md`](../PARITY.md). Detailed reading notes from the Electron source at commit `cc21181`, produced by reading every listed file. Nothing here was verified by running the app. Line numbers drift; re-check against the file before relying on one.

# 01 — Electron main process and renderer<->daemon bridge: parity inventory

Scope read in full (non-test): `desktop/electron/*.ts`, `desktop/src/bridge/client.ts`, `desktop/src/bridge/protocol.ts`, `desktop/src/bridge/protocol/*.ts`, `desktop/electron-builder.yml`, `desktop/package.json`, `desktop/index.html`, `desktop/src/lib/{log,externalLinks,shellAction,openWith,workspaceOpenApps,update}.ts`, `desktop/src/store/{update,clients,daemonEpoch,setup}.ts`. A few renderer call sites outside that list were grepped (not read in full) to pin down where a bridge feature is consumed; those are marked "(call site)".

All paths are relative to `desktop/` unless they start with `crates/`.

Nothing was run. Everything below is from reading source.

---

## 1. Native integrations in the main process

### 1.1 Window creation and options

- One main `BrowserWindow`, created in `createWindow()` — `electron/main.ts:224-291`.
  - Initial size 1280x800 — `electron/main.ts:231-232`.
  - Minimum size 900x600 — `electron/main.ts:233-234`.
  - Background colour `#191919` (painted before content loads) — `electron/main.ts:235`.
  - Window icon resolved at runtime and passed only if found — `electron/main.ts:225-229,236`; resolver `electron/icon.ts:17-26` (`icon.ico` on win32, `icon.png` elsewhere; looks in `process.resourcesPath` then `../build`).
  - `frame: process.platform === "darwin"` — framed on macOS, **frameless on Linux and Windows** — `electron/main.ts:237-239`.
  - `titleBarStyle: "hiddenInset"` on macOS (native traffic lights inset into content, no title bar), `"default"` elsewhere — `electron/main.ts:240`. No explicit `trafficLightPosition`.
  - `show: false`, shown on `ready-to-show` (no white flash) — `electron/main.ts:241,262`.
  - `webPreferences`: `contextIsolation: true`, `nodeIntegration: false`, `sandbox: false` (needed for the ESM `.mjs` preload), preload `preload.mjs` — `electron/main.ts:242-250`.
  - **`backgroundThrottling: false`** — the hidden/occluded window must keep its timers running at full rate, because the chat refresh coalescer is a timer and agents are watched in the background — `electron/main.ts:251-258`. A native rewrite must not suspend refresh work when the window is hidden/occluded.
- Custom window chrome on Linux/Windows: renderer draws its own controls, shown only when the UA does not contain "Mac" — `src/App.tsx:435-437` (call site); they call `window:minimize` / `window:toggle-maximize` / `window:close` — `electron/main.ts:1004-1009`, `electron/preload.ts:238-242`.
- Window dragging is done with CSS `-webkit-app-region: drag` / `no-drag` on the topbar and chrome — `src/styles/layout/14-topbar.css:12,72,75,89`, `src/styles/layout/02-chrome.css:14,38`, `src/styles/layout/15-pr-and-runs.css:26`, `src/styles/final/04-modular-workbench.css:452` (call sites). A native toolkit needs explicit drag regions with the same carve-outs.
- Focus/blur are forwarded to the renderer as `window:focus` true/false — `electron/main.ts:282-283`. Consumers: `nav.setWindowFocused`, plus on focus gain: inventory refresh, archductors refresh, git revision bump, open-chat resync — `src/store/index.ts:112-125` (call site). Focus state also gates whether an OS notification is redundant — `src/store/reducer.ts:295-302` (call site).
- Renderer sends are guarded against a destroyed/crashed frame — `sendToRenderer`, `electron/main.ts:216-221`. (Note `announceUpdate` bypasses this guard and uses `win?.webContents.send` directly — `electron/main.ts:925`.)
- Content loading: dev loads `VITE_DEV_SERVER_URL` and opens detached DevTools; packaged loads `../dist/index.html` via `loadFile` — `electron/main.ts:285-290`.
- Document: `<body class="app-root lc-theme-dark">`, title "Archductor", single `#root` — `index.html:10-13`. CSP: `default-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data: https://github.com https://avatars.githubusercontent.com; font-src 'self' data:` — `index.html:6-9`. The only remote network the renderer is allowed is GitHub avatar images.
- Second window: the isolated **pairing QR window** (see 1.19) — `electron/main.ts:439-455`.
- macOS lifecycle: app stays alive with no windows; `activate` recreates the window — `electron/main.ts:1022,1030-1032`. Other platforms quit on `window-all-closed` — `electron/main.ts:1018-1023`.

### 1.2 Things that do NOT exist (so parity = "none", do not invent)

Confirmed absent by reading every main-process file and grepping `desktop/src` + `desktop/electron`:

- **Window state persistence**: none. Size/position/maximized are never saved or restored; every launch is 1280x800 — `electron/main.ts:230-234`.
- **Single-instance lock**: none. No `requestSingleInstanceLock`; a second launch opens a second app process (they share the one daemon).
- **Deep links / protocol handlers**: none. No `setAsDefaultProtocolClient`, no `open-url`, no `second-instance`. The only custom URL scheme used is outbound: `x-apple.systempreferences:` (1.13).
- **Application menu**: none set. No `Menu.setApplicationMenu`/`Menu.buildFromTemplate` anywhere, so Electron's default menu applies (on macOS that default menu is what provides Cmd+Q, Cmd+C/V/X/A, Cmd+W, Cmd+M, reload, DevTools, zoom). The pairing window removes its menu — `electron/main.ts:456`. **A native rewrite must supply the Edit-menu clipboard/undo shortcuts and Quit explicitly** — today they exist only via the Electron default.
- **Tray / dock**: none. No `Tray`, no `app.dock` badge/menu/bounce.
- **Native context menus**: none. All context menus are DOM (`src/components/ContextMenu.tsx`), opened by right-click and by the `ContextMenu` key / Shift+F10 (call sites e.g. `src/components/Sidebar.tsx:364-367`).
- **Global shortcuts**: none (`globalShortcut` unused). Keyboard handling is renderer `keydown` listeners.
- **Power / idle**: none. No `powerMonitor`, no `powerSaveBlocker`. The only related behaviour is `backgroundThrottling: false` (1.1).
- **Clipboard in main**: none. Clipboard is renderer web API only: `navigator.clipboard.writeText` for the "copy-link" action (PR URL or workspace path) — `src/App.tsx:421-425` (call site); paste reads `clipboardData` text and files — `src/components/RichInput.tsx:225`, `src/lib/pasteAttachments.ts:19-45` (call sites).
- **Drag-drop of OS file paths**: none in main (`webUtils.getPathForFile` unused). Pasted files are read as bytes in the renderer, base64-encoded, capped at 25 MiB each, and sent to the daemon via `save_chat_attachment` — `src/lib/pasteAttachments.ts:7,46-58` (call site), `src/bridge/protocol/requests.ts:58-64`. The only drag-drop is in-app workspace dragging with a custom MIME — `src/lib/workspaceDrag.ts:20-22`, `src/pages/WorkspacePanes.tsx:36-40` (call sites).
- **Save/open-file dialogs, message boxes**: none. The only native dialog is the folder picker (1.4).
- **Spellcheck, zoom, print, downloads, permission handlers, session/cookie config, crashReporter**: none configured.

### 1.3 Chromium/Electron platform workarounds

- Linux only: `app.commandLine.appendSwitch("no-zygote")` before ready, to avoid a black window on some kernel/sandbox combos — `electron/main.ts:195-202`. Not needed natively, listed so nobody ports it.

### 1.4 Native dialogs

- Folder picker: `dialog.showOpenDialog` parented to the main window, `properties: ["openDirectory", "createDirectory"]`, title default "Select folder", optional `defaultPath`; returns first path or `null` when cancelled — `electron/main.ts:697-709`; preload `electron/preload.ts:96-98`. Used by the Add project dialog path/destination fields.

### 1.5 Notifications

- `app:notify` → `new Notification({ title, body }).show()`; refuses when `Notification.isSupported()` is false or the title is blank — `electron/main.ts:828-838`.
- The renderer passes `{ id, title, body }` (`electron/preload.ts:162-163`, `src/bridge/client.ts:278`) but **main ignores `id`** — no dedupe/replace, no click handler, no action buttons, no sound option. Clicking a notification does nothing app-specific (no navigate-to-chat).
- When a notification fires is decided in the renderer: suppressed if the window is focused and the event's chat is on screen — `src/store/reducer.ts:295-302,320-323` (call site).

### 1.6 Do-not-disturb

- `app:do-not-disturb` → `doNotDisturbActive()` — `electron/main.ts:840`, `electron/doNotDisturb.ts:23-35`.
  - Linux: `gsettings get org.gnome.desktop.notifications show-banners`, 1s timeout; DND is on exactly when stdout trims to `false` — `electron/doNotDisturb.ts:19-21,26-31`.
  - macOS and Windows: always `false` (no public API) — `electron/doNotDisturb.ts:10-12,24`.
  - Every failure answers `false` — `electron/doNotDisturb.ts:32-34`.
- Consumer: gates the **turn-finished sound**, asked at play time, not cached — `src/store/turnSound.ts:112-118` (call site). It does not gate `app:notify`.
- Renderer wrapper treats a missing method or a throw as `false` — `src/bridge/client.ts:282-288`.

### 1.7 Shell open / open-in-editor / reveal

- `shell:open-external` — `electron/main.ts:842-864`:
  - `http(s):`/`mailto:` → `shell.openExternal` (works even when a remote daemon is selected).
  - Otherwise treated as a local path: blocked with an explanatory error if a remote daemon is configured (`remoteHandlerBlock`, `electron/archcar.ts:529-538`); else must `fs.existsSync` and goes to `shell.openPath` (OS default handler: folder → file manager, file → registered app); a non-empty string from `openPath` is returned as the error.
  - Anything else → `{ ok: false, error: "invalid target" }`.
- `shell:open-workspace-app` — `electron/main.ts:866-893`: app ids `cursor` → `cursor`, `vscode` → `code`; spawns `<command> <rootPath>` with `cwd: rootPath`, `detached: true`, `stdio: "ignore"`, login-shell PATH; resolves on `spawn`, reports `error` (e.g. ENOENT); blocked when a remote daemon is configured; path must exist.
- Renderer menu built from these: first entry "Open in Finder" / "Open in File Explorer" / "Open in File manager" (label picked from `navigator.userAgent`) for folders, "Open in default app" for files, then "Open in Cursor", "Open in VS Code" — `src/lib/openWith.ts:30-52`, `src/lib/workspaceOpenApps.ts:20-30`.
- Both IPCs **resolve `{ ok: false }` instead of rejecting**; `runShellAction` exists to toast both shapes — `src/lib/shellAction.ts:3-28`.
- Reveal in file manager: only for the daemon binary — `shell.showItemInFolder(archcarBinary())` — `electron/fileAccess.ts:37-44`. There is no general "reveal file" IPC.
- "Open workspace root": the worktree path, falling back to the repo root only while the workspace has no path — `src/lib/openWith.ts:23-28`.

### 1.8 External navigation policy

Three layers; all three must be reproduced as "no link may ever replace the app UI":

1. Renderer click delegate (document-level) — `src/lib/externalLinks.ts:102-123`: plain primary click only (no modifiers, button 0, not defaultPrevented); `#fragment` links pass through; `http:`/`https:`/`mailto:` → `open(url)`; `file:` or scheme-less hrefs → `openLocal(href)` (in-app file tab); any other scheme (`javascript:`, `data:` …) is swallowed. Scheme allowlist `src/lib/externalLinks.ts:14-26`.
2. `workspaceFilePath()` maps an agent link to a workspace-relative path: accepts relative, absolute-under-root, and `file://`; strips `?`/`#` and `:line[:col]` suffixes; handles Windows drive letters case-insensitively; rejects `..` escapes — `src/lib/externalLinks.ts:49-93`.
3. Main-process backstops — `electron/main.ts:264-280`:
   - `setWindowOpenHandler`: always `deny`; opens in the OS browser only if `http(s)`/`mailto` — `electron/main.ts:268-271`, `electron/externalNavigation.ts:6-11`.
   - `will-navigate`: allowed only for the app shell itself (same document ignoring hash, or the Vite dev origin) — `electron/externalNavigation.ts:44-48`; everything else is `preventDefault`ed and, if `http(s)`/`mailto` and not the dev origin, sent to the OS browser — `electron/externalNavigation.ts:26-31`.
- The update "open" button re-validates its URL against the same rule and falls back to the fixed releases page — `electron/main.ts:992-997`.

### 1.9 File access guards and "local vs remote" gating

- `remoteHandlerBlock(config, action)` — when a remote daemon is configured, every handler that touches the local filesystem or shells out returns `"<action> needs the files on this machine, but Archductor is connected to the daemon at <address>. Disconnect under Settings → Clients to work with local paths."` — `electron/archcar.ts:522-538`. Applied to: `gh:list-work` (`electron/main.ts:793-794`), `shell:open-external` for paths (`:854-855`), `shell:open-workspace-app` (`:875-876`).
- Softer variants with the same intent:
  - `fs:list-workspace-files` returns `{ ok:false, error:"remote daemon configured; use archcar workspace file listing" }` — `electron/main.ts:355-357` (renderer falls back to the daemon RPC `list_workspace_files`; call site `src/pages/WorkspaceFiles.tsx:138`).
  - `gh:repo-avatar` returns `{ ok:true, avatarUrl:"" }` — `electron/main.ts:745-747`.
  - `fs:path-exists` returns `{ exists:true, remote:true }` so remote repos are never reported deleted — `electron/main.ts:808-819`.
- `fs:list-workspace-files` (local fast path, avoids the daemon queue) — `electron/main.ts:81-131,353-364`: `git -C <root> ls-files -z --cached --others --exclude-standard` (3s timeout, 1 MiB buffer), drops any path with a `.git`/`target`/`node_modules` segment, caps (default 400) then sorts; on git failure falls back to a recursive walk that skips those dirs and **does not follow symlinks**, with the same cap. Note the order: cap is applied before sort on the git path (`:124-125`), sort before cap on the fallback (`:129`).
- `fs:path-exists` — `fs.existsSync`, any throw → `{ exists:false }` — `electron/main.ts:812-819`.

### 1.10 macOS file-access (TCC / Full Disk Access) card

- `file-access:open-settings` → `shell.openExternal("x-apple.systempreferences:com.apple.preference.security?Privacy_AllFiles")` — `electron/main.ts:824`, `electron/fileAccess.ts:17-34`.
- `file-access:reveal-daemon` → `shell.showItemInFolder(archcarBinary())` so the user can drag the binary into the pane — `electron/main.ts:825`, `electron/fileAccess.ts:37-44`.
- `file-access:restart-daemon` — `electron/main.ts:826`, `electron/fileAccess.ts:56-79`: macOS only (`"macOS only"` elsewhere); `launchctl kickstart -k gui/<uid>/ai.perceo.archductor.archcar`; if that fails (no launchd unit), `SIGTERM` the daemon this app spawned (next request respawns it) — `electron/archcar.ts:727-736`; if neither, error `"… — quit and reopen Archductor to restart the daemon."`.
- The denial itself is detected by the daemon and reported in `SetupReport.file_access` (`granted`/`denied`/`absent` per root) — `src/bridge/protocol/setup.ts:4-12,22-28`.
- Whether an app-spawned daemon inherits the app's TCC grants is explicitly UNVERIFIED in the source — `electron/archcar.ts:762-768`.

### 1.11 Auto-updater

- Library: `electron-updater` (`autoUpdater`), imported via default export because it is CommonJS — `electron/main.ts:29-39`; kept external to the bundle — `vite.config.ts` (rollup `external`).
- Mode decision, computed once at startup — `electron/main.ts:910-914`, `electron/updater.ts:30-37`:
  - not packaged → `disabled`
  - win32 → `install`
  - linux → `install` only if `$APPIMAGE` is set, else `open` (deb/rpm belong to the package manager)
  - darwin → `install`
  - anything else → `open`
- Schedule: first check 10s after start, then every 6h — `electron/main.ts:907-908`; scheduler with cancel fn — `electron/updater.ts:127-145`; cancelled on `before-quit` — `electron/main.ts:1025-1028`. Started after the window is created — `electron/main.ts:1011-1014`.
- `install` mode — `electron/main.ts:956-986`: `autoDownload = true`, `autoInstallOnAppQuit = true`, `logger = null`; feed comes from the `publish` block baked into the package (`app-update.yml`): GitHub provider, owner `perceo-ai`, repo `conductor-arch` — `electron-builder.yml:26-29`. On `update-downloaded` it announces `{ version: "v<x>", mode: "install" }` (version normalised to a single leading `v`) — `electron/main.ts:961-963`. Errors are logged, never shown as a dialog — `electron/main.ts:968-969`.
- **Signature fallback**: on macOS, if the updater error message matches `/signature|not signed|codesign/i` (Squirrel.Mac rejecting an unsigned self-built bundle), cancel the install schedule, clear `pendingUpdate`, and permanently switch that run to the `open` poller. Transient errors must not demote — `electron/main.ts:964-976`, `electron/updater.ts:39-46`.
- `open` mode — `electron/main.ts:928-946`: polls `https://api.github.com/repos/perceo-ai/conductor-arch/releases/latest` with `Accept: application/vnd.github+json` and `User-Agent: Archductor/<version>`; reads `tag_name` and `html_url`; compares the first three numeric components (leading `v` stripped, split on `.`/`-`, non-numeric → 0) — `electron/updater.ts:48-103`. Announces `{ version, mode: "open", releaseUrl }` with fallback `https://github.com/perceo-ai/conductor-arch/releases/latest` — `electron/main.ts:44,935-939`.
- `announceUpdate` dedupes by version, stores `pendingUpdate`, logs, sends `app:update-ready` — `electron/main.ts:916-926`. `app:update-state` replays it to a renderer that mounted late — `electron/main.ts:988`.
- `app:install-update` — `electron/main.ts:990-1002`: `open` mode opens the release URL in the browser; `install` mode calls `autoUpdater.quitAndInstall()` on a 0ms timer so the IPC reply lands first. Error `"no update is ready"` when nothing is pending.
- `app:check-for-updates` (manual button in Settings) always uses the GitHub-API check regardless of mode, against `app.getVersion()` — `electron/main.ts:895-899`; call site `src/pages/Settings.tsx:160`. Display strings — `src/lib/update.ts:29-34` (which also carries a duplicate `compareVersions`, `:9-27`).
- Renderer policy (must be kept): **never prompt while any agent is working** — `src/store/update.ts:8-14`. Offer only when an update is ready, the workspace inventory has loaded at least once, every workspace row (archived included) has `activeSessions === 0 && !runRunning`, the version was not dismissed and not already offered this run — `src/store/update.ts:24-56`. Sticky toast (ttl 0), copy by mode: "Archductor <v> is ready to install" / "Restart to update" vs "Archductor <v> is available" / "Download" — `src/store/update.ts:58-64,121-139`. Dismissal persisted per version in `localStorage["archductor.update.dismissed.v1"]` (acting on it also counts as dismissed) — `src/store/update.ts:16-17,66-80,136-138`.
- Separate from the app updater: the **daemon** has its own self-update RPCs (`get_update_status`, `apply_update`, `set_auto_update`) with install channels tarball/desktop_app/homebrew/nix/apt/rpm/pacman/app_image/development/unsupported — `src/bridge/protocol/requests.ts:168-170`, `src/bridge/protocol/responses.ts:229-259`.

### 1.12 Packaging facts that the native build must match

- `appId: ai.perceo.archductor`, `productName: Archductor`, `executableName: archductor-desktop` (so it never collides with the `archductor` CLI) — `electron-builder.yml:6-11`.
- Sidecars bundled into `resources/bin/`: **both `archcar` and `archductor`** (`.exe` on Windows) — `electron-builder.yml:52-56,106-110,122-126`. Icons `icon.png` and `icon.ico` copied to resources root — `electron-builder.yml:39-43`.
- Linux targets AppImage, deb, rpm; category Development; desktop entry `Name: Archductor`, `Categories: Development;IDE;` — `electron-builder.yml:45-62`. deb depends on `git`, `gh`, `openssh-client`; rpm on `git`, `gh`, `openssh-clients` — `electron-builder.yml:64-75`. AppImage artifact name `archductor-desktop-${version}-${arch}.AppImage` (lowercase on purpose: release asset names are unique case-insensitively and collided with the CLI's) — `electron-builder.yml:77-91`.
- macOS targets dmg + zip (zip is what the updater installs from), category `public.app-category.developer-tools`, hardened runtime, notarized, entitlements used for both app and inherit — `electron-builder.yml:93-115`. Entitlements: allow-jit, allow-unsigned-executable-memory, allow-dyld-environment-variables, disable-library-validation — `build/entitlements.mac.plist` (JIT ones are Electron-specific; library validation/dyld may still matter for sidecars).
- Windows target nsis, not one-click, per-user, install dir changeable — `electron-builder.yml:117-131`.
- Update metadata (`latest.yml`, `latest-linux.yml`, `*.blockmap`) is generated because of the `publish` block even though CI packages with `--publish never` — `electron-builder.yml:18-29`. Note the comment at `electron-builder.yml:23-25` ("macOS build is unsigned") is stale against `:93-99` and `updater.ts:12-15`.
- `electron/iconAssets.ts` (icns/PNG decoder, `minimumAlpha`) is test tooling, not runtime: it exists to assert the shipped `.icns` is fully opaque, because macOS 26+ mounts an icon with any transparency on a light plate — `electron/iconAssets.ts:172-185`. Keep the asset rule, not the code.
- App version comes from `app.getVersion()` (`package.json` says `0.1.0`; the real version is stamped at release) — `package.json:4`, `electron/main.ts:896`.

### 1.13 Daemon sidecar: binary, spawn, lifecycle, reconnect

- Binary resolution order — `electron/archcar.ts:676-690`: `ARCHDUCTOR_ARCHCAR_BIN` → bundled `<resourcesPath>/bin/archcar[.exe]` if it exists → `archcar` on PATH.
- Endpoint resolution — `electron/archcar.ts:207-246`: `ARCHDUCTOR_ARCHCAR_ENDPOINT` override → Windows: `<state>/archcar.endpoint` descriptor file → Unix: `<state>/archcar.sock` if its byte length < 100, else `archcar-<fnv1a64(state dir)>.sock` under the first of `$XDG_RUNTIME_DIR`, `<os.tmpdir()>/archductor`, `/tmp/archductor` that fits, else `/tmp/<name>`. Hash is FNV-1a 64-bit, 16 hex digits — `electron/archcar.ts:239-246`. Must stay in lockstep with `crates/core/src/paths.rs`.
- State dir: `$XDG_STATE_HOME/archductor` or `~/.local/state/archductor` — on every platform including macOS and Windows — `electron/archcar.ts:65-69`.
- Endpoint is resolved lazily on first use so a bad path surfaces as an RPC error with the window open — `electron/archcar.ts:859-874`.
- `ensureDaemon(endpoint)` — `electron/archcar.ts:692-696,738-809`:
  1. Try to connect; success → done.
  2. If an installed background service owns this endpoint, **never spawn**; wait up to 20s polling every 250ms, then fail with "the archcar background service (<unit>) is installed but did not accept connections at <endpoint> within 20s. Not starting a separate daemon … Check it with `archductor service status`." — `electron/archcar.ts:24-28,183-199,757-759,811-824`.
  3. Otherwise spawn `archcar` with no args, `detached: true`, `stdio: "ignore"`, login-shell PATH env, `unref()`; attach an `error` listener (ENOENT must not crash the app); poll 20 x 100ms for the endpoint file to exist and accept a connection; fail fast if the spawn itself errored — `electron/archcar.ts:22-23,769-808`.
  - In-flight attempts are memoised per endpoint so the concurrent request + subscribe at startup share one spawn — `electron/archcar.ts:692-696,738-747`.
  - Spawn error messages — `electron/archcar.ts:832-841`: non-ENOENT "could not start the archcar daemon (<bin>): …"; ENOENT with PATH lookup suggests `cargo build --workspace --release` or `ARCHDUCTOR_ARCHCAR_BIN`; ENOENT with an override says to fix or unset it. Final timeout: "archcar did not come up at <endpoint>".
- Service ownership detection — `electron/archcar.ts:71-190`: unit path `~/Library/LaunchAgents/ai.perceo.archductor.archcar.plist` (macOS) or `~/.config/systemd/user/archductor-archcar.service` (Linux), null on Windows; reads `XDG_STATE_HOME` / `XDG_RUNTIME_DIR` **out of the unit file** (systemd `Environment=KEY=value` with quote/escape handling, or plist `<key>`/`<string>` pairs with XML unescape) and computes the endpoint the service serves; the app waits only if that equals its own endpoint. Never uses this process's `XDG_RUNTIME_DIR` for that computation. Mirrors `crates/core/src/service.rs`.
- The spawned daemon's pid is tracked and forgotten on exit (pid-reuse safety) — `electron/archcar.ts:698-721`.
- **The daemon is never stopped by the app.** It is detached and unref'd; on `window-all-closed` only the event socket is closed — `electron/main.ts:1018-1020`, `electron/archcar.ts:983-986`. The daemon outlives the UI by design.
- A remote (TCP or SSH) selection never spawns a local sidecar — `electron/archcar.ts:876-888`.
- Event-stream reconnect: see section 4.

### 1.14 Transports

- **Unix domain socket** (macOS/Linux local) — `net.createConnection(path)` — `electron/archcar.ts:248-255`. No auth line.
- **Windows local**: read `<state>/archcar.endpoint` = `host:port\n<token>\n` (CRLF tolerated), connect loopback TCP, write `<token>\n` before any framing — `electron/archcar.ts:646-674`. Malformed descriptor → "malformed archcar endpoint descriptor at …".
- **Remote TCP + token**: address must be `host:port` (split on the last colon, `sep <= 0` rejected with "remote archcar address must be host:port, got …"); connect, write `<token>\n`, then normal framing — `electron/archcar.ts:626-644`. Plain TCP, no TLS in this layer. Default listener port 7420 — `electron/tailscale.ts:12`. A bracketed IPv6 `[::1]:7420` would pass the brackets to `net` as the host (untested here).
- **SSH stdio proxy**: address `ssh://[user@]host[:port][/path/to/archductor]` — parser `electron/archcar.ts:290-327` (malformed ssh addresses throw rather than fall back to TCP; bracketed IPv6 has no port split; program defaults to `archductor`). Spawns `ssh -T -o ServerAliveInterval=15 -o ServerAliveCountMax=3 -o BatchMode=yes [-p port] <dest> <program> archcar stdio-proxy --quiet` and uses stdin/stdout as the byte stream — `electron/archcar.ts:282-284,329-345,597-624`. No token. stderr is captured; a non-zero exit destroys the stream with "ssh transport failed: <stderr>" plus a hint; closing the stream kills the child (one ssh process per request). Note: `ssh` is spawned with the default process env, not the login-shell PATH — `electron/archcar.ts:599`.
- SSH failure hints (must match the CLI's wording, `crates/core/src/archcar/remote.rs`) — `electron/archcar.ts:569-595`: "Host key verification failed" → connect once by hand or `ssh-keyscan … >> ~/.ssh/known_hosts`; "Permission denied" → `ssh-copy-id`; "command not found"/"No such file or directory" → give the binary path explicitly `ssh://<dest>/usr/bin/archductor`.
- Selection per connection — `electron/archcar.ts:881-888`: remote config is **re-read on every connection**, so a settings change (or the CLI's `archductor remote connect`) applies without restart.

### 1.15 Remote profile and saved clients files

- Resolution precedence — `electron/archcar.ts:351-387,540-553`: env `ARCHDUCTOR_ARCHCAR_REMOTE` (+ `ARCHDUCTOR_ARCHCAR_TOKEN`, falling back to the local `<state>/archcar.token` file; ssh addresses need no token; missing token throws "ARCHDUCTOR_ARCHCAR_REMOTE is set but no token was found; set ARCHDUCTOR_ARCHCAR_TOKEN") → `<state>/remote.json` `{ address, token }` → local daemon. A malformed profile silently falls back to local.
- Files (shared with the CLI and MCP server, so formats are a contract):
  - `<state>/clients.json`: `{ "active_id"?: string, "clients": [{ id, label, address, token }] }` — snake_case `active_id` — `electron/archcar.ts:395-410`.
  - `<state>/remote.json`: mirror of the active client `{ address, token }`; deleted when no client is active — `electron/archcar.ts:347-349,506-520`.
  - Both written pretty-printed with trailing newline, mode `0o600`; parent dir created — `electron/archcar.ts:507-516`.
- Parse rules — `electron/archcar.ts:412-470`: drop entries without id or without a usable address (ssh needs no token, TCP needs one); forget an `active_id` with no matching client; if the list is empty but `remote.json` holds a usable profile, adopt it as a single active client (id = slug of the address).
- Id slug: non-alphanumerics → `-`, lowercase, trim dashes, default `client`; collisions get `-2`, `-3`… — `electron/archcar.ts:412-419,488-490`. Upsert is keyed by exact address; an existing entry gets its token replaced and label replaced only if a label was given — `electron/archcar.ts:472-493`.
- Switching = `activateClients(next, previous, verify)` — `electron/main.ts:544-575`: write files, issue `get_remote_access` to the new target as a liveness proof, roll the files back on a thrown error or an `error` response ("the daemon refused the connection" default), then close the event socket so the auto-reconnect resubscribes to the new endpoint.
- Env pin: when `ARCHDUCTOR_ARCHCAR_REMOTE` is set, `clients:add`, `clients:activate`, and `archcar:remote-set` refuse with explanatory errors — `electron/main.ts:495-501,601-607,635-640`; `clients:list` reports `envAddress` — `electron/main.ts:577-589`. `clients:remove` and `clients:rename` are not blocked by the pin.
- **Tokens never cross to the renderer**: summaries are `{ id, label, address }` only — `electron/main.ts:539-542`; `archcar:remote-get` returns address + source (`environment`/`profile`) only — `electron/main.ts:473-485`.
- Renderer side of a switch (`src/store/clients.ts`): bump the daemon epoch, reset achievements/attention/archductors stores, re-pull inventory, setup readiness, providers, layout presets, restore per-daemon tabs — `src/store/clients.ts:118-142`. Tab storage realm key: `env:<address>` / `client:<id>` / `local` — `src/store/clients.ts:61-65`. Last-viewed workspace per client kept in memory for the session — `src/store/clients.ts:55,78-102`. Tab persistence is paused across a switch and only resumed after a successful inventory pull; failed switches unwind only the pause they introduced — `src/store/clients.ts:217-268`. Daemon selection as three cases (`client`/`env`/`local`) with labels "This machine" / env address / client label — `src/store/clients.ts:173-198`, `src/bridge/client.ts:176-179`.

### 1.16 Tailscale discovery

- `clients:discover-tailscale` runs on the client machine (its tailnet is the one that matters) — `electron/main.ts:623-632`.
- Runs `tailscale status --json`, trying `tailscale` then `/Applications/Tailscale.app/Contents/MacOS/Tailscale` (5s timeout, 8 MiB buffer); ENOENT moves to the next candidate; error "the `tailscale` CLI is not installed" or "`tailscale status` failed: …" — `electron/tailscale.ts:16,132-153`. Spawned with the default env, not the login-shell PATH.
- Filter: `BackendState` must be `Running` (else "Tailscale is not connected on this machine (state: …)"); peers must be `Online`, have an IP, and not be `ios`/`android`; sorted by hostname — `electron/tailscale.ts:47-56`. IPv4 preferred over IPv6 — `electron/tailscale.ts:41-44`.
- Probe each peer in parallel on port 7420: connect, send the wrong token line `"archductor discovery probe\n"`, expect a reply containing `"archcar authentication failed"`; 900ms timeout; no credential leaves the machine — `electron/tailscale.ts:12-15,109-130,156-167`.
- Suggestion — `electron/tailscale.ts:74-107`: peer is offered only if it has an archcar listener or Tailscale SSH (`sshHostKeys` non-empty); **SSH is preferred when available** (`ssh://<dns or ip>`, no token), else `host:port` (needs token); host is the MagicDNS name (trailing dots stripped) or the IP (IPv6 bracketed); `saved` is true when any saved client's bare host matches ip/dns/hostname case-insensitively (`addressHost`, `:58-72`).
- Renderer: unsaved suggestions only; discovery errors are kept for the UI, never toasted; connecting an SSH suggestion is one click (toast "Connected to <host> over Tailscale SSH"), a TCP one opens the add-client dialog prefilled — `src/store/clients.ts:270-303`.
- There is also a daemon-side RPC `discover_tailscale_peers` returning the same shape — `src/bridge/protocol/requests.ts:175`, `src/bridge/protocol/responses.ts:191`. Mirrors `crates/core/src/archcar/tailscale.rs`.

### 1.17 Phone pairing / QR

- `pairing:qr` — `electron/main.ts:409-471`: always asks **this machine's** daemon (`requestLocal`) for `get_service_status` and `get_remote_access`; listen address = `remote_access.listen ?? service_status.status.listen`.
- Payload — `electron/pairing.ts:31-55`: JSON `{"v":1,"label":<os.hostname()>,"token":<daemon token>,"address":"host:port"}`. Errors: no listener ("This daemon has no remote listener. Enable phone access first."), no token ("…Install the background service first."), unparseable listen address, loopback-only ("…which a phone cannot reach.").
- Wildcard bind (`0.0.0.0`, `::`, `[::]`) is replaced by a preferred host — `electron/pairing.ts:22,48,73-98`: first a non-internal IPv4 in 100.64.0.0/10 **on an interface whose name looks like Tailscale** (`tailscale*`/`ts*`/`utun*`/contains "tailscale", `:105-107`), then a private LAN IPv4 (10/8, 192.168/16, 172.16/12), then the hostname.
- QR rendered as SVG with error-correction level M, margin 1 — `electron/pairing.ts:109-111`.
- Shown in a **separate isolated window**, never returned to the app renderer (the QR is the credential) — `electron/main.ts:434-465`: 340x430, not resizable/minimizable/maximizable/fullscreenable, title "Pair a phone", child of the main window, sandboxed, no preload, no node, DevTools off, menu removed, loaded from a base64 `data:` URL; an existing pairing window is closed first. Page: CSP `default-src 'none'; style-src 'unsafe-inline'; img-src data:`, light background `#f3f3f5`, 260px code on a white rounded tile, the address in monospace (HTML-escaped), and the warning "Anyone who scans this gains full control of this machine. Close this window once the phone has paired." — `electron/pairing.ts:123-171`.
- Only `{ ok: true, address }` returns to the renderer; main logs "showed a pairing code for <address>" — `electron/main.ts:466-467`. Call site `src/pages/settings/PairPhoneCard.tsx:17,26,42`.

### 1.18 GitHub (`gh`) and git integration in main

- `gh:list-repos` — `electron/main.ts:711-735`: `gh api --paginate --slurp "user/repos?per_page=100&sort=pushed&affiliation=owner,collaborator,organization_member"`, 64 MiB buffer, login-shell PATH; parsed by `parseGithubRepos` — `electron/githubRepos.ts:23-52`: accepts flat or paged arrays, requires `full_name` and `name`, sorts by `pushed_at` desc, **caps at 300**, maps to `{ nameWithOwner, name, sshUrl, url, pushedAt, owner, avatarUrl }` with `s=64` appended to the avatar URL. Not remote-gated (it is account-level, not path-level).
- `gh:list-work` — `electron/main.ts:764-806`: in the repo's working directory, `gh issue list --state open --limit 100 --json number,title,updatedAt,author` and `gh pr list … --json number,title,updatedAt,author,headRefName` in parallel (16 MiB buffer each); merged and sorted by `updatedAt` desc; items `{ kind, number, title, updatedAt, author }` (`headRefName` is requested but dropped). Blocked under a remote daemon (no daemon-side RPC for this listing exists yet — `:790-792`).
- `gh:repo-avatar` — `electron/main.ts:737-762`: `git -C <root> remote get-url <remote|origin>`, owner extracted with `/github\.com[:/]+([^/]+)\//i`, URL `https://github.com/<owner>.png?size=64`; non-GitHub → `""`. Call site `src/components/Sidebar.tsx:447`.
- All `gh`/`git` spawns use the login-shell PATH (1.20). `gh` auth state itself is probed by the daemon (`get_setup_readiness`), not by main.

### 1.19 Logging

- File: `$XDG_STATE_HOME/archductor/desktop.log` or `~/.local/state/archductor/desktop.log`, append mode, directory created on first write — `electron/main.ts:135-143,158-160`.
- Line format: `<ISO-8601> [<category>] <message>[ <JSON data>]`, also echoed to stdout — `electron/main.ts:145-172`. Stream `error` events drop the stream and keep the console line; logging never throws. **No rotation or size cap in this process.**
- What is logged from main: every RPC request and response type (`rpc`), local and per-client variants, every daemon event type (`event`), `events reconnected`, `remote` connect/switch/clear, `pairing`, `info` update ready, and `error` for failures — `electron/main.ts:306-351,379-392,466,512,525,615,648,656,732,758,802,897,924,941,969,982,1015`. Payload bodies are not logged, only `type`.
- Renderer → main: `app:log` (fire-and-forget) with `{ ts, category, message, data }`; main ignores `ts` and stamps its own time — `electron/main.ts:295-299`, `electron/preload.ts:244-246`. Renderer logger categories `action`/`state`/`rpc`/`event`/`error`, data JSON-round-tripped to strip proxies, mirrored to the console — `src/lib/log.ts:10-50`.
- Stream closed on `window-all-closed` — `electron/main.ts:1020-1021`.

### 1.20 Login-shell PATH resolution

- GUI launches get a minimal PATH, so main resolves the real one once: runs `$SHELL -lc 'printf %s "$PATH"'` (default `/bin/sh`, 3s timeout, synchronous) and appends `/usr/local/bin`, `/usr/bin`, `/bin`, `/opt/homebrew/bin`, `/home/linuxbrew/.linuxbrew/bin`, `~/.local/bin`, `~/bin`, joined with `:`; cached for the process lifetime — `electron/main.ts:46-79`, duplicated in `electron/archcar.ts:33-63`.
- Used for: the daemon spawn (so agents inherit a working PATH) — `electron/archcar.ts:770-774`; `git`/`gh` — `electron/main.ts:118,728,752,774`; editor launch — `electron/main.ts:885`. **Not** used for `ssh`, `tailscale`, `gsettings`, `launchctl`.
- The `:` join and `$SHELL -lc` are Unix-shaped; on Windows this falls through to the catch and yields a `:`-joined string (latent bug, see section 6).

### 1.21 Crash / error handling

- `process.on("uncaughtException")` and `process.on("unhandledRejection")` log to the file and **keep running** — no dialog, no exit — `electron/main.ts:174-193`. Rationale: the window's job is to explain what is missing.
- `app.whenReady()` rejection is logged ("window creation failed: …") — `electron/main.ts:1011-1016`.
- Every IPC handler converts exceptions to `{ ok: false, error }` instead of rejecting (see section 2).
- No `crashReporter`, no `render-process-gone` / `child-process-gone` handlers, no unresponsive-window handling.

### 1.22 Environment variables read

| Variable | Where | Effect |
|---|---|---|
| `PATH` | `electron/main.ts:61`, `electron/archcar.ts:46` | Base PATH if the login shell gives nothing |
| `SHELL` | `electron/main.ts:63`, `electron/archcar.ts:48` | Shell used to resolve the login PATH |
| `XDG_STATE_HOME` | `electron/main.ts:139`, `electron/archcar.ts:66` | State dir (log, socket, token, remote.json, clients.json) |
| `XDG_RUNTIME_DIR` | `electron/archcar.ts:228` | Short-socket fallback base |
| `VITE_DEV_SERVER_URL` | `electron/main.ts:205` | Dev mode: load URL, open DevTools, dev-origin nav allowance |
| `ARCHDUCTOR_ARCHCAR_ENDPOINT` | `electron/archcar.ts:208` | Override local endpoint path |
| `ARCHDUCTOR_ARCHCAR_BIN` | `electron/archcar.ts:678` | Override daemon binary |
| `ARCHDUCTOR_ARCHCAR_REMOTE` | `electron/archcar.ts:357`, `electron/main.ts:475,495,537` | Pin to a remote daemon; disables switching |
| `ARCHDUCTOR_ARCHCAR_TOKEN` | `electron/archcar.ts:361` | Token for the env-pinned TCP remote |
| `APPIMAGE` | `electron/updater.ts:33` | Linux self-install eligibility |
| (whole `process.env`) | `electron/main.ts:78,885,913`, `electron/archcar.ts:62` | Passed through to spawned children |

Build-time only (not read by the app): `CSC_LINK`, `CSC_KEY_PASSWORD`, `APPLE_ID`, `APPLE_APP_SPECIFIC_PASSWORD`, `APPLE_TEAM_ID` — `electron-builder.yml:95-99`; `VITEST` — `vite.config.ts`.

### 1.23 Per-platform branches (complete list)

- **macOS**: native frame + `hiddenInset` traffic lights (`electron/main.ts:239-240`); app stays open with no windows, `activate` reopens (`:1022,1030-1032`); update mode `install` with signature fallback to `open` (`electron/updater.ts:34,44-46`); launchd unit path and plist env parsing (`electron/archcar.ts:80-82,127-133`); Full Disk Access deep link, `launchctl kickstart`, daemon reveal (`electron/fileAccess.ts`); Tailscale app-bundle CLI path (`electron/tailscale.ts:16`); `utun*` interface heuristic (`electron/pairing.ts:106`); DND always false (`electron/doNotDisturb.ts:24`); renderer hides custom window controls and shows a Mac-only settings block (`src/App.tsx:435`, `src/pages/Settings.tsx:204`); "Finder" label (`src/lib/workspaceOpenApps.ts:22`); `/opt/homebrew/bin` in PATH extras.
- **Linux**: frameless + custom chrome; `no-zygote` switch (`electron/main.ts:200-202`); update `install` only under `$APPIMAGE`, else `open` (`electron/updater.ts:33`); systemd user unit path and `Environment=` parsing (`electron/archcar.ts:83,123-126,142-157`); GNOME DND via `gsettings` (`electron/doNotDisturb.ts:24-34`); `tailscale0` interface (`electron/pairing.ts:106`); "File manager" label; linuxbrew PATH extra; quits on last window closed.
- **Windows**: frameless + custom chrome; `icon.ico` (`electron/icon.ts:14`); `archcar.exe` (`electron/archcar.ts:682`); loopback TCP + token via the `.endpoint` descriptor instead of a Unix socket (`electron/archcar.ts:210-215,249,646-674`); no service-ownership wait (`electron/archcar.ts:84,184`); update `install` via nsis (`electron/updater.ts:32`); DND always false; "File Explorer" label; `file-access:restart-daemon` answers "macOS only".

---

## 2. IPC channels exposed by preload (`window.archductor`)

Exposed with `contextBridge.exposeInMainWorld("archductor", api)` — `electron/preload.ts:249`. 34 renderer→main channels (30 `ipcMain.handle` + 4 `ipcMain.on`) and 4 main→renderer channels. `R→M invoke` = request/response; `R→M send` = fire-and-forget; `M→R` = push.

### 2.1 Daemon RPC and event stream

| Channel | Dir | Preload method | What it does | Cite |
|---|---|---|---|---|
| `archcar:request` | R→M invoke | `request(payload)` | One RPC to the selected daemon. Main returns `{ok:true,value}` / `{ok:false,error}`; preload unwraps and **throws** on `ok:false` | `preload.ts:50-56`, `main.ts:306-317` |
| `archcar:request-local` | R→M invoke | `requestLocal(payload)` | Same, pinned to this machine's daemon even while a remote is selected | `preload.ts:62-68`, `main.ts:321-332` |
| `archcar:request-client` | R→M invoke | `requestClient(clientId, payload)` | Same, addressed to a named saved client; `null` = this machine. Args `{clientId, payload}` | `preload.ts:75-81`, `main.ts:336-351` |
| `archcar:subscribe` | R→M invoke | `ensureEvents()` | Start the event subscription (idempotent); returns `{ok:true}` | `preload.ts:84`, `main.ts:399-402` |
| `archcar:event` | M→R | `onEvent(cb)` → unsubscribe fn | One daemon event payload per message | `preload.ts:127-131`, `main.ts:379-382` |
| `archcar:events-reconnected` | M→R | `onEventsReconnected(cb)` → unsubscribe fn | The stream dropped and came back; renderer must re-read state (no replay) | `preload.ts:140-144`, `main.ts:389-392` |

### 2.2 Remote daemon and saved clients

| Channel | Dir | Preload method | What it does | Cite |
|---|---|---|---|---|
| `archcar:remote-get` | invoke | `remoteGet()` | `{ok, address|null, source: "environment"|"profile"|null}`; never the token | `preload.ts:180-182`, `main.ts:473-485` |
| `archcar:remote-set` | invoke | `remoteSet({address, token})` | Upsert as a client, activate, verify, roll back on failure; both fields required; refused under the env pin | `preload.ts:185-187`, `main.ts:487-518` |
| `archcar:remote-clear` | invoke | `remoteClear()` | Deselect the active client (file + mirror), close the event socket | `preload.ts:190-191`, `main.ts:520-531` |
| `clients:list` | invoke | `clientsList()` | `{ok, activeId, clients:[{id,label,address}], envAddress}` | `preload.ts:194`, `main.ts:577-589` |
| `clients:add` | invoke | `clientsAdd({label?, address, token?})` | Save + switch + verify; token required unless `ssh://`; refused under env pin; returns `id` too | `preload.ts:197-198`, `main.ts:591-621` |
| `clients:discover-tailscale` | invoke | `clientsDiscoverTailscale()` | Tailnet peers worth suggesting | `preload.ts:201-203`, `main.ts:625-632` |
| `clients:activate` | invoke | `clientsActivate(id|null)` | Switch (verified) or go local with `null` (unverified); refused under env pin | `preload.ts:206-207`, `main.ts:634-661` |
| `clients:remove` | invoke | `clientsRemove(id)` | Forget a client; if it was active, deselect and close the event socket | `preload.ts:210`, `main.ts:663-680` |
| `clients:rename` | invoke | `clientsRename({id, label})` | Rename; blank label → "a name is required" | `preload.ts:213-214`, `main.ts:682-695` |
| `pairing:qr` | invoke | `pairingQr()` | Open the isolated QR window; returns only `{ok, address}` | `preload.ts:175-177`, `main.ts:412-471` |

### 2.3 Filesystem, GitHub, shell

| Channel | Dir | Preload method | What it does | Cite |
|---|---|---|---|---|
| `dialog:select-folder` | invoke | `selectFolder({title?, defaultPath?})` | Native folder picker → path or `null` | `preload.ts:97-98`, `main.ts:698-709` |
| `fs:path-exists` | invoke | `pathExists(p)` | `{exists}`; `{exists:true, remote:true}` under a remote daemon | `preload.ts:113-114`, `main.ts:812-819` |
| `fs:list-workspace-files` | invoke | `listWorkspaceFiles({rootPath, cap?})` | Fast local file list (git ls-files, fallback walk); refuses under a remote | `preload.ts:117-119`, `main.ts:353-364` |
| `gh:list-repos` | invoke | `listGithubRepos()` | Signed-in user's repos via `gh api` | `preload.ts:101-104`, `main.ts:712-735` |
| `gh:list-work` | invoke | `listGithubWork({rootPath})` | Open issues + PRs for a repo via `gh` | `preload.ts:107-110`, `main.ts:767-806` |
| `gh:repo-avatar` | invoke | `repoAvatar({rootPath, remoteName?})` | Owner avatar URL from the git remote | `preload.ts:122-124`, `main.ts:741-762` |
| `shell:open-external` | invoke | `openExternal(target)` | URL → browser; path → OS default handler | `preload.ts:154-155`, `main.ts:846-864` |
| `shell:open-workspace-app` | invoke | `openWorkspaceApp({rootPath, appId})` | Launch Cursor / VS Code on a path | `preload.ts:158-159`, `main.ts:871-893` |
| `file-access:open-settings` | invoke | `fileAccessOpenSettings()` | Open macOS Full Disk Access pane | `preload.ts:87-88`, `main.ts:824` |
| `file-access:reveal-daemon` | invoke | `fileAccessRevealDaemon()` | Reveal the archcar binary in the file manager | `preload.ts:90-91`, `main.ts:825` |
| `file-access:restart-daemon` | invoke | `fileAccessRestartDaemon()` | Restart the daemon so it re-reads grants | `preload.ts:93-94`, `main.ts:826` |

### 2.4 App, updates, notifications, window, logging

| Channel | Dir | Preload method | What it does | Cite |
|---|---|---|---|---|
| `app:notify` | invoke | `notify({id, title, body})` | Native OS notification (`id` unused by main) | `preload.ts:162-163`, `main.ts:828-838` |
| `app:do-not-disturb` | invoke | `doNotDisturb()` | Boolean; real answer only on GNOME | `preload.ts:166`, `main.ts:840` |
| `app:check-for-updates` | invoke | `checkForUpdates()` | Manual GitHub latest-release check | `preload.ts:217-220`, `main.ts:895-899` |
| `app:update-state` | invoke | `updateState()` | Replay the pending `UpdateReady` or `null` | `preload.ts:224`, `main.ts:988` |
| `app:install-update` | invoke | `installUpdate()` | Quit-and-install, or open the release page | `preload.ts:228-229`, `main.ts:990-1002` |
| `app:update-ready` | M→R | `onUpdateReady(cb)` → unsubscribe fn | `{version, mode: "install"|"open", releaseUrl?}` | `preload.ts:232-236`, `main.ts:921-926` |
| `window:focus` | M→R | `onWindowFocus(cb)` → unsubscribe fn | `true` on focus, `false` on blur | `preload.ts:147-151`, `main.ts:282-283` |
| `window:minimize` | R→M send | `window.minimize()` | Minimize | `preload.ts:239`, `main.ts:1004` |
| `window:toggle-maximize` | R→M send | `window.toggleMaximize()` | Maximize / unmaximize | `preload.ts:240`, `main.ts:1005-1008` |
| `window:close` | R→M send | `window.close()` | Close the window | `preload.ts:241`, `main.ts:1009` |
| `app:log` | R→M send | `log({ts, category, message, data?})` | Append a renderer log line to `desktop.log` | `preload.ts:245-246`, `main.ts:296-299` |

Notes:
- Result convention is not uniform. The three `archcar:request*` methods throw; almost everything else **resolves** `{ok:false,error}`; `selectFolder` returns a bare `string|null`; `pathExists` a bare `{exists}`; `doNotDisturb` a bare boolean; `updateState` a bare object or null.
- Preload declares `pathExists` as `{exists:boolean}` but main can add `remote:true` — `preload.ts:113` vs `main.ts:814`.
- The renderer's own typed view of the API is a hand-maintained duplicate — `src/bridge/client.ts:65-121` — in which `onEventsReconnected` and `doNotDisturb` are optional (older preload / test stubs).
- There is no "is maximized" query or maximize-state event, so the custom maximize button cannot reflect state.

---

## 3. Daemon protocol

Wire types mirror `crates/core/src/archcar/protocol.rs` (serde snake_case with an internal `type` tag) — `src/bridge/protocol/common.ts:3-5`. `protocol.ts` is a barrel only — `src/bridge/protocol.ts:14-24`.

### 3.1 Requests — 171 `type` values (`src/bridge/protocol/requests.ts:18-326`)

The file states "Only the variants the UI currently issues are typed here" (`requests.ts:3`), so the Rust enum may be larger. Line numbers are in `requests.ts`.

**Sessions (agent/shell processes)**
- `ensure_chat_thread_session` (20) — make sure a chat has a live session; kind + harness options
- `spawn_session` (26) — start a session in a workspace
- `send_input` (28) — write input to a session; kind + delivery (`auto`/`immediate`), optional `visible_input`
- `interrupt_turn` (35) — cancel the current turn only
- `set_session_model` (36), `set_session_effort` (37), `set_session_fast_mode` (38), `set_session_permission_mode` (39) — live session knobs
- `resize_session` (40) — PTY rows/cols
- `get_session_status` (41), `get_session_screen` (42) — status; terminal screen text
- `kill_session` (70) — stop a session and its process tree

**Chat threads, queue, projection**
- `get_chat_snapshot` (43) — messages + events + queue + live session
- `queue_chat_input` (45), `list_queued_chat_inputs` (54), `remove_queued_chat_input` (55), `move_queued_chat_input` (56) — per-chat input queue
- `save_chat_paste` (57) — store a large text paste as a file
- `save_chat_attachment` (59) — store a pasted file/image (base64)
- `resolve_provider_interaction` (65), `list_provider_interactions` (66) — permission / question / plan-approval prompts
- `set_chat_plan_mode` (67), `set_chat_approval_mode` (68), `get_chat_plan` (69)
- `list_chat_threads` (78), `list_closed_chat_threads` (80)
- `get_chat_projection` (81) — rendered timeline items, optional window `limit`
- `get_chat_image` (82) — one image's bytes by item id + index
- `list_chat_transcripts` (83), `get_chat_transcript` (84) — past chats as attachable context
- `list_context_plans` (85) — plan files under `.context/plans/`
- `create_chat_thread` (236), `seed_chat_thread` (238), `fork_chat_thread` (259), `close_chat_thread` (267), `reopen_chat_thread` (268)

**Inventory, repositories, workspace lifecycle**
- `get_inventory_snapshot` (71) — repos + workspaces + threads in one call
- `list_workspaces` (72), `list_repositories` (73), `list_repository_branches` (159)
- `add_repository` (271), `clone_repository` (278), `remove_repository` (279)
- `create_workspace` (280), `create_workspace_from_prompt` (282), `create_workspace_from_issue` (289), `create_workspace_from_pull_request` (291), `create_workspace_from_linear` (298)
- `import_workspace_from_remote` (245) — cross-daemon import with transcript
- `archive_workspace` (306), `restore_workspace` (307), `rename_workspace` (308), `duplicate_workspace` (309), `delete_workspace` (311; the app always sends `remove_worktree: true`, `:310`)
- `link_workspace_directory` (323), `unlink_workspace_directory` (324), `list_linked_directories` (105)
- `set_default_agent_provider` (325)

**Workspace files, changes, diffs, commits**
- `list_workspace_files` (86), `read_workspace_file` (87), `write_workspace_file` (88)
- `get_workspace_changes` (89), `get_workspace_diff` (91) — scope `all` / `uncommitted` / `{commit:{sha}}` (`:330`)
- `get_recent_commits` (106), `get_commit_message_draft` (107), `get_commit_diff` (108), `commit_workspace_changes` (115)
- `list_workspace_timeline` (103), `list_workspace_conflicts` (104), `get_workspace_processes` (102)

**Todos and checkpoints**
- `list_todos` (96), `add_todo` (97)
- `list_checkpoints` (98), `create_checkpoint` (99), `restore_checkpoint` (100), `compare_checkpoint` (101), `delete_checkpoint` (322)

**Run scripts, checks, spotlight, lifecycle jobs**
- `run_workspace_script` (109), `stop_workspace_script` (110), `get_run_log` (111)
- `list_workspace_checks` (112), `run_workspace_check` (113), `get_check_log` (114), `get_checks_summary` (135)
- `get_spotlight_status` (125), `start_spotlight` (126), `stop_spotlight` (127)
- `get_workspace_script_prompt` (128), `get_workspace_run_scripts` (129)
- `start_workspace_setup` (130), `start_workspace_run` (131), `stop_workspace_run` (132), `recover_workspace_lifecycle_jobs` (133)

**Branches, pull requests, review**
- `create_branch` (313), `checkout_branch` (314), `rename_workspace_branch` (315), `delete_branch` (316), `push_branch` (317)
- `get_pull_request_readiness` (116), `get_workspace_git_action_prompt` (118; actions `create_pr`/`push_branch`/`merge_pr`/`open_pr`), `create_pull_request` (191), `get_pull_request_draft` (192), `refresh_pull_request` (318), `merge_pull_request` (320)
- `list_review_comments` (134), `add_review_comment` (321), `resolve_review_thread` (319)
- `list_workflow_runs` (75) — GitHub Actions runs for the branch

**Workspace intelligence: tasks, summaries, context, contributions**
- `list_tasks` (194), `create_task` (195), `update_task` (196), `delete_task` (197), `assign_session_task` (198), `set_session_intended_areas` (199), `sync_chat_tasks` (213)
- `list_summaries` (200), `save_summary` (201), `delete_summary` (209), `draft_summary` (210), `refresh_summary` (211), `get_context_briefing` (212)
- `list_context_attachments` (214), `add_context_attachment` (215), `remove_context_attachment` (224)
- `list_session_contributions` (225), `list_session_overlaps` (226), `list_session_runs` (227), `snapshot_diff_contribution` (228), `list_diff_contributions` (235)

**Background tasks**
- `start_background_task` (186), `list_background_tasks` (187), `get_background_task` (188), `cancel_background_task` (189), `tick_background_tasks` (190)

**Archductors (manager chats outside any workspace)**
- `list_archductors` (140), `get_archductor` (141), `create_archductor` (142), `rename_archductor` (150), `delete_archductor` (151), `set_archductor_targets` (152), `set_archductor_watch_paused` (153)

**Settings, layout, providers, skills, prompt packs**
- `get_settings` (136), `get_settings_source` (158), `save_settings` (164) — TOML, optional repository + layer
- `list_layout_presets` (154), `save_layout_preset` (155), `delete_layout_preset` (156), `set_project_default_preset` (157)
- `list_agent_providers` (160), `get_provider_usage` (161)
- `list_skills` (74), `get_sync_plan` (76), `apply_sync` (77) — skill/MCP sync across providers
- `list_prompt_packs` (162), `set_active_prompt_pack` (163)
- `get_achievements` (137), `list_attention` (138)

**Setup, service, remote access, daemon update, MCP registration**
- `get_setup_readiness` (165) — `recheck` refreshes the daemon's environment first
- `get_service_status` (167), `service_doctor` (171), `install_service` (172), `uninstall_service` (173)
- `get_update_status` (168), `apply_update` (169), `set_auto_update` (170) — the daemon's own self-update
- `get_remote_access` (174), `rotate_remote_token` (176), `discover_tailscale_peers` (175)
- `get_mcp_registration` (178), `set_mcp_registration` (179)

**Stream**
- `subscribe` (326) — turns the connection into the event stream; only main sends it

### 3.2 Responses (`src/bridge/protocol/responses.ts:14-215`)

One discriminated union; generic ones are `ack` (`:15`) and `error { message }` (`:215`). Daemon-level failures arrive as a **successful** RPC carrying `type: "error"`, not as a thrown error — every call site must check `res.type` (example: `src/store/setup.ts:23-27`). Supporting records: service status/doctor (`:261-298`), daemon update status (`:229-259`), provider usage meters (`:303-327`), attention queue (`:334-360`), achievements (`:362-401`), MCP registration (`:222-227`).

Timestamp trap: most timestamps are epoch seconds typed as `string` (`src/bridge/protocol/archductors.ts:36-38`), `provider_usage.collected_at`/`resets_at` are epoch-second numbers (`responses.ts:152,310-311`), `AttentionQueue.generated_at` is RFC 3339 (`responses.ts:357-358`), and `ProviderEventRecord.occurred_at_ms` is milliseconds (`src/bridge/protocol/chat.ts:36`).

### 3.3 Events — 20 named types plus an open fallback (`src/bridge/protocol/events.ts:7-37`)

| Event | Fields | Meaning |
|---|---|---|
| `session_spawn_queued` (8) | workspace, kind | A spawn was queued |
| `session_started` (9) | session_id, thread_id, workspace, kind, pid | Process is up |
| `session_ready` (10) | session_id, thread_id | Ready for input |
| `turn_completed` (11-18) | session_id, thread_id, status?, duration_ms? | A turn ended |
| `session_screen_updated` (19) | session_id | Terminal screen changed; re-fetch |
| `session_messages_updated` (20) | thread_id | Chat content changed; re-fetch |
| `chat_queue_updated` (21) | thread_id | Queued inputs changed |
| `session_exited` (22) | session_id, exit_code? | Process ended |
| `session_error` (23) | session_id?, thread_id?, message | Session-level error |
| `chat_plan_updated` (24) | thread_id, plan_mode, plan_path? | Plan mode / plan file changed |
| `provider_interaction_requested` (25) | interaction | Agent needs permission / answer / plan approval |
| `provider_interaction_resolved` (26) | interaction | That prompt was answered |
| `background_task_updated` (27) | task | Background task changed state |
| `summary_updated` (28) | workspace, summary_id, scope_type, scope_id | A summary was refreshed |
| `task_updated` (29) | workspace, task_id, status | A task changed |
| `workspace_renamed` (30) | old_name, new_name | Rename (workspace names are the keys) |
| `chat_thread_renamed` (31) | thread_id, title | Chat retitled |
| `workspace_git_changed` (33) | workspace | Settled burst of worktree/git activity |
| `inventory_changed` (34) | scope, workspace?, repository? | Repos/workspaces/PR state changed |
| `archductors_changed` (36) | — | Archductor list changed; refetch |
| `{ type: string; … }` (37) | any | Unknown events from a newer daemon must be tolerated, not dropped as errors |

Events are **notifications, not payloads**: most carry only an id and the client re-reads. Interaction record and resolution shapes (`approve` / `approve_for_session` / `deny{reason?}` / `answer{answers}` / `defer`) — `events.ts:41-78`.

Open-set types to keep open: `SessionKind` is `"shell" | "codex" | "claude" | string` because the provider set comes from the daemon registry (`common.ts:7-10`); `ArchductorTarget.kind` likewise (`archductors.ts:11-12`).

---

## 4. Bridge client behaviour

### 4.1 Framing (main process, `electron/archcar.ts`)

- Newline-delimited JSON. Every message is an envelope `{ "id": "<uuid v4>", "payload": { … } }` — `electron/archcar.ts:9-19,932,958`.
- **One connection per request.** Open, write one line, read one line, `socket.end()` — `electron/archcar.ts:931-960`. No pipelining, no pooling, no multiplexing.
- The response `id` is **not checked** against the request id; the first non-blank line is the answer — `electron/archcar.ts:940-951`.
- Line reader: UTF-8, splits on `\n`, skips blank lines, no maximum line length — `electron/archcar.ts:843-856`.
- Auth, where it applies (TCP remote, Windows local), is a bare token line written before the first envelope — `electron/archcar.ts:640,670`.
- For SSH this means one `ssh` process per RPC (no ControlMaster configured by the app) — `electron/archcar.ts:597-624`.

### 4.2 Timeouts

- 30s per RPC, then the socket is destroyed and the call rejects with "archcar request timed out" — `electron/archcar.ts:21,934-937`.
- **Connect has no timeout of its own**: the 30s timer starts only after `open()` resolves (`electron/archcar.ts:927-929`), so a TCP connect to a black-holed host waits for the OS timeout. Daemon bring-up is bounded separately (2s spawn poll, 20s service wait).
- The renderer adds no timeout, retry, or cancellation on top — `src/bridge/client.ts:149-153`.
- Other timeouts: login-shell PATH 3s; `git ls-files` 3s; `gsettings` 1s; `tailscale status` 5s; discovery probe 900ms. `gh` calls have none.

### 4.3 Error mapping

Three layers, all of which the UI relies on:
1. Transport/timeout/JSON-parse failure → main catches → `{ ok:false, error: err.message }` → preload **throws** `new Error(error)` — `electron/main.ts:313-316`, `electron/preload.ts:54`. Only the message string survives (no code, no stack).
2. Daemon-level failure → normal resolution with `{ type: "error", message }` — `src/bridge/protocol/responses.ts:215`. Callers branch on `res.type`.
3. Non-RPC IPC → resolves `{ ok:false, error }`; callers must inspect the payload — `src/lib/shellAction.ts:3-6`.
- A socket that closes without sending a line and without an `error` event is only caught by the 30s timer (there is no `close` handler in `send`) — `electron/archcar.ts:939-957`.
- Malformed event lines are silently skipped — `electron/archcar.ts:972-977`.

### 4.4 Subscription / event stream

- One long-lived connection: write `{id, payload:{type:"subscribe"}}`, then every subsequent line is an envelope whose `payload` is an event — `electron/archcar.ts:962-981`.
- Started on demand by the renderer's `ensureEvents()`; guarded by a `subscribing` flag so repeat calls are no-ops — `electron/main.ts:368-402`. `connectEvents` registers the listener first, then starts the stream, and unregisters if the start throws — `src/bridge/client.ts:219-229`.
- Each event is logged by type and forwarded as `archcar:event` — `electron/main.ts:379-382`.
- No heartbeat/ping on the stream (SSH has `ServerAliveInterval`), no replay, no sequence numbers, no backpressure.
- `ArchcarBridge.close()` just destroys the subscription socket — `electron/archcar.ts:983-986`.

### 4.5 Reconnect

- On stream `close` or `error`, or on a failed subscribe: clear `subscribing` and retry after a **fixed 500ms** — forever, no backoff growth, no jitter, no cap, no surfaced "disconnected" state — `electron/main.ts:383-396`. (The comment at `:366-367` says "backoff"; the code is a constant delay.) `close` and `error` are both registered with `once`, so an error followed by close can schedule two retries; the `subscribing` guard collapses them.
- After the first successful subscribe, every later successful subscribe sends `archcar:events-reconnected` — `electron/main.ts:369-393`.
- Renderer reaction to reconnect: refresh inventory, refresh archductors, bump all git revisions, resync open chats — `src/store/index.ts:127-132` (call site). The same set runs on window focus gain — `src/store/index.ts:112-125`.
- Switching daemons deliberately closes the stream; the reconnect loop then resubscribes to the new endpoint because `open()` re-reads the profile — `electron/main.ts:571-574`. This also produces an `events-reconnected` signal.
- Because each reconnect attempt calls `open()`, a missing local daemon is respawned by the reconnect loop itself (via `ensureDaemon`).

### 4.6 Epoch handling

- A renderer-side monotonic counter, `daemonEpoch()` / `bumpDaemonEpoch()` / `daemonChangedSince(captured)` — `src/store/daemonEpoch.ts:14-30`.
- Purpose: switching daemons does not cancel in-flight requests; a store captures the epoch before awaiting and drops the response if it moved, so daemon A's answer cannot overwrite daemon B's state — `src/store/daemonEpoch.ts:1-12`.
- Bumped first thing in `resync()` after any switch — `src/store/clients.ts:119-123`.
- It is purely client-side: there is no daemon-supplied epoch, generation, or instance id on the wire (the nearest thing is `repositories.daemon_self_id`, `responses.ts:50-51`). A daemon restart behind the same endpoint does not bump it; that case is covered only by the reconnect signal.
- Lives in its own module to avoid an import cycle with `clients.ts` — `src/store/daemonEpoch.ts:10-12`.

### 4.7 Addressing (which daemon a call goes to)

- `send(req)` → selected daemon (env pin > active client > local), resolved per connection — `src/bridge/client.ts:149-153`.
- `sendLocal(req)` → this machine regardless of selection — `src/bridge/client.ts:161-165`.
- `sendToClient(clientId|null, req)` → a named saved client — `src/bridge/client.ts:211-216`.
- `sendToDaemon(daemon, req)` → pins a multi-step operation to `client`/`local`/`env` so a mid-operation switch cannot redirect it; `env` follows `request` — `src/bridge/client.ts:176-202`.
- Used for cross-daemon import/transfer (`src/store/actions.ts:298,625,680-682,753-754`), settings copy (`src/store/appearance.ts:435,444`), and pairing (`src/pages/settings/PairPhoneCard.tsx:17,26`) — call sites.
- `requestClient` reads the token from `clients.json` in main at call time — `electron/archcar.ts:916-925`.

### 4.8 Setup gate

- On startup the renderer sends `get_setup_readiness` (`recheck:false`); a report with `complete:false` shows a blocking modal until a recheck (`recheck:true`, which refreshes the daemon's environment first) passes — `src/store/setup.ts:7-48`. Re-run after every daemon switch — `src/store/clients.ts:134`.

---

## 5. npm dependencies that matter for a native rewrite

Runtime `dependencies` — `package.json:20-30`:

| Package | Version | Used for | Where |
|---|---|---|---|
| `@xterm/xterm` | ^6.0.0 | Terminal emulator widget (shell sessions / PTY screen) | `src/pages/TerminalPanel.tsx:2,4` |
| `@xterm/addon-fit` | ^0.11.0 | Fit terminal rows/cols to its container (drives `resize_session`) | `src/pages/TerminalPanel.tsx:3` |
| `anser` | ^2.3.5 | ANSI escape → styled runs for logs/tool output outside the terminal | `src/lib/ansi.ts:1` |
| `highlight.js` | ^11.11.1 | Syntax highlighting; imports the `lib/common` language subset only | `src/lib/highlight.ts:1` |
| `marked` | ^18.0.7 | Markdown → HTML for agent output (rendered via innerHTML, hence the link policy in 1.8) | `src/lib/markdown.ts:1` |
| `material-icon-theme` | 5.37.0 (exact pin) | File-type SVG icons; also the Cursor / VS Code / Finder / Explorer / folder logos in "Open in…" | `src/lib/materialFileIcons.ts`, `src/lib/workspaceOpenApps.ts:1-5` |
| `qrcode` | ^1.5.4 | Pairing QR as SVG, main process only | `electron/pairing.ts:1,109-111` |
| `electron-updater` | ^6.8.9 | In-place app updates from GitHub releases | `electron/main.ts:30,39` |
| `solid-js` | ^1.9.3 | UI framework (fine-grained reactivity; stores) | everywhere |

Dev/build — `package.json:31-43`: `electron` ^33.2.1, `electron-builder` ^25.1.8, `vite` ^6, `vite-plugin-electron`, `vite-plugin-electron-renderer`, `vite-plugin-solid`, `typescript`, `vitest`, `jsdom`, `@types/node`, `@types/qrcode`.

Things that are **not** dependencies (so the app has no such feature via a library): no `node-pty` (PTYs live in the daemon; the UI only renders and sends `resize_session`/`send_input`), no diff library (diffs arrive as unified-diff text), no persistence lib such as `electron-store` (renderer uses `localStorage`; main uses the JSON files in 1.15), no keychain/`keytar` (tokens are plaintext in `0o600` files), no sanitizer such as DOMPurify listed, no i18n, no telemetry/crash SDK, no native node modules.

External CLIs the main process shells out to (runtime requirements of the UI itself): `git`, `gh`, `ssh`, `tailscale` (optional), `gsettings` (optional, GNOME), `launchctl` (macOS), `cursor` / `code` (optional), the user's `$SHELL`, and the bundled `archcar`.

---

## 6. Surprising or easy to miss

1. **`backgroundThrottling: false` is a product requirement**, not a tuning flag: the chat must keep updating while the window is hidden (`electron/main.ts:251-258`).
2. **The daemon outlives the app.** It is spawned detached and never killed on quit (`electron/archcar.ts:770-790`, `electron/main.ts:1018-1020`). Quitting the UI must not stop agents.
3. **Never spawn a rival daemon when a launchd/systemd unit owns the endpoint** — wait up to 20s instead (`electron/archcar.ts:167-199,757-759`). The ownership check parses env values out of the unit file, including the hashed-socket fallback path.
4. **Socket path hashing must be byte-identical to core** (FNV-1a 64, 100-byte limit, candidate base order) or the UI will look for a socket the daemon never binds (`electron/archcar.ts:201-246`).
5. **Config is re-read on every connection**, so the CLI's `archductor remote connect` redirects a running app with no restart (`electron/archcar.ts:876-888`). A native client that caches the endpoint loses this.
6. **`remote.json` / `clients.json` are a cross-tool contract** (CLI, MCP server, app): field names, `0o600`, the mirror-on-every-save rule, and adopt-a-lone-profile behaviour (`electron/archcar.ts:389-520`).
7. **Tokens and the pairing QR never enter the UI process.** The QR gets its own locked-down window. In a single-process native app there is no such boundary by default; the intent (credential not reachable from code that renders untrusted agent output) needs a deliberate equivalent (`electron/main.ts:409-411,434-437`, `electron/pairing.ts:113-122`).
8. **Daemon errors are successful responses** with `type:"error"`; transport errors throw; shell-style IPCs resolve `{ok:false}`. Three conventions (4.3).
9. **Response ids are not correlated** and there is one connection per request; SSH therefore pays a full `ssh` handshake per RPC (4.1). A native client could multiplex, but only if the daemon supports it — check `crates/core/src/archcar/{client,transport}.rs` before assuming.
10. **Reconnect is a fixed 500ms loop with no backoff and no user-visible "disconnected" state**; the comment says backoff (`electron/main.ts:366-367,383-386`).
11. **Events have no replay**; correctness depends on the re-read performed on `events-reconnected` and on window focus (`src/store/index.ts:112-132`).
12. **No connect timeout** for TCP remotes; the 30s RPC timer starts after connect (4.2).
13. **Local-filesystem features silently change meaning under a remote daemon**: `path-exists` lies "true", avatars go blank, file listing redirects to the daemon, open-in-editor/open-path/GitHub-work-listing are refused with a message (1.9). GitHub issue/PR listing has no daemon-side RPC yet (`electron/main.ts:790-792`).
14. **`ARCHDUCTOR_ARCHCAR_REMOTE` pins the connection and disables switching**, and it is a third "selected daemon" state distinct from local and saved-client (`src/bridge/client.ts:167-179`, `src/store/clients.ts:173-177`).
15. **Update prompts wait for all agents to stop**, including in archived workspaces, and only after the first inventory load (`src/store/update.ts:24-56`).
16. **macOS unsigned-build fallback** is detected by regex on the updater's error text (`electron/updater.ts:44-46`) — a native updater (Sparkle or similar) needs its own equivalent signal.
17. **Two update systems coexist**: the app updater (main process) and the daemon's self-update RPCs (1.11). The bundled `archcar` is replaced by an app update, while a service-installed daemon may be on a different channel (`DaemonUpdateStatus.channel` includes `desktop_app`).
18. **Both `archcar` and `archductor` binaries ship inside the app** (`electron-builder.yml:52-56`); main only ever launches `archcar`. The bundled `archductor` CLI is there for other consumers (e.g. MCP registration / service install on the daemon side) — do not drop it from the native bundle.
19. **No application menu is defined**; standard Edit/Quit/Window shortcuts exist only through Electron's default menu (1.2). Easy to lose natively.
20. **No window-state persistence, no single-instance lock, no deep links, no tray** (1.2) — absent today; adding them is new scope, not parity.
21. **`app:notify` ignores `id`** and notifications are not clickable into the relevant chat (`electron/main.ts:828-838`).
22. **DND only works on GNOME** and gates the turn sound, not notifications (1.6).
23. **Login-shell PATH resolution blocks the main thread up to 3s** on first use (`execFileSync`, `electron/main.ts:64-67`), is duplicated in two files with separate caches, and is not applied to `ssh`/`tailscale`. On Windows the `:`-joined result would be wrong for the daemon's `PATH` (`electron/archcar.ts:57,770-774`) — unverified on a real Windows machine.
24. **Windows has no Unix socket**: token-authenticated loopback TCP via a descriptor file, and no service-wait logic (1.14).
25. **State lives under `~/.local/state/archductor` on macOS and Windows too** (XDG convention everywhere), not `~/Library/Application Support` or `%APPDATA%` (`electron/archcar.ts:65-69`).
26. **`desktop.log` grows without bound** from this process, and logs every RPC and event type (1.19).
27. **Uncaught exceptions are swallowed and logged** by design (`electron/main.ts:174-193`); a native equivalent is "never abort on a failed spawn/socket; show the reason in the window".
28. **`git ls-files` path caps before sorting**, the fallback sorts before capping — the two paths can return different 400-file subsets for large repos (`electron/main.ts:120-129`).
29. **Stale comment**: `electron-builder.yml:23-25` says the macOS build is unsigned and only told about releases; `electron-builder.yml:93-99` and `electron/updater.ts:12-15` say it is signed, notarized, and self-installs.
30. **Preload/renderer type duplication**: `UpdateReady`, `TailscalePeer`, `ClientSummary`, `ClientsResult`, `GithubRepo` are each declared two or three times (`electron/preload.ts:8-46`, `src/bridge/client.ts:5-63`, `electron/updater.ts:106-111`, `electron/tailscale.ts:27-39`, `electron/githubRepos.ts:1-9`); `compareVersions` exists in both `electron/updater.ts:48-66` and `src/lib/update.ts:9-27`. A Rust rewrite collapses these, but the wire/JSON shapes (snake_case for Tailscale peers, camelCase for GitHub repos and clients results) are what the UI code currently expects.
31. **The request union is "what the UI issues", not the whole protocol** (`src/bridge/protocol/requests.ts:3`); the authoritative list is `crates/core/src/archcar/protocol.rs`, which was outside this task's scope and not read.
32. **CSP allows only GitHub avatar hosts for remote images** (`index.html:8`); agent-authored markdown images from other hosts do not load today. A native renderer should keep that as a deliberate policy rather than fetch arbitrary URLs.

---

## 7. Cleanup while porting

Limited to the files in this note's scope (main process, preload, bridge, and the listed lib/store files). These files are mostly non-visual, so (a) and (e) are short here; the renderer components and stylesheets need their own pass. Everything is cited; nothing was run.

### 7a. Hard-coded colours, sizes, radii, durations, font values outside tokens

Visual values:
- Main window background `#191919` is a literal in main, separate from the renderer theme (`<body class="app-root lc-theme-dark">`), so a light theme still flashes dark on launch — `electron/main.ts:235`, `index.html:12`. Fix: one startup-surface token read by the window and the theme.
- Main window sizes as literals: 1280x800, min 900x600 — `electron/main.ts:231-234`.
- The pairing window is a second, untokened mini design system, and it is light while the app is dark — `electron/pairing.ts:144-160`: font `13px -apple-system, "Segoe UI", sans-serif` (`:148`), background `#f3f3f5` (`:149`), text `#1c1c1e` (`:150`), gap `12px` (`:154`), body padding `20px` (`:147`), code tile `260px` with `10px` padding, `#fff`, radius `10px` (`:156`), address font `ui-monospace, monospace` (`:158`), warning colour `#8a5a00` and `max-width: 300px` (`:159`). Window size 340x430 — `electron/main.ts:440-441`.
- Avatar size 64 hard-coded twice, with two different query spellings: `?size=64` (`electron/main.ts:756`) and `s=64` (`electron/githubRepos.ts:34`).
- Window-control glyphs are literal text characters `─` `▢` `✕` rather than icons — `src/components/WindowControls.tsx:10,13,16`.

Durations and limits scattered as magic numbers (should be one typed config module):
- RPC timeout 30s, startup 20 x 100ms, service wait 20s / 250ms — `electron/archcar.ts:21-28`.
- Event-stream retry 500ms literal inline — `electron/main.ts:385`.
- Update first check 10s, interval 6h — `electron/main.ts:907-908`.
- Login-shell PATH timeout 3000 — `electron/main.ts:66`, `electron/archcar.ts:51`. `git ls-files` timeout 3000 and 1 MiB buffer — `electron/main.ts:118`.
- `gsettings` timeout 1000 — `electron/doNotDisturb.ts:29`. Tailscale probe 900ms, status 5000ms / 8 MiB — `electron/tailscale.ts:15,134`.
- Buffer caps 64 MiB (`electron/main.ts:728`), 16 MiB (`:774`), 1 MiB (`:752`).
- List caps: file list 400 (`electron/main.ts:111,359`), repos 300 (`electron/githubRepos.ts:37`), issues/PRs 100 (`electron/main.ts:773`), probe reply 1024 bytes (`electron/tailscale.ts:125`).
- Default port 7420 (`electron/tailscale.ts:12`); socket path limit 100 (`electron/archcar.ts:205`).
- Sticky toast encoded as `ttl 0` positional argument — `src/store/update.ts:125-128`. Fix: a named `Sticky` variant.

### 7b. Ad-hoc JSON, stringly-typed data, odd formats, scattered config

Every state file and storage key seen in scope:

| Name | Shape | Owner / readers | What is odd | Typed fix |
|---|---|---|---|---|
| `<state>/clients.json` | `{ active_id?: string, clients: [{ id, label, address, token }] }` | Written by app main and core (`crates/core/src/archcar/remote.rs`); read by both — `electron/archcar.ts:395-410,507-509` | Plaintext tokens (mode 0o600 only); parsed with `JSON.parse` + `as` casts, no schema version (`:443-447`); a malformed file is silently treated as empty and then overwritten on next save (`:448-452`); non-atomic `writeFileSync`; TS reimplementation of Rust logic | Use the core crate's serde types directly (one implementation); add `version`; atomic write (temp + rename); tokens in the OS keychain with the file holding a reference |
| `<state>/remote.json` | `{ address, token }` | Mirror of the active client, written on every save, deleted when none — `electron/archcar.ts:510-519`; read by CLI, MCP, app | Derived state stored as a second source of truth; two separate non-atomic writes can leave list and mirror disagreeing; also acts as a legacy import source (`:456-467`) | Core owns it behind one function; native app never writes it directly |
| `<state>/archcar.token` | bare token text | Daemon writes; app reads as fallback for the env-pinned remote — `electron/archcar.ts:551` | Untyped text file; only trimmed | Core accessor |
| `<state>/archcar.endpoint` (Windows) | two lines: `host:port`, `token` | Daemon writes; app reads — `electron/archcar.ts:646-662` | Positional line format, split on `/\r?\n/`, host/port split on last colon with no validation of `sep` (`:664-666`) | Core's transport type; a struct `{ addr: SocketAddr, token }` |
| `<state>/archcar.sock` or hashed `archcar-<hash>.sock` | Unix socket | Daemon binds; app computes path — `electron/archcar.ts:207-246` | Path algorithm duplicated from `crates/core/src/paths.rs` and must match byte for byte | Call core's path function |
| launchd plist / systemd unit | XML / INI | Written by `archductor service install`; app scrapes `XDG_STATE_HOME`, `XDG_RUNTIME_DIR` — `electron/archcar.ts:119-157` | Line-based string scraping of XML (`<key>` on one line, `<string>` on the next) and of systemd quoting; third copy of this parser | Call core's `service_endpoint_from_unit` |
| `<state>/desktop.log` | text lines `<iso> [category] message JSON?` | App main appends — `electron/main.ts:138-172` | Unbounded, no rotation; category is a free string; renderer `ts` is sent and discarded (`:296-299`) | Structured logger with rotation and a category enum |
| Window state | — | — | Does not exist (`electron/main.ts:230-234`) | If added, a typed, versioned record owned by the app |
| `localStorage["archductor.update.dismissed.v1"]` | bare version string | Renderer — `src/store/update.ts:17,66-80` | Per-machine UI state in browser storage; unversioned payload despite `.v1` key | One typed app-prefs store |
| Other renderer keys (grep only, not in scope files) | — | `archductor.prefs.v1` (`src/store/prefs.ts:9`), `archductor.workspacePanes.v2`, `archductor.workspaceTabs.v1` (`src/lib/panePersistence.ts:21,23`), `archductor.terminalDock.expanded` (`src/pages/TerminalDock.tsx:21`) | Five keys, three naming/versioning styles, none visible to the CLI | Fold into the same typed prefs store; shapes need a separate read |
| Pairing QR payload | `{"v":1,"label","token","address"}` | App main builds; iOS app reads — `electron/pairing.ts:53` | Built with an inline `JSON.stringify`; the only versioned blob here | Shared serde struct in core |

Stringly-typed data:
- Client address is one string that encodes transport, user, host, port and remote program (`host:port` vs `ssh://[user@]host[:port][/program]`), re-parsed in four places with different rules: `parseSshAddress` (`electron/archcar.ts:296-327`), `connectRemote` last-colon split (`:630-636`), `addressHost` (`electron/tailscale.ts:59-72`), `splitHostPort` regex (`electron/pairing.ts:25-29`). Fix: `enum ClientAddress { Tcp { host, port }, Ssh { user, host, port, program } }`, parsed once.
- IPC payloads are `unknown` cast with `as never` — `electron/main.ts:310,325,343,414,418`; request type recovered by `(payload as { type?: string })?.type ?? "unknown"` (`:301-303`).
- Errors are message strings end to end; behaviour keys off substrings: updater `/signature|not signed|codesign/i` (`electron/updater.ts:45`), ssh stderr `includes("Host key verification failed")` etc. (`electron/archcar.ts:574-593`), probe marker `"archcar authentication failed"` (`electron/tailscale.ts:14`). Fix: typed error enums; keep substring matching only at the ssh/updater boundary.
- Status fields typed `string` with the real values only in comments: `render_class`, `status`, `stream_state` (`src/bridge/protocol/threads.ts:6,10-11`), `ServiceStatus.manager` (`src/bridge/protocol/responses.ts:262`), `AgentProviderSummary.tier` (`src/bridge/protocol/common.ts:89-90`), `SyncAction.kind` (`common.ts:46-47`), `ProviderUsageReport.status` (`responses.ts:318-319`), `pull_request_checks` (`src/bridge/protocol/workspace.ts:23-24`), `McpClientRegistration.client` (`responses.ts:223`), approval/permission `mode: string` (`src/bridge/protocol/requests.ts:39,68`). Fix: enums with an `Unknown(String)` arm.
- Four timestamp encodings on one protocol (epoch seconds as string, epoch seconds as number, RFC 3339, milliseconds) — `src/bridge/protocol/archductors.ts:36-38`, `responses.ts:152,310-311,357-358`, `src/bridge/protocol/chat.ts:36`.
- JSON inside JSON: `LayoutPresetRecord.layout_json` / `hidden_json` are strings — `src/bridge/protocol/common.ts:101-102`. Settings travel as raw TOML strings — `requests.ts:164`, `responses.ts:143,154`.
- Free-text blobs where structure exists: `workspace_processes.text`, `recent_commits.log`, `pull_request_readiness.text` — `responses.ts:109,117,127`.
- `responses.ts:191` imports a type from the client module inline (`import("../client").TailscalePeer`), a protocol-to-client back-reference.
- Inconsistent result shapes across IPC (throw vs `{ok:false}` vs bare value) — `electron/preload.ts:54,97,113,166,224`. Fix: one `Result<T, AppError>`.
- Renderer platform detection by `navigator.userAgent` substring — `src/lib/workspaceOpenApps.ts:20-24`, `src/App.tsx:435`. Fix: compile-time target.
- Editor registry split across two files that must agree: ids/labels in `src/lib/workspaceOpenApps.ts:27-30`, commands in `electron/main.ts:866-869`.
- Repo coordinates in three places: `electron/main.ts:44`, `electron/updater.ts:72`, `electron-builder.yml:28-29`. Service label twice: `electron/archcar.ts:30`, `electron/fileAccess.ts:11`.
- Env var names as repeated string literals — `electron/main.ts:475,495,537`, `electron/archcar.ts:208,357,361,678`.

### 7c. Inconsistent UI copy (exact strings)

Target is sentence case with Title Case only for proper nouns. In-scope strings mostly comply; the problems are mixed terms and jargon.

Different names for the same thing:
- The remote machine is called "client", "daemon", "archcar", "server", "remote" interchangeably: "no saved client ${id}" (`electron/main.ts:652`); "connected to the daemon at …" and "Settings → Clients" (`electron/archcar.ts:536`); "remote archcar address must be host:port" (`electron/archcar.ts:632`); "needs the server's token" (`electron/main.ts:599`); "remote daemon configured; use archcar workspace file listing" (`electron/main.ts:356`). Pick one user-facing noun for the thing you connect to and one for the local case.
- Local machine: "This machine" (`src/store/clients.ts:183`) vs "the local daemon" in logs (`electron/main.ts:525,648`) vs "Environment" as a fallback label (`src/store/clients.ts:182`).
- Phone feature: "Pair a phone" (`electron/main.ts:446`), "Enable phone access first." (`electron/pairing.ts:33`), "remote listener" (`:33`), "access token" (`:38`) vs "token" elsewhere.
- Update verbs: "Restart to update" / "Download" (`src/store/update.ts:62-63`), "is ready to install" (`:62`), "Update available: …" (`src/lib/update.ts:31`), "Archductor is up to date." (`:32`).
- File manager entry: "Open in Finder" / "Open in File Explorer" / "Open in File manager" (`src/lib/workspaceOpenApps.ts:22-24`) — "File Explorer" is a proper noun, "File manager" is not, so the casing is right but reads inconsistent; next to it "Open in default app" (`src/lib/openWith.ts:34`).
- Field naming in errors: "a name is required" (`electron/main.ts:684`) for a field the API calls `label`; "address and token are required" (`:492`).

Developer jargon shown to users (these error strings reach toasts via `src/store/clients.ts:106,157` and `src/lib/shellAction.ts:17,27`):
- "ARCHDUCTOR_ARCHCAR_REMOTE is set and overrides saved clients; unset it to switch here" (`electron/main.ts:638`), and two variants of the same sentence (`:499`, `:605`).
- "a host:port address needs the server's token (archductor service token)" (`electron/main.ts:599`).
- "archcar request timed out" (`electron/archcar.ts:936`); "archcar did not come up at ${endpoint}" (`:808`); "malformed archcar endpoint descriptor at …" (`:660`).
- "the archcar background service (…) is installed but did not accept connections at … Check it with `archductor service status`." (`electron/archcar.ts:193-198`) — internal binary name `archcar` plus a socket path.
- "Install it with `cargo build --workspace --release` and put target/release/archcar on PATH, or set ARCHDUCTOR_ARCHCAR_BIN to its path." (`electron/archcar.ts:838`) — build instructions in an end-user error.
- "ssh transport failed: …" with "BatchMode=yes" (`electron/archcar.ts:615,576,583`); "the `tailscale` CLI is not installed" (`electron/tailscale.ts:152`); "Tailscale is not connected on this machine (state: …)" (`:50`).
- "GitHub returned ${status}" (`electron/updater.ts:88`); "latest release has no tag" (`:92`); "unexpected response ${res.type}" (`src/store/setup.ts:26`); "invalid target" (`electron/main.ts:860`); "invalid workspace app target" (`:878`); "macOS only" (`electron/fileAccess.ts:63`); "no update is ready" (`electron/main.ts:991`).
- Generic wrappers produce "${label} failed: ${detail}" (`src/lib/shellAction.ts:17`), yielding strings like "Open in VS Code failed: spawn code ENOENT". "clients refreshed failed: …" is possible because the log label is reused as the toast subject (`src/store/clients.ts:157,200`).

Capitalization and punctuation:
- Error sentences start lowercase and have no full stop in main ("address is required", `electron/main.ts:597`; "missing notification title", `:832`) but are full sentences with capitals in pairing ("This daemon has no remote listener. Enable phone access first.", `electron/pairing.ts:33`).
- Trailing-period inconsistency within one function: "Archductor is up to date." vs "Update available: v1.2.3" vs "Current version 0.1.0" (`src/lib/update.ts:30-33`).
- "Github" casing in a comment naming a UI tab ("New workspace → Github tab", `electron/main.ts:764`) — check the actual tab label; the proper noun is "GitHub".
- Window-control tooltips are fine ("Minimize", "Maximize", "Close" — `src/components/WindowControls.tsx:9,12,15`) but "Maximize" never becomes "Restore".

### 7d. Duplicated code, god-files, dead code, TODOs

Duplicated:
- `shellPath()` + `spawnEnv()` copied verbatim, with two independent caches — `electron/main.ts:49-79` and `electron/archcar.ts:33-63`.
- State-dir resolution twice — `electron/main.ts:138-142` (`logDir`) and `electron/archcar.ts:65-69` (`stateDir`).
- Three near-identical RPC handlers (request / request-local / request-client) — `electron/main.ts:306-351`; three identical unwrap blocks in preload — `electron/preload.ts:50-81`.
- `archcar:remote-set` and `clients:add` are the same upsert-activate-verify flow — `electron/main.ts:487-518` vs `:591-621`; `archcar:remote-clear` duplicates `clients:activate(null)` — `:520-531` vs `:644-650`. The `remote*` trio can be dropped in favour of `clients*`.
- The env-pin refusal written three times with different wording — `electron/main.ts:495-501,601-607,635-640`.
- `connectRemote` and `connectWindows` share the connect-then-write-token body — `electron/archcar.ts:627-644` vs `:649-674`.
- Inline `readFile`-or-null helper defined twice plus `readServiceUnit` — `electron/archcar.ts:159-165,496-502,541-547`.
- Skip list `.git`/`target`/`node_modules` twice — `electron/main.ts:84` and `:97`.
- `normalizeVersion`/`compareVersions` twice — `electron/updater.ts:48-66`, `src/lib/update.ts:9-27`.
- `workspaceFilePath` is two different exported functions with the same name and opposite directions — `src/lib/externalLinks.ts:49` (href → relative) and `src/lib/openWith.ts:13` (relative → absolute).
- Types declared two or three times: `UpdateReady` (`electron/updater.ts:106`, `electron/preload.ts:8`, `src/bridge/client.ts:25`), `TailscalePeer` (`electron/tailscale.ts:27`, `electron/preload.ts:16`, `src/bridge/client.ts:39`), `ClientSummary`/`ClientsResult` (`electron/preload.ts:30-46`, `src/bridge/client.ts:32-63`), `GithubRepo` (`electron/githubRepos.ts:1`, `src/bridge/client.ts:5`, inline at `electron/preload.ts:102`), and the whole API surface (`electron/preload.ts:48-247` vs `src/bridge/client.ts:65-121`).
- The pause/unwind tab-restore block is copy-pasted in `activate`, `add`, `remove` — `src/store/clients.ts:224-237,245-252,259-266`.
- Whole modules are hand ports of Rust and say so: `electron/archcar.ts:9,26,29,74,96,117,172,258,275,390,427,561`, `electron/tailscale.ts:5`, `electron/fileAccess.ts:10`. The native rewrite should link the core crate and delete these, not port them a third time.

God-files:
- `electron/main.ts` (1032 lines): logging, PATH, file walking, window, 34 IPC handlers, client switching, pairing window, gh/git, updater, lifecycle — all at module scope with mutable globals (`win`, `pairingWindow`, `logStream`, `subscribing`, `streamWasUp`, `pendingUpdate`, `cancelUpdateChecks`, `cachedPath`).
- `electron/archcar.ts` (987 lines): service-unit parsing, socket paths, ssh parsing, remote config, clients file, ssh/TCP/Windows transports, daemon spawn, framing, bridge class.
- `src/bridge/protocol/requests.ts`: one 171-variant union; `responses.ts` similar. Group by domain as nested enums.

Dead or misleading:
- `electron/iconAssets.ts` (185 lines, a hand-written PNG/icns decoder) is imported by no runtime file; test-only tooling living beside runtime code.
- `notify` `id` (`electron/preload.ts:162`) and log `ts` (`:245`) are sent and ignored — `electron/main.ts:828,296`.
- `headRefName` requested, never used — `electron/main.ts:796` vs `:782-788`.
- `pathExists` returns an undeclared `remote` field — `electron/main.ts:814` vs `electron/preload.ts:113`.
- Misplaced comments: "Window controls for the custom (frameless) chrome." sits above the repo-avatar handler (`electron/main.ts:737`); two stacked doc blocks with the first orphaned (`electron/archcar.ts:421-432`, `:555-568`, `electron/fileAccess.ts:46-52`, `src/lib/openWith.ts:18-22`, `electron/preload.ts:14-15`).
- Stale comments: "backoff" (`electron/main.ts:366-367`); "install remains manual" (`electron/preload.ts:216`); "macOS build is unsigned" (`electron-builder.yml:23-25`); "can be hidden via CSS if desired" (`src/components/WindowControls.tsx:4`, it is hidden by a `Show`).
- `const previous = loadClients(); const next = loadClients();` reads the files twice to get a copy — `electron/main.ts:506-507,609-610,642-643`.
- `dialog.showOpenDialog(win ?? undefined!, …)` — non-null assertion on `undefined` to satisfy the type checker (`electron/main.ts:701`).
- `fileAccess.ts` imports `"./archcar"` without the `.js` suffix every other main file uses — `electron/fileAccess.ts:6` vs `electron/main.ts:16`.
- Latent double retry: `close` and `error` both call `onClose` (`electron/archcar.ts:979-980`).
- TODO/FIXME markers: none in the scoped files (grep). Open questions live in prose instead: TCC inheritance "UNVERIFIED" (`electron/archcar.ts:762-768`); "no daemon-side RPC for this listing yet" (`electron/main.ts:790-792`); line suffixes "the file tab has no way to honour yet" (`src/lib/externalLinks.ts:46-47`).

### 7e. Missing accessibility

Main-process and bridge files carry little UI; concrete gaps found:
- Custom window controls — `src/components/WindowControls.tsx:9-17`: buttons have `title` only, no `aria-label`; their content is the glyphs `─ ▢ ✕`, which a screen reader announces as box-drawing characters; the maximize button has no pressed/restored state (and the bridge has no maximize-state query, `electron/preload.ts:238-242`); no group role or label on the container.
- Frameless windows on Linux/Windows lose the native system menu, and no keyboard equivalent is provided in the scoped files; with no application menu defined (1.2) there is no menu bar for keyboard or assistive-tech access to app commands at all.
- Pairing window — `electron/pairing.ts:138-170`: `<html>` has no `lang`; the QR `<div class="code">` has no `role="img"`/label or text alternative; the security warning is a plain `div` (no `role="alert"`/heading); nothing is focusable, there is no Close button and no Escape handling, so it is dismissed only via the title bar (`electron/main.ts:439-455`); fixed 13px text in a non-resizable window (`electron/pairing.ts:148`, `electron/main.ts:442`).
- Notifications carry no action and are not linked to the chat they describe (`electron/main.ts:833`), so a keyboard or screen-reader user cannot get from the banner to the prompt that needs them.
- Do-not-disturb is honoured only on GNOME (`electron/doNotDisturb.ts:24`), so the turn sound ignores Focus on macOS and Windows.
- Link handling is mouse-only: `installExternalLinkHandler` listens for `click` and requires `button === 0` (`src/lib/externalLinks.ts:107-121`); keyboard activation works only because Enter on an anchor synthesises a click — a native link widget needs explicit keyboard activation and a focus ring.
- "Open in …" menu items rely on icon + label; file entries use a file-type icon with alt text "Default app" (`src/lib/openWith.ts:38-39`). The DOM context menu does set `role="menu"`/`menuitem` (`src/components/ContextMenu.tsx:123,136`); arrow-key navigation and focus return were not checked (file out of scope).
- Update prompt is a toast only (`src/store/update.ts:125-139`); whether toasts are announced via a live region was not checked (toast component out of scope). The index document sets `lang="en"` (`index.html:2`) and no other landmarks (`:12-13`).
