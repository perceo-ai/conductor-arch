# Quality bar for the Rune desktop app

The Rune app (`crates/rune-desktop`) replaces the Electron app (`desktop/`). It
must be better than what it replaces, in code as well as in use. Porting a
screen means rebuilding it to this bar, not copying what Electron does.

Read this with [ARCHITECTURE.md](ARCHITECTURE.md). Known problems in the old
app and the daemon are listed in [CLEANUP.md](CLEANUP.md); fix them as you port,
do not carry them over.

Each rule says how it is enforced. "CI" means the `Rune desktop` lane in
`.github/workflows/ci.yml`, which you can run locally with `make rune-check`.

## 1. Design values come from the theme

No colour, size, radius, duration or font value is written in screen code. All
of them are tokens in `src/theme/`. If the token you need is missing, add it
there with a name that says what it is for, then use it.

| Value | Where it lives |
| --- | --- |
| Colours | `Theme` fields: `theme.surface.panel`, `theme.text.label`, `theme.status.error`, `theme.accent.fill`, `theme.git.ready`, `theme.tier.gold`, `theme.ansi` |
| Spacing | `theme::space::{HAIR, XS, SM, MD, RAIL, LG, XL, PAGE, XXL}` |
| Radii | `theme::radius::{XS, SM, MD, LG, PILL}` |
| Control and chrome sizes | `theme::size::*`, and `theme.density.*` for what changes with density |
| Durations and springs | `theme.motion.*` (already zero under reduced motion), `theme::Easing` |
| Text styles | `theme::typography::{DISPLAY, TITLE, HEADING, BODY, SMALL, CAPTION, OVERLINE, CODE, ...}` |

Enforced by `tests/quality/no_raw_literals.rs` (CI). It fails on:

- a colour literal outside `src/theme/`: `#rrggbb` strings, `rgb(`/`rgba(`
  calls, `Rgba::rgb`/`Rgba::rgba`, and Rune colour constructors;
- a number passed straight to a sizing, spacing, radius, font or duration
  method outside `src/theme/` and `src/ui/`. `0.0` and `1.0` are allowed
  (`.grow(1.0)`, `.gap(0.0)`).

Shared components in `src/ui/` may do arithmetic on tokens (`size::ICON * 0.5`)
but still may not introduce colours.

## 2. Typed data, serde at the edge

- No `serde_json::Value`, no maps of strings, and no string comparisons for
  state in views or update functions. Parse into a struct or enum once, where
  the data enters the app, and pass the typed value on.
- Daemon requests, responses and events are the types in
  `crates/core/src/archcar/protocol.rs`. Do not redeclare them.
- Where the protocol itself sends a free string that is really an enum
  (`status`, `pull_request_state`, `pull_request_checks`), parse it in
  `src/domain/` and record it in CLEANUP.md so the daemon can be fixed.
- Settings live in one typed, versioned model: `src/settings/`. Preferences
  that belong to this device (sidebar width, pinned workspaces, open tabs) are
  fields of `DevicePrefs`, one file, with a `version`. Do not add another file
  or key-value store.

Enforced by review and by `tests/quality/no_raw_literals.rs`, which also fails on
`serde_json::Value` outside `src/daemon/` and `src/settings/`.

## 3. UI copy

- Every user-facing string is in `src/strings.rs`, in the module for its
  screen. Views contain no string literals that a person reads.
- Sentence case for labels, buttons, menu items, tooltips, headings and
  messages: "New workspace", "Add repository", "Try again".
- Title Case only for proper nouns and product names: Archductor, Archductors,
  Claude, Codex, GitHub, Linear.
- One word per thing, everywhere: workspace, repository, chat, pull request,
  branch, check, agent session, Archductor. Not "repo" in one place and
  "project" in another; not "PR" in running text.
- No developer words shown to people: no request names, enum names, exit codes
  without a sentence around them, "daemon", "RPC", "thread id". The background
  process is "Archductor's background service".
- Errors say what happened and what to do next.

Enforced by `tests/quality/no_raw_literals.rs` (CI): a string literal with a space in
it inside `src/screens/`, `src/shell/` or `src/ui/` fails, except in `key(...)`
calls, `#[cfg(test)]` code and log messages. Sentence case is checked for
every `pub const` in `strings.rs` by `tests/quality/copy_style.rs`.

## 4. Structure

- One module per screen, `src/screens/<name>/`, split into `mod.rs` (the
  registration), `state.rs`, `update.rs`, `view.rs`, and `model.rs` when the
  view needs derived data. See ARCHITECTURE.md.
- A file over about 300 lines is doing too much. Split it by responsibility.
- Anything used by two screens moves to `src/ui/` (components) or
  `src/domain/` (logic). No copied components.
- No dead code: `#![deny(dead_code)]` is on. Do not `#[allow]` it away.
- No `TODO` or `FIXME` without an issue key next to it (`TODO(PER-123): ...`).
- No `unwrap()`, `expect()`, `panic!`, indexing that can go out of bounds, or
  `unreachable!` on a path that runs in the app. Return a typed error or handle
  the case. Tests may unwrap.
- `cargo fmt` clean. `cargo clippy` clean with `clippy::pedantic` and the
  lints in `crates/rune-desktop/Cargo.toml` (`unwrap_used`, `expect_used`,
  `panic`, `todo`, `dbg_macro`, `print_stdout`).

Enforced by CI: `cargo fmt --check`, `cargo clippy -D warnings` with the
crate's lint table, and the TODO rule in `tests/quality/no_raw_literals.rs`.

## 5. Accessibility

Every interactive element has:

- a role (`button`, `link`, `textbox`, `listitem`, `tab`, `switch`, ...);
- a label a screen reader can speak. An icon-only button always has one;
- keyboard focus, with a visible focus ring from the theme, and the same
  action on Return or Space as on click;
- a stable `key`, which is also how tests find it.

Use the components in `src/ui/`; they set all four. Colour pairs must meet
WCAG AA (4.5:1 for text). `theme::tests` checks the token pairs.

Enforced by each screen's element-tree test (below) and by
`testing::assert_accessible`, which fails when a pressable element has no role
or no label.

## 6. Tests

Every screen ships with, at minimum:

- a **model/update test** for its logic, with no window;
- a **PNG test**: render the screen headless in dark and light and write the
  images to `target/rune-snapshots/`, so a reviewer can look at them;
- an **element-tree test**: assert the tree has the elements, roles and labels
  the screen promises, and run `assert_accessible` over it;
- a **scripted-input test** for each interaction the screen owns: click it or
  type into it, and assert on state and on the tree.

All of these run against the fake daemon. See ARCHITECTURE.md, "Testing".

Enforced by `tests/quality/screens_have_tests.rs` (CI): every folder in `src/screens/`
that is not a placeholder must have a `tests.rs` that renders a snapshot and
dumps a tree.

## 7. Parity with the CLI

The CLI and the desktop app show the same names, states and filters. When a
screen derives something the CLI also shows (a status, a count), the logic
belongs in `crates/core`, used by both. If you find such logic only in the
Electron app, port it to `src/domain/` and note in CLEANUP.md that it should
move to core.

## Before you call a screen done

1. `make rune-check` passes (fmt, clippy, tests, literal checks).
2. You looked at the PNGs for dark and light.
3. The screen's strings are in `strings.rs` and read as one voice.
4. You fixed the "Cleanup while porting" items for your work package in
   PARITY.md, or said which you left and why.
5. You ran the app against a real daemon once (`make rune-dev`) if your screen
   talks to the daemon.
