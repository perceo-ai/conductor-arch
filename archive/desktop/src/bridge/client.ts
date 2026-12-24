// Renderer-side wrapper around the preload bridge (window.archductor).
import type { ArchcarRequest, ArchcarResponse, ArchcarEvent } from "./protocol";
import type { WorkspaceOpenAppId } from "@/lib/workspaceOpenApps";

export interface GithubRepo {
  nameWithOwner: string;
  name: string;
  sshUrl: string;
  url: string;
  pushedAt: string;
  owner: string;
  avatarUrl: string;
}

export interface GithubWorkItem {
  kind: "issue" | "pr";
  number: number;
  title: string;
  updatedAt: string;
  author: string;
}

/** A newer version the app can move to. `install` means a restart applies it;
 *  `open` means this install form cannot self-update (see electron/updater.ts). */
export interface UpdateReady {
  version: string;
  mode: "install" | "open";
  releaseUrl?: string;
}

/** One saved daemon, as the renderer sees it — the token never leaves main. */
export interface ClientSummary {
  id: string;
  label: string;
  address: string;
}

/** A tailnet peer worth offering as a client. Mirrors electron/tailscale.ts. */
export interface TailscalePeer {
  host_name: string;
  dns_name: string;
  ip: string;
  os: string;
  archcar_listener: boolean;
  listener_port: number;
  tailscale_ssh: boolean;
  /** `ssh` connects with no token; `tcp` needs the server's token. */
  transport: "ssh" | "tcp";
  suggested_address: string;
  needs_token: boolean;
  /** A saved client already points at this peer. */
  saved: boolean;
}

export type ClientsResult =
  | {
      ok: true;
      activeId: string | null;
      clients: ClientSummary[];
      envAddress?: string | null;
      id?: string;
    }
  | { ok: false; error: string };

interface ArchductorApi {
  request<Res = unknown>(payload: unknown): Promise<Res>;
  requestLocal<Res = unknown>(payload: unknown): Promise<Res>;
  requestClient<Res = unknown>(clientId: string | null, payload: unknown): Promise<Res>;
  ensureEvents(): Promise<{ ok: boolean }>;
  onEvent(cb: (event: unknown) => void): () => void;
  onEventsReconnected?(cb: () => void): () => void;
  onWindowFocus(cb: (focused: boolean) => void): () => void;
  window: { minimize(): void; toggleMaximize(): void; close(): void };
  selectFolder(opts?: { title?: string; defaultPath?: string }): Promise<string | null>;
  listGithubRepos(): Promise<{ ok: true; repos: GithubRepo[] } | { ok: false; error: string }>;
  listGithubWork(opts: { rootPath: string }): Promise<
    { ok: true; items: GithubWorkItem[] } | { ok: false; error: string }
  >;
  pathExists(p: string): Promise<{ exists: boolean }>;
  clientsList(): Promise<ClientsResult>;
  clientsAdd(opts: { label?: string; address: string; token?: string }): Promise<ClientsResult>;
  clientsDiscoverTailscale(): Promise<{ ok: true; peers: TailscalePeer[] } | { ok: false; error: string }>;
  clientsActivate(id: string | null): Promise<ClientsResult>;
  clientsRemove(id: string): Promise<ClientsResult>;
  clientsRename(opts: { id: string; label: string }): Promise<ClientsResult>;
  listWorkspaceFiles(opts: { rootPath: string; cap?: number }): Promise<
    { ok: true; files: string[] } | { ok: false; error: string }
  >;
  repoAvatar(opts: { rootPath: string; remoteName?: string }): Promise<
    { ok: true; avatarUrl: string } | { ok: false; error: string }
  >;
  openExternal(target: string): Promise<{ ok: boolean; error?: string }>;
  fileAccessOpenSettings(): Promise<{ ok: boolean; error?: string }>;
  fileAccessRevealDaemon(): Promise<{ ok: boolean; error?: string }>;
  fileAccessRestartDaemon(): Promise<{ ok: boolean; error?: string }>;
  openWorkspaceApp(opts: { rootPath: string; appId: WorkspaceOpenAppId }): Promise<{ ok: boolean; error?: string }>;
  notify(opts: { id: string; title: string; body: string }): Promise<{ ok: boolean; error?: string }>;
  doNotDisturb?(): Promise<boolean>;
  checkForUpdates(): Promise<
    | { ok: true; currentVersion: string; latestVersion?: string; updateAvailable: boolean; releaseUrl?: string }
    | { ok: false; currentVersion: string; error: string }
  >;
  updateState(): Promise<UpdateReady | null>;
  installUpdate(): Promise<{ ok: boolean; error?: string }>;
  onUpdateReady(cb: (ready: UpdateReady) => void): () => void;
  /**
   * Opens the pairing QR in its own isolated window and reports the address it
   * encodes. The code itself never enters this process: it is the daemon token
   * in a form a camera can read.
   */
  pairingQr(): Promise<{ ok: true; address: string } | { ok: false; error: string }>;
  remoteGet(): Promise<
    | { ok: true; address: string | null; source: "environment" | "profile" | null }
    | { ok: false; error: string }
  >;
  remoteSet(config: {
    address: string;
    token: string;
  }): Promise<{ ok: true; address: string } | { ok: false; error: string }>;
  remoteClear(): Promise<{ ok: boolean; error?: string }>;
}

/** Remote-daemon connection helpers (server-hosted execution). */
export const remoteDaemon = {
  get: () => api().remoteGet(),
  set: (config: { address: string; token: string }) => api().remoteSet(config),
  clear: () => api().remoteClear(),
};

/** Saved daemons this machine can switch between. Tokens stay in main. */
export const clients = {
  list: () => api().clientsList(),
  add: (opts: { label?: string; address: string; token?: string }) => api().clientsAdd(opts),
  discoverTailscale: () => api().clientsDiscoverTailscale(),
  activate: (id: string | null) => api().clientsActivate(id),
  remove: (id: string) => api().clientsRemove(id),
  rename: (opts: { id: string; label: string }) => api().clientsRename(opts),
};

declare global {
  interface Window {
    archductor: ArchductorApi;
  }
}

const api = () => window.archductor;

/** Typed request to archcar. */
export function send<R extends ArchcarResponse = ArchcarResponse>(
  req: ArchcarRequest,
): Promise<R> {
  return api().request<R>(req);
}

/**
 * Typed request to *this machine's* archcar, even while a remote is selected.
 *
 * Only for cross-daemon work: importing a workspace reads from the remote and
 * writes here, and `send` would put the copy back on the machine it came from.
 */
export function sendLocal<R extends ArchcarResponse = ArchcarResponse>(
  req: ArchcarRequest,
): Promise<R> {
  return api().requestLocal<R>(req);
}

/**
 * Which daemon the app is pointed at, as three cases rather than a nullable
 * client id.
 *
 * A nullable id cannot tell "this machine" apart from a daemon pinned by
 * `ARCHDUCTOR_ARCHCAR_REMOTE`: both have no client id, but the second is not
 * local. Collapsing them sent a transfer's source calls to this machine's own
 * socket while the sidebar showed — and labelled — the environment's daemon.
 */
export type SelectedDaemon =
  | { kind: "client"; clientId: string }
  | { kind: "env" }
  | { kind: "local" };

/**
 * Typed request to a specific daemon, pinned for the length of a multi-step
 * operation so a switch part-way cannot redirect the rest of it.
 *
 * The environment case follows `request`, which resolves that pin per
 * connection. That is still stable: an environment variable cannot change while
 * the app runs, and the switcher is disabled while it is set — so this is both
 * pinned and the daemon the sidebar is showing.
 */
export function sendToDaemon<R extends ArchcarResponse = ArchcarResponse>(
  daemon: SelectedDaemon,
  req: ArchcarRequest,
): Promise<R> {
  switch (daemon.kind) {
    case "client":
      return api().requestClient<R>(daemon.clientId, req);
    case "local":
      return api().requestClient<R>(null, req);
    case "env":
      return api().request<R>(req);
  }
}

/**
 * Typed request to one *named* saved daemon; `null` is this machine.
 *
 * `sendLocal` is the two-endpoint case — read there, write here — which is all
 * copying a workspace ever needed. Transferring one names both ends and
 * neither has to be this machine, so the destination is a client id.
 */
export function sendToClient<R extends ArchcarResponse = ArchcarResponse>(
  clientId: string | null,
  req: ArchcarRequest,
): Promise<R> {
  return api().requestClient<R>(clientId, req);
}

/** Ensure the event stream is running and route events to a handler. */
export async function connectEvents(onEvent: (event: ArchcarEvent) => void): Promise<() => void> {
  const off = api().onEvent((e) => onEvent(e as ArchcarEvent));
  try {
    await api().ensureEvents();
  } catch (err) {
    // Don't leak the listener when startup fails; a retry re-registers cleanly.
    off();
    throw err;
  }
  return off;
}

/**
 * Subscribe to "the event stream dropped and came back".
 *
 * Optional on the bridge so a renderer running against an older preload (or a
 * test stub) still starts; it then simply never fires.
 */
export const onEventsReconnected = (cb: () => void): (() => void) =>
  api().onEventsReconnected?.(cb) ?? (() => {});

export const onWindowFocus = (cb: (focused: boolean) => void) => api().onWindowFocus(cb);
export const windowControls = () => api().window;

/** Open a native folder picker; resolves to the chosen path or null if cancelled. */
export const selectFolder = (opts?: { title?: string; defaultPath?: string }) => api().selectFolder(opts);

/** List the signed-in user's GitHub repos via gh. */
export const listGithubRepos = () => api().listGithubRepos();

/** List open GitHub issues + PRs for a repo via gh. */
export const listGithubWork = (opts: { rootPath: string }) => api().listGithubWork(opts);

/** Check whether a filesystem path currently exists. */
export const pathExists = (p: string) => api().pathExists(p);

/** Fast local file list for the workspace browser. */
export const listWorkspaceFiles = (opts: { rootPath: string; cap?: number }) =>
  api().listWorkspaceFiles(opts);

/** Resolve a local repo's owner avatar URL from its git remote. */
export const repoAvatar = (opts: { rootPath: string; remoteName?: string }) =>
  api().repoAvatar(opts);

/** Open a URL in the browser or a filesystem path in the OS default app. */
export const openExternal = (target: string) => api().openExternal(target);

/** The three things a user can do about a macOS file-access denial. */
export const fileAccess = {
  openSettings: () => api().fileAccessOpenSettings(),
  revealDaemon: () => api().fileAccessRevealDaemon(),
  restartDaemon: () => api().fileAccessRestartDaemon(),
};

/** Open a workspace in a registered local editor app. */
export const openWorkspaceApp = (opts: { rootPath: string; appId: WorkspaceOpenAppId }) =>
  api().openWorkspaceApp(opts);

/** Show a native desktop notification from the Electron main process. */
export const notify = (opts: { id: string; title: string; body: string }) => api().notify(opts);

/** Whether the OS reports do-not-disturb. False where the platform does not
 *  expose it, and on any failure: a missed silence beats a lost ding. */
export const doNotDisturb = async (): Promise<boolean> => {
  try {
    return (await api().doNotDisturb?.()) === true;
  } catch {
    return false;
  }
};

/** Check GitHub releases for a newer packaged Archductor build. */
export const checkForUpdates = () => api().checkForUpdates();

/** A version this build can move to, if the main process already found one. */
export const updateState = () => api().updateState();

/** Restart into the downloaded update, or open the download page. */
export const installUpdate = () => api().installUpdate();

/** Subscribe to "a new version is ready". Returns an unsubscribe fn. */
export const onUpdateReady = (cb: (ready: UpdateReady) => void) => api().onUpdateReady(cb);
