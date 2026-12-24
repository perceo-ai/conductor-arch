// The two clocks the terminal bench depends on, kept apart from the daemon
// so they can be tested without one.

export const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
export const now = () => Number(process.hrtime.bigint()) / 1e6;

/** The real clock, used in production. Tests inject a fake one instead. */
export const realClock = { now, sleep };

/** How long a read with nothing new waits for the next change. */
export const IDLE_MS = 250;

/**
 * Read the screen on every change until `seen(screen)`.
 *
 * `getChanges()` counts the changes announced so far, and `onChangeSubscribe()`
 * resolves on the next one. A change announced while a read is in flight is
 * newer than what that read returned, so the next read starts at once rather
 * than after waiting for a change that has already happened.
 *
 * `clock` is an injectable `{ now, sleep }` seam so tests can run this against
 * synthetic time instead of the wall clock; it defaults to the real clock.
 */
export async function pollUntil(
  { seen, limitMs, readScreen, getChanges, onChangeSubscribe },
  clock = realClock,
) {
  const started = clock.now();
  for (;;) {
    const before = getChanges();
    if (seen(await readScreen())) return;
    if (clock.now() - started > limitMs) throw new Error("the screen never showed it");
    // A screen announced during that read is newer than what it returned.
    if (getChanges() !== before) continue;
    await Promise.race([onChangeSubscribe(), clock.sleep(IDLE_MS)]);
  }
}

/**
 * Time a burst on one clock: from before `send()` to `untilDone()`
 * returning, input delivery included. `started` is returned too, so
 * whatever else is counted over the burst uses the same window.
 *
 * `clock` is the same injectable `{ now, sleep }` seam as `pollUntil`.
 */
export async function timeBurst({ send, untilDone }, clock = realClock) {
  const started = clock.now();
  await send();
  await untilDone();
  return { started, elapsed: clock.now() - started };
}
