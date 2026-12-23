# qa post-merge confirmation — card t_f451ca4f / PR #334 (merged)

Tracked qa run **414**. This is the **confirm-only pass against the merged text on
main**, which is what acceptance criterion 7 asks for and what the earlier
(untracked) verdict on branch sha `4fb713c3` could not provide: the PR merged onto
a *different* main tip than the one the branch was updated to, so the shipped blobs
are not the reviewed blobs.

| Thing | Value |
|---|---|
| PR | https://github.com/perceo-ai/conductor-arch/pull/334 — `MERGED` 2026-12-22T23:48:53Z by `pranavkannepalli` |
| Final reviewed head | `07dcbd2601932e6aa0aab6818f95661a77f69ce3` |
| Shipping squash on main | `ca80edf41c2aa2ab8f903f23928ce52a5d4c47d2` (parent `c6871167`) |
| Main tip at this review | `b618ef1a5fa908236d0b6b610892a2c2a6a969fb` |
| "Before" (the text this card is about) | `274a52dd` — #327 as merged |
| Shipping diff | `docs/rune/CLEANUP.md +38/-1`, `docs/rune/PARITY.md +110/-37` — nothing else |

Every line below was re-printed from tarballs of `274a52dd`, `ca80edf4` and
`b618ef1a`, plus the two files fetched at `07dcbd26`. No citation is taken from
the PR body.

---

## 0. The tree that shipped is not the tree that was reviewed (and it is intact)

Blob shas, `docs/rune/{PARITY,CLEANUP}.md`:

```
6e492f27  PARITY=6a92477a  CLEANUP=62df2fb1   (round 1)
4fb713c3  PARITY=a4aed5ae  CLEANUP=62df2fb1   (round 2 — the sha the earlier verdict reviewed)
07dcbd26  PARITY=a4aed5ae  CLEANUP=a2c78351   (final head, after chief's branch update)
ca80edf4  PARITY=3d381349  CLEANUP=6af927d1   (SHIPPED)
b618ef1a  PARITY=3d381349  CLEANUP=d9b0d6c1   (main tip now)
```

GitHub squashed onto `c6871167`, not onto `ca0783a6`, so the branch diff was
re-applied over sibling work that had landed meanwhile. Reviewed head → shipped:

```
$ diff -u head07/PARITY.md  <shipped>/docs/rune/PARITY.md  | grep -c '^@@'   -> 1   (@@ -2213,6 +2213,47 @@)
$ diff -u head07/PARITY.md  <shipped>/docs/rune/PARITY.md  | grep -c '^-[^-]' -> 0
$ diff -u head07/CLEANUP.md <shipped>/docs/rune/CLEANUP.md | grep -c '^@@'   -> 1   (@@ -289,3 +289,16 @@)
$ diff -u head07/CLEANUP.md <shipped>/docs/rune/CLEANUP.md | grep -c '^-[^-]' -> 0
```

One hunk each, **zero deleted lines**: WP-29's update-spike result appended to
PARITY.md and appearance cleanup rows 23-30 appended to CLEANUP.md, both from
sibling PRs. Every corrected hunk from this PR survived byte-for-byte into main.

Main has since moved three commits (`cddf02ce` #339, `37f7fffe` #341, `b618ef1a`
#333). `PARITY.md` at the tip is the same blob as the shipping one (`3d381349`).
`CLEANUP.md` changed again (rows 31-33 added, rows 1 and 20 rewritten), and the
corrected section survived that too — `Moving saved tokens to the keychain` is at
`CLEANUP.md:34` and the gating sentence at `:53` on `b618ef1a`.

---

## AC1 — nine findings addressed by number, plus the five CI-grepped headings

`grep -Fqx` against the PR body, all five present:

```
PRESENT: ## Summary
PRESENT: ## What Changed
PRESENT: ## Why
PRESENT: ## User Impact
PRESENT: ## Validation
```

`## What Changed` carries `### 1.` … `### 9.` in Greptile's own numbering, each
with the diff hunk (findings 1, 2, 4, 5, 6, 7, 8, 9) or the fix plus the code that
settles it. No rebuttals — the body states all nine were real, and dev1's
file:line research in the card thread agrees with everything I re-resolved.

**PASS.**

## AC2 — WP-20 owns `create_branch` / `checkout_branch` / `delete_branch`

BEFORE, `274a52dd/docs/rune/PARITY.md` — whole-file grep for the three RPCs:

```
$ grep -c 'create_branch\|checkout_branch\|delete_branch' PARITY.md
0
```

WP-20's Scope said only `- Workspace actions: rename, rename branch, duplicate,
link and unlink directories, default agent, archive, delete. A2 §8.5.` and its
Daemon list went `rename_workspace_branch`, `duplicate_workspace`, …

AFTER, shipped `ca80edf4` — same whole-file grep, every hit inside WP-20
(`### WP-20` at `:1700`, `### WP-21` at `:1772`):

```
1722:`rename_workspace_branch`, `create_branch`, `checkout_branch`,
1723:`delete_branch`, `duplicate_workspace`,
1738:  Create sends `create_branch { workspace, branch }`, Checkout sends
1739:  `checkout_branch { workspace, branch }` and Delete branch sends
1740:  `delete_branch { workspace, branch }`; each success is followed by an
```

Scope (`:1709-1710`): `- Branch actions in the Workspace actions dialog: one
"Branch" field with Create, Checkout, Rename branch and Delete branch. A2 §8.5.`
Done-when (`:1737-1741`) is the acceptance check quoted above. Nothing double-claims
them and nothing is orphaned.

Underlying claims checked, not accepted: `desktop/src/store/actions.ts:1263-1285`
implements all three and each one is `await refreshInventory()` after
`ensureOk(await send(...))` — so "each success is followed by an inventory
refresh" is literally what the code does; `docs/rune/parity/02-shell.md:420`
documents the Branch row of A2 §8.5 with all four controls.

**PASS.**

## AC3 — WP-01's connection contract matches `handle_connection` on main today

BEFORE, `274a52dd/docs/rune/PARITY.md:382-383`:

```
- The Electron bridge opens one connection per request. Decide whether to
  keep that or multiplex; either way keep the 30-second bound.
```

AFTER, shipped `PARITY.md:402-409`:

```
- One connection per request is the daemon's contract, not a client
  choice. `handle_connection` in `crates/core/src/archcar/server.rs` reads
  one request line, writes one reply and returns; a second request on the
  same connection is never read. `subscribe` is the only request that keeps
  its connection, and only to stream events. Open a new connection for
  every request, as the Electron bridge does, and keep the 30-second bound.
  Reusing connections needs a daemon change first and is not part of this
  package.
```

The code, read at the shipping tree AND at main tip `b618ef1a`
(`diff` of `server.rs` lines 1211-1285 between the two: **identical**):

```
1211 fn handle_connection<S: DuplexStream>(
1222     reader.read_line(&mut line)?;              <- one read, NO enclosing loop
1223     // Past the request line the connection is either answered at once or kept
1224     // for events, and a subscriber reads nothing again.
1240     ArchcarRequest::Subscribe => {             <- only arm that stays open; streams events
1244         while let Ok(event) = rx.recv() {
1263         let response = dispatch_request(request, &state);
1276         writer.write_all(line.as_bytes())?;    <- one reply
1281     Ok(())                                     <- returns; nothing reads again
```

`grep 'loop\|while\|for '` over `1211..1245` returns only the `while let Ok(event)`
inside the Subscribe arm, so there is provably no read loop. All four line
annotations in the PR body (`:1222`, `:1240`, `:1263`, `:1276`, `:1281`) are exact
on the shipped tree and on main today. The card's own `:1181-1252` citation was
against `9b943c9c` and had gone stale; the PR re-cited correctly.

**PASS.**

## AC4 — CLEANUP.md names the Electron and CLI readers and the condition

BEFORE, `274a52dd/docs/rune/CLEANUP.md:25`, `clients.json` row, proposed fix ended:

```
... Store tokens in the OS keychain (Rune has a credentials API) with the
file holding a reference; migrate on first read.
```

No reader named, no condition — which is exactly the finding.

AFTER, shipped `CLEANUP.md`. The row now ends `Moving tokens into the OS keychain
is gated on the existing readers; see "Moving saved tokens to the keychain"
below.` and `### Moving saved tokens to the keychain` (`:34`) names:

- CLI and MCP: `crates/core/src/archcar/remote.rs` — `ClientProfile.token: String`
  read by `load_clients`; `RemoteProfile.token: String` read by `load_profile`.
- Electron: `desktop/electron/archcar.ts` — `parseClients` / `loadClients` read
  `clients.json`; `clientIsUsable` drops a TCP entry without a token;
  `resolveRemoteConfig` reads `remote.json`; `saveClients` writes the plain token.

Condition (`:53-56`): `The format change may land only once every one of these
readers either reads the new format or has been retired. Until then the token
stays a plain string in both files and the other fixes in this row go ahead.`

Every named symbol resolves on the shipped tree, at the lines the PR body cites:

```
remote.rs:368 pub struct RemoteProfile   :372 pub token: String   :407 pub fn load_profile
remote.rs:443 pub struct ClientProfile   :449 pub token: String   :558 pub fn load_clients
archcar.ts:352 resolveRemoteConfig  :433 clientIsUsable  :439 parseClients  :495 loadClients  :507 saveClients
```

The data-loss claim is real and I read it rather than taking it: `clientIsUsable`
(`:433-437`) returns `isSshAddress(trimmed) || !!token?.trim()`, and `parseClients`
(`:454`) filters the list with it, so an old Electron build drops a
reference-only TCP machine and `saveClients` writes the shortened list back.

The retirement timing is deliberately NOT decided — three neutral options are
listed and escalated to Pranav by name. Correct handling: that is a product call.

**PASS.**

## AC5 — the schedule reflects the chain and the duration is consistent

BEFORE, `274a52dd/docs/rune/PARITY.md:283-284`:

```
With enough agents the shortest schedule is five working days: F, wave 1,
two days of wave 2 (the chat chain needs both), wave 3.
```

AFTER, shipped `PARITY.md:265-269` names the chain and `:298-302` the duration:

```
- **Settings:** **F -> WP-02 -> WP-04 -> WP-24 -> WP-25 -> WP-30**. Every link
  is a hard need: WP-04 needs WP-02, WP-24 needs WP-04, WP-25 needs WP-24,
  and WP-30 needs everything.
...
With enough agents and the one-day-per-package estimate, the shortest
schedule is six working days, set by the two six-package chains above:
F (day 1), WP-01 or WP-02 (day 2), WP-09 or WP-04 (day 3), WP-10 or WP-24
(day 4), WP-23 or WP-25 (day 5), WP-30 (day 6).
```

Every link re-checked against the dependency table on the shipped tree
(`:306-336`, printed in full), none soft:

| Link | Table row | Hard? |
|---|---|---|
| F → WP-02 | `WP-02* … 1 \| F` | yes |
| WP-02 → WP-04 | `WP-04* … F, WP-02, WP-03 (soft)` | yes (only WP-03 is soft) |
| WP-04 → WP-24 | `WP-24* … WP-02, WP-03, WP-04` | yes |
| WP-24 → WP-25 | `WP-25* … WP-05, WP-24` | yes |
| WP-25 → WP-30 | `WP-30* … all` | yes |

Six nodes ⇒ six days; the stated minimum matches. The second chain the PR found
also checks out: F → WP-01 → WP-09 (`WP-09* … WP-01`) → WP-10 (`WP-10* … WP-09 row
model, WP-02`) → WP-23 (`WP-23* … WP-02, WP-09, WP-10, WP-11`) → WP-30, also six.
The "do not wait for each other" claim is now correctly narrowed to WP-26/WP-27,
whose need on WP-24 the table does mark `(soft)`.

**PASS.** (See note N1 on the `*` legend — cosmetic, not a defect.)

## AC6 — `cargo fmt --all -- --check` and CI green on the final head

Run by me on the extracted **shipping** tree, not quoted from the dev:

```
$ cargo --version
cargo 1.98.0 (797e8a9bc 2026-08-05)
$ cargo fmt --all -- --check ; echo exit=$?
exit=0
```

Checks on the final head `07dcbd26`:

```
$ gh api .../commits/07dcbd26.../check-runs --paginate --jq ...
total=20 notcompleted=0 nonsuccess=14
```

All 14 are `skipped`, every one a build/test/scan lane the docs path filter turns
off (Linux build and smoke, Linux clippy, Linux format, Linux tests, Linux GTK,
Linux musl, Linux release packages, Windows core CLI, Windows release package,
Desktop typecheck and tests, Rune desktop, iOS, CodeQL, Dependency Scan). The six
that report all succeeded: Preflight, PR Description, Workflow Audit, Model Corpus,
Greptile Review, `archductor/ci-gate`. **0 failures, 0 pending.**

For the record: the "20/20 green" in the earlier notes is 6 green + 14 correctly
skipped. Nothing turns on it here — the diff is docs-only, confirmed at the
shipping commit itself (`ca80edf4` touches `docs/rune/CLEANUP.md` and
`docs/rune/PARITY.md`, nothing else) — but a reader should not expect twenty
passing jobs.

**PASS.**

## AC7 — qa confirms each criterion against the merged text on main

This document. Each criterion above quotes BEFORE from `274a52dd` and AFTER from
the shipping squash `ca80edf4`, with the source excerpt that settles it re-printed
from the tarball, plus the §0 proof that the shipped text is the reviewed text and
that it is still intact at main tip `b618ef1a`.

**6 criteria are text- or CI-proven against the source of truth; 0 are visually
unverified.** The shipping commit changes two markdown files and nothing else, so
there is no runtime surface, no CLI output and no preview to drive — established,
not assumed.

**PASS.**

---

## Greptile re-review clock — settled ON the final sha

```
push (merge main into branch)  2026-12-22T23:33:35Z   07dcbd26
Greptile Review check          completed 23:36:45Z    SUCCESS
summary comment 7970770201     created 22:51:14Z  updated 23:36:47Z
footer:  Reviews (3) · Last reviewed commit: 07dcbd26...
confidence: 5/5 — "[Low impact] The documentation changes appear safe to merge."
```

Round 3 ran against the shipping head and posted no comments — a clean pass, not a
pending one. The summary body is fresh, not a re-footered round-2 body: it lists
all nine corrections, including the two that only exist from round 2 onward.

The one round-1 P2 (`id=5025035899`, "PR discovery is missing") was fixed in
`4fb713c3`, and I verified the fix rather than the reply:
`docs/rune/parity/04-panels.md:351` does document the second arm of
`shouldSyncPullRequest` ("no PR but the branch has additions/deletions (to
discover PRs opened outside the app)"), and shipped `PARITY.md:1487-1489` now
carries exactly that case. Finding closed on the merits.

## Notes for chief — none blocking, none a request-changes, no cards

**N1 · the `*` legend is tighter than the stars it labels, and this is now on
main.** `PARITY.md:262-263` reads "`*` marks the critical path: two hard chains of
six packages each", but twelve ids carry `*` while the two chains cover nine:
`WP-08*`, `WP-11*` and `WP-29*` are not on either. The prose immediately below
says so ("the two side chains that can delay the switch"; WP-11 "runs beside"),
so a reader who gets past the diagram is not misled. Cosmetic. If the file is
touched again: "`*` marks the critical path and the side chains that can delay
it".

**N2 · one stale citation in the PR body only.** Finding 5 cites
`04-panels.md:59` for the 400-entry cap; the cap sentence is at `:57`
(`- **Cap: 400 files**, hard-coded on both sides …`) and `:59` is the
no-refresh-trigger bullet. The other three in that list (`:52`, `:69`, `:86`) are
exact, and PARITY.md itself is right — this is body text, not committed doc text.
The PR is merged, so it is now a cosmetic record-keeping item; a body edit costs
nothing and moves no sha.

**N3 · finding 3 is still an open product decision, by design.** The shipped
CLEANUP.md states the condition and lists three options without picking one.
**Pranav** owns that call. Worth knowing that the same escalation route visibly
works: CLEANUP row 20 on main tip now reads "Decided (owner, 2026-12-22):
dropped", so owner decisions do get written back into this file.

**N4 · the shipping tree differed from the reviewed tree and nobody would have
caught it from the PR page.** `mergeStateStatus` was cleared by chief's branch
update to `ca0783a6`, but the squash landed on `c6871167`; the checks that were
green covered `07dcbd26`, whose PARITY/CLEANUP blobs are not the ones on main. The
re-applied diff turned out clean (§0), so nothing is wrong here — but on a
code PR that gap is where an untested tree reaches main, and on this repo it
appeared without any `BEHIND` warning.
