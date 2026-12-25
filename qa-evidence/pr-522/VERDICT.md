# qa verdict — **APPROVED** at `22c377d20a98c3174c74028700bf525ed64c664c`

Independent review (qa run 518). I am not the implementer; I did not merge. Head was
`22c377d2` at framing and still `22c377d2` at verdict time (read from
`git/refs/heads/feat/model-for-agent-only-pickers`, not from a cached `headRefOid`).

**8/8 acceptance criteria evidenced — 8 executed, 0 visually unverified, 0 blocking
findings, 0 cards filed.** All evidence below is mine, produced on a build host from a
worktree at this sha; none of the implementer's self-reported validation is taken on
trust. The PR's own `## Validation` disclaims exactly the three things criteria 1 and 5
exist to close ("no live session started on the chosen model", "covered only up to the
request the daemon builds", "not checked in an app window") — all three are closed
below, two of them with rendered pixels.

## Gate

| Gate | State |
|---|---|
| CI on `22c377d2` | `total=24 notcompleted=0 nonsuccess=0` — every check SUCCESS, including the 16 required contexts and `archductor/ci-gate` |
| Greptile | issue comment `8078099047`, `updated_at` 22:36:57Z, footer `Reviews (1) · Last reviewed commit: 22c377d2`, Confidence 5/5, **0** inline review comments, **0** submitted reviews. Re-review has settled on the final sha; nothing newer than the last push. |
| Branch | `mergeable: MERGEABLE`, `mergeStateStatus: CLEAN`, `ahead=1 behind=0`; `baseRefOid` equals the live `main` tip, so the `strict: true` policy has nothing to demand |
| Reviews required | ruleset `required_approving_review_count: 0` — no approving review is owed, and this written verdict is the approval of record |

The card's gate snapshot listed 8 jobs still pending at filing time. All 8 have since
concluded SUCCESS on this sha: `CodeQL`, `Linux tests (core-cli-archcar)`,
`Linux tests (core-cli-default-parallelism)`, `Linux release packages`,
`Windows core CLI build and smoke`, `Windows release package`, `Rune desktop`,
`iOS: build ArchcarKit and run Swift tests`.

## Criteria

| # | Criterion | Status | Evidence |
|---|---|---|---|
| 1 | Both dialogs render ONE grouped "Agent and model" list | **PASS** (rendered) | before/after PNGs below, from `Harness::snapshot()` at base `b0593e85` and head `22c377d2` |
| 2 | Picking a non-default model sends it | **PASS** (executed) | dev's two tests + my click-through probe |
| 3 | Untouched dialog sends remembered-else-default | **PASS** (executed) | dev's test covers one dialog; my 3 probes cover the other dialog and the *remembered* half for both |
| 4 | Omitting `model` behaves exactly as before | **PASS** (executed) | wire round-trip for `create_archductor` + my new one for `start_background_task`; `harness: None` identical to base |
| 5 | Model persisted on the chat (column **and** blob) and the first queued-message session runs on it | **PASS** (executed) | `archductor_dispatch_end_to_end` verified to assert both, run, and **mutation-reddened**; my probe carries it through to the launch argv |
| 6 | Queued-session settings change is sound, not a regression | **PASS** (executed + source) | stale/malformed metadata probed; the hazard class is pre-existing on the client path |
| 7 | CLI `--model` optional on both subcommands; MCP accepts `model` | **PASS** (executed) | live `--help` from a binary built at this sha + 3 probes |
| 8 | Three doc files accurate | **PASS** (source) | every name re-resolved against the tree at this sha |

---

### 1 — one grouped "Agent and model" list in both dialogs *(rendered, before and after)*

Both dialogs are driven headless through the repo's own `Harness`, at **base**
`b0593e85` and at **head** `22c377d2`. These are real frames, not a code read.

**Background-task dialog — before (base `b0593e85`):** field reads `Agent`, a plain
agent select showing `Claude`.

![before: background task](https://raw.githubusercontent.com/perceo-ai/conductor-arch/qa-evidence/pr-522/qa-evidence/pr-522/before-background-task.png)

**Background-task dialog — after (`22c377d2`):** one field reading **`Agent and model`**,
control reading **`Claude · Claude Fable 5.1`**.

![after: background task](https://raw.githubusercontent.com/perceo-ai/conductor-arch/qa-evidence/pr-522/qa-evidence/pr-522/after-background-task.png)

**…list open:** models grouped under the agent heading `Claude`, with
`Claude Fable 5.1 · Default` ticked.

![after: background task list open](https://raw.githubusercontent.com/perceo-ai/conductor-arch/qa-evidence/pr-522/qa-evidence/pr-522/after-background-task-list-open.png)

**New-Archductor dialog — before (base `b0593e85`):** field reads `Agent`, a segmented
**switch** `Claude Code | Codex`.

![before: new archductor](https://raw.githubusercontent.com/perceo-ai/conductor-arch/qa-evidence/pr-522/qa-evidence/pr-522/before-new-archductor.png)

**New-Archductor dialog — after (`22c377d2`):** one field reading **`Agent and model`**,
control reading **`Claude Code · Claude Fable 5.1`**; the switch is gone.

![after: new archductor](https://raw.githubusercontent.com/perceo-ai/conductor-arch/qa-evidence/pr-522/qa-evidence/pr-522/after-new-archductor.png)

![after: new archductor list open](https://raw.githubusercontent.com/perceo-ai/conductor-arch/qa-evidence/pr-522/qa-evidence/pr-522/after-new-archductor-list-open.png)

Corroborated by key dumps my probes wrote. Every option is agent **and** model
(`<dialog>-agent-option-claude:claude-opus-5-5`), there is no agent-only option for an
agent that has models, no `archductor-agent-0`/`-1` switch segments survive, the
unmanaged `shell` provider is absent, and an agent with no model choice
(`gemini`) is one row (`background-task-agent-option-gemini`) rather than an agent
select:

```
background-task-agent-trigger
background-task-agent-option-claude:claude-fable-5-1
… 12 more claude models …
background-task-agent-option-codex:gpt-6.2-sol
… 6 more codex models …
background-task-agent-option-gemini
```

Probes: `qa522_background_task_dialog_shows_one_grouped_agent_and_model_list`,
`qa522_new_archductor_dialog_shows_one_grouped_agent_and_model_list`.

### 2 — a non-default model picked in each dialog reaches the daemon request

- **Background task** — `a_background_task_sends_the_task_and_the_choices`
  (`crates/rune-desktop/src/screens/dialogs/tests.rs:1015`) deliberately selects a model
  that is **not** claude's default, clicks it through the real widget, and asserts
  `input.model == Some(model)`. Green in my run.
- **New Archductor** — `creates_one_watching_a_workspace_and_a_chat`
  (`crates/rune-desktop/src/screens/archductor/tests/dialogs.rs:28`) asserts the codex
  option is present and then dispatches `Msg::Pick` directly rather than clicking it.
  That is one hop short of driving the UI, so I closed it rather than report it: my
  probe `qa522_clicking_a_model_in_the_new_archductor_list_sends_it` **clicks** a
  non-default claude row, asserts the closed control re-reads
  `Claude Code · Claude Fable 5` (screenshot below), submits, and asserts the request
  carries `model: Some("claude-fable-5")` with `assert_ne!(picked, default)`. It passes
  — so the dispatch-instead-of-click is a stylistic shortcut, not a workaround for a
  broken click path.

![after: a model clicked in the new-archductor list](https://raw.githubusercontent.com/perceo-ai/conductor-arch/qa-evidence/pr-522/qa-evidence/pr-522/after-new-archductor-model-clicked.png)

### 3 — an untouched dialog sends remembered, else the agent's default

The resolution chain is `Agents::chosen`
(`crates/rune-desktop/src/screens/dialogs/agents.rs:72`): picked → remembered **for that
same agent** → `models::default_model(agent)`.

The diff tests one quarter of this: `an_untouched_form_sends_the_agents_default_model`
(`…/archductor/tests/dialogs.rs:253`) covers the Archductor dialog with nothing
remembered. Nothing covered the background-task dialog untouched, and **nothing anywhere
covered the "remembered" branch for either dialog** — `prefs.chat.default_model` is never
set in any test of either. Three probes close it, all green:

- `qa522_untouched_background_task_sends_the_agents_default_model` — submit without
  touching the picker ⇒ `provider == "claude"`, `model == default_model("claude")`
  (i.e. **not** `None`, which is the regression the criterion names).
- `qa522_untouched_background_task_sends_the_remembered_model` — with
  `prefs.chat.default_model = {agent: "codex", model: <non-default codex model>}`,
  an untouched submit sends `provider == "codex"` and that exact model, asserted
  `!=` codex's default.
- `qa522_untouched_new_archductor_sends_the_remembered_model` — same for the Archductor
  dialog, asserted against the whole `CreateArchductor` request.

### 4 — omitting `model` is byte-for-byte the old behaviour

- **`create_archductor`** — `archductor_requests_and_responses_round_trip`
  (`crates/core/src/archcar/protocol.rs:5680`) parses an old-client wire payload with no
  `model` key to `model: None` **and** re-serialises to the *identical* string, so the
  field is invisible to old clients in both directions. Green in my run.
- **`start_background_task`** — no equivalent wire test existed. My probe
  `qa522_an_old_clients_start_background_task_omits_model` adds one: an old payload
  parses to `model: None` with `provider`/`run_checks`/`draft_pr` defaults intact, round
  trips with **no** `model` key in the output, and a new payload reads the model. Green.
  No `deny_unknown_fields` anywhere in core, so a new client talking to an old daemon is
  also safe.
- **Default path** — with `model == None`, `server.rs:4338` evaluates
  `model.clone().filter(|_| index == 0)` to `None`, which is literally base's
  `harness: None`; and `create_archductor` (`server.rs:4866`) skips the metadata write
  entirely. Both are the unchanged path, not a re-implementation of it.

### 5 — persisted on the chat (column *and* blob), and the first queued session runs on it

The card asked me to verify `archductor_dispatch_end_to_end` asserts **both**, and to run
it. It does (`server.rs:14305`): `chat.model.as_deref() == Some("claude-opus-5-5")` is
the **column**, and `SessionHarnessOptions::from_metadata(chat.harness_metadata).model`
is the **settings blob**. One write backs both —
`WorkspaceStore::update_chat_thread_harness_metadata` (`workspace.rs:8090`) sets
`harness_metadata = ?1, model = ?2` with `model_from_harness_metadata(...)`. It also
proves the trim: the request sends `" claude-opus-5-5 "` and the stored value has no
spaces. Run: **green**.

Two gaps in it, both closed by my probe rather than reported:
it passes `message: None`, so it never exercises the FIRST QUEUED MESSAGE at all, and it
stops at storage — it never shows the model reaching a session.

`qa522_queued_first_message_session_runs_on_the_archductors_model` creates an Archductor
**with a first message**, then walks the real path:

1. the first message is genuinely sitting in the queue (`peek_next_queued_chat_input` is
   `Some`), so the queued-delivery path is what starts this chat's first session;
2. `workspace_needing_session_for_queue(...)` returns `Some(archductor.workspace)` — that
   path decides a session is needed;
3. the exact read `start_session_for_queued_thread` performs (`server.rs:6066-6075`)
   yields `harness.model == Some("claude-opus-5-5")`;
4. `build_session_harness_launch_plan(CLAUDE, …, &harness)` — the same plan
   `ensure_chat_thread_session` builds — produces argv containing
   **`--model claude-opus-5-5`**.

That is the whole chain from the request to the agent's command line. The only hop left
is `Command::spawn`, which needs a real `claude` binary and is out of reach of any test
in this repo.

**I broke the fix to prove both tests are load-bearing.** Replacing the metadata write in
`create_archductor` with `let _ = model;` reds *both*, each on its behavioural assertion
and not in setup:

```
---- archductor_dispatch_end_to_end stdout ----
panicked at crates/core/src/archcar/server.rs:14395:
assertion `left == right` failed
  left: None     right: Some("claude-opus-5-5")

---- qa522_queued_first_message_session_runs_on_the_archductors_model stdout ----
panicked at crates/core/src/archcar/server.rs:17464:
assertion `left == right` failed
  left: None     right: Some("claude-opus-5-5")

test result: FAILED. 0 passed; 2 failed
```

The worktree was restored afterwards.

### 6 — the queued-session behaviour change is sound

`start_session_for_queued_thread` (`server.rs:6051`) now passes the chat's own stored
settings where it passed `SessionHarnessOptions::default()`. I checked the three ways
this could bite:

- **Unparsable / stale metadata cannot break the read.**
  `SessionHarnessOptions::from_metadata` (`workspace.rs:661`) is total — it splits on
  `;`, skips any entry without `=`, and ignores unknown keys; there is no error path. My
  probe feeds it `""`, `";;;"`, `"model"`, `"garbage"`, `"harness=claude;model="` and
  `"harness=claude;model=no-such-model-9;plan=true;effort=bogus"` and asserts each still
  yields a non-empty launch argv. It also asserts `from_metadata(None) ==
  SessionHarnessOptions::default()`, i.e. a chat with **no** stored settings behaves
  exactly as this path did before the change — which is the "nothing depended on the old
  default" half of the criterion, as an executed assertion.
- **An empty `model=` does not become an empty flag.** `model=` with no value parses to
  `None` and the plan contains no `--model` at all (asserted).
- **An unknown-but-present model is not a new hazard.** A chat's stored model already
  reaches a session start on the ordinary client path: the only other production caller
  of `ensure_chat_thread_session` is the `EnsureChatThreadSession` RPC (`server.rs:1544`),
  and the desktop sends the chat's own harness there. So this diff makes the queued path
  *agree* with the path a user already drives every time they open a chat; it does not
  open a new one. It is also the same metadata the session-launch path itself writes back
  (`session.rs:1541`), so the stored blob is normally "what this chat last launched with".
- **A live session is untouched.** `ensure_chat_thread_session` returns early
  (`server.rs:7861-7895`) when a running session for the thread exists, so the new harness
  can only affect a session that is being spawned fresh. No restart, no re-launch.

The only production writers of chat harness metadata are the session-launch path and this
diff's `create_archductor`; the one `plan=true` write I found is inside a `#[cfg(test)]`
module (`workspace_intel.rs:2399`), not production.

### 7 — CLI flag and MCP schema

Live `--help` from a binary built at this sha (`cargo build -p archductor`), so this is
the shipped parser, not a reading of the derive:

```
Usage: archductor archcar start-background-task [OPTIONS] <REPOSITORY> <PROMPT>
      --provider <PROVIDER>  [default: codex]
      --model <MODEL>        Model the primary agent starts on. Defaults to the provider's own choice

Usage: archductor archductor create [OPTIONS] <NAME>
      --provider <PROVIDER>    Agent provider (claude, codex, or any managed provider)
      --model <MODEL>          Model its chat starts on. Defaults to the provider's own choice
```

Both are under `[OPTIONS]`, neither is a required argument.

Parse tests: `archductor_commands_parse` (`crates/cli/src/main.rs:8238`) covers
`archductor create --model`. Nothing covered `archcar start-background-task --model`, so
my probe `qa522_start_background_task_takes_an_optional_model` asserts **both**
directions — with the flag, `model == Some("claude-opus-5-5")`; without it,
`provider == "codex"` (the old default) and `model == None`. Green.

MCP: `crates/core/src/mcp_server.rs:1087` adds `"model": {"type": "string"}` to
`start_background_task`'s properties while `required` stays `["repository", "prompt"]`.
Probe `qa522_mcp_start_background_task_takes_an_optional_model` asserts the property
shape, asserts `required == ["repository", "prompt"]`, and builds the request both with
and without `model`. Green.

### 8 — docs

Every name re-resolved against the tree at `22c377d2`; no drift.

- `docs/api.md` — `create_archductor { name, provider?, model?, targets?, message? }`
  matches the variant at `protocol.rs:943` field for field, and "`model` is kept on the
  Archductor's chat, so every session it starts runs on it" is what
  `update_chat_thread_harness_metadata` + the queued-session read actually do.
  `start_background_task` "an optional `model` for the primary agent" matches
  `server.rs:4338`'s `index == 0` guard — and `agents[0]` really is the primary, built as
  `vec![(provider, …)]` before the extras are appended (`server.rs:4286-4293`).
- `docs/guides/agent-sessions.md` — "Extra agents (`--agent`)" matches the real flag name
  `#[arg(long = "agent")] agents: Vec<String>` (`main.rs:984-985`), not the field name.
- `docs/guides/archductors.md` — "`create` also takes `--provider` and `--model`" matches
  `archductor_cmd.rs:39`.

---

## Findings

**None blocking. Nothing is requested on this PR.**

Three notes for chief, no action wanted from the dev:

1. **The out-of-scope claim is true.** `customization.automation.auto_start_agent` has no
   reader anywhere — its only hits outside `settings.rs` round-tripping are two docs, one
   of which (`docs/guides/repository-settings.md:403`) already labels it *"Parsed only"*.
   Leaving it out of this PR is correct.
2. **A third copy of the agent+model fallback chain now exists**, in
   `new_workspace::first_message_agent` (`…/dialogs/new_workspace/mod.rs:140`), byte-identical to base and
   *not* migrated to the new `Agents::chosen`. That is deliberate and correct rather than
   a missed migration: `chosen` resolves over `managed()` (background tasks and
   Archductors need unattended agents) while new-workspace resolves over `named()` /
   every launchable agent, including a shell. Worth one sentence only so a later
   "deduplicate this" does not silently narrow the new-workspace dialog.
3. **No test exercises `start_session_for_queued_thread` itself** — it has no callers in
   any test, only `workspace_needing_session_for_queue` does. My probe reproduces its two
   statements and carries them to the argv, which is as far as anything can go without a
   real agent binary, but the function body itself is pinned by nothing. Pre-existing
   shape, not this diff's doing.

## How to re-run my evidence

My probes are **not** committed to the branch — the head sha is deliberately untouched so
this verdict's green CI and Greptile pass stay valid. The full patch (476 added lines
across 6 files, all tests) and every transcript are attached to the board card
`t_a2cbdac7`; the screenshots live on `qa-evidence/pr-522` (a side branch off `main`, not
this PR's branch, for the same reason).

```
cargo test -p archductor-core --lib -- qa522 archductor_dispatch_end_to_end \
    archductor_requests_and_responses_round_trip background_tasks:: request_summary start_background
#   18 passed; 0 failed    (15 the dev's, 3 mine)
cargo test -p archductor --bin archductor -- qa522 archductor_commands_parse
#    2 passed; 0 failed
cd crates/rune-desktop && cargo test --lib -- qa522 screens::dialogs screens::archductor
#   69 passed; 0 failed    (63 the dev's, 6 mine)
```

## Merge readiness

`state: OPEN`, `mergeable: MERGEABLE`, `mergeStateStatus: CLEAN`, `behind_by: 0`, all 24
checks SUCCESS on `22c377d2`, Greptile settled clean on this exact sha with zero
findings, and the ruleset requires **0** approving reviews — so nothing is outstanding and
this written verdict is the approval of record. The merge is chief's; I have not taken it
and have not tagged anyone.

Please delete `qa-evidence/pr-522` once this is merged.
