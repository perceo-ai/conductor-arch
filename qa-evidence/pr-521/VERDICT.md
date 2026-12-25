# qa verdict — **CHANGES REQUESTED** — PR #521 @ `5b2150cc38cd1e2080d876f4f003901446277ee4`

Independent review (qa run 514, task `t_21d14bea`). I am not the implementer and I do not merge.
Head was `5b2150cc` at framing and still `5b2150cc` at verdict time (read off the branch ref, not a cached `headRefOid`).

**7 of 8 acceptance criteria pass. Criterion 6 is partly unmet and criterion 8 is half visually unverified — both because of the same single gap, and the remedy for it is one test I have already written and executed.**

The substance of this PR is right. The gap is not a defect in what you built; it is the one place the PR's own rule is unprotected, and the card is as responsible for it as you are (see "Notes for chief"). It costs one commit.

---

## The finding

### F1 — the composer's grouped list is a second implementation of this PR's rule, and nothing pins it

`ui::AgentModelSelect` is used by **two** of the three call sites, not three:

| Call site | File:line @ `5b2150cc` | Uses the widget? |
|---|---|---|
| Settings → General | `crates/rune-desktop/src/screens/settings/general/view.rs:61` | yes — `AgentModelSelect::new("default-agent")` |
| New-workspace dialog | `crates/rune-desktop/src/screens/dialogs/new_workspace/view.rs:195` | yes — `AgentModelSelect::new("new-workspace-agent")` |
| Composer toolbar | `crates/rune-desktop/src/screens/workspace/composer/toolbar.rs:122-136` | **no** — re-implements grouping and the default mark against `ui::Select::grouped_choice` directly (`toolbar.rs:133`) |

I am **not** asking you to force `AgentModelSelect` into the composer. There is a real structural reason you did not: the composer's choice ids are indexes into `model::model_options(app, target)` (`composer/model.rs:179`), a per-chat option list, and its `on_choose` has to resolve back to a `ModelOption` to decide `SetSessionModel` versus opening a chat of another agent. The widget builds its own list from `models::models(agent)` and emits `(agent, model)`. That is not a drop-in, and the card's own description blessed the route you took.

What is wrong is that the duplicated rule is **gated by nothing**. Executed on `perceo-control`, isolated worktree at `5b2150cc`, `cargo test --lib` from `crates/rune-desktop`:

| Run | Mutation | Result |
|---|---|---|
| baseline | none | `test result: ok. 1637 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 817.46s` |
| **A** | `toolbar.rs:133` `grouped_choice(…, &option.agent_name)` → `choice(…)` — **composer grouping removed, nothing else** | `test result: ok. 1637 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 805.60s` |
| **B** (control) | `agent_model.rs:129` `grouped_choice(…, name)` → `choice(…)` — **widget grouping removed** | `test result: FAILED. 85 passed; 1 failed; …` — `screens::settings::tests::general::one_list_picks_the_agent_and_the_model_together` |

B is the control: the probe *does* detect a lost grouping. A says the entire 1637-test suite stays green while the composer silently reverts to a flat, ungrouped list. Every one of the 18 checks on this PR would still be green. That is the exact inconsistency this PR exists to remove, left able to come back unnoticed.

The two implementations **already disagree**, which is the concrete cost of there being two. `agent_model.rs:131-142` deliberately lists a picked model this build does not know ("A picked model newer than this build is still what is picked, so it is listed with its agent rather than shown as nothing"). The composer cannot do that — `model_options` yields only catalogue models — so in the composer such a model names the button via `unlisted` but is absent from the list with nothing marked current. **This is not a regression**: base behaved identically, so it is the card's residue, not your error. I mention it only because it is the thing a shared widget was supposed to stop happening.

### The remedy — written, run, and verified before asking for it

One additive test in `crates/rune-desktop/src/screens/workspace/composer/tests/parity.rs` (where `pick_model` at line 31 already opens this very list and asserts nothing about it):

```rust
/// Controls: the one agent and model list is grouped, as it is in Settings
/// and the new-workspace dialog: each agent's models sit under that agent's
/// name, and the model an agent starts on by itself is marked.
#[test]
fn the_agent_and_model_list_groups_every_model_under_its_agent() {
    let desk = Desk::default();
    let mut harness = desk.open();
    let headings: Vec<String> = {
        let state = harness.state();
        let target = model::target(state, THREAD).expect("the chat");
        let mut names: Vec<String> = model::model_options(state, &target)
            .iter()
            .map(|option| option.agent_name.clone())
            .collect();
        names.sort();
        names.dedup();
        names
    };
    assert!(headings.len() > 1, "more than one agent to group under: {headings:?}");
    harness.click(&format!("{}-trigger", control(keys::MODEL)));
    for name in &headings {
        assert!(
            harness.has_text(name),
            "no heading {name} in the open list: {:?}",
            harness.texts()
        );
    }
    let default = crate::domain::models::default_model("claude").expect("claude has a default");
    assert!(
        harness.has_text(&crate::strings::composer::default_model(&default.label)),
        "the agent's own default is not marked: {:?}",
        harness.texts()
    );
}
```

Both halves executed:

- **On your unmodified head** — `test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 1637 filtered out; finished in 1.38s`
- **With mutation A applied** — `test result: FAILED. 0 passed; 1 failed; …`, panicking at `parity.rs:77` with
  `no heading Claude Code in the open list: [… "Claude Code · Claude Fable 5.1", … "GPT 6.2 Sol · Default", "GPT 6.3 Astra", … "Claude Fable 5.1 · Default", "Claude Fable 5", …]`
  — every model present, no agent headings. (That failure also proves the assertion is not vacuous: the button text `Claude Code · Claude Fable 5.1` is on screen and `has_text("Claude Code")` still fails, so it is matching the heading and nothing else.)

Please also add `harness.snapshot("composer-agent-and-model-dark");` after the heading loop. That closes criterion 8's composer half in the same commit — `Rune desktop` already uploads `rune-desktop-snapshots`, so the picture lands for free.

I did **not** push any of this. The worktree was restored byte-identically after every phase (`git rev-parse <head>:<path>` == `git hash-object <path>`, verified for both files) and left pristine.

---

## Criteria

### 1. `Rune desktop` is SUCCESS on `5b2150cc` — **PASS**

```
status=completed  conclusion=success
started=2026-12-25T10:54:38Z  completed=2026-12-25T11:19:04Z
```
https://github.com/perceo-ai/conductor-arch/actions/runs/51773687585/job/160056958121

It was `in_progress` when I framed the review; I waited for it rather than inheriting the card's "byte-identical to b6574406" argument. All 12 steps `success`, including `Test`, `Render the app headless` and `Upload snapshots`.

Whole-sha aggregate, read at verdict time:

```
total=19 notcompleted=0 nonsuccess=12
```

All 12 non-success rows are `skipped` — the path-gated lanes a rune-desktop+docs diff does not touch (CodeQL, Dependency Scan, iOS, Linux build/clippy/format/GTK/musl/release/tests, Windows ×2). The 7 that ran are all `success`: `archductor/ci-gate`, `Greptile Review`, `Model Corpus`, `PR Description`, `Preflight`, `Rune desktop`, `Workflow Audit`. `behind_by=0`, so the base ruleset's `strict_required_status_checks_policy: true` is satisfied and no branch update is owed.

### 2. Greptile names `5b2150cc` and carries zero unresolved findings — **PASS**

Summary comment `8062511589`:
```
created=2026-12-25T09:39:21Z   updated=2026-12-25T10:55:55Z
```
Footer, verbatim:
> `Reviews (3) · Last reviewed commit: ["docs(rune): describe row 1.7.01&#39;s settin..."](https://github.com/perceo-ai/conductor-arch/commit/5b2150cc38cd1e2080d876f4f003901446277ee4) · Reviewed by Greptile v5`

The re-review clock is clean rather than merely quiet: `updated_at` 10:55:55Z and the `Greptile Review` check's `completed_at` 10:55:53Z both land **after** the final push (`5b2150cc` committed 10:28:49Z). `pulls/521/comments` is empty and `pulls/521/reviews` is empty — zero inline findings, zero submitted reviews, nothing to resolve. I did not take the card's word for any of this.

### 3. `grep -n "Agent then model" docs/rune/WP-30-CHECKLIST.md` returns nothing — **PASS**

```
$ grep -n "Agent then model" docs/rune/WP-30-CHECKLIST.md
exit=1 (no match)
```

### 4. Row 1.7.01's line-444 "before" column is unchanged — **PASS**

`docs/rune/WP-30-CHECKLIST.md:444`:
```
| 1.7.01 | Model only; a free-text chord per shortcut, a taken one stolen silently | One list picks the agent and model together; keys are recorded, a taken chord is refused | No silent loss of a shortcut | |
```
The "before" column reads exactly `Model only; a free-text chord per shortcut, a taken one stolen silently`. Only the "after" column moved.

### 5. All six tests cited by row 1.7.01 exist at the cited paths — **PASS**

Resolved one by one at `5b2150cc` (paths are relative to `crates/rune-desktop/`, per the checklist's own key at line 27):

```
src/screens/settings/tests.rs:188:        fn one_pick_sets_the_agent_and_its_model()
src/screens/settings/tests.rs:144:        fn a_shortcut_is_rebound_refused_when_taken_and_reset()
src/screens/settings/tests/hosts.rs:259:   fn what_general_sets_is_kept_on_this_device_across_a_restart()
src/screens/settings/tests/general.rs:24:  fn agents_that_cannot_be_read_say_so_and_reading_again_offers_them()
src/screens/settings/tests/general.rs:50:  fn a_machine_with_no_agent_to_launch_says_so_and_offers_no_choice()
src/screens/settings/tests/general.rs:70:  fn one_list_picks_the_agent_and_the_model_together()
```

A whole-tree `grep -rn "fn <name>" --include=*.rs` returns exactly one hit for each, at the cited file — so no name resolves to a different path either. `docs/rune/parity-checklist/settings-hosts.md:25` was repointed consistently.

### 6. The widget is used by all three call sites, no dead duplicate left — **PARTIAL**

- **No dead duplicate picker — PASS, verified.** `general::MODEL` / `MODEL_DETAIL` / `MODEL_PLACEHOLDER`, `dialogs::MODEL`, `MODEL_ROW`, `Msg::PickAgent` / `PickModel`, `Msg::Agent` / `Msg::Model` are all deleted, and a whole-tree grep finds no remaining reference to any of them. (The `MODEL_PLACEHOLDER` hits that remain are `strings/gallery.rs:33` and `gallery/controls.rs:88` — a different, untouched module.) `Select::choice`/`choices` are still used by eight other call sites, so the new `grouped_choice` orphaned nothing.
- **All three call sites — NOT MET.** Two of three. See F1 above.

I also checked the premise behind `general/view.rs`'s comment "Settings lists only agents that offer models, so there is one", because the new `on_choose` silently does nothing when `model` is `None`. It holds: `general/mod.rs:103` filters on `provider.launchable && !models::models(&provider.provider_key).is_empty()`, so the `ONLY_MODEL` row the widget can emit is unreachable from Settings. In the new-workspace dialog `model: None` is handled properly (`form.model = model`). No silent no-op anywhere.

### 7. Behaviour proof — **PASS (run by me, not inherited from CI)**

The card's command does not work:

```
$ cargo test -p rune-desktop --lib one_pick_sets_the_agent_and_its_model
error: package ID specification `rune-desktop` did not match any packages
```

The crate is **`archductor-rune`** and `crates/rune-desktop` is its **own workspace** (root `Cargo.toml:13` `exclude = ["crates/rune-desktop"]`), so cargo must run from that directory — which is what the `Rune desktop` job does (`ci.yml:959-960`, `working-directory: crates/rune-desktop`). Flagging it because that invocation exits 101, which is the opposite of the silent-green trap the criterion was written to avoid, and the next reviewer will hit it too.

Run correctly, from `crates/rune-desktop` on an isolated `5b2150cc` worktree:

```
$ cargo test --lib one_pick_sets_the_agent_and_its_model
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 1636 filtered out; finished in 6.06s

$ cargo test --lib one_list_picks_the_agent_and_the_model_together
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 1636 filtered out; finished in 4.29s

$ cargo test --lib a_machine_with_no_agent_to_launch_says_so
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 1636 filtered out; finished in 0.88s
```

Every filter matched exactly **1** test (`1636 filtered out` of 1637), so no name matched zero and looked green. Full suite on the same tree: `1637 passed; 0 failed`, matching the CI job's own `test result: ok. 1637 passed; 0 failed; … finished in 1234.47s` exactly.

Reading the three tests rather than just their exit codes: `one_pick_sets_the_agent_and_its_model` (`settings/tests.rs:188`) asserts one click sets **both** `choice.agent` and `choice.model` and that `default-model-trigger` does not exist; `one_list_picks_the_agent_and_the_model_together` (`settings/tests/general.rs:70`) asserts there is no second select, that every model of **every** agent is an option in the one list, that the agent's own default carries the `· Default` mark and that `Codex` appears as a heading; `a_machine_with_no_agent_to_launch_says_so_and_offers_no_choice` (`general.rs:50`) asserts the page says so and that `default-agent-trigger` is absent, i.e. no choice is offered. They assert the criterion, not just a happy path.

### 8. Visual evidence — **PASS for Settings and the dialog; the composer's open list is visually UNVERIFIED**

The Rune desktop app is not drivable headlessly from this workspace, so I did not fake a capture. I used something better and first-party: the PR's own CI run uploads `rune-desktop-snapshots` (artifact `17844273394`, 65 MB, 687 files) from the `Render the app headless` step. These are the real app rendered at `5b2150cc` by the run that gated this PR, not a re-render of mine.

**Settings → General, list open** — `settings-general-agent-and-model-dark.png`, which is the snapshot the new test `one_list_picks_the_agent_and_the_model_together` takes (added by this PR, diff line 420):

![Settings General, one grouped agent-and-model list](https://raw.githubusercontent.com/perceo-ai/conductor-arch/qa-evidence/pr-521/qa-evidence/pr-521/settings-general-agent-and-model-dark.png)

One row, `Default agent and model` / "The agent and model a new chat starts with.", placeholder `Choose an agent and model`; the open list is grouped under the heading `Claude` with `Claude Fable 5.1 · Default` marked, then `Claude Fable 5`, `Claude Opus 5.5`, `Claude Opus 5`, `Claude Opus 4.8 1M` … Exactly the widget's contract.

**Settings → General, closed** — `settings-general-dark.png`, proving the second select is gone from the shipped UI, not just from the tests:

![Settings General closed](https://raw.githubusercontent.com/perceo-ai/conductor-arch/qa-evidence/pr-521/qa-evidence/pr-521/settings-general-dark.png)

Under `NEW CHATS` there is exactly one row. No `Default model` row.

**Composer** — `composer-unlisted-model-dark.png`:

![Composer toolbar](https://raw.githubusercontent.com/perceo-ai/conductor-arch/qa-evidence/pr-521/qa-evidence/pr-521/composer-unlisted-model-dark.png)

The button reads `Claude Code · Claude Fable 5.2`, which is the new `current_label` doing its job for a model this build has no catalogue entry for. **But this is the list CLOSED.** No snapshot in the repo opens the composer's model select, so the composer's *grouping* — the thing F1 is about — is visually unverified and I will not claim otherwise. I did see it indirectly: my remedy test passes on the head (headings present) and fails with them absent under mutation A, printing the whole flat list. The `harness.snapshot("composer-agent-and-model-dark")` line requested above turns that into a picture.

The new-workspace dialog's grouped list is likewise not snapshotted open; it is covered by `dialogs/tests.rs:370-385` (`"one select, not two"`, picking a non-default model through the combined choice id) and by sharing the widget whose rendering the Settings snapshot above shows.

**Honest summary: 7 criteria evidenced, of which 6 test- or CI-proven and 2 additionally shown in real rendered pixels; 1 criterion (6) partly unmet; 1 surface (the composer's open grouped list) visually unverified.**

---

## Notes for chief — not work, and not dev1's defects

1. **The card contradicts itself on criterion 6.** It requires the widget at all three call sites, while its own "What the PR does" section says "the composer's existing list is grouped the same way" — which is the route taken, and the one the commit message describes. dev1 implemented the card's description faithfully. I scored the criterion against what it substantively asks and raised only the gap that route leaves.
2. **Criterion 7's command is wrong** (`-p rune-desktop` matches no package; the crate is `archductor-rune` in its own workspace). Worth fixing in the card template before the next rune review.
3. **`mergeStateStatus: BLOCKED` on this PR is normal and not a finding.** `required_approving_review_count` is `0`, so no approval is owed. The cause is five required contexts — `Linux GTK (alpine|arch|debian|fedora|opensuse)` — that never report when the GTK job is skipped as a whole, because the check-run is registered under the unexpanded name `Linux GTK (${{ matrix.family }})`. PRs #517, #518, #519 and #520 all merged in exactly this state. Pre-existing repo configuration, untouched by this diff; I am naming it only so the state is not misread as a gate this PR failed.

## Method / provenance

- Tree read from a tarball of `5b2150cc`; every `file:line` cited above re-resolved against that tree before publishing.
- Tests, mutations and the remedy executed on `perceo-control` in an isolated worktree `~/qa-t_21d14bea-pr521-run514/wt` at `5b2150cc`, from `crates/rune-desktop` on the directory's pinned toolchain (`cargo 1.99.1`). Worktree verified pristine and byte-identical to the sha after every phase.
- Evidence images are committed to the side branch `qa-evidence/pr-521` (cut from `main`), **not** to this PR's branch — pushing them here would move `headRefOid`, void Greptile's pass on `5b2150cc` and re-run all 18 checks on an already-green PR.
- I attempted no GitHub approval and no merge; the merge gate is chief's.
