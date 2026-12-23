# qa verdict — PR #459 (perceo-ai/conductor-arch)

**`fix(rune-desktop): panel reads take only the latest answer — Resource<T> tickets (follow-up to #458)`**
Reviewed head: **`fc7c3023318e1a9d16fac24ab8df545d5d330491`** (branch ref re-read at verdict time; head did not move during the review).
Base: `b4f2101cc335b6ac3365b2cea2de751c8b95fc53` (= `main` tip, `behind_by=0`).
Reviewer: qa (card `t_28fdae89`). I did not write this; dev1 did.

## Verdict: APPROVE — 7/7 acceptance criteria met, 0 blocking findings

7 criteria test-proven, 0 visually unverified (see "Why no screenshots" below), 2 of the
RED/GREEN cycles reproduced by me from scratch rather than taken from the PR body.

---

## Gate state on the final sha

| Gate | State |
|---|---|
| `check-runs` aggregate on `fc7c3023` | `total=20 notcompleted=0 nonsuccess=13` — **all 13 non-success rows are `skipped`** path-gated jobs; **zero failures** |
| Success rows | `archductor/ci-gate`, `Rune desktop`, `Model Corpus`, `Workflow Audit`, `Greptile Review`, `Preflight`, `PR Description` |
| `Rune desktop` (the only job that compiles this crate) | **success**, 19:24:13Z → 19:41:16Z (17m03s), all 10 steps `success` incl. `Check formatting`, `Lint`, `Test`, `Render the app headless` |
| Tree CI actually compiled | merge ref `e2c5b10e`, `parents = [b4f2101c, fc7c3023]` — **CI compiled exactly the tree a merge produces**, not merely the branch |
| Greptile re-review | settled on the **final** sha: summary `updated_at` 19:26:06Z (after the 19:23:51Z push), footer reads `Reviews (2) · Last reviewed commit: fc7c3023`, Confidence 5/5, **no new finding**; the one P1 thread is marked **Resolved** |
| `mergeable` / `reviewDecision` | `MERGEABLE` / `""` (ruleset `required_approving_review_count: 0` — no approving review is owed) |

### One merge-readiness note for @chief (not a dev defect)
`mergeStateStatus` reads `BLOCKED` despite every reported check being green or skipped.
The cause is not this PR and not a missing review: the ruleset requires 5 contexts that
**never report at all** —

```
$ comm -23 required.txt reported.txt
Linux GTK (alpine)
Linux GTK (arch)
Linux GTK (debian)
Linux GTK (fedora)
Linux GTK (opensuse)
```

The job is declared as `Linux GTK (${{ matrix.family }})` and is **path-skipped** on a
rune-desktop-only diff, so its matrix never expands and those 5 required contexts are
absent rather than failing. This is a standing repo-ruleset condition that hits every
rune-desktop-only PR identically, including #456 and #458, which merged anyway. Nothing
for dev1 to change here.

---

## Criteria

### 1. File open in Edit mode → clicking its Changes row switches to Diff and renders the patch — **PASS** (inherited from #457, already on base; not regressed)

This criterion's code landed in **#457** (`1306a61`) and is on the PR's base. #459 touches
no file under `file_tab/` or `diff_viewer/`. Graded against the combined shipping tree, as
the card's chain spans three PRs.

Test-proven by two tests, both `... ok` in the head CI run and in my own run of the head:

* `screens::workspace::file_tab::tests::choosing_an_open_file_in_changes_shows_its_diff_in_the_same_scope`
  — loops over `EDIT_TAB` and `PREVIEW_TAB`, asserts `mode != Mode::Diff` first, then after
  `Msg::OpenIn` asserts `mode == Mode::Diff` **with no manual Diff selection** plus
  `app.has("diff-viewer-no-diff")` (the diff view is on show).
  `file_tab/tests.rs:333-344`.
* `screens::workspace::file_tab::tests::a_diff_left_behind_is_read_again_on_return`
  — covers the "renders the patch" half: `assert!(app.has("diff"))` after a re-read.
  `file_tab/tests.rs:356+`.

### 2. Leaving a workspace with Timeline open, a git event there, return shows the NEW timeline — **PASS, RED reproduced by me**

This is #459's own fix. **I did not take the PR body's word for the red-before state.**
The PR body claims RED on `fc6b158` (#458's pre-squash branch head). I produced the RED on
the PR's **own base** `b4f2101` (the squash-merged #458), which is the tree that actually
shipped, by splicing head's test file onto base and changing nothing else:

```
### tree = b4f2101 (base) + head's panels/tests/split.rs
### head split blob  = ba41b4680a7cff2b689956b9f93818971fcac9f6
### worktree blob    = ba41b4680a7cff2b689956b9f93818971fcac9f6   <- byte-identical to the shipping test
### resource.rs blob = fb227d1b80c6859d4697f07455dc43e444f19626
### base resource    = fb227d1b80c6859d4697f07455dc43e444f19626   <- unfixed, straight from base
### sentinel Ticket (expect 0 = no ticket mechanism at all) = 0
### sentinel chat_read (expect 1 = #457 per-panel counter still present) = 1
```

```
thread '...::a_read_from_before_leaving_does_not_replace_the_one_made_on_return'
panicked at src/screens/workspace/panels/tests/split.rs:176:5:
assertion `left == right` failed: the read made on return stays
  left: 1
 right: 5
test result: FAILED. 0 passed; 1 failed; 0 ignored; 1513 filtered out; finished in 17.30s
```

The failure lands on the **final** assertion at `split.rs:176`; the two assertions above it
(`now.len() > 1`, `answered.load(...) == 2`, "one read before leaving, one on return") both
**passed**, so this is an assertion-level RED on the behaviour, not a setup or compile
failure. `1513 filtered out` + the 1 selected = 1514 = base's 1513 plus exactly this test.

GREEN on `fc7c3023`: `... ok` in the head CI log and in my own full-suite run.

### 3. An open file's diff is refreshed on workspace re-entry — **PASS** (inherited from #458, already on base)

Test-proven on the head by `screens::workspace::diff_viewer::tests::a_diff_read_before_leaving_does_not_replace_the_one_read_on_return`
(#458's regression test, `diff_viewer/tests.rs:249`) and
`screens::workspace::file_tab::tests::a_diff_left_behind_is_read_again_on_return`, both
`... ok` on `fc7c3023`.

I also checked independently — because the PR body makes a claim about code **outside** the
diff — that the diff viewer is not exposed to the very flaw Greptile's `r5037321034` found
in `Resource`. The body says the viewer keeps its own `reads` counter "because it stores its
state in `Fetch<()>`, not `Resource<T>`". That is accurate **and** safe:
`diff_viewer::state::State` holds `viewers: BTreeMap<String, Viewer>`, created once per
workspace with `or_default()` and mutated only by `rename` (`remove` + `insert` of the *same
value*, so `reads` survives). `Msg::Close` sets `target = None` and clears the pane but
**never recreates the `Viewer`**, so `reads` cannot reset the way a reopened `Comparison`'s
`Resource` did. The guard at `diff_viewer/update.rs:82`
(`viewer.target != Some(&target) || viewer.reads != read`) therefore holds across
close/reopen. No finding.

### 4. Chat A → B while A's Summary is in flight leaves "Current chat" showing B — **PASS**

This criterion's test came from #457, but **#459 rewires the path it covers** (it deletes
`summary::State::chat_read` and routes the briefing read back through `resource::read` +
`cancel()`), so it is a live regression surface on this PR rather than inherited code.

`screens::workspace::panels::summary::tests::a_late_briefing_for_a_chat_left_behind_does_not_replace_the_current_ones`
is `... ok` on `fc7c3023` in both the CI log and my run.

I read the rewrite rather than resting on the green. The two shapes are equivalent:

* **Before:** `state.chat_read = state.chat_read.wrapping_add(1)` **unconditionally**, then
  early-return when `chat` is `None`; the response closure compared `state.chat_read != ticket`.
* **After:** `None` branch calls `state.chat.cancel()` (which calls `overtake()` and mints a
  fresh ticket); `Some` branch calls `read(...)`, whose `begin()` also calls `overtake()`.
  Both arms invalidate any read still out, exactly as the unconditional bump did.

Deleting the parallel counter removes the second copy of the mechanism rather than weakening it.

### 5. A comparison closed and reopened does NOT take an answer minted before the close — **PASS, RED reproduced by me**

The P1 Greptile raised on #459's own first head (`discussion_r5037321034`). RED produced by
me on `eaff6730` by splicing head's test file over the unfixed tree:

```
### tree = eaff6730 + head's checkpoints/tests.rs
### head test blob   = 686082ae2e083e17646f3294478f6583417baaf7
### worktree blob    = 686082ae2e083e17646f3294478f6583417baaf7   <- byte-identical to the shipping test
### resource.rs blob = 13ef5d81b9b227dcc1219d98ec29623d78c11661
### eaff673 resource = 13ef5d81b9b227dcc1219d98ec29623d78c11661   <- unfixed, straight from eaff6730
### sentinel AtomicU64 (expect 0 = fix absent)                     = 0
### sentinel self.latest.0.wrapping_add (expect 1 = per-Resource)  = 1
```

```
thread '...::a_comparison_closed_and_reopened_keeps_the_answer_read_on_reopening'
panicked at src/screens/workspace/panels/checkpoints/tests.rs:242:5:
assertion `left == right` failed: the answer read on reopening stays
  left: "stale"
 right: "fresh"
test result: FAILED. 0 passed; 1 failed; 0 ignored; 1518 filtered out; finished in 5.08s
```

Again assertion-level: `answered.load(...) == 2` ("one read per opening") and
`open.checkpoint == 1` both passed first, so the harness drove the open → close → reopen
sequence correctly and only the diff text was wrong. Matches the dev's claimed
`left: "stale", right: "fresh"` exactly.

GREEN on `fc7c3023`. Note the splice reverts `resource.rs` wholesale to `eaff6730`, so the
per-`Resource` counter is the **only** variable and the test file is byte-identical to the
one that ships — no mutation of mine is in the result.

### 6. `Ticket` monotonicity under the global counter — **PASS**

Whole-tree reads at `fc7c3023`:

* **The only mint** is `Ticket::next()` (`panels/resource.rs:33-36`):
  `static NEXT: AtomicU64 = AtomicU64::new(1); Self(NEXT.fetch_add(1, Ordering::Relaxed))`.
  It is a **private `fn`** (no `pub`), so nothing outside `panels::resource` can call it.
* **Nothing else can construct a `Ticket` at all.** `pub struct Ticket(u64)` has a private
  tuple field, so no other module can write `Ticket(n)`. Whole-tree grep for `Ticket` outside
  `resource.rs` returns exactly three hits, all type-name-only: `checkpoints/update.rs:5`
  (import), `checkpoints/update.rs:26` (the `Msg::Compared { ticket: Ticket }` field) and
  `panels/mod.rs:30` (re-export). The `Ticket` at `os/updater/live.rs:10,52` is an unrelated
  type from the `rune-update` crate, not this one.
* **Default 0 is never issued.** `Ticket::default()` is `Ticket(0)` and is used at exactly
  one place — `Resource::default()`'s `latest: Ticket::default()` (`resource.rs:45`). With
  the counter starting at 1, a freshly-constructed `Resource` has a `latest` no answer can
  ever match. That is the invariant closing `r5037321034`.

**Asked explicitly: does anything else construct a `Resource` or a bare `Ticket` outside
`Ticket::next()`?**

* Bare `Ticket`: **no**, beyond the single `Ticket::default()` at `resource.rs:45` described above.
* `Resource`: **yes, two production sites plus derived defaults, and all of them are safe.**
  `panels/context/mod.rs:34` (`list: Resource::default()` in a hand-written `Default`) and
  `panels/checkpoints/update.rs:191` (`diff: Resource::default()` — the comparison rebuilt on
  reopen, i.e. the exact site Greptile flagged), plus `#[derive(Default)]` on the other panel
  state structs (summary ×4, todos, checkpoints `list`, processes ×4, timeline). Every one
  starts at `latest = Ticket(0)`, which the counter never issues, so a new `Resource` accepts
  nothing until its own `begin()`.
* The panel **records** themselves are not recreated either: `panels::State::open:
  BTreeMap<String, Panels>` is mutated only at `mod.rs:120-121` (`rename` — `remove` then
  `insert` of the same value) and `mod.rs:139` (`entry(name).or_default()`). dev1's claim in
  the PR body ("panel records are created once per workspace and only moved on rename")
  checks out; the global counter makes it moot in any case.
* Executable proof: `panels::resource::tests::a_resource_made_afresh_takes_no_answer_meant_for_the_one_it_replaced`
  asserts `before != now` across two independent `Resource`s and that the replacement keeps
  its own answer — `... ok` on the head; and my RED at §5 shows the same test tree failing
  without the global counter.

**One note for @chief, non-blocking, no change requested:** `Default` is *derived* on
`Ticket`, so `Ticket::default()` is reachable anywhere `Ticket` is (it is re-exported from
`panels`). `settle(Ticket::default(), Ok(v))` on a never-begun `Resource` would be accepted,
since that resource's `latest` is also `Ticket(0)`. No call site does this and none can reach
it by accident — `settle`'s only two callers (`resource.rs:151`, `checkpoints/update.rs:70`)
pass a ticket that came from `begin()`. So the invariant is held by convention rather than by
the type; `latest: Option<Ticket>` or a hand-written non-public `Default` would make it
structural. Not a defect and not worth a round on this PR. (`fetch_add` wrapping at 2^64 is
likewise not reachable at any plausible read rate.)

### 7. PR body headings and the out-of-scope `Fetch` disclosure — **PASS**

All five exact headings present, in order: `## Summary` (line 1), `## What Changed` (4),
`## Why` (14), `## User Impact` (23), `## Validation` (27).

`## Validation` does **not** silently omit the `Fetch` exposure — it names it:

> **Out of scope:** the Changes list and Files listing have the same unordered-reply exposure
> in their separate `Fetch` type.

I checked the disclosure is true rather than decorative. `screens/workspace/fetch.rs`'s
`Fetch::settle(result)` takes **no ticket at all**, and five production call sites are
unguarded — `changes/update.rs:71` (Changes list), `files/update.rs:50` (Files listing),
`file_tab/update.rs:223` and `file_tab/review.rs:92` (file comments),
`chat_tabs/context.rs:162` (chat context sources). The one `Fetch` user that *is* guarded is
`diff_viewer/update.rs:86`, by its own `reads` counter plus the `target` check (§3).

---

## Full-suite and no-regression evidence

**CI, head `fc7c3023`** (`Rune desktop`, job `158879646779`):
`test result: ok. 1520 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 775.29s`
plus `15 passed` and `9 passed` in the integration binaries.

**CI, base `b4f2101`** (`Rune desktop`, job `158858239984`, run `51409124745`, all 10 steps
`success`, checkout line confirms `HEAD is now at b4f2101`):
`test result: ok. 1513 passed; 0 failed; ...`

Arithmetic is not the proof, so I set-diffed the test **names** out of both job logs:

```
$ wc -l base-tests.txt head-tests.txt
1537 base-tests.txt
1544 head-tests.txt

$ comm -23 base-tests.txt head-tests.txt      # on BASE but NOT on HEAD
(empty)

$ comm -13 base-tests.txt head-tests.txt      # new on HEAD
screens::workspace::panels::checkpoints::tests::a_comparison_closed_and_reopened_keeps_the_answer_read_on_reopening
screens::workspace::panels::resource::tests::an_earlier_answer_does_not_end_the_later_read
screens::workspace::panels::resource::tests::an_earlier_read_answered_last_is_dropped
screens::workspace::panels::resource::tests::a_resource_made_afresh_takes_no_answer_meant_for_the_one_it_replaced
screens::workspace::panels::resource::tests::a_value_set_or_a_cancel_overtakes_a_read_still_out
screens::workspace::panels::resource::tests::one_read_answered_once_is_taken
screens::workspace::panels::tests::split::a_read_from_before_leaving_does_not_replace_the_one_made_on_return
```

The base name set is a **strict subset** of the head's: nothing renamed, deleted or silently
skipped, +7 exactly matching this PR's additions. None of the 7 names appears anywhere in the
base log.

**My own run on the build host** at `fc7c3023`, from `crates/rune-desktop` with
`ARCHDUCTOR_ARCHCAR_LISTEN` unset (`phase1.log`):

```
### sha: fc7c3023318e1a9d16fac24ab8df545d5d330491
### sentinel Ticket::next = 1
### sentinel AtomicU64::new(1) = 1
### fmt exit=0
### clippy exit=0
```

(see `head-test.log` for the full-suite transcript and its `test result:` line)

---

## Why there are no product screenshots

I attempted the GUI path and it is not available: `archductor-rune` is a Rune-framework
desktop app and the only runtime surface in CI is the `Render the app headless` step, which
emits snapshot artifacts rather than a drivable preview. There is no deploy preview, no web
build and no `--remote-debugging-port` target for this crate, and the box this review ran on
has no display server bound to it. All seven criteria are therefore **test-proven** rather
than visually captured — and none of them is a criterion only a human eye can settle: each
is an assertion about which answer a panel ends up holding, which the suite reads directly
out of the state tree (`panels.timeline.events.value()`, `open.diff.value().text`,
`file(&app).mode`). The screenshots attached are of GitHub's own state — the CI result on the
final sha and Greptile's re-review footer — where an image is the right artifact.

---

## Findings

**None blocking.** No `request-changes`.

Two notes, neither a change request and neither a card:

1. (§6) `Ticket`'s derived `Default` leaves the "0 is never issued" invariant held by
   convention rather than by the type. Unreachable today; mechanism is the author's call.
2. (§7, genuinely outside this PR, pre-existing on base) `screens/workspace/fetch.rs`'s
   `Fetch::settle` carries the same unordered-reply race this PR closed for `Resource<T>`,
   unguarded at five production call sites (Changes list, Files listing, file comments ×2,
   chat context sources) — @chief's call whether it ever becomes work.

Merge gate: all checks green or skipped on `fc7c3023`, zero failures, Greptile settled on the
final sha with its single P1 resolved. The `BLOCKED` merge state is the repo-wide missing
`Linux GTK (<family>)` contexts described above, not an unapproved review and not a red check.
**@chief owns the merge; I have not merged and will not.**
