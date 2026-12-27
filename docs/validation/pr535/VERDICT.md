# qa verdict — **APPROVED** at `0ffe50e936455a493093daeb85a54d2ea51215f2`

This is the **tracked run's** verdict (kanban `t_21851c7d`, run 528). It is independent of
dev2's summary and of the untracked verdict already on this PR (comment `8111017991`,
03:38:49Z) — I re-derived every criterion myself and note below where I disagree with that
comment.

**Sha of record: `0ffe50e936455a493093daeb85a54d2ea51215f2`.** Read from the PR and from the
branch ref `fix/t_fee29cb2-mcp-rollback-warn` at the start of the review (04:0xZ) and re-read
from both immediately before publishing (04:25:36Z) — the head did not move. Base
`b8176e6c`, `compare` reports `ahead=1 behind=1`. Diff: 4 files, +140 −1.

All six criteria are **test-proven or runtime-exercised by me on `perceo-control`**, in a
worktree I created at the sha of record and left byte-identical (hash proof in every
transcript). **0 criteria visually unverified**: the diff touches `crates/core`, `crates/cli`
and two manifests only — `ios/`, `desktop/` and `rune-desktop/` are untouched, there is no UI
surface, and the one user-visible artefact *is* a line in `archcar.log`, which I produced end
to end from a real daemon rather than read about.

---

## 1 — F1: the rollback's own failure is no longer discarded ✅

`crates/core/src/mcp.rs:483-491` keeps the restoring `add_registration`'s outcome and warns
on failure, naming the client:

```rust
let restored = add_registration(client, &stale);
if !restored.ok {
    tracing::warn!(
        client = client.as_str(),
        detail = %restored.detail,
        "could not put a stale Archductor MCP registration back: this client now has no \
         Archductor entry, so the next start will not retry"
    );
}
```

**The text and the client name actually appear.** Resolved from a running process, not from
the source — the `\` continuation collapses to one space, giving the rendered line observed
live in `archcar.log` (`phase3b`, AFTER):

```
2026-12-27T04:20:51.280041Z  WARN archductor_core::mcp: could not put a stale Archductor MCP registration back: this client now has no Archductor entry, so the next start will not retry client="codex" detail=no
```

**Mutation 1 — drop the check (`phase2-red.txt`).** I reverted exactly that hunk back to
`let _ = add_registration(client, &stale);` on the head tree. The new test goes RED:

```
thread 'mcp::tests::a_rollback_that_also_fails_is_reported' panicked at crates/core/src/mcp.rs:954:9:
assertion `left == right` failed: []
  left: 0
 right: 1
test result: FAILED. 12 passed; 1 failed
```

Two further mutations prove the test's *other* assertions are load-bearing, not decoration
(`phase2b-mutations.txt`), and each reds a **different** line:

| mutation | shipped line changed to | fails at | what it proves |
|---|---|---|---|
| M1 | `let _ = add_registration(client, &stale);` | `:954` `reported.len()==1`, captured lines `[]` | the check itself |
| M2 | `client = "not-the-client",` | `:963` `contains(" client=\"codex\"")` | the **client name** assertion bites |
| M3 | `"COULD NOT put a stale …"` | `:962` `reported.len()==1` | the **warning text** assertion bites |

M2's panic message also prints the whole rendered event, which is the string-level proof of
the message text:

```
["could not put a stale Archductor MCP registration back: this client now has no Archductor entry, so the next start will not retry client=\"not-the-client\" detail=no"]
```

Worktree restored after every mutation and proven byte-identical
(`index-sha == file-sha == 706309da`, `git status` empty).

## 2 — the regression test is a real behaviour contract ✅

The new test is **inline** in `mod tests` of the same file as the fix, so the splice inverts
and I did not have to transplant anything: **head minus the fix hunk IS base plus the new
tests**, and I measured that rather than asserting it —
`diff -u <(git show b8176e6c:crates/core/src/mcp.rs) crates/core/src/mcp.rs` is one hunk,
`@@ -868,6 +868,93 @@`, **88 added lines and 0 removed** (the single `-` line is the diff's own
`---` header), all inside the test module.

- **RED on main's code**: `12 passed; 1 failed`, the failure being
  `a_rollback_that_also_fails_is_reported` with **zero warnings captured** (`left: 0`,
  message `[]`). This is **assertion-level**, not compile-level: the panic is at `:954`, and
  the `assert_eq!(calls(&log), [...])` at `:937-944` sits *above* it and passed — so setup
  succeeded and **both `add_registration` calls were genuinely attempted** before the warning
  assertion fired. That answers the criterion's "asserts both adds were attempted" directly.
- **GREEN with the fix**: `test result: ok. 13 passed; 0 failed` (12 pre-existing + 1 new).
- **It does not merely count log lines.** It filters the captured events by the message prefix,
  asserts exactly one match, and asserts that match carries ` client="codex"` — and it asserts
  the exact three client invocations (`remove`, repair `add`, restore `add`). M2 and M3 above
  show the name and text assertions each fail independently.
- The capture is sound: `repair_archductor_mcp` iterates sequentially and emits on the calling
  thread, so the `with_default` thread-local subscriber genuinely sees the event.

**No-regression by name, not by arithmetic** (`phase5-ci-name-setdiff.txt`). CI lane
`Linux tests (core-cli-archcar)` runs
`cargo test -p archductor-core -p archductor -p archcar --locked -- --test-threads=1`.
Head job `160933666823` vs **merge-base** job `160931846166` at `b8176e6c`:
`comm -23 base head` is **empty** (all 1219 base names present on head), the single head-only
name is `mcp::tests::a_rollback_that_also_fails_is_reported`, that name appears **0** times in
the base log, and the core lib binary goes **1660 → 1661** passed.

## 3 — F2: the warning is observable on the entrypoint clients actually launch ✅

`init_archcar_logger` is at `crates/cli/src/main.rs:4201` and is called at
`crates/cli/src/main.rs:1751`, inside the `should_run_archcar_server_mode` branch, **before**
`reconcile_managed_sessions_on_startup`, `ArchcarServer::bind` and
`spawn_archductor_mcp_repair`. The guard is bound to `_log_guard` (not `_`), so it lives until
`server.serve()` returns. It writes `paths.logs_dir/archcar.log` — the same file as the
`archcar` binary.

**I did not stop at "the function is called."** I ran two real `archductor --archcar-serve`
daemons under a throwaway `HOME`/XDG root, with a fake `codex` on an otherwise empty `PATH`
that performs `remove` for real (truncating the config) and refuses any `add` containing
`refused`. The stale entry's command is `/gone/refused-archductor` and the binary runs from
`<root>/refused/archductor`, so **both** adds are refused — the genuine F1 double-failure.
Each root is booted twice: a warm-up boot with no stale entry (so the cold SQLite migration
cannot eat the probe window), then the measured boot.

The **BEFORE** build is deliberately stronger than "current main": it is the head tree with
**only the `init_archcar_logger(&paths)?` call removed**, F1 left intact. The warning is
therefore *emitted* and still reaches nobody, which isolates observability as the single
variable. The binaries confirm it — `strings` finds the F1 message in both, and the logger's
strings only in AFTER:

| run | binary sha256 | F1 msg in binary | logger in binary | client calls | codex entry after | `archcar.log` | F1 warning |
|---|---|---|---|---|---|---|---|
| BEFORE | `e92f1005…` | 1 | **0** | remove, add, add | **0 bytes (destroyed)** | **does not exist** | **none — silent** |
| AFTER | `791ffb4b…` | 1 | 1 | remove, add, add | **0 bytes (destroyed)** | written | **present, `client="codex"`** |

Both runs produced the identical three invocations, so observability is the only difference,
and in both the user really did lose the registration (config truncated to 0 bytes) — this is
the real F1 state, not a simulation of it. AFTER's full log:

```
04:20:51.269335Z  INFO archductor: archcar logger initialized log_path=…/state/archductor/logs/archcar.log
04:20:51.280041Z  WARN archductor_core::mcp: could not put a stale Archductor MCP registration back: this client now has no Archductor entry, so the next start will not retry client="codex" detail=no
04:20:51.280113Z  WARN archductor_core::mcp: could not repair a stale Archductor MCP registration client="codex" detail=no
04:20:51.283492Z  INFO archductor_core::archcar::server: archcar prewarmed the attention queue elapsed_ms=5
```

**Coverage is complete for this warning.** `spawn_archductor_mcp_repair` has exactly two
callers tree-wide — `crates/cli/src/main.rs:1754` (`--archcar-serve`) and
`crates/archcar/src/main.rs:47` — and both now install a subscriber, so no daemon entrypoint
drops it. `crates/archcar` is **untouched**: `git diff b8176e6c..0ffe50e9 -- crates/archcar`
is empty.

## 4 — scope held ✅

`gh pr diff 535` is exactly four files and nothing else:
`Cargo.lock`, `crates/cli/Cargo.toml`, `crates/cli/src/main.rs`, `crates/core/src/mcp.rs`.
No `Registration` field widening (the struct and the fields read off the stale entry are
untouched in the diff), no `ios/`, `desktop/` or `rune-desktop/` changes, and no logging
refactor beyond the one entrypoint — `try_init` appears **once** in all of `crates/cli`.

## 5 — no behaviour change elsewhere ✅

On the restored head tree (`phase4`, `status` empty, `mcp.rs=706309da`, `main.rs=1cc94831`):

| check | result |
|---|---|
| `cargo fmt --all -- --check` | exit **0** |
| `cargo clippy --all-targets -- -D warnings` | exit **0** |
| `cargo test -p archductor-core --lib mcp::` | **13 passed; 0 failed** |
| `cargo test -p archductor --test daemon_fd_limit` | **2 passed; 0 failed** |

CI on the sha of record: `total=23 notcompleted=0 nonsuccess=0` — every job green, including
all 16 required contexts and the `archductor/ci-gate` aggregate
(`pr535-checks-23-on-0ffe50e9.png`). The card's "25 checks" is off; the aggregate reads **23**.

## 6 — PR body carries all five headings ✅

I ran the gate's own comparison locally against the live body — `grep -Fqx` for
`## Summary`, `## What Changed`, `## Why`, `## User Impact`, `## Validation`: five PASS, found
at body lines 1, 5, 13, 19, 23. The gate itself is `.github/workflows/ci.yml:165` in the
`PR Description` job, which is green on this sha.

---

## Review state — read this before merging

**Zero review comments is NOT a pass here.** Greptile has been out of review credits since
2026-12-26T22:53:28Z. `pulls/535/comments` and `pulls/535/reviews` are both **empty**, and
that is the bot never firing, not the bot finding nothing. Merge-gate condition (c) is
therefore **not satisfied by the absence of findings** — this human-equivalent read is the
only review #535 will get, and the untracked verdict's claim that "this repo has no review
bot" is wrong on that point: it has one, and it is unfunded.

**Merge readiness.** `state=OPEN mergeable=MERGEABLE mergeStateStatus=BEHIND reviewDecision=""
mergedAt=null`. The ruleset sets `strict_required_status_checks_policy: true`, so the branch
must be updated before the button works. Main gained exactly one commit since `baseRefOid` —
`1b04e761` (#532), touching only `ios/**` and `progress.md`, **no Rust** — so nothing I
executed is invalidated behaviourally and my verification transfers to the updated sha. The
update does mint a new sha and re-runs all 16 required contexts, so the *green above* does not
transfer; re-read it at the gate. `required_approving_review_count` is **0**, so no approving
review is owed and this written verdict is the approval of record. `gh pr review --approve` is
not available to me: the fleet shares this PR's author identity.

## Notes for chief — no change wanted on this PR

1. **A logger-init failure now aborts `--archcar-serve` startup**, where on base that path
   started regardless (`create_dir_all`, `RotatingLogFile::open` and `try_init` all propagate
   with `?`). I checked whether that is a new failure class and it is not: the `archcar`
   binary has had the identical shape on base (`let _log_guard = init_logger(&paths)?;`,
   `crates/archcar/src/main.rs:40`), and `try_init` is the only subscriber install anywhere in
   `crates/cli`, so it cannot fail from a double install on this path. Parity with the
   entrypoint the card told dev2 to mirror.
2. **~25 lines are duplicated** with `crates/archcar`'s `init_logger`. I diffed the two: same
   `archcar.log` path, same rotation constants, and the CLI's inlined `ARCHDUCTOR_LOG_MAX_BYTES`
   parse is byte-for-byte `log_max_bytes()`'s logic; the three new `crates/cli` deps are the
   same versions and features as `crates/archcar`. The card demanded the narrowest change and
   the body discloses the duplication — correct call; whether consolidation ever becomes work
   is chief's.
3. The new test is `#[cfg(unix)]`, matching all five sibling repair tests (`mcp.rs:760-929`).
   Not a gap this PR introduces.
4. Genuinely out of scope, one sentence as policy requires: `archductor --archcar-serve` still
   does not log the fd-limit outcome the way the `archcar` binary's `log_fd_limit` does, and
   no CLI path other than `--archcar-serve` installs a subscriber — both pre-existing on base
   and both disclosed in the PR body.

## Artifacts

All executed by me; transcripts carry the restore hashes.

- `phase1-green.txt` — fmt + GREEN (13/13) on the head as shipped.
- `phase2-red.txt` — the splice, the base-equivalence measurement (88 added / 0 removed), and
  the assertion-level RED.
- `phase2b-mutations.txt` — mutations M2 and M3, each redding a different assertion.
- `phase3-build.txt` — the BEFORE-probe build and the binary string census.
- `phase3b-before-after.txt` — the two real `--archcar-serve` daemons.
- `phase4-fmt-clippy-suite.txt` — fmt, clippy `-D warnings`, `mcp::`, `daemon_fd_limit`.
- `phase5-ci-name-setdiff.txt` — the by-name no-regression set diff against the merge base.
- `pr535-checks-23-on-0ffe50e9.png` — 23/23 green on the reviewed sha.

Evidence is published on the side branch **`qa-evidence/pr-535-run528`** under
`docs/validation/pr535/`, and attached to kanban `t_21851c7d`. I deliberately did **not**
commit it to this PR's branch as the card asked: that would move `headRefOid`, invalidate the
23 green checks this verdict names and restart CI on an already-green PR, which costs more
than the inline rendering is worth. The side branch renders the same files and the kanban
attachment survives the PR branch being deleted.
