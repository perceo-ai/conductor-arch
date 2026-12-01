import { createStore, reconcile } from "solid-js/store";
import { recordUpdate } from "./metrics";
import { send } from "@/bridge/client";
import type { ArchcarChatThread } from "@/bridge/protocol";

// Chat threads keyed by workspace name. Each workspace's chat-tab strip reads
// only its own slice, so loading threads for one workspace never re-renders
// another's tabs.

interface ThreadsState {
  byWorkspace: Record<string, ArchcarChatThread[]>;
}

const [state, setState] = createStore<ThreadsState>({ byWorkspace: {} });
const workspaceByThread = new Map<number, string>();

export const threadsStore = {
  state,

  list(workspace: string): ArchcarChatThread[] {
    return state.byWorkspace[workspace] ?? [];
  },

  setThreads(workspace: string, threads: ArchcarChatThread[]) {
    for (const [threadId, owner] of workspaceByThread) {
      if (owner === workspace) workspaceByThread.delete(threadId);
    }
    for (const thread of threads) workspaceByThread.set(thread.id, workspace);
    setState("byWorkspace", workspace, reconcile(threads, { key: "id", merge: true }));
    recordUpdate(`threads.${workspace}`);
  },

  setMany(threadsByWorkspace: Record<string, ArchcarChatThread[]>) {
    for (const [workspace, threads] of Object.entries(threadsByWorkspace)) {
      this.setThreads(
        workspace,
        threads.filter((t) => t.status !== "closed"),
      );
    }
  },

  /**
   * Put one freshly created chat in its workspace's strip.
   *
   * `create_chat_thread` answers with the thread it made, so a new chat can
   * open on that answer alone. Re-listing the workspace first cost a second
   * round trip before the tab appeared, and replaced the whole strip — on a
   * daemon busy with a turn that was seconds of nothing happening. A later
   * list reconciles by id, so this row simply survives it.
   */
  addThread(workspace: string, thread: ArchcarChatThread) {
    const existing = state.byWorkspace[workspace] ?? [];
    if (existing.some((candidate) => candidate.id === thread.id)) return;
    workspaceByThread.set(thread.id, workspace);
    // Append: the client-visible contract is `id` ascending (creation order),
    // not the store's own `ORDER BY updated_at DESC` SQL. The daemon's
    // `chat_threads_for_workspace` (crates/core/src/archcar/server.rs:6553)
    // re-sorts that query to `id` ascending before it reaches any client —
    // both `ListChatThreads` (server.rs:1579) and the inventory snapshot
    // (server.rs:6605) go through it, and the desktop applies the result
    // verbatim with no client-side re-sort. A just-created thread has the
    // highest id, so it belongs at the far end; prepending disagreed with
    // that order until the next refresh silently reconciled it, which read
    // as the new tab jumping across the strip on its own.
    setState("byWorkspace", workspace, [...existing, thread]);
    recordUpdate(`threads.${workspace}`);
  },

  workspaceForThread(threadId: number): string | undefined {
    return workspaceByThread.get(threadId);
  },

  async refresh(workspace: string): Promise<ArchcarChatThread[]> {
    const res = await send({ type: "list_chat_threads", workspace });
    if (res.type !== "chat_threads") return [];
    // Closing a thread only marks it status="closed" in the DB; the backend list
    // still returns it, so drop closed threads here or their tab never goes away.
    const open = res.threads.filter((t) => t.status !== "closed");
    this.setThreads(workspace, open);
    return open;
  },

  async refreshMany(workspaces: string[]): Promise<void> {
    await Promise.all(workspaces.map((workspace) => this.refresh(workspace).catch(() => [])));
  },
};
