# Progress

## Failures Stay Visible In A Chat (2026-12-27)

- A failed turn's error stays above the composer until the next message (from
  this window, the queue or another device), an agent restart, or a dismissal.
  Before, the agent reporting ready straight after the failure cleared it.
  When the agent is still alive the banner says a new message is enough.
- An API retry is a row kind of its own (`retry_card`), shown only while
  nothing newer has arrived. Before, it stayed in the chat as an error. The
  daemon applies the rule, in the live projection and in the saved index, so
  the CLI and the phone follow it.
- Not done: the banner is kept in the window's memory, so an error in a chat
  this window has not opened is not shown there. Phone builds before this one
  do not know the new row kind and show no retry notice.

## OAuth On Top Of The Named Tokens (2026-12-26)

- Step 4 (last) of the remote-access track (design:
  `docs/superpowers/specs/2026-12-26-daemon-oauth-design.md`). The HTTP
  face carries a minimal OAuth 2.1 server for MCP clients that need the
  flow: discovery (+ `WWW-Authenticate` pointer on 401), dynamic client
  registration, PKCE-S256 authorization code, refresh with rotation. The
  human step is an authorize page where the owner pastes an existing
  token; the client's access token is minted as a named token
  (`oauth:<client>:<suffix>`) at exactly that credential's level, so
  listing, enforcement, expiry (30 d) and `token revoke` are the step-1
  machinery. Revoking it severs the refresh grant. One new dependency:
  `sha2` (PKCE).
- Not done: confidential clients, scopes beyond the inherited level,
  OIDC; desktop/iOS token-management UI is still the reported-incomplete
  surface of this track.

## Self-Hosting: Docker + Caddy Automatic HTTPS (2026-12-26)

- Step 3 of the remote-access track (design:
  `docs/superpowers/specs/2026-12-26-selfhost-docker-design.md`).
  `packaging/docker/` holds a multi-stage Dockerfile (daemon + CLI on
  debian-slim, non-root, state in three volumes) and a compose file that
  puts Caddy in front: `ARCHDUCTOR_DOMAIN=… docker compose up -d --build`
  is the whole deployment, certificates included. Guide:
  `docs/guides/self-host.md`. A new path-filtered CI lane (`Docker
  Image`) builds the image on runners and smokes the live container:
  healthz, 401 without a bearer, read token listing, 403 on a mutation,
  MCP initialize, level refusal on `send_prompt`, full-token tool call.
- Not done: image not built on this machine (CI lane is the verification,
  per the no-heavy-local-builds rule); no registry publishing; agent CLIs
  not in the base image.

## HTTP Face: /rpc, /mcp, /healthz On One Address (2026-12-26)

- Step 2 of the remote-access track (design:
  `docs/superpowers/specs/2026-12-26-daemon-http-endpoint-design.md`).
  `ARCHDUCTOR_ARCHCAR_HTTP=<addr>` makes the daemon serve HTTP: `POST
  /rpc` (bare request/response; `subscribe` streams NDJSON events), `POST
  /mcp` (one MCP JSON-RPC message per request), `GET /healthz`. Bearer
  auth against the same legacy + named tokens, levels enforced before
  dispatch; MCP tool calls enforce the bearer's level in the MCP layer on
  the request each call builds. Hand-rolled bounded HTTP/1.1, one request
  per connection; cleartext, so TLS belongs to the proxy of the
  self-hosting step.
- Not done: TLS in the daemon, `GET /mcp` SSE, HTTP clients in
  CLI/desktop/phone, `service install` flag for the listener (env only).

## Named Access Tokens With Levels (2026-12-26)

- First step of remote access without the tailnet (design:
  `docs/superpowers/specs/2026-12-26-remote-access-tokens-design.md`).
  `archductor token create|list|revoke` mints named tokens, each with an
  access level (`read` default, `manage`, `full`), optional expiry, and
  individual revocation. The daemon classifies every RPC
  (`core/src/archcar/access.rs`, default-deny name lists after a security
  review: unclassified means `full`, and a source-scan test fails when a
  new RPC is added without classifying and documenting it in
  `docs/access-levels.md`) and refuses a request above the connection's
  level before dispatch. Credential-bearing reads (settings, raw files,
  diffs, logs) and script-running lifecycle (create/archive/restore
  workspace, checkpoints) are `full`-only; responses to sub-`full`
  connections are redacted; an open subscription re-checks its credential
  between events, so revoking a token ends its live streams. Legacy
  shared token, local socket, and SSH stay full access; credentials are
  re-read per accept, so revoke applies from the next connection without
  a restart.
- Expiry now silences phones as revocation does (qa F1 on #526): a daemon
  thread sweeps the notification devices of newly-expired tokens every
  second, first at startup (tokens that expired while it was down), and a
  connection whose token died can no longer register a device.
- Not done: desktop (Rune) token-management UI — the daemon side is in,
  so Rune connections are unaffected (they use the shared token or SSH);
  UI lands with a later step. HTTPS/MCP-over-HTTP, Docker self-hosting,
  and OAuth are the next steps in the design doc.
## iOS Starts Agents, And The Desktop's New-Workspace Screen (2026-12-26)

- A task typed while creating a workspace on the phone now reaches an agent.
  Before, the phone only asked for the worktree: no chat was opened and the
  task was never sent. It now takes the desktop's steps (create, open a chat,
  start its agent, queue the first message) and lands in that chat. A message
  that could not be sent is kept as the chat's draft.
- New chat no longer shows each agent's sign-in command. That text is a
  constant of the agent registry, not a check, so it read as "not logged in"
  for agents that were. The sheet also starts the agent on the chosen model,
  and stays open with the reason when the daemon refuses.
- New workspace is the desktop's dialog: four source cards with a readiness
  pill, one agent-and-model picker, and "What will be created". Upright the
  cards are two by two; on its side, four in a row.
- Not done: the phone takes an issue or pull request by number. The daemon has
  no request that lists them. CLI and desktop are unchanged.

## iOS Portrait Shell (2026-12-26)

- The phone app is no longer landscape-only. iPhone now supports portrait in
  the app metadata and switches the shell below phone-portrait widths to one
  section at a time: the sidebar first, then the selected page, workspace, or
  Archductor chat full width with a Show sidebar control at the top.
- Landscape phone widths and iPad-sized widths keep the existing desktop-like
  split sidebar + pane layout.
- CLI and Electron desktop are unchanged; this is an iOS layout-only change.

## iOS Compact Type And Density Everywhere (2026-12-24)

- The whole phone app is drawn at the sidebar's scale: the desktop's type
  at its own 13 point base (was 15) and the desktop's Compact density (was
  Comfortable) for rows, tab strips and headings. Pane bar, pull request
  strip, chat, composer, side panels, Settings, Dashboard, History and
  Search all follow, because they all read the same two tokens. Dynamic
  Type still scales everything.
- Not done: system list rows inside Todos and Changes keep the system's
  own row height. CLI and desktop are unchanged.
- `typefaceCompactScalesItsOwnPoints` (ArchcarKitTests) re-pointed at the new
  shape: `font(_:)` now forwards to `compact(_:)` instead of duplicating its
  body, so the test asserts that routing directly (and that `font(_:)` itself
  never calls `fontFromScaledPoints` or touches `uiSize`) rather than matching
  the old duplicated source text. Same intent — compact text scaled exactly
  once — pointed at where the behavior now lives.

## iOS Sidebar: Launch Crash Fixed, Compact Density (2026-12-24)

- The phone app crashed on launch on a real iPhone (Debug build, many
  repositories): the main thread ran out of stack building the sidebar.
  The sidebar's list is now a set of small views (pages, Archductors, one
  per repository, one per workspace row) instead of one nested closure. The
  side panel's switch, the Summary sections and the Settings sections were
  split the same way.
- `make ios-device` builds and installs the Release configuration.
- The sidebar is drawn at the desktop's Compact density and type size, and
  Dashboard, Attention, History, Search and Settings are one row of glyphs.
  On an iPhone 15 Pro on its side the first repository and five of its
  workspaces show without scrolling. Settings is no longer a row at the
  foot.
- Checked: Debug build on an iPhone 15 Pro simulator against a scratch
  daemon with 15 repositories and 63 workspaces. The crash itself was not
  reproduced on the simulator, so the fix is confirmed only on the phone.
  CLI and desktop are unchanged.

## iOS Summary, Setup And Run, Settings Sections, Icons, Tab Marks (2026-12-24)

- Last step of the iOS redesign, all on the one pull request.
- Icons: the phone draws the desktop's own Lucide glyphs. The Rune exporter
  that writes the phone's theme also writes one template image per glyph
  into the app's asset catalog (`make ios-theme`), and fails when they are
  stale. A glyph the desktop does not have falls back to an SF Symbol.
- Chat tabs carry the desktop's marks: a spinner while the agent works, a
  warning dot when it is waiting on you, a quiet dot when it finished out
  of sight. Same rule as the desktop's `chat/tab.rs`.
- Summary is the first side panel: the workspace's handoff note with who
  wrote it, Refresh summary, Edit summary (Save, Draft for me, Cancel),
  then Current chat, Open work and the agent sessions working on the same
  files. Wording is the desktop's.
- Setup and Run are side panels beside Terminal, as in the desktop's dock:
  one button at a time (Run, Stop run, or Add prompt to chat when the
  script does not exist yet), the run script's output while it is live.
- Settings has the desktop's sections: General (the phone's appearance),
  Machines, Agents (Readiness, Archductor tools for agents, Skills), Usage,
  Repository behavior, Advanced (Updates, Finish interrupted work).
- Not done: Repository behavior shows each layer as the settings file it
  is saved in, not the desktop's fields. The desktop's General section is
  that computer's own and has nothing to show on a phone. Updates shows the
  version and the automatic-update switch but cannot install one. Open
  work is read-only. Checked on the simulator against a scratch daemon;
  starting and stopping a real run script, marks during a real agent turn,
  iPad, light mode and a real phone are not checked. CLI and desktop are
  unchanged.

## iOS Dashboard, History And Search (2026-12-23)

- Sixth step of the iOS redesign. The sidebar has the desktop's pages in its
  order: Dashboard, Attention, History, Search.
- Dashboard: every workspace in a column for what it is waiting on (Needs
  you, Ready, Running, Review, Archived), by the desktop's stage rule. A
  card shows the git state glyph, the title, the line diff or the state in
  words, and the desktop's badges. The columns scroll sideways.
- History: every workspace, archived ones included, most urgent stage
  first and then newest; All / Active / Archived; Restore on an archived
  row. This is the first place the phone shows archived workspaces.
- Search, in the sidebar after History: one field over pages, workspaces
  and Archductors, matched on the phone, each row with the desktop's hint
  ("Go", the repository, "Archductor"). The desktop's palette also runs
  commands and finds files; the phone's does not yet.
- Not done: the Dashboard's repository tabs, background tasks strip and
  "New workspace" button; a card's or row's "more" menu; the desktop's
  "Just now" and dated ages (the phone keeps its own relative times). CLI
  and desktop are unchanged.

## iOS Composer (2026-12-23)

- Fifth step of the iOS redesign. The chat's composer is the desktop's: one
  bordered box with the message on top and, under it, the agent and model,
  the reasoning effort and Plan on the left, and one button on the right.
  The button is Stop while a turn runs and nothing is typed, otherwise
  Send; sending during a turn queues behind it, as on the desktop (the
  phone used to offer only Stop for the whole turn).
- Placeholders are the desktop's: "Ask for a change" (without the desktop's
  "@ a file or / a command", which the phone cannot do yet) and "Describe
  what to plan".
- The "…" chat options menu is gone; its three controls are in the
  composer. An Archductor's own menu keeps its place in the bar.
- While typing on an iPhone, the pane bar and the chat tabs step aside so
  the conversation keeps some height above the keyboard.
- Not done: Fast and Ask toggles, context use, the "Waiting for you" pill,
  @ mentions and / commands, the queue's "Send now". CLI and desktop are
  unchanged.

## iOS Pull Request Strip (2026-12-23)

- Fourth step of the iOS redesign. The side panel opens with the desktop's
  pull request strip: the git state glyph, the pull request's number as a
  link, where it stands in the desktop's words, and the one button the
  desktop offers for that state (Create pull request, Push, Fix checks,
  Update branch, Review, Merge).
- As on the desktop, the button asks the agent in chat with the prompt the
  daemon writes (`get_workspace_git_action_prompt`, from the prompts in
  Settings), then shows the chat. It goes to the chat on show, or the
  workspace's first agent chat when a terminal is on show.
- Side panel tabs are in the desktop's order: Files, Changes, Checks, then
  the phone's Todos and Terminal.
- Not done: with no agent chat in the workspace the button opens the New
  chat form instead of starting a "Git control" chat itself; no check
  tally on the strip; no "Conflicts with another workspace" state; Summary
  and the Setup / Run dock are still missing; the Checks panel still has
  its own buttons that run git directly. Asking a real agent from the
  strip was not exercised. CLI and desktop are unchanged.

## iOS Workspace Pane (2026-12-23)

- Third step of the iOS redesign. An open workspace is now the desktop's
  pane: a pane bar (title, branch, the side panel toggle), then the
  workspace's chats as tabs with "New chat" at the end, then the chat on
  show. Opening a workspace lands in its newest chat instead of a list of
  chats to pick from.
- The side panel toggle ("Expand side panel" / "Collapse side panel") swaps
  the chat for Changes, Checks, Todos, Files and Terminal; a phone has no
  room for both. A draft in the composer and the place in a panel survive
  the swap.
- Plan mode, model and effort moved from the navigation bar to a menu at
  the end of the tab strip. Transfer to another machine is in the pane bar.
- Fixed on the way: the review panels' live updates never started when a
  workspace opened (the watcher began before its store existed).
- Not done: tabs carry no working / needs-answer / finished marks and
  cannot be closed from the phone; the side panel is still the old five
  panels, not the desktop's PR strip, Summary / Files / Changes / Checks and
  terminal dock; the composer is still the old one. CLI and desktop are
  unchanged.

## iOS Sidebar Shell (2026-12-23)

- Second step of the iOS redesign. The tab bar is gone: the phone now opens
  to the desktop's layout, a sidebar on the left and the open page on the
  right. An iPhone is landscape-only; an iPad turns any way.
- The sidebar is the desktop's: the machine in use (a menu of saved machines
  and "Add machine…"), Attention, Filter, Archductors, then Workspaces by
  repository with fold, counts, "New workspace" and "Add repository", and
  Settings at the bottom. A workspace row shows the desktop's git state
  glyph and colour (same eleven states, same order of precedence, read from
  the same wire fields), its title, its +/− line counts, and whether an
  agent is working or waiting on you. The sidebar hides to a narrow strip.
- "Daemons" is now "Machines" under Settings, the desktop's word.
- The pairing form's Token field is a plain field. As a secure field iOS
  offered to save the daemon token to the iCloud keychain on current iOS,
  despite the opt-out; the UI test that guards this now proves it.
- Not done: the page on the right is still the old workspace and chat
  screens inside the new shell (pane bar, chat tabs and panels are next).
  Dashboard and History have no sidebar row until their pages exist. The
  list of every chat across workspaces is removed; chats are reached
  through their workspace, as on the desktop. Icons are SF Symbols standing
  in for the desktop's Lucide set. CLI and desktop are unchanged.

## iOS Theme From The Rune Tokens (2026-12-23)

- First step of redesigning the iOS app to work like the Rune desktop app.
  `ios/ArchcarKit/.../Theme/Theme.swift` is now written from the Rune theme
  tokens (`crates/rune-desktop/src/theme`): colours by role for dark and
  light, the spacing, radius and size scales, the three densities and the
  type scale. It used to be read out of the Electron CSS bundle with a
  headless browser, which is archived.
- `make ios-theme` rewrites the file. The test that writes it
  (`theme::ios_export`) fails in the Rune lane when the file is stale, so a
  token changed for the desktop cannot leave the phone behind.
- On the phone: workspace status dots follow the theme and the mode (they
  were fixed hex values), secondary text is the desktop's lifted grey, and
  text is the desktop's type scale at a UI font size of 15, following
  Dynamic Type.
- Not done: the phone always draws the Champagne accent; it does not read
  the accent or colours saved in the desktop's Appearance settings. The
  layout is still the tab-based one; the sidebar shell is next.

## Rune Saved Layouts Managed Without Choosing Them (2026-12-23)

- Owner: "no way to manage saved layouts". The Rune layout menu already had
  everything Electron's had, but Rename and Delete only showed for the
  layout on show, so from Code a saved layout looked unmanageable.
- A layout in the Rune layout menu now has a menu of its own (right-click,
  the Menu key or Shift+F10): Rename and Delete for a saved layout, Set as
  repository default for any. Built-ins stay read-only.
- Four palette commands for the layout on show, with no default shortcut:
  Save layout as new, Rename layout, Delete layout, Set layout as repository
  default.
- Rune only, and beyond Electron on purpose (owner request). The Electron
  app and the CLI are unchanged; `archductor layout delete` and
  `layout set-default` already cover the CLI. Clearing a repository default
  is still not possible anywhere: the daemon has no request for it.
## Reinstalling The Service Keeps Its Settings (2026-12-24)

- `archductor service install` rendered the unit from the installing
  process's environment alone, so a reinstall dropped whatever that process
  did not have: on the owner's Mac the listen address the phone connects
  through, five push-notification variables, and a 65536 file limit.
- Install now reads the installed unit first (launchd plist, systemd unit,
  Windows launcher) and carries over its listen address, every environment
  variable the new unit would not otherwise set, and file limits higher than
  the default. `PATH` and the binary path are still re-derived.
- Leaving `--listen` out no longer removes the listener; `--no-listen` does.
  The Electron and Rune service cards send that when their address field is
  blank, so a blank field still means no listener there. Neither card fills
  the field from the installed address, so reinstalling from a card applies
  what the field shows.
- Not kept: directives other than those in a hand-edited unit.

## Daemon Priority Under launchd (2026-12-23)

- The owner's daemon took 10 to 23 s to answer read requests that the same
  process answers in 1 to 60 ms when it gets a core. launchd clamps a job
  with no `ProcessType` to utility priority, so the daemon (and its agents
  and `git`) only ran when nothing at default priority wanted a processor.
  The plist now asks for `Interactive`.
- Measured on the owner's Mac against a copy of the 3.6 GB database, with
  twelve default-priority spinners: the clamped daemon took up to 646 ms for
  `list_agent_providers` and 1,511 ms for `list_workspaces`; the same binary
  as an `Interactive` job took 13 ms and 85 ms.
- An installed service keeps its old plist until `archductor service install`
  runs again, which restarts the daemon. `service status` (CLI, Electron and
  Rune service cards) warns until then. A process cannot lift the clamp
  itself, so an in-place update alone does not fix it.
- Not changed: the Windows task still asks for priority 7 (below normal),
  which is unmeasured.

## Rune App Updater, Packaging and Signing, WP-29 (2026-12-22)

- WP-29 of the Rune rewrite. The Rune app updates itself from a signed
  feed: a check 10 seconds after launch and every 6 hours, a background
  download, and a "Restart to update" toast that only goes up when no agent
  or run script is live. Closing it is "not now" for that version.
  Settings > Advanced shows the state and is the way back to it.
- An update is installed only if its feed entry is signed with the release
  key compiled into the app, the feed's sequence has not gone down, the
  download matches its digest and, on macOS, the app is signed by
  Archductor's team. A refusal says which of those it was.
- Packaging is `rune bundle` through `scripts/rune-package.sh`: a signed,
  notarized app, zip and dmg on macOS; an AppImage and a deb on Linux; a
  zip and a setup program on Windows, with the daemon and CLI inside.
- `Rune Desktop Release` builds, signs and packages all three and signs the
  feed. It is started by hand and attaches to a release only when asked to;
  a `v*` tag still publishes the Electron app until the switch-over.
- `Rune Update Proof` runs the real app through an N to N+1 update on each
  system against a feed served on the runner with a throwaway key.
- Not done: the Electron app does not hand off to the Rune app by itself
  (the manual step is written down); no rpm; Linux gives a new version only
  5 seconds to draw before rolling back. The CLI and the Electron app are
  unchanged. Details and open decisions: `docs/rune/UPDATES.md`.
## Rune Settings And Hosts Parity, WP-30D (2026-12-22)

- WP-30D of the Rune rewrite: the parity sweep for settings and hosts
  (settings shell, appearance, machines and transfer, host setup) and the
  CLI flows that do the same things. The checklist, one row per PARITY.md
  Part 1 row with the tests that prove it, is
  `docs/rune/parity-checklist/settings-hosts.md`.
- Found and fixed: Settings showed "This section is not here yet" under
  Agents and Usage, and the background service, update, phone pairing,
  tools for agents, skills and readiness cards could only be reached at a
  route nothing links to. Settings now draws them under Machines, Agents,
  Usage and (the machine update card, as in Electron) Advanced, reads them when the section opens, and finds them in search.
  This supersedes the "stand-in route" and "empty hosts" notes in the
  WP-27 and WP-24 entries below.
- New tests: the cards through Settings, the app update check, General's
  choices across a restart, and that every value a Repository behavior row
  writes is one core's settings parser (the CLI's and the daemon's) accepts.
- Not done: the five manual checks in the checklist (a real phone, a real
  tailnet, the macOS privacy pane, a real service install, a screen
  reader) have not been run.
- Rune app only. The Electron app in `desktop/` and the CLI are unchanged.

## Rune Chat Rows and Cards, WP-10 (2026-12-22)

- WP-10 of the Rune rewrite, in `crates/rune-desktop` only. The chat
  timeline's stand-in rows are replaced by the real ones: the reader's
  bubble, the agent's markdown, thoughts, and one card per event with a
  verb, a target and a status said in words.
- A card with more to show opens to it: command output in the terminal's
  colours, a result as plain text in its own scrolling box, a diff as a
  fenced block whose `+` and `-` are text, a subagent's report as markdown,
  a to-do list with each item's state. A card that hands work to a subagent
  starts open and shows the subagent's rows 50 at a time.
- What the reader opened, how far back a subagent's rows go and the
  pictures fetched are kept per chat by row id, so a card scrolled away and
  back is as it was left (Electron lost this).
- Everything read out of a card's title or body is in one adapter,
  `domain/chat/card/`, with tests: verb and target, read-only commands,
  delegation, report framing, to-do lists, watch digests, file markers.
  Views match on typed values and never on a title.
- `{file.ext}` markers in a sent message are links drawn as the file name.
  Pressing one opens the file tab: an attachment at its known place, any
  other by the one file in the workspace with that name. Every other link
  goes through the app's one link policy.
- Images a row carries are fetched with `get_chat_image`: at most 2 MiB
  without asking, larger ones behind "Show image (size)". Each has a
  description and enlarges on a press.
- Not done here: the diff card is not the full diff view (no line numbers,
  no per-file folding, no word-level marks); markdown images show their
  alt text and are never fetched; a copy across more than 200 rows takes
  whole rows. Message actions (fork, copy) are WP-13.
## Rune Appearance Settings, WP-25 (2026-12-22)

- WP-25 of the Rune rewrite: the Appearance section of Settings in
  `crates/rune-desktop` (theme, accent, density, the sixteen colors, fonts
  and sizes, terminal scrollback). It reads and saves `[customization.view]`
  in the shared settings file through this computer's daemon, the same keys
  the CLI and the Electron app use, and changes only the keys that were
  edited.
- New against Electron: the app is drawn in the changes while Settings is
  open (Save keeps them, Discard or leaving puts the saved look back); a bad
  color or an out-of-range number is refused on its row; colors written as
  an inline table can be edited.
- The accent is one choice (a preset or a custom color), written to both
  `accent_color` and `colors.accent` so Electron and the CLI agree. See
  `docs/rune/CLEANUP.md`, "Appearance settings (WP-25)".
- Not here: a visual color picker (the kit's has no opacity and the app has
  no shared popover yet), and separate dark and light values per color
  (needs a settings format every surface can read).
- Rune app only. The Electron app in `desktop/` and the CLI are unchanged.

## Rune Machines, WP-26 (2026-12-22)

- Copying and moving a workspace between two daemons now lives in
  `archductor-core` (`archcar::transfer`). `archductor remote import` and
  `archductor remote transfer` call it and print what they printed before;
  the Rune app calls the same function. Its failures are typed
  (`TransferError`), so no surface matches a message prefix any more.
- Rune (`crates/rune-desktop`): the Machines section (this computer, saved
  machines, the one in use, switch, forget, the notice when the window is
  tied to one machine), the one add-machine dialog (verifies before saving,
  no token for SSH, machines found on Tailscale), and "Copy to this
  computer" and "Move to…" with a progress dialog that asks before stopping
  agents and asks where to clone a missing repository.
- A copy or move pins a wire to each machine before its first request, so
  switching machine half-way cannot redirect it.
- Stand-in until its package lands: a plain workspace list on the Machines
  page of settings carries the copy and move menu (the workspace menu takes
  it over).
- The Electron app in `desktop/` is unchanged and still runs its own
  TypeScript copy of the flow; it goes with the Electron app.

## Rune Workbench Layout, WP-08 (2026-12-22)

- WP-08 of the Rune rewrite, in `crates/rune-desktop` only; the Electron app
  and the CLI are unchanged. The workspace screen is now a workbench: a split
  tree of tab groups holding the twelve panels, drawn from a layout preset.
- Built-in layouts Code, Wide, Review and Watch; saved layouts live in the
  daemon in the format Electron writes, so either app loads the other's.
- The layout menu switches, saves, renames, deletes and sets the repository
  default. Edit mode adds split handles, drag with drop targets, keyboard
  moves, hide and add panel. Changing a built-in makes a named copy.
- Collapsing a group and switching tabs are view state and are never saved.
- The Terminal panel is the WP-18 dock; every other panel is a placeholder
  until its package lands (`workbench::registry`). The pane top bar is a
  stand-in for WP-07.
## Rune Sidebar, WP-06 (2026-12-22)

- WP-06 of the Rune rewrite: the sidebar in `crates/rune-desktop` now has the
  machine switcher, the marks on workspace and Archductor rows, context menus
  on workspace, repository and Archductor rows (rename, duplicate, archive,
  delete, remove repository, pause watch, open in an editor), confirmations
  before anything is lost, and peek cards on workspace and repository rows.
- Controls whose target is another work package (new workspace, add
  repository, splits, transfer, add machine, Archductor dialogs) are drawn and
  go through one named seam, `src/shell/sidebar/handoff.rs`, which says the
  part is not rebuilt yet.
- Rune app only. The Electron app in `desktop/` and the CLI are unchanged.
## Rune Host Setup, WP-27 (2026-12-22)

- WP-27 of the Rune rewrite: `crates/rune-desktop/src/screens/host_setup/` has
  the cards that get a machine ready and keep it that way: background service,
  daemon update, phone pairing with the code in its own window, MCP
  registration per agent, skills and the sync dialog, the readiness checks with
  the blocking setup gate and the macOS file-access steps, and provider usage.
- The cards live at a stand-in route (`Route::HostSetup`, `--scene
  host-setup`, not in the sidebar) until the settings screen (WP-24) lays them
  out. The setup gate is drawn by the shell above every screen.
- The access token is a type that cannot be printed and is never drawn as
  text. Destructive actions ask first.
- Nothing user-visible moved: the Electron app in `desktop/` is unchanged and
  the CLI is not affected. See `docs/rune/CLEANUP.md`, "Host setup (WP-27)".
## Rune Pull Request Strip and Checks Panel, WP-17 (2026-12-22)

- WP-17 of the Rune rewrite: the workspace screen in `crates/rune-desktop` now
  draws the pull request strip (state, number, check tally, and the one next
  action), the Checks panel (review decision, pull request checks, workflow
  runs) and the review button.
- The buttons ask the agent in the workspace's chat; they do not run git. The
  workspace screen runs WP-04's "Open pull request" and "Start review"
  commands; merge, push, create and refresh stay WP-04's direct commands.
- One checks summary per workspace is shared by the strip and the panel. It is
  re-read on git and inventory events, every 10 seconds while a script runs and
  every 60 otherwise, and only for the workspace on screen.
- Stand-ins until their packages land: the workspace layout (WP-08/WP-10),
  which chat is selected (WP-12), the default agent for a new chat (WP-11).
  See `screens/workspace/pull_request/seams.rs`.
- Nothing user-visible moved outside the Rune app: the Electron app in
  `desktop/` is unchanged, and no daemon or CLI behaviour changed.
## Rune Settings Shell, WP-24 (2026-12-22)

- WP-24 of the Rune rewrite: the settings screen in `crates/rune-desktop` has
  its section list, a search that finds rows and jumps to them, and three
  built sections. General: default agent and model, the two sound switches,
  shortcut rows that record keys. Repository behavior: the seventeen rows
  over the daemon's layered TOML, with where each value comes from, a clear
  button per row, prompt packs, and Save. Advanced: update check and the
  recovery check.
- Settings TOML is edited with `toml_edit` (`settings::SettingsSource`), so a
  save changes only the edited keys and keeps comments and unknown keys.
- Shortcut rows are drawn from `commands::COMMANDS` and rebind through
  `commands::keymap`. Stand-in until its package lands: the update check
  asks the daemon for the latest version; installing is WP-29. Appearance,
  Machines, Agents and Usage are empty hosts for WP-25, WP-26 and WP-27.
- Nothing user-visible moved: the Electron app in `desktop/` is unchanged,
  and no daemon or CLI behavior changed.

## Rune Workspace Panes, WP-07 (2026-12-22)

- The Rune app's workspace screen now has panes: one or two workspaces, split
  right or down, opened from the sidebar by click or drag, with a top bar per
  pane. Back and forward walk routes; pane focus changes add no history.
- Panes and the last chat per workspace are restored on launch and on a
  machine switch, once the first current inventory read is in; workspaces that
  are gone are dropped.
- Stand-ins until their packages land: the workbench and chat body (WP-08,
  WP-09), the sidebar's "open in split" menu entry (WP-06), and the pane's
  "open in" menu beyond the pull request (WP-28's `os` module).
- Rune only. The Electron app and the CLI are unchanged.

## Rune Dashboard And History, WP-21 (2026-12-22)

- The Rune app's Dashboard and History pages are built
  (`crates/rune-desktop/src/screens/dashboard`, `.../history`). The Dashboard
  is the board of workspaces with repository tabs and the background-task
  strip; History lists every workspace with an All, Active or Archived filter.
- One classifier, `domain::Stage`, says where a workspace stands: Needs you,
  Running, Review, Ready or Archived. The board's columns, the cards and
  History all use it. Electron has three that disagree. Two things read
  differently from Electron on purpose: a blocked task now puts a workspace
  under Needs you, and History shows and sorts by Needs you.
- Archive, restore, rename and delete are on a menu button beside each card
  and row (also right-click and the Menu key). Archive, delete and cancelling
  a background task ask first. An archived row in History has a Restore
  button.
- The strip follows the daemon's `background_task_updated` events and re-reads
  every 5 seconds only while a task is under way.
- Not built here: "Add repository", "New workspace" and "New background task"
  open dialogs that belong to WP-20; until it lands they show a notice. The
  workspace menu leaves out split, close, duplicate, copy and transfer, which
  belong to WP-07, WP-20 and WP-26.
- Nothing user-visible moved: the Electron app in `desktop/` is unchanged and
  the CLI is not affected.

## Rune Shared UI Kit (2026-12-22)

- WP-02 of the Rune rewrite: `crates/rune-desktop/src/ui/` now has the shared
  controls every screen uses: one menu (button and right-click), one select,
  dialog, confirm and prompt, toasts, peek card, resizable split, segmented
  control and tab strip, switch and toggle buttons, status pill, page header,
  empty state, long-running action row, the full app icon set, Material file
  icons and one relative-time formatter.
- `app.overlays` is the single owner of what is open above the page, so Escape
  closes only the top overlay and focus returns to what opened it.
- The component gallery (`--scene gallery`, route `Gallery`, not in the
  sidebar) shows and tests all of it. See `docs/rune/ARCHITECTURE.md`,
  "Drawing".
- Nothing user-visible moved: the Electron app in `desktop/` is unchanged and
  the CLI is not affected.


## Rune Desktop Commands And Keymap (2026-12-22)

- WP-04 of the Rune rewrite, in `crates/rune-desktop` only; the Electron app
  and the CLI are unchanged. One command table (`src/commands`) feeds the
  keymap, the command palette (mod+K, mod+P), the shortcut list (mod+/), the
  Alt-hold hints and the macOS menu bar.
- Shortcuts are rebindable through `commands::keymap::rebind` and saved in the
  device preferences file; a conflicting or character-typing shortcut is
  refused. The settings screen that calls it is WP-24.
- Each command says whether its shortcut fires while typing in a text field.
  Archive, merge and push ask first. "Create pull request" creates one;
  refreshing is its own command.
- A command no screen answers for yet is unavailable: the palette hides it and
  its shortcut does nothing. Screens opt in through `Screen::can_run` and
  `Screen::run_command`.
- Not built: files and chats in the palette (nothing can open them yet), theme
  commands (WP-05), and live enabling of menu-bar items.

## Rune Shared UI Kit (2026-12-22)

- WP-02 of the Rune rewrite: `crates/rune-desktop/src/ui/` now has the shared
  controls every screen uses: one menu (button and right-click), one select,
  dialog, confirm and prompt, toasts, peek card, resizable split, segmented
  control and tab strip, switch and toggle buttons, status pill, page header,
  empty state, long-running action row, the full app icon set, Material file
  icons and one relative-time formatter.
- `app.overlays` is the single owner of what is open above the page, so Escape
  closes only the top overlay and focus returns to what opened it.
- The component gallery (`--scene gallery`, route `Gallery`, not in the
  sidebar) shows and tests all of it. See `docs/rune/ARCHITECTURE.md`,
  "Drawing".
- Nothing user-visible moved: the Electron app in `desktop/` is unchanged and
  the CLI is not affected.

## Rune Updater Spike, WP-29 (2026-12-22)

- `rune-update` really installs and relaunches on macOS: a Rune window app
  signed with the Developer ID updated itself from 0.0.1 to 0.0.2 from an
  Ed25519-signed feed, and refused a wrong key, a tampered payload and another
  team's bundle. The spike's script and example app are gone; the real app
  and `scripts/rune-update-proof.sh` replaced them (see the WP-29 entry).

## Achievements Survive Deletes (2026-12-23)

- Every achievement metric was a live count over rows a workspace delete
  removes, so deleting a workspace lowered the owner's achievements. Deletes
  now add what the doomed rows contributed to `achievement_retired_totals`
  (counts add up, best-session metrics keep the highest) and
  `achievement_retired_values` (models and providers seen), in the same
  transaction; a metric reads live rows plus that tally. Covered: workspace
  delete, repository removal, checkpoint delete, summary delete and task
  delete (its summaries). `workspaces_active` stays a live count on purpose.
- The tables start empty. Rows deleted before this shipped are not recovered.
- A workspace delete now runs each metric query twice (before and after), about
  the cost of opening the achievements page twice.

## Attention And Achievements Load Time (2026-12-22)

- `list_attention` re-read and re-parsed every listed session's full
  transcript on every sweep and forked `kill -0` per stopped session; the
  daemon now memoizes per-thread transcript facts keyed on the projection
  cache's write generation, checks pids in-process, batches pending asks, and
  prewarms one sweep at startup. On the owner's 3 GB database a warm sweep went
  from ~9 s to ~25 ms; the first sweep after a daemon start still costs ~11 s,
  off the request path. A thread that is streaming is re-read whole each sweep.
- That re-read was mostly wasted: the transcript was built from the full
  projection, which redacts and pretty-prints every event's raw payload for
  the inspector, and no transcript reads it. With ten agents streaming, the
  owner's daemon took 0.7 to 2.7 s per `list_attention`. The transcript now
  uses the chat projection; see the PR for the per-thread timings. Reading a
  streaming thread's events back from SQLite on each sweep is still there.
- `get_achievements` ran a dozen full scans of `provider_events`; a covering
  `(kind, chat_thread_id)` index takes it from ~21 s to under 200 ms. Building
  the index on an existing database is a one-time ~10 s at first start.
- Reproduce with `crates/core/examples/attention_bench.rs` on a `VACUUM INTO`
  copy of the database.

## Rune Desktop Foundation (2026-12-22)

- `crates/rune-desktop` (binary `archductor-rune`) is the start of the desktop
  app's rewrite on Rune, a native Rust UI framework. The Electron app in
  `desktop/` is unchanged and keeps shipping; nothing user-visible moved.
- It is its own Cargo workspace on Rust 1.99.1, excluded from the root
  workspace, because Rune's manifests do not parse on the repository's 1.98.
  Build it with `make rune-check`, `make rune-snap` and `make rune-dev`.
- Built so far: the app architecture, theme tokens, the daemon client over
  core's `ArchcarClient`, the sidebar, a headless test harness with a fake
  daemon, and the `Rune desktop` CI lane. Every other screen is a placeholder.
- Start from `docs/rune/ARCHITECTURE.md`, `docs/rune/QUALITY.md` and
  `docs/rune/CLEANUP.md`.

## Session Stop (2026-12-01)

- Managed session stops wait for a recorded exit and report incomplete process
  tree termination in the CLI and Electron. Workspace transfer refuses an
  unconfirmed stop; the composer distinguishes stopping a session from
  interrupting a turn.
- Descendant discovery uses process snapshots, not OS-enforced containment;
  a child that escapes between snapshots may not be detected. If a stop is
  incomplete and the leader later exits, its unverified descendants are not
  durably fenced from later transfer or workspace removal. Windows uses
  forceful handle-based termination and needs runtime verification on Windows.

Current as of 2026-11-19.

The desktop GUI is now an Electron + Solid.js app (`desktop/`) that talks to the
Rust `archcar` daemon over its socket. The former in-process GTK app
(`crates/gtk-app`) was retired; sections below describing "GTK" behavior refer
to the historical surface and are being superseded by the Electron surface.

## Current State

Archductor has a usable but rough GUI-first loop for one local repository:

1. Add or clone a repository as a project.
2. Edit app Shared defaults, repository-committed settings, and Local project
   overrides.
3. Create branch, prompt, GitHub issue, GitHub PR, or Linear workspaces.
4. Run setup/run scripts, terminal commands, and Shell/Codex/Claude/Cursor
   sessions inside a workspace.
5. Review diffs, todos, local comments, sibling conflicts, GitHub PR checks,
   PR comments, review threads, deployments, and merge blockers.
6. Stage review/check/comment/readiness context into the selected agent session.
7. Create, refresh, merge, and optionally archive GitHub PRs through local
   `gh` auth.
8. Restore archived workspaces and inspect saved Linux session history.

The app is not MVP-complete. Treat it as a working prototype with real product
paths and known rough edges.

## Archductors: manager chats outside any workspace (2026-12-22)

An Archductor is one chat that belongs to no workspace and watches chosen
workspaces and chats. It is the manager session people used to run by hand
with the `archductor` CLI. Archductor threads live in a hidden home workspace,
"@archductors" (`kind = 'archductor_home'`), which every listing filters out.
Each Archductor runs in its own folder under the home. That folder holds an
`AGENTS.md`/`CLAUDE.md` with its role and targets, so any managed provider
picks them up. Claude also gets the same prompt by `--append-system-prompt`.
Its MCP server runs the `archductor` profile, which makes it a full manager:
it can read state, create, rename, archive, restore, and delete workspaces,
open, rename, archive, and reopen chats, start and stop sessions, and send
prompts. These tools use the same daemon RPCs as the CLI. The `archductor` CLI
is also on its PATH as a fallback. The daemon watches the targets and sends a
"[Archductor watch]" digest into the chat when a target finishes a turn,
stalls, errors, or asks for input. The digest steers a running Claude or Codex
turn, and goes to the head of the queue for other agents. It sends at most one
digest every 30 seconds per Archductor, and you can pause them. Deleting an
Archductor closes its chat and drops its target list; the chats it managed are
left alone. Surfaces: the desktop section above Workspaces (one Filter box
filters both lists), `archductor archductor …` in the CLI, and the iOS Chats
tab. Guide: `docs/guides/archductors.md`.

Known gaps:
- On iOS, chat chips show no state, and a row's "Needs you" for a single
  chat target uses that chat's workspace. The phone's inventory has no
  per-chat state.
- Its role prompt asks it not to push or merge pull requests unless asked;
  nothing enforces that. The daemon only fences off the hidden home
  workspace.
- Chats have no permanent delete anywhere, so an Archductor archives them
  instead.
- Chat-target chips don't show live state.

## Changes count equals the Changes list (2026-12-22)

The Changes tab badge could read "1" over a panel reading "No changes". The
badge came from `git status --short`, while the panel listed the diff against
base plus untracked files. Those disagree three ways: `git status` leaves out
changes already committed on the branch, folds an untracked directory into
one entry, and counts Archductor's own `.context/`. Now there is one
definition, `WorkspaceStore::listed_change_count`: the length of the panel's
default "All changes" list. The git facts behind the sidebar, the Changes tab
badge and `checks` all use it. While the panel is open, the badge shows the
length of the list the panel is actually showing, so in "Uncommitted" or a
commit view it follows that list. "All changes" now diffs from the merge-base
rather than the base's tip, so an advancing base no longer lists upstream's
commits as this branch's changes. Screenshots: `docs/evidence/changes-count/`.

## Git status stays fresh on its own (2026-12-21)

The Changes panel, an open diff and the PR strip used to refresh only when
remounted (clicking the tab), and the sidebar badge lagged a write by up to
~15s because the daemon re-derived every active workspace on a 15s timer —
188 git spawns a minute at 8 idle workspaces, plus an `inventory_changed`
broadcast per workspace per pass whether or not anything moved.

The daemon now watches each active worktree (`git_watch.rs`, `notify` +
`ignore`): `.gitignore`d paths are dropped, the private git dir is read
through an allowlist (`HEAD`, `index`, `*_HEAD`, `rebase-*`) so the daemon's
own index copies cannot re-trigger it, and shared refs route by branch, base
and remote. Bursts settle after 250ms quiet (1.5s cap). One refresher thread
derives, workspaces a client is reading go first on a 1s floor (5s
otherwise), and watched workspaces only re-derive on activity plus a 5-minute
safety net; unwatched ones keep the 15s timer. New event
`workspace_git_changed`; `inventory_changed` now only when facts moved. The
desktop re-reads mounted Changes/diff/checks surfaces in place on either
event and on focus; the PR strip polls at 10s only while a check or run is
running (60s otherwise, never unfocused). `ARCHDUCTOR_DISABLE_GIT_WATCH=1`
turns the watcher off. Numbers: `docs/evidence/2026-12-21-git-status-refresh.md`.

Not done: iOS ignores `workspace_git_changed` (it still gets
`inventory_changed`); check completion still has no event, hence the poll.

## Desktop chat performance (2026-12-01)

Store opens no longer repeatedly take a write lock for an already-complete
timeline backfill. Desktop projections fetch the newest rows, expand on demand,
and refresh open chats after focus or event-stream reconnect. The CLI supports
the same projection window with `--limit`. Chat responses skip redacting raw
payloads they do not expose and only convert retained rows to the wire format.
Inventory resolves repository remote URLs concurrently in bounded batches.
Exact timeline totals and merge rules still require scanning and projecting the
whole history, so very large cold chats remain slower than their visible window.

## One ranked list of what needs you, across every project (2026-11-19)

You can now see which workspace wants you without opening each one. The
**Attention** page (a top-level desktop page, an iOS tab, and `archductor
archcar attention [--json]`) is a single queue across every project and
workspace on the daemon, ranked: agent asked, session failed or stalled, task
finished (24h window), checks failed, open pull requests, diff ready, idle. The
order is total and stable, archived workspaces contribute nothing, and an empty
queue prints `Nothing needs you`. The new `ListAttention` RPC is read-only and
derived in core (`attention.rs`) from the status report and background tasks.

A new agent state, `stalled`, means alive and mid-turn with no progress for 600
seconds. It is suspected stuck, not proven: a long silent tool such as a
15-minute build trips it. It is only reported when the daemon probed the agent,
never on the recorded-PID fallback. `STATUS_SCHEMA_VERSION` went from 1 to 2
because of the new variant, so `archductor status --json` consumers must handle
`stalled`.

Desktop fetches only while the page is open, with a 2 second trailing debounce
over seven daemon event types, a Refresh button, a ticking "as of" line, and
rows that do not navigate when their workspace is unknown.

Known limits: the queue is daemon-local (not every host). iOS loads on
appearance, daemon change and pull-to-refresh but does not refresh on daemon
events, a deliberate parity gap because the RPC is expensive. Cost grows with
active workspaces (git subprocesses per workspace); 30 workspaces on a heavily
loaded machine took 10-14s per call. Nothing orchestrates yet: this is the
watching half of `docs/superpowers/specs/2026-11-19-orchestrator-first-class-design.md`,
and the orchestrator agent is a later plan.

## Chat rows say who spoke and what happened (2026-11-19)

A blocking hook no longer reads as the person talking. Claude delivers hook
feedback (a Stop hook that refuses to end the turn) as a synthetic `type:
"user"` record, so the chat credited its demand to the human and the next agent
read an instruction nobody gave. Core now projects it onto its own
`hook_feedback_card`, titled by the event ("Stop hook"), rendered on both
surfaces; the existing hook lifecycle chatter is untouched.

Tool rows name the tool once, with the verb it performed. The desktop prefixed a
per-class verb onto a provider title that already led with the tool's name, so
rows read "Ran Bash …", "Read Edit …" and — saying the opposite of what
happened — "Read Write …". The tool now supplies the verb (Ran/Read/Wrote/
Edited/Searched), the name drops out of the chip, a file chip is the file name
rather than an absolute path, and claude's `Bash sed -n …` reaches the
read-only check that codex's commands already did.

A file call's card shows the change, not its arguments. Streamed tool input
arrives as JSON fragments, so a finished Write card's body was
`{"file_path": …, "content": …}` on one escaped line; it is now the written
text, an Edit is a two-sided `-`/`+` diff, and a read's arguments (the path the
title already shows) are dropped. A tool result and a mid-stream body are left
as they come.

`set_workspace_context` renaming the workspace no longer locks the session out
of it. The MCP session guard compared the caller's workspace argument to the
workspace's *current* name, so the name the session was handed at spawn stopped
working the moment an agent renamed it — and the refusal could not teach the new
name. A supplied name the daemon no longer has is now taken as this session's
own; a name that still belongs to another live workspace is still refused, and
with the daemon silent only the exact name passes.

## Tailscale daemon discovery (2026-11-17)

Daemons on this machine's tailnet are suggested as clients. `archductor remote
discover [--json] [--port N]` (core `archcar::tailscale`) and the desktop
(`electron/tailscale.ts`, a mirror with the same fixture tests) read `tailscale
status --json`, skip offline and mobile peers, and suggest a peer that
advertises Tailscale SSH (`ssh://host`, no token, preferred) or whose archcar
listener answers a deliberately wrong token with archcar's fixed rejection
(`host:7420`, needs the token). The client switcher lists unsaved peers as
"Connect <host> (Tailscale)"; SSH ones connect in one click, TCP ones open Add
client prefilled. Add client also lists them, and now accepts token-less
`ssh://` addresses (main used to demand a token, so the desktop could not add
an SSH client at all). Connected peers are ordinary saved clients, so the
existing Transfer to … / `remote transfer` flow covers moving work between
them.

Round trips now restore. Moving a workspace back to a daemon it came from used
to refuse, because the archived original there still holds the branch, and the
advice ("restore it there") had no remote CLI verb. CLI, desktop, and phone
transfer now send `RestoreWorkspace` to the target and re-run adoption. The
restored copy's chats are stale (the conversation as it left), so they are
closed and the current conversation is seeded into a fresh chat through a new
`SeedChatThread` RPC; adopting the stale chat would drop what was said since,
and its old handover would suppress this leg's (found by Greptile on #267). The
leg's chat is found by content (the live chat whose seeded rows equal this
transcript), not by "this pass restored", so a return trip interrupted after
its restore still carries the current conversation on retry; an adopted target
with none of the conversation now gets it seeded instead of a refusal. If that copy is
not at the pushed commit, it still refuses, now saying it was restored. There
is no fast-forward RPC yet, so a workspace that returns *with new commits*
still needs a manual pull on the target.

The phone has both too. A new read-only daemon RPC,
`discover_tailscale_peers`, runs the same core discovery on the daemon's host
(the phone cannot run `tailscale`), and More → On your tailnet offers unsaved
listener peers for pairing with the address prefilled. Workspace transfer is a
Swift port of the desktop orchestration (`ArchcarKit/Transfer`), run from the
phone against two `DaemonSession`s over a raw-JSON request path, with a
Transfer menu on the workspace screen and a "stop it and transfer" retry for
live agents.

Live (2026-11-17, perceo-control Linux 0.14.17 and a MacBook 0.13.8, both
Tailscale SSH): discovery found both and preferred `ssh://`; `remote connect`
verified both with no token; the CLI moved a scratch workspace between them
both ways. The phone's Swift transfer code, run on the Mac over TCP + token as
the app does, moved one perceo-control → MacBook (7.3 s) → back (3.6 s), the
return restoring the archived original on its own. A daemon built from this
branch answered `discover_tailscale_peers` with perceo-control's phone address.

Checks (run on the MacBook, since the Linux dev box has no Rust/pnpm): cargo fmt
and clippy on the touched crates clean; Rust 6 discovery tests, 293 archcar,
and the CLI suites including 15 transfer integration tests (one updated from
"refuses" to "restores") pass; desktop typecheck, 1156 tests, and production
build pass; ArchcarKit's 10 new Swift tests pass and the iOS app builds for the
simulator. Not done: an interactive Electron or on-device iPhone run, and the
fast-forward RPC for a workspace that returns with new commits.

## Provider usage in Settings (2026-11-05)

**Settings → Usage** shows how much plan quota is left for each provider signed
in on the daemon's machine, one bar per limit window, and `archductor archcar
usage` prints the same snapshot (`--refresh` skips the cache).

Each provider CLI knows its own quota but will not print it non-interactively,
so `crates/core/src/provider_usage.rs` reads the credentials that CLI already
stored and calls the provider's own account endpoint, the way the CLI's own
`/usage` does:

- Claude Code — OAuth token (macOS keychain, else `~/.claude/.credentials.json`)
  against `api.anthropic.com/api/oauth/usage`. `ANTHROPIC_API_KEY` alone reports
  no plan quota. The keychain lookup stops after 12 seconds, and passing that
  is an error for Claude only.
- Codex — `~/.codex/auth.json`; ChatGPT sign-ins report their rolling windows,
  an API-key sign-in (stored, or `OPENAI_API_KEY`/`OPENAI_API_TOKEN`) reports
  that it has no plan quota instead.
- Devin — `credentials.toml` against the Connect `GetUserStatus` RPC. That
  server parses the client version as semver and answers 500 otherwise.

Probes run in parallel behind a 60-second daemon-side cache, with secrets passed
to `curl` through a stdin config so they never reach argv. A provider that
cannot answer reports a status and a reason rather than an empty bar. Concurrent
cache misses share one collection; `--refresh` always starts its own, and a
slower older collection never replaces a newer snapshot. A failed request shows
in the pane with a retry, keeping any bars already drawn.

## Workspace tabs and splits (2026-10-31)

Opened workspaces stay open as browser-style tabs above the workspace view, and
a tab can be split right or down into a second pane (never more than two), so
two workspaces' chats are on screen at once. The focused pane's active tab is
the selected workspace, so the sidebar, shortcuts, and actions keep their old
meaning; window-wide shortcuts reach only the focused pane. Each workspace
remembers its last chat, and each chat its unsent draft. Tabs, split, focus,
and chat memory survive a restart, stored per daemon in renderer localStorage
and validated against the live inventory on restore (a workspace deleted while
the app was closed stays gone); switching daemons swaps to that daemon's own
saved tabs. In a split the inspector follows focus: the unfocused pane renders
only the leaf holding the chat panel (a plain chat column), the focused pane
keeps the full shared layout, and a side-by-side split gives the focused pane
the larger share since it carries the inspector. Layout editing still assumes
one full workbench on screen, so edit mode in a split is rough. Not yet:
per-tab layout or scroll, drafts surviving a restart, and a CLI way to open a
tab or split. The CLI has no channel into the desktop view today, so that
needs a new daemon broadcast first.

## Complete appearance customization (2026-10-31)

Settings now has a dedicated Appearance section backed by app-shared
`customization.view` settings rather than renderer-local theme state. It edits
system/dark/light mode, density, all 16 supported semantic colors, UI/code/
terminal font families and sizes, and terminal scrollback. Saved values apply
immediately, survive restart, and are visible and editable through `archductor
archcar settings`, `settings-source`, and `save-settings`.

One typed renderer projection owns CSS classes, CSS variables, and xterm
options. The command palette's theme/accent actions use the same durable save
path. Old localStorage theme/accent/density values are read only as startup
fallback and removed on the next preferences write. Core validates color keys,
hex syntax, non-empty font values, 9-32 pixel font sizes, and 100-100,000 line
terminal scrollback. The editor fails closed if its editable source cannot be
loaded, reset controls remove overrides cleanly, and daemon saves preserve
comments and unknown future TOML keys.

Remaining visual-system debt: many historical component rules still contain
literal colors. The supported customization contract now covers the semantic
tokens, but converting every historical literal is separate cleanup.

## Turn-finished sound (2026-10-19)

The desktop app chimes when a chat stops generating, in any chat, viewed or
not. Stopped means the main agent is idle and no subagent is running: a running
nested transcript, or a running background card the daemon marks
`background_agent`. The Claude adapter now keeps `task_type` and stores agent
tasks under the provider subtype `background_task:agent`, so a backgrounded
agent holds the chime while a backgrounded shell command does not. Records
stored before this change read as commands.

One busy selector feeds a per-chat falling-edge detector. Busy is recorded from
every successful pull, and finished is judged only on a settled pull where both
the snapshot and the projection came back. The detector resets when the active
daemon changes. Settings → General → Sounds holds the on/off toggle (default
on) and an opt-in "quiet for the chat on screen" toggle. Both are checked again
after the do-not-disturb lookup. Do-not-disturb is honoured on GNOME only;
macOS Focus and Windows Focus Assist have no public API. The CLI has no
equivalent: it has no long-lived command that watches turns finish.

## Archive hides, delete removes (2026-09-30)

**Archive** now only hides a workspace from the sidebar: record, chats, branch,
and worktree stay (only the repository's `archive` script runs), and it lives
in History and the dashboard's Archived column until restored.
`--remove-worktree` is retired (ignored with a warning; the wire flag is
refused). **Delete** removes the worktree from disk — dirty or locked trees are
force-removed and the discarded-change count is printed — then drops the record,
and errors if the directory survives. The row reads `deleting` while files go,
so a failed record drop never leaves it claiming a worktree that is gone. It
stops the workspace's sessions first (a killed Claude session never restarts)
and refuses, naming pids, while any other process works inside the tree. The
local branch goes with it by default (`--keep-branch`, or `delete_branch: false`
on the wire, keeps it); the desktop app no longer asks. The daemon answers as
soon as the row is marked `deleting` — which hides it from every listing — and
runs the session stop, worktree removal, and branch delete on a worker, so a
multi-gigabyte worktree no longer holds the UI. A delete that removes nothing
puts the row back. On the wire, `delete_workspace` removes files only with
`remove_worktree: true`; older clients' record-only deletes stay safe.

The "removed" worktrees that came back were recreated by agents archive never
stopped — the stale-PID bug fixed in the section below.

## Reading the board from the CLI (2026-09-30)

`archductor chat <ws>` prints a chat as turns (requests, prose, one line per
tool call with a clipped result, errors and prompts called out) from the same
projection the desktop timeline uses, with `--json` JSON Lines. `archductor
status [ws] --json` reports each agent's liveness (asked of the daemon, PID as a
fallback), last activity, idle time, current tool, state (`working`,
`awaiting_input`, `finished`, `failed`, `stopped`), and any PR it opened. Plain
`status` no longer shows the run script's "stopped" where the agent's state
belongs. `session send` to a busy agent queues the message for the next turn
boundary instead of timing out.

Root cause of the wrong liveness: a Claude transport restart (permission-mode
or model change) spawned a new process but left the old PID on the session row,
so PID checks read live agents as dead, and stop/archive killed nothing while
the real child kept running. The restart now records the new PID.

## Branch prefixes and Full Disk Access (2026-09-30)

A workspace created without a branch now gets the bare codename (`helix`) as
its branch; the configured prefix is applied only when the agent renames it on
the first message (`team/billing-fix`). The rename still recognises older
`prefix/codename` branches. Previously the codename branch carried the prefix,
and a prefix typed as `name/` built `name//helix`, which git refused at
`worktree add` after the workspace row was already inserted. Prefixes are now
trimmed of slashes, and branch validation follows git's ref rules, so a bad name
fails before anything is created.

macOS has no API that prompts for Full Disk Access. The daemon's probe now
attempts a read of the TCC database when a folder is denied, which lists
`archcar` in the pane (toggle off). The desktop card is one "Allow access"
button that opens the pane and restarts the daemon when the window regains
focus. The CLI still prints the grant instructions; it gains the pane listing
through the same probe. Not yet smoke-tested on a Mac.

## Agent activity in the chat (2026-09-30)

Claude's stream-json carries more than the chat showed. Now surfaced, in core,
the desktop, and `archcar chat-projection`:

- **Tool output**: array-shaped results (Agent reports, MCP tools) fill their
  card instead of leaving the call's input; `is_error` fails the card; a tool
  card reads running until its result arrives.
- **Background tasks**: `system/task_*` records for backgrounded commands and
  agents project to a background card with progress, summary, output file, and
  final status. It keeps running in the desktop after the turn ends while the
  session lives. Foreground tasks stay folded into their tool card.
- **Subagents**: records tagged `parent_tool_use_id` become subagent rows (no
  more subagent prompts as user bubbles or reports as main answers). The daemon
  sends `parent_id`; the desktop nests them in the Agent card and the CLI
  indents them. `chat-projection --full` prints bodies untruncated.
- **TodoWrite** cards show the checklist (fixture-tested only; Claude 2.1.283
  `-p` does not offer TodoWrite).

Stored events keep the classification they were parsed with, so chats from
before this change still show old background records as hidden status rows.
Not done: Codex plan updates / collab agents, ACP plans, the iOS client
(decodes but ignores `parent_id`), and synthetic user records such as Stop-hook
feedback still rendering as user bubbles.

## PR checks status (2026-09-30)

The PR bar and sidebar said "Checks unknown" (with a question-mark glyph) for
PRs GitHub had checks for. The desktop preferred the local check script's
process state (`exited`) over the GitHub rollup, a PR discovered by branch was
recorded without its checks, and checks only synced at turn ends. Each PR now
stores per-outcome counts; desktop and CLI show "Checks failing · 19/20 passed,
1 failed"; the PR bar re-reads GitHub every minute while the PR is open; skipped
jobs no longer turn a green rollup unknown; no-checks PRs get a muted PR glyph.

## Remote takeover and daemon updates (2026-09-29)

**Taking over a workspace from another machine** (`remote import`, the app's
"Copy to this machine") created the local branch fresh from the base ref, so it
brought the chat across and none of the commits. The client now refuses a
source with uncommitted changes, pushes the source branch, and the local daemon
starts the worktree at the fetched tip, keeping the source's diff base.
Repository matching falls back to a unique host-less `owner/repo` path, so an
`~/.ssh/config` Host alias on one machine matches https on another. The app's
copy carries the latest chat under its original provider, and asks for a clone
folder on a first copy.

**Daemons update themselves** (`GetUpdateStatus` / `ApplyUpdate` /
`SetAutoUpdate`, `archductor remote update [CLIENT|--all]`, Settings → Advanced
→ Updates). A tarball install downloads, verifies against `SHA256SUMS`, and
swaps its binaries; every channel restarts onto a newer binary already on disk
(package manager, desktop app); the service manager brings the new process up.
Refused while an agent is mid-turn unless forced; opt-in auto-update applies
when idle. Daemons older than this need one manual update.

## iOS client, phase 0 (2026-09-20)

`ios/` holds a native SwiftUI client for archcar. P0 is in: pair with a daemon
by QR or by hand, and see that daemon's workspaces live.

- `ios/ArchcarKit` (SwiftPM) carries transport, protocol, pairing, and stores.
  It builds for macOS too, so `make ios-test` runs the logic suite on the host
  in under a second — including four tests that boot a real `archcar` over TCP.
- Two connection shapes, because that is what the daemon does: every request is
  its own short-lived connection (`handle_connection` reads one line, answers,
  closes), and only `Subscribe` holds a socket open for events.
- Status vocabulary is ported field-for-field from
  `desktop/src/lib/workspaceStatus.ts`, so a workspace cannot read Running on
  one surface and Blocked on another.
- Design tokens are generated from the desktop's *computed* CSS bundle by
  `ios/tools/generate-theme.mjs` (`make ios-theme`), not transcribed by hand.
- The desktop gained a "Pair a phone" QR in Settings → Clients. No new daemon
  RPC: `GetRemoteAccess`, `GetServiceStatus`, and `InstallService` covered it.

The transport is a shared bearer token in cleartext, by decision: it is only
safe on Tailscale, WireGuard, or a trusted LAN. See
`docs/guides/phone-access.md`. The pairing screen makes a non-loopback daemon
ask for explicit acknowledgement, and the token field opts out of iOS password
AutoFill so it is never offered to iCloud Keychain.

## iOS client, phase 1 (2026-09-21)

Chat works from the phone. Drill into a workspace, create or open a chat, watch
the projected timeline, queue turns, interrupt a running one, and answer what
an agent is blocked on.

- `ChatStore` mirrors `WorkspacesStore`: events say what changed, projections
  are refetched, and events for other threads are dropped rather than
  refetched — on a phone only one conversation is on screen.
- Timeline rows follow core's render classes: user and assistant bubbles, and
  a collapsed card for everything else (command, diff, reasoning, …) with a
  fallback so a class core adds later still renders.
- Provider interactions — permission prompts, question batches, plan approvals
  — share one screen, including "approve for this session", which on a phone is
  the difference between one tap and twenty.
- The Chats tab lists every chat on the daemon with the ones needing a human
  first, built from the inventory snapshot so it costs no extra round trips.

Verified against a live daemon *and* a real agent: a UI test types a turn on
the simulator, an authenticated Claude session answers, and the reply lands in
the transcript. Pointing the app at a real provider is what caught three bugs
no mock could:

- `ensure_chat_thread_session` answers `session_spawn_queued` when the spawn is
  asynchronous — the normal case for a cold provider. The store treated that as
  a failure and dropped the turn.
- Assistant replies carry an `<archductor_metadata>` block that core keeps in
  the projection body and each surface strips at render time.
- The timeline is a strict allowlist (`isRenderableClass`): hook cards — six of
  them at Claude startup — are dropped, and assistant prose renders only once
  finalized.

The lesson generalises: the mock agreed with whatever the client assumed, so
the protocol tests that matter are the ones against the daemon and a provider.

## iOS client, phases 2-4 (2026-09-21)

The phone now covers the desktop's main loop.

- **Repositories and workspaces**: the list is grouped by repository, with
  add/clone, create (task, branch, issue, PR), archive, and restore. A
  workspace whose repository is missing gets its own section instead of
  vanishing.
- **Review**: changed files with a scope picker, a coloured unified diff,
  checks and CI runs, todos, commit, push, and pull request create/merge using
  the daemon's own drafted title and body.
- **Files**: browse the tree (derived on the phone from one flat list), read
  and edit, save back.
- **Terminal**: the daemon's rendered VT100 screen plus a `^C` button, since a
  phone keyboard has no control key.
- **Model and effort pickers** mirror `desktop/src/lib/models.ts`, with a test
  that reads that file so the tables cannot drift. The chat provider list comes
  from `list_agent_providers`.

Bugs the live daemon and a real agent caught, all of which a mock had agreed
with:

- `WorkspaceChangeScope` is externally tagged, not `{"type": …}`. A request
  that fails to deserialize gets no response at all — the daemon closes the
  connection — which the client had been reporting as an auth failure.
- `DaemonSession` handed every observer the same `AsyncStream`, which splits
  events between consumers rather than broadcasting them.
- `spawn_session` answers `session_spawn_queued` with no id, so the shell is
  resolved from the processes report rather than by racing the event stream.

Not done: permission-mode control (the desktop exposes none either, and the
valid values are per provider), composer attachments and `@`-mentions,
background tasks, checkpoints, settings editing, and APNs push with TestFlight
signing (P5 in the spec). The bundle id is `ai.perceo.archductor.ios`, distinct
from the Electron app's, because one Apple account cannot hold the same App ID
for two platforms.

## iOS client, connection and look (2026-09-23)

Debugged against the real phone over Tailscale. The reported "it will not
connect" was a stale build: the daemon, the token, the saved address, and the
pairing all checked out, and a freshly installed build connected on launch.
Four real defects turned up while proving that, and all four are fixed.

- `WorkspacesStore.observe` refetched the whole inventory per invalidating
  event. One agent turn emits a spawn, a start, a ready, interactions and a
  completion, so a busy daemon meant several full snapshots a second — each its
  own TCP connection over a VPN. Refreshes now coalesce behind a 250ms quiet
  window, with events landing mid-refetch earning exactly one more.
- The app emitted no `os_log` at all, so a failure on a phone was
  undiagnosable, and every one of them surfaced as "Are you on the right
  network?". There is now an `ArchcarLog` facade (no token ever reaches it) and
  `connectionReason` turns `ECONNREFUSED` / `EHOSTUNREACH` / `ETIMEDOUT` into
  the three different things they actually mean.
- A failed `get_workspace_changes` rendered as "No changes" — a wrong statement
  about someone's tree. `ReviewStore` now tracks `changesError` separately from
  an empty list, and the panel offers a retry.
- `ios/build` was untracked rather than ignored, so every local `xcodebuild`
  run put thousands of artifacts into `git status` — 7091 entries in the
  workspace's own change list, which is what pushed the daemon into the error
  above.

The look was the other half. The generated palette existed, was tested, and was
read by zero of the thirteen views, so the app rendered as stock light-mode
SwiftUI. It now runs on the desktop's tokens throughout: near-black surfaces,
hairline edges, the gold accent spent on selection and the one primary action
per screen, mono for branches and paths, and the desktop's density. Appearance
is an app preference defaulting to dark, matching `prefsStore`, because
following the phone's light mode is not the same product. The Review *tab* was
a placeholder promising panels that already live inside a workspace, so it is
gone and the tab bar is three.

`VisualTourUITests` screenshots every screen against a live daemon; a look
cannot be asserted, so it is reviewed. Signing moved to the paid team, whose
profile runs to 2027 instead of expiring after a week.

## App auto-update (2026-09-21)

The packaged desktop app now checks for a newer release on launch and every six
hours, and offers it as a sticky toast — but only once every agent session and
run script has stopped. Restarting under a running agent is the one thing the
prompt must not cause.

- `desktop/electron/updater.ts` holds the policy. Windows nsis, Linux
  AppImage, and (since 2026-09-21) macOS install in place (`mode: "install"`,
  electron-updater, background download, `quitAndInstall`). deb/rpm belong to
  the package manager and get `mode: "open"`: same prompt, opens the release
  page.
- macOS release builds are Developer ID-signed, hardened-runtime, and
  notarized (see the signing section below); a self-built unsigned bundle
  trips Squirrel's signature check at runtime and main.ts demotes just that
  machine to `open` (`shouldFallBackToOpen`).
- `electron-builder.yml` gained a `publish` block so the build *generates*
  `latest*.yml` + blockmaps and bakes `app-update.yml` in; the release workflow
  uploads them. CI still packages with `--publish never`.
- The idle gate reads the workspace inventory, and an *unloaded* inventory is
  not idle — an empty store looked exactly like a quiet machine and raced the
  toast in ahead of a running agent (caught in the fake-bridge UI smoke, fixed
  with `workspacesStore.loaded()`).
- CLI parity: `crates/core/src/update_check.rs`. The daemon refreshes a cache
  every six hours (`gh api`, falling back to `curl`); the CLI only reads it and
  prints one line to stderr. `ARCHDUCTOR_NO_UPDATE_NOTICE=1` silences it.
- Crate versions are not bumped per release, so the release workflows now stamp
  `ARCHDUCTOR_RELEASE_VERSION` from the tag. That is also what `archductor
  --version` reports now; unstamped dev builds neither nag nor poll GitHub.

Not verified locally: the generated `latest.yml` / `latest-linux.yml`, which
need a Windows or Linux packaging run (no Docker or wine on this machine). The
config is by inspection; CI is the first real check.

## Archductor UX Strategy Alignment (2026-08-12)

`docs/2026-08-12-archductor-ux-backend-strategy.md` defines the product shape:
"Conductor feel, Archductor reach". These pieces of it now exist end to end
(core -> archcar -> CLI -> Electron):

- **Workspace intelligence objects** (`crates/core/src/workspace_intel.rs`):
  tasks, operational summaries (workspace/session/task/review/handoff scopes),
  branch-local context attachments, per-session diff contributions, and
  advisory session-overlap warnings. New tables: `tasks`, `summaries`,
  `context_attachments`, plus `chat_threads.task_id`/`intended_areas`.
- **Summary drafting**: `draft_workspace_summary` (goal, files touched,
  sessions, checks, blockers, next actions) and `draft_session_summary`
  (handoff notes per agent). This is the standalone-context quality bar when no
  external memory service is connected.
- **Per-agent diffs**: session contributions read touched files from both TUI
  chat events and managed-session `diff_file_change` provider events, and mark
  which of those files still differ in the branch.
- **PR handoff**: `draft_pull_request` builds a title/body from the summary,
  tasks, agent contributions, check evidence, and risks; `create_pull_request`
  is now reachable over archcar/CLI (previously core-only).
- **Modular workspace layouts** replace the fixed right-panel shell. Code is
  the immutable compatibility layout; Wide, Review, and Watch are opt-in
  built-ins. Chat, Summary, Files, Changes, Checks, Todos, Checkpoints,
  Processes, Timeline, Context, the PR strip, and Terminal are registered
  panels that can move only to valid regions. Editing a built-in forks it once.
  Custom preset definitions live in archcar; active choice and region geometry
  remain device-local.
- **Left rail indicators**: active agent count, blocked-task and open-task
  chips, and PR state per workspace row; `blocked` is a new status kind that
  outranks running/review in the status dot.
- **Background development tasks** (`crates/core/src/background_tasks.rs`):
  start from CLI/API -> archductor creates the workspace, opens a chat thread,
  spawns the managed agent, and queues the prompt; an archcar supervisor thread
  ticks every 10s and advances the task through checks -> summary -> optional
  commit/push/PR -> ready for review. Agent liveness comes from live session
  runtime state (a managed session's process stays alive between turns).
  Providers are restricted to codex/claude; a shell has no idle signal.

Reach, added 2026-08-13:

- **Remote access**: archcar can bind a TCP listener guarded by a shared token
  (`crates/core/src/archcar/remote.rs`). It is opt-in via
  `ARCHDUCTOR_ARCHCAR_LISTEN`, a bare port means loopback, and non-loopback
  binds log a warning. Every connection must send the token as its first line;
  a bad token gets a normal protocol error, not a decode failure. Clients point
  at it with `ARCHDUCTOR_ARCHCAR_REMOTE` + `ARCHDUCTOR_ARCHCAR_TOKEN`.
- **MCP server**: `archductor mcp serve` speaks MCP (2025-06-18) over stdio and
  maps 24 tools onto archcar requests — workspaces, tasks, sessions, prompts,
  summaries, context, changes/diffs, checks, review status, PR draft/create, and
  background tasks. No presentation state, per the strategy's non-goal.
  `--read-only` hides every mutating tool. Because the tools are archcar
  requests, an MCP client can drive a remote daemon by setting the two remote
  environment variables.
- **Native background service**: `archductor mcp setup` (or the desktop
  Settings card) installs and starts a per-user launchd agent on macOS or a
  systemd user unit on Linux (`crates/core/src/service.rs`), ensures the access
  token exists, and prints the MCP client configuration.
  `archductor service install|uninstall|status|token` manage it directly, and
  archcar exposes the same operations as RPCs so the app can do it.

Strategy gap closure, added 2026-08-14 (core -> archcar -> CLI -> Electron for
each):

- **Task model completed against the strategy doc**: tasks now carry a human
  `owner` (distinct from `owner_session_id`), `review_notes`, and a computed
  `linked_session_ids` list from `chat_threads.task_id`. CLI
  `update-task --owner/--review-notes`, MCP `update_task`, and desktop
  owner/review-notes prompts on the Tasks panel.
- **Session model first-class fields**: `chat_threads.model` is a real column
  (derived from harness metadata on create/update, surfaced on threads and
  contributions), and per-session command/check/run history is exposed as
  `list_session_runs` (CLI `archcar session-runs`, MCP `session_runs`, a
  "Show runs" toggle per contribution in the Summary tab).
- **Durable diff contributions**: `diff_contributions` table stores per-session
  files, still-present files, a written patch under
  `.context/archductor/contributions/`, the commands the daemon ran, and
  caller-supplied risks/blockers (`snapshot_diff_contribution` /
  `list_diff_contributions`; CLI `snapshot-contribution`/`diff-contributions`;
  MCP tools; desktop "Snapshot diff" per contribution). Stored risks/blockers
  feed the PR draft's Risks section.
- **Checkpoint compare**: `checkpoint_compare` diffs a checkpoint against the
  current working tree (truncated at 64 KiB), reachable as archcar
  `compare_checkpoint`, CLI `archductor checkpoint compare` and
  `archcar checkpoint-diff`, and a Compare button per checkpoint row in the
  desktop Checkpoints tab.
- **Multi-agent background tasks**: `StartBackgroundTask.extra_agents` runs
  one or more managed agents in the same background workspace, each with its
  own session and prompt (defaulting to the task prompt). CLI
  `--agent provider[=prompt]` (repeatable), MCP `extra_agents`, desktop
  "Extra agents" field in the background-task dialog. All sessions are linked
  to the workspace task, so per-agent provenance still works.
- **Notify when ready**: every background-task advance broadcasts a
  `background_task_updated` archcar event; the desktop shows an OS
  notification when a task reaches `ready`/`failed`.
- **Stable API documentation**: `docs/api.md` documents the external surface
  (socket/TCP transports, token auth, protocol shape, workflow objects, MCP,
  stability policy) and records the decision that archcar RPC + MCP *is* the
  API — no separate HTTP layer.
- **Server-hosted execution** (2026-08-14): a client machine can point every
  Archductor surface at a daemon running elsewhere. Connection resolution is
  env (`ARCHDUCTOR_ARCHCAR_REMOTE`/`_TOKEN`) > saved remote profile
  (`state/remote.json`, owner-only, shared by CLI and desktop) > local daemon.
  New `archductor remote connect|status|disconnect` (connect verifies the
  daemon before saving); the Electron main process re-reads the profile per
  connection, speaks TCP + token-line, and never spawns a local sidecar while
  a remote is configured; Settings gained a "Remote daemon" card (connect
  verifies and rolls back on failure, token never returns to the renderer).
  Server side was already in place: `archductor service install --listen`
  writes the listener into the launchd/systemd unit and provisions the token.
  `docs/api.md` has the deployment recipe.

Deliberately not built: Archivum context (the attachment `source` stays in the
protocol, but the Context tab's Archivum section is commented out rather than
advertising a capability that does not exist), multi-repo workspaces (the
product model stays one repository per project), and session/task-scoped
checkpoint creation — manual create/compare/restore/delete is the checkpoint
surface for now.

## Desktop Motion Layer and Module Split (2026-08-23)

The Electron UI had two CSS transitions and no keyframes in ~11,000 lines of
stylesheet. It now has a motion layer (`desktop/src/styles/motion.css` ->
`motion/`): duration/easing tokens, a named keyframe library, and one global
`prefers-reduced-motion` override, applied across chat, sidebar, dialogs,
toasts, menus, command palette, tabs and diff.

- **Generation loader.** A flowing dot-grid (`components/DotGridLoader.tsx`,
  wave arithmetic in `lib/dotGrid.ts`) renders as the last child of
  `.chat-messages`, so it trails the newest message inside the scroller.
  Shown while generating or starting, hidden when the agent is blocked on the
  user — `lib/chatGeneration.ts` is the single source for that, replacing four
  ad-hoc signals the composer read off the store.
- **Workspace PR-state icons.** `deriveWorkspacePrAction` now also returns a
  `state`. The action kind collapses six situations into `view`, which made
  merged, closed, conflicted, checks-failing, checks-running and behind-base
  render the same glyph; twelve states now have distinct glyphs and colours,
  shared by the sidebar and the PR bar.
- **File split.** `base.css` (5,695) and `theme.css` (5,299) became ordered
  manifests over per-surface files; `ChatSurface.tsx` (1,948) -> `pages/chat/*`;
  `Settings.tsx`, `Dialogs.tsx` and `bridge/protocol.ts` likewise. Largest
  source file is now 783 lines. Both splits were verified by byte-diffing the
  built bundle, which was unchanged.

Verified: 368 tests (52 files), `tsc --noEmit`, `pnpm build`, plus a live
Electron smoke against a scratch daemon — loader absent when idle, 56 dots
animating with distinct per-dot phase during a turn, absent again afterwards;
five PR-state icons rendering distinctly in the sidebar. Not app-verified:
checks-running, checks-failed, conflict and ready-to-merge icons, which need a
real GitHub checks summary; those are unit-covered only.

## Agent-Maintained Context (2026-08-23)

The workspace summary is now prose an agent writes, not a mechanical dump, and
the naming pipeline no longer depends on the agent answering a one-shot ask.

- **Summary is agent-authored.** `<archductor_metadata>` carries a `summary`
  field alongside the names; it is stored with the `archductor:agent` source ref
  and capped at 1,200 chars. `refresh_summary` refuses to overwrite an
  agent-authored body, and `draft_workspace_summary` shrank to a seed (goal,
  blockers, next actions) — the Files touched / Sessions / Checks sections are
  gone, because Changes, Files and Checks already show them. The Summary tab
  leads with the prose and tasks and no longer lists agent contributions.
- **Asking is paced, not one-shot.** The hidden block is built by
  `archductor_context_instruction` from an `ArchductorContextRequest` (naming
  and/or summary in one block). Naming retries up to `CHAT_NAMING_ATTEMPT_LIMIT`
  and only once the agent has answered something (`naming_requested_seq` vs the
  metadata cursor). The summary ask fires every `SUMMARY_ASK_INTERVAL` user
  turns and carries the stored prose so the agent revises rather than rewrites.
- **A naming floor.** A chat is titled from its first message immediately;
  workspace and branch fall back to a name derived from the request only after
  the ask is spent. A silent or non-managed agent no longer leaves a workspace
  on its codename.
- **Directives apply at the turn boundary.** `apply_agent_metadata_for_thread`
  runs on `TurnCompleted`/`SessionMessagesUpdated` against a per-thread
  `metadata_cursor_seq`; reading a transcript now only strips the block. A
  headless session gets renamed without a client watching it.
- **MCP is the primary channel.** `set_workspace_context` (archcar
  `ApplyAgentContext`) sets the summary and the names as a tool call, with the
  workspace resolved from `ARCHDUCTOR_WORKSPACE` or the session's cwd and the
  thread from `ARCHDUCTOR_THREAD_ID`. `archductor mcp serve --profile session`
  exposes seven tools; `--profile full` is the external surface.
- **Chat summaries (2026-09-30).** `set_chat_context` is the per-chat
  counterpart: `ApplyAgentContext.chat_summary` stores an agent-authored
  `session`-scope summary for the calling thread, which the briefing's Current
  chat section (and so the desktop Summary tab) already reads. The workspace
  summary is now framed as whole-branch, and the session prompt and SessionStart
  hook list the branch's changed files (capped at 40) and replay both notes. One
  pacing counter covers both; a write to either resets it.
  `archductor mcp register` adds Archductor through each client's own
  `claude mcp add` / `codex mcp add`, so it appears like any other MCP server,
  with a Settings card (Clients -> Host Access) over the same archcar RPCs.
- **Claude also gets prompt and hooks.** `--append-system-prompt` carries the
  standing contract plus the stored summary; `SessionStart` and `PostToolUse`
  hooks answer with `additionalContext` — the contract at start, a staleness
  nudge mid-run, debounced through the same turn counter.

Verified: 888 core tests (the four known macOS-only failures aside), 391 desktop
tests, `tsc --noEmit`, clippy and fmt clean, a live archcar socket smoke where an
MCP `set_workspace_context` call renamed `berlin` to `context-mcp-wiring` and
stored the summary (a following `refresh-summary` reported `changed=false`), cwd
based workspace resolution with no env set, and an Electron smoke showing
"Agent-maintained · updated 3m ago" with the prose and tasks, plus the MCP
registration card reading both clients' live state. Not verified end to end: a
real claude session exercising the SessionStart/PostToolUse hooks, and the
register/unregister write path against a real `~/.claude.json` / `~/.codex/config.toml`.

## Conductor Reference Cross-Check (2026-08-06)

The Electron surface was cross-checked against Conductor's own reference docs
(diff-viewer, checks, workflow, parallel-agents, settings). archductor matches
the documented feature set; the concrete gaps found were closed: file-scoped
review comments beside the diff (diff-viewer), a locally-computed merge-readiness
"blockers" banner in Checks (checks), and the workflow keyboard shortcuts
Cmd/Ctrl+Shift+N/D/P (workflow). Remaining Conductor-parity items require live
GitHub `gh` / Linear auth to verify (PR checks/review/readiness detail, Linear
workspace source) and are intentionally not built blind.

## Implemented Surfaces

### Core And CLI

- SQLite-backed project, workspace, process, PR, todo, review, checkpoint,
  timeline, chat, and history state.
- Repository add/list/update/doctor plus shared/local settings import/export.
- App Shared settings import/export and effective settings precedence from
  built-in defaults through app Shared, repository-committed settings
  (including prompt packs), and Local project overrides.
- Workspace create/list/archive/restore/discard/delete/rename/duplicate.
- Workspace creation from branch/base, prompt, GitHub issue, GitHub PR, and
  Linear issue.
- Git worktree creation with `.context` initialization and stable
  per-workspace port allocation.
- Workspace branch create/checkout/rename/delete.
- Workspace timeline records for creation, duplication, branch changes, session
  lifecycle, PR/check actions, archive, restore, delete, and related events.
- `.worktreeinclude` precedence over settings file-copy globs.
- Repository settings for scripts, prompts, prompt pack metadata, environment,
  provider paths, Git behavior, merge rules, workspace defaults, view defaults,
  terminal preferences, keybindings, notification labels, and advanced TOML.
- Prompt pack files are bootstrapped under `.archductor/prompt-packs`.
- Effective prompt routing for first-chat General instructions, continue work,
  PR creation, commit/push, blocker resolution, setup/run assistants, code
  review staging, and local/PR check fixing. Shared/Local prompt saves refresh
  managed prompt snapshots for existing live workspaces.
- Monorepo working-directory defaults for scripts, terminal commands, editor
  launches, and agent sessions.
- Linked workspace directories with persisted records, symlinks under
  `.context/linked-directories`, and `ARCHDUCTOR_LINKED_*` environment.
- PTY-backed shell/session primitives, transcript logs, provider events, and
  stale-process reconciliation.
- Shell, Codex, and Claude CLI session commands. Cursor is available from
  desktop launch paths where configured, not from the current CLI
  `session --kind` enum.
- Immediate Codex delivery from desktop Ctrl+Enter and CLI
  `session send`/`archcar send --immediate`, using active-turn steer with
  transparent new-turn fallback.
- Archcar owns durable managed chat input queues in SQLite, exposes queue
  add/list/remove through the protocol and CLI, emits queue update events, and
  drains queued automatic input when the matching managed session becomes
  ready.
- Archcar-managed Claude Code stream-json sessions with local auth readiness,
  persistent input delivery, resumable controls, process-group interrupt,
  native hook settings, provider interaction records, and common CLI commands
  for listing/resolving provider interactions.
- Managed Codex and Claude descriptors report contract version 1 with the full
  required baseline in written conformance tests. Codex goals are native;
  Claude goals return a structured unsupported reason.
- Git status/diff/log, todos, review comments, checkpoints, conflicts, checks,
  PR summary, PR checks, PR thread resolve/reopen, PR merge, and history
  commands.
- GitHub-backed flows use local `gh` auth. Linear-backed workspace creation
  uses `LINEAR_API_KEY`.
- Release packaging scaffolding for tarball, AppImage, `.deb`, `.rpm`, AUR, and
  experimental Flatpak, plus a portable native Windows ZIP.
- Cross-platform process/path/shell boundaries for Windows, including AppData
  storage, `cmd.exe` scripts, Windows Terminal launch, `taskkill` process-tree
  shutdown, and loopback archcar IPC.
- CI compile gates cover native Windows, macOS where available, glibc Linux,
  musl Linux, and representative distro families.

### Desktop App (Electron + Solid.js)

The Electron renderer talks to `archcar` only over the socket (it has no
in-process `core` access), so every state change must flow through an
`ArchcarRequest`. All renderer actions and store state changes are logged via
`desktop/src/lib/log.ts`; the Electron main process appends them plus every IPC
request/response/event to `~/.local/state/archductor/desktop.log`. The archcar
sidecar logs every RPC on its side (`log_archcar_rpc`).

Workspace layout is now a first-class desktop/core/CLI path. The renderer builds
the shell from a versioned layout model and panel registry instead of a fixed
centre/right template. The top-bar Layout menu switches Code/Wide/Review/Watch,
saves and renames user presets, confirms user-preset deletion, and writes a
project default. Pointer drag uses a 4px threshold, valid-region targets, tab
insertion carets, pointer capture, and Escape cancellation; panel menus provide
the keyboard path. Region resize/collapse state remains local and responsive
auto-collapse protects the centre at narrow widths. Archcar persists only user
presets in `layout_presets`; built-ins are compiled in and cannot be overwritten
or deleted. CLI parity is under `archductor layout` and `archductor archcar
layout-presets`.

State-changing archcar parity with the retired GTK flows (protocol + server
handlers in `crates/core/src/archcar/{protocol,server}.rs`, TS in
`desktop/src/bridge/protocol.ts`, action layer `desktop/src/store/actions.ts`):

- Repository: `add_repository` (local path), `clone_repository` (git clone +
  add). UI: sidebar "+" → Add project dialog.
- Workspace creation: `create_workspace` (branch/base), `_from_prompt`,
  `_from_issue`, `_from_pull_request`, and `_from_linear`. UI: Projects
  "+ Workspace" dialog.
- Workspace lifecycle: `archive`/`restore`/`rename`/`duplicate`/`delete`
  (delete uses the lifecycle job; cleanup failures are logged, row still
  removed). UI: Projects row "⋯" → workspace actions dialog.
- Branch: `create_branch`/`checkout_branch`/`rename_workspace_branch`/
  `delete_branch`/`push_branch`. UI: workspace actions dialog + Checks tab.
- Pull request: `refresh_pull_request`, `merge_pull_request`. UI: Checks tab.
- Review: `add_review_comment`. UI: Review tab.
- Checkpoint: `delete_checkpoint` (alongside existing create/restore). UI:
  Checkpoints tab.
- Runtime scripts: `get_workspace_run_scripts`, `start_workspace_setup`,
  `start_workspace_run`, and `stop_workspace_run`. UI: Run dock shows
  configured run scripts with local/cloud/default status and starts Setup/Run or
  stops Run through archcar.
- Recovery: `recover_workspace_lifecycle_jobs` can be rerun from CLI and the
  Electron Settings page; archcar still runs the same recovery automatically on
  startup. Recovery also reconciles stale setup/run/check process rows whose
  child process is no longer alive, so interrupted archcar monitors do not leave
  those scripts stuck as running.
- Updates: the Electron Settings page can check the latest GitHub release and
  open the release page. Install/app replacement remains manual; there is no
  signed auto-updater yet.
- Linking: `link_workspace_directory`/`unlink_workspace_directory`. UI:
  workspace actions dialog.
- Provider default: `set_default_agent_provider`. UI: workspace actions dialog.

Workspace file editing: `read_workspace_file`/`write_workspace_file` RPCs (core
`WorkspaceStore::read_file`/`write_file`, path-traversal guarded, 2 MiB + binary
limits) back a center-pane file editor. The desktop FileView now has Diff/Edit
tabs; Edit loads real UTF-8 content into a syntax-highlighted editor (transparent
textarea layered over a highlight.js `<pre>`, scroll-synced, language from file
extension) with Ctrl/Cmd+S save. CLI exposes `archcar read-file`/`write-file`
for the same boundary.

Settings editing: `get_settings_source`/`save_settings` RPCs read and write one
layer's raw TOML (global app-shared, repository-committed, or local override)
through the validating `save_*_from_toml` path. The desktop Settings page is now
a split editor — an editable Source textarea (Ctrl/Cmd+S save) beside the
read-only Effective merge, with a Repository/Local layer toggle for repo scope.
CLI: `archcar settings-source` / `archcar save-settings`.

Commit from the app: `commit_workspace_changes` RPC (CLI `archcar commit
<ws> <msg> --stage-all`) stages all (optional) and commits with a message. The
Changes panel gained a commit box (message + "Stage all & commit") plus a
"Suggest" button backed by `get_commit_message_draft` (heuristic message from
changed files; CLI `archcar commit-draft`), and a Recent-commits view
(`get_recent_commits`) whose rows are clickable to open that commit's diff in the
center (`get_commit_diff` / git show, CLI `archcar commit-diff`) — a complete
in-app git review/commit surface.

Workspace creation from Linear: the create-workspace dialog gained a "Linear"
source (issue-id input) backed by a `create_workspace_from_linear` RPC (core
`create_from_linear_issue`, CLI `archcar create-from-linear`). The RPC→server→
core wiring is verified via socket smoke (no key → clear "requires
LINEAR_API_KEY" error); the live create needs `LINEAR_API_KEY` in the daemon
env and is not smoke-verified here. The dialog now offers all GTK sources:
Prompt, Branch, Github (issue/PR), and Linear.

Workspace creation from branch/base: the create-workspace dialog gained a
"Branch" source (name + branch + optional base) alongside Prompt and Github,
calling the existing `create_workspace` RPC — restoring the GTK branch/base
creation flow. The base field autocompletes from the repo's local branches via a
new `list_repository_branches` RPC (CLI `archcar branches`).

Linked directories: `list_linked_directories` RPC (CLI `archcar linked-dirs`)
lists the directories linked from other workspaces into this one; the
workspace-actions dialog now shows the current links beneath its Link/Unlink
controls (previously link/unlink existed but there was no way to see them).

Conflicts: `list_workspace_conflicts` RPC (CLI `archcar conflicts`) surfaces
sibling workspaces whose changes overlap this one's files. Shown as a
"Conflicting workspaces" section in the Checks tab.

Timeline: `list_workspace_timeline` RPC (CLI `archcar timeline`) surfaces the
workspace lifecycle events (creation, branch changes, session lifecycle,
PR/check actions, commits, archive, …). Restored as a Timeline right-panel tab
(newest first), matching the GTK Timeline surface.

Spotlight testing: `get_spotlight_status`/`start_spotlight`/`stop_spotlight`
RPCs (CLI `archcar spotlight-status`/`spotlight-start`/`spotlight-stop`) expose
core's spotlight slice — start applies the workspace's tracked patch to the
repository root so the running app reflects it, stop reverts. The Processes tab
shows a Spotlight status line with Start/Stop (requires `spotlight_testing` in
settings). Restores the GTK Spotlight testing feature; conductor's "Spotlight
testing" from the workflow doc.

PR readiness detail: `get_pull_request_readiness` RPC (CLI `archcar
pr-readiness <ws>`) surfaces core's `pull_request_readiness_text` (`gh pr view`
— CI/status/deployment/review-thread signals conductor's Checks doc lists but
the DB-only summary lacks). The Checks tab has a "PR readiness" button that
loads the detail into a `<pre>` on demand. Network/gh-auth gated: boundary path
(missing workspace) smoke-verified to return a clear error; the live gh path is
auth-gated and not smoke-verified here.

Runtime controls: `run_workspace_script`/`stop_workspace_script`/`get_run_log`
RPCs expose the existing core run/stop/log-tail behavior over archcar (CLI:
`archcar run-script`/`stop-script`/`run-log`). The Processes tab gained Run/Stop
buttons and a latest-run-log view, restoring the GTK runtime controls.

Prompt packs: `list_prompt_packs`/`set_active_prompt_pack` RPCs (CLI `archcar
prompt-packs`/`set-prompt-pack`) enumerate a repository's
`.archductor/prompt-packs/*.toml`, report the committed-layer active pack, and
switch it by editing the `[prompt_pack]` table in the raw committed TOML
(preserving other fields). The Settings page shows packs as chips; clicking a
non-active chip switches to it one-click.

Local check runner: `list_workspace_checks`/`run_workspace_check` RPCs surface
the repository's configured `[scripts]` test/lint/typecheck/build commands and
run one as a tracked Check process, and read its latest output via
`get_check_log` (CLI: `archcar check-list`/`run-check`/`check-log`). The Checks
tab lists each configured check with a Run button and shows the latest check log.

Status indicators: sidebar workspace rows show a colored status dot and
dashboard cards a matching left accent stripe (green=running, blue=open PR,
amber=uncommitted changes, grey=idle, dim=archived) from a pure, unit-tested
`desktop/src/lib/workspaceStatus.ts`.

Appearance controls: the Settings page restores the GTK theme/accent/density
runtime controls. `prefsStore` now persists `theme` (dark/light), `accent`
(amber/blue/green/rose, also driving the global `--lc-accent` token), and
`density` (compact/cozy/comfortable) to localStorage; an App effect toggles the
existing `lc-theme-*`/`lc-accent-*`/`lc-density-*` class hooks on `<body>`. The
`lc-theme-light` CSS was originally partial (dashboard/cards only), leaving the
command center, Settings panes, History rows, and dialogs dark/unreadable in
light mode; it is now completed across all main surfaces, each verified by
rendering the built renderer (stubbed archcar bridge, forced light prefs) in
headless chromium — see the reusable full-app preview recipe in the session
memory.

Command palette: Cmd/Ctrl+K global launcher (`desktop/src/components/
CommandPalette.tsx`) restores the GTK command palette. Fuzzy-filters
(`desktop/src/lib/fuzzy.ts`, unit-tested) across page navigation, workspace
jumps, workspace-tab switches, and create/lifecycle actions (add project, new
workspace, workspace actions). Keyboard-first: ↑/↓ move, Enter runs, Esc closes. The palette also drives
appearance (switch theme, cycle accent) and opens the keyboard-shortcuts help,
making it a real control surface.

After a mutation acks, the renderer re-pulls the workspace/repository inventory
(archcar has no inventory-changed event), mirroring the GTK sidebar's
post-mutation refresh. Read surfaces are wired and now all reachable: chat +
open files in the center; Browse, Changes, Checks, Review, Todos, Checkpoints,
and Processes as right-panel tabs; terminals in the run dock. (The Checks/
Review/Todos/Checkpoints/Processes panel components existed earlier but were
unrendered until wired into the right-panel tab strip.)

Now ported to Electron from the historical GTK surface: force-push (Checks
panel), PR review-thread resolve/reopen (Review panel), editable settings source
(Settings page), Linear workspace source creation, prompt-pack switching, and a
Cmd/Ctrl+K command palette. Still outstanding: full visual parity is an ongoing
refinement, and hooks / a local check-runner UI remain unbuilt.

Historical GTK surface (superseded, kept for reference):

- GTK/libadwaita app with Dashboard, Projects, History, and Workspace pages.
  Settings, Dashboard filters, and History tabs
  reuse the standard close-free workspace chat-tab presentation.
- Project onboarding from local repository path or Git clone URL.
- Scope-aware Settings page: Shared applies machine-wide defaults to every
  project without a project selector; Local selects one project and edits only
  its project/workspace overrides. Local prompt editors show inherited values
  without copying them into the override until edited.
- Repository settings for committed team configuration remain available through
  the Projects surface and remain between app Shared and Local in effective
  precedence.
- Workspace creation from branch/base, prompt, GitHub issue, GitHub PR, and
  Linear issue with source preflight feedback.
- Workspace command center with status header, agents panel, runtime panel,
  Changes, Checks, Review, Chat/Terminal, Big Terminal, Todos, Processes,
  Branch, Timeline, Checkpoints, lifecycle actions, and linked-directory panel.
- Workspace delete lifecycle jobs own artifact cleanup and retry behavior; GTK
  surfaces invoke the lifecycle job instead of starting detached duplicate
  cleanup.
- Agent/session surface for Shell, Codex, Claude, and Cursor session launch
  paths, transcript persistence, selected-session input, staged review prompts,
  provider/auth/MCP status, harness metadata, prompt preview, profile selector,
  and stop notifications.
- GTK uses managed harness descriptors for Codex and Claude live controls:
  provider/model/thinking are baseline controls, Codex-only goals remain
  visible, and Claude hides unsupported goals.
- Plain Enter follow-up queueing goes through the Archcar durable queue,
  Ctrl+Enter immediate Codex delivery steers active turns, and GTK queue-row
  reconciliation follows Archcar queue responses/events without broad streaming
  chat refreshes.
- GTK composer Ctrl+V paste saves images and long text under
  `.context/archductor/{chatId}/`, inserts a shared Archductor attachment token,
  and renders persisted user-message tokens as compact attachment chips.
- GTK keeps hot workspace/chat UI state in watched AppState slices for
  selection, refresh requests, pending workspace phases, pending chat targets,
  and a composer queue cache. Workspace and chat creation publish optimistic
  status, keep the composer usable, and wake Archcar to drain queued input after
  the real workspace/chat thread and agent session are ready.
- GTK refreshes use typed events for routine runtime, review, workspace
  inventory, terminal, and chat changes; `RefreshScope::All` is reserved for
  explicit manual refresh and startup reconciliation.
- GTK refreshes support scoped RAII listeners for payload-owned row updates.
  Sidebar workspace diff stats use exact-workspace
  `WorkspaceDiffStatsChanged { workspace, additions, deletions }` listeners and
  no longer wake workspace nav-row/sidebar/shell handlers.
- GTK background sync samples persisted running chat markers off the main timer
  callback, coalesces lifecycle refreshes by workspace, and avoids loading
  hidden full chat timelines for off-focus work.
- Running chat sessions are sampled in the background with lightweight ids and
  sequence markers so sidebar/dashboard/history and chat tab state can update
  while another workspace or thread is selected.
- Terminal surfaces for one-shot commands, PTY shell tabs, transcript
  persistence/search/reload, basic ANSI/control redraw handling, alternate
  screen restoration, configured terminal font, configured scrollback, and
  command preset buttons.
- Runtime controls for setup/run/stop scripts, log tails, and the current
  Spotlight testing slice.
- Changes/review/checks surfaces for changed files, diffs, recent commits,
  branch push state, local comments, safe tracked-file revert, PR create/refresh,
  PR checks/comments/reviews, PR readiness summary, review-thread actions,
  merge blockers, merge, and archive-after-merge.
- Dashboard cards open workspaces and group them as Ready, Running, Review, or
  Archived, with filters for All projects and every registered project.
- History defaults to a Workspaces tab with All/Active/Archived filters and also
  provides a Chats tab for saved Linux sessions and older macOS Conductor chats
  when the upstream database exists.
- Command palette, global refresh/sidebar shortcuts, tab/deep-link navigation,
  view defaults, theme/accent/density classes, and terminal presets.

## Known Gaps

- Desktop (Electron) app polish and visual parity with the old GTK surface are
  incomplete; several historical GTK affordances are not yet ported.
- Terminal rendering handles common ANSI/control redraws but is not a full
  terminal emulator.
- Project onboarding/settings need more polish and clearer managed/user setting
  separation.
- Remote archcar access is token-only: there is no TLS, no per-client identity,
  and no revocation beyond rotating the single token. Expose a non-loopback
  listener only behind a firewall, VPN, SSH tunnel, or a reverse proxy you
  trust. Server-hosted use assumes agent CLIs and `gh` auth exist on the
  server; when they do not, the setup gate says so and offers Disconnect
  instead of wedging the app.
- Under a remote profile the direct-store CLI commands (`repo`, `workspace`,
  `status`, and 16 others) refuse rather than work: they read the local
  database, so `archductor archcar <command>` is the remote-backed path. The
  New workspace ▸ GitHub tab is also unavailable remotely — `gh` resolves the
  repo from a working directory that lives on the daemon's machine and there is
  no daemon-side RPC for that listing yet.
- The service installer covers launchd (macOS) and systemd user units (Linux).
  Windows reports "unsupported"; run `archcar` yourself there.
- The launchd/systemd unit does not carry `XDG_*` overrides, so an installed
  service always uses the default per-user paths, not an isolated dev instance.
- Checkpoints support manual create/compare/restore/delete; session-scoped and
  task-scoped checkpoint creation is intentionally unbuilt.
- There is no Archivum client. The Context tab's Archivum section is commented
  out; only branch-local notes and files are surfaced.
- Prompt-pack import/export, naming templates, hooks, and richer notifications
  are not fully surfaced in the GUI. (Now surfaced: theme/accent/density
  controls, prompt-pack switching, the local check runner, and run/stop/log
  runtime controls.)
- `new_workspace`, `summarize_session`, `handoff`, `rename_branch`, and
  `refactor_style` prompts remain editable inherited defaults without dedicated
  surfaced actions.
- Runtime ownership is now Archcar-managed for Codex and Claude Code in written
  tests. Live Claude Code auth/session/interaction smokes still need to be run
  on a machine with an authenticated Claude CLI before calling the parity slice
  manually validated.
- Codex unsafe approval/sandbox bypass needs explicit product policy before a
  broad public launch.
- Live GitHub validation requires authenticated `gh`; live Linear validation
  requires `LINEAR_API_KEY`.
- Native Windows is a preview target. The workspace compiles there and the
  release workflow assembles a portable ZIP, but real Windows install/launch,
  Electron runtime, PTY, provider, upgrade, and checksum smoke remain required
  before calling the package release-ready.
- Linux remains the manually validated primary product target. macOS and
  Windows should keep compile/basic smoke coverage green where tooling is
  available. CI covers GNU and musl plus representative distro families;
  individual package channels still require install/launch/upgrade validation.
- Release packaging still needs full manual validation on target distros before
  public launch.
- Update install is a manual release-download flow until package signing,
  channel metadata, rollback/yank policy, and per-platform install/upgrade
  validation are complete.

## Agent Context Policy

Coding agents should read `.codex/AGENTS.md` or `claude/CLAUDE.md`, depending on
agent, then this `progress.md` file. Load the larger durable docs only when the
task needs that context:

- Product scope or feature priority: `docs/conductor-gui-mvp-handoff.md` and
  `docs/mvp-scope.md`
- Manual release/app verification: `docs/manual-testing-checklist.md`
- Upstream Conductor parity: `docs/archductor-docs-parity-map.md`
- User-facing install, workflow, or configuration docs: `README.md`

Dated one-off implementation plans/specs are not startup context. Keep only
current durable docs and active status notes; do not recreate historical task
artifacts under `docs/superpowers` or `.superpowers`.

## Verification Standard

Keep docs grounded in current evidence. When a feature exists only in core,
CLI, or Electron desktop, say which layer is implemented or verified. Historical
GTK evidence is retained only as legacy context.

Before calling behavior done, name:

- written tests
- CLI smoke
- Electron desktop smoke

If one layer is skipped, say exactly why.

## Recent Verification

Peek previews and keyboard continuity on 2026-08-24:

- Workspaces, repositories, the active machine, and explanatory Settings rows
  now expose read-only contextual Peeks after hover intent or immediately on
  keyboard focus. Peeks never take focus, close on leave/blur/Escape, and flip
  and clamp inside the viewport; every mutation still requires entering or
  clicking the underlying surface.
- The machine switcher now uses the same 30px row and 14px icon alignment as
  Dashboard and History. Its connection address moved into the Peek. The
  command palette is a modal combobox/listbox with a focus trap, inert
  background, arrow navigation, and exact opener-focus restoration. Holding
  Alt temporarily labels visible enabled controls with their current configured
  shortcuts without moving focus or inventing bindings.
- Written verification passed: all 458 desktop tests, desktop type-check, and
  the production Electron build. A real Electron smoke of the production
  renderer and preload measured the machine and Dashboard rows at 30px with
  both icons at x=14, confirmed both machine and Settings Peeks are read-only,
  confirmed command-palette
  open/trap/close/focus restoration, and confirmed Alt badges appear and
  dismiss without changing focus. Evidence:
  `.context/peek-actions-smoke/settings-peek.png`.
- CLI smoke was not run because this change has no CLI, daemon, protocol, or
  persisted-settings behavior; the shortcut bindings it displays remain the
  existing renderer-local preference map.

Modular workspace layouts on 2026-08-24:

- Written verification passed: `cargo fmt --all -- --check`, clippy with
  warnings denied for core/CLI/archcar, core library tests (902 passed, one
  ignored), all CLI tests, desktop type-check/build, and 444 desktop tests after
  merging the latest `origin/main`.
  The desktop total includes a real DOM regression proving that changing the
  selected panel remounts its component instead of leaving the previous panel
  body under new tab metadata.
- Live CLI/archcar smoke used isolated `XDG_*` directories and a temporary Git
  repository. It registered the repository, listed all four built-ins, saved a
  custom preset through the raw RPC envelope, showed it through the CLI, marked
  it as project default, listed it through the direct archcar command, restored
  Code as default, deleted the custom preset, and confirmed it was absent. Only
  the daemon started by the smoke was stopped.
- Real production Electron smoke used an isolated daemon and seeded workspace.
  It verified Code geometry; instant Wide/Review switching; a right-to-bottom
  Changes drag surviving renderer reload; immutable built-in forking; PR strip
  and Terminal dock kind preservation; keyboard menu movement; Escape drag
  cancellation; restoration of Todos, Checkpoints, Processes, Timeline, and
  Context; command-palette restoration of hidden Changes; 900px auto-collapse;
  and reduced-motion computed styles. The visual pass found and fixed the stale
  panel-body lifecycle bug described above.
- Evidence: `.context/modular-layout-smoke/electron-review-layout.png` and
  `.context/modular-layout-smoke/electron.log`.

Client switcher on 2026-08-20:

- A machine can now save any number of daemons and move between them from a
  picker above the sidebar nav. `state/clients.json` holds the list;
  `state/remote.json` stays the *selection* and is rewritten on every switch, so
  `configured_remote_endpoint`, the CLI, MCP, and the desktop bridge all keep
  reading one file and follow the picker with no changes of their own. A machine
  that only ever ran `remote connect` has its existing profile adopted as the
  first saved client, so upgrading does not drop the connection.
- Switching re-pulls the workspace inventory and re-probes setup readiness,
  because both belong to the daemon being left.
- CLI gained `remote list`, `remote use <client>`, and `remote remove <client>`;
  `remote connect --label` saves-and-activates and `remote disconnect` returns to
  this machine while keeping the client saved. Selection stays machine-wide, so
  a terminal and the window never target different servers.
- Settings ▸ Archcars ▸ Clients is now the manager (add / use / rename /
  forget). `ARCHDUCTOR_ARCHCAR_REMOTE` still wins and puts both surfaces into a
  read-only "pinned by environment" state.
- Written tests: core `archcar::remote` (15, 8 new covering the mirror, slug
  ids, upsert-by-address, profile adoption, dangling active id, owner-only
  perms), `archductor` bin (39), desktop `pnpm test` (278, 8 new asserting the
  TS mirror matches the Rust rules).
- Live smoke: two containerized daemons on 7451/7452 with different repos.
  CLI `remote list`/`use` switched between them and `archcar workspaces`
  returned each machine's own workspace; Playwright drove the sidebar picker
  through Alpha → Beta → This machine → Alpha and asserted the sidebar showed
  only that daemon's inventory each time.
- Settings now replaces the workspace sidebar instead of rendering beside it —
  two navigation rails were on screen at once. Its back row falls back to the
  dashboard when there is no history to pop (it is the only way out now), and
  on macOS the rail reserves the traffic-light strip the workspace sidebar's
  chrome row used to hold.
- Known nit found while testing: piping CLI output into `head` panics on
  `Broken pipe` instead of exiting quietly. Cosmetic, not fixed here.

Remote-client hardening on 2026-08-20 (first real two-host run):

- Probed with a Linux `archcar` in Docker and the macOS client against it, so
  client and daemon had genuinely separate filesystems for the first time —
  everything before this was loopback with a shared disk. `archcar` links no
  GTK/GLib/X11/Wayland and the container had no `DISPLAY`, so the daemon half is
  confirmed headless; repo add, worktree create, file list, write-file, changes,
  and diff all served correctly over TCP at 12–90ms.
- Fixed: the blocking setup modal probes whichever daemon is configured, so a
  server without `gh`/Codex/Claude made the app unrecoverable — Settings, and
  its Disconnect button, sat behind the scrim. The gate now names the host the
  rows describe and carries its own Disconnect; readiness is also re-probed when
  the connection changes instead of staying stale until restart.
- Fixed: `fs:path-exists`, `shell:open-external`, `shell:open-workspace-app`,
  `gh:repo-avatar`, and `gh:list-work` ran against client-local paths while the
  daemon owned them (`fs:list-workspace-files` was already guarded). They now
  refuse with the address and the way back, and the "Open in …" items toast that
  reason instead of failing silently. `path-exists` answers "exists" under a
  remote so remote repositories are not pruned as deleted.
- Fixed: `archductor repo|workspace|status|…` (19 command groups) opened this
  machine's SQLite while `remote status` reported the server, silently building a
  second inventory. They now refuse and point at `archductor archcar <command>`.
- Added `archcar add-repository` and `archcar create-workspace`: the RPCs
  existed but had no CLI verb, so a remote-only client could not bootstrap
  anything.
- Add-project's `Browse…` is disabled under a remote (it browses the wrong
  machine) and the dialog says the path belongs to the daemon host.
- Written tests: `archductor` bin (39, incl. three new for the refusal map and
  the new verbs), desktop `pnpm test` (270, incl. new `remoteHandlerBlock` and
  `shellAction` cases), `pnpm typecheck`, `pnpm build`.
- Live smoke: CLI refusal and both new verbs against the containerized daemon;
  Playwright drove the real window through the gate → Disconnect → Settings
  recovery (gate cleared 1034ms after the click) and confirmed the toast.
- Not done here: routing the 19 direct-store CLI command groups through
  `ArchcarClient` (they refuse rather than work remotely), a daemon-side RPC for
  the GitHub issue/PR listing, and `gh:list-repos` still uses the client's `gh`
  auth while the clone happens on the server.

Server-hosted execution on 2026-08-14:

- Written tests: `archcar::remote` (remote profile round-trip, owner-only
  permissions, profile→endpoint resolution, empty-field rejection) pass;
  desktop `electron/archcar.test.ts` (7) covers env>profile>local resolution,
  malformed profiles, and a real TCP round-trip where the bridge sends the
  token line then the request envelope against a fake daemon.
- Live smoke (isolated `XDG_*`, daemon under
  `ARCHDUCTOR_ARCHCAR_LISTEN=127.0.0.1:7451`): `remote connect` with a wrong
  token printed `archcar authentication failed`; with the right token it
  verified, saved the profile, and a plain `archductor archcar workspaces`
  (no env vars) listed real workspaces over TCP via the profile;
  `remote status` reported source; `remote disconnect` returned to the local
  socket.
- Desktop `pnpm typecheck`, `pnpm test` (75), `pnpm build` pass.
- Not verified here: a true two-machine deployment (needs a second host) and
  an interactive Electron session against a remote daemon — the transport and
  resolution logic are covered by the written TCP test; the Settings card is
  typecheck/build-verified.

Strategy gap closure (task/session/diff provenance, checkpoint compare,
multi-agent background, notify, API doc) on 2026-08-14:

- Written tests: `cargo test -p archductor-core --lib` — 726 passed; the only
  4 failures are the pre-existing macOS ones listed below. New coverage:
  `task_records_human_owner_review_notes_and_linked_sessions`,
  `session_model_is_first_class_and_run_history_is_scoped`,
  `diff_contributions_snapshot_files_patch_and_provenance`,
  `checkpoint_compare_diffs_checkpoint_against_current_worktree`, and an
  extra-agent validation case in
  `unmanaged_providers_are_rejected_before_a_workspace_is_created`.
- `cargo test -p archductor` (36 + 14 + 1 + 3 + 1), `cargo fmt --all --check`,
  `cargo clippy -p archductor-core -p archductor -p archcar --all-targets
  -- -D warnings` all pass.
- Desktop `pnpm typecheck`, `pnpm test` (68), `pnpm build` all pass.
- Live socket smoke (isolated `XDG_*`, real DB untouched):
  `update-task --owner/--review-notes` round-trip; `session-runs` over the
  socket; contributions showing `model=`; `snapshot-contribution` writing a
  real patch file plus risks/blockers into `diff-contributions`;
  `checkpoint-diff` and `checkpoint compare` printing the live diff; and
  `start-background-task --agent codex` creating one workspace with two
  managed codex sessions, both linked to the workspace task
  (`sessions: 2,3`), advancing to `ready`.
- Not verified live: the desktop OS notification itself (needs an interactive
  Electron session; the event broadcast and renderer wiring are covered by
  typecheck/build), and background PR creation (needs authenticated `gh`).

Remote access, MCP server, and background service on 2026-08-13:

- Added `archcar/remote.rs` (token file, TCP bind, handshake), `service.rs`
  (launchd/systemd unit generation and lifecycle), and `mcp_server.rs` (stdio
  MCP with 24 tools), plus a `DuplexStream` abstraction so archcar serves the
  same RPCs over the local endpoint and TCP.
- Added `archductor mcp serve`, `archductor mcp setup`, and
  `archductor service install|uninstall|status|token`, plus archcar RPCs
  (`get_service_status`, `install_service`, `uninstall_service`,
  `get_remote_access`, `rotate_remote_token`) and a desktop Settings card.
- Passed `cargo test -p archductor-core --lib` (718 passed; the 4 failures are
  the pre-existing macOS ones listed above), `cargo test -p archductor`,
  `cargo fmt --all -- --check`, and
  `cargo clippy -p archductor-core -p archductor -p archcar --all-targets -- -D warnings`.
- Passed desktop `pnpm typecheck`, `pnpm test` (68), `pnpm build`.
- Live smoke, isolated `XDG_*` dirs, daemon started with
  `ARCHDUCTOR_ARCHCAR_LISTEN=127.0.0.1:7451`: MCP `initialize` returned the
  protocol version, `tools/list` returned 24 tools, and
  `tools/call list_workspaces` returned the real workspace inventory.
- Live remote smoke: with `ARCHDUCTOR_ARCHCAR_REMOTE` + `ARCHDUCTOR_ARCHCAR_TOKEN`
  set and the local `XDG_*` unset, `archcar workspaces` and an MCP `tools/call`
  both drove the daemon over TCP; a wrong token printed
  `archcar authentication failed`.
- Live service smoke on macOS with a sandboxed `HOME`: `service install`
  wrote the plist, `launchctl list` showed the job, `service status` reported it
  running, `mcp setup` printed the client configuration and token, and
  `service uninstall` removed both the job and the plist with nothing left in
  the real `HOME`. The systemd path is covered by unit tests only — no Linux
  machine was available here.

Archductor UX strategy slice on 2026-08-12:

- Added `workspace_intel.rs` (tasks/summaries/context/contributions/overlaps)
  and `background_tasks.rs` (background development task state machine) with
  17 new written tests.
- Added archcar requests for tasks, summaries, context attachments, session
  contributions/overlaps, session-task assignment, intended areas, PR draft/
  create, and background task start/list/get/cancel/tick, with matching CLI
  commands and TypeScript protocol types.
- Electron: new Tasks/Summary/Context/PR panels, right-panel tab set from the
  strategy doc, resizable terminal dock with a Processes tab, dashboard
  background-task strip, and a "New background task" dialog.
- Passed `cargo test -p archductor-core --lib workspace_intel` (10),
  `background_tasks` (7), `archcar::protocol` (37), and
  `workspace_intelligence_dispatch_end_to_end`.
- Passed `cargo test -p archductor` (35 + 14 + 1).
- Passed `cargo fmt --all -- --check` and
  `cargo clippy -p archductor-core -p archductor -p archcar --all-targets -- -D warnings`.
- Passed desktop `pnpm typecheck`, `pnpm test` (68 tests), `pnpm build`.
- Live socket smoke against `target/debug/archcar` with isolated
  `XDG_DATA_HOME`/`XDG_STATE_HOME`: create-task/tasks/update-task,
  draft-summary/save-summary/summaries, add-context/context/remove-context,
  assign-session-task, session-areas, contributions, overlaps, and pr-draft all
  round-tripped.
- Live background-task smoke with a real managed Codex session: the daemon
  created the workspace, spawned the agent, delivered the queued prompt (the
  agent edited `README.md`), and then advanced the task through
  `running -> summarizing -> ready`, writing the workspace summary. Per-session
  contributions reported the touched file afterwards.
- Not verified here: background PR creation (needs authenticated `gh` and a
  remote), and the managed **Claude** background path — a live Claude session on
  this machine stayed `ready=false` under local SessionStart hooks, so its
  queued prompt never drained. That is the pre-existing managed-Claude
  readiness gap, not the background-task layer.
- Pre-existing macOS test failures unrelated to this work (also fail at HEAD):
  `session_launch_uses_configured_monorepo_working_directory`,
  `setup_workspace_uses_configured_monorepo_working_directory`,
  `terminal_command_uses_configured_monorepo_working_directory` (`/var` vs
  `/private/var`), and
  `raw_terminal_write_failure_emits_error_and_terminates_session`.

Conductor script baseline + Electron run dock/update/recovery on 2026-08-11:

- Added Conductor-style `[scripts.run.<id>]` parsing with `command`,
  `available_in`, `default`, and `icon`, while preserving legacy
  `scripts.run = "..."`.
- Structured run scripts select the default command for the existing run path;
  `available_in` validates to `local` and/or `cloud`.
- Added archcar `get_workspace_run_scripts`, `start_workspace_setup`,
  `start_workspace_run`, and `stop_workspace_run` requests with compact process
  summaries and CLI
  response rendering.
- Electron Run dock now shows configured run scripts with local/cloud/default
  status and has buttons to start Setup, start the default Run script, or stop
  Run through archcar.
- Electron Settings now has a manual update check against GitHub releases and a
  recovery check that reruns pending workspace lifecycle recovery through
  archcar, including stale setup/run/check process reconciliation. The same
  recovery request is exposed through the CLI archcar command surface.
- Added startup recovery for stale setup/run/check process rows and written
  coverage for dead script process reconciliation.
- Added Electron/archcar Linear workspace creation so the New workspace dialog
  can create from a Linear issue when `LINEAR_API_KEY` is available.
- Passed `cargo test -p archductor-core structured_run_script -- --nocapture`.
- Passed `cargo test -p archductor-core script_process_reconciliation --lib`.
- Passed `cargo test -p archductor-core workspace_run_scripts -- --nocapture`.
- Passed `cargo test -p archductor-core workspace_script_start -- --nocapture`.
- Passed `cargo test -p archductor`.
- Passed `cargo clippy -p archductor-core -p archductor -p archcar --all-targets -- -D warnings`.
- Passed CLI smoke `cargo run -p archductor -- doctor`.
- Passed desktop `pnpm typecheck`, `pnpm test` (24 tests), and `pnpm build`.

Electron/manual checklist alignment on 2026-08-11:

- Replaced active GTK verification language in agent instructions, MVP docs,
  README platform notes, and manual checklist with Electron desktop validation.
- Added a basic Conductor behavior baseline to the manual checklist covering
  fetched base branches, isolated worktrees/branches, `.context`, per-workspace
  ports, non-interactive scripts, `ARCHDUCTOR_*` environment, files-to-copy
  precedence, and missing tool/auth states.
- Added macOS compile smoke expectations and updated Windows preview smoke to
  target the packaged Electron app instead of the retired GTK binary.
- Passed `cargo test -p archductor-core worktreeinclude -- --nocapture`.
- Passed `cargo test -p archductor-core create_workspace -- --nocapture`.
- Passed `cargo test -p archductor-core run_workspace_executes_run_script_with_conductor_environment -- --nocapture`.
- Passed `cargo test -p archductor-core explicit_remote_base_fetch_preserves_local_commits -- --nocapture`.
- Passed CLI smoke `cargo run -p archductor -- doctor`.
- Passed desktop `pnpm typecheck`, `pnpm test` (20 tests), and `pnpm build`.

Electron archcar state-change parity + logging on 2026-07-29:

- Added 23 state-changing `ArchcarRequest` variants (repository add/clone,
  workspace create ×4 sources + lifecycle ×5, branch ×5, PR ×2, review comment,
  checkpoint delete, dir link/unlink, default provider) with server handlers,
  TS protocol, an action layer, and UI triggers.
- Added renderer→main→logfile logging of every action, state change, and RPC.
- Passed `cargo test -p archductor-core archcar::` (128 tests, incl. protocol
  round-trips and an end-to-end dispatch: add repo → create → rename →
  archive/restore → delete).
- Passed `cargo fmt --all -- --check` and
  `cargo clippy -p archductor-core -p archductor -p archcar --all-targets -- -D warnings`.
- Passed desktop `pnpm typecheck`, `pnpm test` (6 tests), `pnpm build`.
- Live socket smoke against `target/debug/archcar` (isolated `XDG_DATA_HOME` +
  `XDG_STATE_HOME` temp dirs, real DB untouched): add_repository,
  create_workspace, list/delete_workspace, create_branch, checkout_branch,
  add_review_comment (+ list), and set_default_agent_provider all round-tripped.

GTK scoped refresh listener validation on 2026-07-24:

- Passed `cargo test -p archductor-gtk workspace_diff_stats_subscription`.
- Passed `cargo test -p archductor-gtk refresh --no-fail-fast`.
- Passed `cargo test -p archductor-gtk sidebar --no-fail-fast`.
- Passed `cargo fmt --all -- --check`.
- Passed `cargo clippy -p archductor-gtk --all-targets -- -D warnings`.
- CLI smoke not applicable; this slice changes only GTK refresh routing and
  docs.

Claude Code Archcar parity written verification on 2026-07-16:

- Passed `cargo fmt --all -- --check`.
- Passed `cargo clippy -p archductor-core -p archductor -p archductor-gtk --all-targets -- -D warnings`.
- Passed `cargo test -p archductor-core archcar::harness_conformance --lib`.
- Passed `cargo test -p archductor-core`.
- Passed `cargo test -p archductor`.
- Passed `cargo test -p archductor-gtk`.
- Passed `cargo build -p archductor-gtk`.
- `claude auth status` succeeded with local first-party `claude.ai` auth; no API
  key prompt was required.
- GTK Xvfb launch reached startup under `timeout 8 xvfb-run -a
  target/debug/archductor-gtk`, but emitted existing runtime warnings for DRI3,
  unsupported libadwaita dark-theme setting, CSS `text-align`, and missing
  accessibility bus. Treat GTK runtime smoke as started-with-warnings, not clean.

Not yet manually smoke-verified in this branch:

- Live Claude first-send/follow-up through Archcar.
- Two simultaneous Claude native thread IDs.
- Live queue/immediate/interrupt/model/effort/permission-mode behavior.
- Live permission/question/plan interaction cards in Electron desktop.
- Archcar restart with a pending Claude interaction.

## Context Management (added 2026-08-18)

- Summary is the first right-panel tab before Files, and it contains the
  workspace summary, current-chat context, tasks, todos, and agent
  contributions in one combined surface.
- archcar continuously refreshes workspace and current-chat summaries after
  turns, message updates, task changes, and background-task progress, with an
  evidence-hash cursor (`summary_refresh_state`) so unchanged evidence skips
  rewrites. Changed summaries broadcast `summary_updated`; task mutations
  broadcast `task_updated`.
- MCP and CLI expose `refresh_summary`, `get_context_briefing`, and
  `sync_chat_tasks` so AI context management uses the same primitives as the
  human UI. Verified with core/CLI/renderer tests, a live socket smoke
  (create-task → `task_updated` + `summary_updated` events), CLI smokes for
  refresh/briefing/sync, an MCP stdio tools/list + tools/call smoke, and an
  Electron boot smoke against an isolated daemon. Check-run completion has no
  dedicated server hook; check status flows into summaries on the next
  turn/task/background event instead.

## New-chat context picker (added 2026-08-18)

- The empty chat screen now reads "New chat in {branch}" and offers two chip
  rows: recent chat transcripts (default 8 non-empty chats, newest first) and
  plan markdown from the workspace's `.context/plans/`. Picking chips attaches
  their text to the chat's next message and then clears; a failed send restores
  the picks along with the composer text.
- Transcripts carry the user/agent conversation only. Tool calls live in
  `chat_events` and `/model`-style control rows are `system` messages, so
  neither is attached.
- New read-only RPCs: `list_chat_transcripts`, `get_chat_transcript`,
  `list_context_plans` (plan bodies are read with `read_workspace_file`), each
  with an `archductor archcar` subcommand. Verified with core unit tests,
  renderer vitest suites, and a live socket smoke against an isolated daemon.
- `Icon` now stores each glyph as a factory (`() => JSX.Element`). Solid JSX
  evaluates to real DOM nodes, so the previous shared node was *moved* into the
  last `<Icon>` that rendered a given name and every earlier one drew blank —
  visible as soon as a list rendered the same icon twice (the new chips, and the
  sidebar's repeated `+` buttons).
- Electron smoke (isolated daemon, seeded repo/workspace/chats/plans): the empty
  chat reads "New chat in feature/checkout-rewrite", lists three transcript chips
  and two plan chips, selecting one of each sends
  `Context attached from Archductor …` with the transcript's user/agent lines
  (the `/model` control row excluded) and the plan body ahead of the typed
  message, while the bubble shows only `📎 <label>` markers.
- Not done: no MCP tools for the three RPCs (MCP exposes a curated subset and
  already omits `list_chat_threads`/`get_chat_projection`), and no GTK surface
  exists in this tree.

## Shell layout rules (added 2026-08-18)

- Three columns: sidebar (min 220), chat (min 360), inspector (min 260) — they
  fit exactly at Electron's 900px minimum window. Side columns are drag-sized
  and remember their width; `lib/panelWidths.ts` caps a drag at what is left
  after the other panel and the chat minimum, and `max-width: min(Xpx, 30vw)`
  keeps a remembered width from overflowing a smaller window.
- `.content-area` and `.ws-center` use `flex-basis: 0`. With `auto` they bid for
  their content width, which squeezed the sidebar and the inspector down to
  their minimums on wide windows.
- The inspector no longer disappears at 1100px (it shrinks instead); the
  breakpoint that hides it now sits at 880px, below the minimum window.
- Chat column order: timeline takes the slack, a pending agent ask is capped at
  45% and scrolls, the composer never shrinks. A long plan card used to push the
  composer off the bottom of a short window.
- The chat tab strip scrolls (it was `overflow: hidden`, which hid every tab
  past the first when the column narrowed) and the new-chat button is pinned
  outside the scroller.

## Headless and remote deployment (2026-08-24)

The daemon was already headless (no GUI deps) and the remote client/server
split already worked. Deployment was what did not: the pieces below are the gap
between "the architecture supports a server" and "an operator can stand one up".

- **Packaging shipped the CLI without the daemon.** `.deb`/`.rpm` (nfpm), the
  AppImage AppDir, and the Flatpak all installed only `archductor`, so
  `service install` failed at `archcar is not on PATH` and every command fell
  back to a sidecar it could not find. The tarball, AUR, Nix, and Homebrew were
  already correct. `crates/cli/tests/publish_workflow.rs` now asserts every
  packager ships `archcar`, the same way it already guarded icons and fonts.
- **The systemd unit died at logout.** `systemctl --user enable --now` gives a
  unit that stops when the user's last login session ends, which on an
  SSH-managed server means the daemon exits with the connection. Install now
  runs `loginctl enable-linger` and reports the outcome as
  `ServiceStatus.boot_persistent`; a failure comes back as a warning carrying
  the `sudo` command. macOS has no agent-level equivalent — a LaunchAgent
  starts at login — so it reports `false` plus a warning rather than implying
  boot-start it does not have.
- **launchd only bootstrapped into `gui/<uid>`.** Over SSH with nobody at the
  console there is no GUI domain and `bootstrap` fails outright. `start`/`stop`
  now try `gui/<uid>` then `user/<uid>`, and `status` checks both domains.
- **The units carried no PATH.** launchd hands a job
  `/usr/bin:/bin:/usr/sbin:/sbin`; a systemd user unit is barely richer. Neither
  can see Homebrew, a version manager, or `~/.local/bin`, so a service-installed
  daemon reported "running" and then failed every session at "command not
  found". Install probes the user's login shell (`-l -c`, POSIX shells only —
  fish/nu `$PATH` is a list) and unions it with the process PATH and the
  well-known install dirs, dropping directories that do not exist. The value is
  recorded as `PATH` in the unit and XML-escaped, since a `&` in a path
  produces a plist launchd silently refuses.
- **Restart semantics diverged.** systemd `Restart=on-failure` never restarted a
  clean `exit(0)` while launchd `KeepAlive` always did. Now `Restart=always`
  with `StartLimitIntervalSec=60`/`StartLimitBurst=10` in `[Unit]` so a crash
  loop cannot wedge the unit in `failed`, and `ThrottleInterval` on the plist.
- **`service doctor`** (core `service::doctor`, archcar `service_doctor`, CLI
  `archductor service doctor`, a "Check daemon environment" button on the
  desktop Background service card) resolves `git`, `gh`, and every chat-launchable
  agent CLI against the PATH recorded in the unit rather than the caller's.
  `archductor doctor` probes the shell, which is exactly the environment that is
  not in question.
- **`archductor service setup`** is the headless bootstrap: install, provision
  the token, run the environment check, print the client `remote connect` line.
  `archductor mcp setup` keeps its MCP-client framing over the same shared path.
- Install refuses a binary inside a temporary mount (`/tmp/.mount_*`), which is
  what an AppImage would otherwise write into a unit that breaks at next boot.
- README gained a "Headless and remote setup" section (previously the only
  recipe lived in `docs/api.md`), and `docs/api.md` documents linger, the
  recorded PATH, and `service_doctor`.

Three of these came out of the Linux verification rather than the code read,
and all three only bite the non-interactive case:

- **Linger has to be enabled before `systemctl --user`, not after.** Enabling it
  is what starts the user manager; without one there is no bus to talk to, so
  the original ordering worked from an SSH login (PAM had already started a
  manager) and failed everywhere else.
- **`systemctl --user` needs `XDG_RUNTIME_DIR`.** PAM sets it for a login
  session and nothing sets it for a provisioning script, a cron job, or
  `docker exec`. All `systemctl --user` calls now point at `/run/user/<uid>`
  when the environment does not, which linger guarantees exists.
- **"Failed to connect to bus: No medium found" now explains itself.** That is
  what a caller with no session and no linger gets, and it says nothing about
  either. Install turns it into the `sudo loginctl enable-linger <user>` command
  plus why sudo is needed here and not over SSH. `current_user_name` falls back
  to `id -un` because `USER` is unset in exactly those contexts.

`archductor archcar service-status` / `service-doctor` expose both over the
protocol, so a client connected to a remote daemon diagnoses *the server*.
`archductor service doctor` is inherently local — it reads a unit file — and
would otherwise answer for the laptop.

Verified on macOS: 911 core tests including 17 in `service.rs` (unit rendering,
restart semantics, PATH merge order, XML escaping, temporary-mount refusal,
doctor resolution against a supplied PATH and its verdict), the packaging guard,
458 desktop tests, `tsc --noEmit`, `pnpm build`, clippy and fmt clean, plus a
live launchd install/status/uninstall smoke in a scratch `HOME` (bootstrapped
into `gui/501`, PATH baked in, removed with no residue) and a `service doctor`
run resolving `gh` at `/opt/homebrew/bin/gh` and `claude` at
`~/.local/bin/claude` — both invisible to launchd's default PATH, which is the
bug.

Verified on Linux, in a privileged systemd container with a real PID 1 and an
unprivileged user, driven over `docker exec` so there is no login session:

- linger off → install fails with the actionable `enable-linger arch` message
  rather than the raw bus error;
- linger on → install succeeds with `boot_persistent=true`, and the unit carries
  `Environment=PATH=/home/arch/.local/bin:…`;
- `/proc/<mainpid>/environ` on the *running* daemon confirms that PATH reached
  the process, and `service doctor` resolves `gh` and `claude` out of
  `~/.local/bin` — a directory absent from systemd's default user PATH;
- stripping the `Environment=PATH=` line reproduces the old unit, and doctor
  then reports `MISSING gh` against the manager default, which is the
  before-picture for this whole change;
- `Restart=always` brings the daemon back from both `SIGKILL` and `SIGTERM`
  (the clean exit `on-failure` would have left down);
- `service setup --listen 0.0.0.0:7420` prints the token, the public-bind
  warning, and the client `remote connect` line; a client then connects over the
  TCP listener, drives a real RPC, and a wrong token is refused with
  `archcar authentication failed`;
- `service uninstall` disables the unit, removes the file, leaves no archcar
  process, and deliberately leaves linger alone.

Deliberately not built here: a Windows service (`ServiceManager::detect` still
returns `Unsupported`, so `archcar.exe` ships in the Windows ZIP with nothing to
keep it alive) and TLS for the remote listener. The transport remains one shared
bearer token in cleartext with no per-client identity and no handshake rate
limit; a non-loopback listener still requires a VPN, SSH tunnel, or TLS proxy.

## Windows service and the SSH transport (2026-08-24)

The two items the headless pass deliberately left open.

### Windows background service

`ServiceManager::detect` returned `Unsupported` on Windows, so `archcar.exe`
shipped in the release ZIP with nothing to keep it alive. There is now a
`ScheduledTask` variant backed by a per-user Task Scheduler logon task.

- **Not an SCM service** on purpose: that needs an administrator and a
  service-control handler compiled into archcar, and buys nothing for a tool
  that runs as one user against that user's repositories.
- **A launcher script carries the environment.** A scheduled task's action has
  no environment block, so install writes
  `%APPDATA%\archductor\archcar-service.cmd` with `set "PATH=…"` and the listen
  address, and the task runs `cmd /c` on it. The launcher runs archcar in the
  foreground rather than `start /B`, so the task's own process stays alive as
  long as the daemon and Task Scheduler's restart rules apply to the daemon
  instead of to a launcher that exited immediately.
- **Two restart mechanisms.** `RestartOnFailure` only fires on a non-zero exit —
  the same hole `Restart=on-failure` leaves on systemd. A one-minute repeating
  logon trigger plus `MultipleInstancesPolicy=IgnoreNew` closes it: the retry is
  a no-op while the daemon is alive and becomes the restart when it is not.
- The task definition is written as **UTF-16LE with a BOM**, because
  `schtasks /Create /XML` rejects UTF-8 and says nothing about encoding.
- `boot_persistent` is false with a warning: running while logged off means
  storing the account password in Task Scheduler, which install will not do.

### SSH transport

The remote transport was a shared bearer token in cleartext. `ssh://` is now a
first-class alternative: the client runs
`archductor archcar stdio-proxy` on the far side over ssh, the proxy connects to
the server's own local socket, and the two pump bytes at each other — the shape
`git` over ssh and `docker -H ssh://` use.

**TLS was considered and not built.** It would have encrypted the channel while
leaving the single shared credential and the open port in place. SSH removes all
three problems using authentication the server already runs: encryption from
sshd, a distinct identity per client, revocation by editing `authorized_keys`,
and no listener at all. It also avoids adding a crypto stack and its C build
dependencies to a workspace that has to build on MSYS2 windows-gnu, musl, and
several distro families. The TCP listener stays for loopback and trusted
networks, with its warning unchanged.

- `ssh://[user@]host[:port][/path/to/archductor]`. The destination goes to `ssh`
  verbatim, so `~/.ssh/config` aliases, jump hosts, and per-host keys work. The
  program path is settable because `ssh host <command>` runs a non-interactive
  shell that often skips the profile adding `~/.local/bin` to PATH.
- `ArchcarEndpoint::Ssh` / `ArchcarStream::Ssh` alongside the existing variants;
  `is_remote()` replaces the variant matches that used to mean "not local", so a
  new transport cannot silently fall into a local-only branch. `remote status`
  had exactly that bug during the smoke and now reports the transport.
- Profiles: an `ssh://` entry saves and loads with a blank token; the TCP
  transport still refuses one.
- The proxy always talks to the *local* daemon, bypassing any remote profile the
  server itself may have saved from being used as a client, and spawns the
  sidecar if it is not already up.
- ssh's stderr is drained on a thread and reported when the stream ends early,
  after a bounded wait for the child — reading it immediately raced the drain and
  surfaced the "Permanently added … to the list of known hosts" warning instead
  of "Permission denied (publickey)".
- The Electron main process speaks the same transport (`Duplex` in place of
  `net.Socket`, `parseSshAddress`/`sshArgs` mirroring the Rust), so the app
  follows an `ssh://` profile like the CLI does.

Verified: 917 core tests, 465 desktop tests, `tsc --noEmit`, clippy, fmt, a
Windows cross-check (`cargo check --target x86_64-pc-windows-gnu` under mingw),
and a two-container SSH smoke on a Docker network — a client holding only the
`archductor` CLI (no `archcar` binary, no repo) connected over `ssh://` to a
server running sshd, then added a repository, created a workspace, and read back
`service doctor` describing the *server's* PATH (`gh` at `/home/arch/.local/bin`,
which exists only there). `ss -ltnp` on the server showed port 22 and no archcar
listener. Revoking `authorized_keys` produced
`ssh transport failed: Permission denied (publickey)`, and restoring it worked
again immediately.

Not verified: the Windows service on a real Windows host — it is unit-covered
(launcher contents, task XML, UTF-16 encoding, temp-path refusal) and
cross-compiles, but no `schtasks` call has been executed. CI's Windows job builds
and smokes the CLI; it does not install the task.

## Workbench layout editing (2026-08-29)

The fixed four-region workbench is gone. The layout is a recursive split tree —
`split(row|column, childA, childB, ratio)` down to leaves that each hold a tab
list — plus an explicit edit mode reached from the Layout menu or `mod+shift+l`.
Regions, `Stack`, `defaultRegion`, `clampRegionSize`, the device-local layout
prefs, and the panel grip button were deleted rather than kept alongside.

Suite at `765a544`: `tsc --noEmit` clean, 79 desktop test files / 577 tests
passed, `pnpm build` green.

### Verified in the real Electron window

Playwright against `dist-electron/main.js` on macOS, 1600x1000, with
`XDG_DATA_HOME`/`XDG_STATE_HOME` on a scratch dir and a seeded repo and
workspace, so the real database was never touched. Screenshots for each check
are in `/tmp/wbsmoke/shots/` — they are under `/tmp` and are not durable; the
per-check numbers below are the durable record.

- **No grip button exists in either mode.** A DOM sweep for a `grip` class or a
  grip/drag-handle/move-panel/reorder label returns `[]` in both modes, and no
  loaded CSS rule matches `/grip/i`.
- **Outside edit mode a tab-bar press-and-drag moves nothing.** No drag ghost,
  no drop preview, no `body.panel-dragging`, and the serialized tree is
  byte-identical before and after. Plain tab clicks still switch panels. The tab
  bar deliberately has no `pointerdown` handler at all outside edit mode, which
  is why.
- **Both entry points into edit mode work** and produce the same toolbar —
  `role="toolbar"`, `aria-label="Editing layout"`, buttons `Add panel`,
  `Revert changes`, `Done`.
- **A drag to a leaf's right edge previews exactly the right half.** Chat leaf
  `{420, 79, 731x921}`, live preview `{785.48, 79, 365.48x921}` against the
  ideal `{785.5, 79, 365.5x921}`. Releasing splits that leaf and the panel takes
  the half it was shown.
- **A drag onto a tab bar shows a 2px caret, not a half-leaf.** Measured
  `{x 1252.88, y 190.4, 2x40}`, sitting on the `changes` tab's left edge, i.e.
  between Files and Changes; the drop inserted at index 2. A preview rect is
  still drawn for a tab drop, but it is the leaf's whole content area below the
  bar, not a half.
- **Revert restores the entry snapshot exactly.** After a drag split, a hide,
  and a collapse, `Revert changes` produced a tree string-identical to the one
  captured at edit-mode entry, node ids included.
- **Escape priority is right.** With a drag in flight Escape kills only the drag
  (ghost and preview gone, tree unchanged) and edit mode stays up; with no drag
  in flight Escape exits edit mode.
- **A collapsed leaf in a row split really does become a rail.** `flex: 0 0 36px`,
  `offsetWidth` 36, `scrollWidth` 36, sibling 695 of 731. The old failure — the
  collapsed leaf resolving to the tab strip's max-content width and refusing to
  shrink — does not reproduce. jsdom could not have shown this; it does no
  layout.
- **The Code preset's PR strip renders at its stated ratio.** 115.1px of a 960px
  column = 0.1199, not the 0.256 the width-min table used to clamp it to.
- **A created split survives a full app restart.** Not a renderer reload: the
  Electron process was closed and relaunched against the same scratch dirs, and
  the nested row split came back with the same node ids and ratios under the
  forked `Code (edited)` preset.

### Two real bugs the unit tests cannot see

Both were found only by driving a real pointer, and both are open.

**Every click inside a tab bar is swallowed in edit mode.** In edit mode
`PanelLeaf` puts `onPointerDown` on the whole `.workbench-tablist`, and
`PanelDndController.begin` calls `setPointerCapture` on that bar. Chromium
retargets the following `click` to the capture element, so a capture-phase
listener sees every edit-mode click arrive at
`DIV.workbench-tablist`, never at the button under the cursor. In edit mode this
kills tab switching, every `Hide <panel>` close button, and every
`Collapse panel` button. Confirmed with an isolated repro in the same renderer:
with a parent capture the child button's click never fires, without it it does.
jsdom stubs `setPointerCapture` and `fireEvent.click` targets the button
directly, so the Task 9 tests pass while the affordances are dead.

**The Add panel menu closes before its own click lands.** `LayoutEditBar`
registers a `once` `pointerdown` listener on `window` that closes the menu
unconditionally; the menu's `stopPropagation` guard is on `click`, the wrong
event. Measured: between `mouse.down()` and `mouse.up()` on a menu item the item
count is already 0, so `addPanel` is never called. A synthetic `element.click()`
on the same item does add the panel, which is how "closed panel appears in the
add list, and adding it back puts it in the layout" was confirmed at all.

Because of the first bug, the collapse for the rail measurement and the add-back
for the panel list had to be fired with a synthetic `element.click()`. The
geometry and tree state measured afterwards are real; only the input path was
worked around, and that is exactly what the two bugs are.

Closing a panel *is* reachable by mouse today: right-clicking a tab opens a
context menu with `Hide <panel>`, and that path works, because a secondary
button never starts a drag.

### Not verified

Keyboard-only operation of the edit-mode buttons (untested — it may well work,
since the bug is pointer-specific). Any platform but macOS, any window size but
1600x1000. The GTK client, which this plan did not touch. Multi-client
propagation of an edited preset — only one client was ever connected. Dragging a
split's resize handle; the handles were located and measured but not dragged.

One expectation in the original Task 10 brief could not be performed as written:
it asked that entering edit mode show "the edit bar and split handles". Split
handles are not edit-mode chrome — `LayoutNodeView` renders them whenever a
split has no collapsed child, and `.workbench-split`'s children are
`[child, resize-handle, child]` identically in both modes. There is nothing
about handles that changes on entering edit mode.

### Re-verification after the pointer-capture and Add-panel fixes (2026-08-29)

The two bugs above are fixed: `PanelDndController.move` now defers
`setPointerCapture` until the 4px drag threshold is actually crossed
(`PanelDndController.ts`), and `LayoutEditBar`'s outside-click dismiss checks
containment instead of firing unconditionally on the opening `pointerdown`.
Split resize handles also changed since the note above — `LayoutNodeView` now
gates `SplitHandle` behind `layoutStore.editing()` as well as
`!anyCollapsed()`, so outside edit mode there is no handle in the DOM at all.

Regression risk this run was built to close: the unit test for the
pointer-capture fix stubs `setPointerCapture` as a no-op in jsdom, so it would
pass even if the bug came back. Re-verified live in the real Electron window,
same recipe as before (fresh scratch `XDG_DATA_HOME`/`XDG_STATE_HOME` under
`/tmp`, seeded via the CLI, no real data touched), with the added constraint
that every check below used only real mouse input — `locator.click()` or
`mouse.move`/`down`/`up` — never a synthetic `element.click()`. Screenshots in
`/tmp/wbverify/shots/` (not durable).

All nine checks passed:

1. **Real click switches tabs.** Clicking `Files` in a 4-tab leaf made it the
   sole active tab.
2. **Real click on a tab's `Hide <panel>` button removes it.** Hiding `Checks`
   left the leaf's panel list `[summary, files, changes]`.
3. **Real click on `Collapse panel` collapses the leaf.** The chat leaf (a row
   split child) went from `w=731` to the `36px` rail, `collapsed=true`.
4. **Real clicks open Add panel and re-add a hidden panel.** `Checks` appeared
   in the Add-panel list after being hidden, and a real click on it put it back
   in a leaf's panel list (it landed on the last-focused leaf, not necessarily
   the one it was hidden from — that's `addPanel` targeting the focused leaf,
   not a bug).
5. **A real drag past 4px to a leaf's right edge previews and splits.**
   Mid-drag state was `ghost=1, preview=1, caret=1, body.panel-dragging=true`;
   releasing over the target produced a new row split with the dragged panel
   occupying the new leaf.
6. **Press-and-release with no movement is a plain click.** Ghost/preview/caret
   counts were 0 before, during, and after; the tab still activated normally.
7. **Press, move 2px, release stays below the 4px threshold.** Same all-zero
   drag state throughout; the tab still activated.
8. **Split resize handles are edit-mode-only and functional.**
   `.resize-handle-split` count was 0 outside edit mode, 1 inside. Dragging the
   handle 100px moved a real boundary: one leaf's rect went from
   `w=571.5` to `w=471.6` (its neighbor gaining the difference).
9. **Sidebar resizing (a separate, pre-existing mechanism) still works outside
   edit mode.** The sidebar started pinned to its `aria-valuemax` (420px, this
   window's cap), so the drag direction was reversed to demonstrate movement:
   dragging the handle -100px took the sidebar from `420px` to `320px`.

One test-construction wrinkle worth recording, not a product bug: at a 448px
leaf width a tab's `Hide` close button visually overlaps the right two-thirds
of its own tab's hit box (the squeezed-label issue already noted above as
cosmetic). A `locator.click()` aimed at a tab's bounding-box center lands on
the close button instead and Playwright's actionability check refuses to
proceed. Real per-check clicks were aimed at the tab's left edge instead,
which is where a user aiming at the visible label text would land. This is
the same cosmetic squeeze already on record, just now observed to have a
functional edge at this width, and it was not fixed as part of this
verification-only pass.

Not re-verified: keyboard-only operation, any platform but macOS, the GTK
client, multi-client propagation, and drag-based ratio changes on the row
split created mid-run by check 5 (only the pre-existing column split's handle
in check 8 was drag-tested, and it happened to become a row split's handle
after check 5 restructured the tree — the check adapted to whichever handle
survived rather than a specific one).

## Headless Linux setup papercuts (2026-09-03)

Validated the packaged-Linux, many-daemons setup path for the first time, in a
privileged `debian:bookworm` container with real PID-1 systemd running amd64
binaries (the target architecture), driven over `docker exec` — which has no
login session, no `XDG_RUNTIME_DIR`, and no `USER`, i.e. the provisioning case
an interactive SSH test hides. See [[systemd-service-smoke-recipe]].

### Confirmed working, end to end

- `service setup` installs the systemd user unit, enables it, and reports
  `boot_persistent=true`.
- PATH baking is real: the login-shell PATH is recorded in the unit and the
  daemon process genuinely receives it, read from `/proc/<MainPID>/environ`
  rather than from anything the process reports about itself.
- `doctor` detects the distro and prints the exact `apt install` line.
- The full loop under the managed service: `repo add`, `workspace create`,
  `status`.
- macOS client → Linux daemon over `ssh://arch@host:2222`: `remote connect`,
  `remote status`, `archcar workspaces`, and `archcar service-status` /
  `service-doctor` correctly answering *for the server*.

### Fixed in this pass

Seven papercuts, all on the path walked on every new machine:

1. `service setup` exited 0 when service install failed, so a provisioning
   script could not tell. It now returns `DaemonOutcome::Failed` and exits
   non-zero.
2. After a failed install it still printed `archcar listens on …`, the token,
   and the `remote connect` line — instructions for a listener that was not up.
   The connect block is now suppressed unless there is something to connect to.
3. The failure message ended in an orphan sentence fragment (`start archcar
   yourself, then rerun with --no-service`) with no prefix.
4. `doctor_verdict` unconditionally said missing tools were "on your PATH but
   not on the service's; reinstall". That advice cannot fix a tool that is not
   installed at all, which was the actual case. Rows now carry `host_resolved`
   alongside `resolved`, and the verdict distinguishes "reinstall the unit" from
   "install the tool", naming only the tools that caused a problem — an absent
   optional agent CLI is only worth mentioning when *no* agent resolved.
5. Neither binary had `--version`. With a daemon per machine, version skew
   between a client and its remote daemon was invisible. Both have it now;
   `archcar` hand-matches the flag rather than taking a clap dependency.
6. The first `remote connect ssh://` to any new host failed with a bare `Host
   key verification failed.` — unavoidable, since the transport passes
   `BatchMode=yes` so ssh refuses instead of prompting. `ssh_failure_hint` now
   turns that (and `Permission denied`, and a missing far-side `archductor`)
   into the exact command that fixes it. Mirrored in
   `desktop/electron/archcar.ts` as `sshFailureHint`, because the app spawns its
   own ssh and hit the identical wall.
7. Found while verifying 1–6: `enable-linger` immediately followed by `service
   setup` races the user manager's start, and `explain_start_failure` suppressed
   its guidance whenever linger was already on — leaving a bare D-Bus error.
   That branch now says the manager has not started yet and gives
   `sudo systemctl start user@<uid>`.
8. Found while verifying 7: `linger_enabled()` shells out to `loginctl
   show-user`, which fails with "User ID N is not logged in or lingering" in
   precisely the state being diagnosed — so linger read as *off* while
   `/var/lib/systemd/linger/<user>` existed, and the installer told an operator
   to enable something already enabled. It now falls back to the marker file.

Two of these were caught by their own tests rather than by the container: the
first draft of the verdict listed every absent optional agent as something to
install, and a second draft let a reinstallable `gh` suppress the advice about
missing agents entirely. Both are independent problems with independent fixes,
and the verdict now keeps them independent.

Every fix was verified by following its own advice verbatim on the real path —
`ssh-keyscan …`, `sudo systemctl start user@1000`, and `archductor service
install` each turned the failure they were printed for into a success.

### Not covered by this pass

- The Electron app against a remote daemon. Only the CLI was driven over SSH.
- A live agent session on Linux; the container has no `gh` or agent CLI.
- Packaged `.deb`/AppImage install. Raw binaries were installed by hand; the
  `nfpm.yaml` and `electron-builder.yml` paths remain unexercised.
- `pty_session_resize_updates_child_terminal_size` failed once under a full
  parallel `cargo test --workspace` run and passed in isolation. Pre-existing
  flake, unrelated to this work, not investigated.

### Stale docs corrected

README listed the command palette, force-push, Linear-sourced workspace
creation, and prompt-pack switching as unported to the desktop app. All four
are present (`CommandPalette.tsx`, `WorkspaceIntel.tsx:728`,
`CreateWorkspaceForm.tsx:77`, `Settings.tsx`). PR review-thread resolve/reopen
is the one that really is CLI-only.

## Chat forking and cross-daemon workspace import (2026-09-04)

Two features from Conductor's per-message overflow menu and the multi-machine
setup this repo is built around.

### Fork a chat (Conductor's "Fork to new tab" / "Fork to new workspace")

`WorkspaceStore::fork_chat_thread` copies a conversation up to a chosen point
into a fresh thread. Design decisions worth keeping:

- **A fork is a new provider session, not a resumed one.** `native_thread_id` is
  left null because no provider here exposes "resume this rollout from message
  N". The carried rows are real `chat_messages` so the new chat reads as a
  continuation, and `fork_transcript_context` replays them to the agent on its
  first turn. Provider, model, and harness metadata are inherited.
- **Two ways to say "up to here"** (`ForkCutoff`): the CLI holds
  `chat_messages.id`, while the desktop timeline is projected from *provider
  events* and only knows the global `timeline_seq`. Both counters share
  `chat_timeline_seq`, so they compare. `ArchcarProjectionItem` now carries
  `timeline_seq` for exactly this.
- **The cutoff compares `(COALESCE(timeline_seq, id), id)`**, the same two-part
  key the timeline query orders by. Sequence alone is not enough — a row
  predating `timeline_seq` backfill falls back to its id, which can tie with
  another row's sequence, and a tie dragged the rest of the conversation into
  the fork. Found by a live smoke whose hand-seeded rows all had `timeline_seq`
  0; kept honest by `forking_cuts_correctly_when_timeline_sequences_tie`.
- **Fork to new workspace branches off the source workspace's own branch**, not
  the repository default: a fork continues the work the conversation is about.
  `fork_workspace_defaults` derives name and branch in core so the CLI and the
  app cannot drift, and uses one suffix for both so `checkout-fork-2` never
  lands on `lc/checkout-fork-3`.

Surfaces: `archductor archcar fork-chat <thread> [--through-message-id N |
--through-timeline-seq N] [--new-workspace]`, and a per-message overflow menu in
the desktop timeline (`MessageActions.tsx`) reusing the global context menu, so
it is keyboard-reachable. An item with no `timeline_seq` gets no menu rather
than one that would silently fork the whole conversation.

### Import a workspace from a remote daemon

`archductor remote import <workspace> [--from <client>] [--thread-id N]
[--clone-into <dir>]`, and "Copy to this machine" on a workspace's right-click
menu in the app (shown only while a remote client is selected).

- **The client owns the orchestration; the daemons never talk to each other.**
  Reads go to the remote, and the single write goes to the local daemon —
  `ArchcarClient::local` in the CLI, `bridge.requestLocal` / `sendLocal` in the
  app. Using the profile-following path for the write would recreate the
  workspace on the machine it came from, which is the bug the whole feature
  exists to avoid; `actions.test.ts` asserts the split.
- **Repositories are matched by clone URL**, not path: a remote daemon's
  `root_path` means nothing on this filesystem. `normalize_remote_url` reduces
  `git@github.com:me/app.git`, `https://github.com/me/app`, and a URL carrying
  an OAuth token to the same key. `ArchcarRepositorySummary` gained `remote_url`.
- **`--clone-into` exists because of a papercut found in the smoke.** Without a
  local clone the import stops and asks — the daemon has no business picking a
  directory on someone's disk. But the first error told the user to run
  `archductor repo add`, which is *refused while a remote profile is active*,
  i.e. exactly then. The flag makes the first-time flow one command, and the
  message now names it.
- Imported conversations reuse the fork's message source, so an imported chat
  replays its history to the agent by the same path a forked one does.

### Verified

- Rust: 1032 tests, `cargo test --workspace` exit 0; clippy and fmt clean.
  Desktop: 616 tests across 80 files, `tsc --noEmit` clean.
- Live socket smoke for forking (isolated daemon under `/tmp/forksmoke`): fork
  to a new tab by message id and by timeline seq both carried 4 of 5 transcript
  messages and excluded the control row; fork to a new workspace created
  `checkout-fork` on `lc/checkout-fork` as a real worktree, and a second fork
  produced `checkout-fork-2` on `lc/checkout-fork-2`.
- Live **two-daemon** smoke for import: two daemons with separate XDG roots and
  two clones of one bare origin. Importing `parser` from the TCP-connected
  daemon created a real local worktree on `lc/parser` against the *other* clone
  (registered under a different name, `app-local`) and carried a 3-message
  chat. A third daemon with no clone produced the refusal, and rerunning with
  `--clone-into` cloned, registered, and imported in one command.

### Not covered

- No MCP tools for either feature; MCP exposes a curated subset.
- The desktop fork menu was verified by unit tests and typecheck, not by
  driving the real Electron window ([[electron-ui-smoke-recipe]]).
- Import assumes the branch exists on the shared remote or locally; a branch
  that only ever lived in the remote worktree is not pushed for you.

## macOS signing + notarization (2026-09-21)

Release dmg/zip are now signed with the Developer ID Application identity
(team UM8FW24DFH), hardened-runtime with `desktop/build/entitlements.mac.plist`
(JIT, unsigned exec memory, dyld env vars, no library validation — Electron +
the Rust sidecars need all four), and notarized in CI. This unblocks macOS
self-update: Squirrel.Mac installs from the zip target, which
`electron-builder.yml` now also builds and the release workflow uploads
alongside `latest-mac.yml`.

- CI: the mac package step imports the cert from `MACOS_CERT_P12_BASE64` /
  `MACOS_CERT_PASSWORD` (electron-builder reads base64 straight from
  `CSC_LINK`) and notarizes with `APPLE_ID` / `APPLE_APP_SPECIFIC_PASSWORD` /
  `APPLE_TEAM_ID`. The step fails fast if the cert secret is missing rather
  than shipping an unsigned mac build that would strand updaters.
- `desktop/electron/macSigning.test.ts` pins the contract (hardened runtime,
  notarize, zip target, entitlement keys, workflow globs + env).
- Verified locally: signed build shows `flags=0x10000(runtime)`, Developer ID
  authority chain, entitlements baked, sidecars signed, `codesign --verify
  --deep --strict` clean; `spctl` says "Unnotarized Developer ID" as expected
  pre-CI. Full notarization only runs in CI where the Apple ID secrets live.
- Known gap: macos-14 runner builds arm64 only, so Intel Macs still have no
  installable artifact; adding x64 means cross-building the Rust sidecars.
