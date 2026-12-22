# Cleanup while porting

Problems found in the Electron app (`desktop/`) and in the daemon while
building the Rune foundation. The Rune app must not carry them over
([QUALITY.md](QUALITY.md)). Each entry says what is wrong, where, and the fix.

"Rune" in the status column means the Rune app already does it the right way;
the Electron or daemon side is still to do. Add what you find while porting.

## Untyped or scattered data

| # | Problem | Where | Proposed fix | Status |
| --- | --- | --- | --- | --- |
| 1 | Device preferences are spread over many `localStorage` keys, each with its own shape and version suffix: `archductor.prefs.v1`, `archductor.workspacePanes.v2`, `archductor.workspaceTabs.v1` (superseded, still read), `archductor.terminalDock.expanded`, `archductor.update.dismissed.v1`, plus one key per persisted panel width. | `desktop/src/store/prefs.ts` and the stores beside it | One typed, versioned model in one file. | Rune: `settings::DevicePrefs`. Add fields there; never a second file. |
| 2 | Settings travel as a TOML **string inside JSON** (`Settings { toml }`, `SettingsSource { toml }`), and Electron reads values back out with regular expressions instead of a TOML parser. | `crates/core/src/archcar/protocol.rs`; `desktop/src/pages/settings/toml.ts` (`readTomlValue`), `desktop/src/store/appearance.ts` | Add `GetViewSettings`/`SaveViewSettings` (and siblings) that carry core's typed `ViewSettings`. Keep the raw TOML only for the "edit as text" screen. | Open. Rune parses with core's `repository_settings_from_toml`, once, in `daemon::inventory`. |
| 3 | `ViewSettings` fields are free strings: `theme`, `accent_color`, `density`, `sidebar_layout`, `diff_preference`, `transcript_display`. | `crates/core/src/settings.rs` | Enums with serde in core. | Rune: parsed into `settings::Appearance`. Core still open. |
| 4 | Core's default accent is `#5b9dff`, a blue no surface draws; every surface treats "unset" as Champagne. Reading *effective* settings therefore gives the wrong accent, so clients read the settings *source* and apply their own default. | `default_view_settings` in `crates/core/src/settings.rs` | Make the core default `champagne`, then clients can read effective settings. | Open. Rune reads the source (`GetSettingsSource`) for this reason. |
| 5 | The accent presets are defined three times: `ACCENT_PRESETS` in `store/appearance.ts`, `ACCENT_HEX` in `store/prefs.ts`, and the CSS variant blocks. The accent itself has two stores (a `localStorage` pref and the daemon's `accent_color`). | `desktop/src/store/`, `desktop/src/styles/theme/15-accent-density.css`, `styles/polish/08-light.css` | One definition, one store (the daemon). | Rune: `theme::Accent`, read from the daemon only. |
| 6 | Workspace facts are free strings on the wire: `status` ("active", "archived", "deleting"), `pull_request_state`, `pull_request_checks` ("passing", "failing", "pending"). `InventoryChanged.scope` likewise. | `ArchcarWorkspaceSummary`, `ArchcarEvent` in `protocol.rs` | Serde enums in the protocol, with an `Unknown` catch-all for forward compatibility. | Rune: parsed in `domain::workspace`. Protocol still open. |
| 7 | Timestamps are typed `String` but hold epoch seconds, so `Date.parse` returns `NaN` and every client special-cases them. | `created_at`/`updated_at` across `protocol.rs` | A numeric field, or RFC 3339 text; either way one documented format. | Open. |
| 8 | `state/remote.json` and `state/clients.json` are read and written by both the TypeScript main process and Rust, with the schema declared in both. | the Electron main process and `crates/core/src/archcar/remote.rs` | Rust owns the files; clients ask the daemon. | Rune: uses core's client only and never opens these files. |

## Logic that lives in the wrong place

| # | Problem | Where | Proposed fix | Status |
| --- | --- | --- | --- | --- |
| 9 | What a workspace's state *means* (no changes, unpushed, checks failing, ready, merged...) is derived only in the Electron app. The CLI and iOS cannot show the same thing without copying it. | `desktop/src/lib/workspaceStatus.ts`, `workspacePrAction.ts` | Move to `crates/core`, used by every surface. | Rune: ported to `domain::git_state` with tests. Move to core, then delete both copies. |
| 10 | Sidebar ordering, archived filtering and fuzzy matching are client-side TypeScript. | `desktop/src/lib/sidebarWorkspaces.ts`, `fuzzy.ts`, `text.ts` | Same: core. | Rune: `shell::sidebar::model`, `domain::fuzzy`, `domain::text`. |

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
