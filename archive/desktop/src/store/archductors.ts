import { createSignal } from "solid-js";
import { send } from "@/bridge/client";
import type { Archductor, ArchductorTargetSpec, ArchcarResponse } from "@/bridge/protocol";
import { daemonChangedSince, daemonEpoch } from "./daemonEpoch";

// Archductors: manager chats that belong to no workspace. The list is small
// and cheap to read (one SQLite query on the daemon), so it is simply re-read
// whenever the daemon says it changed (`archductors_changed`), on startup, on
// reconnect, and on a daemon switch. A request in flight when another refresh
// is asked for earns exactly one follow-up, never an overlap.

const [list, setList] = createSignal<Archductor[]>([]);
// True once any read for the current daemon has come back (even a failed one).
const [loaded, setLoaded] = createSignal(false);
const [error, setError] = createSignal<string>();

let inFlight: Promise<void> | undefined;
let rerun = false;

/**
 * An older daemon has no `list_archductors` and answers with serde's
 * "unknown variant" error. That is "this daemon has no Archductors", not a
 * failure worth showing.
 */
export function isUnsupportedRequestError(message: string): boolean {
  return /unknown variant|unknown request|unsupported/i.test(message);
}

async function fetchList(): Promise<void> {
  const epoch = daemonEpoch();
  try {
    const response = await send({ type: "list_archductors" });
    if (daemonChangedSince(epoch)) return;
    setLoaded(true);
    if (response.type === "archductors") {
      setList(response.archductors);
      setError(undefined);
    } else if (response.type === "error") {
      if (isUnsupportedRequestError(response.message)) {
        setList([]);
        setError(undefined);
      } else {
        // Keep the last good list on screen; only the error is added.
        setError(response.message);
      }
    } else {
      setError(`unexpected response: ${response.type}`);
    }
  } catch (err) {
    if (daemonChangedSince(epoch)) return;
    setLoaded(true);
    setError(err instanceof Error ? err.message : String(err));
  }
}

function run(): Promise<void> {
  if (inFlight) {
    rerun = true;
    return inFlight;
  }
  const request: Promise<void> = fetchList().finally(() => {
    // A daemon switch may have replaced this request with a fresh one.
    if (inFlight !== request) return;
    inFlight = undefined;
    if (rerun) {
      rerun = false;
      void run();
    }
  });
  inFlight = request;
  return request;
}

/** The one Archductor an RPC answered with, or a thrown error. */
function expectArchductor(response: ArchcarResponse): Archductor {
  if (response.type === "archductor") return response.archductor;
  if (response.type === "error") throw new Error(response.message);
  throw new Error(`unexpected response: ${response.type}`);
}

/** Put the daemon's fresh copy of one Archductor in the list, in place. */
function upsert(archductor: Archductor): void {
  setList((current) => {
    const index = current.findIndex((entry) => entry.id === archductor.id);
    if (index < 0) return [...current, archductor];
    const next = current.slice();
    next[index] = archductor;
    return next;
  });
}

export interface CreateArchductorInput {
  name: string;
  provider?: string;
  targets?: ArchductorTargetSpec[];
  /** First message: queued into its chat, starts the agent. */
  message?: string;
}

export const archductorsStore = {
  list,
  loaded,
  error,

  byId(id: number | null | undefined): Archductor | undefined {
    if (id == null) return undefined;
    return list().find((entry) => entry.id === id);
  },

  byThread(threadId: number): Archductor | undefined {
    return list().find((entry) => entry.thread_id === threadId);
  },

  /** Re-read the list, sharing a request already in flight. */
  refresh(): Promise<void> {
    return run();
  },

  async create(input: CreateArchductorInput): Promise<Archductor> {
    const message = input.message?.trim();
    const created = expectArchductor(
      await send({
        type: "create_archductor",
        name: input.name.trim(),
        ...(input.provider ? { provider: input.provider } : {}),
        ...(input.targets && input.targets.length > 0 ? { targets: input.targets } : {}),
        ...(message ? { message } : {}),
      }),
    );
    upsert(created);
    return created;
  },

  async rename(id: number, name: string): Promise<Archductor> {
    const renamed = expectArchductor(await send({ type: "rename_archductor", id, name: name.trim() }));
    upsert(renamed);
    return renamed;
  },

  async remove(id: number): Promise<void> {
    const response = await send({ type: "delete_archductor", id });
    if (response.type === "error") throw new Error(response.message);
    setList((current) => current.filter((entry) => entry.id !== id));
  },

  async setTargets(id: number, targets: ArchductorTargetSpec[]): Promise<Archductor> {
    const updated = expectArchductor(await send({ type: "set_archductor_targets", id, targets }));
    upsert(updated);
    return updated;
  },

  async setPaused(id: number, paused: boolean): Promise<Archductor> {
    const updated = expectArchductor(await send({ type: "set_archductor_watch_paused", id, paused }));
    upsert(updated);
    return updated;
  },

  /** The active daemon changed: the previous machine's Archductors are not this one's. */
  daemonChanged(): void {
    setList([]);
    setError(undefined);
    setLoaded(false);
    // A read still in flight belongs to the old daemon; the epoch drops its
    // answer, so start a fresh one rather than riding along with it.
    inFlight = undefined;
    rerun = false;
    void run();
  },

  /** Test seam. */
  reset(): void {
    inFlight = undefined;
    rerun = false;
    setList([]);
    setLoaded(false);
    setError(undefined);
  },
};
