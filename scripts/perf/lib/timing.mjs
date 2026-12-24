// The two clocks the terminal bench depends on, kept apart from the daemon
// so they can be tested without one.

export const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
export const now = () => Number(process.hrtime.bigint()) / 1e6;

/** How long a read with nothing new waits for the next change. */
export const IDLE_MS = 250;

/**
 * Read the screen on every change until `seen(screen)`.
 *
 * `getChanges()` counts the changes announced so far, and `onChangeSubscribe()`
 * resolves on the next one. A change announced while a read is in flight is
 * newer than what that read returned, so the next read starts at once rather
 * than after waiting for a change that has already happened.
 */
export async function pollUntil({ seen, limitMs, readScreen, getChanges, onChangeSubscribe }) {
  const started = now();
  for (;;) {
    const before = getChanges();
    if (seen(await readScreen())) return;
    if (now() - started > limitMs) throw new Error("the screen never showed it");
    // A screen announced during that read is newer than what it returned.
    if (getChanges() !== before) continue;
    await Promise.race([onChangeSubscribe(), sleep(IDLE_MS)]);
  }
}

/**
 * Time a burst on one clock: from before `send()` to `untilDone()`
 * returning, input delivery included. `started` is returned too, so
 * whatever else is counted over the burst uses the same window.
 */
export async function timeBurst({ send, untilDone }) {
  const started = now();
  await send();
  await untilDone();
  return { started, elapsed: now() - started };
}
