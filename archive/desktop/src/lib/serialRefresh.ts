// At most one refresh in flight, and at most one owed behind it.
//
// A workspace's git state can be reported as changed several times while a
// re-read is still running (a burst of agent writes, a focus regain on top of
// a daemon event). Running every request would pile `git diff` processes onto
// the same worktree; dropping the ones that arrive mid-flight would miss the
// last change. So: one runs, any number arriving meanwhile collapse into one
// more run after it.

export interface SerialRefresh {
  /** Run now, or once more after the run in flight. */
  request(): void;
  /** Whether a run is in flight. */
  running(): boolean;
}

export function createSerialRefresh(run: () => Promise<unknown>): SerialRefresh {
  let inFlight = false;
  let owed = false;
  async function loop() {
    inFlight = true;
    try {
      do {
        owed = false;
        try {
          await run();
        } catch {
          // A failed re-read keeps what is on screen; the next change retries.
        }
      } while (owed);
    } finally {
      inFlight = false;
    }
  }
  return {
    request() {
      if (inFlight) {
        owed = true;
        return;
      }
      void loop();
    },
    running: () => inFlight,
  };
}
