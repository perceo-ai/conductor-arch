import { describe, expect, it } from "vitest";
import { createSerialRefresh } from "./serialRefresh";

function deferred() {
  let resolve!: () => void;
  const promise = new Promise<void>((r) => (resolve = r));
  return { promise, resolve };
}

describe("createSerialRefresh", () => {
  it("runs at once when idle", async () => {
    let runs = 0;
    const refresh = createSerialRefresh(async () => {
      runs += 1;
    });
    refresh.request();
    await Promise.resolve();
    expect(runs).toBe(1);
  });

  it("collapses requests made mid-flight into one trailing run", async () => {
    const gates = [deferred(), deferred()];
    let runs = 0;
    const refresh = createSerialRefresh(() => gates[runs++].promise);

    refresh.request();
    refresh.request();
    refresh.request();
    refresh.request();
    expect(runs).toBe(1);
    expect(refresh.running()).toBe(true);

    gates[0].resolve();
    await new Promise((r) => setTimeout(r, 0));
    expect(runs).toBe(2);

    gates[1].resolve();
    await new Promise((r) => setTimeout(r, 0));
    expect(runs).toBe(2);
    expect(refresh.running()).toBe(false);
  });

  it("keeps going after a failed run", async () => {
    let runs = 0;
    const refresh = createSerialRefresh(async () => {
      runs += 1;
      if (runs === 1) throw new Error("git went away");
    });
    refresh.request();
    await new Promise((r) => setTimeout(r, 0));
    refresh.request();
    await new Promise((r) => setTimeout(r, 0));
    expect(runs).toBe(2);
    expect(refresh.running()).toBe(false);
  });
});
