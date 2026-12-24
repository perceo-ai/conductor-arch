# Claude Agent Instructions

## Startup Context

Before touching code or docs in this repository, read `progress.md`. It is the
short current-state source.

Load other docs only when the task needs them:

- Product scope or feature priority: `docs/conductor-gui-mvp-handoff.md` and
  `docs/mvp-scope.md`
- Manual release/app verification: `docs/manual-testing-checklist.md`
- Upstream Conductor parity: `docs/archductor-docs-parity-map.md`
- Electron desktop UI rewrite (architecture, reactivity model, archcar bridge):
  `docs/electron-rewrite-architecture.md`
- User-facing install, workflow, or configuration docs: `README.md` and the
  task-shaped guides in `docs/guides/` (index: `docs/guides/README.md`). When a
  behavior change alters user-visible workflow, settings keys, or CLI flags,
  update the matching guide in the same change.
- The published docs site (`docs.perceo.ai`) mirrors these guides from the
  `perceo-docs` repository. Repository guides are the source; the site follows.

Use official Conductor behavior as the parity baseline when working on parity:

- `https://www.conductor.build/docs/concepts/workspaces-and-branches`
- `https://www.conductor.build/docs/concepts/workflow`
- `https://www.conductor.build/docs/concepts/parallel-agents`
- `https://www.conductor.build/docs/reference/settings`
- `https://www.conductor.build/docs/reference/scripts`
- `https://www.conductor.build/docs/reference/files-to-copy`
- `https://www.conductor.build/docs/reference/agent-modes`
- `https://www.conductor.build/docs/reference/diff-viewer`
- `https://www.conductor.build/docs/reference/checks`

## Product Baseline

Archductor is a local desktop control plane for parallel coding agents.
The core loop should work in the app: add or clone a repository, create
workspaces, run multiple chats/sessions, review work, create/merge PRs, archive,
and repeat for the same repository.

Do not market scaffolding as a feature. Distinguish clearly between core, CLI,
the Electron desktop app, and verified end-to-end app behavior.

## Product Structure

Use this structure consistently when editing code, docs, or UI copy:

- `Project`: the Archductor entry for one codebase. It owns repository-level
  settings, scripts, instructions, and the list of workspaces.
- `Repository`: the Git codebase behind the project.
- `Workspace`: one isolated copy of the repository for one task, issue,
  experiment, or PR.
- `Branch`: the Git branch checked out inside the workspace.
- `Working tree`: the files on disk for that workspace.
- `Running environment`: terminals, agent sessions, setup/run scripts, tests,
  watchers, and app processes inside that workspace.

Relationship model:

- `1 project contains 1 repository`
- `1 repository contains many workspaces`
- `1 workspace maps to 1 branch`
- `1 branch has 1 working tree`
- `1 working tree belongs to 1 workspace`
- `1 workspace can run many processes`

Practical rule:

- Workspaces are the task/review unit.
- Sessions are part of the running environment inside a workspace.
- Multiple chats in one workspace do not mean multiple workspaces.

## Operating Mode

- Move fast, but keep changes direct and obvious.
- Prefer working product increments over architecture theater.
- Do not invent broad abstractions unless they remove immediate complexity.
- Do not add backend-only commands unless they unblock the app workflow.
- Implement, verify, and keep going.
- Fix stale docs when you find them.
- Do not call a feature done without current evidence from code, tests, and CLI
  smoke where applicable.
- If auth, API keys, display server, network, local tools, or test data are
  missing, say exactly what was not verified.

## Verification Contract

Heavy cargo work (full workspace test/build/clippy, release builds) does not
run on low-RAM boxes: use `komodobuild` (see `AGENTS.md`, "Heavy Cargo Builds
& Tests"). Local cargo is limited to narrow single-crate checks.

Every behavior change must be verified at the layers it touches:

- Written tests: run the narrowest automated tests that cover the edited core
  and/or CLI code. Use focused tests first and broader package tests when
  the change crosses boundaries.
- CLI smoke: run the relevant `archductor` command or CLI test path that proves
  the behavior reaches the command boundary.

The desktop UI is the Electron app in `desktop/`; verify UI-facing changes
there when applicable.

Keep CLI and the desktop app inline:

- User-visible core behavior should not land in only one surface. Update the CLI
  and the desktop app together, or report the missing side as incomplete.
- Shared parsing, projection, state, and provider behavior should live in core
  when practical so the CLI and desktop app render the same semantics.
- CLI and the desktop app should use the same names, statuses, filters, and
  lifecycle assumptions for providers, sessions, workspaces, and runtime events.
- Before final response, name the written tests and CLI smoke that ran. If any
  layer was skipped, say why.

## Always-on Project Rules

Linear:

- Use the Linear tool freely.
- Archductor work lives in the `Archductor` project.
- When pulling tasks from Linear, query the `Archductor` project specifically.
- Be specific with Linear queries: project, status, assignee, issue key, labels,
  and relevant text.
- When starting a Linear task, move it to `In Progress`.
- When finishing a Linear task, move it to `In Review` so the user can review
  and push.

Cubic:

- Use the Cubic wiki freely.
- Pull project context from Cubic because it is current and useful.

Superpowers and communication:

- Use relevant Superpowers skills before work when available.
- Use caveman mode by default: short plan, short updates, short summary.

## Current State

Current state lives in `progress.md`; treat that file as the short status
source. The practical summary:

- The app has a usable GUI-first loop, but it is still a working prototype, not
  a finished MVP.
- Projects can add/clone repositories, edit shared/local settings, and create
  branch/prompt/GitHub/Linear workspaces.
- Workspaces are real Git worktrees with `.context` files, timelines, linked
  directories, stable port ranges, runtime controls, review surfaces, and
  archive/restore/history paths.
- The workspace page can start Shell, Codex, Claude, and Cursor session launch
  paths from the desktop app. CLI session commands currently support Shell,
  Codex, and Claude.
- Agent/session work is PTY/provider-event backed. Prefer structured session
  events, `chat_threads`, `chat_messages`, and native provider IDs over raw
  terminal-log inference.
- Terminal rendering is useful but not a full terminal emulator.
- GitHub-backed flows require local `gh` auth. Linear-backed flows require
  `LINEAR_API_KEY`.
- Packaging is not release-ready until the manual Linux app checklist and
  target package-channel validation pass.

## Repository Structure

Before changing architecture, know where things live:

- `crates/core`
  - repository/workspace/process state
  - PTY handling
  - Codex TUI parsing
  - harness argument building
  - thread/message persistence
- `desktop/`
  - Electron desktop UI (workspace UI, chat/session surface, history, terminal)
- `crates/cli`
  - fallback CLI
  - session helper flows used by app/runtime paths
- `docs`
  - MVP target
  - parity map
  - manual testing, deployment, release notes, and UI sketches

Default design direction:

- GUI-first
- workspace-centered
- PTY-backed
- thread-first chat persistence
- Linux-first quality

## Engineering Rules

- Work from this workspace unless explicitly told otherwise.
- Target branch is `origin/main`; do not rename the current branch.
- Check `git status --short` before edits and before final response.
- Do not revert user or other-agent changes unless explicitly asked.
- Use `rg`/`rg --files` for search.
- The selectable model list has one source: `model-corpus.json`. Edit that and
  run `node scripts/generate-model-corpus.mjs`; never hand-edit the generated
  regions in `desktop/src/lib/models.ts`, `ios/.../AgentModels.swift`,
  `crates/core/src/model_registry.rs`, `crates/core/src/notifications.rs`, or
  `crates/core/tests/fixtures/model_labels.json`. CI runs the generator with
  `--check`.
- Keep changes scoped to the requested task.
- Run written tests plus relevant CLI smoke for the change.
- If a change to the desktop app affects visible UI, run or build enough to
  prove it still works.
