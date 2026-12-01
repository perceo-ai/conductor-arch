# Indexed Chat Windows Follow-Up Measurements

Release binaries on macOS, isolated `archcar` daemon, APFS clone of
`/tmp/arch-measure/cold-fixture/seed.db`. The fixture's largest thread is
thread `106`: 59,823 provider events and 3,259 top-level projected rows. The
desktop app was not launched.

## Cold First Open

`node /tmp/arch-measure/indexed-measure.mjs target/release/archcar <label> 106`

| item | before | after |
|---|---:|---:|
| First windowed projection on a cold daemon | 4,588 ms | 2,175 ms |
| Second projection | 690 ms | 10 ms |
| Indexed warm window samples | 10-14 ms | 9-10 ms |
| First projection after daemon restart with persisted index | 9 ms | 8 ms |
| `get_inventory_snapshot` during the same run | 33 ms | 113 ms |
| `list_workspaces` during the same run | 3 ms | 3 ms |

The first-open win is from not doing a full request-thread projection while the
index worker is building the same thread. A windowed miss now waits briefly for
the rebuild and serves the indexed window when it completes; only timeout or
build failure falls back.

## Startup Git Work

`node /tmp/arch-measure/startup-git.mjs target/release/archcar <label>`

| item | before | after |
|---|---:|---:|
| Git subprocesses during daemon startup + first 4 s | 38 | 0 |
| Five inventory snapshots | 56, 6, 9, 8, 8 ms | 127, 5, 5, 5, 5 ms |
| Remote URL git calls during those five inventories | 7 | 7 |

The startup win is from hydrating git facts from persisted DB columns instead
of deriving every active workspace immediately after daemon start. Workspaces
with no persisted facts are still marked dirty for the normal refresher.

## CLI/RPC Smoke

An isolated daemon on the copied DB answered:

```text
archductor archcar chat-projection --limit 1 106
chat_projection thread 106 items 1 rows 1 of 3259
```
