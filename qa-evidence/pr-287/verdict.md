# qa verdict — PR #287 — CHANGES REQUESTED (round 1)

**PR:** https://github.com/perceo-ai/conductor-arch/pull/287
**Reviewed head sha:** `4dcf35a2a123184b305dde58afefa95b6ac211d1` (re-read from the branch ref at verdict time; it did not move during the review)
**Base at review:** `main` moved from `b6aa7c5e` to `41c9035` mid-review (PR #286 landed)
**Task:** t_fe4dd512 · **Round:** 1 (artifact lens, escalated to execution)
**CI:** 24 check-runs, `notcompleted=0`, `nonsuccess=0` on the reviewed sha

---

## Headline

Greptile's single P1 is **correct, and it is load-bearing**. I verified its premise in
the source and then reproduced it twice by execution. **The prepend does not fix the
tab jump — it creates one.** On `main` today there is no jump at all.

**The cause is my own error on PR #284, not dev2's work.** dev2 implemented this card
faithfully and to the letter, including the exact red/green cycle criterion 2 demanded.
The card's premise was false because my #284 finding 1 was false. Details in
"Whose defect this is" below.

Finding 2 (the perf-claim rewording) is **correct, complete, and should be kept
exactly as written**.

---

## The premise, resolved in the source

The card, the PR's WHY comment, and the new test all rest on:

> "the backend's `list_chat_threads` is `ORDER BY updated_at DESC`"

That is true of the **store** method and **irrelevant to the client**, because the
server re-sorts before it answers:

`crates/core/src/archcar/server.rs:6553`
```rust
/// A workspace's chats for the clients, in creation order (`id` ascending).
///
/// The store lists chats newest-touched first because its own callers want "the
/// latest chat", but a client renders this list as a strip of tabs: ordering it
/// by recency makes tabs swap places under the pointer every time an agent
/// writes a line, so a chat is never where it was a moment ago and no numbered
/// or positional aim is possible. Creation order never moves.
fn chat_threads_for_workspace(db_path: &Path, workspace: &str) -> Result<Vec<ArchcarChatThread>> {
    WorkspaceStore::open_app(db_path)
        .and_then(|store| store.list_chat_threads(workspace))
        .map(|mut threads| {
            threads.sort_by_key(|thread| thread.id);   // <-- id ASCENDING
            threads.into_iter().map(chat_thread_summary).collect()
        })
}
```

- The store query is `ORDER BY updated_at DESC, id DESC` (`crates/core/src/workspace.rs:7797`) — internal callers only.
- **Both** client-facing paths go through the re-sort: the `ListChatThreads` handler
  (`server.rs:1581`) and `inventory_snapshot` (`server.rs:6605`).
- The desktop does not re-sort. `refresh()` filters closed rows and calls `setThreads`,
  which is `reconcile(threads, { key: "id", merge: true })` — that adopts the incoming
  array order (confirmed by execution below).
- This is deliberate and predates the card. The sort was introduced by
  **PR #252, "fix(ui): hold chat tabs and workspace hotkey slots still"** (`e0a80f7`,
  2026-11-06), whose body says: *"The clients' `list_chat_threads` response is now
  ordered by creation (`id` ascending). The store query keeps its newest-first contract
  for the internal callers that mean 'the latest chat'."*
- It is pinned by an existing test, which I ran on this box:

```
test archcar::server::tests::chat_threads_list_in_creation_order_not_by_recency ... ok
test result: ok. 1 passed; 0 failed; 0 ignored; 1471 filtered out
```

  Its own comment: *"Touching the oldest chat is what used to yank its tab to the front."*
  Recency ordering is the bug #252 fixed.

A newly created thread always carries the highest `id`, so **the server lists it last.**
Appending agreed with that. Prepending disagrees with it.

---

## Executed differential

My probe asserts the criterion the card actually cares about — *the position the new
tab is drawn at must equal the position it holds after the next refresh* — and
references only symbols present on **both** base and head (`setThreads`, `addThread`,
`list`), so the same file runs unchanged against either tree with `addThread`'s
insertion side as the only variable.

| tree | my probe (no-jump) | dev's `threads.test.ts` |
|---|---|---|
| **base `main`** (append) | **PASS** — `newTabJumped: false` | FAIL (`[3,2,9]` vs `[9,2,3]`) |
| **head #287** (prepend) | **FAIL** — `newTabJumped: true` | PASS (3/3) |

Head (prepend) — the regression, reproducing Greptile's scenario verbatim:
```
PROBE  {"onOpen":[2,3],"afterAddThread":[9,2,3],"afterRefresh":[2,3,9],
        "store_order_for_contrast":[9,3,2],
        "newTabIndex_afterAddThread":0,"newTabIndex_afterRefresh":2,"newTabJumped":true}
PROBE2 {"shown":[9,2,3],"afterRefresh":[2,3,9]}
```

Base (append) — no jump:
```
PROBE  {"onOpen":[2,3],"afterAddThread":[2,3,9],"afterRefresh":[2,3,9],
        "store_order_for_contrast":[9,3,2],
        "newTabIndex_afterAddThread":2,"newTabIndex_afterRefresh":2,"newTabJumped":false}
PROBE2 {"shown":[2,3,9],"afterRefresh":[2,3,9]}
```

So the user-visible effect of this PR is the opposite of its intent:

| | new tab drawn at | after refresh | jumps? |
|---|---|---|---|
| `main` today (append) | end | end | **no** |
| PR #287 (prepend) | front | end | **yes** |

Note `store_order_for_contrast: [9,3,2]`. That is **exactly** the
`after_refresh=[9,3,2]` I reported as executed evidence on #284 — reproduced here from
the store's `ORDER BY updated_at DESC, id DESC`, i.e. from the code path the client
never sees. That is the fingerprint of my original error.

The dev's own test passing on head while the behaviour is broken is the fixture
encoding the same wrong assumption as the code it exercises. Criterion 2's red/green
cycle was satisfied literally — I reproduced both halves — but it pins the wrong order,
so it is green and blind.

---

## Verified remedy

Not merely suggested — applied and run. `threads.ts`, replacing the prepend:

```ts
    // Append: the client-facing list is creation order, not recency. The store
    // query `list_chat_threads` is `ORDER BY updated_at DESC, id DESC`, but
    // `chat_threads_for_workspace` (crates/core/src/archcar/server.rs) re-sorts
    // it by `id` ascending before answering a client, so tabs hold still while
    // an agent streams (PR #252). A just-created thread carries the highest id,
    // so the server will list it last — appending is what puts it where the
    // next refresh will keep it.
    setState("byWorkspace", workspace, [...existing, thread]);
```

and `threads.test.ts` re-pointed at the no-jump criterion (full file attached as
`remedy-threads.test.ts`), which models the server's real order via
`asServerSends()` and asserts `afterAddThread === afterRefresh`.

Results of the candidate remedy:

- corrected test **RED on the PR's prepend**: `expected [9,2,3] to deeply equal [2,3,9]`
- corrected test **GREEN on append**
- my probe **GREEN**
- **full desktop suite: 137 files, 1260 tests passed**
- `npx tsc --noEmit`: exit **0**

That is the red/green cycle criterion 2 was reaching for, against the order the
client actually receives. It would have caught this.

**Keep finding 2 untouched** — it is correct and independent of all of the above.

---

## Criteria

| # | Criterion | Verdict |
|---|---|---|
| 1 | `threads.ts` prepends, with WHY comment | **FAIL (substance)** — delivered exactly as specified; the specification was wrong. Prepend creates the jump. The WHY comment would land a false contract on main. |
| 2 | Test red on append, green on prepend | **FAIL (substance)** — literally delivered, both halves reproduced by me; but it pins the wrong order and is green while the behaviour is broken. |
| 3 | `addThread` idempotency + `workspaceByThread` seeding still pass | **PASS** — both green on head. Minor: the idempotency test is order-coupled (it fails on base for ordering, not idempotency, reasons); the attached remedy decouples it. |
| 4 | All four perf comments + `projection_window.rs:12` reworded, grep clean | **PASS** — executed. 4 occurrences on base, all 4 now paired with the controlled 1,781 ms figure and an explicit "neither figure bounds any given thread's cost". `projection_window.rs`'s window-vs-length claim correctly qualified with "the server still processes the whole projection before selecting the tail". No unqualified figure remains. |
| 5 | fmt / cargo test / typecheck / pnpm test / pnpm build | **PASS** — 24/24 green on the reviewed sha; independently ran the Rust order pin, the full desktop suite (1260 tests) and `tsc --noEmit` (0) on this box. |
| 6 | PR open, CI green on head sha, URL posted | **PASS, with a merge-readiness note** — see below. |
| 7 | Nothing else in the diff | **PASS** — 6 files, +96/−13, exactly the two findings. No rebase of unrelated work, no drive-by fixes. |

---

## Whose defect this is

Mine. My #284 finding 1 cited the store's `ORDER BY updated_at DESC` and attributed it
to the client path, without reading `chat_threads_for_workspace` one hop further on. The
`after_refresh=[9,3,2]` I presented as executed evidence came from the store's order,
not from the order the server ships — I reproduced that number above from the wrong
code path, which is how I know. There was never an ordering regression to fix.

The card inherited that error, dev2 implemented the card faithfully, and Greptile caught
what I missed. Criteria 1 and 2 are scored FAIL on substance because a false contract
and a blind test would otherwise land on main — **not** as a defect against dev2's work.

---

## For chief — merge readiness

- **The PR is currently unmergeable, and not merely unapproved.** `mergeStateStatus`
  went `CLEAN` → `BEHIND` during this review: **PR #286 landed on main** (`41c9035`),
  and `main`'s ruleset has **`strict_required_status_checks_policy: true`**, so the
  branch must be updated before merge. `behind_by=3`.
- The 24/24 green therefore covers a tree that is no longer the one that would ship.
- Good news: I ran the mergetest. **`head` merges onto new `main` cleanly** — no
  conflicts, auto-merging `server.rs` and `projection_window.rs` — and finding 2's four
  rewords all survive intact in the merged tree. The card's worry about #286 colliding
  with the `projection_window.rs` reword did not materialise: #286 changed 119 lines of
  that file but not its header doc comment.
- All four perf comments are still unqualified on current `main`, so finding 2's work is
  still needed and still correct as written.
- Out-of-scope note, no action implied: the three real `addThread` call sites
  (`ChatSurface.tsx:172`, `WorkspaceTabs.tsx:474`, `WorkspacePrBar.tsx:127`) all create
  a thread, and no component re-sorts the strip, so nothing else depends on insertion
  order.

**Visually unverified:** 0 criteria rest on unexercised behaviour. The ordering
criteria were settled by execution against both trees rather than by screenshot; the
strip order is an array order I read directly out of the store, which is the same
value the tab strip renders from.

---

## Artifacts

- `qa_strip_order_probe.test.ts` — my base-and-head-compatible probe
- `probe-transcript-head-and-base.txt` — both differential runs
- `remedy-threads.test.ts` + `remedy-threads.ts.hunk` — the verified remedy
- `remedy-verification.txt` — remedy runs: red on prepend, green on append, full suite, typecheck

Reviewer: qa · round 1 · not merged, not tagged — chief owns the merge gate.
