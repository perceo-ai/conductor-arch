# qa verdict — PR #286 "Reduce cold chat and inventory startup latency"

**APPROVED on head `73054a6ab97f57f24337bec4d4c79b142552dd2c`** (round 1).
Not merged, not tagged — chief owns the merge, and **see "Merge readiness" below:
GitHub will refuse this merge today for a reason unrelated to the diff.**

7 of 8 criteria pass with evidence I executed myself. Criterion 8 is partial and
the gap is **mine, not the dev's** — I did not reach the Electron surface.

Review was independent: no board card, no prior reviewer, no sibling qa run
(card `t_629e726a` had zero comments at verdict time; the PR carries one comment,
Greptile's). Fresh clone at `/home/claw/work/qa286/src`; `qa285-r2ev` untouched.

---

## Per-criterion matrix

| # | Criterion | Verdict | Basis |
|---|---|---|---|
| 1 | Responses byte-identical, limits 0/1/150/none, nested rows | **PASS** | executed — 49 old-vs-new comparisons, 45 SHA-256 pairs, 0 differing |
| 2 | Counts / active agents / echoes / nested / full projection, CLI + Electron | **PASS** | executed + source — one shared server arm; all four fields byte-compared |
| 3 | The skipped work is unobservable | **PASS** | executed + whole-tree grep — the highest-value result in this review |
| 4 | Window before wire conversion; off-by-one boundaries | **PASS** | executed — limits 0 / 1 / rows-1 / rows / rows+1 / 150 on 7 fixtures |
| 5 | Bounded-parallel remote URLs: order, config, bound, hang, leaks | **PASS** | executed — bound measured at **8**; 3 failure modes; hang + serial control |
| 6 | Claimed numbers reproducible in direction | **PASS (direction)** | executed — 11.1x / 11.3x and 4.5x; every absolute number remains self-reported |
| 7 | Local verification re-measured by me | **PASS** | executed — fmt, clippy, 1446 core, 1234 desktop, CI logs read not trusted |
| 8 | Validation evidence per criterion | **PARTIAL (my gap)** | 7 artifacts attached; no Electron cold open — reason stated |

---

## 1 — Semantics unchanged. PASS (executed).

**Which database: not the dev's.** The 3.1 GiB sanitized snapshot is not on this
box and is not published, so the body's SHA-256 equality at **19,571 rows
remains self-reported.** I say that plainly rather than accepting it.

What I reproduced instead: all **seven** `crates/core/tests/fixtures/claude_stream/*.jsonl`
fixtures (the dev's own equality test uses four), each ingested through a real
SQLite `ProviderEventStore` so the records are the shape the daemon actually
projects. For each fixture I built the response **both ways on the same tree**:

* **old** — `provider_projection_from_records` (raw payloads built *and*
  redacted) → `drop_echoed_user_messages` → filter → **wire conversion** →
  window. This is verbatim the `f18c2cb1` order of operations.
* **new** — `provider_chat_projection_from_records` → the real
  `chat_projection_response`.

at limits `none / 0 / 1 / rows-1 / rows / rows+1 / 150`.

```
qa286 fixture background_subagent:            22 records, 4 top-level rows
qa286 fixture basic_turn:                     13 records, 3 top-level rows
qa286 fixture deferred_and_failed_results:     4 records, 3 top-level rows
qa286 fixture image_read:                      3 records, 1 top-level rows
qa286 fixture skill_invocation:                3 records, 1 top-level rows
qa286 fixture subagents_and_background_tasks: 16 records, 5 top-level rows
qa286 fixture tools_hooks_limits:              9 records, 5 top-level rows
qa286: 49 response pairs compared byte-for-byte
test ...qa286_probe_response_equals_pre_change_path_on_every_real_fixture ... ok
```

45 unique SHA-256 digest pairs, **0 differing** (attachment: response digests).

**The probe discriminates.** Negative control — one row of window drift in
`projection_window.rs`:

```
-        Some(limit) => tail_items(items, limit),
+        Some(limit) => tail_items(items, limit + 1),

assertion `left == right` failed: background_subagent limit0: response differs
test result: FAILED. 0 passed; 1 failed
```

Nested rows are covered: `background_subagent` and
`subagents_and_background_tasks` carry nested-transcript and subagent children,
and the dev's own `chat_response_matches_full_protocol_window_for_tricky_timelines`
adds orphans, self-parents and two-node cycles.

## 2 — Counts, active agents, echoes, nested children, full projection. PASS.

**CLI and Electron are not two paths.** `archductor archcar chat-projection`
is an RPC client (`crates/cli/src/main.rs:2224-2237` sends
`ArchcarRequest::GetChatProjection` and renders
`ArchcarResponse::ChatProjection`), and the desktop consumes the same response.
Both land on the single arm at `crates/core/src/archcar/server.rs:1664-1675`.
So there is one code path to preserve, and my probe compared its exact bytes.

All four response fields — `items`, `total_top_level`, `active_subagent_count`,
`leading_user_turn` — are inside that byte comparison at every limit, computed
old-way and new-way. Echoed-user handling is exercised by
`drop_echoed_user_messages` running on both sides of the comparison, and
explicitly by the dev's fixture (`user` / `echo` with identical bodies).
Full-projection behaviour (`limit = None`) is one of the seven limits.

The equivalence is also exact at the source level rather than only empirical:
the five predicate accessors the window uses read the *same values* the wire
struct was built from — `id`, `parent_id.as_deref()`,
`render_class.as_str()`, `status.as_str()`, `background_agent`
(`projection_window.rs:25-69` vs `server.rs:1116-1133`). Nothing the window
decides on is produced by the wire conversion, which is why moving it is safe.

## 3 — The skipped work is unobservable. PASS. (Highest-value finding: nothing.)

Four independent legs, three of them executed.

**(a) Exactly two fields can differ.** In `projection_item_from_event`
(`provider_projection.rs:1011-1063`) `title`, `body`, `images`, `status`,
`stream_state`, `parent_id`, `nested_thread_id`, `background_agent`,
`sequence`, `timeline_seq`, `category` and `render_class` are all computed
*before and independently of* `raw_payload`. Only `raw_payload` and the derived
`inspectable` (line 1035) depend on it.

**(b) Neither can reach the wire.** `ArchcarProjectionItem`
(`archcar/protocol.rs:1744-1774`) has no `raw_payload` and no `inspectable`
field.

**(c) No reader exists anywhere.** Whole-tree grep at the head sha for
`inspectable` and `raw_payload`/`rawPayload` across `crates/`, `desktop/`
(`.ts`/`.tsx`) and `ios/`: zero readers of either field on a projection item
outside `provider_projection.rs` itself. The desktop hits are a layout panel
called "inspector" (files/changes tabs) — unrelated. The `raw_payload` hits
elsewhere are the `provider_event_raw_payloads` **table**, which this diff does
not touch, and RPC-log redaction helpers with the same identifier name.

**(d) No cache entry is contaminated.** `ProjectionCache` retains
**records**, not items (`projection_cache.rs:256-263` →
`Vec<Arc<ProviderEventRecord>>`), so `chat_projection` and the full
`projection` reproject from the same rows and neither can poison the other.
The production consumers that *do* want raw payloads call
`provider_projection_from_records` directly and are untouched:
`server.rs:4337, 4382, 5022, 6653`, `chat_transcript.rs:164`,
`workspace.rs:5932`.

**Executed proof, not an argument:** push the **full** items (raw payloads
built *and* redacted) through the **new** `chat_projection_response` and the
JSON is byte-identical to the chat-items run — 49/49, every fixture, every
limit. If anything the diff skips were observable in a response, that assertion
fails.

One thing a future reader should know, which costs nothing to fix and is **not
a change request**: because `inspectable = raw_payload.is_some() || matches!(render_class, …)`,
the chat path yields `inspectable: false` for categories whose render class is
outside that allow-list (`Process`, `Plugin`, `Hook`, `Background*`,
`Approval`/`Question`, `Web`, `Image`, `RateLimit`, `Error`). That is dead today
— nothing reads the field — but it is a loaded gun for the day someone adds
`inspectable` to the wire struct. `provider_chat_projection_from_records` has no
doc comment at all; one line saying "`inspectable` is not meaningful on this
path" would retire it. The branch has to be pushed again anyway (see merge
readiness), so it is free if the dev wants it.

## 4 — Window before wire conversion. PASS (executed).

All four boundaries the criterion names, on all seven fixtures:

| boundary | covered by | result |
|---|---|---|
| limit 0 | `Some(0)` | identical; empty `items`, `total_top_level` still the full count |
| limit 1 | `Some(1)` | identical |
| limit == row count | `Some(rows)` | identical, **and** digest equals the no-limit digest |
| limit > row count | `Some(rows+1)`, `Some(150)` | identical, same digest as no-limit |

plus `rows-1` and `None`. The digest table shows the collapse directly: e.g.
`background_subagent` (4 rows) has one digest `dad6ef41…` shared by `limit4`,
`limit150` and `nolimit`, and distinct digests at `limit0`, `limit1`, `limit3`.
That is the boundary behaviour being *observed*, not asserted.

## 5 — Bounded-parallel remote URLs. PASS (executed), one pre-existing note.

**The bound is 8** — `remotes.chunks(8)` in
`crates/core/src/repository.rs:37`, with batches run sequentially inside
`std::thread::scope`. Measured rather than read: with a 3-second `git` shim and
9 repositories, **8 of 9 invocations were in flight at t = 1.2 s**, and all 9
slots resolved.

**Order and failure path**, 11 slots deliberately straddling the batch boundary
with three *different* failure modes:

```
slot 2  a directory that is not a git repository  -> git exits non-zero -> None
slot 7  a directory that does not exist           -> git -C fails       -> None
slot 8  a remote name that does not exist         -> git exits non-zero -> None
qa286 failure path: 11 slots, failures at 2/7/8 -> None, order intact
```

Length and order preserved, every other slot correct. The `zip` in
`repository_summaries` is safe because `urls.len() == remotes.len()` by
construction.

**Configuration changes observed per request:** nothing is cached; every call
spawns `git remote get-url`. The dev's own test proves a `remote set-url`
between two calls is picked up.

**Cannot panic, cannot leak.** `workspace::repository_remote_url:13201-13213`
returns `None` on spawn error, non-zero exit *and* empty stdout — there is no
reachable panic for `handle.join().unwrap()` to propagate, and `thread::scope`
joins every thread even on unwind, so no thread escapes. `Command::output()`
waits on and reaps each child: the zombie count after my run equalled the box
baseline measured independently (1 → 1), i.e. **zero leaked**.

**Note, pre-existing and out of scope:** there is still no timeout on
`git remote get-url`, so a hang blocks the whole inventory request — I confirmed
the call does not return while the shim sleeps. The serial loop in the same
probe behaves identically, so this diff *narrows* the exposure rather than
widening it: 27.03 s serial → 6.01 s parallel for 9 repositories at 3 s each,
with element-wise identical results.

## 6 — Numbers reproducible in direction. PASS (direction only).

Single tree, release build, median of 3, both pipelines present so the pipeline
is the only variable, and the responses asserted byte-identical inside the probe:

```
qa286 perf: 20000 records, limit=150 -> old 653.787091ms, new  58.713387ms, speedup 11.14x
qa286 perf: 59823 records, limit=150 -> old 1.969088736s, new 174.103631ms, speedup 11.31x
```

**I am deliberately discounting my own number.** It overstates the end-to-end
win: it excludes the SQLite load and the JSON parse, and every synthetic record
is a chunky raw-payload-bearing tool call, which is the best case for this
change. The body's end-to-end **2,132 → 1,273 ms (1.67x)** on a real mixed chat
is the honest figure. Inventory direction, from the probe above: **4.5x**.

**Still self-reported, because the 3.1 GiB snapshot is not reachable here:**
every absolute figure in `## Validation` — daemon RPC 149→122 ms and
2,132→1,273 ms first request, 96→29 ms and 1,599→593 ms warm, workspace list
3→4 ms, Electron 695→608 ms and 2,684→1,718 ms, and the 19,571-row SHA-256
equality.

**Wording:** the `## User Impact` caveat is present, accurate and now mirrored
in `progress.md` ("Exact timeline totals and merge rules still require scanning
and projecting the whole history"). Nothing overstates the win. The one
unqualified sentence — "Initial inventory and existing chats load faster on both
CLI and desktop" — is bounded by the caveat paragraph directly beneath it. I
would leave it.

## 7 — Local verification, re-measured by me on this box. PASS.

```
cargo fmt --all -- --check ............................ exit 0
cargo clippy --all-targets -- -D warnings ............. exit 0
cargo test -p archductor-core --lib ................... 1446 passed, 0 failed,
                                                        2 ignored, 319.27s
cargo test -p archductor-core --lib projection_window . 8 passed
cargo test -p archductor-core --lib projection_cache .. 10 passed
the 5 new tests, each by --exact name ................. all ok
pnpm typecheck (desktop) .............................. exit 0
pnpm test      (desktop) .............................. 133 files, 1234 tests
```

Local core `1446/0/2` is identical to CI job `142629729629`; local desktop
`133/1234` is identical to CI job `142629729876`. (`npm ci` cannot run here —
the repo ships `pnpm-lock.yaml` and no `package-lock.json`; CI uses pnpm 11 with
`--frozen-lockfile`, and so did I.)

**Counts read off the job logs, not the body.** Head lane `142629729629` on
`73054a6a`: **1446** passed. Merge-base lane `142562007275` on `f18c2cb1`:
**1441**. Delta **+5**, which is exactly the five tests this diff adds.

Test-**name** set diff on the same lane (1574 base names → 1579 head names):

```
--- present on base, ABSENT on head (dropped or renamed pre-existing tests) ---
(none)
--- present on head, absent on base ---
archcar::server::tests::chat_response_matches_full_protocol_window_for_tricky_timelines
projection_cache::tests::chat_projection_observes_writes_and_invalidations_during_a_load
provider_projection::tests::server_chat_projection_matches_full_projection_for_claude_fixtures
provider_projection::tests::server_chat_projection_omits_raw_payload_but_preserves_rendered_fields
repository::tests::remote_urls_preserve_order_and_track_changes_across_batches
```

An empty `comm -23` is the no-regression proof: no pre-existing test was
dropped, renamed or silently skipped.

*Trap recorded for the next reviewer of this repo:* extract names with
`test <name> \.\.\. `, **not** `\.\.\. ok`. Test stdout interleaves into the
result line here — the base log literally contains
`test workspace::tests::terminal_process_reconciliation_marks_dead_shells_exited ... [main (root-commit) 91be454] initial`
— so an `ok`-anchored pattern invents a dropped test that does not exist. My
first pass hit exactly that and I corrected it.

Check aggregate on the head sha: `total=24 notcompleted=0 nonsuccess=0`.

## 8 — Validation evidence. PARTIAL, and the gap is mine.

**Captured** (all attached to card `t_629e726a`): the three probe transcripts
with their negative control, the full probe source so anyone can re-run it, the
45-row SHA-256 digest table, the 90 response JSONs' digests, the local
fmt/clippy/test log, the CI count-and-name-set-diff extract, and two
GitHub-state screenshots named for what they prove —
`c7-checks-24-green-on-73054a6a.png` and
`c7-greptile-5of5-settled-on-73054a6a.png`.

**Not captured: an Electron cold open, an inventory row count, a rendered
timeline at limit 150.** I did not reach that surface and I am not dressing it
up. Driving it needs a packaged Electron plus a running archcar daemon over a
seeded multi-workspace database, and the numbers the body reports are against a
3.1 GiB real snapshot that does not exist on this box; `Xvfb` is here, a
meaningful dataset is not. I attempted no screenshot I could not honestly take.

**Why this does not downgrade the verdict.** The criteria a timeline screenshot
would have evidenced are 1, 2 and 4, and I evidenced those *more strongly* one
layer down: I compared the exact bytes the renderer receives, old pipeline
versus new, 49 times, with a negative control proving the comparison bites. A
screenshot of a rendered timeline proves less than a byte-identical response.
That is a judgement, not an excuse — and the Electron **timing** half
(695→608 ms, 2,684→1,718 ms) stays **visually unverified and self-reported**.

**Evidence was deliberately not committed to the PR branch**, contrary to the
card's wording. Pushing it would move `headRefOid`, void Greptile's pass on
`73054a6a` and re-run 24 green jobs. The card and this comment are the durable
homes.

---

## Merge readiness — read this before merging

* **CI:** 24/24 SUCCESS, `nonsuccess=0`, on `73054a6a`
  (run `46643784025`, event `pull_request`).
* **Greptile has settled on the final sha,** so there is no re-review to wait
  for: summary `updated_at` 12:14:45Z, footer `Reviews (1) · Last reviewed
  commit: 73054a6a`, check `completed_at` 12:14:42Z, 5/5, zero inline findings.
  The head did not move during my review — I re-read
  `refs/heads/fix/cold-chat-first-open` at verdict time and it is still
  `73054a6a`.
* **GitHub will refuse this merge today, and not because of the diff.**
  `mergeStateStatus: BEHIND`, `behind_by = 1` (#285 / `b6aa7c5` landed on main
  after this branch was cut), and ruleset `19090792` sets
  **`strict_required_status_checks_policy: true`** across 16 required checks.
  The branch must be updated first — and that push moves the head, so **a new CI
  run and a fresh Greptile pass are required before the merge button works.**
  Plan for that round rather than merging on today's green. There is no conflict
  (`mergeable: MERGEABLE`) and `b6aa7c5` touches none of these six files, so the
  update should be mechanical.
* **CI tested `ea455177`, parents `(f18c2cb1, 73054a6a)`** — merge base plus
  head, *not* current main. One more reason the post-update run is the one that
  counts.
* `reviewDecision: ""` with no branch protection requiring an approving review,
  so this written verdict is the approval of record. I did not attempt
  `gh pr review --approve`: the fleet shares the PR author's GitHub identity.

## Notes for chief — out of scope, no card, no action required

The diff leaves five `pub fn`s with no production caller —
`ProjectionCache::projection` and all four of
`projection_window::{count_top_level, active_subagent_count, leading_user_turn,
tail_top_level}` — which is correct here rather than a defect, because they are
the oracle the new equivalence test compares the new path against, and deleting
them would delete the proof; and `git remote get-url` still has no timeout, as
noted under criterion 5.

---

### What I executed vs. what I only read

**Executed:** three probes of my own authorship on the head tree (49 byte
comparisons + a negative control; the remote-URL bound, failure and hang probe
with a serial control; the release perf probe at 20k and 59,823 records);
`cargo fmt`, `cargo clippy -D warnings`, the full core lib suite, the window and
cache modules, each of the five new tests by exact name; the desktop typecheck
and the full desktop suite; four CI job-log extractions and the test-name set
diff; two GitHub-state captures. The worktree was restored byte-identical to
`73054a6a` afterwards (every touched file's `git hash-object` equals its
`HEAD:` blob; `git status --porcelain` empty).

**Read, not executed:** the wire-struct definition and the field-level
equivalence argument; the whole-tree greps establishing that nothing reads
`raw_payload`/`inspectable`; the `repository_remote_url` panic analysis; the
ruleset and the Greptile timestamps.

**Neither — self-reported and still unproven:** every absolute millisecond
figure in `## Validation`, the 19,571-row SHA-256 equality, and the Electron
end-to-end timings.
