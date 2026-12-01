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

describe("threadsStore.addThread ordering", () => {
  it("puts a newly created thread at the front of the strip, matching the backend's ORDER BY updated_at DESC refresh order", async () => {
    const { threadsStore } = await freshThreadsStore();

    threadsStore.addThread("demo", thread(3, "2026-11-30T00:00:00Z"));
    threadsStore.addThread("demo", thread(2, "2026-11-30T00:01:00Z"));
    threadsStore.addThread("demo", thread(9, "2026-11-30T00:02:00Z"));

    const afterAddThread = threadsStore.list("demo").map((t) => t.id);

    // This is the ordering `list_chat_threads` (`ORDER BY updated_at DESC`)
    // would hand back for the same three creations: newest first. qa's
    // evidence on PR #284 was after_addThread=[3,2,9] vs after_refresh=[9,3,2]
    // — an appending addThread disagreed with the backend's own order until
    // the next refresh silently reconciled it. A prepending addThread must
    // already agree.
    expect(afterAddThread).toEqual([9, 2, 3]);
  });

  it("does not duplicate or reorder an already-present thread", async () => {
    const { threadsStore } = await freshThreadsStore();

    threadsStore.addThread("demo", thread(3, "2026-11-30T00:00:00Z"));
    threadsStore.addThread("demo", thread(2, "2026-11-30T00:01:00Z"));
    // Re-adding thread 3 (e.g. a duplicate create-response) must be a no-op:
    // same membership, same position, no second entry.
    threadsStore.addThread("demo", thread(3, "2026-11-30T00:00:00Z"));

    expect(threadsStore.list("demo").map((t) => t.id)).toEqual([2, 3]);
  });

  it("seeds workspaceByThread for a thread added via addThread", async () => {
    const { threadsStore } = await freshThreadsStore();

    threadsStore.addThread("demo", thread(5, "2026-11-30T00:00:00Z"));

    expect(threadsStore.workspaceForThread(5)).toBe("demo");
  });
});
