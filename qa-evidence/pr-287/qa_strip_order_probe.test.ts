// @vitest-environment node
//
// qa probe for PR #287 (task t_fe4dd512). NOT for merge.
//
// It asserts the user-visible criterion the card actually cares about: the
// position a newly created chat tab is DRAWN at must equal the position it
// occupies after the next list refresh. If the two differ, the tab jumps
// across the strip on its own -- the regression PR #284/#287 is about.
//
// It references only symbols that exist on BOTH base (main) and PR #287's
// head (setThreads / addThread / list), so the same file runs unchanged
// against either tree and the only variable is addThread's insertion side.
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

// The order the SERVER actually hands a client. `chat_threads_for_workspace`
// (crates/core/src/archcar/server.rs:6553) does
// `threads.sort_by_key(|thread| thread.id)` AFTER the store read, so the
// client sees creation order (id ascending) -- not the store query's
// `ORDER BY updated_at DESC, id DESC`. Introduced deliberately by PR #252
// ("hold chat tabs and workspace hotkey slots still"). Both client-facing
// paths use it: the ListChatThreads handler (server.rs:1581) and
// inventory_snapshot (server.rs:6605).
function asServerSends(threads: ArchcarChatThread[]): ArchcarChatThread[] {
  return [...threads].sort((a, b) => a.id - b.id);
}

// The store-level order, for contrast only: this is what
// WorkspaceStore::list_chat_threads returns (workspace.rs:7797) and what the
// PR's WHY comment names -- but no client ever receives it.
function asStoreOrders(threads: ArchcarChatThread[]): ArchcarChatThread[] {
  return [...threads].sort((a, b) =>
    a.updated_at === b.updated_at ? b.id - a.id : a.updated_at < b.updated_at ? 1 : -1,
  );
}

describe("qa probe: does a newly created tab stay where it was drawn?", () => {
  // thread 3 is touched more recently than thread 2, so the store's
  // updated_at DESC order ([3,2]) and the server's id ASC order ([2,3])
  // genuinely differ -- that difference is the whole point.
  const existing = [thread(2, "2026-11-30T00:01:00Z"), thread(3, "2026-11-30T00:05:00Z")];
  const created = thread(9, "2026-11-30T00:10:00Z");

  it("the position it is drawn at equals the position after the next refresh", async () => {
    const { threadsStore } = await freshThreadsStore();

    // Strip as the server delivered it on open.
    threadsStore.setThreads("demo", asServerSends(existing));
    const onOpen = threadsStore.list("demo").map((t) => t.id);

    // User creates a chat. create_chat_thread answers with the new row, which
    // always carries the highest id, and addThread places it locally.
    threadsStore.addThread("demo", created);
    const afterAddThread = threadsStore.list("demo").map((t) => t.id);

    // The next refresh re-lists from the server, in the server's order.
    threadsStore.setThreads("demo", asServerSends([...existing, created]));
    const afterRefresh = threadsStore.list("demo").map((t) => t.id);

    console.log(
      "PROBE " +
        JSON.stringify({
          onOpen,
          afterAddThread,
          afterRefresh,
          store_order_for_contrast: asStoreOrders([...existing, created]).map((t) => t.id),
          newTabIndex_afterAddThread: afterAddThread.indexOf(9),
          newTabIndex_afterRefresh: afterRefresh.indexOf(9),
          newTabJumped: afterAddThread.indexOf(9) !== afterRefresh.indexOf(9),
        }),
    );

    // The criterion: no jump. Position drawn === position after refresh.
    expect(afterAddThread).toEqual(afterRefresh);
  });

  it("reproduces Greptile's stated scenario verbatim: existing [2,3], create 9", async () => {
    const { threadsStore } = await freshThreadsStore();

    threadsStore.setThreads("demo", [
      thread(2, "2026-11-30T00:01:00Z"),
      thread(3, "2026-11-30T00:02:00Z"),
    ]);
    threadsStore.addThread("demo", created);
    const shown = threadsStore.list("demo").map((t) => t.id);

    threadsStore.setThreads(
      "demo",
      asServerSends([
        thread(2, "2026-11-30T00:01:00Z"),
        thread(3, "2026-11-30T00:02:00Z"),
        created,
      ]),
    );
    const afterRefresh = threadsStore.list("demo").map((t) => t.id);

    console.log("PROBE2 " + JSON.stringify({ shown, afterRefresh }));
    expect(shown).toEqual(afterRefresh);
  });
});
