# qa verdict — PR #448, post-merge verification on main

**PR:** https://github.com/perceo-ai/conductor-arch/pull/448 — `fix(rune): archived splits, dialog focus and the remote machine peek`
**State:** MERGED 2026-12-23T13:36:16Z by `pranavkannepalli`, final head `5afd9385`, merge commit **`7c538338`**
**Board task:** `t_820fcf0b`
**Verdict:** **APPROVED on all 6 acceptance criteria.** 2 criteria visually proven, 4 test-proven, 0 visually unverified, 0 blocking findings.

Review ran *after* the merge: chief's scope for this run was to confirm on main that the three live #408 Greptile P2s are gone and to attach the AC1–4 evidence. No change request is owed on a merged PR; everything below is evidence, plus two notes for chief.

---

## 1. The three findings, verified gone on main (`7c538338`)

Each was read at the merge parent `7c538338^` (= `332746c`) and at `7c538338`. The base line
numbers resolve **exactly** to the lines Greptile cited, so the findings' premises are confirmed
rather than taken on trust.

### r5030103401 — archived splits do nothing (**GATE**)

| | file:line | code |
|---|---|---|
| base `7c538338^` | `ui/workspace_menu.rs:49` | `entries.extend(sidebar::splits(name));` — unconditional |
| main `7c538338` | `ui/workspace_menu.rs:44,52-53` | `let is_archived = facts.lifecycle == Lifecycle::Archived;` … `if !is_archived { entries.extend(sidebar::splits(name)); }` |

The lifecycle value the finding said was "already in hand one line up" is now the gate. **FIXED.**

### r5030103415 — dialogs return focus to the sidebar (**BEHAVIOURAL**)

Threaded end to end, not merely accepted as a parameter — I followed every hop:

| hop | base | main |
|---|---|---|
| menu entries | `workspace_menu.rs:62` `sidebar::places(app, name)` | `:67` `sidebar::places(app, name, opener)` |
| menu entries | `workspace_menu.rs:70` `sidebar::more_actions(name)` | `:75` `sidebar::more_actions(name, opener)` |
| message | `Msg::AskDuplicate(String)` | `menus.rs:115` `Msg::AskDuplicate { workspace, opener }` |
| handler | `ask::duplicate(app, &workspace)` | `update.rs` `ask::duplicate(app, &workspace, &opener)` |
| prompt | `ask.rs:58` `.opener(&workspace_key(workspace))` → `workspace-{name}` | `ask.rs:41,59` `pub fn duplicate(…, opener: &str)` … `.opener(opener)` |
| more actions | `Handoff::WorkspaceActions { workspace }`, opener rebuilt as `ask::workspace_key` | `Handoff::WorkspaceActions { workspace, opener }`, opener passed through |

The sidebar's own menu is preserved: `menus.rs:34` still computes `let opener = ask::workspace_key(name);`
and passes it, so `workspace-{name}` is still the sidebar's opener — confirmed by the new regression
guard `handoff::tests::duplicating_from_the_sidebar_still_returns_focus_to_the_row`. **FIXED.**

### r5030333182 — remote connection looks local (**BEHAVIOURAL**)

| | file:line | code |
|---|---|---|
| base | `shell/sidebar/peeks.rs:101` | `saved.map_or(copy::ON_THIS_COMPUTER, \|m\| m.address.as_str())` |
| main | `shell/sidebar/peeks.rs:103-107` | `match saved { Some(m) => m.address.as_str(), None if current.is_local() => ON_THIS_COMPUTER, None => CONNECTION_UNKNOWN }` |

**The self-contradiction is closed by construction, not by coincidence.** `peeks.rs:108` derives
`place` from `app.daemon.is_remote()`, and `daemon/handle.rs:94-96` defines
`is_remote() == !self.identity().is_local()`, while `current` at `peeks.rs:94` *is*
`app.daemon.identity()`. So `current.is_local()` is the exact complement of the `place` predicate:
Connection can no longer say "this computer" on a card whose Place says "Another machine". **FIXED.**

---

## 2. Acceptance criteria

| # | criterion | verdict | evidence |
|---|---|---|---|
| 1 | archived Dashboard card / History row: no split entries, archived ≠ active | **PASS — visually proven** | `dashboard-menu-archived-dark.png` vs `sidebar-context-menu-dark.png` (control); tests `an_archived_card_does_not_offer_a_split_it_cannot_open`, `an_archived_row_does_not_offer_a_split_it_cannot_open` |
| 2 | dialog focus returns to the card / the row, not `workspace-{name}` | **PASS — test-proven** | `duplicating_from_a_dashboard_card_returns_focus_to_that_cards_button` asserts `dashboard-menu-payments-retry-button`; `opening_a_dialog_from_a_history_row_returns_focus_to_that_row` asserts `history-menu-daemon-logs-button` |
| 3 | archived dialog does not target a non-existent sidebar row | **PASS — test-proven** | `more_actions_from_an_archived_card_does_not_try_to_focus_a_sidebar_row_that_does_not_exist` asserts `dialogs::opener(...) == Some("dashboard-menu-shelved-idea-button")` **and** `assert_ne!(focused, Some("workspace-shelved-idea"))` |
| 4 | remote saved daemon + unreadable list: no "on this computer"; Connection and Place agree | **PASS — visually proven** | `sidebar-machine-peek-unknown-address-dark.png`; test `a_remote_saved_machine_with_an_unreadable_list_does_not_claim_to_be_local`; complement proof in §1 |
| 5 | fmt, clippy `-D warnings`, rune-desktop lib tests green | **PASS on main — see §4** | runs 51346450901 / 51345580636 |
| 6 | PR body maps each comment id to a diff hunk, behavioural vs gate | **PASS** | all five `grep -Fqx` headings present (`PR Description` job green); each id cited 3×, labelled **GATE** / **BEHAVIOURAL**; #408's merge time `2026-12-23T12:21:35Z` cited in `## Why` |

### Visual evidence (AC1, AC4) — rendered by CI, from the shipping tree

Both PNGs come from the `rune-desktop-snapshots` artifact and are **byte-identical** between
#448's own run and run **51346450901, whose checkout parent[0] is `7c538338`** — i.e. they are
what main renders, not what a stale branch rendered. I read them myself:

- **`dashboard-menu-archived-dark.png`** — archived card "Shelved Idea": `Open` · `Pin to top` ·
  `Rename…` · `Duplicate…` · `Open in file manager` · `Open in Cursor` · `Open in VS Code` ·
  **`Restore`** · `Delete…` · `More actions…`. **No split entries.**
- **`sidebar-context-menu-dark.png`** (active control) — `Open` · **`Open in split right`** ·
  **`Open in split down`** · `Pin to top` · `Rename…` · `Duplicate…` · `Open in file manager` ·
  `Open in Cursor` · `Open in VS Code` · `Archive…` · `Delete…` · `More actions…`.
  The archived case demonstrably differs from the active case.
- **`sidebar-machine-peek-unknown-address-dark.png`** — machine `ghost`:
  **Connection: "Address unknown"**, **Where: "Another machine"**. Not "…on this computer".

AC2 and AC3 are focus-key assertions, which a still frame cannot show; they are test-proven and
reported as such rather than padded with a screenshot that would prove nothing.

---

## 3. The RED is tree-proven, not taken from the dev's transcript

I did not accept the PR body's local red/green cycle on trust. At `7c538338^` the source makes
every new test fail **by construction**:

- `workspace_menu.rs:49` extends with `sidebar::splits(name)` unconditionally → the two
  `an_archived_*_does_not_offer_a_split` tests cannot pass.
- `ask.rs:58` is `.opener(&workspace_key(workspace))` and `ask.rs:10-12` is
  `format!("workspace-{workspace}")` → the two focus tests must see `workspace-{name}`, which is
  precisely the value the dev's RED transcript prints (`left: Some("workspace-payments-retry")`).
- `strings/sidebar_peeks.rs` has **no** `CONNECTION_UNKNOWN` and `screens/dialogs/mod.rs` has **no**
  `pub fn opener` at base, so the peek test and the archived-opener assertion cannot even compile
  there — which is exactly what the dev discloses in `## Validation`.

Credit where due: the body also discloses that the archived More-actions test **passed** on
pre-fix code when first written (the runtime's focus fallback masked it) and that they strengthened
it with `dialogs::opener()` to make it genuinely red. That is the kind of disclosure that makes a
transcript trustworthy.

---

## 4. AC5: red on #448's own run, green on main — and why

**#448's own run `51341835096` on the final head `5afd9385` was RED**, and I want that on the
record rather than smoothed over:

```
archductor/ci-gate   failure
Rune desktop         failure   (steps: Check formatting ✓ · Lint ✓ · Test ✗)
Test: 1486 passed; 1 failed; 4 ignored
failure: screens::workspace::file_tab::tests::a_draft_outlives_a_change_of_view_and_a_change_of_file
  panicked at rune-runtime-paint/.../shift/verify.rs:34:25:
  range start index 195 out of range for slice of length 74
```

**Cause: the run tested a tree nobody merged.** Its checkout was merge ref `fa0d85c`, parents
`[24f196f9, 5afd9385]` — base `24f196f9`, **five commits stale**. #445 ("no ignored tests in the
Rune crate") merged at 13:30:45 as `332746c`, *after* that run started at 13:17:52, and it is #445
that fixed this test and removed the four ignores. The dev's note that it "fails identically on
clean `origin/main` (c26b824)" was true of the base they had; it had simply stopped being true of
the base they landed on.

**On the tree that shipped, the lane is fully green.** Two independent runs whose checkout
parent[0] is exactly `7c538338` — i.e. main with #448 in it:

| run | checkout parents | fmt | clippy `-D warnings` | lib tests | `file_tab::a_draft_outlives…` |
|---|---|---|---|---|---|
| [51346450901](https://github.com/perceo-ai/conductor-arch/actions/runs/51346450901) | `7c538338, b116c137` | ✓ | ✓ | **1493 passed; 0 failed; 0 ignored** | ok |
| [51345580636](https://github.com/perceo-ai/conductor-arch/actions/runs/51345580636) | `7c538338, 298c3b6a` | ✓ | ✓ | **1493 passed; 0 failed; 0 ignored** | ok |

All seven new tests pass in both:
`an_archived_card_does_not_offer_a_split_it_cannot_open`,
`an_archived_row_does_not_offer_a_split_it_cannot_open`,
`duplicating_from_a_dashboard_card_returns_focus_to_that_cards_button`,
`opening_a_dialog_from_a_history_row_returns_focus_to_that_row`,
`more_actions_from_an_archived_card_does_not_try_to_focus_a_sidebar_row_that_does_not_exist`,
`duplicating_from_the_sidebar_still_returns_focus_to_the_row`,
`a_remote_saved_machine_with_an_unreadable_list_does_not_claim_to_be_local`.

No-regression: `0 ignored` on main (vs `4 ignored` on #448's stale-base run), so nothing was
`#[ignore]`d or deleted to buy a green — there is no `#[ignore]` attribute anywhere in
`crates/rune-desktop/src` at `7c538338`.

I could not use main's own push run: main's CI is a single concurrency group, so every push run
(`7c538338`, `6c07ae0e`, …) is cancelled by the next merge. The two PR runs above are the
authoritative green on main's tree.

**Greptile:** summary `Confidence Score: 5/5`, `Reviews (1)`, `Last reviewed commit: 5afd9385` —
the final head — with **0 inline review comments** and no submitted review. The re-review settled
on the sha that merged.

**Scope:** the diff touches none of `commands/workspace.rs`, `commands/parity/workspace.rs` or
`screens/workspace/open_in.rs`, so #442 is not contested; `last_shown` is not reintroduced.

---

## 5. Two notes for chief — no card, no change request

1. **Process:** #448 was merged while its required `Rune desktop` and `archductor/ci-gate` checks
   were RED on the final head sha. The red was an artifact of a stale merge-ref base and not of
   this diff — the merged tree is green, as proven above — but the merge did happen on red.
2. **Out of scope, pre-existing:** `workspace_menu`'s own `ask_rename` / `ask_archive` /
   `ask_delete` prompts still call `overlay::ask()` with no `.opener(...)` (identical at
   `7c538338^`), so those dialogs fall back to the runtime's default focus rather than naming the
   card or row — outside the three findings, disclosed verbatim in the PR body, and not worth a
   change to a merged PR.

**Merging is complete; nothing is outstanding on this PR.**

---

*Evidence attached to board task `t_820fcf0b`: the three PNGs above, plus `qa448-logs.tar.gz`
containing #448's red `Rune desktop` job log and the green main-tree job log from run 51346450901.*
