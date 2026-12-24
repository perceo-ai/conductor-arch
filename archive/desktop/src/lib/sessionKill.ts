import type { ArchcarResponse } from "@/bridge/protocol";

/**
 * What to tell the user when a `kill_session` for `sessionId` did not
 * confirm a clean stop, or null when it did. The daemon answers only once
 * the exit is recorded, so anything other than a `session_killed` naming
 * this exact session is an unconfirmed stop: a daemon error, a bare
 * acknowledgment from an older daemon, a reply to something else entirely,
 * or — just as unconfirmed for this call — a `session_killed` for a
 * different session. Survivors are processes from the tree that outlived
 * SIGKILL.
 */
export function sessionKillProblem(res: ArchcarResponse, sessionId: number): string | null {
  if (res.type === "error") return `Could not stop the session: ${res.message}`;
  if (res.type !== "session_killed" || res.session_id !== sessionId) {
    return "Could not stop the session: unexpected response.";
  }
  if (res.survivors.length > 0) {
    const pids = res.survivors.join(", ");
    return `Session ${res.session_id} stopped, but ${res.survivors.length === 1 ? "a process" : "processes"} from it ${res.survivors.length === 1 ? "is" : "are"} still running: pid ${pids}.`;
  }
  return null;
}
