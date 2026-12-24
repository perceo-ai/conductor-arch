import { describe, expect, it } from "vitest";
import { changesBadge, changesCountStore } from "./changesCount";

describe("changesBadge", () => {
  it("shows what the open panel lists, even when the daemon count differs", () => {
    // The reported bug: daemon said 1, the panel listed nothing.
    expect(changesBadge(0, 1)).toBe("");
    expect(changesBadge(3, 1)).toBe("3");
  });

  it("falls back to the daemon count while no panel is open", () => {
    expect(changesBadge(undefined, 2)).toBe("2");
    expect(changesBadge(undefined, 0)).toBe("");
  });
});

describe("changesCountStore", () => {
  it("forgets a workspace's count when its panel withdraws", () => {
    changesCountStore.report("demo", 4);
    expect(changesCountStore.listed("demo")).toBe(4);
    changesCountStore.withdraw("demo");
    expect(changesCountStore.listed("demo")).toBeUndefined();
  });
});
