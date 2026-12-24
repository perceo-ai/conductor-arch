// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { Archductor } from "@/bridge/protocol";

const send = vi.fn();
vi.mock("@/bridge/client", () => ({ send }));

const { archductorsStore, isUnsupportedRequestError } = await import("./archductors");
const { bumpDaemonEpoch } = await import("./daemonEpoch");

function archductor(overrides: Partial<Archductor> = {}): Archductor {
  return {
    id: 1,
    thread_id: 40,
    name: "Release Captain",
    provider: "claude",
    workspace: "@archductors",
    targets: [],
    watch_paused: false,
    directory: "/tmp/archductors/1",
    created_at: "1766400000",
    updated_at: "1766400000",
    ...overrides,
  };
}

function deferred<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((r) => (resolve = r));
  return { promise, resolve };
}

beforeEach(() => {
  send.mockReset();
});

afterEach(() => {
  archductorsStore.reset();
});

describe("archductorsStore.refresh", () => {
  it("keeps the daemon's list as sent", async () => {
    send.mockResolvedValue({
      type: "archductors",
      archductors: [archductor({ id: 2, name: "B" }), archductor({ id: 1, name: "A" })],
    });
    await archductorsStore.refresh();
    expect(send).toHaveBeenCalledWith({ type: "list_archductors" });
    expect(archductorsStore.list().map((a) => a.name)).toEqual(["B", "A"]);
    expect(archductorsStore.loaded()).toBe(true);
    expect(archductorsStore.error()).toBeUndefined();
    expect(archductorsStore.byThread(40)?.id).toBe(2);
  });

  it("treats an old daemon's unknown-variant error as an empty list, silently", async () => {
    send.mockResolvedValue({
      type: "error",
      message: "invalid request: unknown variant `list_archductors`, expected one of `subscribe`, …",
    });
    await archductorsStore.refresh();
    expect(archductorsStore.list()).toEqual([]);
    expect(archductorsStore.error()).toBeUndefined();
    expect(archductorsStore.loaded()).toBe(true);
  });

  it("keeps the last good list when a later read fails", async () => {
    send.mockResolvedValueOnce({ type: "archductors", archductors: [archductor()] });
    await archductorsStore.refresh();
    send.mockResolvedValueOnce({ type: "error", message: "database is locked" });
    await archductorsStore.refresh();
    expect(archductorsStore.list()).toHaveLength(1);
    expect(archductorsStore.error()).toBe("database is locked");
  });

  it("drops an answer that lands after the daemon changed", async () => {
    const slow = deferred<unknown>();
    send.mockReturnValueOnce(slow.promise);
    const pending = archductorsStore.refresh();
    bumpDaemonEpoch();
    slow.resolve({ type: "archductors", archductors: [archductor({ name: "From the old daemon" })] });
    await pending;
    expect(archductorsStore.list()).toEqual([]);
    expect(archductorsStore.loaded()).toBe(false);
  });

  it("shares a read in flight and owes exactly one follow-up", async () => {
    const first = deferred<unknown>();
    send.mockReturnValueOnce(first.promise);
    send.mockResolvedValue({ type: "archductors", archductors: [archductor({ name: "Second read" })] });
    const a = archductorsStore.refresh();
    const b = archductorsStore.refresh();
    const c = archductorsStore.refresh();
    expect(send).toHaveBeenCalledTimes(1);
    first.resolve({ type: "archductors", archductors: [archductor({ name: "First read" })] });
    await Promise.all([a, b, c]);
    await vi.waitFor(() => expect(archductorsStore.list()[0]?.name).toBe("Second read"));
    expect(send).toHaveBeenCalledTimes(2);
  });

  it("clears the previous daemon's list on a daemon switch and re-reads", async () => {
    send.mockResolvedValueOnce({ type: "archductors", archductors: [archductor()] });
    await archductorsStore.refresh();
    const next = deferred<unknown>();
    send.mockReturnValueOnce(next.promise);
    archductorsStore.daemonChanged();
    expect(archductorsStore.list()).toEqual([]);
    next.resolve({ type: "archductors", archductors: [archductor({ id: 9, name: "Other machine" })] });
    await vi.waitFor(() => expect(archductorsStore.list().map((a) => a.id)).toEqual([9]));
  });
});

describe("archductorsStore mutations", () => {
  it("creates with only the fields given, and lists the result at once", async () => {
    const created = archductor({ id: 5, name: "Night Shift" });
    send.mockResolvedValue({ type: "archductor", archductor: created });
    const result = await archductorsStore.create({
      name: "  Night Shift ",
      provider: "codex",
      targets: [],
      message: "   ",
    });
    expect(send).toHaveBeenCalledWith({ type: "create_archductor", name: "Night Shift", provider: "codex" });
    expect(result.id).toBe(5);
    expect(archductorsStore.byId(5)?.name).toBe("Night Shift");
  });

  it("sends targets and the first message when given", async () => {
    send.mockResolvedValue({ type: "archductor", archductor: archductor() });
    await archductorsStore.create({
      name: "Captain",
      targets: [{ kind: "workspace", workspace: "berlin" }, { kind: "chat", thread_id: 12 }],
      message: "Keep the lanes moving.",
    });
    expect(send).toHaveBeenCalledWith({
      type: "create_archductor",
      name: "Captain",
      targets: [{ kind: "workspace", workspace: "berlin" }, { kind: "chat", thread_id: 12 }],
      message: "Keep the lanes moving.",
    });
  });

  it("replaces one entry in place on rename, retarget and pause", async () => {
    send.mockResolvedValueOnce({ type: "archductors", archductors: [archductor(), archductor({ id: 2, name: "Other" })] });
    await archductorsStore.refresh();
    send.mockResolvedValueOnce({ type: "archductor", archductor: archductor({ name: "Captain" }) });
    await archductorsStore.rename(1, "Captain");
    expect(send).toHaveBeenLastCalledWith({ type: "rename_archductor", id: 1, name: "Captain" });
    send.mockResolvedValueOnce({
      type: "archductor",
      archductor: archductor({ name: "Captain", targets: [{ kind: "workspace", workspace: "berlin" }] }),
    });
    await archductorsStore.setTargets(1, [{ kind: "workspace", workspace: "berlin" }]);
    send.mockResolvedValueOnce({ type: "archductor", archductor: archductor({ name: "Captain", watch_paused: true }) });
    await archductorsStore.setPaused(1, true);
    expect(send).toHaveBeenLastCalledWith({ type: "set_archductor_watch_paused", id: 1, paused: true });
    expect(archductorsStore.list().map((a) => [a.id, a.name, a.watch_paused])).toEqual([
      [1, "Captain", true],
      [2, "Other", false],
    ]);
  });

  it("removes on delete, and surfaces a daemon error as a thrown one", async () => {
    send.mockResolvedValueOnce({ type: "archductors", archductors: [archductor()] });
    await archductorsStore.refresh();
    send.mockResolvedValueOnce({ type: "error", message: "no Archductor with id 1" });
    await expect(archductorsStore.rename(1, "x")).rejects.toThrow("no Archductor with id 1");
    send.mockResolvedValueOnce({ type: "ack" });
    await archductorsStore.remove(1);
    expect(send).toHaveBeenLastCalledWith({ type: "delete_archductor", id: 1 });
    expect(archductorsStore.list()).toEqual([]);
  });
});

describe("isUnsupportedRequestError", () => {
  it("recognises serde's unknown variant, not ordinary failures", () => {
    expect(isUnsupportedRequestError("unknown variant `list_archductors`")).toBe(true);
    expect(isUnsupportedRequestError("database is locked")).toBe(false);
  });
});
