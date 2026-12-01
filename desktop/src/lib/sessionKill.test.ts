import { describe, expect, it } from "vitest";
import { sessionKillProblem } from "./sessionKill";

const killed = {
  type: "session_killed" as const,
  session_id: 7,
  pid: 4242,
  processes: 3,
  forced: false,
  survivors: [] as number[],
  already_exited: false,
};

describe("sessionKillProblem", () => {
  it("is quiet when the whole tree stopped or was already gone", () => {
    expect(sessionKillProblem(killed, 7)).toBeNull();
    expect(sessionKillProblem({ ...killed, already_exited: true, processes: 0 }, 7)).toBeNull();
  });

  it("names the processes that outlived the kill", () => {
    expect(sessionKillProblem({ ...killed, survivors: [99, 100] }, 7)).toBe(
      "Session 7 stopped, but processes from it are still running: pid 99, 100.",
    );
    expect(sessionKillProblem({ ...killed, survivors: [99] }, 7)).toBe(
      "Session 7 stopped, but a process from it is still running: pid 99.",
    );
  });

  it("passes a daemon error through", () => {
    expect(sessionKillProblem({ type: "error", message: "unknown session 7" }, 7)).toBe(
      "Could not stop the session: unknown session 7",
    );
  });

  // qa B1 / Greptile 10:47Z P2: an unconfirmed stop must never read as a
  // clean one. `TerminalDock.closeTerm` consults only this function, so each
  // of these must be non-null or the terminal tab vanishes on a merely-
  // queued stop.
  it("flags a bare ack from an older daemon as unconfirmed, not clean", () => {
    expect(sessionKillProblem({ type: "ack" }, 7)).not.toBeNull();
  });

  it("flags an unexpected reply shape as unconfirmed, not clean", () => {
    const wrong = {
      type: "session_status" as const,
      session_id: 7,
      status: "running",
      runtime_state: "idle",
      ready: true,
    };
    expect(sessionKillProblem(wrong, 7)).not.toBeNull();
  });

  it("flags a session_killed naming a different session as unconfirmed for this one", () => {
    expect(sessionKillProblem({ ...killed, session_id: 999 }, 7)).not.toBeNull();
  });
});
