import { contextBridge, ipcRenderer } from "electron";

// Typed, isolated bridge exposed to the renderer as window.archductor.
// The renderer never touches the socket or Node APIs directly.

/** Mirrors `UpdateReady` in updater.ts — duplicated rather than imported so
 *  the preload bundle stays free of main-process code. */
export interface UpdateReady {
  version: string;
  mode: "install" | "open";
  releaseUrl?: string;
}

/** One saved daemon, as the renderer sees it — no token. */
/** Mirrors `TailscalePeer` in electron/tailscale.ts. */
export interface TailscalePeer {
  host_name: string;
  dns_name: string;
  ip: string;
  os: string;
  archcar_listener: boolean;
  listener_port: number;
  tailscale_ssh: boolean;
  transport: "ssh" | "tcp";
  suggested_address: string;
  needs_token: boolean;
  saved: boolean;
}

export interface ClientSummary {
  id: string;
  label: string;
  address: string;
}

/** Every clients:* handler answers with the whole list so the UI stays in sync. */
export type ClientsResult =
  | {
      ok: true;
      activeId: string | null;
      clients: ClientSummary[];
      /** Set when ARCHDUCTOR_ARCHCAR_REMOTE overrides the saved selection. */
      envAddress?: string | null;
      id?: string;
    }
  | { ok: false; error: string };

const api = {
  /** Send a request to archcar; resolves with the ArchcarResponse payload. */
  request: async <Res = unknown>(payload: unknown): Promise<Res> => {
    const res = (await ipcRenderer.invoke("archcar:request", payload)) as
      | { ok: true; value: Res }
      | { ok: false; error: string };
    if (!res.ok) throw new Error(res.error);
    return res.value;
  },

  /**
   * Send a request to *this machine's* archcar, even while a remote client is
   * selected. Only for cross-daemon work like importing a remote workspace.
   */
  requestLocal: async <Res = unknown>(payload: unknown): Promise<Res> => {
    const res = (await ipcRenderer.invoke("archcar:request-local", payload)) as
      | { ok: true; value: Res }
      | { ok: false; error: string };
    if (!res.ok) throw new Error(res.error);
    return res.value;
  },

  /**
   * Send a request to one named saved client (`null` for this machine). Only
   * for cross-daemon work where both ends are named, like transferring a
   * workspace between two remote daemons.
   */
  requestClient: async <Res = unknown>(clientId: string | null, payload: unknown): Promise<Res> => {
    const res = (await ipcRenderer.invoke("archcar:request-client", { clientId, payload })) as
      | { ok: true; value: Res }
      | { ok: false; error: string };
    if (!res.ok) throw new Error(res.error);
    return res.value;
  },

  /** Ensure the event subscription is running. Idempotent. */
  ensureEvents: (): Promise<{ ok: boolean }> => ipcRenderer.invoke("archcar:subscribe"),

  /** Open System Settings at Full Disk Access. macOS has no programmatic ask. */
  fileAccessOpenSettings: (): Promise<{ ok: boolean; error?: string }> =>
    ipcRenderer.invoke("file-access:open-settings"),
  /** Reveal the archcar binary so it can be dragged into the pane. */
  fileAccessRevealDaemon: (): Promise<{ ok: boolean; error?: string }> =>
    ipcRenderer.invoke("file-access:reveal-daemon"),
  /** Restart the daemon so it picks up a grant just made. */
  fileAccessRestartDaemon: (): Promise<{ ok: boolean; error?: string }> =>
    ipcRenderer.invoke("file-access:restart-daemon"),

  /** Open a native folder picker; resolves to the chosen path or null if cancelled. */
  selectFolder: (opts?: { title?: string; defaultPath?: string }): Promise<string | null> =>
    ipcRenderer.invoke("dialog:select-folder", opts),

  /** List the signed-in user's GitHub repos via the gh CLI. */
  listGithubRepos: (): Promise<
    | { ok: true; repos: { nameWithOwner: string; name: string; sshUrl: string; url: string; pushedAt: string; owner: string; avatarUrl: string }[] }
    | { ok: false; error: string }
  > => ipcRenderer.invoke("gh:list-repos"),

  /** List open GitHub issues + PRs for a repo via the gh CLI. */
  listGithubWork: (opts: { rootPath: string }): Promise<
    | { ok: true; items: { kind: "issue" | "pr"; number: number; title: string; updatedAt: string; author: string }[] }
    | { ok: false; error: string }
  > => ipcRenderer.invoke("gh:list-work", opts),

  /** Check whether a filesystem path currently exists. */
  pathExists: (p: string): Promise<{ exists: boolean }> =>
    ipcRenderer.invoke("fs:path-exists", p),

  /** Fast local file list for the workspace browser; avoids the daemon queue. */
  listWorkspaceFiles: (opts: { rootPath: string; cap?: number }): Promise<
    { ok: true; files: string[] } | { ok: false; error: string }
  > => ipcRenderer.invoke("fs:list-workspace-files", opts),

  /** Resolve a local repo's owner avatar URL from its git remote. */
  repoAvatar: (opts: { rootPath: string; remoteName?: string }): Promise<
    { ok: true; avatarUrl: string } | { ok: false; error: string }
  > => ipcRenderer.invoke("gh:repo-avatar", opts),

  /** Register a listener for the archcar event stream. Returns an unsubscribe fn. */
  onEvent: (cb: (event: unknown) => void): (() => void) => {
    const handler = (_e: unknown, event: unknown) => cb(event);
    ipcRenderer.on("archcar:event", handler);
    return () => ipcRenderer.off("archcar:event", handler);
  },

  /**
   * The event stream dropped and came back.
   *
   * Events are notifications, not payloads: whatever happened while the stream
   * was down has no replay, so a reconnect is the renderer's cue to re-read
   * the state it cares about rather than sit on what it last heard.
   */
  onEventsReconnected: (cb: () => void): (() => void) => {
    const handler = () => cb();
    ipcRenderer.on("archcar:events-reconnected", handler);
    return () => ipcRenderer.off("archcar:events-reconnected", handler);
  },

  /** Window focus changes (for foreground-gated sampling parity with gtk-app). */
  onWindowFocus: (cb: (focused: boolean) => void): (() => void) => {
    const handler = (_e: unknown, focused: boolean) => cb(focused);
    ipcRenderer.on("window:focus", handler);
    return () => ipcRenderer.off("window:focus", handler);
  },

  /** Open a URL in the browser or a path in the OS default app. */
  openExternal: (target: string): Promise<{ ok: boolean; error?: string }> =>
    ipcRenderer.invoke("shell:open-external", target),

  /** Open a workspace in a registered local editor app. */
  openWorkspaceApp: (opts: { rootPath: string; appId: "cursor" | "vscode" }): Promise<{ ok: boolean; error?: string }> =>
    ipcRenderer.invoke("shell:open-workspace-app", opts),

  /** Show a native OS notification from the main process. */
  notify: (opts: { id: string; title: string; body: string }): Promise<{ ok: boolean; error?: string }> =>
    ipcRenderer.invoke("app:notify", opts),

  /** Whether the OS is in do-not-disturb, where the platform exposes it. */
  doNotDisturb: (): Promise<boolean> => ipcRenderer.invoke("app:do-not-disturb"),

  /**
   * Shows a pairing QR for the iOS app in its own isolated window.
   *
   * The code encodes the daemon token, so neither it nor the rendered SVG is
   * returned here — a renderer that could read the markup could decode the
   * credential. Only the address comes back.
   */
  pairingQr: (): Promise<
    { ok: true; address: string } | { ok: false; error: string }
  > => ipcRenderer.invoke("pairing:qr"),

  /** Current remote-daemon connection (address only; the token stays in main). */
  remoteGet: (): Promise<
    { ok: true; address: string | null; source: "environment" | "profile" | null } | { ok: false; error: string }
  > => ipcRenderer.invoke("archcar:remote-get"),

  /** Point the app (and this machine's CLI) at a server-hosted daemon. */
  remoteSet: (config: { address: string; token: string }): Promise<
    { ok: true; address: string } | { ok: false; error: string }
  > => ipcRenderer.invoke("archcar:remote-set", config),

  /** Clear the remote profile and go back to the local daemon. */
  remoteClear: (): Promise<{ ok: boolean; error?: string }> =>
    ipcRenderer.invoke("archcar:remote-clear"),

  /** Saved daemons this machine can switch between (never includes tokens). */
  clientsList: (): Promise<ClientsResult> => ipcRenderer.invoke("clients:list"),

  /** Save a daemon and switch to it; verifies before committing the switch. */
  clientsAdd: (opts: { label?: string; address: string; token?: string }): Promise<ClientsResult> =>
    ipcRenderer.invoke("clients:add", opts),

  /** Archductor daemons on this machine's tailnet, for the switcher to suggest. */
  clientsDiscoverTailscale: (): Promise<
    { ok: true; peers: TailscalePeer[] } | { ok: false; error: string }
  > => ipcRenderer.invoke("clients:discover-tailscale"),

  /** Switch to a saved client, or to this machine with null. */
  clientsActivate: (id: string | null): Promise<ClientsResult> =>
    ipcRenderer.invoke("clients:activate", id),

  /** Forget a saved client. */
  clientsRemove: (id: string): Promise<ClientsResult> => ipcRenderer.invoke("clients:remove", id),

  /** Rename a saved client. */
  clientsRename: (opts: { id: string; label: string }): Promise<ClientsResult> =>
    ipcRenderer.invoke("clients:rename", opts),

  /** Check the latest published GitHub release; install remains manual. */
  checkForUpdates: (): Promise<
    | { ok: true; currentVersion: string; latestVersion?: string; updateAvailable: boolean; releaseUrl?: string }
    | { ok: false; currentVersion: string; error: string }
  > => ipcRenderer.invoke("app:check-for-updates"),

  /** The version this build can move to, if a check already found one. Polled
   *  once at startup because the check can land before the renderer mounts. */
  updateState: (): Promise<UpdateReady | null> => ipcRenderer.invoke("app:update-state"),

  /** Apply a downloaded update (restarts), or open the download page on the
   *  platforms that cannot self-install. */
  installUpdate: (): Promise<{ ok: boolean; error?: string }> =>
    ipcRenderer.invoke("app:install-update"),

  /** Register a listener for "a new version is ready". Returns an unsubscribe fn. */
  onUpdateReady: (cb: (ready: UpdateReady) => void): (() => void) => {
    const handler = (_e: unknown, ready: UpdateReady) => cb(ready);
    ipcRenderer.on("app:update-ready", handler);
    return () => ipcRenderer.off("app:update-ready", handler);
  },

  window: {
    minimize: () => ipcRenderer.send("window:minimize"),
    toggleMaximize: () => ipcRenderer.send("window:toggle-maximize"),
    close: () => ipcRenderer.send("window:close"),
  },

  /** Forward a structured renderer log entry to the main-process logfile. */
  log: (entry: { ts: number; category: string; message: string; data?: unknown }) =>
    ipcRenderer.send("app:log", entry),
};

contextBridge.exposeInMainWorld("archductor", api);

export type ArchductorApi = typeof api;
