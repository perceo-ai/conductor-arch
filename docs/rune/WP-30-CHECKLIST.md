# WP-30 parity checklist

One row for every row in [Part 1 of `PARITY.md`](PARITY.md#part-1-feature-inventory),
sections 1.2 to 1.8. Section 1.1 lists what the Electron app never had, so
it has no rows here.

The order at the end is fixed by the owner. When no row below says `todo`
or `fail` and every CI lane is green, the side-by-side dev build is made
and the owner uses it next to the Electron app. The switch-over (moving
`desktop/` to `archive/desktop/`, and the v1.0.0 release changes) is
prepared as a draft and waits for the owner's explicit go-ahead.

`tests/quality/parity_checklist.rs` keeps this file in step with Part 1: it
fails when a Part 1 row has no row here, when an ID or name drifts, or when
a row claims a result without proof.

## How to fill in a row

Edit only the rows in your own slice's section, and only the Result, Proof
and Notes cells. Don't reorder rows or change an ID, a name or a package.
If a row belongs in another slice, say so in Notes and tell the lead
(slice E) instead of moving it.

| Result | Meaning | Proof must hold |
|---|---|---|
| `todo` | Not checked yet | Nothing |
| `pass` | Rune does what the row says, and an automated test exercises it | The test, as `path::test_name` relative to `crates/rune-desktop/`, or a snapshot path |
| `changed` | Rune differs on purpose, and a test covers the new behavior | The test, as for `pass`. Notes says what changed and why, and the difference is also listed under [Intentional differences](#intentional-differences) |
| `manual` | Cannot be automated (screen reader, real-window performance, OS integration) | A link to the entry under [Manual checks](#manual-checks) with the steps and the recorded result |
| `fail` | Rune does not do it yet | The issue link. Every `fail` has an issue; none is dropped silently |

A test counts when it exercises the behavior: scripted input through
`testing::Harness`, a daemon round trip against the fake daemon, or a
snapshot of a state that only the behavior can produce. A test that only
renders the screen does not count. Where one row covers several behaviors,
list one test per behavior, separated by `<br>`.

A row with both automated and manual parts is `pass` with the manual part
linked in Notes.

## Slice A: chat and Archductors

Packages WP-09 to WP-14, WP-23. 26 rows.

| ID | Part 1 row | Package | Result | Proof | Notes |
|---|---|---|---|---|---|
| 1.2.14 | OS notifications | WP-14 | todo | | |
| 1.2.15 | Do-not-disturb | WP-14 | todo | | |
| 1.4.01 | Chat tabs | WP-12 | todo | | |
| 1.4.03 | Timeline data | WP-09 | todo | | |
| 1.4.04 | Virtualization | WP-09 | todo | | |
| 1.4.05 | Follow bottom and anchoring | WP-09 | todo | | |
| 1.4.06 | Message rail | WP-09 | todo | | |
| 1.4.07 | Generation loader | WP-09 | todo | | |
| 1.4.08 | Row types | WP-10 | todo | | |
| 1.4.09 | Card details | WP-10 | todo | | |
| 1.4.10 | Images | WP-10 | todo | | |
| 1.4.11 | Markdown | WP-09 | todo | | |
| 1.4.12 | File chips | WP-10 | todo | | |
| 1.4.13 | Fork | WP-12 | todo | | |
| 1.4.14 | Find in chat | WP-13 | todo | | |
| 1.4.15 | Composer input | WP-11 | todo | | |
| 1.4.16 | Mentions | WP-11 | todo | | |
| 1.4.17 | Paste attachments | WP-11 | todo | | |
| 1.4.18 | Controls | WP-11 | todo | | |
| 1.4.19 | Sending | WP-11 | todo | | |
| 1.4.20 | Drafts | WP-11 | todo | | |
| 1.4.21 | New-chat intro | WP-12 | todo | | |
| 1.4.22 | Interactions | WP-13 | todo | | |
| 1.4.23 | Busy state and chime | WP-14 | todo | | |
| 1.4.24 | Watch digest card | WP-10 | todo | | |
| 1.6.05 | Archductor | WP-23 | todo | | |

## Slice B: workspace view

Packages WP-07, WP-08, WP-15 to WP-19. 17 rows.

| ID | Part 1 row | Package | Result | Proof | Notes |
|---|---|---|---|---|---|
| 1.3.06 | Workspace panes | WP-07 | todo | | |
| 1.3.07 | Top bar | WP-07 | todo | | |
| 1.3.08 | Workbench layout | WP-08 | todo | | |
| 1.3.09 | Layout edit mode | WP-08 | todo | | |
| 1.4.02 | File tab | WP-16 | todo | | |
| 1.5.01 | Files | WP-16 | todo | | |
| 1.5.02 | File viewer | WP-16 | todo | | |
| 1.5.03 | Review comments | WP-15 | todo | | |
| 1.5.04 | Diff | WP-15 | todo | | |
| 1.5.05 | Changes | WP-15 | todo | | |
| 1.5.06 | Checks | WP-17 | todo | | |
| 1.5.07 | PR strip | WP-17 | todo | | |
| 1.5.08 | Review button | WP-17 | todo | | |
| 1.5.09 | Summary | WP-19 | todo | | |
| 1.5.10 | Context | WP-19 | todo | | |
| 1.5.11 | Todos, Checkpoints, Processes, Timeline | WP-19 | todo | | |
| 1.5.12 | Terminal dock | WP-18 | todo | | |

## Slice C: navigation and global flows

Packages WP-04, WP-06, WP-20 to WP-22. 13 rows.

| ID | Part 1 row | Package | Result | Proof | Notes |
|---|---|---|---|---|---|
| 1.2.19 | `gh` and `git` calls from the app | WP-20 | todo | | |
| 1.3.01 | Pages | WP-07 | todo | | |
| 1.3.02 | Sidebar | WP-06 | todo | | |
| 1.3.03 | Workspace row | WP-06 | todo | | |
| 1.3.04 | Peeks | WP-06 | todo | | |
| 1.3.05 | Client switcher | WP-06 | todo | | |
| 1.3.10 | Command palette | WP-04 | todo | | |
| 1.3.11 | Shortcuts | WP-04 | todo | | |
| 1.3.13 | Dialogs | WP-20 | todo | | |
| 1.6.01 | Dashboard | WP-21 | todo | | |
| 1.6.02 | History | WP-21 | todo | | |
| 1.6.03 | Attention | WP-22 | todo | | |
| 1.6.04 | Achievements | WP-22 | todo | | |

## Slice D: settings and hosts

Packages WP-24 to WP-27. 12 rows.

| ID | Part 1 row | Package | Result | Proof | Notes |
|---|---|---|---|---|---|
| 1.2.11 | Tailscale discovery | WP-26 | todo | | |
| 1.2.12 | Phone pairing QR | WP-27 | todo | | |
| 1.2.18 | macOS file access | WP-27 | todo | | |
| 1.3.14 | Setup gate | WP-27 | todo | | |
| 1.3.16 | Cross-daemon moves | WP-26 | todo | | |
| 1.7.01 | General | WP-24 | todo | | |
| 1.7.02 | Appearance | WP-25 | todo | | |
| 1.7.03 | Clients | WP-26 | todo | | |
| 1.7.04 | Agents | WP-27 | todo | | |
| 1.7.05 | Usage | WP-27 | todo | | |
| 1.7.06 | Repository behavior | WP-24 | todo | | |
| 1.7.07 | Advanced | WP-24 | todo | | |

## Slice E: foundation, window and switch-over

Packages WP-01 to WP-03, WP-05, WP-28, WP-29. 24 rows.

| ID | Part 1 row | Package | Result | Proof | Notes |
|---|---|---|---|---|---|
| 1.2.01 | Main window | WP-28 | todo | | |
| 1.2.02 | Drag regions | WP-28 | todo | | |
| 1.2.03 | Keeps running hidden | WP-28 | todo | | |
| 1.2.04 | Lifecycle | WP-28 | todo | | |
| 1.2.05 | Focus signal | WP-28 | todo | | |
| 1.2.06 | Daemon sidecar | WP-01 | todo | | |
| 1.2.07 | Transports | WP-01 | todo | | |
| 1.2.08 | Framing | WP-01 | todo | | |
| 1.2.09 | Daemon selection | WP-01 | todo | | |
| 1.2.10 | Saved clients | WP-01 | todo | | |
| 1.2.13 | Folder picker | WP-28 | todo | | |
| 1.2.16 | Open external | WP-28 | todo | | |
| 1.2.17 | Link policy | WP-28 | todo | | |
| 1.2.20 | App updater | WP-29 | todo | | |
| 1.2.21 | Logging | WP-01 | todo | | |
| 1.2.22 | Packaging | WP-29 | todo | | |
| 1.3.12 | Context menus | WP-02 | todo | | |
| 1.3.15 | Toasts | WP-02 | todo | | |
| 1.8.01 | Themes | WP-05 | todo | | |
| 1.8.02 | Accents | WP-05 | todo | | |
| 1.8.03 | Density | WP-05 | todo | | |
| 1.8.04 | Color tokens | WP-05 | todo | | |
| 1.8.05 | Fonts | WP-05 | todo | | |
| 1.8.06 | Motion | WP-05 | todo | | |

## Cleanup while porting

Each work package in `PARITY.md` and each appendix A1 to A5 ends with a
"Cleanup while porting" list. Each slice confirms the lists for its own
packages were fixed, not copied, and records the result here. The lead
covers the appendix lists and [`CLEANUP.md`](CLEANUP.md).

| Slice | Lists | Result | Notes |
|---|---|---|---|
| A | WP-09 to WP-14, WP-23; A3 | todo | |
| B | WP-07, WP-08, WP-15 to WP-19; A4 | todo | |
| C | WP-04, WP-06, WP-20 to WP-22; A2 | todo | |
| D | WP-24 to WP-27; A5 | todo | |
| E | WP-01 to WP-03, WP-05, WP-28 to WP-30; A1; `CLEANUP.md` | todo | |

## Sweeps

These cut across every screen. The lead (slice E) owns them.

| Sweep | Result | Proof | Notes |
|---|---|---|---|
| Keyboard only: every action reachable, focus always visible | todo | | |
| Accessibility tree: a role and a label on every interactive element, on every screen | todo | | |
| Screen readers: VoiceOver, NVDA and Orca on the main flows | todo | | |
| Performance: a long chat, in the real binary | todo | | |
| Performance: a large inventory, in the real binary | todo | | |
| Manual smoke: macOS | todo | | |
| Manual smoke: Windows | todo | | |
| Manual smoke: Linux X11 | todo | | |
| Manual smoke: Linux Wayland | todo | | |
| CLI parity: every user-visible flow with a CLI equivalent, outside settings and hosts | todo | | |
| CLI parity: settings and hosts (slice D) | todo | | |
| Docs: `docs/manual-testing-checklist.md`, `progress.md` and `CLAUDE.md` describe the Rune app | todo | | |
| Old names gone: `lc-` prefixes, "GTK parity" comments, `CommandCenter`, `WorkspaceTabs` | todo | | |
| Side-by-side dev build: "Archductor Rune Dev" with its own bundle id and app-data folder, the same daemon, and no auto-update to or from the production channel; a CI workflow or script produces a signed macOS build | todo | | Starts only when every row above is done and every lane is green |
| Owner dogfooding: the coordinator installs the dev build next to the Electron app; every gap the owner reports is fixed or has an issue | todo | | |
| Switch-over: `desktop/` moved to `archive/desktop/`, out of active CI and release jobs; v1.0.0 release changes | todo | | A draft pull request only, until the owner gives an explicit go-ahead |

## Manual checks

One entry per check that cannot be automated. Each entry has a heading the
row links to, the steps, the platform and build it ran on, the date, and
what happened.

None recorded yet.

## Intentional differences

Everything marked `changed` above, in one list for the owner to agree to.

| ID | Electron | Rune | Why | Owner agreed |
|---|---|---|---|---|

## Open issues

Every `fail` row and every bug the sweep found that is not fixed yet.

| ID | Issue | Summary |
|---|---|---|
