// node --test scripts/perf/lib/timing.test.mjs
//
// Pins the two bench clocks Greptile flagged on #486 (fixed in 3612108e9e).
// Each test also runs the pre-fix algorithm, kept here only as a reference,
// under the same mocks, so the file shows the before and after numbers.
//
// Both runs use a synthetic clock (node:test's mock timers, driven by
// `tick()`) instead of the wall clock. Greptile flagged this file
// (post-merge on #509) for asserting against real elapsed time: a busy
// runner can delay `setTimeout` enough to push `after` past its bound or
// erase the ~10ms margin between `before` and `after` in the burst test.
// A synthetic clock makes every elapsed-time value exact and reproducible,
// so CPU load cannot affect the result -- see the `clock` seam added to
// timing.mjs and the equality assertions below (no more `<`/tolerance
// checks on a value that used to be wall-clock-derived).
import { test } from "node:test";
import assert from "node:assert/strict";
import { IDLE_MS, pollUntil, sleep, timeBurst } from "./timing.mjs";

/** A screen that changes once, a few ms into the first 30ms read. */
function screenThatChangesMidRead() {
  let changes = 0;
  let changed = () => {};
  let reads = 0;
  const readScreen = async () => {
    reads += 1;
    if (reads === 1) {
      // The daemon captures the old screen, then announces the new one
      // before this response arrives.
      setTimeout(() => {
        changes += 1;
        changed();
      }, 5);
      await sleep(30);
      return "$ ";
    }
    await sleep(30);
    return "$ done";
  };
  return {
    seen: (text) => text.includes("done"),
    limitMs: 5_000,
    readScreen,
    getChanges: () => changes,
    onChangeSubscribe: () => new Promise((resolve) => (changed = resolve)),
    reads: () => reads,
  };
}

/** Before 3612108e9e: the waiter went in after the read, so a change during it was lost. */
async function pollUntilBeforeFix({ seen, limitMs, readScreen, onChangeSubscribe }, clock) {
  const started = clock.now();
  for (;;) {
    if (seen(await readScreen())) return;
    if (clock.now() - started > limitMs) throw new Error("the screen never showed it");
    await Promise.race([onChangeSubscribe(), clock.sleep(IDLE_MS)]);
  }
}

/**
 * Lets queued microtasks (promise continuations, including ones nested a
 * few `await`s deep) finish running before the clock advances again.
 */
async function flushMicrotasks(times = 5) {
  for (let i = 0; i < times; i++) await Promise.resolve();
}

/**
 * Advances the mocked clock in the exact increments the scenario needs,
 * flushing microtasks between each so promise continuations that themselves
 * schedule the next timer run before the next tick. A single big `tick()`
 * would miss timers that get scheduled partway through.
 */
async function tickInSteps(t, steps) {
  for (const step of steps) {
    await t.mock.timers.tick(step);
    await flushMicrotasks();
  }
}

test("a change announced during a read is read at once, not waited for", async (t) => {
  t.mock.timers.enable({ apis: ["setTimeout", "Date"], now: 0 });
  const clock = { now: () => Date.now(), sleep };

  const fixed = screenThatChangesMidRead();
  const started = clock.now();
  const fixedRun = pollUntil(fixed, clock);
  // 5: the mid-read change fires. 25 more: the 30ms read completes and the
  // fix re-reads at once (no idle wait). 30 more: the second read completes.
  await tickInSteps(t, [5, 25, 30]);
  await fixedRun;
  const after = clock.now() - started;

  const old = screenThatChangesMidRead();
  const oldStarted = clock.now();
  const oldRun = pollUntilBeforeFix(old, clock);
  // 5: the mid-read change fires, but nothing is subscribed yet so it's lost.
  // 25 more: the first read completes. 250 more: the pre-fix code has no
  // way to notice the lost change, so it burns the full idle wait. 30 more:
  // the second read completes.
  await tickInSteps(t, [5, 25, IDLE_MS, 30]);
  await oldRun;
  const before = clock.now() - oldStarted;

  console.log(`missed change: before ${before}ms, after ${after}ms`);
  assert.equal(fixed.reads(), 2);
  assert.equal(after, 60, `took ${after}ms; two 30ms reads with no idle wait is exactly 60ms`);
  assert.equal(
    before,
    30 + IDLE_MS + 30,
    `took ${before}ms; the pre-fix reference should burn a full ${IDLE_MS}ms idle wait between reads`,
  );
});

test("a burst is timed from before the input is sent", async (t) => {
  t.mock.timers.enable({ apis: ["setTimeout", "Date"], now: 0 });
  const clock = { now: () => Date.now(), sleep };

  const send = () => sleep(40);
  const untilDone = () => sleep(20);

  const burstRun = timeBurst({ send, untilDone }, clock);
  await tickInSteps(t, [40, 20]);
  const { elapsed: after } = await burstRun;

  // Before 3612108e9e the clock started inside `until`, once `send` had returned.
  const sendAgain = send();
  await tickInSteps(t, [40]);
  await sendAgain;
  const oldStarted = clock.now();
  const untilAgain = untilDone();
  await tickInSteps(t, [20]);
  await untilAgain;
  const before = clock.now() - oldStarted;

  console.log(`burst: before ${before}ms, after ${after}ms`);
  assert.equal(after, 60, `took ${after}ms; send(40) + untilDone(20) is exactly 60ms`);
  assert.equal(before, 20, `took ${before}ms; without the fix the send is left out of the window`);
  assert.equal(
    after,
    before + 40,
    `after ${after}ms should be exactly before ${before}ms plus the 40ms send`,
  );
});
