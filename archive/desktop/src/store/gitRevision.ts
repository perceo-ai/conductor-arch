// "This workspace's git state may have moved" as a reactive value.
//
// The daemon watches every worktree and sends `workspace_git_changed` once a
// burst of writes settles (and `inventory_changed` when the sidebar's numbers
// moved). Surfaces that show a workspace's changes — the Changes panel, an
// open diff, the PR strip — re-read when this moves, instead of only when
// they are remounted. Hidden workspaces are not re-read at all: only mounted
// surfaces subscribe, and the sidebar's counts come from the inventory.

import { createEffect, createSignal, on } from "solid-js";
import { createStore } from "solid-js/store";
import { createSerialRefresh } from "@/lib/serialRefresh";

const [revisions, setRevisions] = createStore<Record<string, number>>({});
// Window focus can follow a stretch where events were missed (sleep, a
// dropped socket), so it moves every workspace at once.
const [epoch, setEpoch] = createSignal(0);

export const gitRevisionStore = {
  /** Reactive. Changes whenever this workspace's git state may have moved. */
  of(workspace: string): string {
    return `${revisions[workspace] ?? 0}:${epoch()}`;
  },
  bump(workspace: string) {
    setRevisions(workspace, (n) => (n ?? 0) + 1);
  },
  bumpAll() {
    setEpoch((n) => n + 1);
  },
};

/**
 * Re-run `refresh` whenever `workspace()`'s git state moves, one at a time.
 *
 * Not when the workspace itself changes: the caller's resource is keyed on
 * the workspace and already re-reads then. `refresh` should update in place
 * (a resource's `mutate`) rather than `refetch`, which would flash the
 * loading state on every agent write.
 */
export function refreshOnGitChange(workspace: () => string, refresh: () => Promise<unknown>) {
  const serial = createSerialRefresh(refresh);
  let last: string | undefined;
  createEffect(
    on(
      () => [workspace(), gitRevisionStore.of(workspace())] as const,
      ([ws]) => {
        if (ws !== last) {
          last = ws;
          return;
        }
        serial.request();
      },
    ),
  );
}
