// @vitest-environment node
import { describe, expect, it, vi } from "vitest";
import type { ArchcarChatThread } from "@/bridge/protocol";

async function freshThreadsStore() {
  vi.resetModules();
  return import("./threads");
}

function thread(id: number, updatedAt: string): ArchcarChatThread {
  return {
    id,
    provider: "claude",
    title: `thread ${id}`,
    status: "active",
    fast_mode: false,
    updated_at: updatedAt,
  };
}

/** What the daemon sends for a workspace: creation order, `id` ascending. See
 * `chat_threads_for_workspace` (crates/core/src/archcar/server.rs:6553),
 * which re-sorts the store's `ORDER BY updated_at DESC` query to `id`
 * ascending for every client (`ListChatThreads` at server.rs:1579 and the
 * inventory snapshot at server.rs:6605). This is the only order a client
 * ever receives; the store's own SQL order never reaches the desktop. */
function asDaemonSends(threads: ArchcarChatThread[]): ArchcarChatThread[] {
  return [...threads].sort((left, right) => left.id - right.id);
}

describe("threadsStore.addThread ordering", () => {
  it("holds a newly created tab's position between the optimistic insert and the next refresh", async () => {
    const { threadsStore } = await freshThreadsStore();

    // Two existing tabs, as the daemon sends them: id-ascending, regardless of
    // which was touched more recently (thread 2 here was touched after thread
    // 3, which is exactly the case the server-side re-sort exists to
    // neutralise — see server.rs:6546-6552's own doc comment on why tabs must
    // not move under the pointer as an agent writes to them).
    const existing = [thread(3, "2026-11-30T00:00:00Z"), thread(2, "2026-11-30T00:05:00Z")];
    threadsStore.setThreads("demo", asDaemonSends(existing));

    // A new chat: `create_chat_thread` answers with the row, and the strip is
    // updated from that answer alone.
    const created = thread(9, "2026-11-30T00:09:00Z");
    threadsStore.addThread("demo", created);
    const afterCreate = threadsStore.list("demo").map((t) => t.id);

    // The next refresh / inventory snapshot, carrying the same three rows in
    // the daemon's real order.
    threadsStore.setThreads("demo", asDaemonSends([...existing, created]));
    const afterRefresh = threadsStore.list("demo").map((t) => t.id);

    // The user-visible criterion: the tab the user just created is in the
    // same place after the refresh as it was the moment it appeared. qa's
    // evidence on PR #284 was after_addThread=[3,2,9] (append) vs
    // after_refresh=[9,3,2] (store-order evidence that never reaches a
    // client) — the real daemon-order comparison here is afterCreate vs
    // afterRefresh.
    expect(afterCreate).toEqual(afterRefresh);
  });

  it("does not duplicate or reorder an already-present thread", async () => {
    const { threadsStore } = await freshThreadsStore();

    threadsStore.addThread("demo", thread(3, "2026-11-30T00:00:00Z"));
    threadsStore.addThread("demo", thread(2, "2026-11-30T00:01:00Z"));
    // Re-adding thread 3 (e.g. a duplicate create-response) must be a no-op:
    // same membership, same position, no second entry. Appending preserves
    // creation order, so thread 3 (added first) stays ahead of thread 2.
    threadsStore.addThread("demo", thread(3, "2026-11-30T00:00:00Z"));

    expect(threadsStore.list("demo").map((t) => t.id)).toEqual([3, 2]);
  });

  it("seeds workspaceByThread for a thread added via addThread", async () => {
    const { threadsStore } = await freshThreadsStore();

    threadsStore.addThread("demo", thread(5, "2026-11-30T00:00:00Z"));

    expect(threadsStore.workspaceForThread(5)).toBe("demo");
  });
});
