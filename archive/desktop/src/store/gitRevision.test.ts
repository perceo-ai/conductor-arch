import { describe, expect, it } from "vitest";
import { createRoot, createSignal } from "solid-js";
import { gitRevisionStore, refreshOnGitChange } from "./gitRevision";

const tick = () => new Promise((r) => setTimeout(r, 0));

describe("refreshOnGitChange", () => {
  it("re-reads on a bump for its workspace only, not on mount or a workspace switch", async () => {
    let runs = 0;
    const [ws, setWs] = createSignal("alpha");
    const dispose = createRoot((dispose) => {
      refreshOnGitChange(ws, async () => {
        runs += 1;
      });
      return dispose;
    });
    await tick();
    expect(runs).toBe(0);

    gitRevisionStore.bump("beta");
    await tick();
    expect(runs).toBe(0);

    gitRevisionStore.bump("alpha");
    await tick();
    expect(runs).toBe(1);

    // The caller's resource is keyed on the workspace and re-reads by itself.
    setWs("beta");
    await tick();
    expect(runs).toBe(1);

    gitRevisionStore.bumpAll();
    await tick();
    expect(runs).toBe(2);
    dispose();
  });
});
