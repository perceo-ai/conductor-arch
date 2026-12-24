// Archductors: manager chats that belong to no workspace. Mirrors
// crates/core/src/archductors.rs (`Archductor`, `ArchductorTarget`,
// `ArchductorTargetSpec`).

/** What one Archductor watches, as the daemon reports it. */
export type ArchductorTarget =
  /** Every chat in a workspace, including chats started later. */
  | { kind: "workspace"; workspace: string }
  /** One chat. */
  | { kind: "chat"; workspace: string; thread_id: number; title?: string | null }
  /** A kind a newer daemon added; shown as best we can, never dropped. */
  | { kind: string; workspace?: string; thread_id?: number; title?: string | null };

/** A target as a client names it: a chat by id alone, its workspace is looked up. */
export type ArchductorTargetSpec =
  | { kind: "workspace"; workspace: string }
  | { kind: "chat"; thread_id: number };

export interface Archductor {
  id: number;
  /** The Archductor's chat. One Archductor is exactly one chat. */
  thread_id: number;
  /** The chat's title. */
  name: string;
  provider: string;
  /**
   * The hidden home workspace the chat lives in. Pass it wherever a chat RPC
   * asks for a workspace; it is not in the workspace inventory.
   */
  workspace: string;
  targets: ArchductorTarget[];
  /** Nothing is queued into the chat when targets change state. */
  watch_paused: boolean;
  /** The folder the agent runs in, holding its instruction files. */
  directory: string;
  /** Epoch seconds, as a string. */
  created_at: string;
  updated_at: string;
}
