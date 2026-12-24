# Archductor Agent Instructions

Read the full Codex instructions in `.codex/AGENTS.md`, then read the current
status in `progress.md`.

Before calling behavior done, verify with written tests plus relevant CLI smoke
and Electron desktop smoke. Keep CLI and desktop behavior inline; do not land a
user-visible change in only one surface unless you report the other as
incomplete.

## Heavy Cargo Builds & Tests (mandatory on low-RAM boxes)

The Hermes dev box has 7.5 GiB RAM; an uncapped `cargo test --workspace`
there OOM-kills its hermes-gateway cgroup (incident 2026-12-23: two gateway
restarts). Local cargo jobs are capped at 2, but heavy work must run remote:

- Use the `komodobuild` CLI (Hermes box, `~/.local/bin/komodobuild`) to run
  heavy cargo work on the `docker-work` LXC (8 cores / 10 GiB, Docker,
  persistent cargo cache). It clones the branch fresh from origin, runs the
  command (default `cargo test --workspace --locked`) in a `rust:1.98`
  container, and exits with cargo's exit code:
  - `komodobuild <branch> [cargo command...]` — e.g.
    `komodobuild fix/464-foo cargo test -p core`
  - `komodobuild --status` / `komodobuild --logs 200` — inspect the current
    or last run.
  - Runs are FIFO: the CLI waits if another run is in progress.
- The branch must be pushed to origin first — the runner clones from GitHub
  (public repo, no token needed).
- Local is fine for fast narrow checks: `cargo check -p <crate>`, a targeted
  `cargo test -p <crate> <filter>`, `pnpm typecheck`.
- Anything that compiles more than a handful of crates (workspace-wide
  test/build/clippy, release builds) goes through `komodobuild`.

Old one-off implementation plans/specs have been pruned from `docs/`; use the
durable docs listed in `.codex/AGENTS.md` instead of dated task artifacts.

## Project Context

Archductor work lives in the Linear `Archductor` project on the `Perceo` team.

When pulling work from Linear in this repository:

- Query the `Perceo` team and `Archductor` project specifically.
- Be specific with Linear queries: team, project, status, assignee, issue key,
  labels, and relevant text.
- Link related Linear issues in branch/PR context when an issue key is present.
- When starting a Linear task, move it to `In Progress`.
- When finishing a Linear task, move it to `In Review` so the user can review and push.
