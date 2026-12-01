import { app, BrowserWindow, dialog, ipcMain, Notification, shell } from "electron";
import path from "node:path";
import os from "node:os";
import fs from "node:fs";
import { execFile, execFileSync, spawn } from "node:child_process";
import { promisify } from "node:util";
import { fileURLToPath } from "node:url";
import {
  ArchcarBridge,
  isSshAddress,
  loadClients,
  loadRemoteConfig,
  remoteHandlerBlock,
  saveClients,
  upsertClient,
} from "./archcar.js";
import { parseGithubRepos } from "./githubRepos.js";
import { discoverTailscalePeers } from "./tailscale.js";
import {
  buildPairingPayload,
  pairingWindowHtml,
  preferredPairingHost,
  renderPairingQr,
} from "./pairing.js";
import { resolveWindowIconPath } from "./icon.js";
import { externalNavigationUrl, isAppShellNavigation, isExternalOpenTarget } from "./externalNavigation.js";
import * as fileAccess from "./fileAccess.js";
import { doNotDisturbActive } from "./doNotDisturb.js";
// CommonJS package: the named export is not reachable through ESM interop.
import electronUpdater from "electron-updater";
import {
  checkLatestRelease,
  scheduleUpdateChecks,
  shouldFallBackToOpen,
  updateMode,
  type UpdateReady,
} from "./updater.js";

const { autoUpdater } = electronUpdater;

const execFileP = promisify(execFile);

/** Fallback download page for the platforms that cannot self-install. */
const RELEASES_PAGE_URL = "https://github.com/perceo-ai/conductor-arch/releases/latest";

// GUI apps launched from a desktop entry (not a terminal) inherit a minimal
// PATH that often omits gh/git — spawns then fail with ENOENT. Resolve the
// user's real login-shell PATH once and reuse it for every subprocess.
let cachedPath: string | null = null;
function shellPath(): string {
  if (cachedPath != null) return cachedPath;
  const extra = [
    "/usr/local/bin",
    "/usr/bin",
    "/bin",
    "/opt/homebrew/bin",
    "/home/linuxbrew/.linuxbrew/bin",
    path.join(os.homedir(), ".local/bin"),
    path.join(os.homedir(), "bin"),
  ];
  let base = process.env.PATH ?? "";
  try {
    const shell = process.env.SHELL || "/bin/sh";
    const out = execFileSync(shell, ["-lc", "printf %s \"$PATH\""], {
      encoding: "utf8",
      timeout: 3000,
    }).trim();
    if (out) base = out;
  } catch {
    // Fall back to the process PATH plus common install dirs.
  }
  cachedPath = [base, ...extra].filter(Boolean).join(":");
  return cachedPath;
}

/** Spawn env with a PATH that can actually find gh/git. */
function spawnEnv(): NodeJS.ProcessEnv {
  return { ...process.env, PATH: shellPath() };
}

function skipWorkspaceFilePath(relativePath: string): boolean {
  return relativePath
    .split(/[\\/]/)
    .some((part) => part === ".git" || part === "target" || part === "node_modules");
}

function listFilesRecursive(root: string, current: string, files: string[], cap: number): void {
  if (files.length >= cap) return;
  let entries: fs.Dirent[];
  try {
    entries = fs.readdirSync(current, { withFileTypes: true });
  } catch {
    return;
  }
  for (const entry of entries) {
    if (files.length >= cap) return;
    if (entry.name === ".git" || entry.name === "target" || entry.name === "node_modules") continue;
    if (entry.isSymbolicLink()) continue;
    const full = path.join(current, entry.name);
    if (entry.isDirectory()) {
      listFilesRecursive(root, full, files, cap);
      continue;
    }
    if (entry.isFile()) {
      const relative = path.relative(root, full);
      if (relative && !relative.startsWith("..") && !path.isAbsolute(relative)) files.push(relative);
    }
  }
}

async function listWorkspaceFilesLocal(rootPath: string, cap = 400): Promise<string[]> {
  const root = path.resolve(rootPath);
  if (cap <= 0) return [];
  try {
    const { stdout } = await execFileP(
      "git",
      ["-C", root, "ls-files", "-z", "--cached", "--others", "--exclude-standard"],
      { encoding: "utf8", env: spawnEnv(), timeout: 3000, maxBuffer: 1024 * 1024 },
    );
    return stdout
      .split("\0")
      .filter(Boolean)
      .filter((file) => !skipWorkspaceFilePath(file))
      .slice(0, cap)
      .sort();
  } catch {
    const files: string[] = [];
    listFilesRecursive(root, root, files, cap);
    return files.sort().slice(0, cap);
  }
}

const __dirname = path.dirname(fileURLToPath(import.meta.url));

// --- Persistent desktop logfile (parity with gtk-app logger.rs) -----------
// Every renderer action/state-change and every main-process IPC call is
// appended here so a bug report has the full trigger→state trail off-console.
function logDir(): string {
  const xdg = process.env.XDG_STATE_HOME;
  const base = xdg && xdg.trim().length > 0 ? xdg : path.join(os.homedir(), ".local/state");
  return path.join(base, "archductor");
}
const LOG_PATH = path.join(logDir(), "desktop.log");
let logStream: fs.WriteStream | null = null;
function logLine(category: string, message: string, data?: unknown): void {
  const iso = new Date().toISOString();
  let line = `${iso} [${category}] ${message}`;
  if (data !== undefined) {
    try {
      line += ` ${JSON.stringify(data)}`;
    } catch {
      line += ` ${String(data)}`;
    }
  }
  // eslint-disable-next-line no-console
  console.log(line);
  try {
    if (!logStream) {
      fs.mkdirSync(logDir(), { recursive: true });
      logStream = fs.createWriteStream(LOG_PATH, { flags: "a" });
      // A stream reports failures asynchronously, so the try/catch around its
      // creation cannot see them, and an unlistened 'error' is an uncaught
      // exception. Drop the stream and keep the console line.
      logStream.on("error", () => {
        logStream = null;
      });
    }
    logStream.write(line + "\n");
  } catch {
    // logging must never crash the app
  }
}

// --- Last-resort error handling -------------------------------------------
//
// With no `uncaughtException` listener, Electron's default handler shows the
// native "A JavaScript error occurred in the main process" dialog and, with no
// window up yet, exits — so a single unhandled async error anywhere in main
// (a spawn that cannot find its binary, a log stream that cannot be written, a
// socket that errors between listeners) is indistinguishable from the app
// being broken.
//
// None of those should take the app down: the window's whole job is to explain
// what is missing. Log and keep running; the renderer surfaces the failing RPC
// through its own error path.
process.on("uncaughtException", (err) => {
  logLine("error", `uncaught exception: ${err?.stack ?? String(err)}`);
});

process.on("unhandledRejection", (reason) => {
  const detail = reason instanceof Error ? (reason.stack ?? reason.message) : String(reason);
  logLine("error", `unhandled rejection: ${detail}`);
});

// On Linux the Chromium zygote fails to fork child processes on some
// kernel/sandbox combos (kernel 7.x + Electron 33), cascading into GPU and
// network-service launch failures and a black window. Skipping the zygote
// spawns children directly and keeps the sandbox intact. Must run before the
// app is ready. See gpu_process_host "GPU process isn't usable. Goodbye." loop.
if (process.platform === "linux") {
  app.commandLine.appendSwitch("no-zygote");
}

// Vite injects these in dev; undefined in a packaged build.
const DEV_SERVER_URL = process.env.VITE_DEV_SERVER_URL;

let win: BrowserWindow | null = null;
/// The isolated window that displays a pairing QR. It holds a live credential
/// on screen, so it is kept separate from the app's own renderer.
let pairingWindow: BrowserWindow | null = null;

// Send to the renderer only when the frame is alive. Window events (focus/blur)
// and async daemon events can fire while the render frame is being disposed
// (HMR full-reload, window close, dev electron restart); sending then throws
// "Render frame was disposed before WebFrameMain could be accessed".
function sendToRenderer(channel: string, ...args: unknown[]): void {
  if (!win || win.isDestroyed()) return;
  const wc = win.webContents;
  if (!wc || wc.isDestroyed() || wc.isCrashed()) return;
  wc.send(channel, ...args);
}
const bridge = new ArchcarBridge();

function createWindow() {
  const icon = resolveWindowIconPath({
    moduleDir: __dirname,
    resourcesPath: process.resourcesPath,
    platform: process.platform,
  });
  win = new BrowserWindow({
    width: 1280,
    height: 800,
    minWidth: 900,
    minHeight: 600,
    backgroundColor: "#191919",
    ...(icon ? { icon } : {}),
    // Frameless so we can render the GTK-style custom window chrome on Linux/Win.
    // macOS keeps native traffic lights via hiddenInset.
    frame: process.platform === "darwin",
    titleBarStyle: process.platform === "darwin" ? "hiddenInset" : "default",
    show: false,
    webPreferences: {
      preload: path.join(__dirname, "preload.mjs"),
      contextIsolation: true,
      nodeIntegration: false,
      // ESM preload (.mjs): Electron only loads ES-module preloads when the
      // renderer is unsandboxed. contextIsolation still fully isolates the
      // preload's context from page JS, and the preload only touches
      // contextBridge/ipcRenderer — no untrusted code runs here.
      sandbox: false,
      // Archductor's whole point is watching agents work while you do
      // something else, so the window is routinely hidden or behind another
      // app for long stretches. Chromium throttles a hidden renderer's timers
      // — to once a minute after five minutes out of sight — and the chat's
      // refresh coalescer is a timer, so the timeline quietly stopped updating
      // the longer the app was left in the background. The work it does while
      // hidden is bounded by the same coalescers that bound it in front.
      backgroundThrottling: false,
    },
  });

  win.once("ready-to-show", () => win?.show());

  // Links belong in the user's browser, never in the app shell. The renderer
  // intercepts anchor clicks itself; these two guards catch what it can't
  // (target="_blank", window.open, redirects) so a web page can never replace
  // the SPA or spawn a chrome-less Electron window.
  win.webContents.setWindowOpenHandler(({ url }) => {
    if (isExternalOpenTarget(url)) void shell.openExternal(url);
    return { action: "deny" };
  });
  const contents = win.webContents;
  win.webContents.on("will-navigate", (event, url) => {
    if (isAppShellNavigation(url, DEV_SERVER_URL ?? null, contents.getURL())) return;
    // Nothing else may replace the SPA — a file link in chat would otherwise
    // render the raw file in place of the app. Web links still reach the OS.
    event.preventDefault();
    const external = externalNavigationUrl(url, DEV_SERVER_URL ?? null);
    if (external) void shell.openExternal(external);
  });

  win.on("focus", () => sendToRenderer("window:focus", true));
  win.on("blur", () => sendToRenderer("window:focus", false));

  if (DEV_SERVER_URL) {
    win.loadURL(DEV_SERVER_URL);
    win.webContents.openDevTools({ mode: "detach" });
  } else {
    win.loadFile(path.join(__dirname, "../dist/index.html"));
  }
}

// --- IPC: renderer <-> archcar bridge -------------------------------------

// Renderer → persistent logfile.
ipcMain.on("app:log", (_evt, entry: { category: string; message: string; data?: unknown }) => {
  if (!entry || typeof entry.message !== "string") return;
  logLine(entry.category ?? "log", entry.message, entry.data);
});

function requestType(payload: unknown): string {
  return (payload as { type?: string })?.type ?? "unknown";
}

// One-shot request/response.
ipcMain.handle("archcar:request", async (_evt, payload: unknown) => {
  const type = requestType(payload);
  logLine("rpc", `request ${type}`);
  try {
    const res = await bridge.request(payload as never);
    logLine("rpc", `response ${type} → ${requestType(res)}`);
    return { ok: true, value: res };
  } catch (err) {
    logLine("error", `request ${type} failed: ${(err as Error).message}`);
    return { ok: false, error: (err as Error).message };
  }
});

// Same shape, but pinned to this machine's daemon. Importing a workspace from
// the selected remote has to write here, not there.
ipcMain.handle("archcar:request-local", async (_evt, payload: unknown) => {
  const type = requestType(payload);
  logLine("rpc", `local request ${type}`);
  try {
    const res = await bridge.requestLocal(payload as never);
    logLine("rpc", `local response ${type} → ${requestType(res)}`);
    return { ok: true, value: res };
  } catch (err) {
    logLine("error", `local request ${type} failed: ${(err as Error).message}`);
    return { ok: false, error: (err as Error).message };
  }
});

// Same shape again, but addressed to a named saved client. Transferring a
// workspace names both ends, and neither has to be this machine.
ipcMain.handle(
  "archcar:request-client",
  async (_evt, args: { clientId: string | null; payload: unknown }) => {
    const type = requestType(args?.payload);
    const target = args?.clientId ?? "local";
    logLine("rpc", `client(${target}) request ${type}`);
    try {
      const res = await bridge.requestClient(args.clientId, args.payload as never);
      logLine("rpc", `client(${target}) response ${type} \u2192 ${requestType(res)}`);
      return { ok: true, value: res };
    } catch (err) {
      logLine("error", `client(${target}) request ${type} failed: ${(err as Error).message}`);
      return { ok: false, error: (err as Error).message };
    }
  },
);

ipcMain.handle("fs:list-workspace-files", async (_evt, opts: { rootPath?: string; cap?: number }) => {
  try {
    if (loadRemoteConfig()) {
      return { ok: false, error: "remote daemon configured; use archcar workspace file listing" };
    }
    if (!opts?.rootPath) return { ok: false, error: "missing workspace path" };
    const files = await listWorkspaceFilesLocal(opts.rootPath, opts.cap ?? 400);
    return { ok: true, files };
  } catch (err) {
    return { ok: false, error: (err as Error).message };
  }
});

// Start the event subscription, forwarding each event to the renderer. Auto
// reconnects with backoff if the daemon connection drops.
let subscribing = false;
/// Whether the stream has been up before. A resubscribe after that is a gap in
/// the renderer's knowledge, not a first connection, and archcar events have no
/// replay — so the renderer is told to re-read rather than left holding
/// whatever it heard last. Without this a daemon restart (or any dropped
/// stream) left an open chat frozen until something else happened to refresh
/// it, which reads as the app having stopped updating.
let streamWasUp = false;
async function startSubscription() {
  if (subscribing) return;
  subscribing = true;
  const forward = (event: unknown) => {
    logLine("event", requestType(event));
    sendToRenderer("archcar:event", event);
  };
  const reconnect = () => {
    subscribing = false;
    setTimeout(() => startSubscription(), 500);
  };
  try {
    await bridge.subscribe(forward, reconnect);
    if (streamWasUp) {
      logLine("event", "events reconnected");
      sendToRenderer("archcar:events-reconnected");
    }
    streamWasUp = true;
  } catch {
    reconnect();
  }
}

ipcMain.handle("archcar:subscribe", async () => {
  await startSubscription();
  return { ok: true };
});

// --- Remote daemon configuration (server-hosted execution) -----------------
// The profile file is shared with the CLI (`archductor remote connect`), so
// either surface can point this machine at a server-hosted archcar. The token
// never crosses to the renderer on read.

// Pairing code for the iOS app. The token is read here and rendered to SVG
// here; only markup crosses to the renderer, so the same rule that keeps saved
// client tokens in main holds for this too.
ipcMain.handle("pairing:qr", async () => {
  try {
    const status = (await bridge.requestLocal({ type: "get_service_status" } as never)) as {
      type?: string;
      status?: { listen?: string | null };
    };
    const access = (await bridge.requestLocal({ type: "get_remote_access" } as never)) as {
      type?: string;
      listen?: string | null;
      token?: string;
    };
    const built = buildPairingPayload({
      label: os.hostname(),
      // GetRemoteAccess reports the listener the daemon is actually serving;
      // the service status is the fallback for a daemon started by hand.
      listen: access.listen ?? status.status?.listen ?? null,
      token: access.token ?? "",
      fallbackHost: preferredPairingHost(os.networkInterfaces(), os.hostname()),
    });
    if (!built.ok) return built;

    const svg = await renderPairingQr(built.payload);
    // The QR encodes the daemon token, so it is shown in a window that runs no
    // application code rather than returned to the renderer: sandboxed, no
    // preload, no node integration, and a data URL it cannot navigate away
    // from. The renderer only learns the address.
    if (pairingWindow && !pairingWindow.isDestroyed()) pairingWindow.close();
    pairingWindow = new BrowserWindow({
      width: 340,
      height: 430,
      resizable: false,
      minimizable: false,
      maximizable: false,
      fullscreenable: false,
      title: "Pair a phone",
      parent: win ?? undefined,
      webPreferences: {
        sandbox: true,
        contextIsolation: true,
        nodeIntegration: false,
        webSecurity: true,
        devTools: false,
      },
    });
    pairingWindow.removeMenu?.();
    pairingWindow.on("closed", () => {
      pairingWindow = null;
    });
    await pairingWindow.loadURL(
      `data:text/html;charset=utf-8;base64,${Buffer.from(
        pairingWindowHtml(svg, built.address),
        "utf8",
      ).toString("base64")}`,
    );
    logLine("pairing", `showed a pairing code for ${built.address}`);
    return { ok: true, address: built.address };
  } catch (err) {
    return { ok: false, error: (err as Error).message };
  }
});

ipcMain.handle("archcar:remote-get", async () => {
  try {
    const envAddress = process.env.ARCHDUCTOR_ARCHCAR_REMOTE?.trim();
    const config = loadRemoteConfig();
    return {
      ok: true,
      address: config?.address ?? null,
      source: config ? (envAddress ? "environment" : "profile") : null,
    };
  } catch (err) {
    return { ok: false, error: (err as Error).message };
  }
});

ipcMain.handle(
  "archcar:remote-set",
  async (_evt, config: { address?: string; token?: string } | undefined) => {
    const address = config?.address?.trim();
    const token = config?.token?.trim();
    if (!address || !token) return { ok: false, error: "address and token are required" };
    // The env override would make the verification below hit the env remote,
    // not the profile being saved — a success would be a lie.
    if (process.env.ARCHDUCTOR_ARCHCAR_REMOTE?.trim()) {
      return {
        ok: false,
        error:
          "ARCHDUCTOR_ARCHCAR_REMOTE is set and overrides the profile; unset it to configure the connection here",
      };
    }
    // Goes through the saved-client list so a connection made here also shows
    // up in the switcher; `saveClients` writes the profile mirror. Keep the
    // previous selection so a typo doesn't destroy a working connection.
    try {
      const previous = loadClients();
      const next = loadClients();
      const id = upsertClient(next, undefined, address, token);
      next.active_id = id;
      const res = await activateClients(next, previous, true);
      if (!res.ok) return { ok: false, error: res.error };
      logLine("remote", `connected to archcar at ${address}`);
      return { ok: true, address };
    } catch (err) {
      return { ok: false, error: (err as Error).message };
    }
  },
);

ipcMain.handle("archcar:remote-clear", async () => {
  try {
    const file = loadClients();
    delete file.active_id;
    saveClients(file);
    logLine("remote", "cleared remote profile; using the local daemon");
    bridge.close();
    return { ok: true };
  } catch (err) {
    return { ok: false, error: (err as Error).message };
  }
});

// --- Saved clients ---------------------------------------------------------
// The switcher manages many daemons; `saveClients` keeps `remote.json` pointed
// at the selected one so every other reader needs no changes.

const envRemoteAddress = () => process.env.ARCHDUCTOR_ARCHCAR_REMOTE?.trim() || null;

/** Tokens never cross to the renderer — the switcher only needs to label rows. */
function clientSummaries(file: ReturnType<typeof loadClients>) {
  return file.clients.map((c) => ({ id: c.id, label: c.label, address: c.address }));
}

/**
 * Point the machine at `next`, prove the daemon answers, and roll the selection
 * back if it does not — a switch that silently lands on a dead host would leave
 * every surface empty with no explanation.
 */
async function activateClients(
  next: ReturnType<typeof loadClients>,
  previous: ReturnType<typeof loadClients>,
  verify: boolean,
): Promise<{ ok: true } | { ok: false; error: string }> {
  saveClients(next);
  if (!verify) {
    bridge.close();
    return { ok: true };
  }
  try {
    const res = await bridge.request<{ type: string }, { type: string; message?: string }>({
      type: "get_remote_access",
    });
    if (res.type === "error") {
      saveClients(previous);
      return { ok: false, error: res.message ?? "the daemon refused the connection" };
    }
  } catch (err) {
    saveClients(previous);
    return { ok: false, error: (err as Error).message };
  }
  // Drop the old event stream; auto-reconnect resubscribes against the new
  // endpoint because open() re-reads the profile.
  bridge.close();
  return { ok: true };
}

ipcMain.handle("clients:list", async () => {
  try {
    const file = loadClients();
    return {
      ok: true,
      activeId: file.active_id ?? null,
      clients: clientSummaries(file),
      envAddress: envRemoteAddress(),
    };
  } catch (err) {
    return { ok: false, error: (err as Error).message };
  }
});

ipcMain.handle(
  "clients:add",
  async (_evt, opts: { label?: string; address?: string; token?: string } | undefined) => {
    const address = opts?.address?.trim();
    const token = opts?.token?.trim() ?? "";
    // An ssh:// client authenticates as the SSH identity; only TCP needs a token.
    if (!address) return { ok: false, error: "address is required" };
    if (!token && !isSshAddress(address)) {
      return { ok: false, error: "a host:port address needs the server's token (archductor service token)" };
    }
    if (envRemoteAddress()) {
      return {
        ok: false,
        error:
          "ARCHDUCTOR_ARCHCAR_REMOTE is set and overrides saved clients; unset it to manage them here",
      };
    }
    try {
      const previous = loadClients();
      const next = loadClients();
      const id = upsertClient(next, opts?.label, address, token);
      next.active_id = id;
      const res = await activateClients(next, previous, true);
      if (!res.ok) return res;
      logLine("remote", `connected to archcar at ${address}`);
      return { ok: true, id, clients: clientSummaries(next), activeId: id };
    } catch (err) {
      return { ok: false, error: (err as Error).message };
    }
  },
);

// Archductor daemons on this machine's tailnet that are worth suggesting.
// Runs here, not on the daemon: the tailnet that matters is the client's.
ipcMain.handle("clients:discover-tailscale", async () => {
  try {
    const saved = loadClients().clients.map((c) => c.address);
    return { ok: true, peers: await discoverTailscalePeers(saved) };
  } catch (err) {
    return { ok: false, error: (err as Error).message };
  }
});

ipcMain.handle("clients:activate", async (_evt, id: string | null) => {
  if (envRemoteAddress()) {
    return {
      ok: false,
      error: "ARCHDUCTOR_ARCHCAR_REMOTE is set and overrides saved clients; unset it to switch here",
    };
  }
  try {
    const previous = loadClients();
    const next = loadClients();
    if (id === null) {
      delete next.active_id;
      saveClients(next);
      bridge.close();
      logLine("remote", "switched to the local daemon");
      return { ok: true, activeId: null, clients: clientSummaries(next) };
    }
    const target = next.clients.find((c) => c.id === id);
    if (!target) return { ok: false, error: `no saved client ${id}` };
    next.active_id = id;
    const res = await activateClients(next, previous, true);
    if (!res.ok) return res;
    logLine("remote", `switched to archcar at ${target.address}`);
    return { ok: true, activeId: id, clients: clientSummaries(next) };
  } catch (err) {
    return { ok: false, error: (err as Error).message };
  }
});

ipcMain.handle("clients:remove", async (_evt, id: string) => {
  try {
    const file = loadClients();
    if (!file.clients.some((c) => c.id === id)) return { ok: false, error: `no saved client ${id}` };
    const wasActive = file.active_id === id;
    file.clients = file.clients.filter((c) => c.id !== id);
    if (wasActive) delete file.active_id;
    saveClients(file);
    if (wasActive) bridge.close();
    return {
      ok: true,
      activeId: file.active_id ?? null,
      clients: clientSummaries(file),
    };
  } catch (err) {
    return { ok: false, error: (err as Error).message };
  }
});

ipcMain.handle("clients:rename", async (_evt, opts: { id: string; label: string }) => {
  const label = opts?.label?.trim();
  if (!label) return { ok: false, error: "a name is required" };
  try {
    const file = loadClients();
    const target = file.clients.find((c) => c.id === opts.id);
    if (!target) return { ok: false, error: `no saved client ${opts.id}` };
    target.label = label;
    saveClients(file);
    return { ok: true, activeId: file.active_id ?? null, clients: clientSummaries(file) };
  } catch (err) {
    return { ok: false, error: (err as Error).message };
  }
});

// Native folder picker for path/destination fields in the Add project dialog.
ipcMain.handle(
  "dialog:select-folder",
  async (_evt, opts: { title?: string; defaultPath?: string } | undefined) => {
    const res = await dialog.showOpenDialog(win ?? undefined!, {
      title: opts?.title ?? "Select folder",
      defaultPath: opts?.defaultPath,
      properties: ["openDirectory", "createDirectory"],
    });
    if (res.canceled || res.filePaths.length === 0) return null;
    return res.filePaths[0];
  },
);

// List the signed-in user's GitHub repos via the gh CLI (for the Clone tab).
ipcMain.handle("gh:list-repos", async () => {
  try {
    // Use the REST endpoint (not `gh repo list`, which is owner-only) so org
    // repos and repos we collaborate on are included. affiliation covers all
    // three; sort=pushed + --paginate gives most-recent first across pages.
    const { stdout } = await execFileP(
      "gh",
      [
        "api",
        "--paginate",
        // --slurp merges the per-page arrays into one; without it `gh` emits
        // `[...][...]` (one array per page), which is invalid JSON and makes
        // JSON.parse throw for anyone with >100 matching repos.
        "--slurp",
        "user/repos?per_page=100&sort=pushed&affiliation=owner,collaborator,organization_member",
      ],
      { env: spawnEnv(), maxBuffer: 64 * 1024 * 1024 },
    );
    return { ok: true, repos: parseGithubRepos(stdout) };
  } catch (err) {
    logLine("error", `gh repo list failed: ${(err as Error).message}`);
    return { ok: false, error: (err as Error).message };
  }
});

// Window controls for the custom (frameless) chrome.
// Resolve a repo's owner avatar from its git remote so the sidebar shows the
// same picture as the add-project picker. github.com/<owner>.png serves the
// owner avatar without auth; non-GitHub or detached repos resolve to null.
ipcMain.handle(
  "gh:repo-avatar",
  async (_evt, opts: { rootPath: string; remoteName?: string }) => {
    try {
      // The repo root belongs to the daemon's filesystem when a remote is
      // configured; `git -C` here would fail with a confusing chdir error.
      if (loadRemoteConfig()) return { ok: true, avatarUrl: "" };
      const remote = opts.remoteName?.trim() || "origin";
      const { stdout } = await execFileP(
        "git",
        ["-C", opts.rootPath, "remote", "get-url", remote],
        { env: spawnEnv(), maxBuffer: 1024 * 1024 },
      );
      const owner = stdout.trim().match(/github\.com[:/]+([^/]+)\//i)?.[1];
      if (!owner) return { ok: true, avatarUrl: "" };
      return { ok: true, avatarUrl: `https://github.com/${owner}.png?size=64` };
    } catch (err) {
      logLine("error", `repo avatar resolve failed: ${(err as Error).message}`);
      return { ok: false, error: (err as Error).message };
    }
  },
);

// List open issues + PRs for a repo (for the New workspace → Github tab). Runs
// gh inside the repo's working tree so it resolves the right owner/name; only
// open items are returned.
ipcMain.handle(
  "gh:list-work",
  async (_evt, opts: { rootPath: string }) => {
    const run = async (kind: "issue" | "pr", extra: string[]) => {
      const { stdout } = await execFileP(
        "gh",
        [kind, "list", "--state", "open", "--limit", "100", "--json", ["number", "title", "updatedAt", "author", ...extra].join(",")],
        { cwd: opts.rootPath, env: spawnEnv(), maxBuffer: 16 * 1024 * 1024 },
      );
      const raw = JSON.parse(stdout) as {
        number: number;
        title: string;
        updatedAt: string;
        author?: { login?: string };
      }[];
      return raw.map((r) => ({
        kind,
        number: r.number,
        title: r.title,
        updatedAt: r.updatedAt,
        author: r.author?.login ?? "",
      }));
    };
    // `gh` resolves the repo from its working directory, which lives on the
    // daemon's machine when a remote is configured. There is no daemon-side RPC
    // for this listing yet, so say why instead of failing on a missing cwd.
    const blocked = remoteHandlerBlock(loadRemoteConfig(), "Listing GitHub issues and pull requests");
    if (blocked) return blocked;
    try {
      const [issues, prs] = await Promise.all([run("issue", []), run("pr", ["headRefName"])]);
      const items = [...prs, ...issues].sort((a, b) =>
        (b.updatedAt ?? "").localeCompare(a.updatedAt ?? ""),
      );
      return { ok: true, items };
    } catch (err) {
      logLine("error", `gh list work failed: ${(err as Error).message}`);
      return { ok: false, error: (err as Error).message };
    }
  },
);

// Check whether a filesystem path exists (used to prune repositories whose root
// directory was deleted on disk). While a remote daemon owns the workspaces the
// path lives on its machine, so this process cannot judge it — answer "exists"
// rather than reporting every remote repository as deleted.
ipcMain.handle("fs:path-exists", async (_evt, p: string) => {
  try {
    if (loadRemoteConfig()) return { exists: true, remote: true };
    return { exists: !!p && fs.existsSync(p) };
  } catch {
    return { exists: false };
  }
});

// macOS denies a launchd-started daemon the protected folders with no prompt,
// and offers no API to ask for them. These three are the whole remedy: reveal
// the binary, open the pane it has to be dragged into, restart it afterwards.
ipcMain.handle("file-access:open-settings", () => fileAccess.openSettings());
ipcMain.handle("file-access:reveal-daemon", () => fileAccess.revealDaemon());
ipcMain.handle("file-access:restart-daemon", () => fileAccess.restartDaemon());

ipcMain.handle("app:notify", (_evt, opts: { title?: string; body?: string }) => {
  try {
    if (!Notification.isSupported()) return { ok: false, error: "notifications not supported" };
    const title = opts?.title?.trim();
    if (!title) return { ok: false, error: "missing notification title" };
    new Notification({ title, body: opts?.body ?? "" }).show();
    return { ok: true };
  } catch (err) {
    return { ok: false, error: String(err) };
  }
});

ipcMain.handle("app:do-not-disturb", () => doNotDisturbActive());

// Open a URL in the default browser or a path in the OS default handler
// (editor/file manager). Used by the PR status bar, the top-bar editor button,
// and every link clicked in rendered agent markdown. Rejects schemes outside
// http(s)/mailto and missing paths to avoid launching junk.
ipcMain.handle("shell:open-external", async (_evt, target: string) => {
  try {
    if (isExternalOpenTarget(target)) {
      await shell.openExternal(target);
      return { ok: true };
    }
    // http(s)/mailto targets are machine-independent and handled above; a bare
    // path is only openable when this machine holds the files.
    const blocked = remoteHandlerBlock(loadRemoteConfig(), "Opening this path");
    if (blocked) return blocked;
    if (target && fs.existsSync(target)) {
      const err = await shell.openPath(target);
      return err ? { ok: false, error: err } : { ok: true };
    }
    return { ok: false, error: "invalid target" };
  } catch (e) {
    return { ok: false, error: String(e) };
  }
});

const WORKSPACE_APP_COMMANDS: Record<string, string> = {
  cursor: "cursor",
  vscode: "code",
};

ipcMain.handle("shell:open-workspace-app", async (_evt, opts: { rootPath?: string; appId?: string }) => {
  const rootPath = opts?.rootPath;
  const appId = opts?.appId;
  const command = appId ? WORKSPACE_APP_COMMANDS[appId] : undefined;
  const blocked = remoteHandlerBlock(loadRemoteConfig(), "Opening the workspace in an editor");
  if (blocked) return blocked;
  if (!rootPath || !fs.existsSync(rootPath) || !command) {
    return { ok: false, error: "invalid workspace app target" };
  }
  return await new Promise<{ ok: boolean; error?: string }>((resolve) => {
    const child = spawn(command, [rootPath], {
      cwd: rootPath,
      detached: true,
      stdio: "ignore",
      env: { ...process.env, PATH: shellPath() },
    });
    child.once("error", (err) => resolve({ ok: false, error: err.message }));
    child.once("spawn", () => {
      child.unref();
      resolve({ ok: true });
    });
  });
});

ipcMain.handle("app:check-for-updates", async () => {
  const result = await checkLatestRelease(app.getVersion());
  if (!result.ok) logLine("error", `update check failed: ${result.error}`);
  return result;
});

// --- Auto-update ----------------------------------------------------------
// Where an in-place install is possible we download in the background and the
// renderer only ever sees "a new version is ready"; where it is not (deb/rpm,
// a mac bundle Squirrel rejects) the same signal carries the release URL
// instead. See updater.ts for why the platforms differ.

const UPDATE_FIRST_CHECK_MS = 10_000;
const UPDATE_INTERVAL_MS = 6 * 60 * 60 * 1000;

const currentUpdateMode = updateMode({
  platform: process.platform,
  packaged: app.isPackaged,
  env: process.env,
});

/** Last "ready" signal, replayed to a renderer that mounted after it fired —
 *  without this the toast is lost whenever a check wins the startup race. */
let pendingUpdate: UpdateReady | null = null;
let cancelUpdateChecks: (() => void) | null = null;

function announceUpdate(ready: UpdateReady): void {
  if (pendingUpdate?.version === ready.version) return;
  pendingUpdate = ready;
  logLine("info", `update ready: ${ready.version} (${ready.mode})`);
  win?.webContents.send("app:update-ready", ready);
}

function startOpenPoller(): void {
  cancelUpdateChecks = scheduleUpdateChecks({
    initialDelayMs: UPDATE_FIRST_CHECK_MS,
    intervalMs: UPDATE_INTERVAL_MS,
    run: () => {
      void checkLatestRelease(app.getVersion()).then((result) => {
        if (result.ok && result.updateAvailable && result.latestVersion) {
          announceUpdate({
            version: result.latestVersion,
            mode: "open",
            releaseUrl: result.releaseUrl ?? RELEASES_PAGE_URL,
          });
        } else if (!result.ok) {
          logLine("error", `update check failed: ${result.error}`);
        }
      });
    },
  });
}

function startUpdater(): void {
  if (currentUpdateMode === "disabled" || cancelUpdateChecks) return;

  if (currentUpdateMode === "open") {
    startOpenPoller();
    return;
  }

  // electron-updater resolves the feed from the `publish` block baked into the
  // packaged app by electron-builder.
  autoUpdater.autoDownload = true;
  autoUpdater.autoInstallOnAppQuit = true;
  autoUpdater.logger = null;
  autoUpdater.on("update-downloaded", (info: { version: string }) => {
    announceUpdate({ version: `v${info.version.replace(/^v/i, "")}`, mode: "install" });
  });
  // An unreachable feed is normal (offline, a release without metadata yet) and
  // must not surface as a dialog. The one exception: Squirrel.Mac rejecting an
  // unsigned self-built bundle — that never heals on retry, so drop that
  // machine to the tell-and-open path instead of going silent.
  autoUpdater.on("error", (err: Error) => {
    logLine("error", `auto-update failed: ${err.message}`);
    if (shouldFallBackToOpen(process.platform, err.message)) {
      cancelUpdateChecks?.();
      cancelUpdateChecks = null;
      pendingUpdate = null;
      startOpenPoller();
    }
  });
  cancelUpdateChecks = scheduleUpdateChecks({
    initialDelayMs: UPDATE_FIRST_CHECK_MS,
    intervalMs: UPDATE_INTERVAL_MS,
    run: () => {
      void autoUpdater.checkForUpdates()?.catch((err: Error) => {
        logLine("error", `auto-update check failed: ${err.message}`);
      });
    },
  });
}

ipcMain.handle("app:update-state", () => pendingUpdate);

ipcMain.handle("app:install-update", async () => {
  if (!pendingUpdate) return { ok: false, error: "no update is ready" };
  if (pendingUpdate.mode === "open") {
    // The URL comes from the GitHub API, but this opens a browser, so hold it
    // to the same rule as any other external target.
    const target = pendingUpdate.releaseUrl ?? RELEASES_PAGE_URL;
    await shell.openExternal(isExternalOpenTarget(target) ? target : RELEASES_PAGE_URL);
    return { ok: true };
  }
  // Let the IPC reply reach the renderer before the app goes away.
  setTimeout(() => autoUpdater.quitAndInstall(), 0);
  return { ok: true };
});

ipcMain.on("window:minimize", () => win?.minimize());
ipcMain.on("window:toggle-maximize", () => {
  if (!win) return;
  win.isMaximized() ? win.unmaximize() : win.maximize();
});
ipcMain.on("window:close", () => win?.close());

app.whenReady().then(() => {
  createWindow();
  startUpdater();
}, (err: Error) => {
  logLine("error", `window creation failed: ${err?.stack ?? String(err)}`);
});

app.on("window-all-closed", () => {
  bridge.close();
  logStream?.end();
  logStream = null;
  if (process.platform !== "darwin") app.quit();
});

app.on("before-quit", () => {
  cancelUpdateChecks?.();
  cancelUpdateChecks = null;
});

app.on("activate", () => {
  if (BrowserWindow.getAllWindows().length === 0) createWindow();
});
