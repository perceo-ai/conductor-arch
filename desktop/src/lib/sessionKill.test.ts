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
    expect(sessionKillProblem(killed)).toBeNull();
    expect(sessionKillProblem({ ...killed, already_exited: true, processes: 0 })).toBeNull();
  });

  it("names the processes that outlived the kill", () => {
    expect(sessionKillProblem({ ...killed, survivors: [99, 100] })).toBe(
      "Session 7 stopped, but processes from it are still running: pid 99, 100.",
    );
    expect(sessionKillProblem({ ...killed, survivors: [99] })).toBe(
      "Session 7 stopped, but a process from it is still running: pid 99.",
    );
  });

  it("passes a daemon error through", () => {
    expect(sessionKillProblem({ type: "error", message: "unknown session 7" })).toBe(
      "Could not stop the session: unknown session 7",
    );
  });
});
