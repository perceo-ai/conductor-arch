// What the Changes tab badge counts: exactly the files the Changes panel lists.
//
// The badge used to read the workspace row's `changedFiles` while the panel
// listed something else, so it could say "Changes 1" over "No changes". The
// daemon now counts the panel's default "All changes" list, which covers the
// badge while the panel is not open. While it is open, the panel reports the
// length of the list it is actually showing — whichever mode it is in — and
// the badge shows that. The report is withdrawn when the panel goes away, and
// the next mount starts on "All changes" again, which the daemon count matches.

import { createStore } from "solid-js/store";

const [listed, setListed] = createStore<Record<string, number | undefined>>({});

export const changesCountStore = {
  /** Files the mounted Changes panel lists for this workspace, if one is mounted. */
  listed(workspace: string): number | undefined {
    return listed[workspace];
  },
  report(workspace: string, count: number) {
    setListed(workspace, count);
  },
  withdraw(workspace: string) {
    setListed(workspace, undefined);
  },
};

/** The Changes tab badge text: the panel's own count when it has one, else the daemon's. */
export function changesBadge(listedCount: number | undefined, changedFiles: number): string {
  const count = listedCount ?? changedFiles;
  return count > 0 ? String(count) : "";
}
