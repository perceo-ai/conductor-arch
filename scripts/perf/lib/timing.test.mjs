// node --test scripts/perf/lib/timing.test.mjs
//
// Pins the two bench clocks Greptile flagged on #486 (fixed in 3612108e9e).
// Each test also runs the pre-fix algorithm, kept here only as a reference,
// under the same mocks, so the file shows the before and after numbers.

import { test } from "node:test";
import assert from "node:assert/strict";
import { IDLE_MS, now, pollUntil, sleep, timeBurst } from "./timing.mjs";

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
async function pollUntilBeforeFix({ seen, limitMs, readScreen, onChangeSubscribe }) {
  const started = now();
  for (;;) {
    if (seen(await readScreen())) return;
    if (now() - started > limitMs) throw new Error("the screen never showed it");
    await Promise.race([onChangeSubscribe(), sleep(IDLE_MS)]);
  }
}

test("a change announced during a read is read at once, not waited for", async () => {
  const fixed = screenThatChangesMidRead();
  let started = now();
  await pollUntil(fixed);
  const after = now() - started;

  const old = screenThatChangesMidRead();
  started = now();
  await pollUntilBeforeFix(old);
  const before = now() - started;

  console.log(`missed change: before ${before.toFixed(1)}ms, after ${after.toFixed(1)}ms`);
  assert.equal(fixed.reads(), 2);
  assert.ok(after < 150, `took ${after}ms, so it waited out the ${IDLE_MS}ms idle sleep`);
  assert.ok(before >= IDLE_MS, `the pre-fix reference took only ${before}ms`);
});

test("a burst is timed from before the input is sent", async () => {
  const send = () => sleep(40);
  const untilDone = () => sleep(20);

  const { elapsed: after } = await timeBurst({ send, untilDone });

  // Before 3612108e9e the clock started inside `until`, once `send` had returned.
  await send();
  const oldStarted = now();
  await untilDone();
  const before = now() - oldStarted;

  console.log(`burst: before ${before.toFixed(1)}ms, after ${after.toFixed(1)}ms`);
  assert.ok(after >= 55, `took ${after}ms, so input delivery was left out`);
  assert.ok(after >= before + 30, `after ${after}ms is not before ${before}ms plus the send`);
});
