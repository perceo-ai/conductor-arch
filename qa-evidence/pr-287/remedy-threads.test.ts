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

// The order a client actually receives. `chat_threads_for_workspace`
// (crates/core/src/archcar/server.rs) sorts by `id` ascending AFTER the store
// read, so the strip is creation order — deliberately, so tabs hold still
// while an agent streams (PR #252). The store query's
// `ORDER BY updated_at DESC, id DESC` serves internal callers that mean "the
// latest chat" and never reaches a client.
function asServerSends(threads: ArchcarChatThread[]): ArchcarChatThread[] {
  return [...threads].sort((a, b) => a.id - b.id);
}

describe("threadsStore.addThread ordering", () => {
  it("draws a newly created thread where the next refresh will keep it, so the tab never jumps", async () => {
    const { threadsStore } = await freshThreadsStore();

    // thread 3 is touched more recently than thread 2, so the store's
    // recency order ([3,2]) and the server's creation order ([2,3]) differ.
    const existing = [thread(2, "2026-11-30T00:01:00Z"), thread(3, "2026-11-30T00:05:00Z")];
    const created = thread(9, "2026-11-30T00:10:00Z");

    threadsStore.setThreads("demo", asServerSends(existing));
    threadsStore.addThread("demo", created);
    const afterAddThread = threadsStore.list("demo").map((t) => t.id);

    // What the next `list_chat_threads` refresh hands back.
    threadsStore.setThreads("demo", asServerSends([...existing, created]));
    const afterRefresh = threadsStore.list("demo").map((t) => t.id);

    // The regression this pins: if these differ, the new tab visibly jumps
    // across the strip on its own once the refresh lands.
    expect(afterAddThread).toEqual(afterRefresh);
    expect(afterAddThread).toEqual([2, 3, 9]);
  });

  it("does not duplicate or move an already-present thread", async () => {
    const { threadsStore } = await freshThreadsStore();

    threadsStore.addThread("demo", thread(2, "2026-11-30T00:00:00Z"));
    threadsStore.addThread("demo", thread(3, "2026-11-30T00:01:00Z"));
    const before = threadsStore.list("demo").map((t) => t.id);
    // Re-adding thread 2 (e.g. a duplicate create-response) must be a no-op:
    // same membership, same positions, no second entry.
    threadsStore.addThread("demo", thread(2, "2026-11-30T00:00:00Z"));

    expect(threadsStore.list("demo").map((t) => t.id)).toEqual(before);
    expect(threadsStore.list("demo")).toHaveLength(2);
  });

  it("seeds workspaceByThread for a thread added via addThread", async () => {
    const { threadsStore } = await freshThreadsStore();

    threadsStore.addThread("demo", thread(5, "2026-11-30T00:00:00Z"));

    expect(threadsStore.workspaceForThread(5)).toBe("demo");
  });
});
