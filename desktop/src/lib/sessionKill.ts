import type { ArchcarResponse } from "@/bridge/protocol";

/**
 * What to tell the user when a `kill_session` did not fully land, or null when
 * it did. The daemon answers only once the exit is recorded, so an error here
 * means the session may still be running, and survivors are processes from its
 * tree that outlived SIGKILL.
 */
export function sessionKillProblem(res: ArchcarResponse): string | null {
  if (res.type === "error") return `Could not stop the session: ${res.message}`;
  if (res.type === "session_killed" && res.survivors.length > 0) {
    const pids = res.survivors.join(", ");
    return `Session ${res.session_id} stopped, but ${res.survivors.length === 1 ? "a process" : "processes"} from it ${res.survivors.length === 1 ? "is" : "are"} still running: pid ${pids}.`;
  }
  return null;
}
