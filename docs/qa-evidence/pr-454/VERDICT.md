## qa verdict — PR #454 (merged) and PR #455 (merged)

**Card:** `t_f8d57bd7` · reviewer: qa · implementer: dev1 (`t_766b0b10`) · I am not the author of either PR.

**Headline:** both changes are **SOUND**. Every acceptance criterion is met, and
every one of them is proven by evidence I produced myself — a base-vs-head RED
I ran, a before/after screenshot pair I rendered, and an independent
reproduction of the Greptile P2 that I wrote against #454 and then re-ran
against #455. **0 blocking findings. 0 criteria visually unverified.**

**Process note, stated once:** both PRs merged before this sign-off existed.
#454 merged at `2026-12-23T16:27:27Z` (`bd6f087f`), 11 s after its CI went
green and with the Greptile P2 still open and unanswered. #455 merged at
`2026-12-23T17:01:10Z` (`7026cf6b`), 43 s after its CI went green. Both by
`pranavkannepalli`. Nothing in the evidence changes; it is the record of what
landed rather than a merge gate. The tree on `main` at `7026cf6b` is
byte-identical to the tree I verified (`panels/mod.rs` blob `cfc8ec41`,
`panels/tests/split.rs` blob `ce14afae` — same at `main` and at `p455`).

---

### Criteria

| # | Criterion | Verdict | Proof |
|---|---|---|---|
| 1 | A test pins the regression, proven RED on main before the fix | **PASS** | my own base+splice run — §1 |
| 2 | A test pins refresh, not just first load | **PASS** | same run + my rendered harness — §1, §4 |
| 3 | `on_tick` no longer early-returns on `app.nav.workspace()`; reads keyed to the pane | **PASS** | diff lines — §2 |
| 4 | No regression for the single-pane case | **PASS** | whole-suite name set-diff + local suite — §3 |
| 5 | fmt, clippy `-D warnings`, panels tests green on the FINAL head sha | **PASS** | CI job 158730622486 (#454) / 158764905321 (#455), reproduced locally — §3 |
| 6 | Screenshot captured BY QA of a populated UNFOCUSED pane | **PASS** | §4, images below |
| 7 | The Greptile outside-diff P2: fix or rebuttal, decision written down | **PASS, via #455** | §5 — unresolved in #454, correctly fixed in #455 |

---

### §1 — Criteria 1 & 2: I reproduced the RED myself, not from the PR body

#454 is a single commit, so there is no tests-only sha with a CI run of its own
and the red/green block in its body had nothing behind it. The two new tests
live in a **separate new file** (`panels/tests/split.rs`) and reference no
symbol the fix introduces, so base+splice is available: I took the head tree and
reverted **only** `panels/mod.rs` and `workbench/mod.rs` to `954cfdd`, leaving
the PR's test file byte-identical to its head blob. That is base-plus-the-tests,
with the fix as the only variable.

Sentinels asserted inside the run, on the spliced tree:

```
# panes() present = 0 (0 = fix absent)
# active_for in panels = 0 (0 = fix absent)
# nav.workspace() early return = 2 (main's guard back)
# split.rs blob == head blob: YES
```

Result (`base-954cfdd-splice-transcript.log`):

```
thread '...::split::a_panel_in_the_pane_without_focus_is_read' panicked at
  src/screens/workspace/panels/tests/split.rs:65:5:
assertion `left == right` failed: the unfocused pane asked for its Timeline
  left: 0
 right: 1

thread '...::split::a_panel_in_the_pane_without_focus_rereads_on_its_workspaces_news' panicked at
  src/screens/workspace/panels/tests/split.rs:78:5:
assertion `left == right` failed: the unfocused pane stays live
  left: 0
 right: 1

test result: FAILED. 0 passed; 2 failed; ... 1505 filtered out
```

This reproduces dev1's claimed `left: 0 right: 1` exactly, and it is
**assertion-level, not setup-level**: both failures land at `split.rs:65` and
`:78`, *after* the setup assertions at `:57` and `:58`
(`assert!(pane.find("panel-chat").is_none())` and
`assert!(pane.find("panel-timeline").is_some())`) have already passed. The
unfocused pane genuinely drew the Timeline on main and the panel was never read.
That is the defect, not a broken fixture.

On the head the same two tests pass (`head-946abad1-transcript.log`), and the
second one pins **refresh**, not only first load: `WorkspaceGitChanged` for the
unfocused workspace gives `+1` and `Msg::Resync` gives `+1` again.

The worktree was restored afterwards and proven byte-identical
(`git rev-parse head:<path>` == `git hash-object <path>` for both source files).

### §2 — Criterion 3: the diff line

`sync`, called from the workspace screen's `on_tick`:

```diff
 pub fn sync(app: &mut AppState) -> bool {
-    let Some(workspace) = app.nav.workspace().map(str::to_owned) else {
-        return false;
-    };
-    let showing = showing(app, &workspace);
+    let mut any = false;
+    // Not `||`: it would skip the next pane once one had read something.
+    for workspace in panes(app) {
+        if sync_one(app, &workspace) { any = true; }
+    }
+    any
```

and the read is keyed to the pane's own workspace rather than the route's:

```diff
 fn showing(app: &AppState, workspace: &str) -> Vec<Panel> {
-    if app.nav.workspace() != Some(workspace) {
-        return Vec::new();
-    }
-    workbench::active(app)
+    if !panes(app).iter().any(|name| name == workspace) {
+        return Vec::new();
+    }
+    workbench::active_for(app, app.inventory.workspace(workspace))
```

`on_resync` likewise loops `panes(app)` instead of `app.nav.workspace()`.

One honest qualification: `panes()` still opens with
`if app.nav.workspace().is_none() { return Vec::new(); }`. That is a *screen*
gate (nothing reads panels while another screen is showing, which is what main
did), not the *which-workspace* gate the criterion is about. The criterion is
substantively met; I checked that this guard is the only remaining reference to
`app.nav.workspace()` on the read path.

### §3 — Criteria 4 & 5: CI on the final shas, and the set-diff

**#454**, run 51375248614, job **158730622486**, head `946abad1` — every step
green, and the 30-minute kill the card warned about did **not** recur:

```
6  success  Check formatting        15:59:04 -> 15:59:05
7  success  Lint                    15:59:05 -> 15:59:30
8  success  Test                    15:59:30 -> 16:26:28   (26m58s, budget 30m)
9  success  Render the app headless 16:26:28 -> 16:27:12
```

For reference, the same job on `main` at `954cfdd` (job 158702764984) *was*
killed: its Test step ran 15:22:31→15:50:06 and `Render the app headless` was
cancelled at 15:50:49. #454's job finished the test step 92 seconds inside the
budget. Not a defect either way; recorded as the card asked.

**#455**, run 51385117747, job **158764905321**, head `5d02230e` — all green,
Test 16:46:10→16:59:49 (13m39s, a warm cargo cache). Check aggregate on that
sha: `total=20 notcompleted=0 nonsuccess=13`, and all 13 non-success rows are
`skipped` path-gated jobs — 7 real checks, all SUCCESS, 0 failures.

**No-regression, by name rather than by arithmetic.** I extracted the passing
test-name set from the base job log (`954cfdd`) and the head job log
(`946abad1`):

```
base=1527 head=1529
comm -23 base head  (on base but NOT on head)  ->  EMPTY
comm -13 base head  (new on head)              ->  screens::workspace::panels::tests::split::a_panel_in_the_pane_without_focus_is_read
                                                   screens::workspace::panels::tests::split::a_panel_in_the_pane_without_focus_rereads_on_its_workspaces_news
```

An empty `comm -23` rules out a pre-existing test renamed, deleted or silently
skipped — stronger than the matching totals (lib 1503 → 1505). The `panels`
filter goes 82 → 84, which is where the PR body's `84 passed; 1421 filtered out`
comes from (1505 − 84 = 1421 ✓).

Locally on #455's tree I re-ran the gate commands myself rather than trusting
either body: `cargo fmt -- --check` exit 0 with zero output; `cargo clippy -p
archductor-rune --all-targets --locked -- -D warnings` → `Finished dev profile`,
no warnings; `cargo test --locked --lib panels` → **87 passed; 0 failed** (84
from #454 + #455's new test + my 2 harness tests).

### §4 — Criterion 6: the screenshot, rendered by me

Not lifted from dev1 — dev1's body explicitly left this to the reviewer. I added
a qa-only harness (`qa454_evidence.rs`, attached; never pushed to either PR
branch) that drives the real app through the real `Harness` and writes a PNG via
the crate's own CPU snapshot path — the same renderer CI's "Render the app
headless" step uses.

The shipped fixture (`Store::lists`) answers **every** workspace with the same
timeline, so it cannot distinguish "the pane's own data" from "the focused
workspace's data". I registered a responder that answers
`ListWorkspaceTimeline { workspace }` with events that **name** the workspace
asked for, so the pixels themselves settle it.

Setup: `payments-retry` in the pane **without** focus on a layout with **no
Chat** and the Timeline on show; `sidebar-polish` focused beside it.

**Before — main at `954cfdd` (the defect that reached main via #389):**

![unfocused pane stuck on Loading](https://raw.githubusercontent.com/perceo-ai/conductor-arch/qa-evidence/pr-454-455/docs/qa-evidence/pr-454/base-954cfdd-unfocused-pane-LOADING.png)

```
unfocused pane draws panel-timeline = true, panel-chat = false
ListWorkspaceTimeline asked for payments-retry = 0, for sidebar-polish = 0
first workspace Timeline value = NONE (still on Loading)
text drawn inside the unfocused pane = ["Loading Loading…", "Loading", "Loading…"]
```

**After — #454 at `946abad1`:**

![unfocused pane populated with its own data](https://raw.githubusercontent.com/perceo-ai/conductor-arch/qa-evidence/pr-454-455/docs/qa-evidence/pr-454/head-946abad-unfocused-pane-POPULATED.png)

```
route (focused workspace) = Some("sidebar-polish")
unfocused pane draws panel-timeline = true, panel-chat = false
ListWorkspaceTimeline asked for payments-retry = 1, for sidebar-polish = 0
first workspace Timeline value = ["first event of payments-retry", "second event of payments-retry", "QA454 data of payments-retry"]
text drawn inside the unfocused pane = ["Workspace: first event of payments-retry", ... "Branch: QA454 data of payments-retry"]
```

and the refresh half of criterion 2, same harness:
`asked payments-retry = 1` → `2` after `WorkspaceGitChanged` → `3` after
`Msg::Resync`, with `sidebar-polish` staying at `0` throughout.

The unfocused pane is populated with **`payments-retry`'s own** events while the
window title and the focused pane are `sidebar-polish`. That is criterion 6.

**And after #455 at `5d02230e`** — the no-chat case is unchanged, which is the
regression that mattered for the P2 fix:

![#455 keeps the no-chat pane loading its own data](https://raw.githubusercontent.com/perceo-ai/conductor-arch/qa-evidence/pr-454-455/docs/qa-evidence/pr-454/p455-5d02230e-unfocused-pane-POPULATED.png)

### §5 — Criterion 7: the Greptile P2

**In #454 it was never resolved.** At merge time the PR had zero review
comments, zero issue comments from the author, no reply threaded under the
finding, and no mention of it in the PR body. It merged at 16:27:27Z with the
finding open — the same shape that put the #389 P1 on main and created this
card.

**The finding is correct, and I confirmed it is this diff's addition rather
than pre-existing.** The premise is proven by the repo's own test
`workbench::view::tests::a_pane_without_focus_shows_the_chat_column_alone`, and
by `workbench/view/mod.rs:108-113`: an unfocused pane is `Extent::ChatOnly`, and
`only = layout.leaf_of(PanelId::Chat).map(|leaf| leaf.id.as_str())`, so when the
layout has a chat the view draws that group alone. #454's `showing()` returned
the active panel of **every** uncollapsed group. On the base branch `showing()`
early-returned for any workspace that was not `app.nav.workspace()`, and the
route is kept on the focused pane (`update.rs:200-208`), which always renders
`Extent::Full` — so base's `showing()` was a subset of what was drawn, by
construction, and #454 opened the path.

I did not argue it; I **reproduced** it, with a non-asserting differential probe
written against #454's head that references nothing #455 introduces:

| tree | unfocused pane draws | `ListWorkspaceTimeline` on daemon event | on `Resync` |
|---|---|---|---|
| base `954cfdd` | chat only | **+0** | **+0** |
| #454 `946abad1` | chat only | **+1** | **+1** |
| #455 `5d02230e` | chat only | **+0** | **+0** |

One correction to the finding's blast radius, in dev1's favour: **none of the
four shipped presets triggers it on its own.** `code`, `wide`, `review` and
`watch` all have `Chat`, `Pr`, `Changes`, `Files`, `Checks` or `Terminal` as
their active tabs, and `Panel::of` maps none of those to a data panel, so
`showing()` is empty for a default unfocused pane. It needs the user to have
activated one of the six data panels (Summary, Todos, Checkpoints, Processes,
Timeline, Context) in a non-chat group and then focused the other pane. Real,
ordinary, but not every split. Waste of daemon requests — one per hidden active
data panel per event — with no incorrect or stale state visible to anyone, and
no tick loop (`panels.shown` is assigned before the loads).

**#455 fixes it correctly.** `showing()` now computes `only` exactly as the view
does and filters the leaves by it. Two things I checked rather than assumed:

- dev1 derives `focused` from the **pane layout**
  (`panes.workspaces.get(panes.focused) == Some(&facts.id)`), which is the same
  value `Pane::focused` and therefore `Extent::of` use — not from
  `app.nav.workspace()`. That is the stricter of the two and it is the right
  choice. (I had independently written and verified a candidate remedy using the
  route; dev1's is better. Transcript attached for the record.)
- A workspace cannot appear in two panes at once — `panes::open`, `open_in` and
  `split` all go through `index_of` — so there is no pane for which `focused`
  is ambiguous.

The new test `a_pane_without_focus_reads_only_the_group_holding_its_chat` pins
it properly: it puts the Timeline in the inspector group (asserting that group
is **not** the chat's), asserts the unfocused pane draws `panel-chat` and not
`panel-timeline`, asserts `asked == 0` and `shown.is_empty()`, and then asserts
it is **still** 0 after both `WorkspaceGitChanged` and `Msg::Resync`. It covers
the event path and the resync path, which is what the finding was about.

Verified on my own tree at #455's head: all three split tests pass, my
independent P2 probe flips to `delta_event=0 delta_resync=0`, and #454's
no-chat criterion-6 behaviour is untouched (`1 → 2 → 3`, still that workspace's
own data).

### §6 — Note for chief, out of scope, no change wanted

`Store::lists` in `panels/tests/store.rs` ignores the request's workspace and
answers every one with the first fixture workspace's data. It predates both PRs
and neither touched it. It did not hide a defect here — `panels::read` keys the
answer by the workspace it asked for, which I checked — but it does mean the
shipped panel fixtures cannot by themselves prove a cross-workspace routing bug.
That is why my harness supplied its own naming responder. One sentence for
chief; not a card, not a request on anyone.

### Artifacts

Attached to card `t_f8d57bd7`:

- `base-954cfdd-splice-transcript.log` — my RED, with the sentinels
- `head-946abad1-transcript.log` — the GREEN plus the criterion-6 harness output
- `pr455-5d02230e-transcript.log` — #455 verified locally, incl. fmt/clippy/suite
- `remedy-candidate-transcript.log` — the remedy I verified before #455 landed
- `c4-ci-rune-desktop-job-158702764984-base954cfdd.log`, `c5-ci-...-158730622486-head946abad.log`
- `base-tests.txt`, `head-tests.txt` — the two name sets behind the set-diff
- `c6-*.png` — the three screenshots
- `qa454_evidence.rs` — the qa-only harness, so anyone can re-run all of it

Images are hosted on branch `qa-evidence/pr-454-455` (cut from `main` at
`7026cf6b`) rather than committed to either PR branch: #454's and #455's
branches are both deleted, and pushing to a live head would re-run CI and
invalidate a settled bot review.
