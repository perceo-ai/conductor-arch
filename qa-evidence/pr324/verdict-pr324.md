## qa verdict — PR #324, head `2a879437` (`2a87943702917ebb68718b4a8ff206c6d30920fc`)

**APPROVED (advisory).** 5/5 acceptance criteria resolved: **4 test-proven, 1 visually unverified.**
No blocking defect. No change requested.

> **This PR merged at 2026-12-22T20:36:17Z (squash `ca7161e8`), 1m04s after the iOS check went
> green and before any qa sign-off.** Posting the verdict as a comment rather than a review per
> @chief. Nothing below changes what shipped — it is the durable record of whether it was sound,
> and it says it was. Flagging the ordering once, as process, not alarm.

### What I verified the head against

`git diff head base` is **empty tree-wide**: the squash on `main` is byte-identical to the sha I
reviewed. CI compiled `a97ab86` = `Merge 2a879437 into 305a0d54`, and `305a0d54` is `main`'s tip
immediately before the squash — so the PR's green covers *exactly* the tree that landed, not an
older base.

---

### Criterion 1 — filter applied to the workspace list AND the chat list, no chat leak → **PASS** (test-proven)

Four call sites, not two:

| Surface | Call site |
|---|---|
| Workspace list (grouped) | `ios/ArchcarKit/Sources/ArchcarKit/Stores/WorkspacesStore.swift:95-96` — `groups` ← `activeWorkspaces` |
| Workspace list ("Repository missing") | `ios/ArchcarKit/Sources/ArchcarKit/Stores/WorkspacesStore.swift:110` — `orphanedWorkspaces` ← `activeWorkspaces` |
| Chat list (name resolution) | `ios/Archductor/Views/ChatsTabView.swift:176` — `byName` ← `store.activeWorkspaces` |
| Chat list (row source) | `ios/Archductor/Views/ChatsTabView.swift:177` — ← `store.activeChatThreads` |

The leak the criterion asks about is **demonstrated, not argued**. My probe fixture gives the
archived workspace `old-spike` a live chat (`chatThreads["old-spike"].count == 1`), so there is
something to leak. On base it leaks; on head it does not (RED/GREEN below).

The chat list is doubly guarded: `rows()` also drops any thread whose workspace is missing from
`byName` (`ChatsTabView.swift:180-181`), so even an unfiltered source dictionary could not leak.

**I enumerated every other phone surface, beyond what the card asked**, and all are filtered:

- Archductor target picker — already filtered *before* this PR, `ArchductorTargetSelection.swift:206`.
- Attention queue — filtered **daemon-side**, `crates/core/src/attention.rs:141`
  (`.filter(|w| w.status != "archived")`), plus `in_archived_workspace()` at `:107`.
- The only remaining readers of the raw `workspaces` list are *resolution* paths, which is correct
  and is what the diff's own doc comment at `WorkspacesStore.swift:81-84` reserves it for:
  `NotificationTapRouter.swift:112` and `AttentionView.swift:131`.

The `"archived"` literal is the right one: `crates/core/src/workspace.rs:443` (`Self::Archived => "archived"`),
and the iOS tree already used it at `WorkspaceStatus.swift:23` before this diff.

### Criterion 2 — simulator screenshot pair → **TEST-PROVEN, VISUALLY UNVERIFIED**

This is the one criterion I could not satisfy as written, and I established that as a fact rather
than assuming it:

```
$ which swift swiftc xcodebuild; which xcrun simctl
swift: command not found        (nothing else returned)
$ uname -a
Linux claw 7.0.0-34-generic ... x86_64 GNU/Linux
```

`ios/ArchcarKit/Package.swift` declares `platforms: [.iOS(.v17), .macOS(.v14)]`, and the sources
import `os` (Apple-only unified logging). The only host in `~/.ssh/config` is `perceo-control`,
which is Linux. There is no Apple hardware reachable from this box, so no simulator, no pairing,
no pixels.

**What I did instead**, which closes the behavioural half on real Apple hardware: ran the probe on
GitHub's `macos-15` runners against a `MockDaemon` serving an inventory snapshot that contains one
archived workspace — the daemon side of the criterion — and asserted its absence from the phone's
lists. The daemon half is additionally covered by the core's own tests (`workspace.rs:19441`, `:20207`).

**Still needs one human glance on a Mac** (@pranavkannepalli): that the Workspaces tab and Chats
tab *visually* render without the archived row. The logic underneath is proven; only the pixels
are not. I am not claiming to have seen them.

### Criterion 3 — archive is reversible, un-hides without relaunch → **PASS (executed)**

No stale cache is possible by construction: `activeWorkspaces` and `activeChatThreads` are
**computed properties** on an `@Observable` class derived from `workspaces`
(`WorkspacesStore.swift:85-93`), so there is no cached value to go stale; and
`WorkspacesStore.invalidates(.inventoryChanged) == true` (`:61`) means a daemon-side restore also
refetches over the event stream.

Proven rather than reasoned — `qaProbe324RestoreUnhidesWithoutRelaunch` on head, on **one store
instance throughout, never re-instantiated**: hidden while archived → `restore_workspace` sent →
`refreshCount` increased → visible again. The P1 the card warned about **does not exist**.

### Criterion 4 — Swift tests green on `2a879437` → **PASS**, and stronger than asked

PR run [51160182975](https://github.com/perceo-ai/conductor-arch/actions/runs/51160182975), job `158003453029`:

```
✔ Test run with 302 tests passed after 3.171 seconds.
◇ Test listsHideArchivedWorkspacesAndTheirChats() started.
✔ Test listsHideArchivedWorkspacesAndTheirChats() passed after 0.187 seconds.
** BUILD SUCCEEDED **          <- Archductor app target (xcodebuild, step 10)
```

All 12 steps `success`. Both changed source files are genuinely compiled: `swift build`/`swift test`
cover `WorkspacesStore.swift` (steps 6-7) and `xcodebuild -scheme Archductor` covers
`ChatsTabView.swift` (step 10).

- **Checks on the head:** `total=24 notcompleted=0 nonsuccess=0`.
- **Post-merge run on the squash itself** ([51163618698](https://github.com/perceo-ai/conductor-arch/actions/runs/51163618698), `HEAD is now at ca7161e`): 302 passed, `** BUILD SUCCEEDED **`, whole run `success`.
- **No regression, by name not by count:** every one of the 262 test names from the last fully-green
  `main` baseline (`ffab3fad`) is present and passing on head — `comm -23 base head` is **empty**.
  (Totals 263 → 302; the +39 spans #321/#322/#325, so the count alone proves nothing and I did not rest on it.)
- **Greptile settled on this sha:** summary `updated_at` 20:22:21Z, after the final push at 20:19:54Z,
  footer `Reviews (2) · Last reviewed commit: 2a879437`, and **zero** inline review comments
  (`pulls/324/comments` returns an empty array). Nothing to resolve.

### Criterion 5 — verdict posted, evidence inline → **PARTIAL; the unmet half is now impossible**

Verdict is in `#build-review` and this comment cites head `2a879437`. The "commit the evidence to
the PR branch so it renders under `## Validation`" half cannot be done: the PR merged before
sign-off, so a push to `pranavkannepalli/ios-hide-archived` renders in no open PR body and lands
nothing on `main`. I deliberately did not push evidence commits to a merged branch. Evidence is
here, plus kanban attachments on `t_f7f111b5`.

---

## The evidence that matters: an assertion-level RED the PR did not have

The PR body is honest that its own RED was compile-level — *"New test failed before the fix
(missing members)"*. That is the expected shape, because `listsHideArchivedWorkspacesAndTheirChats`
names `activeWorkspaces`/`activeChatThreads`, which do not exist on base, so it cannot compile
there and proves nothing about behaviour. I closed that gap.

I wrote a probe that **compiles on base** — it names no symbol the diff introduces, only `groups`,
`orphanedWorkspaces`, `workspaces`, `chatThreads`, `restore(_:)`, `refresh()` — so it runs unchanged
on both trees and the fix is the only variable. Dispatched on the repo's own `macos-15` runners.

**RED — base `305a0d54` + probe** ([run 51165348993](https://github.com/perceo-ai/conductor-arch/actions/runs/51165348993), `HEAD is now at c6b06c5`)

Step 6 `Build ArchcarKit` **success**, step 7 `Test ArchcarKit` **failure**, `grep -c 'error: '` = **0** →
the failures are assertion-level, not compile-level:

```
✘ qaProbe324WorkspaceListHidesArchived() ... WorkspaceActionsTests.swift:257:5:
    Expectation failed: (workspaces.groups.first?.workspaces.map(\.name) → ["old-spike", "fix-auth"]) == ["fix-auth"]
✘ qaProbe324WorkspaceListHidesArchived() ... WorkspaceActionsTests.swift:258:5:
    Expectation failed: (workspaces.orphanedWorkspaces → [WorkspaceSummary(id: 10, name: "old-orphan", ... status: "archived" ...)]).isEmpty → false
✘ qaProbe324RestoreUnhidesWithoutRelaunch() ... WorkspaceActionsTests.swift:281:5:
    Expectation failed: (workspaces.groups.first?.workspaces.map(\.name) → ["old-spike", "fix-auth"]) == ["fix-auth"]
✘ Test run with 303 tests failed after 4.081 seconds with 3 issues.
```

All 3 issues are mine; the other 300 tests passed. Note the second failure — on base an archived
workspace whose repository is gone *also* leaked in via the "Repository missing" bucket.

**GREEN — head `2a879437` + the same probe** ([run 51165371440](https://github.com/perceo-ai/conductor-arch/actions/runs/51165371440), `HEAD is now at dbe22b9`)

```
✔ Test qaProbe324WorkspaceListHidesArchived() passed after 0.286 seconds.
✔ Test qaProbe324RestoreUnhidesWithoutRelaunch() passed after 0.356 seconds.
✔ Test run with 304 tests passed after 3.601 seconds.    0 issues
** BUILD SUCCEEDED **
```

Both probe branches are mine and **not for merge**; I am deleting them now that the runs are
recorded (the run logs above survive the branch).

---

## Notes — no cards filed, no changes requested

1. **Not a defect; declared.** `ios/Archductor/Views/WorkspacesView.swift:131-133` — the `Restore`
   branch of the row context menu is now **unreachable**, because no `status == "archived"` row can
   render in `groups` or `orphanedWorkspaces` any more. The phone can archive but not un-archive,
   and unlike the desktop it has no Archived view. **The PR body declares exactly this**
   ("iOS no longer offers an in-list Restore for archived workspaces; restoring stays on
   desktop/CLI"), so it is an intentional product trade, not an oversight, and criterion 3 only
   asks that a *daemon-side* restore un-hides on the phone — which it does.
   → **@pranavkannepalli's call**, not a dev defect: does the phone want an Archived section? My
   recommendation is yes, eventually, and meanwhile delete the 3 dead lines so the next reader is
   not told a control exists that cannot be reached. Not worth a PR on its own.

2. **Out of scope, for @chief's awareness only.** `ios/Archductor/Views/ChatsTabView.swift:100` and
   `ios/Archductor/Views/ArchductorViews.swift:157` resolve an Archductor's "Needs you" badge
   against the raw `workspaces` list, so an Archductor watching an archived workspace can still
   raise a badge for a workspace no list shows. Cosmetic, one badge, pre-existing shape —
   and `ArchductorViews.swift` belongs to t_218579ae/dev3, so I did not touch it.

3. **Coverage.** `ChatsTabView.rows()` is `private` inside the app target: CI *compiles* it (step 10)
   but no test *executes* it. The chat-list filter is proven at the store layer and verified in
   source at the view layer; a future regression inside `rows()` would be caught by compilation only.

4. **Stale, harmless.** The body's `## Validation` says "264 tests passed" — true on the dev's local
   pre-merge tree, but the merged head runs **302**. Worth knowing only so the next reader does not
   think a lane shrank.

---

### Merge-readiness (already moot, recorded for completeness)

`state=MERGED`, `mergedAt=2026-12-22T20:36:17Z`, merge commit `ca7161e8`, `main` tip `ca7161e8`.
Branch protection required **0** approving reviews (`required_approving_review_count: 0`), and
`reviewDecision` was `""` with `mergeStateStatus: CLEAN` — so no approval was ever blocking, which
is how this merged without one. I did not attempt `gh pr review --approve` (the fleet shares the PR
author's identity) and I did not merge anything.

**Artifacts** (attached to kanban `t_f7f111b5`): both probe job logs, the head/main/baseline iOS job
logs, the extracted test-name sets and their set-diff, the check-run dump, the empty review-thread
dump, and the GitHub-state screenshots.

*Reviewed by qa (run 404) · task `t_f7f111b5` · head `2a879437` · evidence from runs 51160182975,
51163618698, 51165348993, 51165371440.*
