# qa independent review — PR #298, sha `40f4e65cf88e8680f8652e1ceeb95d467791be19`

Board task `t_b3f917c6`. Reviewer: qa. I did not write this code and took nothing
from the PR body as evidence — every number below came from a command I ran.

Branch state at verdict time: head `40f4e65c` (unchanged for the whole review, read
from `refs/heads/fix/stale-pid-archive`, not from a cached `headRefOid`), base `main`
tip `8bcf2280e599300a584de054ec27ba2f8c097072`, `ahead=1 behind=0`. The `main` ruleset
sets `strict_required_status_checks_policy: true`, so the zero `behind_by` matters: the
branch needs no update commit and the greens below are the ones that ship.

CI run `48612112443` on exactly this sha: 22 jobs `success`, 2 `failure` —
`Dependency Scan` (repo-wide serde 1.0.229 yank, task t_3d5c88d7) and the
`archductor/ci-gate` cascade from it. Out of scope per the card.

Greptile review clock: the only push is `40f4e65c` at `2026-12-10T18:05:23Z`; Greptile's
comment is `created_at 18:08:20Z`, `updated_at 18:08:23Z` — **after** the push, so the
re-review has settled rather than lagging. Zero line comments
(`pulls/298/comments` is empty).

---

## 1. Absent-root early return runs BEFORE descendant discovery, and signals nothing — PASS

Line numbers re-read from the tree at `40f4e65c`.

`crates/core/src/platform.rs`, inside `pub fn kill_process_tree` (`:520`):

```rust
520  pub fn kill_process_tree(root: u32, grace: std::time::Duration) -> TreeKillReport {
521      let mut report = TreeKillReport::default();
522      let result = (|| -> Result<(), String> {
523          if root <= 1 || root == std::process::id() {
524              return Err(format!("refusing to signal process tree {root}"));
525          }
526          let table = tree_process_table()?;
527 +        // A root that is already gone was never signalled here, so there is
528 +        // no identity to have mistaken: the tree has nothing left to stop.
529 +        // Its orphans were reparented on exit and are unreachable from `root`
530 +        // either way.
531 +        if !table.iter().any(|process| process.pid == root) {
532 +            return Ok(());
533 +        }
534          let links: Vec<_> = table            // <-- descendant discovery starts here
535              .iter()
536              .map(|process| (process.pid, process.ppid))
537              .collect();
538          let mut pids = vec![root];
539          pids.extend(descendants_in(root, &links));
```

Ordering: the new guard is at `:531-533`, descendant discovery (`links`,
`descendants_in`) at `:534-539`. The guard is strictly before it. ✔

Nothing is signalled on that path, and this is structural rather than incidental:
`report` is `TreeKillReport::default()` (`:521`) and the early `return Ok(())` exits the
closure before any `signal_tree_process` call, before `report.signalled.push` (`:553`, `:588`), before
`report.forced = true` (`:586`), and before `report.survivors = ...` (`:594`). Because the
closure returns `Ok`, the `if let Err(error) = result` tail (`:597-602`) — whose `:599-601` is the only code
that pushes `root` into `survivors` — does not run. `TreeKillReport` derives `Default`
(`:285-293`, fields at `:286-293`) with `Vec` fields and a `bool`, so the returned report is
`{signalled: [], survivors: [], forced: false}`.

Executed confirmation of all three fields, from my own RED/GREEN pair and from the
orphan probe (§2b): `report=TreeKillReport { signalled: [], survivors: [], forced: false }`.

## 2. Every fail-closed guard still fails closed — PASS (with two honest gaps, both pre-existing)

The load-bearing argument is that the new guard and every surviving guard are
**mutually exclusive by construction**: the guard fires only when `root` is ABSENT from
the table, while every identity/refusal guard requires `root` to be PRESENT, and the two
discovery/verification guards are failures of `tree_process_table()` itself, which is
evaluated at `:526` — *before* the new check — and still `?`-propagates. I did not take
that on trust; roll-call below, every line `... ok` taken from my own full-lib run on the
head (`ev/qa298_head_lib.log`).

| guard | pinning test | my run |
|---|---|---|
| pid present, `started` (lstart) changed | `platform::tests::tree_kill_refuses_a_changed_process_identity` (`:1581`) | ok |
| identity changed mid-escalation (real `ps` shim) | `platform::tests::tree_kill_refuses_escalation_when_identity_changes` (`:1625`) | ok |
| `start_ticks` absent/unverifiable ⇒ refuse to signal | `platform::tests::linux_does_not_signal_a_pid_reappearing_after_capture` (`:1845`) | ok |
| `start_ticks` source: exited vs reused vs denied | `platform::tests::missing_stat_is_only_ignored_when_the_process_has_exited` (`:1864`) | ok |
| discovery failure (no `ps` on PATH) | `platform::tests::tree_kill_fails_closed_without_ps` (`:1478`) | ok |
| verification failure (`ps` fails on the 2nd read) | `platform::tests::tree_kill_fails_closed_when_verification_fails` (`:1540`) | ok |
| refuse to signal this process | `platform::tests::tree_kill_refuses_to_signal_itself` (`:1442`) | ok |
| refuse to signal an ancestor of this process | `platform::tests::tree_kill_refuses_an_ancestor_of_itself` (`:1510`) | ok |
| escalate only after verifying a survivor | `platform::tests::tree_kill_escalates_only_after_verifying_a_survivor` (`:1600`) | ok |
| caller rejects ANY survivor | `workspace::tests::stop_process_rejects_any_surviving_process` | ok |

Why the new guard cannot reach past any of them:

- **pid ≤ 1 / this process** — refused at `:523-525`, i.e. *before* the table is even
  read. The new check cannot be reached with such a root.
- **an ancestor of this process** — caught by `pids.contains(&std::process::id())`
  (`:540-542`), which is after the new guard. It cannot be bypassed: a live ancestor of
  this process is necessarily in `ps -ax`, so an absent `root` is by definition not our
  ancestor. `tree_process_table()` additionally errors out if our own pid is missing from
  the table (`:385-390`), which closes the "truncated table" variant of that hole.
- **identity change** — requires the pid to be present; the new guard fires only when it
  is absent. Disjoint.
- **zombies are NOT caught by the new guard.** `tree_process_table()` runs
  `ps -axo pid=,ppid=,lstart=,stat=` (`:359-364`), so a zombie root is still a row in the
  table and still takes the old path, where `tree_process_alive` returns
  `Ok(!current.state.starts_with('Z'))` (`:463`). That is the pre-existing "a zombie
  counts as gone" behaviour and the diff leaves it alone — worth stating because it means
  the new guard's blast radius is only the *fully reaped / never-existed* pid.

Two gaps I will not paper over, **both pre-existing and neither touched by this
+59/-0 diff**:

- `pid <= 1` has no dedicated test; it is only covered by reading `:523` and `:469`.
- "descendant disappears mid-discovery" has no **unix** test. Windows has two
  (`windows_capture_tree_drops_a_tool_that_exited_during_discovery` `:1198`,
  `windows_tree_kill_does_not_resurrect_a_pid_confirmed_gone_mid_pass` `:1309`). On unix
  the first-pass arm (`:548`) is in fact structurally unreachable — it looks the pid up in
  the *same* `table` snapshot `descendants_in` just walked — and the reachable arm is the
  escalation pass (`:577`), which re-reads the table. That arm is unpinned. Pre-existing,
  not this PR's to close.

### 2b. The PR's central safety claim, executed rather than read

The body asserts "Any orphans of a dead root were reparented when it exited, so they
cannot be reached from the root pid whether or not this change is applied." That is the
one claim that, if wrong, would make this a silent process leak. I built a probe
(a `/bin/sh` that backgrounds `/bin/sleep 300` then exits, so the sleep is reparented to
init) and ran it against both code paths in the same worktree:

```
WITHOUT the fix (production code == main):
  QAPROBE root=3723743 root_present_before=false
  QAPROBE orphan=3723744 row_before=Some(TreeProcess { pid: 3723744, ppid: 1, ... state: "S" ... })
  QAPROBE report=TreeKillReport { signalled: [], survivors: [3723743], forced: false }
  QAPROBE orphan_alive_after=true orphan_ppid_after=Some(1)

WITH the fix:
  QAPROBE root=3725235 root_present_before=false
  QAPROBE orphan=3725236 row_before=Some(TreeProcess { pid: 3725236, ppid: 1, ... state: "S" ... })
  QAPROBE report=TreeKillReport { signalled: [], survivors: [], forced: false }
  QAPROBE orphan_alive_after=true orphan_ppid_after=Some(1)
```

The orphan survives **identically** both ways; only the report changes. The fix does not
newly leak a process the old code would have killed. Claim verified, not assumed.
(The probe is mine and is NOT part of the PR — it lived only in my scratch worktree.)

## 3. Both new tests exist and are real — PASS

- `platform::tests::tree_kill_of_an_already_exited_root_succeeds_without_signalling`
  (`platform.rs:1462-1474`): spawns a real `/bin/true`, `child.wait()`s it — which reaps
  it, so the pid is genuinely absent from the table rather than a zombie — then asserts
  all three report fields.
- `workspace::tests::archive_succeeds_when_a_running_session_row_points_at_a_dead_pid`
  (`workspace.rs:19085-19121`): spawns and reaps a real `/bin/true`, records a real
  `running` session row for that pid via `record_process`, asserts `store.archive`
  succeeds and the row is no longer `running`.

Neither is a stub: both FAILED under my RED (§4), which is the only proof that a test
actually exercises the path. Both also pass by name in CI on this sha —
`Linux tests (core-cli-default-parallelism)` job `149387109978`, log lines 2150 and 2871.

## 4. RED proof — PASS (mine, assertion-level)

Method: a scratch worktree at `40f4e65c` with **only** the 7-line production hunk
removed, both new tests left in place. Verified in isolation —
`git diff 8bcf2280 -- crates/core/src/platform.rs` in that worktree showed the added test
and nothing else, i.e. the production code was byte-identical to `main`.

RED (`ev/qa298_red.log`):

```
thread 'platform::tests::tree_kill_of_an_already_exited_root_succeeds_without_signalling' panicked at crates/core/src/platform.rs:1465:9:
TreeKillReport { signalled: [], survivors: [3704698], forced: false }

thread 'workspace::tests::archive_succeeds_when_a_running_session_row_points_at_a_dead_pid' panicked at crates/core/src/workspace.rs:19109:48:
called `Result::unwrap()` on an `Err` value: stop session process #1 (pid 3705115) in workspace berlin

Caused by:
    process tree 3705115 has surviving or unverified processes: [3705115]

test result: FAILED. 0 passed; 2 failed; 0 ignored; 0 measured; 1514 filtered out; finished in 11.77s
```

The workspace test fails with the **exact production error string** from the card, and the
platform test shows the dead root reported as a survivor. Both are assertion-level
failures (they compiled against the unfixed source and then failed), not compile errors.

GREEN, same filter, on the untouched head worktree (`ev/qa298_green.log`):

```
test platform::tests::tree_kill_of_an_already_exited_root_succeeds_without_signalling ... ok
test workspace::tests::archive_succeeds_when_a_running_session_row_points_at_a_dead_pid ... ok

test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 1514 filtered out; finished in 6.01s
```

## 5. Lib suite green on head; both `cli_sessions` failures are pre-existing — PASS

`cargo test -p archductor-core --lib` at `40f4e65c` on perceo-control
(`ev/qa298_head_lib.log`):

```
test result: ok. 1510 passed; 0 failed; 6 ignored; 0 measured; 0 filtered out; finished in 901.77s
```

Identical to CI's count on the same sha (`1510 passed; 0 failed; 6 ignored`,
job `149387109978` line 4648). Base at `8bcf2280` was `1508 passed; 0 failed; 6 ignored`
(job `147051637022` line 4636) — the +2 is exactly the two new tests.

Arithmetic alone would also be satisfied by dropping a test and adding two, so I checked
set membership by NAME across the two CI logs (`ev/subset_check.txt`): base ⊆ head with
`base − head` **empty** (nothing renamed, deleted or silently skipped) and `head − base`
exactly:

```
platform::tests::tree_kill_of_an_already_exited_root_succeeds_without_signalling
workspace::tests::archive_succeeds_when_a_running_session_row_points_at_a_dead_pid
```

**The `cli_sessions` question — settled two independent ways, no blocking finding.**

(a) I ran both named tests on `main` at `8bcf2280` myself (`ev/qa298_main_cli.log`):

```
test cli_archcar_shell_accepts_raw_terminal_pwd_and_stops ... FAILED
test cli_session_direct_send_the_loop_cannot_take_is_queued_and_delivered_by_a_fresh_session ... FAILED
thread 'cli_archcar_shell_accepts_raw_terminal_pwd_and_stops' panicked at crates/cli/tests/cli_sessions.rs:266:10:
stderr="unknown session 1\n"
thread 'cli_session_direct_send_the_loop_cannot_take_is_queued_and_delivered_by_a_fresh_session' panicked at crates/cli/tests/cli_sessions.rs:4672:9:
test result: FAILED. 0 passed; 2 failed; 0 ignored; 0 measured; 38 filtered out; finished in 18.32s
```

Then the same two with the fix in place: byte-identical failures, same lines 266 and 4672,
same `unknown session 1`. Pre-existing on `main`, unchanged by this PR. The first one
fails at line 266 on `archcar send`, which is upstream of the `archcar kill` at line 271,
so it never reaches `kill_process_tree` at all.

(b) CI is greener than the PR body claims. `Linux tests (core-cli-archcar)`
(job `149387110222`) runs `cargo test -p archductor-core -p archductor -p archcar --locked
-- --test-threads=1` (ci.yml:400) plus an adverse-TMPDIR repeat (ci.yml:446-458), and
`cli_sessions` is `ok. 40 passed; 0 failed` in **both** (log lines 765 and 4888).
`Linux tests (core-cli-default-parallelism)` runs `cargo test --locked -p archductor-core
-p archductor` at default parallelism — the very configuration the body blames — and
`cli_sessions` is `ok. 40 passed; 0 failed` there too (job `149387109978`, line 759).

So these are host-local load flakes, green in CI on the reviewed sha. One correction to
the body, in the dev's favour on pre-existence and against it on severity: the body says
the second test "failed once under full parallel load" and passed 5/5 run on its own —
it reproduced for me on `main` on the *first* attempt with only two tests running, so it
is flakier than described. That is a `main` problem, not a #298 problem.

## 6. The `stopped` / SIGTERM-143 side effect — ACCURATE, and acceptable (note, not a finding)

Accurate. Source: `stop_workspace_processes` (`workspace.rs:2657`) unconditionally runs
`UPDATE processes SET status = ?1, ended_at = ?2, exit_code = ?3` with
`ProcessStatus::Stopped` and `SIGTERM_EXIT_CODE` (`:2679-2688`) after `stop_process`
returns `Ok`, with no branch on whether anything was actually signalled.
`SIGTERM_EXIT_CODE = 143` (`workspace.rs:96`).

The row I observed, from the live e2e (§8), after archiving a workspace whose session pid
was killed with **SIGKILL** out-of-band:

```
id | kind    | pid     | status  | exit_code | ended_at
1  | session | 3715893 | stopped | 143       | 1796927632
```

So the row claims SIGTERM (143 = 128+15) for a process that died by SIGKILL, and
`stopped` rather than `exited`. Acceptable, for three reasons:

1. **Not introduced here.** That unconditional write predates the diff and already
   produced the same row for the zombie case, which succeeded before this PR. The diff
   adds no write; it only widens which rows reach an existing one.
2. **Cosmetic.** `stopped` vs `exited` and 143 vs the true signal are observability, not
   correctness — nothing in the archive/delete/discard path branches on them.
3. **Disclosed.** The body states it and explains why it was left out (it would need
   `stop_process` to report what it did).

Two notes rather than blockers: the new workspace test asserts only
`assert_ne!(status, ProcessStatus::Running.as_str())`, so it would pass for `stopped`
*or* `exited` and does not pin this behaviour either way — fine for what it is testing,
but it means §6 is evidenced by my observed row above, not by the suite.

## 7. Windows gap declared, nothing loosened — PASS

Declared: the PR body carries a **"Windows: known gap, not fixed here"** section naming
`windows_capture_tree`, the `process {root} not found during discovery` error and the
resulting `survivors = [root]`, and states archive/delete/discard still fail on Windows
until the reaper runs.

I verified the mechanism in the source rather than trusting it. `platform.rs:855-864`:

```rust
855  fn windows_capture_tree(root: u32) -> Result<Vec<WindowsTreeProcess>, String> {
...
861      for pass in 0..4 {
862          let table = windows_process_table()?;
863          if !table.iter().any(|(pid, _)| *pid == root) {
864              return Err(format!("process {root} not found during discovery"));
```

— on every pass including the first — and windows `kill_process_tree` (`:971`) funnels any
`Err` into `if !report.survivors.contains(&root) { report.survivors.push(root) }`
(`:1011-1016`). The gap is real and described correctly.

Nothing loosened or ignored. The diff is **+59 / −0** (`pulls/298/files`: platform.rs
+21/−0, workspace.rs +38/−0) — it contains no removed line at all, so no Windows test
could have been weakened or deleted. No `#[ignore]` or `#[should_panic]` is added (the
only `ignore` substring in the patch is inside the pre-existing test *name*
`delete_escalates_to_sigkill_for_a_session_that_ignores_sigterm_within_a_bound`,
on a context line). Both added tests are `#[cfg(unix)]`, so they do not compile into a
Windows lane in the first place. `Windows core CLI build and smoke` and
`Windows release package` are both `success` on this sha.

## 8. End-to-end behavioural proof on perceo-control — PASS

Screenshot: `c8-e2e-archive-dead-pid-40f4e65c.png`. Script: `e2e298.sh`.
Raw logs: `ev/qa298_e2e_before.log`, `ev/qa298_e2e_after.log`.

Same script, same steps, XDG-isolated data/config/state, only the binary differs. Real
repo, real `archductor repo add` + `workspace create`, real
`archductor session start staleship --kind shell`. `$SHELL` pointed at a script that
`exec`s `/bin/sleep 900` so the session process outlives its own startup and the
out-of-band kill can actually land — `platform::shell_program()` honours `$SHELL`
(`platform.rs:27`), so this is a genuine archductor shell session, not a stub. Then
`kill -9` on the session pid, waited until it was fully absent from `ps -axo pid=`
(`count = 0`; it was reparented to ppid 1 and reaped, so not a zombie — the exact
precondition the fix targets), confirmed the row still read `running`.

BEFORE — binary with only the platform hunk reverted (production code == `main`):

```
### session pid = 3712126 ; live process BEFORE the kill:
3712126       1 S    /bin/sleep 900
### OUT-OF-BAND kill -9 3712126
  count = 0
### row STILL says running (the reaper has not flipped it yet):
1|session|3712126|running|
### >>> archductor workspace archive staleship
Error: stop session process #1 (pid 3712126) in workspace staleship

Caused by:
    process tree 3712126 has surviving or unverified processes: [3712126]
### EXIT CODE = 1   elapsed = 0.020s
### workspaces + processes rows AFTER archive
staleship|                      <- archived_at empty: NOT archived
1|session|3712126|running||     <- row untouched
```

AFTER — binary built from `40f4e65c`:

```
### session pid = 3715893 ; live process BEFORE the kill:
3715893       1 S    /bin/sleep 900
### OUT-OF-BAND kill -9 3715893
  count = 0
### row STILL says running (the reaper has not flipped it yet):
1|session|3715893|running|
### >>> archductor workspace archive staleship
Archived staleship (hidden; worktree kept at .../worktrees/staleship). Restore with `archductor workspace restore staleship`.
### EXIT CODE = 0   elapsed = 0.458s
### workspaces + processes rows AFTER archive
staleship|1796927632                       <- archived_at set
1|session|3715893|stopped|143|1796927632   <- the §6 row
```

Exit 1 with the production error becomes exit 0 in 0.458s — immediate, with no wait for
the reaper. That is the user-visible claim of the PR, reproduced.

---

## Verdict: APPROVED, 8/8

All eight criteria are evidenced by commands I ran. Seven are test- or CI-proven;
criterion 8 is additionally **visually verified** by the attached screenshot of the real
before/after terminal output, so the "visually unverified" bucket is empty.

Not merging — chief owns the merge, and the gate still needs `Dependency Scan`
(t_3d5c88d7) before `archductor/ci-gate` can go green.

Note for chief, outside this PR's scope and deliberately not filed as a card: `main` has
an unpinned fail-closed arm at `platform.rs:577` (a descendant vanishing during the
escalation pass has no unix test, only Windows equivalents) and the two `cli_sessions`
tests flake on a loaded host more readily than the PR body suggests — neither is this
diff's doing and neither should hold it up.
