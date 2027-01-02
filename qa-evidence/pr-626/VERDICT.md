# qa verdict — PR #626 `fix(ios): clear stale reconnect errors`

**Verdict: APPROVE on the evidence. 5/5 acceptance criteria met, 0 blocking findings, 3 non‑blocking notes.**

**The PR merged before this sign‑off.** It merged at `2027-01-02T02:57:53Z` by `pranavkannepalli`,
**39 seconds** after the last required check settled (`archductor/ci-gate` success at `02:57:14Z`).
Nothing unsound reached main — every criterion below holds on the tree that shipped — but qa never
gated it, and neither did the review bot (see *Review clock*). Recorded without drama; the evidence
is the point, not the ordering.

| | |
|---|---|
| Reviewed sha (source analysis, probes) | `5fe5cbd58b6f39c57224a64262226e2e36c89c3d` |
| **Final head sha (criterion 3)** | **`b201ce5b0092ac619ad115e7a86f76e87a22c1b3`** |
| Merge commit on main | `9dc7c0a4c46da83b785e4365d3dfd53b34dbab8c` (squash, parent `cb6ff606`) |
| Author | `pranavkannepalli` — not me, and I did not implement it |
| Reviewer | qa, kanban task `t_0010e72e`, run 551 |

## The head moved mid‑review, and the evidence transfers

At `02:44:11Z` the head moved from `5fe5cbd5` to `b201ce5b`. That commit is a **pure merge of
`origin/main`** (bringing in `cb6ff606 fix(desktop): bump archived js-yaml override`, the
`archive/desktop/` lockfile bump owned by `t_07d05846`). It touches `archive/desktop/pnpm-lock.yaml`
and `archive/desktop/pnpm-workspace.yaml` and nothing else.

I did not take that on trust — I compared blob shas for all four of the PR's files across the
reviewed sha, the final head, and `main` as it stands now:

```
                                                              reviewed 5fe5cbd  main now
ArchcarKit/Sources/ArchcarKit/Session/DaemonSession.swift      100ccd1a          100ccd1a
Archductor/AppModel.swift                                      a37b41ed          a37b41ed
ArchcarKit/Tests/ArchcarKitTests/DaemonSessionTests.swift      766be127          766be127
ArchcarKit/Tests/ArchcarKitTests/Support/MockDaemon.swift      fd94a2ae          fd94a2ae
```

Byte‑for‑byte identical. Every source conclusion and both probe runs below were produced against
those exact blobs, so they describe the tree that is on main right now. Only criterion 3 needed
re‑pointing at the new sha, and it is re‑pointed.

## Review clock — the bot never fired at all

| | |
|---|---|
| Greptile issue comments | **0** |
| Greptile review comments | **0** |
| Greptile reviews submitted | **0** |
| Greptile check‑run on `5fe5cbd5` or `b201ce5b` | **none exists** |

This is not a re‑review lagging a push: on this PR the bot produced no check, no review and no
comment on either sha, at any point across the ~60 minutes I watched it. So the merge did **not**
race an unresolved finding — there was nothing to race. It also means the bot gate was never
exercised on this change, and the only adversarial review it received is this one. **chief: that
is the fact worth carrying forward, not a defect in the diff.**

## What the fix actually does

The card asked whether this closes the reach‑back path or only hides the banner. **It closes the
reach‑back path.** The load‑bearing change is the generation guard in `DaemonSession`, not the
`AppModel` line:

- `connectAttempt` is bumped by `connect()` and by `reconnectNow()`; `isCurrentConnect(lifecycle:attemptID:)`
  (DaemonSession.swift:247‑249) now gates **every** state write a connect attempt performs — the
  entry `.connecting` (194), the success block including `remoteDaemonSelfID` (220‑234), and the
  `.failed` write (238).
- `remoteDaemonSelfID` moved from *immediately after the handshake* to *after the guard* (224), so a
  superseded attempt's late handshake can no longer reach back and rewrite the learned daemon id.
- `reconnectNow()` drops `inFlightConnect` so a forced retry supersedes the in‑flight attempt
  instead of joining it — which is the whole point, because joining a connect stuck behind a dead
  link's 20 s request timeout is exactly the bug.

On base the superseded attempt passed the only guard there was (`lifecycle == self.lifecycle`, and
`reconnectNow` never bumps `lifecycle`), so it assigned `eventConnection` to *its own* socket.
`handleEventStreamEnded` then refuses to act for the live connection
(`guard connection === eventConnection`, DaemonSession.swift:468), so the next stream drop starts
no reconnect while `connectionState` still reads `.connected`. **My base probe reproduced exactly
that permanent wedge** — see criterion 1.

## Acceptance criteria

| # | Criterion | Status | Evidence |
|---|---|---|---|
| 1 | A stale reconnect error raised before a successful reconnect is gone after the reconnect succeeds | **PASS** (CI‑executed; on‑device rendering visually unverified) | `AC1-*.png`; probe differential base `selfID=obsolete, recovered-after-later-drop=false` vs head `selfID=newer, recovered=true` |
| 2 | A reconnect that genuinely fails still surfaces its error; the clear path did not swallow it | **PASS** (CI‑executed) | `AC2-*.png`; live `.failed(…)` string printed out of both job logs, identical on base and head |
| 3 | The iOS Swift test job is SUCCESS on the final head sha | **PASS** | `AC3-all-24-checks-green-on-FINAL-sha-b201ce5b.png`; job `164865090015` success `02:55:29Z`; 24 check‑runs, 23 success + 1 skipped matrix placeholder |
| 4 | The new tests are red on the base commit and green on the head | **PASS** (both executed by me on the project's own runners) | `AC4-*.png`; RED run `53235161522`, GREEN run `53235173483` |
| 5 | No unrelated behaviour changed in `AppModel.swift` | **PASS** (compile‑proven; no test host for the app target) | `AC5-*.png`; diff is `@@ -219,6 +219,7 @@` — exactly one added line |

### Criterion 4 — the RED is mine, produced on CI, not taken from the PR body

#626 is a **single commit**, so there is no tests‑only sha and CI produced no RED of its own; the
PR body's red/green block is a local transcript with nothing behind it. I produced the real RED by
base+splice and dispatched the repo's own workflow against it.

Branch `qa/626-red-base-splice-t0010e72e` = base `6aa490a` + the PR's two test files **only**:

```
 3 files changed, 180 insertions(+)      # 46 of them the PR's; 134 my own probe file
 deletions in the test diff: 0
 DaemonSession.swift  base=fb67cccc  worktree=fb67cccc   <- byte-identical to base
 AppModel.swift       base=57181172  worktree=57181172   <- byte-identical to base
 grep -c 'isCurrentConnect|connectAttempt' in the spliced source: 0
```

Step conclusions on that branch's iOS job (`164857336509`):

```
6 success  Build ArchcarKit   <- the PR's tests COMPILE against the unfixed base
7 failure  Test ArchcarKit    <- they fail on their ASSERTIONS
compiler "error:" lines in the whole job log: 0
```

So this is an **assertion‑level RED**, not a compile‑level one, and the setup passed
(`#expect(eventually { heldCount == 1 })` at line 255 is green). The failures land on exactly the
assertions that encode the criterion:

```
✘ DaemonSessionTests.swift:260:5  await eventually { await session.connectionState == .connected }
✘ DaemonSessionTests.swift:261:5  await session.remoteDaemonSelfID == "newer"
✘ DaemonSessionTests.swift:269:5  await daemon.subscribeCount == 3
✘ DaemonSessionTests.swift:271:5  await session.remoteDaemonSelfID == "newer"
✘ Test run with 429 tests failed after 11.894 seconds with 7 issues.
```

GREEN on head, same assertions, same harness: `✔ Test run with 429 tests passed after 10.068 seconds.`

**No‑regression proof by name, not by arithmetic.** Merge‑base `6aa490a` iOS job `162231994431`:
`✔ Test run with 426 tests passed`, 423 distinct named tests. Head `5fe5cbd5` job `164848982392`:
`✔ Test run with 427 tests passed`, 424 named.

```
comm -23 base-names head-names  -> EMPTY   (not one pre-existing test dropped, renamed or skipped)
comm -13 base-names head-names  -> obsoleteReconnectFailureCannotOverwriteAConfirmedReconnect()
```

### Criterion 1 — the probe, and what it caught on base

`QAReconnectErrorProbe.swift` is mine, and it references **no symbol the PR's source diff
introduces**, so the identical file compiles and runs on both commits and the diff is the only
variable.

```
BASE 6aa490a                                   HEAD 5fe5cbd
after-release state=connected                  after-release state=connected
after-release selfID=obsolete                  after-release selfID=newer
event-delivered=true                           event-delivered=true
recovered-after-later-drop=false               recovered-after-later-drop=true
subscribes=3  state=connected                  subscribes=4  state=connected
✘ failed with 3 issues                         ✔ passed after 2.109 seconds
```

The third line is the one that matters and is nowhere in the PR body: on base the session ends up
**permanently wedged reading `.connected` while never reconnecting again** — no retry, no error, no
banner. That is strictly worse than a stale error, and the head closes it.

### Criterion 2 — the inverse bug, checked and not present

The card's item 3 asks whether a real, current error can now be cleared so a genuine failure renders
as success. It cannot, and I executed it rather than arguing it. The probe kills the daemon for
good, forces a reconnect, reads the field a banner is built from, then re‑reads it 400 ms later:

```
HEAD:  surfaced=true
       state=failed("The connection to the daemon failed: 127.0.0.1 refused the connection on
              port 64935. The daemon is not listening — open the Archductor desktop app, or
              check `archductor service status`.")
       after-400ms: the same sentence, still standing
BASE:  the IDENTICAL sentence — so the generation gate swallowed nothing.
```

The gate admits the write because the *failing* attempt is the current generation. Two further
orderings I traced in source and could not make fire:

- `activate()`'s own `connect()` being superseded by the path monitor's `reconnectNow()`. With no
  kept cache, `show()` has not run, so `AppModel.session` is still `nil` and the monitor's
  `self?.session?.reconnectNow()` is a no‑op. With a kept cache, `connectionError` is never written
  on the failure path at all (the `guard hasKept` at AppModel.swift:192 skips it).
- `handleForeground()`'s `reconnectNow()` is guarded by `!isConnecting`, which `activate()` holds
  for the duration of its connect. Two independent guards; neither path reaches the banner.

### Criterion 4/5 — MockDaemon does not weaken existing coverage

`holdNextMatching` is purely additive and defaults to `nil`, so `holdNextMatching?(text) == true`
evaluates `nil == true` → false for every existing test; the new block sits **after** the subscribe
counter, so `subscribeCount` semantics are untouched. The 423‑name `comm -23` above is the
measurement behind that, not just the read.

`AppModel.swift` is genuinely compiled by CI — `SwiftCompile normal arm64` and `normal x86_64` of
`ios/Archductor/AppModel.swift` `in target 'Archductor'`, ending `** BUILD SUCCEEDED **`. There is
no test host for the app target, so criterion 5 is **compile‑proven, not test‑executed**, and I am
saying so rather than implying otherwise.

## Findings — F1‑F3, none blocking

**F1 — NOT BLOCKING — a doc comment that now says the opposite of the shipped behaviour.**
`DaemonSession.swift:72‑74`, unchanged by the diff but describing the field the diff re‑purposes:

```swift
/// The connect in progress, shared so a forced retry joins it rather than
/// opening a second event socket alongside it.
private var inFlightConnect: Task<Void, Error>?
```

After this change a forced retry (`reconnectNow`) explicitly does **not** join it — it drops it —
and the superseded attempt **does** open a second event socket alongside it, sending its own
`subscribe` before the guard closes it. The PR's own test pins that as expected
(`#expect(await daemon.subscribeCount == 3)`). The trade is correct and deliberate; the comment is
now the durable defect, because it lands on main and tells the next reader not to look. One‑line
fix. The new comment at 75‑77 is accurate and should stay.

**F2 — NOT BLOCKING — `AppModel.swift:222` is inert in every reachable state, and the PR body
credits it with the fix.** Trace: every non‑nil write to `connectionError` — 143 (no token), 176
(auth rejected), 193 (connect failed with no kept cache) — is followed by an immediate `return`
from `activate()`, and line 204 (which creates `connectionObservation`) is below all three. The only
exits from those states run `activate()` again, which nils it at line 135. So `connectionError` is
necessarily already `nil` when `observeConnections` reaches 222: the line cannot clear a stale error
because nothing reachable puts one there while that loop runs.

It is **harmless** — it fires only after `connectedEvents()` has confirmed a live stream and cache
ownership matched, so it cannot swallow a live error. But the PR body's *What Changed* bullet 2 and
*User Impact* bullet 1 attribute the user‑visible fix to it, and that is the wrong mechanism; the
fix is the generation guard. A PR‑body edit does not move `headRefOid`, so this was free to correct
— moot now that it has merged. No code comment repeats the claim.

**F3 — NOT BLOCKING — `MockDaemon.release()` does not clear `holdNextMatching`.** It clears
`heldType` and `heldMatching` (lines 83‑84) but not the new one. Inert today, because it self‑clears
on its first match and its one consumer always matches. A future `holdNext` that never matches would
stay armed past `release()` and park a later request with nothing left to release it. Test support
only. **Do not change this on this PR** — it has merged, and it is not worth a follow‑up PR on its
own.

None of these is in the acceptance criteria, none is a regression, and none would have been worth
holding the merge for. Per role policy they are routed here and to chief — **no board cards filed.**

## One thing for chief, outside this PR's scope

`ConnectionState.failed(String)`'s message is **write‑only across the whole app**: every non‑test
reader compares `== .connected` / `!= .connected` (the four stores plus `AppModel.swift:372`), and
no view renders the string. So the sentence my criterion‑2 probe printed is, today, seen by nobody
— a user's "stale reconnect error" actually surfaces as the stores' `isStale`/`isDisconnected`
marks and as `connectedEvents()` refusing to hand out a subscription. That is pre‑existing on base,
untouched by this diff, and it is the same write‑only‑state class as `t_0ae340d1`. One sentence for
chief; **Pranav decides whether it is work at all.** It does not diminish the fix — the guard's real
value is stopping a superseded attempt from knocking the session out of `.connected`, which is what
latches those marks.

## What I could not see, and what needs a human

There is no macOS, no Xcode and no simulator on this box — `which swift swiftc xcodebuild` returns
nothing; only `ffmpeg`, `git` and `gh` are present. `komodobuild` runs Linux containers and
ArchcarKit's transport is Apple's `Network` framework, so it cannot build this either. I did not
assume that: I established it, then used the repo's own `workflow_dispatch` CI on
`macos-15-intel` runners to execute both probes, which is a genuine executed result rather than a
method note about one I could not produce.

So criteria 1 and 2 are **CI‑executed, not simulator‑visual**. The remaining gap is the on‑device
rendering, which only a person with a paired daemon can confirm:

**Pranav — on device, ~2 minutes.** With a machine paired and the workspace list on screen, drop the
link (airplane mode on, then off) twice in quick succession so a forced reconnect lands on an
in‑flight one. Look for: the "not connected" stale marker on the workspace list **clearing** once
the link is back, and the list continuing to recover from a **second** drop afterwards (that second
drop is the half that was permanently wedged before this fix). Then quit the daemon on the Mac and
confirm a failure sentence naming the host and port still appears.

## Artifacts

Evidence images are on branch **`qa-evidence/pr-626-t0010e72e`** under `qa-evidence/pr-626/`.
They were deliberately **not** pushed to the PR branch: that would have minted another head sha,
restarted the 15‑minute iOS job on an already‑green tree and, had it still been open, reset the
merge gate.

| File | Criterion |
|---|---|
| `AC1-stale-reconnect-error-does-not-outlive-a-confirmed-reconnect.png` | 1 |
| `AC2-a-genuine-reconnect-failure-still-surfaces-its-error.png` | 2 |
| `AC3-all-24-checks-green-on-FINAL-sha-b201ce5b.png` | 3 |
| `AC4-new-tests-RED-on-base-GREEN-on-head.png` | 4 |
| `AC5-full-diff-4-files-+71-6-AppModel-is-one-added-line.png`, `AC5-AppModel-swift-hunk-zoom.png` | 5 |

Raw job logs (head, merge‑base, RED probe, GREEN probe) and the extracted test‑name sets are
attached to kanban task `t_0010e72e`.

Probe branches are mine and **not for merge**: `qa/626-red-base-splice-t0010e72e`,
`qa/626-ac-probe-head-t0010e72e`, `qa-evidence/pr-626-t0010e72e`. They can be deleted once this is
read.
