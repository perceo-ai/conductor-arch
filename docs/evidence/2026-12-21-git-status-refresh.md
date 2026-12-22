# Git status refresh: before and after (2026-12-21)

Measured with `scripts/perf/git-status-refresh.mjs` against a scratch daemon
(release build, macOS, FSEvents). Before = `origin/main` at #307, after = this
branch. Same machine, same script; the machine was also running agent work, so
treat absolute git timings as noisy (the direct `git status` row, which this
change does not touch, moved 194ms → 418ms between runs).

| | before | after |
|---|---|---|
| Idle, 8 small workspaces, 60s: git spawns | 188 | 0 |
| Idle, 8 small workspaces, 60s: daemon CPU | 0.18s | 0.12s |
| Idle, 8 small workspaces, 60s: git-driven events | 32 | 0 |
| Write → `list_workspaces` shows it (small), median | 12.3s | 0.98s |
| Write → `list_workspaces` shows it (small), max | 13.8s | 3.2s¹ |
| Idle, 10 workspaces incl. two 40k-file, 60s: git spawns | 238 | 0 |
| Idle, same, git-driven events | 36 | 0 |
| Write → `list_workspaces` shows it (40k files), median | 13.2s | 2.2s² |
| 3,000 gitignored files written under `build/` over 10s: events | 16 | 0 |
| Same window: git spawns | 90 | 42³ |

1. Trials are 1.3–4s apart and the workspace is not on screen, so a write
   inside the 5s floor of the previous derive waits it out. A workspace a
   client is reading uses a 1s floor.
2. Dominated by the derive itself: six git commands over 40k files.
3. Not the churn: an arg-logging git shim shows the same churn on its own
   spawns no git at all. The window coincides with the 5-minute safety-net
   re-derive of the 8 small workspaces (8 × ~6 commands), which found nothing
   changed and so sent no events.

Large repository single-call costs (the desktop pays these per refresh of a
mounted surface): `git status` 0.2–0.6s, `get_workspace_changes(uncommitted)`
0.6–1.0s, `get_checks_summary` 1.5–2.1s. The PR strip used to call the last one
every 10s while visible; it now calls it on a git event, every 10s only while a
check or run script is running, otherwise every 60s, and never while the
window is unfocused.

How the desktop surfaces refreshed before: the Changes panel, an open diff, and
the Checks/PR panels had no refresh trigger at all — only remounting (clicking
the tab, switching workspace) re-read them. That is the "only updates when you
click" report.

Reproduce:

```sh
cargo build --release -p archductor -p archcar
node scripts/perf/git-status-refresh.mjs              # this tree
PERF_BIN_DIR=/path/to/baseline node scripts/perf/git-status-refresh.mjs
```
